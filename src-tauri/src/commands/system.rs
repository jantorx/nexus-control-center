use tauri::State;

use crate::core::audit::record_audit_entry;
use crate::error::{NexusError, NexusErrorCode, NexusResult};
use crate::models::{
    HostInfo, NetworkDiagnosticKind, NetworkDiagnosticResult, NetworkOverview,
    ProcessActionRequest, ProcessDetail, ProcessListResponse, ProcessPriorityRequest,
    ServiceAction, ServiceLogsRequest, ServiceLogsResponse, ServiceScope, ServiceUnitDetail,
    ServiceUnitInfo, SocketConnection, SystemMetricsSnapshot,
};
use crate::state::AppState;
use crate::system;

fn outcome_for_error(err: &NexusError) -> &'static str {
    match err.code() {
        NexusErrorCode::PermissionDenied
        | NexusErrorCode::PolicyBlocked
        | NexusErrorCode::Cancelled => "denied",
        _ => "failed",
    }
}

async fn run_blocking<F, T>(task: F) -> NexusResult<T>
where
    F: FnOnce() -> NexusResult<T> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|err| NexusError::internal(format!("System task panicked: {err}")))?
}

// --- Overview & System Monitor (Module 1) ---

#[tauri::command]
pub async fn get_host_info(_state: State<'_, AppState>) -> NexusResult<HostInfo> {
    run_blocking(system::get_host_info).await
}

#[tauri::command]
pub async fn get_system_metrics(
    state: State<'_, AppState>,
) -> NexusResult<SystemMetricsSnapshot> {
    let snapshot = run_blocking(system::collect_metrics_snapshot).await?;
    if let Ok(mut guard) = state.latest_metrics.write() {
        *guard = Some(snapshot.clone());
    }
    Ok(snapshot)
}

// --- Process Manager (Module 7) ---

#[tauri::command]
pub async fn list_processes(
    _state: State<'_, AppState>,
    filter: Option<String>,
    sort_by: Option<String>,
) -> NexusResult<ProcessListResponse> {
    run_blocking(move || system::list_processes(filter, sort_by)).await
}

#[tauri::command]
pub async fn get_process_detail(
    _state: State<'_, AppState>,
    pid: i32,
) -> NexusResult<ProcessDetail> {
    run_blocking(move || system::get_process_detail(pid)).await
}

#[tauri::command]
pub async fn send_process_signal(
    state: State<'_, AppState>,
    request: ProcessActionRequest,
) -> NexusResult<()> {
    let target = format!("pid:{}", request.pid);
    let action = format!("signal:{:?}", request.signal);
    let result = run_blocking(move || system::send_process_signal(request)).await;
    match &result {
        Ok(()) => record_audit_entry(&state, "processes", &action, &target, false, "success", None),
        Err(err) => record_audit_entry(
            &state,
            "processes",
            &action,
            &target,
            false,
            outcome_for_error(err),
            Some(err.message_str()),
        ),
    }
    result
}

#[tauri::command]
pub async fn set_process_priority(
    state: State<'_, AppState>,
    request: ProcessPriorityRequest,
) -> NexusResult<()> {
    let target = format!("pid:{}", request.pid);
    let action = format!("renice:{}", request.nice);
    let result = run_blocking(move || system::set_process_priority(request)).await;
    match &result {
        Ok(()) => record_audit_entry(&state, "processes", &action, &target, false, "success", None),
        Err(err) => record_audit_entry(
            &state,
            "processes",
            &action,
            &target,
            false,
            outcome_for_error(err),
            Some(err.message_str()),
        ),
    }
    result
}

// --- Service Manager (Module 8) ---

#[tauri::command]
pub async fn list_services(
    _state: State<'_, AppState>,
    scope: ServiceScope,
) -> NexusResult<Vec<ServiceUnitInfo>> {
    run_blocking(move || system::list_services(scope)).await
}

#[tauri::command]
pub async fn get_service_detail(
    _state: State<'_, AppState>,
    name: String,
    scope: ServiceScope,
) -> NexusResult<ServiceUnitDetail> {
    run_blocking(move || system::get_service_detail(&name, scope)).await
}

#[tauri::command]
pub async fn control_service(
    state: State<'_, AppState>,
    name: String,
    scope: ServiceScope,
    action: ServiceAction,
) -> NexusResult<ServiceUnitInfo> {
    let target = format!("{scope:?}:{name}");
    let action_label = format!("service:{action:?}");
    let elevated = scope == ServiceScope::System;
    let name_for_task = name;
    let result = run_blocking(move || system::control_service(&name_for_task, scope, action)).await;
    match &result {
        Ok(unit) => record_audit_entry(
            &state,
            "services",
            &action_label,
            &target,
            elevated,
            "success",
            Some(&format!(
                "active_state={}, sub_state={}",
                unit.active_state, unit.sub_state
            )),
        ),
        Err(err) => record_audit_entry(
            &state,
            "services",
            &action_label,
            &target,
            elevated,
            outcome_for_error(err),
            Some(err.message_str()),
        ),
    }
    result
}

#[tauri::command]
pub async fn get_service_logs(
    _state: State<'_, AppState>,
    request: ServiceLogsRequest,
) -> NexusResult<ServiceLogsResponse> {
    run_blocking(move || system::get_service_logs(request)).await
}

// --- Network Center (Module 9) ---

#[tauri::command]
pub async fn get_network_overview(_state: State<'_, AppState>) -> NexusResult<NetworkOverview> {
    run_blocking(system::get_network_overview).await
}

#[tauri::command]
pub async fn list_network_connections(
    _state: State<'_, AppState>,
    listening_only: Option<bool>,
) -> NexusResult<Vec<SocketConnection>> {
    run_blocking(move || system::list_network_connections(listening_only)).await
}

#[tauri::command]
pub async fn run_network_diagnostic(
    _state: State<'_, AppState>,
    kind: NetworkDiagnosticKind,
    target: String,
) -> NexusResult<NetworkDiagnosticResult> {
    run_blocking(move || system::run_network_diagnostic(kind, target)).await
}
