//! Safe Automation Center: SQLite CRUD, explicit user-triggered execution,
//! bounded output capture, audit logging, and optional systemd user timer helpers.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rusqlite::params;
use tauri::{AppHandle, Emitter};

use crate::core::audit::{record_audit_entry, redact_audit_text};
use crate::core::db::{now_ms, with_db};
use crate::error::{NexusError, NexusResult};
use crate::models::{
    AutomationAction, AutomationRunRecord, AutomationRunStatus, AutomationTask, AutomationTrigger,
    CreateAutomationTaskRequest, UpdateAutomationTaskRequest,
};
use crate::security::{
    is_protected_path, validate_allowed_binary, validate_unit_name, CommandRunner,
};
use crate::state::AppState;

pub const EVENT_AUTOMATION: &str = "nexus://automation-event";

const MAX_OUTPUT_BYTES: usize = 256 * 1024; // 256 KiB cap per run log
const DEFAULT_EXEC_TIMEOUT_SECS: u64 = 60;

const VALID_THRESHOLD_METRICS: &[&str] = &["cpu", "memory", "swap", "disk", "temperature"];
const VALID_THRESHOLD_OPERATORS: &[&str] = &[">", ">=", "<", "<="];

fn validate_task_name_and_desc(name: &str, description: &str) -> NexusResult<()> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 120 {
        return Err(NexusError::validation(
            "Automation task name must be between 1 and 120 characters",
        ));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(NexusError::validation(
            "Automation task name must not contain control characters",
        ));
    }
    if description.len() > 2000 {
        return Err(NexusError::validation(
            "Automation task description must be at most 2,000 characters",
        ));
    }
    Ok(())
}

fn validate_trigger(trigger: &AutomationTrigger) -> NexusResult<()> {
    match trigger {
        AutomationTrigger::Manual | AutomationTrigger::Startup => Ok(()),
        AutomationTrigger::Interval { every_minutes } => {
            if *every_minutes == 0 || *every_minutes > 43_200 {
                return Err(NexusError::validation(
                    "Interval trigger must be between 1 and 43,200 minutes",
                ));
            }
            Ok(())
        }
        AutomationTrigger::Schedule { cron_expr } => {
            let trimmed = cron_expr.trim();
            if trimmed.is_empty() || trimmed.len() > 128 {
                return Err(NexusError::validation(
                    "Schedule expression must be between 1 and 128 characters",
                ));
            }
            let valid = trimmed.chars().all(|c| {
                c.is_ascii_alphanumeric()
                    || matches!(c, ' ' | '*' | '/' | ',' | '-' | ':' | '.' | '~')
            });
            if !valid {
                return Err(NexusError::validation(
                    "Schedule expression contains disallowed characters",
                ));
            }
            Ok(())
        }
        AutomationTrigger::Threshold {
            metric,
            operator,
            value,
            duration_secs,
        } => {
            if !VALID_THRESHOLD_METRICS.contains(&metric.as_str()) {
                return Err(NexusError::validation_with_details(
                    "Unsupported threshold metric",
                    format!("Metric: '{metric}'"),
                ));
            }
            if !VALID_THRESHOLD_OPERATORS.contains(&operator.as_str()) {
                return Err(NexusError::validation_with_details(
                    "Unsupported threshold operator",
                    format!("Operator: '{operator}'"),
                ));
            }
            if !value.is_finite() {
                return Err(NexusError::validation("Threshold value must be finite"));
            }
            if *duration_secs == 0 || *duration_secs > 86_400 {
                return Err(NexusError::validation(
                    "Threshold duration must be between 1 and 86,400 seconds",
                ));
            }
            Ok(())
        }
    }
}

fn validate_action(action: &AutomationAction) -> NexusResult<bool> {
    match action {
        AutomationAction::RefreshPackages
        | AutomationAction::CleanupSafeCaches
        | AutomationAction::RunHealthCheck => Ok(false),
        AutomationAction::RestartService {
            service_name,
            scope,
        } => {
            validate_unit_name(service_name)?;
            match scope.as_str() {
                "user" => Ok(false),
                "system" => Ok(true),
                other => Err(NexusError::validation_with_details(
                    "Service scope must be 'user' or 'system'",
                    format!("Invalid scope: '{other}'"),
                )),
            }
        }
        AutomationAction::RunApprovedCommand { program, args } => {
            let basename = Path::new(program)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(program);
            if basename == "pkexec" {
                return Err(NexusError::policy_blocked(
                    "Direct 'pkexec' invocation is not permitted in custom automation commands",
                    "Use dedicated structured actions for privileged operations.",
                ));
            }
            validate_allowed_binary(program)?;
            if args.len() > 64 {
                return Err(NexusError::validation(
                    "Approved command may specify at most 64 arguments",
                ));
            }
            for arg in args {
                if arg.contains('\0') {
                    return Err(NexusError::validation(
                        "Command arguments must not contain null bytes",
                    ));
                }
            }
            Ok(false)
        }
    }
}

fn status_to_str(status: AutomationRunStatus) -> &'static str {
    match status {
        AutomationRunStatus::Running => "running",
        AutomationRunStatus::Succeeded => "succeeded",
        AutomationRunStatus::Failed => "failed",
        AutomationRunStatus::Cancelled => "cancelled",
    }
}

fn parse_status(raw: &str) -> AutomationRunStatus {
    match raw {
        "running" => AutomationRunStatus::Running,
        "succeeded" => AutomationRunStatus::Succeeded,
        "cancelled" => AutomationRunStatus::Cancelled,
        _ => AutomationRunStatus::Failed,
    }
}

fn map_task_row(row: &rusqlite::Row<'_>) -> NexusResult<AutomationTask> {
    let id: String = row.get(0)?;
    let name: String = row.get(1)?;
    let description: String = row.get(2)?;
    let enabled: i64 = row.get(3)?;
    let trigger_json: String = row.get(4)?;
    let action_json: String = row.get(5)?;
    let requires_elevation: i64 = row.get(6)?;
    let created_at_ms: i64 = row.get(7)?;
    let updated_at_ms: i64 = row.get(8)?;
    let last_run_at_ms: Option<i64> = row.get(9)?;
    let last_status_raw: Option<String> = row.get(10)?;

    let trigger: AutomationTrigger = serde_json::from_str(&trigger_json)?;
    let action: AutomationAction = serde_json::from_str(&action_json)?;

    Ok(AutomationTask {
        id,
        name,
        description,
        enabled: enabled != 0,
        trigger,
        action,
        requires_elevation: requires_elevation != 0,
        created_at_ms,
        updated_at_ms,
        last_run_at_ms,
        last_status: last_status_raw.as_deref().map(parse_status),
    })
}

fn get_task_by_id(state: &AppState, task_id: &str) -> NexusResult<AutomationTask> {
    with_db(state, |conn| {
        let mut stmt = conn.prepare(
            "SELECT id, name, description, enabled, trigger_json, action_json,
                    requires_elevation, created_at, updated_at, last_run_at, last_status
             FROM automation_tasks
             WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![task_id])?;
        let Some(row) = rows.next()? else {
            return Err(NexusError::not_found(format!(
                "Automation task '{task_id}' not found"
            )));
        };
        map_task_row(row)
    })
}

/// List all persisted automation tasks ordered by creation timestamp descending.
pub fn list_automation_tasks(state: &AppState) -> NexusResult<Vec<AutomationTask>> {
    with_db(state, |conn| {
        let mut stmt = conn.prepare(
            "SELECT id, name, description, enabled, trigger_json, action_json,
                    requires_elevation, created_at, updated_at, last_run_at, last_status
             FROM automation_tasks
             ORDER BY created_at DESC",
        )?;
        let mut rows = stmt.query([])?;
        let mut tasks = Vec::new();
        while let Some(row) = rows.next()? {
            tasks.push(map_task_row(row)?);
        }
        Ok(tasks)
    })
}

/// Validate and create a new automation task in SQLite.
pub fn create_automation_task(
    state: &AppState,
    request: CreateAutomationTaskRequest,
) -> NexusResult<AutomationTask> {
    validate_task_name_and_desc(&request.name, &request.description)?;
    validate_trigger(&request.trigger)?;
    let requires_elevation = validate_action(&request.action)?;

    let id = uuid::Uuid::new_v4().to_string();
    let now = now_ms();
    let trigger_json = serde_json::to_string(&request.trigger)?;
    let action_json = serde_json::to_string(&request.action)?;

    let task = AutomationTask {
        id: id.clone(),
        name: request.name.trim().to_string(),
        description: request.description.trim().to_string(),
        enabled: request.enabled,
        trigger: request.trigger,
        action: request.action,
        requires_elevation,
        created_at_ms: now,
        updated_at_ms: now,
        last_run_at_ms: None,
        last_status: None,
    };

    with_db(state, |conn| {
        conn.execute(
            "INSERT INTO automation_tasks (
                id, name, description, enabled, trigger_json, action_json,
                requires_elevation, created_at, updated_at, last_run_at, last_status
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, NULL)",
            params![
                task.id,
                task.name,
                task.description,
                if task.enabled { 1i64 } else { 0i64 },
                trigger_json,
                action_json,
                if task.requires_elevation { 1i64 } else { 0i64 },
                task.created_at_ms,
                task.updated_at_ms,
            ],
        )?;
        Ok(())
    })?;

    record_audit_entry(
        state,
        "automation",
        "create_task",
        &task.id,
        false,
        "success",
        Some(&format!("name={}", task.name)),
    );

    Ok(task)
}

/// Validate and update an existing automation task in SQLite.
pub fn update_automation_task(
    state: &AppState,
    request: UpdateAutomationTaskRequest,
) -> NexusResult<AutomationTask> {
    let mut existing = get_task_by_id(state, &request.id)?;

    if let Some(name) = request.name {
        existing.name = name.trim().to_string();
    }
    if let Some(description) = request.description {
        existing.description = description.trim().to_string();
    }
    if let Some(enabled) = request.enabled {
        existing.enabled = enabled;
    }
    if let Some(trigger) = request.trigger {
        existing.trigger = trigger;
    }
    if let Some(action) = request.action {
        existing.action = action;
    }

    validate_task_name_and_desc(&existing.name, &existing.description)?;
    validate_trigger(&existing.trigger)?;
    existing.requires_elevation = validate_action(&existing.action)?;
    existing.updated_at_ms = now_ms();

    let trigger_json = serde_json::to_string(&existing.trigger)?;
    let action_json = serde_json::to_string(&existing.action)?;

    with_db(state, |conn| {
        conn.execute(
            "UPDATE automation_tasks
             SET name = ?2,
                 description = ?3,
                 enabled = ?4,
                 trigger_json = ?5,
                 action_json = ?6,
                 requires_elevation = ?7,
                 updated_at = ?8
             WHERE id = ?1",
            params![
                existing.id,
                existing.name,
                existing.description,
                if existing.enabled { 1i64 } else { 0i64 },
                trigger_json,
                action_json,
                if existing.requires_elevation { 1i64 } else { 0i64 },
                existing.updated_at_ms,
            ],
        )?;
        Ok(())
    })?;

    record_audit_entry(
        state,
        "automation",
        "update_task",
        &existing.id,
        false,
        "success",
        Some(&format!("name={}, enabled={}", existing.name, existing.enabled)),
    );

    Ok(existing)
}

/// Delete an automation task and cascade-remove its execution history.
pub fn delete_automation_task(state: &AppState, task_id: String) -> NexusResult<()> {
    let deleted = with_db(state, |conn| {
        let count = conn.execute(
            "DELETE FROM automation_tasks WHERE id = ?1",
            params![task_id],
        )?;
        Ok(count)
    })?;

    if deleted == 0 {
        return Err(NexusError::not_found(format!(
            "Automation task '{task_id}' not found"
        )));
    }

    record_audit_entry(
        state,
        "automation",
        "delete_task",
        &task_id,
        false,
        "success",
        None,
    );

    Ok(())
}

/// List historical automation run records, optionally filtered by `task_id`.
pub fn list_automation_runs(
    state: &AppState,
    task_id: Option<String>,
    limit: Option<u32>,
) -> NexusResult<Vec<AutomationRunRecord>> {
    let clamped_limit = i64::from(limit.unwrap_or(50).clamp(1, 500));
    let filter_id = task_id
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty());

    with_db(state, |conn| {
        let mut out = Vec::new();
        if let Some(ref tid) = filter_id {
            let mut stmt = conn.prepare(
                "SELECT r.id, r.task_id, COALESCE(t.name, r.task_id), r.started_at,
                        r.finished_at, r.status, r.summary, r.output_log
                 FROM automation_runs r
                 LEFT JOIN automation_tasks t ON t.id = r.task_id
                 WHERE r.task_id = ?1
                 ORDER BY r.started_at DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![tid, clamped_limit], map_run_row)?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT r.id, r.task_id, COALESCE(t.name, r.task_id), r.started_at,
                        r.finished_at, r.status, r.summary, r.output_log
                 FROM automation_runs r
                 LEFT JOIN automation_tasks t ON t.id = r.task_id
                 ORDER BY r.started_at DESC
                 LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![clamped_limit], map_run_row)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    })
}

fn map_run_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AutomationRunRecord> {
    let status_raw: String = row.get(5)?;
    Ok(AutomationRunRecord {
        id: row.get(0)?,
        task_id: row.get(1)?,
        task_name: row.get(2)?,
        started_at_ms: row.get(3)?,
        finished_at_ms: row.get(4)?,
        status: parse_status(&status_raw),
        summary: row.get(6)?,
        output_log: row.get(7)?,
    })
}

/// Explicitly execute an automation task on user request, persist its run record,
/// record an audit entry, and emit `nexus://automation-event`.
pub async fn run_automation_task_now(
    app_handle: Option<AppHandle>,
    state: &AppState,
    task_id: String,
) -> NexusResult<AutomationRunRecord> {
    let task = get_task_by_id(state, &task_id)?;
    let settings = state.current_settings();

    // Enforce user security preference for custom allowlisted commands.
    if let AutomationAction::RunApprovedCommand { ref program, .. } = task.action {
        if !settings.security.allow_custom_automation_commands {
            record_audit_entry(
                state,
                "automation",
                "run_task",
                &task.id,
                false,
                "denied",
                Some(&format!(
                    "Custom automation command '{program}' blocked: allowCustomAutomationCommands is disabled"
                )),
            );
            return Err(NexusError::policy_blocked(
                "Custom automation commands are disabled in Security Settings",
                "Enable 'Allow custom automation commands' in Settings to execute allowlisted commands.",
            ));
        }
    }

    let run_id = uuid::Uuid::new_v4().to_string();
    let started_at_ms = now_ms();

    let running_record = AutomationRunRecord {
        id: run_id.clone(),
        task_id: task.id.clone(),
        task_name: task.name.clone(),
        started_at_ms,
        finished_at_ms: None,
        status: AutomationRunStatus::Running,
        summary: format!("Executing '{}'", task.name),
        output_log: String::new(),
    };

    with_db(state, |conn| {
        conn.execute(
            "INSERT INTO automation_runs (id, task_id, started_at, finished_at, status, summary, output_log)
             VALUES (?1, ?2, ?3, NULL, 'running', ?4, '')",
            params![
                running_record.id,
                running_record.task_id,
                running_record.started_at_ms,
                running_record.summary,
            ],
        )?;
        Ok(())
    })?;

    if let Some(ref app) = app_handle {
        let _ = app.emit(EVENT_AUTOMATION, &running_record);
    }

    let action = task.action.clone();
    let db_ready = state.is_db_ready();
    let outcome = tokio::task::spawn_blocking(move || execute_action_sync(&action, db_ready))
        .await
        .map_err(|err| NexusError::internal(format!("Automation worker failed: {err}")))?;

    let finished_at_ms = now_ms();
    let duration_ms = finished_at_ms.saturating_sub(started_at_ms);

    let (status, summary, output_log, audit_outcome) = match outcome {
        Ok(exec) => {
            let final_status = if exec.succeeded {
                AutomationRunStatus::Succeeded
            } else {
                AutomationRunStatus::Failed
            };
            let audit_str = if exec.succeeded { "success" } else { "failed" };
            (
                final_status,
                format!("{} ({duration_ms} ms)", exec.summary),
                redact_audit_text(&exec.output_log),
                audit_str,
            )
        }
        Err(err) => (
            AutomationRunStatus::Failed,
            format!("Execution error: {} ({duration_ms} ms)", err.message_str()),
            redact_audit_text(err.details_str().unwrap_or(err.message_str())),
            "failed",
        ),
    };

    let final_record = AutomationRunRecord {
        id: run_id.clone(),
        task_id: task.id.clone(),
        task_name: task.name.clone(),
        started_at_ms,
        finished_at_ms: Some(finished_at_ms),
        status,
        summary: summary.clone(),
        output_log: output_log.clone(),
    };

    with_db(state, |conn| {
        conn.execute(
            "UPDATE automation_runs
             SET finished_at = ?2, status = ?3, summary = ?4, output_log = ?5
             WHERE id = ?1",
            params![
                final_record.id,
                finished_at_ms,
                status_to_str(status),
                summary,
                output_log,
            ],
        )?;
        conn.execute(
            "UPDATE automation_tasks
             SET last_run_at = ?2, last_status = ?3, updated_at = ?2
             WHERE id = ?1",
            params![task.id, finished_at_ms, status_to_str(status)],
        )?;
        Ok(())
    })?;

    record_audit_entry(
        state,
        "automation",
        "run_task",
        &task.id,
        task.requires_elevation,
        audit_outcome,
        Some(&format!("name={}, summary={}", task.name, final_record.summary)),
    );

    if let Some(ref app) = app_handle {
        let _ = app.emit(EVENT_AUTOMATION, &final_record);
    }

    Ok(final_record)
}

struct ActionExecOutput {
    succeeded: bool,
    summary: String,
    output_log: String,
}

fn execute_action_sync(action: &AutomationAction, db_ready: bool) -> NexusResult<ActionExecOutput> {
    match action {
        AutomationAction::RunHealthCheck => Ok(run_health_check(db_ready)),
        AutomationAction::RefreshPackages => Ok(run_refresh_packages_check()),
        AutomationAction::CleanupSafeCaches => run_safe_thumbnail_cache_cleanup(),
        AutomationAction::RestartService {
            service_name,
            scope,
        } => {
            validate_unit_name(service_name)?;
            let (program, args) = match scope.as_str() {
                "user" => (
                    "systemctl",
                    vec![
                        "--user".to_string(),
                        "restart".to_string(),
                        service_name.clone(),
                    ],
                ),
                "system" => (
                    "pkexec",
                    vec![
                        "systemctl".to_string(),
                        "restart".to_string(),
                        service_name.clone(),
                    ],
                ),
                _ => {
                    return Err(NexusError::validation(
                        "Service scope must be 'user' or 'system'",
                    ))
                }
            };
            run_bounded_command(program, &args, DEFAULT_EXEC_TIMEOUT_SECS)
        }
        AutomationAction::RunApprovedCommand { program, args } => {
            validate_allowed_binary(program)?;
            run_bounded_command(program, args, DEFAULT_EXEC_TIMEOUT_SECS)
        }
    }
}

fn run_bounded_command(
    program: &str,
    args: &[String],
    timeout_secs: u64,
) -> NexusResult<ActionExecOutput> {
    let spec = crate::security::SafeCommandSpec::new(program, args.to_vec(), false)?
        .with_timeout(Some(timeout_secs));
    let runner = crate::security::SystemCommandRunner::with_max_output_bytes(MAX_OUTPUT_BYTES);
    match runner.run(&spec) {
        Ok(out) => {
            let mut combined = String::new();
            if !out.stdout.is_empty() {
                combined.push_str(&out.stdout);
            }
            if !out.stderr.is_empty() {
                if !combined.is_empty() && !combined.ends_with('\n') {
                    combined.push('\n');
                }
                combined.push_str("[stderr]\n");
                combined.push_str(&out.stderr);
            }
            let succeeded = out.exit_code == Some(0);
            let summary = match out.exit_code {
                Some(0) => format!("Command '{program}' completed with exit code 0"),
                Some(code) => format!("Command '{program}' exited with status {code}"),
                None => format!("Command '{program}' terminated by signal"),
            };
            Ok(ActionExecOutput {
                succeeded,
                summary,
                output_log: combined,
            })
        }
        Err(NexusError::Timeout { message }) => Ok(ActionExecOutput {
            succeeded: false,
            summary: format!("Command '{program}' timed out after {timeout_secs}s"),
            output_log: message,
        }),
        Err(err) => Err(err),
    }
}

fn run_health_check(db_ready: bool) -> ActionExecOutput {
    let mut lines = Vec::new();
    let mut warnings = 0u32;

    lines.push(format!(
        "SQLite database: {}",
        if db_ready { "ready (WAL)" } else { "unavailable" }
    ));

    if let Ok(loadavg) = std::fs::read_to_string("/proc/loadavg") {
        let parts: Vec<&str> = loadavg.split_whitespace().take(3).collect();
        if !parts.is_empty() {
            lines.push(format!("Load average (1m/5m/15m): {}", parts.join(" ")));
        }
    }

    if let Ok(meminfo) = std::fs::read_to_string("/proc/meminfo") {
        let mut total_kb = 0u64;
        let mut avail_kb = 0u64;
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                total_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                avail_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
            }
        }
        if total_kb > 0 {
            let used_pct = ((total_kb.saturating_sub(avail_kb)) as f64 / total_kb as f64) * 100.0;
            lines.push(format!(
                "Memory utilization: {:.1}% ({} MiB available / {} MiB total)",
                used_pct,
                avail_kb / 1024,
                total_kb / 1024
            ));
            if used_pct >= 92.0 {
                warnings += 1;
            }
        }
    }

    if let Some((used_pct, avail_gib)) = root_disk_usage() {
        lines.push(format!(
            "Root filesystem (/): {:.1}% used ({:.1} GiB available)",
            used_pct, avail_gib
        ));
        if used_pct >= 95.0 {
            warnings += 1;
        }
    }

    if Path::new("/run/systemd/system").exists() {
        if let Ok(out) = run_bounded_command(
            "systemctl",
            &[
                "--failed".to_string(),
                "--no-pager".to_string(),
                "--no-legend".to_string(),
            ],
            10,
        ) {
            let failed_units: Vec<&str> = out
                .output_log
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with("[stderr]"))
                .collect();
            lines.push(format!("Failed systemd units: {}", failed_units.len()));
            for unit in failed_units.iter().take(10) {
                lines.push(format!("  - {unit}"));
            }
            if !failed_units.is_empty() {
                warnings += 1;
            }
        }
    }

    let summary = if warnings == 0 {
        "System health check passed with no warnings".to_string()
    } else {
        format!("System health check completed with {warnings} warning(s)")
    };

    ActionExecOutput {
        succeeded: true,
        summary,
        output_log: lines.join("\n"),
    }
}

fn root_disk_usage() -> Option<(f64, f64)> {
    #[cfg(unix)]
    {
        let c_path = std::ffi::CString::new("/").ok()?;
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
        if rc != 0 || stat.f_blocks == 0 {
            return None;
        }
        let frsize = if stat.f_frsize > 0 {
            stat.f_frsize as f64
        } else {
            stat.f_bsize as f64
        };
        let total = stat.f_blocks as f64 * frsize;
        let avail = stat.f_bavail as f64 * frsize;
        let used_pct = ((total - avail).max(0.0) / total) * 100.0;
        let avail_gib = avail / (1024.0 * 1024.0 * 1024.0);
        Some((used_pct, avail_gib))
    }
    #[cfg(not(unix))]
    {
        None
    }
}

fn command_exists(binary: &str) -> bool {
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let candidate = dir.join(binary);
            if candidate.is_file() {
                return true;
            }
        }
    }
    false
}

fn run_refresh_packages_check() -> ActionExecOutput {
    let mut reports = Vec::new();

    if command_exists("checkupdates") {
        if let Ok(res) = run_bounded_command("checkupdates", &[], 30) {
            let count = res
                .output_log
                .lines()
                .filter(|l| !l.trim().is_empty() && !l.starts_with("[stderr]"))
                .count();
            reports.push(format!("pacman (checkupdates): {count} pending update(s)"));
        }
    } else if command_exists("pacman") {
        if let Ok(res) = run_bounded_command("pacman", &["-Qu".to_string()], 20) {
            let count = res
                .output_log
                .lines()
                .filter(|l| !l.trim().is_empty() && !l.starts_with("[stderr]"))
                .count();
            reports.push(format!("pacman: {count} pending update(s)"));
        }
    }

    if command_exists("flatpak") {
        if let Ok(res) = run_bounded_command(
            "flatpak",
            &[
                "remote-ls".to_string(),
                "--updates".to_string(),
                "--columns=application".to_string(),
            ],
            30,
        ) {
            let count = res
                .output_log
                .lines()
                .filter(|l| !l.trim().is_empty() && !l.starts_with("[stderr]"))
                .count();
            reports.push(format!("flatpak: {count} pending update(s)"));
        }
    }

    if reports.is_empty() {
        return ActionExecOutput {
            succeeded: true,
            summary: "No supported non-destructive update checkers detected on PATH".to_string(),
            output_log: "Checked: checkupdates, pacman, flatpak.".to_string(),
        };
    }

    ActionExecOutput {
        succeeded: true,
        summary: format!("Checked {} package source(s)", reports.len()),
        output_log: reports.join("\n"),
    }
}

fn run_safe_thumbnail_cache_cleanup() -> NexusResult<ActionExecOutput> {
    let Some(cache_dir) = dirs::cache_dir() else {
        return Ok(ActionExecOutput {
            succeeded: true,
            summary: "User cache directory not configured; nothing cleaned".to_string(),
            output_log: String::new(),
        });
    };

    let thumbs_dir = cache_dir.join("thumbnails");
    if !thumbs_dir.exists() {
        return Ok(ActionExecOutput {
            succeeded: true,
            summary: "Thumbnail cache directory does not exist; 0 bytes freed".to_string(),
            output_log: format!("Checked {}", thumbs_dir.display()),
        });
    }

    let canonical_root = std::fs::canonicalize(&thumbs_dir)?;
    if is_protected_path(&canonical_root) {
        return Err(NexusError::policy_blocked(
            "Refusing to clean protected path",
            canonical_root.to_string_lossy().into_owned(),
        ));
    }

    let mut files_removed = 0u64;
    let mut bytes_freed = 0u64;
    clean_files_inside_dir(
        &canonical_root,
        &canonical_root,
        0,
        &mut files_removed,
        &mut bytes_freed,
    );

    Ok(ActionExecOutput {
        succeeded: true,
        summary: format!(
            "Removed {files_removed} thumbnail cache file(s), freed {bytes_freed} bytes"
        ),
        output_log: format!(
            "Target: {}\nFiles removed: {}\nBytes freed: {}",
            canonical_root.display(),
            files_removed,
            bytes_freed
        ),
    })
}

fn clean_files_inside_dir(
    root: &Path,
    dir: &Path,
    depth: u8,
    files_removed: &mut u64,
    bytes_freed: &mut u64,
) {
    if depth > 3 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path: PathBuf = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            clean_files_inside_dir(root, &path, depth + 1, files_removed, bytes_freed);
        } else if meta.is_file() && path.starts_with(root) {
            let len = meta.len();
            if std::fs::remove_file(&path).is_ok() {
                *files_removed += 1;
                *bytes_freed = bytes_freed.saturating_add(len);
            }
        }
    }
}

/// Check honestly whether `systemctl --user` is available in the current session.
pub fn is_systemd_user_available() -> bool {
    if !command_exists("systemctl") {
        return false;
    }
    Command::new("systemctl")
        .args(["--user", "is-system-running"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.code().is_some())
        .unwrap_or(false)
}

/// Render an inspectable preview of a systemd user `.timer` unit for scheduled tasks.
/// Never writes or enables units automatically without explicit user action.
pub fn render_systemd_user_timer_preview(task: &AutomationTask) -> Option<String> {
    let schedule_line = match &task.trigger {
        AutomationTrigger::Interval { every_minutes } => {
            format!("OnUnitActiveSec={every_minutes}min")
        }
        AutomationTrigger::Schedule { cron_expr } => {
            format!("OnCalendar={}", cron_expr.trim())
        }
        _ => return None,
    };

    Some(format!(
        "[Unit]\nDescription=NEXUS Automation Timer: {}\n\n[Timer]\n{schedule_line}\nPersistent=false\n\n[Install]\nWantedBy=timers.target\n",
        task.name
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::init_in_memory_db_in_state;

    fn test_state() -> AppState {
        let state = AppState::new();
        init_in_memory_db_in_state(&state).expect("init in-memory db");
        state
    }

    #[test]
    fn crud_lifecycle_and_validation_work() {
        let state = test_state();

        // Reject shell binaries in RunApprovedCommand.
        let bad = create_automation_task(
            &state,
            CreateAutomationTaskRequest {
                name: "Bad Shell Task".to_string(),
                description: "must be blocked".to_string(),
                enabled: true,
                trigger: AutomationTrigger::Manual,
                action: AutomationAction::RunApprovedCommand {
                    program: "sh".to_string(),
                    args: vec!["-c".to_string(), "id".to_string()],
                },
            },
        );
        assert!(bad.is_err());

        // Create valid health check task.
        let created = create_automation_task(
            &state,
            CreateAutomationTaskRequest {
                name: "Morning Health Check".to_string(),
                description: "Checks load, RAM, disk, and systemd".to_string(),
                enabled: true,
                trigger: AutomationTrigger::Interval { every_minutes: 60 },
                action: AutomationAction::RunHealthCheck,
            },
        )
        .expect("create valid task");

        assert_eq!(created.name, "Morning Health Check");
        assert!(!created.requires_elevation);
        assert!(render_systemd_user_timer_preview(&created)
            .expect("timer preview")
            .contains("OnUnitActiveSec=60min"));

        let listed = list_automation_tasks(&state).expect("list tasks");
        assert_eq!(listed.len(), 1);

        let updated = update_automation_task(
            &state,
            UpdateAutomationTaskRequest {
                id: created.id.clone(),
                name: Some("Updated Health Check".to_string()),
                description: None,
                enabled: Some(false),
                trigger: None,
                action: None,
            },
        )
        .expect("update task");
        assert_eq!(updated.name, "Updated Health Check");
        assert!(!updated.enabled);

        delete_automation_task(&state, created.id).expect("delete task");
        assert!(list_automation_tasks(&state).expect("list empty").is_empty());
    }

    #[tokio::test]
    async fn executes_health_check_and_enforces_custom_command_policy() {
        let state = test_state();

        let health_task = create_automation_task(
            &state,
            CreateAutomationTaskRequest {
                name: "Live Health Check".to_string(),
                description: "Read-only Linux check".to_string(),
                enabled: true,
                trigger: AutomationTrigger::Manual,
                action: AutomationAction::RunHealthCheck,
            },
        )
        .expect("create health task");

        let run = run_automation_task_now(None, &state, health_task.id.clone())
            .await
            .expect("run health check");
        assert_eq!(run.status, AutomationRunStatus::Succeeded);
        assert!(run.finished_at_ms.is_some());
        assert!(run.output_log.contains("SQLite database"));

        let runs = list_automation_runs(&state, Some(health_task.id.clone()), Some(10))
            .expect("list runs");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].id, run.id);

        // Create approved command task; must be blocked while allow_custom_automation_commands is false.
        let cmd_task = create_automation_task(
            &state,
            CreateAutomationTaskRequest {
                name: "Check IP version".to_string(),
                description: "Allowlisted read-only command".to_string(),
                enabled: true,
                trigger: AutomationTrigger::Manual,
                action: AutomationAction::RunApprovedCommand {
                    program: "ip".to_string(),
                    args: vec!["-V".to_string()],
                },
            },
        )
        .expect("create approved command task");

        let denied = run_automation_task_now(None, &state, cmd_task.id.clone()).await;
        assert!(denied.is_err());

        // Enable allow_custom_automation_commands and re-run cleanly.
        {
            let mut guard = state.settings.write().expect("lock settings");
            guard.security.allow_custom_automation_commands = true;
        }
        let allowed_run = run_automation_task_now(None, &state, cmd_task.id.clone())
            .await
            .expect("run approved command");
        assert_eq!(allowed_run.status, AutomationRunStatus::Succeeded);

        // Verify foreign-key ON DELETE CASCADE removes runs when parent task is deleted.
        delete_automation_task(&state, health_task.id.clone()).expect("delete health task");
        let runs_after_delete =
            list_automation_runs(&state, Some(health_task.id), Some(10)).expect("list runs");
        assert!(runs_after_delete.is_empty());
    }
}
