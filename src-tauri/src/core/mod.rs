//! Core application services domain (owned by `rust-core` in Wave 2).
//!
//! Planned submodules:
//! - `db`: SQLite WAL connection & schema migrations
//! - `settings`: Persisted `AppSettings` DAO
//! - `audit`: Append-only redacted audit log
//! - `monitor`: Adaptive telemetry polling loop & history persistence
//! - `terminal`: `portable-pty` session lifecycle & event streaming
//! - `automation`: Safe workflow definitions, scheduler & run history
//! - `ai`: Optional local/user-configured AI assistant client

use crate::models::AppBootstrapInfo;
use crate::state::AppState;

pub const APP_IDENTIFIER: &str = "io.github.nexuslinux.nexus";
pub const APP_NAME: &str = "NEXUS";

/// Build honest bootstrap metadata from current `AppState`.
pub fn build_bootstrap_info(state: &AppState) -> AppBootstrapInfo {
    AppBootstrapInfo {
        app_name: APP_NAME.to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        identifier: APP_IDENTIFIER.to_string(),
        data_dir: state.data_dir.to_string_lossy().into_owned(),
        db_path: state.db_path.to_string_lossy().into_owned(),
        db_ready: state.is_db_ready(),
        settings: state.current_settings(),
        capabilities: vec!["core:default".to_string()],
    }
}
