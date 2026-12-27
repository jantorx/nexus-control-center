//! Native Linux real-time system telemetry collector (`/proc` & `/sys`).
//!
//! Zero fabricated metrics: unavailable sensors or hardware counters return `None`.
//! CPU, disk I/O, and network rates maintain lightweight `OnceLock<Mutex<...>>`
//! previous-sample state so every live tick computes genuine deltas with zero
//! artificial sleeps after the initial baseline.

use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::NexusResult;
use crate::models::{
    BatteryInfo, BatteryStatus, CpuMetrics, DiskIoMetrics, DiskUsageInfo, GpuMetrics,
    MemoryMetrics, NetworkInterfaceMetrics, SystemMetricsSnapshot, TemperatureSensor,
};

use super::{
    now_epoch_ms, read_uptime_secs, run_command_bounded, which_in_path, DEFAULT_MAX_OUTPUT_BYTES,
};

// ============================================================================
// Persistent Delta State (in-memory, lock-minimized)
// ============================================================================

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CpuJiffies {
    pub user: u64,
    pub nice: u64,
    pub system: u64,
    pub idle: u64,
    pub iowait: u64,
    pub irq: u64,
    pub softirq: u64,
    pub steal: u64,
}

impl CpuJiffies {
    /// Total CPU time in jiffies. Note: Linux `/proc/stat` already includes
    /// `guest` and `guest_nice` inside `user` and `nice`, so they are not added again.
    pub fn total(self) -> u64 {
        self.user
            .saturating_add(self.nice)
            .saturating_add(self.system)
            .saturating_add(self.idle)
            .saturating_add(self.iowait)
            .saturating_add(self.irq)
            .saturating_add(self.softirq)
            .saturating_add(self.steal)
    }

    pub fn active(self) -> u64 {
        self.total()
            .saturating_sub(self.idle)
            .saturating_sub(self.iowait)
    }
}

#[derive(Debug, Clone)]
pub struct CpuRawSnapshot {
    pub total: CpuJiffies,
    pub per_core: Vec<CpuJiffies>,
}

#[derive(Debug, Clone)]
struct PrevCpuState {
    raw: CpuRawSnapshot,
    last_computed: CpuComputedRatios,
}

#[derive(Debug, Clone)]
struct CpuComputedRatios {
    total_usage_percent: f64,
    per_core_usage: Vec<f64>,
    user_percent: f64,
    system_percent: f64,
    iowait_percent: f64,
    idle_percent: f64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DiskRawCounters {
    pub read_ios: u64,
    pub read_sectors: u64,
    pub write_ios: u64,
    pub write_sectors: u64,
    pub io_time_ms: u64,
}

struct PrevDiskState {
    timestamp: Instant,
    counters: HashMap<String, DiskRawCounters>,
    last_rates: HashMap<String, DiskIoMetrics>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NetRawCounters {
    pub rx_bytes: u64,
    pub rx_packets: u64,
    pub rx_errors: u64,
    pub tx_bytes: u64,
    pub tx_packets: u64,
    pub tx_errors: u64,
}

struct PrevNetState {
    timestamp: Instant,
    counters: HashMap<String, NetRawCounters>,
    last_rates: HashMap<String, (u64, u64, f64, f64)>,
}

struct NvidiaCache {
    fetched_at: Instant,
    entries: Vec<NvidiaSmiRecord>,
}

#[derive(Debug, Clone)]
struct NvidiaSmiRecord {
    index: String,
    pci_bus_id: String,
    name: String,
    driver_version: Option<String>,
    utilization_percent: Option<f64>,
    memory_total_bytes: Option<u64>,
    memory_used_bytes: Option<u64>,
    temperature_c: Option<f64>,
    power_watts: Option<f64>,
    clock_mhz: Option<u32>,
    fan_percent: Option<f64>,
}

static PREV_CPU: OnceLock<Mutex<Option<PrevCpuState>>> = OnceLock::new();
static PREV_DISK: OnceLock<Mutex<Option<PrevDiskState>>> = OnceLock::new();
static PREV_NET: OnceLock<Mutex<Option<PrevNetState>>> = OnceLock::new();
static NVIDIA_SMI_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
static NVIDIA_CACHE: OnceLock<Mutex<Option<NvidiaCache>>> = OnceLock::new();
static PCI_IDS_CACHE: OnceLock<HashMap<(String, String), String>> = OnceLock::new();

// ============================================================================
// Public Snapshot Entry Point
// ============================================================================

/// Collect a complete, real-time snapshot of Linux system metrics.
pub fn collect_metrics_snapshot() -> NexusResult<SystemMetricsSnapshot> {
    let timestamp_ms = now_epoch_ms();
    let temperatures = collect_temperatures();
    let cpu = collect_cpu_metrics(&temperatures);
    let memory = collect_memory_metrics();
    let gpus = collect_gpu_metrics();
    let disks = collect_disk_io_metrics();
    let mounts = collect_disk_mounts();
    let networks = collect_network_metrics(false);
    let battery = collect_battery_info();
    let (load_average, thread_count) = read_loadavg_and_threads();
    let process_count = count_proc_pids();
    let uptime_secs = read_uptime_secs().map(|u| u.max(0.0) as u64).unwrap_or(0);

    Ok(SystemMetricsSnapshot {
        timestamp_ms,
        cpu,
        memory,
        gpus,
        disks,
        mounts,
        networks,
        temperatures,
        battery,
        load_average,
        process_count,
        thread_count,
        uptime_secs,
    })
}

// ============================================================================
// CPU Metrics (`/proc/stat`, `cpufreq`, `hwmon`)
// ============================================================================

/// Parse `/proc/stat` CPU aggregate and per-core jiffy rows.
pub fn parse_proc_stat(content: &str) -> Option<CpuRawSnapshot> {
    let mut total: Option<CpuJiffies> = None;
    let mut per_core: Vec<(usize, CpuJiffies)> = Vec::new();

    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("cpu ") {
            if let Some(j) = parse_cpu_jiffies_fields(rest) {
                total = Some(j);
            }
        } else if let Some(rest) = line.strip_prefix("cpu") {
            let mut parts = rest.split_whitespace();
            let Some(idx_str) = parts.next() else {
                continue;
            };
            let Ok(idx) = idx_str.parse::<usize>() else {
                continue;
            };
            let remaining = rest[idx_str.len()..].trim_start();
            if let Some(j) = parse_cpu_jiffies_fields(remaining) {
                per_core.push((idx, j));
            }
        }
    }

    per_core.sort_by_key(|(idx, _)| *idx);
    Some(CpuRawSnapshot {
        total: total?,
        per_core: per_core.into_iter().map(|(_, j)| j).collect(),
    })
}

fn parse_cpu_jiffies_fields(fields_str: &str) -> Option<CpuJiffies> {
    let mut nums = fields_str
        .split_whitespace()
        .map(|s| s.parse::<u64>().unwrap_or(0));

    let user = nums.next()?;
    let nice = nums.next()?;
    let system = nums.next()?;
    let idle = nums.next()?;
    let iowait = nums.next().unwrap_or(0);
    let irq = nums.next().unwrap_or(0);
    let softirq = nums.next().unwrap_or(0);
    let steal = nums.next().unwrap_or(0);

    Some(CpuJiffies {
        user,
        nice,
        system,
        idle,
        iowait,
        irq,
        softirq,
        steal,
    })
}

/// Compute real delta CPU utilization percentages between two `/proc/stat` snapshots.
pub fn compute_cpu_deltas(prev: &CpuRawSnapshot, curr: &CpuRawSnapshot) -> (f64, Vec<f64>, f64, f64, f64, f64) {
    let (total_usage, user_pct, sys_pct, iowait_pct, idle_pct) =
        compute_single_jiffy_delta(prev.total, curr.total);

    let per_core = curr
        .per_core
        .iter()
        .enumerate()
        .map(|(i, curr_core)| {
            prev.per_core
                .get(i)
                .map(|prev_core| compute_single_jiffy_delta(*prev_core, *curr_core).0)
                .unwrap_or(0.0)
        })
        .collect();

    (total_usage, per_core, user_pct, sys_pct, iowait_pct, idle_pct)
}

fn compute_single_jiffy_delta(prev: CpuJiffies, curr: CpuJiffies) -> (f64, f64, f64, f64, f64) {
    let d_user = curr.user.saturating_sub(prev.user) + curr.nice.saturating_sub(prev.nice);
    let d_sys = curr.system.saturating_sub(prev.system)
        + curr.irq.saturating_sub(prev.irq)
        + curr.softirq.saturating_sub(prev.softirq)
        + curr.steal.saturating_sub(prev.steal);
    let d_iowait = curr.iowait.saturating_sub(prev.iowait);
    let d_idle = curr.idle.saturating_sub(prev.idle);
    let d_total = d_user + d_sys + d_iowait + d_idle;

    if d_total == 0 {
        return (0.0, 0.0, 0.0, 0.0, 100.0);
    }

    let denom = d_total as f64;
    let user_pct = round2((d_user as f64 / denom) * 100.0);
    let sys_pct = round2((d_sys as f64 / denom) * 100.0);
    let iowait_pct = round2((d_iowait as f64 / denom) * 100.0);
    let idle_pct = round2((d_idle as f64 / denom) * 100.0);
    let total_usage = round2((((d_user + d_sys) as f64 / denom) * 100.0).clamp(0.0, 100.0));

    (total_usage, user_pct, sys_pct, iowait_pct, idle_pct)
}

fn collect_cpu_metrics(temperatures: &[TemperatureSensor]) -> CpuMetrics {
    let lock = PREV_CPU.get_or_init(|| Mutex::new(None));
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());

    let read_now = || {
        fs::read_to_string("/proc/stat")
            .ok()
            .and_then(|s| parse_proc_stat(&s))
    };

    let ratios = match (guard.as_ref(), read_now()) {
        (None, Some(first)) => {
            // Take a brief 80ms baseline ONLY on the very first call so initial snapshot is real.
            thread::sleep(Duration::from_millis(80));
            let second = read_now().unwrap_or_else(|| first.clone());
            let (total_usage_percent, per_core_usage, user_percent, system_percent, iowait_percent, idle_percent) =
                compute_cpu_deltas(&first, &second);
            let computed = CpuComputedRatios {
                total_usage_percent,
                per_core_usage,
                user_percent,
                system_percent,
                iowait_percent,
                idle_percent,
            };
            *guard = Some(PrevCpuState {
                raw: second,
                last_computed: computed.clone(),
            });
            computed
        }
        (Some(prev), Some(curr)) => {
            let delta_total = curr.total.total().saturating_sub(prev.raw.total.total());
            let computed = if delta_total == 0 {
                prev.last_computed.clone()
            } else {
                let (
                    total_usage_percent,
                    per_core_usage,
                    user_percent,
                    system_percent,
                    iowait_percent,
                    idle_percent,
                ) = compute_cpu_deltas(&prev.raw, &curr);
                CpuComputedRatios {
                    total_usage_percent,
                    per_core_usage,
                    user_percent,
                    system_percent,
                    iowait_percent,
                    idle_percent,
                }
            };
            *guard = Some(PrevCpuState {
                raw: curr,
                last_computed: computed.clone(),
            });
            computed
        }
        _ => CpuComputedRatios {
            total_usage_percent: 0.0,
            per_core_usage: Vec::new(),
            user_percent: 0.0,
            system_percent: 0.0,
            iowait_percent: 0.0,
            idle_percent: 100.0,
        },
    };
    drop(guard);

    let (frequency_mhz, min_freq_mhz, max_freq_mhz) = read_cpu_frequencies();
    let temperature_c = select_cpu_temperature(temperatures);

    CpuMetrics {
        total_usage_percent: ratios.total_usage_percent,
        per_core_usage: ratios.per_core_usage,
        frequency_mhz,
        min_freq_mhz,
        max_freq_mhz,
        user_percent: ratios.user_percent,
        system_percent: ratios.system_percent,
        iowait_percent: ratios.iowait_percent,
        idle_percent: ratios.idle_percent,
        temperature_c,
    }
}

fn read_cpu_frequencies() -> (Option<f64>, Option<f64>, Option<f64>) {
    let mut cur_mhz_values = Vec::new();
    let mut min_mhz_values = Vec::new();
    let mut max_mhz_values = Vec::new();

    if let Ok(entries) = fs::read_dir("/sys/devices/system/cpu") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            let Some(idx_str) = name_str.strip_prefix("cpu") else {
                continue;
            };
            if idx_str.is_empty() || !idx_str.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }

            let cpufreq_dir = entry.path().join("cpufreq");
            if let Some(khz) = read_u64_file(&cpufreq_dir.join("scaling_cur_freq")) {
                cur_mhz_values.push(khz as f64 / 1000.0);
            }
            if let Some(khz) = read_u64_file(&cpufreq_dir.join("cpuinfo_min_freq"))
                .or_else(|| read_u64_file(&cpufreq_dir.join("scaling_min_freq")))
            {
                min_mhz_values.push(khz as f64 / 1000.0);
            }
            if let Some(khz) = read_u64_file(&cpufreq_dir.join("cpuinfo_max_freq"))
                .or_else(|| read_u64_file(&cpufreq_dir.join("scaling_max_freq")))
            {
                max_mhz_values.push(khz as f64 / 1000.0);
            }
        }
    }

    // Fallback to `/proc/cpuinfo` `cpu MHz` when cpufreq is absent (e.g. VMs).
    if cur_mhz_values.is_empty() {
        if let Ok(cpuinfo) = fs::read_to_string("/proc/cpuinfo") {
            for line in cpuinfo.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    if k.trim() == "cpu MHz" {
                        if let Ok(mhz) = v.trim().parse::<f64>() {
                            cur_mhz_values.push(mhz);
                        }
                    }
                }
            }
        }
    }

    let avg_cur = if !cur_mhz_values.is_empty() {
        let sum: f64 = cur_mhz_values.iter().sum();
        Some(round1(sum / cur_mhz_values.len() as f64))
    } else {
        None
    };

    let min_mhz = min_mhz_values
        .iter()
        .copied()
        .reduce(f64::min)
        .or_else(|| cur_mhz_values.iter().copied().reduce(f64::min))
        .map(round1);

    let max_mhz = max_mhz_values
        .iter()
        .copied()
        .reduce(f64::max)
        .or_else(|| cur_mhz_values.iter().copied().reduce(f64::max))
        .map(round1);

    (avg_cur, min_mhz, max_mhz)
}

fn select_cpu_temperature(sensors: &[TemperatureSensor]) -> Option<f64> {
    // Priority order of known Linux CPU thermal drivers.
    const PREFERRED_CHIPS: &[&str] = &[
        "k10temp",
        "zenpower",
        "coretemp",
        "cpu_thermal",
        "thinkpad",
        "dell_smm",
        "x86_pkg_temp",
        "acpitz",
    ];

    for preferred in PREFERRED_CHIPS {
        let matching: Vec<&TemperatureSensor> = sensors
            .iter()
            .filter(|s| s.chip.eq_ignore_ascii_case(preferred))
            .collect();
        if matching.is_empty() {
            continue;
        }
        // Prefer package/die/tctl labels when available.
        if let Some(pkg) = matching.iter().find(|s| {
            let l = s.label.to_ascii_lowercase();
            l.contains("tctl")
                || l.contains("tdie")
                || l.contains("package")
                || l.contains("cpu")
        }) {
            return Some(pkg.current_c);
        }
        return Some(matching[0].current_c);
    }

    // Fallback to any sensor whose label mentions CPU.
    sensors
        .iter()
        .find(|s| s.label.to_ascii_lowercase().contains("cpu"))
        .map(|s| s.current_c)
}

// ============================================================================
// Memory & Swap (`/proc/meminfo`)
// ============================================================================

/// Parse `/proc/meminfo` text into exact byte metrics.
pub fn parse_meminfo_raw(content: &str) -> MemoryMetrics {
    let mut fields: HashMap<&str, u64> = HashMap::new();

    for line in content.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let mut parts = rest.split_whitespace();
        let Some(val_str) = parts.next() else {
            continue;
        };
        let Ok(val) = val_str.parse::<u64>() else {
            continue;
        };
        let unit = parts.next().unwrap_or("");
        let bytes = match unit {
            "kB" | "KB" => val.saturating_mul(1024),
            "mB" | "MB" => val.saturating_mul(1024 * 1024),
            _ => val,
        };
        fields.insert(key.trim(), bytes);
    }

    let total_bytes = fields.get("MemTotal").copied().unwrap_or(0);
    let free_bytes = fields.get("MemFree").copied().unwrap_or(0);
    let buffers_bytes = fields.get("Buffers").copied().unwrap_or(0);
    let cached_only = fields.get("Cached").copied().unwrap_or(0);
    let sreclaimable = fields.get("SReclaimable").copied().unwrap_or(0);
    let shared_bytes = fields.get("Shmem").copied().unwrap_or(0);

    let cached_bytes = buffers_bytes
        .saturating_add(cached_only)
        .saturating_add(sreclaimable);

    let available_bytes = fields.get("MemAvailable").copied().unwrap_or_else(|| {
        free_bytes
            .saturating_add(buffers_bytes)
            .saturating_add(cached_only)
            .saturating_add(sreclaimable)
            .min(total_bytes)
    });

    let used_bytes = total_bytes.saturating_sub(available_bytes);

    let swap_total_bytes = fields.get("SwapTotal").copied().unwrap_or(0);
    let swap_free_bytes = fields.get("SwapFree").copied().unwrap_or(0);
    let swap_used_bytes = swap_total_bytes.saturating_sub(swap_free_bytes);

    let usage_percent = if total_bytes > 0 {
        round2((used_bytes as f64 / total_bytes as f64) * 100.0)
    } else {
        0.0
    };

    MemoryMetrics {
        total_bytes,
        used_bytes,
        available_bytes,
        free_bytes,
        cached_bytes,
        buffers_bytes,
        shared_bytes,
        swap_total_bytes,
        swap_used_bytes,
        swap_free_bytes,
        usage_percent,
    }
}

fn collect_memory_metrics() -> MemoryMetrics {
    let raw = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    parse_meminfo_raw(&raw)
}

// ============================================================================
// GPU Telemetry (`/sys/class/drm/card*` + throttled `nvidia-smi`)
// ============================================================================

fn collect_gpu_metrics() -> Vec<GpuMetrics> {
    let mut gpus = collect_drm_sysfs_gpus();

    if let Some(nvidia_records) = collect_nvidia_smi_throttled() {
        for rec in nvidia_records {
            let norm_slot = normalize_pci_slot(&rec.pci_bus_id);
            if let Some(existing) = gpus.iter_mut().find(|g| {
                g.pci_slot
                    .as_deref()
                    .map(normalize_pci_slot)
                    .is_some_and(|s| s == norm_slot)
            }) {
                existing.name = rec.name;
                existing.vendor = "NVIDIA".to_string();
                if existing.driver.is_none() {
                    existing.driver = rec.driver_version;
                }
                existing.utilization_percent = rec.utilization_percent;
                existing.memory_total_bytes = rec.memory_total_bytes;
                existing.memory_used_bytes = rec.memory_used_bytes;
                existing.temperature_c = rec.temperature_c;
                existing.power_watts = rec.power_watts;
                existing.clock_mhz = rec.clock_mhz;
                existing.fan_percent = rec.fan_percent;
                existing.source = "nvidia-smi".to_string();
            } else {
                gpus.push(GpuMetrics {
                    id: format!("nvidia{}", rec.index),
                    name: rec.name,
                    vendor: "NVIDIA".to_string(),
                    driver: rec.driver_version,
                    pci_slot: Some(norm_slot),
                    utilization_percent: rec.utilization_percent,
                    memory_total_bytes: rec.memory_total_bytes,
                    memory_used_bytes: rec.memory_used_bytes,
                    temperature_c: rec.temperature_c,
                    power_watts: rec.power_watts,
                    clock_mhz: rec.clock_mhz,
                    fan_percent: rec.fan_percent,
                    source: "nvidia-smi".to_string(),
                });
            }
        }
    }

    gpus
}

fn collect_drm_sysfs_gpus() -> Vec<GpuMetrics> {
    let mut cards: Vec<(String, PathBuf)> = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(rest) = name.strip_prefix("card") {
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                cards.push((name, entry.path()));
            }
        }
    }
    cards.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out = Vec::new();
    for (card_id, card_path) in cards {
        let dev_path = card_path.join("device");
        if !dev_path.exists() {
            continue;
        }

        let vendor_hex = read_trimmed_file(&dev_path.join("vendor")).unwrap_or_default();
        let device_hex = read_trimmed_file(&dev_path.join("device")).unwrap_or_default();
        let vendor = map_pci_vendor(&vendor_hex);

        let uevent_map = read_uevent_map(&dev_path.join("uevent"));
        let driver = fs::read_link(dev_path.join("driver"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .or_else(|| uevent_map.get("DRIVER").cloned());
        let pci_slot = uevent_map.get("PCI_SLOT_NAME").cloned();

        let name = lookup_pci_device_name(&vendor_hex, &device_hex).unwrap_or_else(|| {
            if !device_hex.is_empty() {
                format!("{vendor} GPU ({device_hex})")
            } else {
                format!("{vendor} GPU ({card_id})")
            }
        });

        let utilization_percent =
            read_u64_file(&dev_path.join("gpu_busy_percent")).map(|v| (v as f64).clamp(0.0, 100.0));
        let memory_total_bytes = read_u64_file(&dev_path.join("mem_info_vram_total"));
        let memory_used_bytes = read_u64_file(&dev_path.join("mem_info_vram_used"));

        let (temperature_c, power_watts, mut clock_mhz, fan_percent) =
            read_gpu_hwmon_metrics(&dev_path.join("hwmon"));

        // Intel i915/xe exposes current GPU clock directly under card dir.
        if clock_mhz.is_none() {
            clock_mhz = read_u64_file(&card_path.join("gt_cur_freq_mhz"))
                .or_else(|| read_u64_file(&card_path.join("gt_act_freq_mhz")))
                .map(|v| v as u32);
        }

        out.push(GpuMetrics {
            id: card_id,
            name,
            vendor,
            driver,
            pci_slot,
            utilization_percent,
            memory_total_bytes,
            memory_used_bytes,
            temperature_c,
            power_watts,
            clock_mhz,
            fan_percent,
            source: "sysfs/drm".to_string(),
        });
    }

    out
}

fn read_gpu_hwmon_metrics(
    hwmon_parent: &Path,
) -> (Option<f64>, Option<f64>, Option<u32>, Option<f64>) {
    let Ok(entries) = fs::read_dir(hwmon_parent) else {
        return (None, None, None, None);
    };
    let Some(hwmon_dir) = entries.flatten().map(|e| e.path()).next() else {
        return (None, None, None, None);
    };

    let temperature_c = read_i64_file(&hwmon_dir.join("temp1_input"))
        .map(|mc| round1(mc as f64 / 1000.0))
        .filter(|&c| (-40.0..=150.0).contains(&c));

    let power_watts = read_u64_file(&hwmon_dir.join("power1_average"))
        .or_else(|| read_u64_file(&hwmon_dir.join("power1_input")))
        .map(|uw| round1(uw as f64 / 1_000_000.0));

    let clock_mhz = read_u64_file(&hwmon_dir.join("freq1_input"))
        .map(|hz| (hz / 1_000_000) as u32)
        .filter(|&mhz| mhz > 0);

    let fan_percent = match (
        read_u64_file(&hwmon_dir.join("pwm1")),
        read_u64_file(&hwmon_dir.join("pwm1_max")),
    ) {
        (Some(pwm), Some(max)) if max > 0 => {
            Some(round1(((pwm as f64 / max as f64) * 100.0).clamp(0.0, 100.0)))
        }
        _ => match (
            read_u64_file(&hwmon_dir.join("fan1_input")),
            read_u64_file(&hwmon_dir.join("fan1_max")),
        ) {
            (Some(rpm), Some(max)) if max > 0 => {
                Some(round1(((rpm as f64 / max as f64) * 100.0).clamp(0.0, 100.0)))
            }
            _ => None,
        },
    };

    (temperature_c, power_watts, clock_mhz, fan_percent)
}

fn collect_nvidia_smi_throttled() -> Option<Vec<NvidiaSmiRecord>> {
    let bin = NVIDIA_SMI_PATH
        .get_or_init(|| which_in_path("nvidia-smi"))
        .as_ref()?;

    let cache_lock = NVIDIA_CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = cache_lock.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(cached) = guard.as_ref() {
        if cached.fetched_at.elapsed() < Duration::from_secs(2) {
            return Some(cached.entries.clone());
        }
    }

    let output = run_command_bounded(
        bin.to_string_lossy().as_ref(),
        &[
            "--query-gpu=index,pci.bus_id,name,driver_version,utilization.gpu,memory.total,memory.used,temperature.gpu,power.draw,clocks.current.graphics,fan.speed",
            "--format=csv,noheader,nounits",
        ],
        Duration::from_secs(3),
        DEFAULT_MAX_OUTPUT_BYTES,
    )
    .ok()?;

    if output.exit_code != Some(0) {
        return None;
    }

    let entries = parse_nvidia_smi_csv(&output.stdout);
    *guard = Some(NvidiaCache {
        fetched_at: Instant::now(),
        entries: entries.clone(),
    });
    Some(entries)
}

fn parse_nvidia_smi_csv(stdout: &str) -> Vec<NvidiaSmiRecord> {
    let parse_opt_f64 = |s: &str| -> Option<f64> {
        let t = s.trim();
        if t.is_empty() || t.contains("N/A") || t.contains("Not Supported") {
            None
        } else {
            t.parse::<f64>().ok()
        }
    };

    let mut out = Vec::new();
    for line in stdout.lines() {
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        if cols.len() < 11 {
            continue;
        }
        out.push(NvidiaSmiRecord {
            index: cols[0].to_string(),
            pci_bus_id: cols[1].to_string(),
            name: cols[2].to_string(),
            driver_version: (!cols[3].is_empty()).then(|| cols[3].to_string()),
            utilization_percent: parse_opt_f64(cols[4]).map(|v| v.clamp(0.0, 100.0)),
            memory_total_bytes: parse_opt_f64(cols[5]).map(|mib| (mib * 1024.0 * 1024.0) as u64),
            memory_used_bytes: parse_opt_f64(cols[6]).map(|mib| (mib * 1024.0 * 1024.0) as u64),
            temperature_c: parse_opt_f64(cols[7]),
            power_watts: parse_opt_f64(cols[8]).map(round1),
            clock_mhz: parse_opt_f64(cols[9]).map(|v| v.max(0.0) as u32),
            fan_percent: parse_opt_f64(cols[10]).map(|v| v.clamp(0.0, 100.0)),
        });
    }
    out
}

pub fn map_pci_vendor(vendor_hex: &str) -> String {
    match vendor_hex.trim().to_ascii_lowercase().as_str() {
        "0x10de" | "10de" => "NVIDIA".to_string(),
        "0x1002" | "1002" => "AMD".to_string(),
        "0x8086" | "8086" => "Intel".to_string(),
        "0x1af4" | "1af4" => "VirtIO".to_string(),
        "0x1234" | "1234" => "QEMU".to_string(),
        "0x15ad" | "15ad" => "VMware".to_string(),
        "0x80ee" | "80ee" => "VirtualBox".to_string(),
        other if !other.is_empty() => format!("PCI {other}"),
        _ => "Unknown".to_string(),
    }
}

fn normalize_pci_slot(slot: &str) -> String {
    let lower = slot.trim().to_ascii_lowercase();
    // nvidia-smi often emits 8-digit domain `00000000:01:00.0` while sysfs emits `0000:01:00.0`
    if let Some(rest) = lower.strip_prefix("0000") {
        if rest.len() >= 12 && rest.as_bytes().get(4) == Some(&b':') {
            return rest.to_string();
        }
    }
    lower
}

fn lookup_pci_device_name(vendor_hex: &str, device_hex: &str) -> Option<String> {
    let v = vendor_hex
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X")
        .to_ascii_lowercase();
    let d = device_hex
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X")
        .to_ascii_lowercase();
    if v.len() != 4 || d.len() != 4 {
        return None;
    }

    let db = PCI_IDS_CACHE.get_or_init(load_gpu_pci_ids);
    db.get(&(v, d)).cloned()
}

/// Lazily load only GPU vendors (`1002`, `10de`, `8086`, `1af4`) from system `pci.ids`
/// to keep memory usage tiny while providing accurate hardware names.
fn load_gpu_pci_ids() -> HashMap<(String, String), String> {
    let mut map = HashMap::new();
    let content = fs::read_to_string("/usr/share/hwdata/pci.ids")
        .or_else(|_| fs::read_to_string("/usr/share/misc/pci.ids"))
        .unwrap_or_default();

    let mut current_vendor: Option<String> = None;
    let mut track_vendor = false;

    for line in content.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // Stop before PCI class definitions section (`C 00 ...`).
        if line.starts_with("C ") {
            break;
        }
        if !line.starts_with('\t') {
            let mut parts = line.splitn(2, char::is_whitespace);
            if let Some(vid) = parts.next() {
                let vid_low = vid.to_ascii_lowercase();
                if matches!(vid_low.as_str(), "1002" | "10de" | "8086" | "1af4") {
                    current_vendor = Some(vid_low);
                    track_vendor = true;
                } else {
                    current_vendor = None;
                    track_vendor = false;
                }
            }
        } else if track_vendor && line.starts_with('\t') && !line.starts_with("\t\t") {
            let trimmed = line.trim_start_matches('\t');
            if let Some((did, name)) = trimmed.split_once(char::is_whitespace) {
                if let Some(ref vid) = current_vendor {
                    let did_low = did.trim().to_ascii_lowercase();
                    let clean_name = name.trim();
                    if did_low.len() == 4 && !clean_name.is_empty() {
                        map.insert((vid.clone(), did_low), clean_name.to_string());
                    }
                }
            }
        }
    }

    map
}

// ============================================================================
// Disk I/O (`/proc/diskstats`) & Mounted Filesystems (`/proc/mounts` + statvfs)
// ============================================================================

/// Parse `/proc/diskstats` into raw per-device counters, filtering pseudo devices and partitions.
pub fn parse_diskstats(content: &str) -> HashMap<String, DiskRawCounters> {
    let mut out = HashMap::new();

    for line in content.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 14 {
            continue;
        }
        let dev = cols[2];
        if !is_tracked_block_device(dev) {
            continue;
        }

        let read_ios = cols[3].parse::<u64>().unwrap_or(0);
        let read_sectors = cols[5].parse::<u64>().unwrap_or(0);
        let write_ios = cols[7].parse::<u64>().unwrap_or(0);
        let write_sectors = cols[9].parse::<u64>().unwrap_or(0);
        let io_time_ms = cols[12].parse::<u64>().unwrap_or(0);

        out.insert(
            dev.to_string(),
            DiskRawCounters {
                read_ios,
                read_sectors,
                write_ios,
                write_sectors,
                io_time_ms,
            },
        );
    }

    out
}

/// Returns `true` for whole physical/virtual block disks (excluding loops, RAM disks, zram, optical, and partitions).
pub fn is_tracked_block_device(name: &str) -> bool {
    if name.is_empty()
        || name.starts_with("loop")
        || name.starts_with("ram")
        || name.starts_with("zram")
        || name.starts_with("fd")
        || name.starts_with("sr")
        || name.starts_with("nbd")
    {
        return false;
    }

    // NVMe / MMC partitions look like `nvme0n1p1`, `mmcblk0p2`.
    if name.starts_with("nvme") || name.starts_with("mmcblk") {
        if let Some(p_idx) = name.rfind('p') {
            let after_p = &name[p_idx + 1..];
            let before_p = &name[..p_idx];
            if !after_p.is_empty()
                && after_p.chars().all(|c| c.is_ascii_digit())
                && before_p.chars().last().is_some_and(|c| c.is_ascii_digit())
            {
                return false;
            }
        }
        return true;
    }

    // SCSI/SATA/VirtIO/Xen whole disks are `sda`, `vda`, `xvda`; partitions end with digits (`sda1`).
    if name.starts_with("sd")
        || name.starts_with("vd")
        || name.starts_with("hd")
        || name.starts_with("xvd")
    {
        return !name.chars().last().is_some_and(|c| c.is_ascii_digit());
    }

    // Device-mapper (`dm-0`) and MD RAID (`md0`) are whole devices.
    name.starts_with("dm-") || name.starts_with("md")
}

fn collect_disk_io_metrics() -> Vec<DiskIoMetrics> {
    let raw = fs::read_to_string("/proc/diskstats").unwrap_or_default();
    let curr = parse_diskstats(&raw);
    let now = Instant::now();

    let lock = PREV_DISK.get_or_init(|| Mutex::new(None));
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());

    let mut result = Vec::with_capacity(curr.len());

    if let Some(prev) = guard.as_ref() {
        let dt = now.duration_since(prev.timestamp).as_secs_f64();
        let mut new_rates = HashMap::with_capacity(curr.len());

        for (dev, &c) in &curr {
            let metric = if dt >= 0.05 {
                if let Some(&p) = prev.counters.get(dev) {
                    let d_rd_bytes = c.read_sectors.saturating_sub(p.read_sectors).saturating_mul(512);
                    let d_wr_bytes = c.write_sectors.saturating_sub(p.write_sectors).saturating_mul(512);
                    let d_rd_ops = c.read_ios.saturating_sub(p.read_ios);
                    let d_wr_ops = c.write_ios.saturating_sub(p.write_ios);
                    let d_io_ms = c.io_time_ms.saturating_sub(p.io_time_ms);

                    DiskIoMetrics {
                        device: dev.clone(),
                        read_bytes_per_sec: (d_rd_bytes as f64 / dt) as u64,
                        write_bytes_per_sec: (d_wr_bytes as f64 / dt) as u64,
                        read_ops_per_sec: round1(d_rd_ops as f64 / dt),
                        write_ops_per_sec: round1(d_wr_ops as f64 / dt),
                        busy_percent: Some(round1(
                            ((d_io_ms as f64 / (dt * 1000.0)) * 100.0).clamp(0.0, 100.0),
                        )),
                    }
                } else {
                    zero_disk_metric(dev)
                }
            } else {
                prev.last_rates
                    .get(dev)
                    .cloned()
                    .unwrap_or_else(|| zero_disk_metric(dev))
            };
            new_rates.insert(dev.clone(), metric.clone());
            result.push(metric);
        }

        if dt >= 0.05 {
            *guard = Some(PrevDiskState {
                timestamp: now,
                counters: curr,
                last_rates: new_rates,
            });
        }
    } else {
        for dev in curr.keys() {
            result.push(zero_disk_metric(dev));
        }
        *guard = Some(PrevDiskState {
            timestamp: now,
            counters: curr,
            last_rates: HashMap::new(),
        });
    }

    result.sort_by(|a, b| a.device.cmp(&b.device));
    result
}

fn zero_disk_metric(dev: &str) -> DiskIoMetrics {
    DiskIoMetrics {
        device: dev.to_string(),
        read_bytes_per_sec: 0,
        write_bytes_per_sec: 0,
        read_ops_per_sec: 0.0,
        write_ops_per_sec: 0.0,
        busy_percent: Some(0.0),
    }
}

const IGNORED_FS_TYPES: &[&str] = &[
    "proc",
    "sysfs",
    "tmpfs",
    "devtmpfs",
    "devpts",
    "cgroup",
    "cgroup2",
    "mqueue",
    "hugetlbfs",
    "debugfs",
    "tracefs",
    "securityfs",
    "pstore",
    "bpf",
    "autofs",
    "configfs",
    "fusectl",
    "overlay",
    "squashfs",
    "efivarfs",
    "ramfs",
    "rpc_pipefs",
    "nsfs",
    "binfmt_misc",
    "selinuxfs",
    "fuse.portal",
    "fuse.gvfsd-fuse",
    "fuse.doc",
    "portal",
    "fuse.lxcfs",
];

fn collect_disk_mounts() -> Vec<DiskUsageInfo> {
    let raw = fs::read_to_string("/proc/mounts").unwrap_or_default();
    // Deduplicate bind mounts sharing the exact same (device, subvol) keeping shortest mount point.
    let mut best_by_key: HashMap<(String, Option<String>), (String, String, bool)> = HashMap::new();

    for line in raw.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 {
            continue;
        }
        let device = unescape_mount_field(cols[0]);
        let mount_point = unescape_mount_field(cols[1]);
        let fs_type = cols[2];
        let options = cols[3];

        if IGNORED_FS_TYPES.contains(&fs_type) {
            continue;
        }
        if mount_point.starts_with("/proc")
            || mount_point.starts_with("/sys")
            || mount_point.starts_with("/dev")
            || mount_point.starts_with("/snap/")
            || mount_point.starts_with("/run/credentials")
        {
            continue;
        }
        // Only track real block / network filesystems (skip virtual devices without `/` or `:`).
        if !device.starts_with('/') && !device.contains(':') {
            continue;
        }

        let is_ro = options.split(',').any(|opt| opt == "ro");
        let subvol = options
            .split(',')
            .find_map(|opt| opt.strip_prefix("subvol="))
            .map(ToString::to_string);

        let key = (device.clone(), subvol);
        match best_by_key.get(&key) {
            Some((existing_mp, _, _)) if existing_mp.len() <= mount_point.len() => {}
            _ => {
                best_by_key.insert(key, (mount_point, fs_type.to_string(), is_ro));
            }
        }
    }

    let mut mounts = Vec::new();
    for ((device, _), (mount_point, filesystem, opt_ro)) in best_by_key {
        let Ok(c_path) = CString::new(mount_point.as_str()) else {
            continue;
        };
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
        if rc != 0 {
            continue;
        }

        let frsize = if stat.f_frsize > 0 {
            stat.f_frsize as u64
        } else {
            stat.f_bsize as u64
        };
        let total_bytes = (stat.f_blocks as u64).saturating_mul(frsize);
        if total_bytes == 0 {
            continue;
        }
        let free_bytes = (stat.f_bfree as u64).saturating_mul(frsize);
        let available_bytes = (stat.f_bavail as u64).saturating_mul(frsize);
        let used_bytes = total_bytes.saturating_sub(free_bytes);
        let usage_percent = round2((used_bytes as f64 / total_bytes as f64) * 100.0);
        let is_read_only = opt_ro || (stat.f_flag & libc::ST_RDONLY != 0);
        let is_removable = is_block_device_removable(&device);

        mounts.push(DiskUsageInfo {
            device,
            mount_point,
            filesystem,
            total_bytes,
            used_bytes,
            available_bytes,
            usage_percent,
            is_removable,
            is_read_only,
        });
    }

    mounts.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    mounts
}

fn unescape_mount_field(s: &str) -> String {
    s.replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\")
}

fn is_block_device_removable(device_path: &str) -> bool {
    let Some(dev_name) = Path::new(device_path).file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let base = strip_partition_suffix(dev_name);
    let sys_path = format!("/sys/block/{base}/removable");
    read_trimmed_file(Path::new(&sys_path)).as_deref() == Some("1")
}

fn strip_partition_suffix(dev: &str) -> &str {
    if dev.starts_with("nvme") || dev.starts_with("mmcblk") {
        if let Some(p) = dev.rfind('p') {
            if dev[p + 1..].chars().all(|c| c.is_ascii_digit()) {
                return &dev[..p];
            }
        }
        dev
    } else if dev.starts_with("sd") || dev.starts_with("vd") || dev.starts_with("hd") {
        dev.trim_end_matches(|c: char| c.is_ascii_digit())
    } else {
        dev
    }
}

// ============================================================================
// Network Traffic Summary (`/proc/net/dev`)
// ============================================================================

/// Parse `/proc/net/dev` counters for every interface.
pub fn parse_proc_net_dev(content: &str) -> HashMap<String, NetRawCounters> {
    let mut out = HashMap::new();

    for line in content.lines().skip(2) {
        let Some((raw_iface, rest)) = line.split_once(':') else {
            continue;
        };
        let iface = raw_iface.trim();
        if iface.is_empty() {
            continue;
        }
        let cols: Vec<u64> = rest
            .split_whitespace()
            .map(|s| s.parse::<u64>().unwrap_or(0))
            .collect();
        if cols.len() < 11 {
            continue;
        }
        out.insert(
            iface.to_string(),
            NetRawCounters {
                rx_bytes: cols[0],
                rx_packets: cols[1],
                rx_errors: cols[2],
                tx_bytes: cols[8],
                tx_packets: cols[9],
                tx_errors: cols[10],
            },
        );
    }

    out
}

/// Collect live per-interface network metrics with delta rx/tx rates.
pub(crate) fn collect_network_metrics(include_loopback: bool) -> Vec<NetworkInterfaceMetrics> {
    let raw = fs::read_to_string("/proc/net/dev").unwrap_or_default();
    let curr = parse_proc_net_dev(&raw);
    let now = Instant::now();

    let lock = PREV_NET.get_or_init(|| Mutex::new(None));
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());

    let mut out = Vec::new();
    let mut new_rates = HashMap::new();

    if let Some(prev) = guard.as_ref() {
        let dt = now.duration_since(prev.timestamp).as_secs_f64();

        for (iface, &c) in &curr {
            let (rx_bps, tx_bps, rx_pps, tx_pps) = if dt >= 0.05 {
                if let Some(&p) = prev.counters.get(iface) {
                    (
                        (c.rx_bytes.saturating_sub(p.rx_bytes) as f64 / dt) as u64,
                        (c.tx_bytes.saturating_sub(p.tx_bytes) as f64 / dt) as u64,
                        round1(c.rx_packets.saturating_sub(p.rx_packets) as f64 / dt),
                        round1(c.tx_packets.saturating_sub(p.tx_packets) as f64 / dt),
                    )
                } else {
                    (0, 0, 0.0, 0.0)
                }
            } else {
                prev.last_rates
                    .get(iface)
                    .copied()
                    .unwrap_or((0, 0, 0.0, 0.0))
            };
            new_rates.insert(iface.clone(), (rx_bps, tx_bps, rx_pps, tx_pps));

            if include_loopback || iface != "lo" {
                out.push(NetworkInterfaceMetrics {
                    name: iface.clone(),
                    rx_bytes_per_sec: rx_bps,
                    tx_bytes_per_sec: tx_bps,
                    rx_total_bytes: c.rx_bytes,
                    tx_total_bytes: c.tx_bytes,
                    rx_packets_per_sec: rx_pps,
                    tx_packets_per_sec: tx_pps,
                    rx_errors: c.rx_errors,
                    tx_errors: c.tx_errors,
                });
            }
        }

        if dt >= 0.05 {
            *guard = Some(PrevNetState {
                timestamp: now,
                counters: curr,
                last_rates: new_rates,
            });
        }
    } else {
        for (iface, &c) in &curr {
            if include_loopback || iface != "lo" {
                out.push(NetworkInterfaceMetrics {
                    name: iface.clone(),
                    rx_bytes_per_sec: 0,
                    tx_bytes_per_sec: 0,
                    rx_total_bytes: c.rx_bytes,
                    tx_total_bytes: c.tx_bytes,
                    rx_packets_per_sec: 0.0,
                    tx_packets_per_sec: 0.0,
                    rx_errors: c.rx_errors,
                    tx_errors: c.tx_errors,
                });
            }
        }
        *guard = Some(PrevNetState {
            timestamp: now,
            counters: curr,
            last_rates: HashMap::new(),
        });
    }

    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

// ============================================================================
// Thermal Sensors (`/sys/class/hwmon` + `/sys/class/thermal`)
// ============================================================================

fn collect_temperatures() -> Vec<TemperatureSensor> {
    let mut sensors = Vec::new();

    if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
        let mut hwmon_dirs: Vec<(String, PathBuf)> = entries
            .flatten()
            .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
            .collect();
        hwmon_dirs.sort_by(|a, b| a.0.cmp(&b.0));

        for (hwmon_id, dir) in hwmon_dirs {
            let chip = read_trimmed_file(&dir.join("name")).unwrap_or_else(|| hwmon_id.clone());
            let Ok(files) = fs::read_dir(&dir) else {
                continue;
            };

            let mut temp_indices: Vec<u32> = Vec::new();
            for file in files.flatten() {
                let fname = file.file_name().to_string_lossy().into_owned();
                if let Some(num) = fname
                    .strip_prefix("temp")
                    .and_then(|s| s.strip_suffix("_input"))
                {
                    if let Ok(idx) = num.parse::<u32>() {
                        temp_indices.push(idx);
                    }
                }
            }
            temp_indices.sort_unstable();

            for idx in temp_indices {
                let Some(raw_mc) = read_i64_file(&dir.join(format!("temp{idx}_input"))) else {
                    continue;
                };
                let current_c = round1(raw_mc as f64 / 1000.0);
                if !(-40.0..=150.0).contains(&current_c) {
                    continue;
                }
                let label = read_trimmed_file(&dir.join(format!("temp{idx}_label")))
                    .unwrap_or_else(|| format!("{chip} temp{idx}"));
                let high_c = read_i64_file(&dir.join(format!("temp{idx}_max")))
                    .map(|v| round1(v as f64 / 1000.0))
                    .filter(|&c| (0.0..=200.0).contains(&c));
                let critical_c = read_i64_file(&dir.join(format!("temp{idx}_crit")))
                    .map(|v| round1(v as f64 / 1000.0))
                    .filter(|&c| (0.0..=200.0).contains(&c));

                sensors.push(TemperatureSensor {
                    id: format!("{hwmon_id}:temp{idx}"),
                    label,
                    chip: chip.clone(),
                    current_c,
                    high_c,
                    critical_c,
                });
            }
        }
    }

    if sensors.is_empty() {
        if let Ok(zones) = fs::read_dir("/sys/class/thermal") {
            let mut zone_dirs: Vec<(String, PathBuf)> = zones
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    name.starts_with("thermal_zone").then_some((name, e.path()))
                })
                .collect();
            zone_dirs.sort_by(|a, b| a.0.cmp(&b.0));

            for (zone_id, dir) in zone_dirs {
                let Some(raw_mc) = read_i64_file(&dir.join("temp")) else {
                    continue;
                };
                let current_c = round1(raw_mc as f64 / 1000.0);
                if !(-40.0..=150.0).contains(&current_c) {
                    continue;
                }
                let zone_type =
                    read_trimmed_file(&dir.join("type")).unwrap_or_else(|| zone_id.clone());
                sensors.push(TemperatureSensor {
                    id: zone_id,
                    label: zone_type.clone(),
                    chip: zone_type,
                    current_c,
                    high_c: None,
                    critical_c: None,
                });
            }
        }
    }

    sensors
}

// ============================================================================
// Battery / Power Supply (`/sys/class/power_supply/BAT*`)
// ============================================================================

fn collect_battery_info() -> Option<BatteryInfo> {
    let entries = fs::read_dir("/sys/class/power_supply").ok()?;
    let mut candidates: Vec<(String, PathBuf)> = entries
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    candidates.sort_by(|a, b| a.0.cmp(&b.0));

    let bat_dir = candidates.into_iter().find_map(|(name, path)| {
        let is_bat_name = name.starts_with("BAT") || name.starts_with("CMB");
        let is_bat_type = read_trimmed_file(&path.join("type"))
            .is_some_and(|t| t.eq_ignore_ascii_case("Battery"));
        let is_device_scope = read_trimmed_file(&path.join("scope"))
            .is_some_and(|s| s.eq_ignore_ascii_case("Device"));
        if (is_bat_name || is_bat_type) && !is_device_scope {
            Some(path)
        } else {
            None
        }
    })?;

    let present = read_trimmed_file(&bat_dir.join("present"))
        .map(|v| v != "0")
        .unwrap_or(true);

    let energy_now = read_u64_file(&bat_dir.join("energy_now"));
    let energy_full = read_u64_file(&bat_dir.join("energy_full"));
    let energy_design = read_u64_file(&bat_dir.join("energy_full_design"));

    let charge_now = read_u64_file(&bat_dir.join("charge_now"));
    let charge_full = read_u64_file(&bat_dir.join("charge_full"));
    let charge_design = read_u64_file(&bat_dir.join("charge_full_design"));
    let voltage_now = read_u64_file(&bat_dir.join("voltage_now"));

    let percentage = read_u64_file(&bat_dir.join("capacity"))
        .map(|c| (c as f64).clamp(0.0, 100.0))
        .or_else(|| match (energy_now, energy_full) {
            (Some(now), Some(full)) if full > 0 => {
                Some(round1(((now as f64 / full as f64) * 100.0).clamp(0.0, 100.0)))
            }
            _ => None,
        })
        .or_else(|| match (charge_now, charge_full) {
            (Some(now), Some(full)) if full > 0 => {
                Some(round1(((now as f64 / full as f64) * 100.0).clamp(0.0, 100.0)))
            }
            _ => None,
        })
        .unwrap_or(0.0);

    let status = match read_trimmed_file(&bat_dir.join("status"))
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "charging" => BatteryStatus::Charging,
        "discharging" => BatteryStatus::Discharging,
        "full" => BatteryStatus::Full,
        "not charging" => BatteryStatus::NotCharging,
        _ => BatteryStatus::Unknown,
    };

    let power_uw = read_u64_file(&bat_dir.join("power_now")).or_else(|| {
        let current_ua = read_u64_file(&bat_dir.join("current_now"))?;
        let volt_uv = voltage_now?;
        Some((current_ua as u128 * volt_uv as u128 / 1_000_000) as u64)
    });
    let power_watts = power_uw.map(|uw| round2(uw as f64 / 1_000_000.0));

    let effective_energy_now_uwh = energy_now.or_else(|| {
        let c = charge_now?;
        let v = voltage_now?;
        Some((c as u128 * v as u128 / 1_000_000) as u64)
    });
    let effective_energy_full_uwh = energy_full.or_else(|| {
        let c = charge_full?;
        let v = voltage_now?;
        Some((c as u128 * v as u128 / 1_000_000) as u64)
    });

    let time_to_empty_secs = match (status, effective_energy_now_uwh, power_uw) {
        (BatteryStatus::Discharging, Some(e_now), Some(p)) if p > 0 => {
            Some(((e_now as f64 / p as f64) * 3600.0) as u64)
        }
        _ => None,
    };

    let time_to_full_secs =
        match (status, effective_energy_now_uwh, effective_energy_full_uwh, power_uw) {
            (BatteryStatus::Charging, Some(e_now), Some(e_full), Some(p))
                if p > 0 && e_full > e_now =>
            {
                Some((((e_full - e_now) as f64 / p as f64) * 3600.0) as u64)
            }
            _ => None,
        };

    let health_percent = match (energy_full, energy_design) {
        (Some(full), Some(design)) if design > 0 => {
            Some(round1(((full as f64 / design as f64) * 100.0).clamp(0.0, 100.0)))
        }
        _ => match (charge_full, charge_design) {
            (Some(full), Some(design)) if design > 0 => {
                Some(round1(((full as f64 / design as f64) * 100.0).clamp(0.0, 100.0)))
            }
            _ => None,
        },
    };

    let cycle_count = read_u64_file(&bat_dir.join("cycle_count"))
        .filter(|&c| c > 0)
        .map(|c| c as u32);

    Some(BatteryInfo {
        present,
        percentage,
        status,
        power_watts,
        time_to_empty_secs,
        time_to_full_secs,
        health_percent,
        cycle_count,
    })
}

// ============================================================================
// Load Average & Process/Thread Counts
// ============================================================================

fn read_loadavg_and_threads() -> ([f64; 3], u32) {
    let raw = fs::read_to_string("/proc/loadavg").unwrap_or_default();
    parse_loadavg(&raw)
}

pub fn parse_loadavg(content: &str) -> ([f64; 3], u32) {
    let cols: Vec<&str> = content.split_whitespace().collect();
    let l1 = cols.first().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    let l5 = cols.get(1).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    let l15 = cols.get(2).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    let threads = cols
        .get(3)
        .and_then(|s| s.split_once('/'))
        .and_then(|(_, total)| total.parse::<u32>().ok())
        .unwrap_or(0);
    ([l1, l5, l15], threads)
}

fn count_proc_pids() -> u32 {
    let Ok(entries) = fs::read_dir("/proc") else {
        return 0;
    };
    let mut count = 0u32;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if let Some(s) = name.to_str() {
            if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
                count += 1;
            }
        }
    }
    count
}

// ============================================================================
// Small File / Rounding Helpers
// ============================================================================

fn read_trimmed_file(path: &Path) -> Option<String> {
    let s = fs::read_to_string(path).ok()?;
    let trimmed = s.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn read_u64_file(path: &Path) -> Option<u64> {
    read_trimmed_file(path)?.parse::<u64>().ok()
}

fn read_i64_file(path: &Path) -> Option<i64> {
    read_trimmed_file(path)?.parse::<i64>().ok()
}

fn read_uevent_map(path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Ok(content) = fs::read_to_string(path) {
        for line in content.lines() {
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    map
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_stat_and_computes_exact_deltas() {
        let t1 = "\
cpu  1000 100 300 8000 200 50 50 0 0 0
cpu0 500 50 150 4000 100 25 25 0 0 0
cpu1 500 50 150 4000 100 25 25 0 0 0
";
        let t2 = "\
cpu  1200 100 400 8600 300 50 50 0 0 0
cpu0 650 50 200 4200 150 25 25 0 0 0
cpu1 550 50 200 4400 150 25 25 0 0 0
";
        let s1 = parse_proc_stat(t1).expect("parse t1");
        let s2 = parse_proc_stat(t2).expect("parse t2");
        assert_eq!(s1.per_core.len(), 2);

        // Delta total: user=200, sys=100, idle=600, iowait=100 => total=1000
        // active = 300 => 30.0%, user=20.0%, sys=10.0%, iowait=10.0%, idle=60.0%
        let (total_usage, per_core, user_p, sys_p, iow_p, idle_p) = compute_cpu_deltas(&s1, &s2);
        assert!((total_usage - 30.0).abs() < 0.01);
        assert!((user_p - 20.0).abs() < 0.01);
        assert!((sys_p - 10.0).abs() < 0.01);
        assert!((iow_p - 10.0).abs() < 0.01);
        assert!((idle_p - 60.0).abs() < 0.01);
        assert_eq!(per_core.len(), 2);
        // cpu0: d_user=150, d_sys=50, d_idle=200, d_iowait=50 => total=450, active=200 => 44.44%
        assert!((per_core[0] - 44.44).abs() < 0.05);
    }

    #[test]
    fn parses_meminfo_accurately() {
        let fixture = "\
MemTotal:       16000000 kB
MemFree:         2000000 kB
MemAvailable:    8000000 kB
Buffers:          500000 kB
Cached:          5000000 kB
SwapTotal:       4000000 kB
SwapFree:        3000000 kB
Shmem:            100000 kB
SReclaimable:     500000 kB
";
        let m = parse_meminfo_raw(fixture);
        assert_eq!(m.total_bytes, 16_000_000 * 1024);
        assert_eq!(m.available_bytes, 8_000_000 * 1024);
        assert_eq!(m.used_bytes, 8_000_000 * 1024);
        assert_eq!(m.cached_bytes, 6_000_000 * 1024);
        assert_eq!(m.buffers_bytes, 500_000 * 1024);
        assert_eq!(m.shared_bytes, 100_000 * 1024);
        assert_eq!(m.swap_total_bytes, 4_000_000 * 1024);
        assert_eq!(m.swap_used_bytes, 1_000_000 * 1024);
        assert!((m.usage_percent - 50.0).abs() < 0.01);
    }

    #[test]
    fn parses_diskstats_and_filters_partitions() {
        let fixture = "\
 259       0 nvme0n1 100 0 2000 10 50 0 1000 5 0 15 15 0 0 0 0 0 0
 259       1 nvme0n1p1 80 0 1500 8 40 0 800 4 0 12 12 0 0 0 0 0 0
   8       0 sda 200 0 4000 20 100 0 2000 10 0 30 30 0 0 0 0 0 0
   8       1 sda1 150 0 3000 15 90 0 1800 9 0 24 24 0 0 0 0 0 0
   7       0 loop0 10 0 20 1 0 0 0 0 0 1 1 0 0 0 0 0 0
 253       0 zram0 500 0 4000 5 500 0 4000 5 0 10 10 0 0 0 0 0 0
";
        let stats = parse_diskstats(fixture);
        assert!(stats.contains_key("nvme0n1"));
        assert!(stats.contains_key("sda"));
        assert!(!stats.contains_key("nvme0n1p1"));
        assert!(!stats.contains_key("sda1"));
        assert!(!stats.contains_key("loop0"));
        assert!(!stats.contains_key("zram0"));
        assert_eq!(stats["nvme0n1"].read_sectors, 2000);
        assert_eq!(stats["sda"].write_sectors, 2000);
    }

    #[test]
    fn parses_proc_net_dev() {
        let fixture = "\
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo:  102400     500    0    0    0     0          0         0   102400     500    0    0    0     0       0          0
enp8s0: 987654321  123456    2    0    0     0          0         0 123456789   65432    1    0    0     0       0          0
";
        let parsed = parse_proc_net_dev(fixture);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed["enp8s0"].rx_bytes, 987_654_321);
        assert_eq!(parsed["enp8s0"].tx_bytes, 123_456_789);
        assert_eq!(parsed["enp8s0"].rx_errors, 2);
        assert_eq!(parsed["enp8s0"].tx_errors, 1);
    }

    #[test]
    fn parses_nvidia_smi_csv_with_na_values() {
        let csv = "0, 00000000:01:00.0, NVIDIA GeForce RTX 4070, 560.35.03, 24, 12282, 2048, 49, 65.40, 2100, [N/A]\n";
        let recs = parse_nvidia_smi_csv(csv);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].name, "NVIDIA GeForce RTX 4070");
        assert_eq!(recs[0].utilization_percent, Some(24.0));
        assert_eq!(recs[0].temperature_c, Some(49.0));
        assert_eq!(recs[0].power_watts, Some(65.4));
        assert_eq!(recs[0].clock_mhz, Some(2100));
        assert_eq!(recs[0].fan_percent, None);
        assert_eq!(normalize_pci_slot(&recs[0].pci_bus_id), "0000:01:00.0");
    }

    #[test]
    fn maps_pci_vendors_and_parses_loadavg() {
        assert_eq!(map_pci_vendor("0x10de"), "NVIDIA");
        assert_eq!(map_pci_vendor("0x1002"), "AMD");
        assert_eq!(map_pci_vendor("0x8086"), "Intel");
        assert_eq!(map_pci_vendor("0x1af4"), "VirtIO");
        assert_eq!(map_pci_vendor("0x9999"), "PCI 0x9999");

        let (loads, threads) = parse_loadavg("2.28 3.54 2.59 4/2597 39\n");
        assert!((loads[0] - 2.28).abs() < 0.001);
        assert!((loads[1] - 3.54).abs() < 0.001);
        assert!((loads[2] - 2.59).abs() < 0.001);
        assert_eq!(threads, 2597);
    }

    #[test]
    fn live_metrics_snapshot_smoke_test() {
        let snap = collect_metrics_snapshot().expect("collect_metrics_snapshot");
        assert!(snap.timestamp_ms > 0);
        assert!(!snap.cpu.per_core_usage.is_empty());
        assert!((0.0..=100.0).contains(&snap.cpu.total_usage_percent));
        assert!(snap.memory.total_bytes > 0);
        assert!(snap.memory.used_bytes <= snap.memory.total_bytes);
        assert!(snap.process_count > 0);
        assert!(snap.uptime_secs > 0);

        // Second consecutive tick should succeed immediately without sleeping and preserve invariants.
        let snap2 = collect_metrics_snapshot().expect("second collect_metrics_snapshot");
        assert!(snap2.timestamp_ms >= snap.timestamp_ms);
        assert_eq!(snap2.cpu.per_core_usage.len(), snap.cpu.per_core_usage.len());
        assert!((0.0..=100.0).contains(&snap2.cpu.total_usage_percent));
        println!(
            "[LIVE METRICS] cpu={:.1}% ({} cores, freq={:?} MHz, temp={:?} C) ram={}/{} MiB gpus={} ({:?}) disks={} mounts={} temps={} procs={} threads={}",
            snap2.cpu.total_usage_percent,
            snap2.cpu.per_core_usage.len(),
            snap2.cpu.frequency_mhz,
            snap2.cpu.temperature_c,
            snap2.memory.used_bytes / (1024 * 1024),
            snap2.memory.total_bytes / (1024 * 1024),
            snap2.gpus.len(),
            snap2.gpus.iter().map(|g| format!("{} [{}]", g.name, g.vendor)).collect::<Vec<_>>(),
            snap2.disks.len(),
            snap2.mounts.len(),
            snap2.temperatures.len(),
            snap2.process_count,
            snap2.thread_count,
        );
    }
}
