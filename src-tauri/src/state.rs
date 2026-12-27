use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex, RwLock};

use portable_pty::MasterPty;
use rusqlite::Connection;
use tokio::sync::Mutex as TokioMutex;

use crate::models::{
    AppSettings, MonitoringState, PollingMode, SystemMetricsSnapshot, TerminalSessionInfo,
};

/// Active PTY terminal handles stored in `AppState`.
pub struct PtySessionHandle {
    pub info: TerminalSessionInfo,
    pub master: Box<dyn MasterPty + Send>,
    pub writer: Box<dyn Write + Send>,
}

/// Live monitoring controller state shared between commands and the polling loop.
#[derive(Debug, Clone)]
pub struct MonitoringController {
    pub mode: PollingMode,
    pub active_module: Option<String>,
    pub current_interval_ms: u64,
    pub is_running: bool,
    pub samples_recorded: u64,
}

impl Default for MonitoringController {
    fn default() -> Self {
        Self {
            mode: PollingMode::Active,
            active_module: Some("overview".to_string()),
            current_interval_ms: 1000,
            is_running: false,
            samples_recorded: 0,
        }
    }
}

impl MonitoringController {
    pub fn snapshot(&self) -> MonitoringState {
        MonitoringState {
            mode: self.mode,
            active_module: self.active_module.clone(),
            current_interval_ms: self.current_interval_ms,
            is_running: self.is_running,
            samples_recorded: self.samples_recorded,
        }
    }
}

/// Cached plan entry verified before executing destructive or elevated operations.
#[derive(Debug, Clone)]
pub struct CachedPlan {
    pub plan_hash: String,
    pub kind: String,
    pub summary: String,
    pub created_at_ms: i64,
}

/// Global application state managed by Tauri across all IPC commands.
#[derive(Clone)]
pub struct AppState {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub db: Arc<StdMutex<Option<Connection>>>,
    pub settings: Arc<RwLock<AppSettings>>,
    pub monitoring: Arc<StdMutex<MonitoringController>>,
    pub latest_metrics: Arc<RwLock<Option<SystemMetricsSnapshot>>>,
    pub package_op_lock: Arc<TokioMutex<()>>,
    pub terminals: Arc<StdMutex<HashMap<String, PtySessionHandle>>>,
    pub cached_plans: Arc<RwLock<HashMap<String, CachedPlan>>>,
}

impl AppState {
    pub fn new() -> Self {
        let base_data_dir = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("nexus");
        let db_path = base_data_dir.join("nexus.db");

        Self {
            data_dir: base_data_dir,
            db_path,
            db: Arc::new(StdMutex::new(None)),
            settings: Arc::new(RwLock::new(AppSettings::default())),
            monitoring: Arc::new(StdMutex::new(MonitoringController::default())),
            latest_metrics: Arc::new(RwLock::new(None)),
            package_op_lock: Arc::new(TokioMutex::new(())),
            terminals: Arc::new(StdMutex::new(HashMap::new())),
            cached_plans: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn is_db_ready(&self) -> bool {
        self.db
            .lock()
            .map(|guard| guard.is_some())
            .unwrap_or(false)
    }

    pub fn current_settings(&self) -> AppSettings {
        self.settings
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
