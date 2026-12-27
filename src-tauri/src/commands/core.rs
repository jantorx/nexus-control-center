use tauri::{AppHandle, State};

use crate::core::{ai, audit, automation, build_bootstrap_info, monitor, open_path_safely as core_open_path_safely, settings as core_settings, terminal};
use crate::error::NexusResult;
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
    core_settings::update_settings(&state, settings)
}

#[tauri::command]
pub async fn get_monitoring_state(state: State<'_, AppState>) -> NexusResult<MonitoringState> {
    monitor::get_monitoring_state(&state)
}

#[tauri::command]
pub async fn set_monitoring_mode(
    state: State<'_, AppState>,
    mode: PollingMode,
    active_module: Option<String>,
) -> NexusResult<MonitoringState> {
    monitor::set_monitoring_mode(&state, mode, active_module)
}

#[tauri::command]
pub async fn get_metrics_history(
    state: State<'_, AppState>,
    query: MetricsHistoryQuery,
) -> NexusResult<Vec<MetricsHistoryPoint>> {
    monitor::get_metrics_history(&state, query)
}

#[tauri::command]
pub async fn get_audit_log(
    state: State<'_, AppState>,
    limit: Option<u32>,
    module: Option<String>,
) -> NexusResult<Vec<AuditLogEntry>> {
    audit::get_audit_log(&state, limit, module)
}

// --- Integrated Terminal (Module 10) ---

#[tauri::command]
pub async fn terminal_spawn(
    app: AppHandle,
    state: State<'_, AppState>,
    request: TerminalSpawnRequest,
) -> NexusResult<TerminalSessionInfo> {
    terminal::terminal_spawn(app, &state, request)
}

#[tauri::command]
pub async fn terminal_write(
    state: State<'_, AppState>,
    request: TerminalWriteRequest,
) -> NexusResult<()> {
    terminal::terminal_write(&state, request)
}

#[tauri::command]
pub async fn terminal_resize(
    state: State<'_, AppState>,
    request: TerminalResizeRequest,
) -> NexusResult<()> {
    terminal::terminal_resize(&state, request)
}

#[tauri::command]
pub async fn terminal_close(
    state: State<'_, AppState>,
    session_id: String,
) -> NexusResult<()> {
    terminal::terminal_close(&state, session_id)
}

#[tauri::command]
pub async fn terminal_list_sessions(
    state: State<'_, AppState>,
) -> NexusResult<Vec<TerminalSessionInfo>> {
    terminal::terminal_list_sessions(&state)
}

// --- Automation Center (Module 11) ---

#[tauri::command]
pub async fn list_automation_tasks(
    state: State<'_, AppState>,
) -> NexusResult<Vec<AutomationTask>> {
    automation::list_automation_tasks(&state)
}

#[tauri::command]
pub async fn create_automation_task(
    state: State<'_, AppState>,
    request: CreateAutomationTaskRequest,
) -> NexusResult<AutomationTask> {
    automation::create_automation_task(&state, request)
}

#[tauri::command]
pub async fn update_automation_task(
    state: State<'_, AppState>,
    request: UpdateAutomationTaskRequest,
) -> NexusResult<AutomationTask> {
    automation::update_automation_task(&state, request)
}

#[tauri::command]
pub async fn delete_automation_task(
    state: State<'_, AppState>,
    task_id: String,
) -> NexusResult<()> {
    automation::delete_automation_task(&state, task_id)
}

#[tauri::command]
pub async fn run_automation_task_now(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
) -> NexusResult<AutomationRunRecord> {
    automation::run_automation_task_now(Some(app), &state, task_id).await
}

#[tauri::command]
pub async fn list_automation_runs(
    state: State<'_, AppState>,
    task_id: Option<String>,
    limit: Option<u32>,
) -> NexusResult<Vec<AutomationRunRecord>> {
    automation::list_automation_runs(&state, task_id, limit)
}

// --- Optional AI Assistant (Module 12) ---

#[tauri::command]
pub async fn get_ai_status(state: State<'_, AppState>) -> NexusResult<AiStatus> {
    ai::get_ai_status(&state).await
}

#[tauri::command]
pub async fn ai_send_message(
    state: State<'_, AppState>,
    request: AiChatRequest,
) -> NexusResult<AiChatResponse> {
    ai::ai_send_message(&state, request).await
}

#[tauri::command]
pub async fn ai_list_messages(
    state: State<'_, AppState>,
    session_id: String,
) -> NexusResult<Vec<AiChatMessage>> {
    ai::ai_list_messages(&state, session_id)
}

#[tauri::command]
pub async fn ai_clear_session(
    state: State<'_, AppState>,
    session_id: String,
) -> NexusResult<()> {
    ai::ai_clear_session(&state, session_id)
}

#[tauri::command]
pub async fn open_path_safely(state: State<'_, AppState>, path: String) -> NexusResult<()> {
    core_open_path_safely(&state, path)
}
