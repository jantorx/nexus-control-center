use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeMode {
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AccentColor {
    Cobalt,
    Emerald,
    Amber,
    Violet,
    Rose,
    Slate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DensityMode {
    Comfortable,
    Compact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PollingMode {
    Active,
    Background,
    Paused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TemperatureUnit {
    Celsius,
    Fahrenheit,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PollingConfig {
    pub active_interval_ms: u64,
    pub background_interval_ms: u64,
    pub process_interval_ms: u64,
    pub pause_when_hidden: bool,
    pub history_retention_hours: u32,
    pub persist_history_interval_secs: u64,
}

impl Default for PollingConfig {
    fn default() -> Self {
        Self {
            active_interval_ms: 1000,
            background_interval_ms: 3000,
            process_interval_ms: 2000,
            pause_when_hidden: true,
            history_retention_hours: 24,
            persist_history_interval_secs: 10,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorPreferences {
    pub show_per_core_cpu: bool,
    pub temperature_unit: TemperatureUnit,
    pub default_process_sort: String,
    pub hide_kernel_threads: bool,
}

impl Default for MonitorPreferences {
    fn default() -> Self {
        Self {
            show_per_core_cpu: true,
            temperature_unit: TemperatureUnit::Celsius,
            default_process_sort: "cpu".to_string(),
            hide_kernel_threads: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityPreferences {
    pub confirm_process_kill: bool,
    pub confirm_service_stop: bool,
    pub confirm_package_actions: bool,
    pub allow_custom_automation_commands: bool,
    pub installer_scan_dirs: Vec<String>,
}

impl Default for SecurityPreferences {
    fn default() -> Self {
        let mut scan_dirs = Vec::new();
        if let Some(dl) = dirs::download_dir() {
            scan_dirs.push(dl.to_string_lossy().into_owned());
        }
        if let Some(home) = dirs::home_dir() {
            scan_dirs.push(home.join("Applications").to_string_lossy().into_owned());
        }
        Self {
            confirm_process_kill: true,
            confirm_service_stop: true,
            confirm_package_actions: true,
            allow_custom_automation_commands: false,
            installer_scan_dirs: scan_dirs,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AiProvider {
    Disabled,
    Ollama,
    OpenaiCompatible,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfig {
    pub enabled: bool,
    pub provider: AiProvider,
    pub endpoint_url: String,
    pub model: String,
    pub api_key_configured: bool,
    pub api_key_input: Option<String>,
    pub include_system_summary: bool,
    pub max_context_tokens: u32,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: AiProvider::Disabled,
            endpoint_url: "http://127.0.0.1:11434".to_string(),
            model: "llama3.2".to_string(),
            api_key_configured: false,
            api_key_input: None,
            include_system_summary: false,
            max_context_tokens: 4096,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub theme: ThemeMode,
    pub accent: AccentColor,
    pub density: DensityMode,
    pub sidebar_collapsed: bool,
    pub start_module: String,
    pub polling: PollingConfig,
    pub monitor: MonitorPreferences,
    pub security: SecurityPreferences,
    pub ai: AiConfig,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            accent: AccentColor::Cobalt,
            density: DensityMode::Comfortable,
            sidebar_collapsed: false,
            start_module: "overview".to_string(),
            polling: PollingConfig::default(),
            monitor: MonitorPreferences::default(),
            security: SecurityPreferences::default(),
            ai: AiConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppBootstrapInfo {
    pub app_name: String,
    pub version: String,
    pub identifier: String,
    pub data_dir: String,
    pub db_path: String,
    pub db_ready: bool,
    pub settings: AppSettings,
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitoringState {
    pub mode: PollingMode,
    pub active_module: Option<String>,
    pub current_interval_ms: u64,
    pub is_running: bool,
    pub samples_recorded: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricsHistoryQuery {
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
    pub max_points: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricsHistoryPoint {
    pub timestamp_ms: i64,
    pub cpu_percent: f64,
    pub mem_used_bytes: u64,
    pub mem_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub gpu_percent: Option<f64>,
    pub disk_read_bps: u64,
    pub disk_write_bps: u64,
    pub net_rx_bps: u64,
    pub net_tx_bps: u64,
    pub max_temp_c: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AlertSeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemAlert {
    pub id: String,
    pub timestamp_ms: i64,
    pub severity: AlertSeverity,
    pub module: String,
    pub title: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AuditOutcome {
    Success,
    Denied,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditLogEntry {
    pub id: i64,
    pub timestamp_ms: i64,
    pub module: String,
    pub action: String,
    pub target: String,
    pub elevated: bool,
    pub outcome: AuditOutcome,
    pub detail: String,
}

// --- Integrated Terminal (Module 10) ---

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalSessionInfo {
    pub session_id: String,
    pub title: String,
    pub shell: String,
    pub cwd: String,
    pub cols: u16,
    pub rows: u16,
    pub created_at_ms: i64,
    pub alive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalSpawnRequest {
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub shell: Option<String>,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalWriteRequest {
    pub session_id: String,
    pub data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalResizeRequest {
    pub session_id: String,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalOutputEvent {
    pub session_id: String,
    pub data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalExitEvent {
    pub session_id: String,
    pub exit_code: Option<i32>,
}

// --- Automation Center (Module 11) ---

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum AutomationTrigger {
    Manual,
    Interval {
        every_minutes: u32,
    },
    Schedule {
        cron_expr: String,
    },
    Threshold {
        metric: String,
        operator: String,
        value: f64,
        duration_secs: u32,
    },
    Startup,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum AutomationAction {
    RefreshPackages,
    CleanupSafeCaches,
    RunHealthCheck,
    RestartService {
        service_name: String,
        scope: String,
    },
    RunApprovedCommand {
        program: String,
        args: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutomationRunStatus {
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationTask {
    pub id: String,
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub trigger: AutomationTrigger,
    pub action: AutomationAction,
    pub requires_elevation: bool,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub last_run_at_ms: Option<i64>,
    pub last_status: Option<AutomationRunStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateAutomationTaskRequest {
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub trigger: AutomationTrigger,
    pub action: AutomationAction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAutomationTaskRequest {
    pub id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub enabled: Option<bool>,
    pub trigger: Option<AutomationTrigger>,
    pub action: Option<AutomationAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRunRecord {
    pub id: String,
    pub task_id: String,
    pub task_name: String,
    pub started_at_ms: i64,
    pub finished_at_ms: Option<i64>,
    pub status: AutomationRunStatus,
    pub summary: String,
    pub output_log: String,
}

// --- Optional AI Assistant (Module 12) ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AiContextScope {
    None,
    HostSummary,
    MetricsSnapshot,
    StorageSummary,
    ServiceIssues,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStatus {
    pub enabled: bool,
    pub provider: AiProvider,
    pub model: String,
    pub endpoint_url: String,
    pub reachable: bool,
    pub status_message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AiRole {
    User,
    Assistant,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiActionSuggestion {
    pub label: String,
    pub module: String,
    pub description: String,
    pub command_preview: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiChatMessage {
    pub id: String,
    pub session_id: String,
    pub role: AiRole,
    pub content: String,
    pub context_scope: Option<AiContextScope>,
    pub suggestions: Vec<AiActionSuggestion>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiChatRequest {
    pub session_id: String,
    pub prompt: String,
    pub context_scope: AiContextScope,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiChatResponse {
    pub user_message: AiChatMessage,
    pub assistant_message: AiChatMessage,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tagged_automation_enums_serialize_in_camel_case() {
        let trigger = AutomationTrigger::Threshold {
            metric: "cpu".into(),
            operator: ">".into(),
            value: 90.0,
            duration_secs: 30,
        };
        let trigger_json = serde_json::to_value(&trigger).expect("serialize trigger");
        assert_eq!(trigger_json["type"], "threshold");
        assert_eq!(trigger_json["durationSecs"], 30);

        let action = AutomationAction::RestartService {
            service_name: "docker.service".into(),
            scope: "system".into(),
        };
        let action_json = serde_json::to_value(&action).expect("serialize action");
        assert_eq!(action_json["type"], "restartService");
        assert_eq!(action_json["serviceName"], "docker.service");

        let roundtrip: AutomationAction =
            serde_json::from_value(action_json).expect("deserialize action");
        match roundtrip {
            AutomationAction::RestartService { service_name, .. } => {
                assert_eq!(service_name, "docker.service");
            }
            _ => panic!("unexpected variant"),
        }
    }

    #[test]
    fn default_settings_roundtrip_camel_case() {
        let settings = AppSettings::default();
        let val = serde_json::to_value(&settings).expect("serialize settings");
        assert_eq!(val["theme"], "dark");
        assert_eq!(val["accent"], "cobalt");
        assert_eq!(val["polling"]["activeIntervalMs"], 1000);
        assert_eq!(val["ai"]["provider"], "disabled");
        let parsed: AppSettings = serde_json::from_value(val).expect("deserialize settings");
        assert_eq!(parsed.theme, ThemeMode::Dark);
    }
}
