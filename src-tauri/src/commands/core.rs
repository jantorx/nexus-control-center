use tauri::State;

use crate::core::build_bootstrap_info;
use crate::error::{NexusError, NexusResult};
use crate::models::{
    AiChatMessage, AiChatRequest, AiChatResponse, AiStatus, AppBootstrapInfo, AppSettings,
    AuditLogEntry, AutomationRunRecord, AutomationTask, CreateAutomationTaskRequest,
    MetricsHistoryPoint, MetricsHistoryQuery, MonitoringState, PollingMode, TerminalResizeRequest,
    TerminalSessionInfo, TerminalSpawnRequest, TerminalWriteRequest, UpdateAutomationTaskRequest,
};
use crate::state::AppState;

#[tauri::command]
pub async fn get_app_bootstrap(state: State<'_, AppState>) -> NexusResult<AppBootstrapInfo> {
    Ok(build_bootstrap_info(&state))
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> NexusResult<AppSettings> {
    Ok(state.current_settings())
}

#[tauri::command]
pub async fn update_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> NexusResult<AppSettings> {
    let _ = (state, settings);
    Err(NexusError::not_implemented("core::update_settings"))
}

#[tauri::command]
pub async fn get_monitoring_state(state: State<'_, AppState>) -> NexusResult<MonitoringState> {
    let guard = state
        .monitoring
        .lock()
        .map_err(|_| NexusError::internal("Monitoring state lock poisoned"))?;
    Ok(guard.snapshot())
}

#[tauri::command]
pub async fn set_monitoring_mode(
    state: State<'_, AppState>,
    mode: PollingMode,
    active_module: Option<String>,
) -> NexusResult<MonitoringState> {
    let _ = (state, mode, active_module);
    Err(NexusError::not_implemented("core::set_monitoring_mode"))
}

#[tauri::command]
pub async fn get_metrics_history(
    state: State<'_, AppState>,
    query: MetricsHistoryQuery,
) -> NexusResult<Vec<MetricsHistoryPoint>> {
    let _ = (state, query);
    Err(NexusError::not_implemented("core::get_metrics_history"))
}

#[tauri::command]
pub async fn get_audit_log(
    state: State<'_, AppState>,
    limit: Option<u32>,
    module: Option<String>,
) -> NexusResult<Vec<AuditLogEntry>> {
    let _ = (state, limit, module);
    Err(NexusError::not_implemented("core::get_audit_log"))
}

// --- Integrated Terminal (Module 10) ---

#[tauri::command]
pub async fn terminal_spawn(
    state: State<'_, AppState>,
    request: TerminalSpawnRequest,
) -> NexusResult<TerminalSessionInfo> {
    let _ = (state, request);
    Err(NexusError::not_implemented("core::terminal_spawn"))
}

#[tauri::command]
pub async fn terminal_write(
    state: State<'_, AppState>,
    request: TerminalWriteRequest,
) -> NexusResult<()> {
    let _ = (state, request);
    Err(NexusError::not_implemented("core::terminal_write"))
}

#[tauri::command]
pub async fn terminal_resize(
    state: State<'_, AppState>,
    request: TerminalResizeRequest,
) -> NexusResult<()> {
    let _ = (state, request);
    Err(NexusError::not_implemented("core::terminal_resize"))
}

#[tauri::command]
pub async fn terminal_close(
    state: State<'_, AppState>,
    session_id: String,
) -> NexusResult<()> {
    let _ = (state, session_id);
    Err(NexusError::not_implemented("core::terminal_close"))
}

#[tauri::command]
pub async fn terminal_list_sessions(
    state: State<'_, AppState>,
) -> NexusResult<Vec<TerminalSessionInfo>> {
    let _ = state;
    Err(NexusError::not_implemented("core::terminal_list_sessions"))
}

// --- Automation Center (Module 11) ---

#[tauri::command]
pub async fn list_automation_tasks(
    state: State<'_, AppState>,
) -> NexusResult<Vec<AutomationTask>> {
    let _ = state;
    Err(NexusError::not_implemented("core::list_automation_tasks"))
}

#[tauri::command]
pub async fn create_automation_task(
    state: State<'_, AppState>,
    request: CreateAutomationTaskRequest,
) -> NexusResult<AutomationTask> {
    let _ = (state, request);
    Err(NexusError::not_implemented("core::create_automation_task"))
}

#[tauri::command]
pub async fn update_automation_task(
    state: State<'_, AppState>,
    request: UpdateAutomationTaskRequest,
) -> NexusResult<AutomationTask> {
    let _ = (state, request);
    Err(NexusError::not_implemented("core::update_automation_task"))
}

#[tauri::command]
pub async fn delete_automation_task(
    state: State<'_, AppState>,
    task_id: String,
) -> NexusResult<()> {
    let _ = (state, task_id);
    Err(NexusError::not_implemented("core::delete_automation_task"))
}

#[tauri::command]
pub async fn run_automation_task_now(
    state: State<'_, AppState>,
    task_id: String,
) -> NexusResult<AutomationRunRecord> {
    let _ = (state, task_id);
    Err(NexusError::not_implemented("core::run_automation_task_now"))
}

#[tauri::command]
pub async fn list_automation_runs(
    state: State<'_, AppState>,
    task_id: Option<String>,
    limit: Option<u32>,
) -> NexusResult<Vec<AutomationRunRecord>> {
    let _ = (state, task_id, limit);
    Err(NexusError::not_implemented("core::list_automation_runs"))
}

// --- Optional AI Assistant (Module 12) ---

#[tauri::command]
pub async fn get_ai_status(state: State<'_, AppState>) -> NexusResult<AiStatus> {
    let _ = state;
    Err(NexusError::not_implemented("core::get_ai_status"))
}

#[tauri::command]
pub async fn ai_send_message(
    state: State<'_, AppState>,
    request: AiChatRequest,
) -> NexusResult<AiChatResponse> {
    let _ = (state, request);
    Err(NexusError::not_implemented("core::ai_send_message"))
}

#[tauri::command]
pub async fn ai_list_messages(
    state: State<'_, AppState>,
    session_id: String,
) -> NexusResult<Vec<AiChatMessage>> {
    let _ = (state, session_id);
    Err(NexusError::not_implemented("core::ai_list_messages"))
}

#[tauri::command]
pub async fn ai_clear_session(
    state: State<'_, AppState>,
    session_id: String,
) -> NexusResult<()> {
    let _ = (state, session_id);
    Err(NexusError::not_implemented("core::ai_clear_session"))
}

#[tauri::command]
pub async fn open_path_safely(state: State<'_, AppState>, path: String) -> NexusResult<()> {
    let _ = (state, path);
    Err(NexusError::not_implemented("core::open_path_safely"))
}
