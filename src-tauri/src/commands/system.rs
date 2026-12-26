use tauri::State;

use crate::error::{NexusError, NexusResult};
use crate::models::{
    HostInfo, NetworkDiagnosticKind, NetworkDiagnosticResult, NetworkOverview,
    ProcessActionRequest, ProcessDetail, ProcessListResponse, ProcessPriorityRequest,
    ServiceAction, ServiceLogsRequest, ServiceLogsResponse, ServiceScope, ServiceUnitDetail,
    ServiceUnitInfo, SocketConnection, SystemMetricsSnapshot,
};
use crate::state::AppState;

// --- Overview & System Monitor (Module 1) ---

#[tauri::command]
pub async fn get_host_info(state: State<'_, AppState>) -> NexusResult<HostInfo> {
    let _ = state;
    Err(NexusError::not_implemented("system::get_host_info"))
}

#[tauri::command]
pub async fn get_system_metrics(
    state: State<'_, AppState>,
) -> NexusResult<SystemMetricsSnapshot> {
    let _ = state;
    Err(NexusError::not_implemented("system::get_system_metrics"))
}

// --- Process Manager (Module 7) ---

#[tauri::command]
pub async fn list_processes(
    state: State<'_, AppState>,
    filter: Option<String>,
    sort_by: Option<String>,
) -> NexusResult<ProcessListResponse> {
    let _ = (state, filter, sort_by);
    Err(NexusError::not_implemented("system::list_processes"))
}

#[tauri::command]
pub async fn get_process_detail(
    state: State<'_, AppState>,
    pid: i32,
) -> NexusResult<ProcessDetail> {
    let _ = (state, pid);
    Err(NexusError::not_implemented("system::get_process_detail"))
}

#[tauri::command]
pub async fn send_process_signal(
    state: State<'_, AppState>,
    request: ProcessActionRequest,
) -> NexusResult<()> {
    let _ = (state, request);
    Err(NexusError::not_implemented("system::send_process_signal"))
}

#[tauri::command]
pub async fn set_process_priority(
    state: State<'_, AppState>,
    request: ProcessPriorityRequest,
) -> NexusResult<()> {
    let _ = (state, request);
    Err(NexusError::not_implemented("system::set_process_priority"))
}

// --- Service Manager (Module 8) ---

#[tauri::command]
pub async fn list_services(
    state: State<'_, AppState>,
    scope: ServiceScope,
) -> NexusResult<Vec<ServiceUnitInfo>> {
    let _ = (state, scope);
    Err(NexusError::not_implemented("system::list_services"))
}

#[tauri::command]
pub async fn get_service_detail(
    state: State<'_, AppState>,
    name: String,
    scope: ServiceScope,
) -> NexusResult<ServiceUnitDetail> {
    let _ = (state, name, scope);
    Err(NexusError::not_implemented("system::get_service_detail"))
}

#[tauri::command]
pub async fn control_service(
    state: State<'_, AppState>,
    name: String,
    scope: ServiceScope,
    action: ServiceAction,
) -> NexusResult<ServiceUnitInfo> {
    let _ = (state, name, scope, action);
    Err(NexusError::not_implemented("system::control_service"))
}

#[tauri::command]
pub async fn get_service_logs(
    state: State<'_, AppState>,
    request: ServiceLogsRequest,
) -> NexusResult<ServiceLogsResponse> {
    let _ = (state, request);
    Err(NexusError::not_implemented("system::get_service_logs"))
}

// --- Network Center (Module 9) ---

#[tauri::command]
pub async fn get_network_overview(state: State<'_, AppState>) -> NexusResult<NetworkOverview> {
    let _ = state;
    Err(NexusError::not_implemented("system::get_network_overview"))
}

#[tauri::command]
pub async fn list_network_connections(
    state: State<'_, AppState>,
    listening_only: Option<bool>,
) -> NexusResult<Vec<SocketConnection>> {
    let _ = (state, listening_only);
    Err(NexusError::not_implemented(
        "system::list_network_connections",
    ))
}

#[tauri::command]
pub async fn run_network_diagnostic(
    state: State<'_, AppState>,
    kind: NetworkDiagnosticKind,
    target: String,
) -> NexusResult<NetworkDiagnosticResult> {
    let _ = (state, kind, target);
    Err(NexusError::not_implemented(
        "system::run_network_diagnostic",
    ))
}
