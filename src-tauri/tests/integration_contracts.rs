use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use nexus_lib::core::{
    ai, audit, automation, build_bootstrap_info, db, monitor, settings, validate_path_for_open,
};
use nexus_lib::error::{NexusError, NexusErrorCode};
use nexus_lib::models::*;
use nexus_lib::security::{redact_sensitive, verify_plan_hash};
use nexus_lib::software::{cleanup, installers, library, packages, storage, uninstall};
use nexus_lib::state::AppState;
use nexus_lib::system;
use serde::Serialize;
use serde_json::Value;

/// Extract property keys declared inside a TypeScript `export interface <Name> { ... }` block.
fn extract_ts_interface_keys(ts_source: &str, interface_name: &str) -> BTreeSet<String> {
    let needle = format!("export interface {interface_name} {{");
    let start = ts_source
        .find(&needle)
        .unwrap_or_else(|| panic!("TypeScript interface '{interface_name}' not found"));
    let body = &ts_source[start + needle.len()..];
    let end = body
        .find("\n}")
        .unwrap_or_else(|| panic!("Closing brace for interface '{interface_name}' not found"));
    let block = &body[..end];

    let mut keys = BTreeSet::new();
    for line in block.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if let Some((key, _rest)) = trimmed.split_once(':') {
            let clean = key.trim().trim_end_matches('?').to_string();
            if !clean.is_empty() && clean.chars().all(|c| c.is_alphanumeric() || c == '_') {
                keys.insert(clean);
            }
        }
    }
    keys
}

fn assert_rust_matches_ts<T: Serialize>(
    value: &T,
    ts_source: &str,
    interface_name: &str,
) {
    let json: Value = serde_json::to_value(value)
        .unwrap_or_else(|e| panic!("Failed to serialize {interface_name}: {e}"));
    let obj = json
        .as_object()
        .unwrap_or_else(|| panic!("Serialized {interface_name} is not a JSON object"));
    let rust_keys: BTreeSet<String> = obj.keys().cloned().collect();
    let ts_keys = extract_ts_interface_keys(ts_source, interface_name);

    assert_eq!(
        rust_keys, ts_keys,
        "Contract drift detected for {interface_name}!\nRust keys: {rust_keys:?}\nTS keys:   {ts_keys:?}"
    );
}

fn read_ts_types(file_name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../src/types")
        .join(file_name);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Failed to read {}: {e}", path.display()))
}

fn make_test_state(label: &str) -> AppState {
    let mut state = AppState::new();
    let temp_dir = std::env::temp_dir().join(format!(
        "nexus-qa-{label}-{}-{}",
        std::process::id(),
        db::now_ms()
    ));
    let _ = fs::create_dir_all(&temp_dir);
    state.data_dir = temp_dir.clone();
    state.db_path = temp_dir.join("nexus.db");
    db::init_in_memory_db_in_state(&state).expect("init in-memory sqlite");
    state
}

#[test]
fn cross_module_bootstrap_metrics_history_settings_and_audit_redaction() {
    let state = make_test_state("pipeline");

    // 1. Bootstrap reflects initialized DB
    let boot = build_bootstrap_info(&state);
    assert!(boot.db_ready);
    assert_eq!(boot.identifier, "io.github.nexuslinux.nexus");

    // 2. Settings update persists non-secret values and strips api_key_input
    let mut next = state.current_settings();
    next.theme = ThemeMode::Light;
    next.accent = AccentColor::Emerald;
    next.polling.active_interval_ms = 2000;
    next.ai.enabled = false;
    next.ai.api_key_input = Some("sk-qa-secret-1234567890abcdef".to_string());
    let saved = settings::update_settings(&state, next).expect("update_settings");
    assert_eq!(saved.theme, ThemeMode::Light);
    assert_eq!(saved.accent, AccentColor::Emerald);
    assert_eq!(saved.ai.api_key_input, None);

    // Confirm raw API key never entered SQLite
    let raw_in_db: String = db::with_db(&state, |conn| {
        let mut stmt = conn.prepare("SELECT value_json FROM settings")?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .filter_map(Result::ok)
            .collect::<Vec<_>>();
        Ok(rows.join("\n"))
    })
    .expect("read settings table");
    assert!(!raw_in_db.contains("sk-qa-secret-1234567890abcdef"));

    // 3. Collect real host metrics snapshot -> persist -> query history
    let snapshot = system::collect_metrics_snapshot().expect("collect_metrics_snapshot");
    assert!(snapshot.memory.total_bytes > 0);
    let point = monitor::snapshot_to_history_point(&snapshot);
    monitor::persist_metrics_point(&state, &point).expect("persist_metrics_point");
    let history = monitor::get_metrics_history(
        &state,
        MetricsHistoryQuery {
            from_ms: Some(point.timestamp_ms - 5_000),
            to_ms: Some(point.timestamp_ms + 5_000),
            max_points: Some(50),
        },
    )
    .expect("get_metrics_history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].mem_total_bytes, snapshot.memory.total_bytes);

    // 4. Audit entry with secrets must be redacted before retrieval
    audit::record_audit_entry(
        &state,
        "qa",
        "secret_test",
        "https://user:pass123@example.com",
        false,
        "success",
        Some("Authorization: Bearer sk-live-secret999999999999 api_key=AIzaSyDummyKey1234567890"),
    );
    let entries = audit::get_audit_log(&state, Some(10), Some("qa".to_string()))
        .expect("get_audit_log");
    assert_eq!(entries.len(), 1);
    assert!(!entries[0].detail.contains("sk-live-secret999999999999"));
    assert!(!entries[0].detail.contains("AIzaSyDummyKey1234567890"));
    assert!(!entries[0].target.contains("pass123"));

    // Double-check standalone security redactor
    let redacted = redact_sensitive("token=ghp_123456789012345678901234567890123456");
    assert!(!redacted.contains("ghp_1234567890"));

    // 5. Cleanup temp dir
    let _ = fs::remove_dir_all(&state.data_dir);
}

#[test]
fn rust_structs_match_typescript_camel_case_contracts() {
    let core_ts = read_ts_types("core.ts");
    let sys_ts = read_ts_types("system.ts");
    let sw_ts = read_ts_types("software.ts");

    // Error envelope
    let err = NexusError::policy_blocked("Blocked", "systemd");
    assert_rust_matches_ts(&err, &core_ts, "NexusErrorPayload");

    // Core contracts
    let state = make_test_state("contracts");
    let boot = build_bootstrap_info(&state);
    assert_rust_matches_ts(&boot, &core_ts, "AppBootstrapInfo");
    assert_rust_matches_ts(&boot.settings, &core_ts, "AppSettings");
    assert_rust_matches_ts(&boot.settings.polling, &core_ts, "PollingConfig");
    assert_rust_matches_ts(&boot.settings.monitor, &core_ts, "MonitorPreferences");
    assert_rust_matches_ts(&boot.settings.security, &core_ts, "SecurityPreferences");
    assert_rust_matches_ts(&boot.settings.ai, &core_ts, "AiConfig");
    assert_rust_matches_ts(
        &monitor::get_monitoring_state(&state).expect("monitoring state"),
        &core_ts,
        "MonitoringState",
    );
    assert_rust_matches_ts(
        &MetricsHistoryQuery {
            from_ms: None,
            to_ms: None,
            max_points: Some(10),
        },
        &core_ts,
        "MetricsHistoryQuery",
    );
    assert_rust_matches_ts(
        &MetricsHistoryPoint {
            timestamp_ms: 0,
            cpu_percent: 1.0,
            mem_used_bytes: 1,
            mem_total_bytes: 2,
            swap_used_bytes: 0,
            gpu_percent: None,
            disk_read_bps: 0,
            disk_write_bps: 0,
            net_rx_bps: 0,
            net_tx_bps: 0,
            max_temp_c: None,
        },
        &core_ts,
        "MetricsHistoryPoint",
    );
    assert_rust_matches_ts(
        &AuditLogEntry {
            id: 1,
            timestamp_ms: 0,
            module: "core".into(),
            action: "test".into(),
            target: "target".into(),
            elevated: false,
            outcome: AuditOutcome::Success,
            detail: "ok".into(),
        },
        &core_ts,
        "AuditLogEntry",
    );
    assert_rust_matches_ts(
        &TerminalSessionInfo {
            session_id: "s1".into(),
            title: "t".into(),
            shell: "/bin/bash".into(),
            cwd: "/tmp".into(),
            cols: 80,
            rows: 24,
            created_at_ms: 0,
            alive: true,
        },
        &core_ts,
        "TerminalSessionInfo",
    );
    assert_rust_matches_ts(
        &AiStatus {
            enabled: false,
            provider: AiProvider::Disabled,
            model: "m".into(),
            endpoint_url: "http://127.0.0.1:11434".into(),
            reachable: false,
            status_message: "disabled".into(),
        },
        &core_ts,
        "AiStatus",
    );
    assert_rust_matches_ts(
        &AiActionSuggestion {
            label: "cmd".into(),
            module: "terminal".into(),
            description: "copy only".into(),
            command_preview: Some("uname -a".into()),
        },
        &core_ts,
        "AiActionSuggestion",
    );
    assert_rust_matches_ts(
        &AiChatMessage {
            id: "1".into(),
            session_id: "s".into(),
            role: AiRole::Assistant,
            content: "hi".into(),
            context_scope: None,
            suggestions: vec![],
            created_at_ms: 0,
        },
        &core_ts,
        "AiChatMessage",
    );
    assert_rust_matches_ts(
        &AutomationTask {
            id: "t1".into(),
            name: "n".into(),
            description: "d".into(),
            enabled: true,
            trigger: AutomationTrigger::Manual,
            action: AutomationAction::RunHealthCheck,
            requires_elevation: false,
            created_at_ms: 0,
            updated_at_ms: 0,
            last_run_at_ms: None,
            last_status: None,
        },
        &core_ts,
        "AutomationTask",
    );
    assert_rust_matches_ts(
        &AutomationRunRecord {
            id: "r1".into(),
            task_id: "t1".into(),
            task_name: "n".into(),
            started_at_ms: 0,
            finished_at_ms: None,
            status: AutomationRunStatus::Succeeded,
            summary: "ok".into(),
            output_log: String::new(),
        },
        &core_ts,
        "AutomationRunRecord",
    );

    // System contracts
    let host = system::get_host_info().expect("get_host_info");
    assert_rust_matches_ts(&host, &sys_ts, "HostInfo");
    let snap = system::collect_metrics_snapshot().expect("collect_metrics_snapshot");
    assert_rust_matches_ts(&snap, &sys_ts, "SystemMetricsSnapshot");
    assert_rust_matches_ts(&snap.cpu, &sys_ts, "CpuMetrics");
    assert_rust_matches_ts(&snap.memory, &sys_ts, "MemoryMetrics");
    if let Some(gpu) = snap.gpus.first() {
        assert_rust_matches_ts(gpu, &sys_ts, "GpuMetrics");
    }
    if let Some(disk) = snap.disks.first() {
        assert_rust_matches_ts(disk, &sys_ts, "DiskIoMetrics");
    }
    if let Some(mount) = snap.mounts.first() {
        assert_rust_matches_ts(mount, &sys_ts, "DiskUsageInfo");
    }
    if let Some(net) = snap.networks.first() {
        assert_rust_matches_ts(net, &sys_ts, "NetworkInterfaceMetrics");
    }
    if let Some(temp) = snap.temperatures.first() {
        assert_rust_matches_ts(temp, &sys_ts, "TemperatureSensor");
    }
    let procs = system::list_processes(None, None).expect("list_processes");
    assert_rust_matches_ts(&procs, &sys_ts, "ProcessListResponse");
    if let Some(p) = procs.processes.first() {
        assert_rust_matches_ts(p, &sys_ts, "ProcessInfo");
    }
    let self_detail = system::get_process_detail(std::process::id() as i32).expect("self detail");
    assert_rust_matches_ts(&self_detail, &sys_ts, "ProcessDetail");
    let net_ov = system::get_network_overview().expect("network overview");
    assert_rust_matches_ts(&net_ov, &sys_ts, "NetworkOverview");
    if let Some(iface) = net_ov.interfaces.first() {
        assert_rust_matches_ts(iface, &sys_ts, "NetworkInterfaceDetail");
    }
    assert_rust_matches_ts(
        &SocketConnection {
            protocol: SocketProtocol::Tcp,
            local_address: "127.0.0.1".into(),
            local_port: 8080,
            remote_address: "0.0.0.0".into(),
            remote_port: 0,
            state: "LISTEN".into(),
            pid: None,
            process_name: None,
            inode: 1,
        },
        &sys_ts,
        "SocketConnection",
    );
    assert_rust_matches_ts(
        &ServiceUnitInfo {
            name: "sshd.service".into(),
            description: "SSH".into(),
            scope: ServiceScope::System,
            load_state: "loaded".into(),
            active_state: "active".into(),
            sub_state: "running".into(),
            unit_file_state: "enabled".into(),
            enabled: true,
            main_pid: Some(123),
            memory_bytes: None,
            cpu_usage_nsec: None,
            active_enter_timestamp: None,
            fragment_path: None,
            is_essential: true,
        },
        &sys_ts,
        "ServiceUnitInfo",
    );
    assert_rust_matches_ts(
        &ServiceLogsResponse {
            name: "sshd.service".into(),
            scope: ServiceScope::System,
            entries: vec![ServiceLogEntry {
                timestamp: "2026-12-27T00:00:00Z".into(),
                priority: "info".into(),
                unit: "sshd.service".into(),
                pid: None,
                message: "ready".into(),
            }],
            truncated: false,
        },
        &sys_ts,
        "ServiceLogsResponse",
    );
    assert_rust_matches_ts(
        &NetworkDiagnosticResult {
            kind: NetworkDiagnosticKind::Dns,
            target: "localhost".into(),
            success: true,
            latency_ms: Some(1.0),
            resolved_ips: vec!["127.0.0.1".into()],
            output_lines: vec![],
            error_message: None,
        },
        &sys_ts,
        "NetworkDiagnosticResult",
    );

    // Software contracts
    assert_rust_matches_ts(
        &SoftwareLibrarySnapshot {
            generated_at_ms: 0,
            total_apps: 0,
            total_instances: 0,
            duplicates_merged: 0,
            total_footprint_bytes: 0,
            by_source_counts: Default::default(),
            apps: vec![],
        },
        &sw_ts,
        "SoftwareLibrarySnapshot",
    );
    assert_rust_matches_ts(
        &UninstallPlan {
            plan_hash: "h".into(),
            canonical_id: "c".into(),
            target_source: SoftwareSource::Pacman,
            package_id: "p".into(),
            command_preview: vec![],
            requires_elevation: true,
            affected_packages: vec![],
            reverse_dependencies: vec![],
            estimated_reclaim_bytes: 0,
            optional_user_data_paths: vec![],
            is_essential: false,
            risk_level: RiskLevel::Caution,
            warnings: vec![],
        },
        &sw_ts,
        "UninstallPlan",
    );
    assert_rust_matches_ts(
        &PackageManagerStatus {
            kind: PackageManagerKind::Pacman,
            available: true,
            binary_path: Some("/usr/bin/pacman".into()),
            version: None,
            is_primary: true,
            supports_search: true,
            supports_updates: true,
            supports_orphans: true,
            supports_cache_clean: true,
            installed_count: None,
            pending_updates_count: None,
            cache_size_bytes: None,
        },
        &sw_ts,
        "PackageManagerStatus",
    );
    assert_rust_matches_ts(
        &PackageOperationPlan {
            plan_hash: "h".into(),
            operation_id: "op".into(),
            kind: PackageOperationKind::Install,
            source: SoftwareSource::Pacman,
            packages: vec![],
            command_preview: vec![],
            requires_elevation: true,
            affected_packages: vec![],
            warnings: vec![],
            risk_level: RiskLevel::Safe,
            is_blocked: false,
            block_reason: None,
            estimated_download_bytes: None,
            estimated_disk_delta_bytes: None,
        },
        &sw_ts,
        "PackageOperationPlan",
    );
    assert_rust_matches_ts(
        &StorageOverview {
            generated_at_ms: 0,
            mounts: vec![],
            categories: vec![],
            total_accounted_bytes: 0,
            total_reclaimable_bytes: 0,
            top_consumers: vec![],
        },
        &sw_ts,
        "StorageOverview",
    );
    assert_rust_matches_ts(
        &CleanupPlan {
            plan_hash: "h".into(),
            candidate_ids: vec![],
            total_reclaim_bytes: 0,
            requires_elevation: false,
            commands_preview: vec![],
            warnings: vec![],
        },
        &sw_ts,
        "CleanupPlan",
    );
    assert_rust_matches_ts(
        &CleanupExecutionResult {
            success: true,
            reclaimed_bytes: 0,
            items_cleaned: 0,
            failed_items: vec![],
            duration_ms: 0,
        },
        &sw_ts,
        "CleanupExecutionResult",
    );
    assert_rust_matches_ts(
        &InstallerScanResult {
            scanned_dirs: vec![],
            total_count: 0,
            total_size_bytes: 0,
            installers: vec![],
        },
        &sw_ts,
        "InstallerScanResult",
    );
    assert_rust_matches_ts(
        &InstallerActionPlan {
            plan_hash: "h".into(),
            installer_id: "i".into(),
            action: InstallerActionKind::VerifyChecksum,
            command_preview: vec![],
            requires_elevation: false,
            risk_level: RiskLevel::Safe,
            warnings: vec![],
            destination_path: None,
        },
        &sw_ts,
        "InstallerActionPlan",
    );

    let _ = fs::remove_dir_all(&state.data_dir);
}

#[tokio::test]
async fn two_phase_plan_hash_rejects_tampered_or_missing_plans() {
    let state = make_test_state("plan-hash");

    // Constant-time hash verifier rejects mismatch
    assert!(verify_plan_hash("sha256:abc", "sha256:abc").is_ok());
    assert!(verify_plan_hash("sha256:abc", "sha256:abd").is_err());
    assert!(verify_plan_hash("sha256:abc", "").is_err());

    // Uninstall execution rejects bogus hash
    let uninstall_res = uninstall::execute_software_uninstall(
        &state,
        UninstallRequest {
            canonical_id: "nonexistent".into(),
            source: SoftwareSource::Pacman,
            package_id: "nonexistent".into(),
            remove_user_data: false,
            remove_orphans: false,
            plan_hash: "sha256:tampered".into(),
        },
        None,
    )
    .await;
    assert!(uninstall_res.is_err());

    // Package op execution rejects bogus hash
    let pkg_res = packages::execute_package_operation(
        &state,
        PackageOperationRequest {
            kind: PackageOperationKind::Install,
            source: SoftwareSource::Pacman,
            packages: vec!["ripgrep".into()],
            plan_hash: "sha256:tampered".into(),
            remove_unused_deps: false,
        },
        None,
    )
    .await;
    assert!(pkg_res.is_err());

    // Cleanup execution rejects bogus hash
    let clean_res = cleanup::execute_cleanup(
        &state,
        "sha256:tampered".into(),
        vec!["pkg-cache-pacman".into()],
        None,
    )
    .await;
    assert!(clean_res.is_err());

    // Installer execution rejects bogus hash
    let inst_res = installers::execute_installer_action(
        &state,
        "missing-installer".into(),
        InstallerActionKind::TrashFile,
        "sha256:tampered".into(),
        None,
    )
    .await;
    assert!(inst_res.is_err());

    // Essential package removal is blocked at planning time
    let plan = packages::plan_package_operation(
        &state,
        PackageOperationKind::Remove,
        SoftwareSource::Pacman,
        vec!["systemd".into()],
    );
    match plan {
        Ok(p) => assert!(p.is_blocked, "systemd removal plan must be blocked"),
        Err(e) => assert!(matches!(
            e.code(),
            NexusErrorCode::PolicyBlocked | NexusErrorCode::ValidationFailed
        )),
    }

    let _ = fs::remove_dir_all(&state.data_dir);
}

#[test]
fn graceful_fallbacks_and_malformed_input_resilience() {
    // Package managers: unavailable tools (apt/dnf/snap on Arch) reported cleanly, no crash
    let managers = packages::get_package_managers().expect("get_package_managers");
    assert!(!managers.is_empty());
    let pacman = managers.iter().find(|m| m.kind == PackageManagerKind::Pacman);
    assert!(pacman.is_some());

    // Services: container/sandbox without systemd must not panic or error
    let _services = system::list_services(ServiceScope::System).expect("list_services fallback");

    // Process protection: 0, -1, 1, 2, self strictly rejected
    for pid in [0, -1, 1, 2, std::process::id() as i32] {
        assert!(system::processes::validate_target_pid_safe(pid).is_err());
    }

    // Diagnostic target & open path injection strictly rejected
    assert!(system::run_network_diagnostic(NetworkDiagnosticKind::Ping, "-c 1; id".into()).is_err());
    assert!(validate_path_for_open("/proc/1/cmdline").is_err());
    assert!(validate_path_for_open("-rf").is_err());
    assert!(validate_path_for_open("../etc/passwd").is_err());

    // Malformed/empty system file parsers never panic
    assert!(system::metrics::parse_proc_stat("").is_none());
    assert!(system::metrics::parse_proc_stat("garbage data\nnot cpu").is_none());
    assert_eq!(system::metrics::parse_meminfo_raw("").total_bytes, 0);
    assert!(system::metrics::parse_diskstats("bad line").is_empty());
    assert!(system::metrics::parse_proc_net_dev("bad").is_empty());
    assert_eq!(system::metrics::parse_loadavg("").0, [0.0, 0.0, 0.0]);
    assert!(system::network::parse_ss_output("corrupt\nline").is_empty());
    assert!(system::services::parse_systemctl_show_kv("noequals\n").is_empty());
    assert!(system::services::parse_journalctl_short_iso("", "x.service").is_empty());
    assert!(packages::parse_pacman_desc("invalid").is_none());
    assert!(packages::parse_dpkg_status("invalid").is_empty());
    assert!(storage::parse_proc_mounts("not enough cols").is_empty());
    assert!(library::parse_desktop_entry("[Not Desktop]\nName=X", std::path::Path::new("/tmp/x.desktop"), false).is_none());
}

#[tokio::test]
async fn automation_crud_healthcheck_and_ai_disabled_default() {
    let state = make_test_state("auto-ai");

    // AI Assistant defaults to disabled with zero network
    let status = ai::get_ai_status(&state).await.expect("get_ai_status");
    assert!(!status.enabled);
    assert_eq!(status.provider, AiProvider::Disabled);
    let chat_err = ai::ai_send_message(
        &state,
        AiChatRequest {
            session_id: "s1".into(),
            prompt: "hello".into(),
            context_scope: AiContextScope::None,
        },
    )
    .await;
    assert!(chat_err.is_err());

    // Automation CRUD + explicit Health Check run + policy-blocked custom command
    let task = automation::create_automation_task(
        &state,
        CreateAutomationTaskRequest {
            name: "QA Health Check".into(),
            description: "Read-only test".into(),
            enabled: true,
            trigger: AutomationTrigger::Manual,
            action: AutomationAction::RunHealthCheck,
        },
    )
    .expect("create task");
    let run = automation::run_automation_task_now(None, &state, task.id.clone())
        .await
        .expect("run health check");
    assert_eq!(run.status, AutomationRunStatus::Succeeded);

    let runs = automation::list_automation_runs(&state, Some(task.id.clone()), Some(10))
        .expect("list runs");
    assert_eq!(runs.len(), 1);

    let blocked = automation::create_automation_task(
        &state,
        CreateAutomationTaskRequest {
            name: "Blocked Custom".into(),
            description: "Must fail while disabled".into(),
            enabled: true,
            trigger: AutomationTrigger::Manual,
            action: AutomationAction::RunApprovedCommand {
                program: "uname".into(),
                args: vec!["-a".into()],
            },
        },
    );
    assert!(blocked.is_err());

    automation::delete_automation_task(&state, task.id).expect("delete task");
    assert!(automation::list_automation_tasks(&state)
        .expect("list tasks after delete")
        .is_empty());

    let _ = fs::remove_dir_all(&state.data_dir);
}
