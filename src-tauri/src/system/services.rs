//! `systemd` service manager and `journalctl` log reader.
//!
//! - Detects whether `systemd` is active (`/run/systemd/system` + `systemctl` on `PATH`)
//!   and returns honest empty/unsupported states rather than crashing on non-systemd hosts.
//! - Distinguishes `System` vs `User` scope cleanly.
//! - Runs every `systemctl`, `pkexec`, and `journalctl` invocation strictly via `argv`
//!   after unit name validation via `crate::security::validate_unit_name`.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use crate::error::{NexusError, NexusResult};
use crate::models::{
    ServiceAction, ServiceLogEntry, ServiceLogsRequest, ServiceLogsResponse, ServiceScope,
    ServiceUnitDetail, ServiceUnitInfo,
};
use crate::security::validate_unit_name;

use super::{run_command_bounded, which_in_path, DEFAULT_MAX_OUTPUT_BYTES};

/// Essential system-level services flagged in the UI so users get explicit warnings before stopping.
const ESSENTIAL_SYSTEM_SERVICES: &[&str] = &[
    "systemd-journald.service",
    "systemd-udevd.service",
    "systemd-logind.service",
    "systemd-networkd.service",
    "systemd-resolved.service",
    "systemd-timesyncd.service",
    "systemd-homed.service",
    "systemd-machined.service",
    "dbus.service",
    "dbus-broker.service",
    "polkit.service",
    "NetworkManager.service",
    "gdm.service",
    "sddm.service",
    "lightdm.service",
    "ly.service",
    "sshd.service",
    "getty@tty1.service",
];

/// Returns `true` when `systemd` is PID 1 / active on this host and `systemctl` is on `PATH`.
pub fn is_systemd_active() -> bool {
    Path::new("/run/systemd/system").is_dir() && which_in_path("systemctl").is_some()
}

pub fn is_essential_service(name: &str, scope: ServiceScope) -> bool {
    if scope != ServiceScope::System {
        return false;
    }
    ESSENTIAL_SYSTEM_SERVICES
        .iter()
        .any(|s| s.eq_ignore_ascii_case(name))
}

fn normalize_service_unit(name: &str) -> NexusResult<String> {
    let trimmed = name.trim();
    validate_unit_name(trimmed)?;
    if trimmed.contains('.') {
        Ok(trimmed.to_string())
    } else {
        Ok(format!("{trimmed}.service"))
    }
}

/// List all systemd service units for the requested scope (`System` or `User`).
/// Returns an honest empty list if systemd is not active on the host.
pub fn list_services(scope: ServiceScope) -> NexusResult<Vec<ServiceUnitInfo>> {
    if !is_systemd_active() {
        return Ok(Vec::new());
    }

    let mut units_args: Vec<&str> = Vec::new();
    let mut files_args: Vec<&str> = Vec::new();
    if scope == ServiceScope::User {
        units_args.push("--user");
        files_args.push("--user");
    }
    units_args.extend_from_slice(&[
        "list-units",
        "--type=service",
        "--all",
        "--no-pager",
        "--no-legend",
        "--plain",
    ]);
    files_args.extend_from_slice(&[
        "list-unit-files",
        "--type=service",
        "--no-pager",
        "--no-legend",
        "--plain",
    ]);

    let units_out = run_command_bounded(
        "systemctl",
        &units_args,
        Duration::from_secs(10),
        DEFAULT_MAX_OUTPUT_BYTES,
    )?;

    if units_out.exit_code != Some(0) {
        let stderr = units_out.stderr.trim();
        // User bus may be absent in headless/container shells; return honest empty state.
        if scope == ServiceScope::User
            && (stderr.contains("Failed to connect to bus")
                || stderr.contains("No medium found")
                || stderr.contains("not been booted with systemd"))
        {
            return Ok(Vec::new());
        }
        return Err(NexusError::command_failed(
            "Failed to query systemd units",
            (!stderr.is_empty()).then(|| stderr.to_string()),
        ));
    }

    let files_stdout = run_command_bounded(
        "systemctl",
        &files_args,
        Duration::from_secs(10),
        DEFAULT_MAX_OUTPUT_BYTES,
    )
    .ok()
    .filter(|out| out.exit_code == Some(0))
    .map(|out| out.stdout)
    .unwrap_or_default();

    let mut services = merge_systemctl_lists(&units_out.stdout, &files_stdout, scope);

    // Best-effort single batched enrichment of active units (MainPID, Memory, CPU, FragmentPath).
    let active_names: Vec<String> = services
        .iter()
        .filter(|u| u.active_state == "active" || u.active_state == "activating")
        .take(200)
        .map(|u| u.name.clone())
        .collect();

    if !active_names.is_empty() {
        let mut show_args: Vec<String> = Vec::with_capacity(active_names.len() + 6);
        if scope == ServiceScope::User {
            show_args.push("--user".to_string());
        }
        show_args.push("show".to_string());
        show_args.push("--no-pager".to_string());
        show_args.push(
            "--property=Id,MainPID,MemoryCurrent,CPUUsageNSec,ActiveEnterTimestamp,FragmentPath"
                .to_string(),
        );
        show_args.push("--".to_string());
        show_args.extend(active_names);

        let arg_refs: Vec<&str> = show_args.iter().map(String::as_str).collect();
        if let Ok(out) = run_command_bounded(
            "systemctl",
            &arg_refs,
            Duration::from_secs(8),
            DEFAULT_MAX_OUTPUT_BYTES,
        ) {
            if out.exit_code == Some(0) {
                let enriched = parse_systemctl_show_blocks(&out.stdout);
                for svc in &mut services {
                    if let Some(props) = enriched.get(&svc.name) {
                        svc.main_pid = parse_systemd_pid(props.get("MainPID"));
                        svc.memory_bytes = parse_systemd_u64_optional(props.get("MemoryCurrent"));
                        svc.cpu_usage_nsec = parse_systemd_u64_optional(props.get("CPUUsageNSec"));
                        svc.active_enter_timestamp =
                            non_empty_prop(props.get("ActiveEnterTimestamp"));
                        svc.fragment_path = non_empty_prop(props.get("FragmentPath"));
                    }
                }
            }
        }
    }

    services.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(services)
}

/// Pure parser merging `systemctl list-units` and `systemctl list-unit-files` output.
pub fn merge_systemctl_lists(
    list_units_stdout: &str,
    list_unit_files_stdout: &str,
    scope: ServiceScope,
) -> Vec<ServiceUnitInfo> {
    let mut unit_file_states: HashMap<String, String> = HashMap::new();
    for line in list_unit_files_stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut cols = trimmed.split_whitespace();
        let Some(unit_name) = cols.next() else {
            continue;
        };
        let Some(state) = cols.next() else {
            continue;
        };
        // Skip template unit files like `getty@.service` unless also instantiated.
        if unit_name.ends_with(".service") {
            unit_file_states.insert(unit_name.to_string(), state.to_string());
        }
    }

    let mut by_name: HashMap<String, ServiceUnitInfo> = HashMap::new();

    for line in list_units_stdout.lines() {
        let trimmed = line
            .trim()
            .trim_start_matches('●')
            .trim_start_matches('*')
            .trim_start();
        if trimmed.is_empty() {
            continue;
        }
        let Some(name) = trimmed.split_whitespace().next().filter(|s| !s.is_empty()) else {
            continue;
        };
        let rest_after_name = trimmed[name.len()..].trim_start();
        let mut cols = rest_after_name.split_whitespace();
        let Some(load_state) = cols.next() else {
            continue;
        };
        let Some(active_state) = cols.next() else {
            continue;
        };
        let Some(sub_state) = cols.next() else {
            continue;
        };

        // Description is everything after the 4th column.
        let description = extract_fifth_column(trimmed);
        let unit_file_state = unit_file_states
            .get(name)
            .cloned()
            .unwrap_or_else(|| "unknown".to_string());
        let enabled = unit_file_state == "enabled" || unit_file_state == "enabled-runtime";

        by_name.insert(
            name.to_string(),
            ServiceUnitInfo {
                name: name.to_string(),
                description,
                scope,
                load_state: load_state.to_string(),
                active_state: active_state.to_string(),
                sub_state: sub_state.to_string(),
                unit_file_state,
                enabled,
                main_pid: None,
                memory_bytes: None,
                cpu_usage_nsec: None,
                active_enter_timestamp: None,
                fragment_path: None,
                is_essential: is_essential_service(name, scope),
            },
        );
    }

    // Add inactive/unloaded unit files that didn't appear in `list-units --all`.
    for (unit_name, file_state) in unit_file_states {
        if unit_name.contains("@.") {
            continue;
        }
        by_name.entry(unit_name.clone()).or_insert_with(|| {
            let enabled = file_state == "enabled" || file_state == "enabled-runtime";
            ServiceUnitInfo {
                is_essential: is_essential_service(&unit_name, scope),
                name: unit_name,
                description: String::new(),
                scope,
                load_state: "loaded".to_string(),
                active_state: "inactive".to_string(),
                sub_state: "dead".to_string(),
                unit_file_state: file_state,
                enabled,
                main_pid: None,
                memory_bytes: None,
                cpu_usage_nsec: None,
                active_enter_timestamp: None,
                fragment_path: None,
            }
        });
    }

    by_name.into_values().collect()
}

fn extract_fifth_column(line: &str) -> String {
    let mut in_word = false;
    let mut word_count = 0usize;

    for (idx, ch) in line.char_indices() {
        if ch.is_whitespace() {
            in_word = false;
        } else if !in_word {
            word_count += 1;
            in_word = true;
            if word_count == 5 {
                return line[idx..].trim().to_string();
            }
        }
    }
    String::new()
}

/// Inspect full systemd properties and dependencies for a single service unit.
pub fn get_service_detail(name: &str, scope: ServiceScope) -> NexusResult<ServiceUnitDetail> {
    let unit = normalize_service_unit(name)?;
    if !is_systemd_active() {
        return Err(NexusError::command_failed(
            "systemd is not active on this host",
            Some("`/run/systemd/system` was not detected.".to_string()),
        ));
    }

    let mut args: Vec<&str> = Vec::new();
    if scope == ServiceScope::User {
        args.push("--user");
    }
    args.extend_from_slice(&["show", "--no-pager", "--", &unit]);

    let out = run_command_bounded(
        "systemctl",
        &args,
        Duration::from_secs(10),
        DEFAULT_MAX_OUTPUT_BYTES,
    )?;

    if out.exit_code != Some(0) {
        return Err(NexusError::command_failed(
            format!("Failed to inspect service '{unit}'"),
            (!out.stderr.trim().is_empty()).then(|| out.stderr.trim().to_string()),
        ));
    }

    let props = parse_systemctl_show_kv(&out.stdout);
    let load_state = props
        .get("LoadState")
        .cloned()
        .unwrap_or_else(|| "unknown".to_string());
    let fragment_path = non_empty_prop(props.get("FragmentPath"));

    if load_state == "not-found" && fragment_path.is_none() {
        return Err(NexusError::not_found(format!(
            "systemd service '{unit}' not found"
        )));
    }

    Ok(build_service_detail_from_props(&unit, scope, &props))
}

/// Parse `systemctl show` single-unit key=value output.
pub fn parse_systemctl_show_kv(stdout: &str) -> HashMap<String, String> {
    let mut props = HashMap::new();
    for line in stdout.lines() {
        if let Some((k, v)) = line.split_once('=') {
            props.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    props
}

fn parse_systemctl_show_blocks(stdout: &str) -> HashMap<String, HashMap<String, String>> {
    let mut by_id = HashMap::new();
    for block in stdout.split("\n\n") {
        let kv = parse_systemctl_show_kv(block);
        if let Some(id) = kv.get("Id").cloned() {
            by_id.insert(id, kv);
        }
    }
    by_id
}

fn build_service_detail_from_props(
    unit_fallback: &str,
    scope: ServiceScope,
    props: &HashMap<String, String>,
) -> ServiceUnitDetail {
    let name = props
        .get("Id")
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| unit_fallback.to_string());
    let unit_file_state = props
        .get("UnitFileState")
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| "unknown".to_string());
    let enabled = unit_file_state == "enabled" || unit_file_state == "enabled-runtime";

    let unit = ServiceUnitInfo {
        is_essential: is_essential_service(&name, scope),
        name,
        description: props.get("Description").cloned().unwrap_or_default(),
        scope,
        load_state: props
            .get("LoadState")
            .cloned()
            .unwrap_or_else(|| "unknown".to_string()),
        active_state: props
            .get("ActiveState")
            .cloned()
            .unwrap_or_else(|| "unknown".to_string()),
        sub_state: props
            .get("SubState")
            .cloned()
            .unwrap_or_else(|| "unknown".to_string()),
        unit_file_state,
        enabled,
        main_pid: parse_systemd_pid(props.get("MainPID")),
        memory_bytes: parse_systemd_u64_optional(props.get("MemoryCurrent")),
        cpu_usage_nsec: parse_systemd_u64_optional(props.get("CPUUsageNSec")),
        active_enter_timestamp: non_empty_prop(props.get("ActiveEnterTimestamp")),
        fragment_path: non_empty_prop(props.get("FragmentPath")),
    };

    let split_list = |key: &str| -> Vec<String> {
        props
            .get(key)
            .map(|v| {
                v.split_whitespace()
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };

    let exec_start = props
        .get("ExecStart")
        .and_then(|raw| parse_systemd_exec_start(raw));

    ServiceUnitDetail {
        unit,
        requires: split_list("Requires"),
        wants: split_list("Wants"),
        wanted_by: split_list("WantedBy"),
        after: split_list("After"),
        before: split_list("Before"),
        exec_start,
        restart_policy: non_empty_prop(props.get("Restart")),
        user: non_empty_prop(props.get("User")),
        working_directory: non_empty_prop(props.get("WorkingDirectory")),
    }
}

fn parse_systemd_exec_start(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Format: `{ path=/usr/bin/foo ; argv[]=/usr/bin/foo --bar ; ... }`
    if let Some(argv_idx) = trimmed.find("argv[]=") {
        let after = &trimmed[argv_idx + "argv[]=".len()..];
        let end = after.find(" ;").unwrap_or(after.len());
        let cmd = after[..end].trim();
        if !cmd.is_empty() {
            return Some(cmd.to_string());
        }
    }
    if let Some(path_idx) = trimmed.find("path=") {
        let after = &trimmed[path_idx + "path=".len()..];
        let end = after.find(" ;").unwrap_or(after.len());
        let path = after[..end].trim();
        if !path.is_empty() {
            return Some(path.to_string());
        }
    }
    Some(trimmed.to_string())
}

fn parse_systemd_pid(val: Option<&String>) -> Option<i32> {
    val?.parse::<i32>().ok().filter(|&pid| pid > 0)
}

fn parse_systemd_u64_optional(val: Option<&String>) -> Option<u64> {
    let s = val?.trim();
    if s.is_empty() || s == "[not set]" || s == "infinity" {
        return None;
    }
    let parsed = s.parse::<u64>().ok()?;
    if parsed == u64::MAX {
        None
    } else {
        Some(parsed)
    }
}

fn non_empty_prop(val: Option<&String>) -> Option<String> {
    val.map(|s| s.trim())
        .filter(|s| !s.is_empty() && *s != "[not set]")
        .map(ToString::to_string)
}

/// Control a systemd service unit (`start`, `stop`, `restart`, `reload`, `enable`, `disable`, `mask`, `unmask`).
/// Uses `systemctl --user` for `User` scope and `pkexec systemctl` for `System` scope (never shell!).
pub fn control_service(
    name: &str,
    scope: ServiceScope,
    action: ServiceAction,
) -> NexusResult<ServiceUnitInfo> {
    let unit = normalize_service_unit(name)?;
    if !is_systemd_active() {
        return Err(NexusError::command_failed(
            "systemd is not active on this host",
            Some("Service control requires an active systemd instance.".to_string()),
        ));
    }

    let action_verb = match action {
        ServiceAction::Start => "start",
        ServiceAction::Stop => "stop",
        ServiceAction::Restart => "restart",
        ServiceAction::Reload => "reload",
        ServiceAction::Enable => "enable",
        ServiceAction::Disable => "disable",
        ServiceAction::Mask => "mask",
        ServiceAction::Unmask => "unmask",
    };

    let output = match scope {
        ServiceScope::User => run_command_bounded(
            "systemctl",
            &["--user", action_verb, "--", &unit],
            Duration::from_secs(30),
            DEFAULT_MAX_OUTPUT_BYTES,
        )?,
        ServiceScope::System => {
            let systemctl_path = which_in_path("systemctl")
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "/usr/bin/systemctl".to_string());
            if which_in_path("pkexec").is_none() {
                return Err(NexusError::permission_denied(
                    "Polkit (`pkexec`) is not installed; cannot elevate system service action",
                ));
            }
            run_command_bounded(
                "pkexec",
                &[systemctl_path.as_str(), action_verb, "--", &unit],
                Duration::from_secs(90),
                DEFAULT_MAX_OUTPUT_BYTES,
            )?
        }
    };

    if output.exit_code != Some(0) {
        let stderr = output.stderr.trim();
        if matches!(output.exit_code, Some(126) | Some(127))
            || stderr.contains("Not authorized")
            || stderr.contains("dismissed")
        {
            return Err(NexusError::Cancelled {
                message: format!("Authentication cancelled for `{action_verb} {unit}`"),
            });
        }
        return Err(NexusError::command_failed(
            format!("Failed to {action_verb} service '{unit}'"),
            (!stderr.is_empty()).then(|| stderr.to_string()),
        ));
    }

    tracing::info!(unit = %unit, scope = ?scope, action = action_verb, "Controlled systemd service");

    let detail = get_service_detail(&unit, scope)?;
    Ok(detail.unit)
}

/// Fetch structured `journalctl` logs for a validated systemd unit.
pub fn get_service_logs(request: ServiceLogsRequest) -> NexusResult<ServiceLogsResponse> {
    let unit = normalize_service_unit(&request.name)?;
    if which_in_path("journalctl").is_none() {
        return Ok(ServiceLogsResponse {
            name: unit,
            scope: request.scope,
            entries: Vec::new(),
            truncated: false,
        });
    }

    if let Some(ref since) = request.since {
        validate_journal_since(since)?;
    }

    let limit = request.lines.unwrap_or(100).clamp(1, 2000);
    let fetch_n = (limit + 1).to_string();

    let mut args: Vec<String> = Vec::new();
    if request.scope == ServiceScope::User {
        args.push("--user".to_string());
    }
    args.push("-u".to_string());
    args.push(unit.clone());
    args.push("-n".to_string());
    args.push(fetch_n);
    args.push("--no-pager".to_string());
    args.push("--output=short-iso".to_string());

    if let Some(ref since) = request.since {
        let trimmed = since.trim();
        if !trimmed.is_empty() {
            args.push("--since".to_string());
            args.push(trimmed.to_string());
        }
    }
    if let Some(prio) = request.priority_max {
        let clamped = prio.min(7);
        args.push("-p".to_string());
        args.push(format!("0..{clamped}"));
    }

    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = run_command_bounded(
        "journalctl",
        &arg_refs,
        Duration::from_secs(10),
        DEFAULT_MAX_OUTPUT_BYTES,
    )?;

    if out.exit_code != Some(0) && out.stdout.trim().is_empty() {
        let stderr = out.stderr.trim();
        if stderr.contains("No journal files were found")
            || stderr.contains("Failed to open")
            || !is_systemd_active()
        {
            return Ok(ServiceLogsResponse {
                name: unit,
                scope: request.scope,
                entries: Vec::new(),
                truncated: false,
            });
        }
        return Err(NexusError::command_failed(
            format!("Failed to read journal logs for '{unit}'"),
            (!stderr.is_empty()).then(|| stderr.to_string()),
        ));
    }

    let mut entries = parse_journalctl_short_iso(&out.stdout, &unit);
    let truncated = out.truncated || entries.len() > limit as usize;
    if entries.len() > limit as usize {
        // Keep the newest `limit` entries.
        let excess = entries.len() - limit as usize;
        entries.drain(0..excess);
    }

    Ok(ServiceLogsResponse {
        name: unit,
        scope: request.scope,
        entries,
        truncated,
    })
}

fn validate_journal_since(since: &str) -> NexusResult<()> {
    let trimmed = since.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if trimmed.len() > 64 || trimmed.starts_with('-') {
        return Err(NexusError::validation("Invalid journalctl `since` filter"));
    }
    let ok = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | ':' | '.' | '+' | '_'));
    if !ok {
        return Err(NexusError::validation(
            "Invalid characters in journalctl `since` filter",
        ));
    }
    Ok(())
}

/// Parse `journalctl --output=short-iso` lines cleanly.
pub fn parse_journalctl_short_iso(stdout: &str, default_unit: &str) -> Vec<ServiceLogEntry> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("-- ")
            || trimmed == "-- No entries --"
        {
            continue;
        }

        // Format: `<ISO-TIMESTAMP> <hostname> <ident>[<pid>]: <message>`
        let mut parts = trimmed.splitn(3, ' ');
        let Some(timestamp) = parts.next() else {
            continue;
        };
        let Some(_host) = parts.next() else {
            continue;
        };
        let Some(rest) = parts.next() else {
            continue;
        };

        let (unit, pid, message) = if let Some((ident, msg)) = rest.split_once(": ") {
            let (u, p) = split_ident_pid(ident);
            (
                if u.is_empty() {
                    default_unit.to_string()
                } else {
                    u
                },
                p,
                msg.to_string(),
            )
        } else {
            (default_unit.to_string(), None, rest.to_string())
        };

        let priority = infer_log_priority(&message);
        out.push(ServiceLogEntry {
            timestamp: timestamp.to_string(),
            priority,
            unit,
            pid,
            message,
        });
    }
    out
}

fn split_ident_pid(ident: &str) -> (String, Option<String>) {
    if let Some(open) = ident.rfind('[') {
        if let Some(close) = ident.rfind(']') {
            if close > open {
                let unit = ident[..open].trim().to_string();
                let pid = ident[open + 1..close].trim().to_string();
                return (unit, (!pid.is_empty()).then_some(pid));
            }
        }
    }
    (ident.trim().to_string(), None)
}

fn infer_log_priority(message: &str) -> String {
    let lower = message.to_ascii_lowercase();
    if lower.contains("fatal") || lower.contains("panic") || lower.contains("crit") {
        "crit".to_string()
    } else if lower.contains("error") || lower.contains("failed") || lower.contains("err:") {
        "err".to_string()
    } else if lower.contains("warn") {
        "warning".to_string()
    } else {
        "info".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_systemctl_units_and_unit_files() {
        let units = "\
NetworkManager.service loaded active running Network Manager
docker.service         loaded inactive dead  Docker Application Container Engine
";
        let files = "\
NetworkManager.service enabled  enabled
docker.service         disabled disabled
bluetooth.service      disabled disabled
getty@.service         enabled  enabled
";
        let list = merge_systemctl_lists(units, files, ServiceScope::System);
        let nm = list
            .iter()
            .find(|u| u.name == "NetworkManager.service")
            .expect("NM present");
        assert!(nm.enabled);
        assert!(nm.is_essential);
        assert_eq!(nm.active_state, "active");
        assert_eq!(nm.sub_state, "running");
        assert_eq!(nm.description, "Network Manager");

        let bt = list
            .iter()
            .find(|u| u.name == "bluetooth.service")
            .expect("unloaded unit file merged");
        assert!(!bt.enabled);
        assert_eq!(bt.unit_file_state, "disabled");
        assert!(!bt.is_essential);

        // Template unit files (`getty@.service`) should be excluded from concrete list.
        assert!(!list.iter().any(|u| u.name == "getty@.service"));
    }

    #[test]
    fn parses_systemctl_show_detail() {
        let show = "\
Id=docker.service
Description=Docker Application Container Engine
LoadState=loaded
ActiveState=active
SubState=running
UnitFileState=enabled
MainPID=1420
MemoryCurrent=52428800
CPUUsageNSec=1234567890
ActiveEnterTimestamp=Sat 2026-12-26 19:43:12 CET
FragmentPath=/usr/lib/systemd/system/docker.service
Requires=docker.socket containerd.service
Wants=network-online.target
WantedBy=multi-user.target
After=network-online.target containerd.service
Before=
ExecStart={ path=/usr/bin/dockerd ; argv[]=/usr/bin/dockerd -H fd:// ; ignore_errors=no }
Restart=always
User=root
WorkingDirectory=
";
        let kv = parse_systemctl_show_kv(show);
        let detail = build_service_detail_from_props("docker.service", ServiceScope::System, &kv);
        assert_eq!(detail.unit.name, "docker.service");
        assert_eq!(detail.unit.main_pid, Some(1420));
        assert_eq!(detail.unit.memory_bytes, Some(52_428_800));
        assert_eq!(detail.unit.cpu_usage_nsec, Some(1_234_567_890));
        assert_eq!(detail.requires, vec!["docker.socket", "containerd.service"]);
        assert_eq!(
            detail.exec_start.as_deref(),
            Some("/usr/bin/dockerd -H fd://")
        );
        assert_eq!(detail.restart_policy.as_deref(), Some("always"));
        assert_eq!(detail.working_directory, None);
    }

    #[test]
    fn parses_journalctl_short_iso_output() {
        let logs = "\
-- Boot 1234567890 --
2026-12-26T19:43:12+0100 cachyos systemd[1]: Started Docker Application Container Engine.
2026-12-26T19:43:13+0100 cachyos dockerd[1420]: Warning: deprecated storage option
2026-12-26T19:43:14+0100 cachyos dockerd[1420]: Failed to bind port 8080
";
        let entries = parse_journalctl_short_iso(logs, "docker.service");
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].unit, "systemd");
        assert_eq!(entries[0].pid.as_deref(), Some("1"));
        assert_eq!(entries[1].priority, "warning");
        assert_eq!(entries[2].priority, "err");
    }

    #[test]
    fn rejects_invalid_unit_names() {
        assert!(get_service_detail("--all; rm -rf /", ServiceScope::System).is_err());
        assert!(control_service("-rf", ServiceScope::User, ServiceAction::Restart).is_err());
    }

    #[test]
    fn live_list_services_smoke_test() {
        // Must succeed honestly whether systemd is active on host or absent in container/sandbox.
        let system_svcs = list_services(ServiceScope::System).expect("list_services(System)");
        let user_svcs = list_services(ServiceScope::User).expect("list_services(User)");
        if is_systemd_active() {
            assert!(!system_svcs.is_empty());
        } else {
            assert!(system_svcs.is_empty());
            assert!(user_svcs.is_empty());
        }
        println!(
            "[LIVE SERVICES] systemd_active={} system_units={} user_units={}",
            is_systemd_active(),
            system_svcs.len(),
            user_svcs.len(),
        );
    }
}
