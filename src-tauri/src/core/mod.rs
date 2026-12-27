//! Core application services domain for Project NEXUS.
//!
//! Submodules:
//! - `db`: SQLite WAL connection, idempotent schema migrations & retention pruning
//! - `settings`: Validated persistent `AppSettings` DAO & live state sync
//! - `audit`: Append-only redacted audit log
//! - `monitor`: Adaptive telemetry polling scheduler & historical time-series DAO
//! - `terminal`: Genuine Linux `portable-pty` session lifecycle & event streaming
//! - `automation`: Safe workflow CRUD, explicit execution & systemd timer helpers
//! - `ai`: Optional, local-first, provider-independent AI assistant

pub mod ai;
pub mod audit;
pub mod automation;
pub mod db;
pub mod monitor;
pub mod settings;
pub mod terminal;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use tauri::{AppHandle, Manager};

use crate::error::{NexusError, NexusResult};
use crate::models::AppBootstrapInfo;
use crate::state::AppState;

pub const APP_IDENTIFIER: &str = "io.github.nexuslinux.nexus";
pub const APP_NAME: &str = "NEXUS";

const DISALLOWED_OPEN_PREFIXES: &[&str] = &["/proc", "/sys", "/dev"];

/// Initialize NEXUS core runtime on application boot:
/// 1. Open SQLite database in WAL mode and apply idempotent schema migrations.
/// 2. Load persisted `AppSettings` (syncing secure AI key status).
/// 3. Start the single adaptive monitoring background scheduler.
/// 4. Record boot event in the audit log.
pub fn initialize_app(app_handle: &AppHandle) -> NexusResult<()> {
    let state = app_handle.state::<AppState>();

    db::init_db_in_state(&state)?;

    if let Err(err) = settings::load_settings(&state) {
        tracing::warn!("Failed to load persisted settings on boot, using defaults: {err}");
    }

    monitor::start_monitor_loop(app_handle.clone());

    audit::record_audit_entry(
        &state,
        "core",
        "app_initialize",
        APP_IDENTIFIER,
        false,
        "success",
        Some(&format!("version={}", env!("CARGO_PKG_VERSION"))),
    );

    Ok(())
}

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

/// Validate a local filesystem path before handing it to `xdg-open`.
pub fn validate_path_for_open(raw_path: &str) -> NexusResult<PathBuf> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() || trimmed.len() > 4096 {
        return Err(NexusError::validation(
            "Path must be between 1 and 4096 characters",
        ));
    }
    if trimmed.contains('\0') || trimmed.chars().any(|c| c.is_control()) {
        return Err(NexusError::validation(
            "Path contains disallowed control characters",
        ));
    }
    if trimmed.starts_with('-') {
        return Err(NexusError::validation(
            "Path must not start with '-' (flag injection prevented)",
        ));
    }

    let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
        dirs::home_dir()
            .ok_or_else(|| NexusError::validation("Cannot resolve home directory"))?
            .join(rest)
    } else if trimmed == "~" {
        dirs::home_dir().ok_or_else(|| NexusError::validation("Cannot resolve home directory"))?
    } else {
        PathBuf::from(trimmed)
    };

    if !expanded.is_absolute() {
        return Err(NexusError::validation(
            "Path must be an absolute filesystem path",
        ));
    }

    let canonical = std::fs::canonicalize(&expanded).map_err(|_| {
        NexusError::not_found(format!("Path does not exist: '{}'", expanded.display()))
    })?;

    for prefix in DISALLOWED_OPEN_PREFIXES {
        if canonical == Path::new(prefix) || canonical.starts_with(prefix) {
            return Err(NexusError::policy_blocked(
                "Opening kernel virtual filesystems is blocked",
                format!("Rejected path: '{}'", canonical.display()),
            ));
        }
    }

    let meta = std::fs::metadata(&canonical)?;
    if !(meta.is_file() || meta.is_dir()) {
        return Err(NexusError::validation(
            "Only regular files and directories can be opened",
        ));
    }

    Ok(canonical)
}

/// Validate a local path and open it with the desktop's default handler via `xdg-open` (`argv` only).
pub fn open_path_safely(state: &AppState, path: String) -> NexusResult<()> {
    let canonical = validate_path_for_open(&path)?;
    let canonical_str = canonical.to_string_lossy().into_owned();

    // Canonical paths on Linux always begin with '/', preventing option flag injection.
    let xdg_open = crate::security::resolve_binary_path("xdg-open")?;
    let mut cmd = Command::new(xdg_open);
    cmd.arg(&canonical);
    for var in crate::security::DANGEROUS_ENV_VARS {
        cmd.env_remove(var);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| NexusError::CommandFailed {
            message: "Failed to launch xdg-open".to_string(),
            details: Some(err.to_string()),
        })?;

    audit::record_audit_entry(
        state,
        "core",
        "open_path",
        &canonical_str,
        false,
        "success",
        None,
    );

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_paths_safely_for_open() {
        assert!(validate_path_for_open("").is_err());
        assert!(validate_path_for_open("-rf").is_err());
        assert!(validate_path_for_open("relative/path").is_err());
        assert!(validate_path_for_open("/proc/1/cmdline").is_err());
        assert!(validate_path_for_open("/dev/null").is_err());
        assert!(validate_path_for_open("/nonexistent-nexus-path-xyz").is_err());

        let valid = validate_path_for_open("/tmp").expect("/tmp is a valid directory");
        assert!(valid.is_absolute());
        assert!(valid.is_dir());
    }
}
