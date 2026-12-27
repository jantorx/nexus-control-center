//! Persistent `AppSettings` validation, SQLite DAO, and live state synchronization.

use std::collections::HashSet;

use rusqlite::{params, OptionalExtension};

use crate::core::ai::{clear_api_key, has_api_key, store_api_key, validate_ai_endpoint};
use crate::core::audit::record_audit_entry;
use crate::core::db::{now_ms, with_db};
use crate::core::monitor::sync_interval_from_settings;
use crate::error::{NexusError, NexusResult};
use crate::models::{AiProvider, AppSettings};
use crate::state::AppState;

const SETTINGS_KEY: &str = "app_settings";

const VALID_START_MODULES: &[&str] = &[
    "overview",
    "monitor",
    "software",
    "installers",
    "packages",
    "storage",
    "processes",
    "services",
    "network",
    "terminal",
    "automation",
    "assistant",
    "settings",
];

const VALID_PROCESS_SORTS: &[&str] = &["cpu", "memory", "pid", "name", "user", "disk"];

const DISALLOWED_SCAN_DIRS: &[&str] = &["/", "/proc", "/sys", "/dev", "/boot", "/etc"];

/// Validate every bound and safety invariant of `AppSettings`.
pub fn validate_settings(settings: &AppSettings) -> NexusResult<()> {
    if !VALID_START_MODULES.contains(&settings.start_module.as_str()) {
        return Err(NexusError::validation_with_details(
            "Invalid start module",
            format!("Unsupported module '{}'", settings.start_module),
        ));
    }

    // Polling intervals and history retention bounds
    let polling = &settings.polling;
    if polling.active_interval_ms < 500 || polling.active_interval_ms > 60_000 {
        return Err(NexusError::validation(
            "Active polling interval must be between 500 ms and 60,000 ms",
        ));
    }
    if polling.background_interval_ms < 1_000 || polling.background_interval_ms > 300_000 {
        return Err(NexusError::validation(
            "Background polling interval must be between 1,000 ms and 300,000 ms",
        ));
    }
    if polling.background_interval_ms < polling.active_interval_ms {
        return Err(NexusError::validation(
            "Background polling interval must be greater than or equal to active polling interval",
        ));
    }
    if polling.process_interval_ms < 500 || polling.process_interval_ms > 60_000 {
        return Err(NexusError::validation(
            "Process polling interval must be between 500 ms and 60,000 ms",
        ));
    }
    if polling.history_retention_hours < 1 || polling.history_retention_hours > 720 {
        return Err(NexusError::validation(
            "Metrics history retention must be between 1 and 720 hours",
        ));
    }
    if polling.persist_history_interval_secs < 1 || polling.persist_history_interval_secs > 3600 {
        return Err(NexusError::validation(
            "History persistence interval must be between 1 and 3,600 seconds",
        ));
    }

    // Monitor preferences
    if !VALID_PROCESS_SORTS.contains(&settings.monitor.default_process_sort.as_str()) {
        return Err(NexusError::validation_with_details(
            "Invalid default process sort column",
            format!("Unsupported sort '{}'", settings.monitor.default_process_sort),
        ));
    }

    // Security / scan directories
    if settings.security.installer_scan_dirs.len() > 20 {
        return Err(NexusError::validation(
            "At most 20 installer scan directories may be configured",
        ));
    }
    for dir in &settings.security.installer_scan_dirs {
        let trimmed = dir.trim();
        if trimmed.is_empty() {
            return Err(NexusError::validation(
                "Installer scan directory path must not be empty",
            ));
        }
        if trimmed.contains('\0') || trimmed.chars().any(|c| c.is_control()) {
            return Err(NexusError::validation(
                "Installer scan directory contains disallowed control characters",
            ));
        }
        if !(trimmed.starts_with('/') || trimmed.starts_with("~/")) {
            return Err(NexusError::validation_with_details(
                "Installer scan directory must be an absolute path or start with '~/'",
                format!("Invalid path: '{trimmed}'"),
            ));
        }
        let normalized = trimmed.trim_end_matches('/');
        let compare = if normalized.is_empty() {
            "/"
        } else {
            normalized
        };
        if DISALLOWED_SCAN_DIRS.contains(&compare) {
            return Err(NexusError::policy_blocked(
                "System directory cannot be used as an installer scan directory",
                format!("Rejected directory: '{compare}'"),
            ));
        }
    }

    // AI settings
    let ai = &settings.ai;
    if ai.model.len() > 128 || ai.model.chars().any(|c| c.is_control()) {
        return Err(NexusError::validation(
            "AI model identifier must be at most 128 printable characters",
        ));
    }
    if ai.max_context_tokens < 256 || ai.max_context_tokens > 128_000 {
        return Err(NexusError::validation(
            "AI maxContextTokens must be between 256 and 128,000",
        ));
    }
    if (ai.enabled && ai.provider != AiProvider::Disabled) || !ai.endpoint_url.trim().is_empty() {
        validate_ai_endpoint(ai.endpoint_url.trim())?;
    }
    if let Some(ref key_input) = ai.api_key_input {
        let trimmed = key_input.trim();
        if trimmed.len() > 512 || trimmed.chars().any(|c| c.is_control()) {
            return Err(NexusError::validation(
                "API key contains invalid control characters or exceeds maximum length",
            ));
        }
    }

    Ok(())
}

/// Load persisted settings from SQLite into `state.settings`, falling back to defaults on first run.
pub fn load_settings(state: &AppState) -> NexusResult<AppSettings> {
    let stored_json: Option<String> = with_db(state, |conn| {
        let val = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = ?1",
                params![SETTINGS_KEY],
                |row| row.get(0),
            )
            .optional()?;
        Ok(val)
    })?;

    let mut loaded = match stored_json {
        Some(raw) => serde_json::from_str::<AppSettings>(&raw).unwrap_or_else(|err| {
            tracing::warn!("Failed to parse persisted settings JSON, falling back to defaults: {err}");
            AppSettings::default()
        }),
        None => AppSettings::default(),
    };

    // Never expose or keep plaintext API keys in AppSettings; compute status truthfully.
    loaded.ai.api_key_input = None;
    loaded.ai.api_key_configured = has_api_key(&state.data_dir);

    if let Ok(mut guard) = state.settings.write() {
        *guard = loaded.clone();
    }

    sync_interval_from_settings(state);
    Ok(loaded)
}

/// Validate, securely handle optional AI API key updates, persist to SQLite, sync in-memory
/// state and adaptive monitoring interval, and record an audit log entry.
pub fn update_settings(state: &AppState, mut incoming: AppSettings) -> NexusResult<AppSettings> {
    validate_settings(&incoming)?;

    // Normalize & deduplicate scan directories while preserving order.
    let mut seen = HashSet::new();
    let mut normalized_dirs = Vec::with_capacity(incoming.security.installer_scan_dirs.len());
    for dir in incoming.security.installer_scan_dirs.drain(..) {
        let trimmed = dir.trim().to_string();
        if seen.insert(trimmed.clone()) {
            normalized_dirs.push(trimmed);
        }
    }
    incoming.security.installer_scan_dirs = normalized_dirs;
    incoming.ai.endpoint_url = incoming.ai.endpoint_url.trim().to_string();
    incoming.ai.model = incoming.ai.model.trim().to_string();

    // Handle secure API key update or clear BEFORE serializing settings to SQLite.
    let mut api_key_action: Option<&str> = None;
    if let Some(raw_key) = incoming.ai.api_key_input.take() {
        let trimmed = raw_key.trim();
        if trimmed.is_empty() {
            clear_api_key(&state.data_dir)?;
            api_key_action = Some("cleared");
        } else {
            store_api_key(&state.data_dir, trimmed)?;
            api_key_action = Some("updated");
        }
    }

    // Guarantee api_key_input is ALWAYS None in SQLite, RAM, and IPC return payload.
    incoming.ai.api_key_input = None;
    incoming.ai.api_key_configured = has_api_key(&state.data_dir);

    let json = serde_json::to_string(&incoming)?;
    with_db(state, |conn| {
        conn.execute(
            "INSERT INTO settings (key, value_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET
                value_json = excluded.value_json,
                updated_at = excluded.updated_at",
            params![SETTINGS_KEY, json, now_ms()],
        )?;
        Ok(())
    })?;

    if let Ok(mut guard) = state.settings.write() {
        *guard = incoming.clone();
    } else {
        return Err(NexusError::internal("Settings lock poisoned"));
    }

    sync_interval_from_settings(state);

    let detail = format!(
        "theme={:?}, accent={:?}, activeIntervalMs={}, aiProvider={:?}, aiEnabled={}{}",
        incoming.theme,
        incoming.accent,
        incoming.polling.active_interval_ms,
        incoming.ai.provider,
        incoming.ai.enabled,
        api_key_action
            .map(|a| format!(", apiKey={a}"))
            .unwrap_or_default()
    );
    record_audit_entry(
        state,
        "settings",
        "update_settings",
        "app_settings",
        false,
        "success",
        Some(&detail),
    );

    Ok(incoming)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::init_in_memory_db_in_state;
    use crate::models::{AccentColor, ThemeMode};

    fn test_state() -> (AppState, std::path::PathBuf) {
        let temp_dir =
            std::env::temp_dir().join(format!("nexus-settings-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).expect("create temp dir");
        let mut state = AppState::new();
        state.data_dir = temp_dir.clone();
        state.db_path = temp_dir.join("nexus.db");
        init_in_memory_db_in_state(&state).expect("init in-memory db");
        (state, temp_dir)
    }

    #[test]
    fn rejects_invalid_polling_and_scan_directory_bounds() {
        let mut s = AppSettings::default();
        s.polling.active_interval_ms = 250;
        assert!(validate_settings(&s).is_err());

        let mut s2 = AppSettings::default();
        s2.polling.active_interval_ms = 5000;
        s2.polling.background_interval_ms = 2000;
        assert!(validate_settings(&s2).is_err());

        let s3 = AppSettings {
            security: crate::models::SecurityPreferences {
                installer_scan_dirs: vec!["/etc".to_string()],
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(validate_settings(&s3).is_err());

        let s4 = AppSettings {
            start_module: "nonexistent".to_string(),
            ..Default::default()
        };
        assert!(validate_settings(&s4).is_err());
    }

    #[test]
    fn persists_settings_and_never_stores_api_key_in_sqlite() {
        let (state, temp_dir) = test_state();
        let mut next = AppSettings {
            theme: ThemeMode::Light,
            accent: AccentColor::Emerald,
            ..Default::default()
        };
        next.polling.active_interval_ms = 1500;
        next.polling.background_interval_ms = 4500;
        next.ai.enabled = true;
        next.ai.provider = AiProvider::OpenaiCompatible;
        next.ai.endpoint_url = "https://api.openai.com/v1".to_string();
        next.ai.api_key_input = Some("sk-test-secret-do-not-store-in-db".to_string());

        let saved = update_settings(&state, next).expect("save settings");
        assert_eq!(saved.theme, ThemeMode::Light);
        assert_eq!(saved.accent, AccentColor::Emerald);
        assert!(saved.ai.api_key_input.is_none());
        assert!(saved.ai.api_key_configured);

        // Verify raw SQLite value_json never contains the secret key.
        let raw_json: String = with_db(&state, |conn| {
            let v: String = conn.query_row(
                "SELECT value_json FROM settings WHERE key = ?1",
                params![SETTINGS_KEY],
                |r| r.get(0),
            )?;
            Ok(v)
        })
        .expect("read raw settings json");
        assert!(!raw_json.contains("sk-test-secret-do-not-store-in-db"));

        // Verify reloading restores persisted settings and api_key_configured=true.
        let reloaded = load_settings(&state).expect("reload settings");
        assert_eq!(reloaded.theme, ThemeMode::Light);
        assert_eq!(reloaded.polling.active_interval_ms, 1500);
        assert!(reloaded.ai.api_key_configured);
        assert!(reloaded.ai.api_key_input.is_none());

        // Verify monitoring interval synced dynamically with new active_interval_ms.
        let mon = crate::core::monitor::get_monitoring_state(&state).expect("monitor state");
        assert_eq!(mon.current_interval_ms, 1500);

        // Verify clearing API key via empty string works.
        let mut cleared_req = reloaded;
        cleared_req.ai.api_key_input = Some(String::new());
        let cleared = update_settings(&state, cleared_req).expect("clear api key");
        assert!(!cleared.ai.api_key_configured);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
