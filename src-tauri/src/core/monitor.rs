//! Adaptive low-overhead Tokio background monitoring scheduler and SQLite history DAO.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use rusqlite::params;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;

use crate::core::db::{now_ms, prune_metrics_history, with_db};
use crate::error::{NexusError, NexusResult};
use crate::models::{
    AlertSeverity, MetricsHistoryPoint, MetricsHistoryQuery, MonitoringState, PollingConfig,
    PollingMode, SystemAlert, SystemMetricsSnapshot,
};
use crate::state::AppState;

pub const EVENT_METRICS_TICK: &str = "nexus://metrics-tick";
pub const EVENT_ALERT: &str = "nexus://alert";

const TELEMETRY_HEAVY_MODULES: &[&str] = &["overview", "monitor", "processes", "network"];
const PRUNE_EVERY_SECS: u64 = 3600;
const ALERT_COOLDOWN_SECS: u64 = 300;

fn monitor_notify() -> &'static Arc<Notify> {
    static NOTIFY: OnceLock<Arc<Notify>> = OnceLock::new();
    NOTIFY.get_or_init(|| Arc::new(Notify::new()))
}

/// Wake the background monitoring loop immediately after a mode or settings change.
pub fn notify_monitor_change() {
    monitor_notify().notify_one();
}

/// Compute effective polling interval in milliseconds for the current mode, active view,
/// and user polling configuration. Returns `0` when polling is completely paused.
pub fn compute_effective_interval_ms(
    mode: PollingMode,
    active_module: Option<&str>,
    polling: &PollingConfig,
) -> u64 {
    match mode {
        PollingMode::Paused => 0,
        PollingMode::Background => {
            if polling.pause_when_hidden {
                polling.background_interval_ms.max(10_000)
            } else {
                polling.background_interval_ms.max(5_000)
            }
        }
        PollingMode::Active => {
            let is_telemetry_view = match active_module.map(str::trim) {
                None | Some("") => true,
                Some(module) => TELEMETRY_HEAVY_MODULES.contains(&module),
            };
            if is_telemetry_view {
                polling.active_interval_ms.max(500)
            } else {
                polling
                    .background_interval_ms
                    .max(polling.active_interval_ms)
                    .max(500)
            }
        }
    }
}

/// Read the current `MonitoringState` snapshot.
pub fn get_monitoring_state(state: &AppState) -> NexusResult<MonitoringState> {
    let guard = state
        .monitoring
        .lock()
        .map_err(|_| NexusError::internal("Monitoring state lock poisoned"))?;
    Ok(guard.snapshot())
}

/// Dynamically recalculate the effective polling interval when `AppSettings` change.
pub fn sync_interval_from_settings(state: &AppState) {
    let settings = state.current_settings();
    if let Ok(mut guard) = state.monitoring.lock() {
        guard.current_interval_ms = compute_effective_interval_ms(
            guard.mode,
            guard.active_module.as_deref(),
            &settings.polling,
        );
    }
    notify_monitor_change();
}

/// Switch adaptive polling mode (`Active`, `Background`, `Paused`) and optional active module.
pub fn set_monitoring_mode(
    state: &AppState,
    mode: PollingMode,
    active_module: Option<String>,
) -> NexusResult<MonitoringState> {
    let settings = state.current_settings();
    let snapshot = {
        let mut guard = state
            .monitoring
            .lock()
            .map_err(|_| NexusError::internal("Monitoring state lock poisoned"))?;
        guard.mode = mode;
        if let Some(module) = active_module {
            let trimmed = module.trim().to_string();
            if !trimmed.is_empty() {
                guard.active_module = Some(trimmed);
            }
        }
        guard.current_interval_ms = compute_effective_interval_ms(
            guard.mode,
            guard.active_module.as_deref(),
            &settings.polling,
        );
        guard.snapshot()
    };

    notify_monitor_change();
    Ok(snapshot)
}

/// Convert a full `SystemMetricsSnapshot` into a compact `MetricsHistoryPoint` for SQLite storage.
pub fn snapshot_to_history_point(snapshot: &SystemMetricsSnapshot) -> MetricsHistoryPoint {
    let gpu_percent = snapshot.gpus.iter().find_map(|g| g.utilization_percent);
    let disk_read_bps = snapshot
        .disks
        .iter()
        .fold(0u64, |acc, d| acc.saturating_add(d.read_bytes_per_sec));
    let disk_write_bps = snapshot
        .disks
        .iter()
        .fold(0u64, |acc, d| acc.saturating_add(d.write_bytes_per_sec));
    let net_rx_bps = snapshot
        .networks
        .iter()
        .fold(0u64, |acc, n| acc.saturating_add(n.rx_bytes_per_sec));
    let net_tx_bps = snapshot
        .networks
        .iter()
        .fold(0u64, |acc, n| acc.saturating_add(n.tx_bytes_per_sec));

    let max_temp_c = snapshot
        .temperatures
        .iter()
        .map(|t| t.current_c)
        .filter(|v| v.is_finite())
        .fold(None::<f64>, |acc, cur| {
            Some(acc.map_or(cur, |prev| prev.max(cur)))
        })
        .or(snapshot.cpu.temperature_c);

    MetricsHistoryPoint {
        timestamp_ms: snapshot.timestamp_ms,
        cpu_percent: snapshot.cpu.total_usage_percent,
        mem_used_bytes: snapshot.memory.used_bytes,
        mem_total_bytes: snapshot.memory.total_bytes,
        swap_used_bytes: snapshot.memory.swap_used_bytes,
        gpu_percent,
        disk_read_bps,
        disk_write_bps,
        net_rx_bps,
        net_tx_bps,
        max_temp_c,
    }
}

/// Insert a single compact metrics sample into SQLite `metrics_samples`.
pub fn persist_metrics_point(state: &AppState, point: &MetricsHistoryPoint) -> NexusResult<()> {
    with_db(state, |conn| insert_metrics_point_conn(conn, point))
}

fn insert_metrics_point_conn(
    conn: &rusqlite::Connection,
    point: &MetricsHistoryPoint,
) -> NexusResult<()> {
    conn.execute(
        "INSERT INTO metrics_samples (
            timestamp_ms, cpu_percent, mem_used_bytes, mem_total_bytes,
            swap_used_bytes, gpu_percent, disk_read_bps, disk_write_bps,
            net_rx_bps, net_tx_bps, max_temp_c
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            point.timestamp_ms,
            point.cpu_percent,
            point.mem_used_bytes as i64,
            point.mem_total_bytes as i64,
            point.swap_used_bytes as i64,
            point.gpu_percent,
            point.disk_read_bps as i64,
            point.disk_write_bps as i64,
            point.net_rx_bps as i64,
            point.net_tx_bps as i64,
            point.max_temp_c,
        ],
    )?;
    Ok(())
}

/// Query historical metrics from SQLite with optional time bounds and deterministic downsampling.
pub fn get_metrics_history(
    state: &AppState,
    query: MetricsHistoryQuery,
) -> NexusResult<Vec<MetricsHistoryPoint>> {
    let from_ms = query.from_ms.unwrap_or(0);
    let to_ms = query.to_ms.unwrap_or(i64::MAX);
    if from_ms > to_ms {
        return Err(NexusError::validation(
            "Metrics history 'fromMs' must be less than or equal to 'toMs'",
        ));
    }

    let max_points = query.max_points.unwrap_or(500).clamp(1, 5000) as usize;

    let raw_points = with_db(state, |conn| {
        let mut stmt = conn.prepare(
            "SELECT timestamp_ms, cpu_percent, mem_used_bytes, mem_total_bytes,
                    swap_used_bytes, gpu_percent, disk_read_bps, disk_write_bps,
                    net_rx_bps, net_tx_bps, max_temp_c
             FROM metrics_samples
             WHERE timestamp_ms >= ?1 AND timestamp_ms <= ?2
             ORDER BY timestamp_ms ASC",
        )?;
        let rows = stmt.query_map(params![from_ms, to_ms], |row| {
            let mem_used: i64 = row.get(2)?;
            let mem_total: i64 = row.get(3)?;
            let swap_used: i64 = row.get(4)?;
            let disk_read: i64 = row.get(6)?;
            let disk_write: i64 = row.get(7)?;
            let net_rx: i64 = row.get(8)?;
            let net_tx: i64 = row.get(9)?;
            Ok(MetricsHistoryPoint {
                timestamp_ms: row.get(0)?,
                cpu_percent: row.get(1)?,
                mem_used_bytes: mem_used.max(0) as u64,
                mem_total_bytes: mem_total.max(0) as u64,
                swap_used_bytes: swap_used.max(0) as u64,
                gpu_percent: row.get(5)?,
                disk_read_bps: disk_read.max(0) as u64,
                disk_write_bps: disk_write.max(0) as u64,
                net_rx_bps: net_rx.max(0) as u64,
                net_tx_bps: net_tx.max(0) as u64,
                max_temp_c: row.get(10)?,
            })
        })?;

        let mut points = Vec::new();
        for row in rows {
            points.push(row?);
        }
        Ok(points)
    })?;

    Ok(downsample_history_points(raw_points, max_points))
}

/// Bucket-average downsampling keeping time ordering and optional fields honest.
pub fn downsample_history_points(
    points: Vec<MetricsHistoryPoint>,
    max_points: usize,
) -> Vec<MetricsHistoryPoint> {
    let limit = max_points.max(1);
    if points.len() <= limit {
        return points;
    }

    let total = points.len();
    let mut out = Vec::with_capacity(limit);

    for bucket_idx in 0..limit {
        let start = bucket_idx * total / limit;
        let end = ((bucket_idx + 1) * total / limit).max(start + 1).min(total);
        let slice = &points[start..end];
        let count = slice.len() as f64;

        let timestamp_ms = slice[slice.len() / 2].timestamp_ms;
        let cpu_percent = slice.iter().map(|p| p.cpu_percent).sum::<f64>() / count;
        let mem_used_bytes =
            (slice.iter().map(|p| p.mem_used_bytes as u128).sum::<u128>() / slice.len() as u128)
                as u64;
        let mem_total_bytes = slice.last().map_or(0, |p| p.mem_total_bytes);
        let swap_used_bytes =
            (slice.iter().map(|p| p.swap_used_bytes as u128).sum::<u128>() / slice.len() as u128)
                as u64;
        let disk_read_bps =
            (slice.iter().map(|p| p.disk_read_bps as u128).sum::<u128>() / slice.len() as u128)
                as u64;
        let disk_write_bps =
            (slice.iter().map(|p| p.disk_write_bps as u128).sum::<u128>() / slice.len() as u128)
                as u64;
        let net_rx_bps =
            (slice.iter().map(|p| p.net_rx_bps as u128).sum::<u128>() / slice.len() as u128) as u64;
        let net_tx_bps =
            (slice.iter().map(|p| p.net_tx_bps as u128).sum::<u128>() / slice.len() as u128) as u64;

        let gpu_vals: Vec<f64> = slice.iter().filter_map(|p| p.gpu_percent).collect();
        let gpu_percent = if gpu_vals.is_empty() {
            None
        } else {
            Some(gpu_vals.iter().sum::<f64>() / gpu_vals.len() as f64)
        };

        let temp_vals: Vec<f64> = slice.iter().filter_map(|p| p.max_temp_c).collect();
        let max_temp_c = if temp_vals.is_empty() {
            None
        } else {
            Some(
                temp_vals
                    .iter()
                    .copied()
                    .fold(f64::NEG_INFINITY, f64::max),
            )
        };

        out.push(MetricsHistoryPoint {
            timestamp_ms,
            cpu_percent,
            mem_used_bytes,
            mem_total_bytes,
            swap_used_bytes,
            gpu_percent,
            disk_read_bps,
            disk_write_bps,
            net_rx_bps,
            net_tx_bps,
            max_temp_c,
        });
    }

    out
}

/// Start the single adaptive telemetry background scheduler loop.
///
/// Idempotent: if the monitoring loop is already running, returns without spawning another task.
pub fn start_monitor_loop(app_handle: AppHandle) {
    {
        let state = app_handle.state::<AppState>();
        let settings = state.current_settings();
        let Ok(mut guard) = state.monitoring.lock() else {
            tracing::error!("Cannot start monitor loop: monitoring mutex poisoned");
            return;
        };
        if guard.is_running {
            return;
        }
        guard.is_running = true;
        guard.current_interval_ms = compute_effective_interval_ms(
            guard.mode,
            guard.active_module.as_deref(),
            &settings.polling,
        );
    }

    let notify = Arc::clone(monitor_notify());

    tauri::async_runtime::spawn(async move {
        let mut last_persisted: Option<Instant> = None;
        let mut last_pruned = Instant::now();
        let mut last_mem_alert: Option<Instant> = None;
        let mut last_temp_alert: Option<Instant> = None;

        loop {
            let (mode, interval_ms, persist_interval_secs, retention_hours) = {
                let state = app_handle.state::<AppState>();
                let settings = state.current_settings();
                let (mode, interval_ms) = match state.monitoring.lock() {
                    Ok(mut guard) => {
                        let computed = compute_effective_interval_ms(
                            guard.mode,
                            guard.active_module.as_deref(),
                            &settings.polling,
                        );
                        guard.current_interval_ms = computed;
                        (guard.mode, computed)
                    }
                    Err(_) => (PollingMode::Paused, 0),
                };
                (
                    mode,
                    interval_ms,
                    settings.polling.persist_history_interval_secs.max(1),
                    settings.polling.history_retention_hours.max(1),
                )
            };

            // Zero polling when paused: sleep completely until notified.
            if mode == PollingMode::Paused || interval_ms == 0 {
                notify.notified().await;
                continue;
            }

            // Collect real Linux telemetry snapshot on blocking worker pool.
            let sample_result =
                tokio::task::spawn_blocking(crate::system::collect_metrics_snapshot).await;

            match sample_result {
                Ok(Ok(snapshot)) => {
                    let state = app_handle.state::<AppState>();

                    if let Ok(mut latest) = state.latest_metrics.write() {
                        *latest = Some(snapshot.clone());
                    }
                    if let Ok(mut mon) = state.monitoring.lock() {
                        mon.samples_recorded = mon.samples_recorded.saturating_add(1);
                    }

                    let _ = app_handle.emit(EVENT_METRICS_TICK, &snapshot);

                    // Throttled SQLite persistence to minimize SSD/disk writes (runs on blocking pool).
                    let should_persist = last_persisted
                        .map(|t| t.elapsed() >= Duration::from_secs(persist_interval_secs))
                        .unwrap_or(true);

                    if should_persist {
                        let point = snapshot_to_history_point(&snapshot);
                        let db_arc = Arc::clone(&state.db);
                        let persist_res = tokio::task::spawn_blocking(move || {
                            let guard = db_arc
                                .lock()
                                .map_err(|_| NexusError::internal("Database mutex poisoned"))?;
                            let Some(conn) = guard.as_ref() else {
                                return Ok(());
                            };
                            insert_metrics_point_conn(conn, &point)
                        })
                        .await;
                        match persist_res {
                            Ok(Ok(())) => {
                                last_persisted = Some(Instant::now());
                            }
                            Ok(Err(err)) => {
                                tracing::debug!("Metrics persistence skipped: {err}");
                            }
                            Err(err) => {
                                tracing::debug!("Metrics persistence task failed: {err}");
                            }
                        }
                    }

                    // Periodic retention pruning on blocking pool.
                    if last_pruned.elapsed() >= Duration::from_secs(PRUNE_EVERY_SECS) {
                        let db_arc = Arc::clone(&state.db);
                        let _ = tokio::task::spawn_blocking(move || {
                            if let Ok(guard) = db_arc.lock() {
                                if let Some(conn) = guard.as_ref() {
                                    let _ = prune_metrics_history(conn, retention_hours);
                                }
                            }
                        })
                        .await;
                        last_pruned = Instant::now();
                    }

                    // High-signal threshold alerts (strictly cooldown-throttled).
                    maybe_emit_alerts(
                        &app_handle,
                        &snapshot,
                        &mut last_mem_alert,
                        &mut last_temp_alert,
                    );
                }
                Ok(Err(err)) => {
                    tracing::debug!("Telemetry tick failed: {err}");
                }
                Err(join_err) => {
                    tracing::warn!("Telemetry worker join error: {join_err}");
                }
            }

            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(interval_ms)) => {}
                _ = notify.notified() => {}
            }
        }
    });
}

fn maybe_emit_alerts(
    app_handle: &AppHandle,
    snapshot: &SystemMetricsSnapshot,
    last_mem_alert: &mut Option<Instant>,
    last_temp_alert: &mut Option<Instant>,
) {
    let cooldown = Duration::from_secs(ALERT_COOLDOWN_SECS);

    if snapshot.memory.usage_percent >= 95.0
        && last_mem_alert.map_or(true, |t| t.elapsed() >= cooldown)
    {
        let alert = SystemAlert {
            id: uuid::Uuid::new_v4().to_string(),
            timestamp_ms: now_ms(),
            severity: AlertSeverity::Critical,
            module: "monitor".to_string(),
            title: "Critical Memory Pressure".to_string(),
            message: format!(
                "System memory utilization reached {:.1}%.",
                snapshot.memory.usage_percent
            ),
        };
        let _ = app_handle.emit(EVENT_ALERT, &alert);
        *last_mem_alert = Some(Instant::now());
    }

    let max_temp = snapshot
        .temperatures
        .iter()
        .map(|t| t.current_c)
        .filter(|v| v.is_finite())
        .fold(None::<f64>, |acc, cur| {
            Some(acc.map_or(cur, |prev| prev.max(cur)))
        })
        .or(snapshot.cpu.temperature_c);

    if let Some(temp_c) = max_temp {
        if temp_c >= 95.0 && last_temp_alert.map_or(true, |t| t.elapsed() >= cooldown) {
            let alert = SystemAlert {
                id: uuid::Uuid::new_v4().to_string(),
                timestamp_ms: now_ms(),
                severity: AlertSeverity::Warning,
                module: "monitor".to_string(),
                title: "High Thermal Reading".to_string(),
                message: format!("Hardware temperature sensor reached {:.1}°C.", temp_c),
            };
            let _ = app_handle.emit(EVENT_ALERT, &alert);
            *last_temp_alert = Some(Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::init_in_memory_db_in_state;

    #[test]
    fn adaptive_interval_respects_active_background_and_paused_modes() {
        let cfg = PollingConfig::default();
        assert_eq!(
            compute_effective_interval_ms(PollingMode::Active, Some("overview"), &cfg),
            1000
        );
        assert_eq!(
            compute_effective_interval_ms(PollingMode::Active, Some("settings"), &cfg),
            3000
        );
        assert_eq!(
            compute_effective_interval_ms(PollingMode::Background, Some("overview"), &cfg),
            10_000
        );
        assert_eq!(
            compute_effective_interval_ms(PollingMode::Paused, Some("overview"), &cfg),
            0
        );
    }

    #[test]
    fn monitoring_mode_transitions_and_history_downsampling_work() {
        let state = AppState::new();
        init_in_memory_db_in_state(&state).expect("init test db");

        let paused = set_monitoring_mode(&state, PollingMode::Paused, None).expect("pause");
        assert_eq!(paused.mode, PollingMode::Paused);
        assert_eq!(paused.current_interval_ms, 0);

        let active =
            set_monitoring_mode(&state, PollingMode::Active, Some("monitor".to_string()))
                .expect("resume");
        assert_eq!(active.mode, PollingMode::Active);
        assert_eq!(active.current_interval_ms, 1000);

        for i in 0..20 {
            persist_metrics_point(
                &state,
                &MetricsHistoryPoint {
                    timestamp_ms: 1_700_000_000_000 + i * 1000,
                    cpu_percent: (i as f64) * 2.0,
                    mem_used_bytes: 1_000_000 + (i as u64) * 1000,
                    mem_total_bytes: 16_000_000,
                    swap_used_bytes: 0,
                    gpu_percent: if i % 2 == 0 { Some(30.0) } else { None },
                    disk_read_bps: 100,
                    disk_write_bps: 200,
                    net_rx_bps: 300,
                    net_tx_bps: 400,
                    max_temp_c: Some(50.0 + i as f64),
                },
            )
            .expect("insert history point");
        }

        let downsampled = get_metrics_history(
            &state,
            MetricsHistoryQuery {
                from_ms: Some(1_700_000_000_000),
                to_ms: Some(1_700_000_050_000),
                max_points: Some(5),
            },
        )
        .expect("query downsampled history");
        assert_eq!(downsampled.len(), 5);
        assert!(downsampled[0].timestamp_ms < downsampled[4].timestamp_ms);
        assert!(downsampled[0].gpu_percent.is_some());
    }
}
