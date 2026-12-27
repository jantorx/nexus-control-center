//! Append-only redacted audit log backed by SQLite `audit_log`.

use std::sync::OnceLock;

use regex::Regex;
use rusqlite::params;

use crate::core::db::{now_ms, with_db};
use crate::error::NexusResult;
use crate::models::{AuditLogEntry, AuditOutcome};
use crate::security::redact_sensitive;
use crate::state::AppState;

const MAX_AUDIT_DETAIL_CHARS: usize = 2048;
const MAX_AUDIT_FIELD_CHARS: usize = 256;

/// Redact secrets, tokens, and API keys thoroughly before persisting to audit logs or AI context.
pub fn redact_audit_text(input: &str) -> String {
    static SECRET_RE: OnceLock<Regex> = OnceLock::new();
    let re = SECRET_RE.get_or_init(|| {
        Regex::new(
            r#"(?i)(Bearer\s+|x-api-key\s*:\s*|api[-_]?key\s*[=:]\s*|token\s*[=:]\s*|password\s*[=:]\s*|secret\s*[=:]\s*|sk-[A-Za-z0-9_-]*|AIza[0-9A-Za-z_-]{10,})([^\s"';,]*)"#,
        )
        .expect("valid audit redaction regex")
    });

    // Apply shared security redaction first, then catch repeated/variant patterns.
    let first_pass = redact_sensitive(input);
    let redacted = re.replace_all(&first_pass, |caps: &regex::Captures<'_>| {
        let prefix = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        if prefix.starts_with("sk-") || prefix.starts_with("AIza") {
            "[REDACTED]".to_string()
        } else {
            format!("{prefix}[REDACTED]")
        }
    });

    redacted.into_owned()
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(3)).collect();
    out.push_str("...");
    out
}

fn normalize_outcome_str(outcome: &str) -> &'static str {
    match outcome.trim().to_ascii_lowercase().as_str() {
        "success" | "ok" | "succeeded" => "success",
        "denied" | "blocked" | "rejected" => "denied",
        _ => "failed",
    }
}

fn parse_outcome(raw: &str) -> AuditOutcome {
    match raw {
        "success" => AuditOutcome::Success,
        "denied" => AuditOutcome::Denied,
        _ => AuditOutcome::Failed,
    }
}

/// Record a redacted entry into the append-only `audit_log` table.
///
/// Cross-module safe API: never panics if the database is uninitialized (for example in
/// isolated domain unit tests without SQLite initialized) or temporarily unavailable.
pub fn record_audit_entry(
    state: &AppState,
    actor: &str,
    action: &str,
    target: &str,
    elevated: bool,
    outcome: &str,
    details: Option<&str>,
) {
    let module = truncate_chars(&redact_audit_text(actor.trim()), MAX_AUDIT_FIELD_CHARS);
    let action_clean = truncate_chars(&redact_audit_text(action.trim()), MAX_AUDIT_FIELD_CHARS);
    let target_clean = truncate_chars(&redact_audit_text(target.trim()), MAX_AUDIT_FIELD_CHARS);
    let detail_clean = details
        .map(|d| truncate_chars(&redact_audit_text(d), MAX_AUDIT_DETAIL_CHARS))
        .unwrap_or_default();
    let outcome_clean = normalize_outcome_str(outcome);

    let guard = match state.db.lock() {
        Ok(g) => g,
        Err(_) => {
            tracing::warn!("Skipping audit entry '{action_clean}': database mutex poisoned");
            return;
        }
    };

    let Some(conn) = guard.as_ref() else {
        tracing::debug!("Skipping audit entry '{action_clean}': database not initialized");
        return;
    };

    let result = conn.execute(
        "INSERT INTO audit_log (timestamp_ms, module, action, target, elevated, outcome, detail)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            now_ms(),
            if module.is_empty() { "core" } else { &module },
            action_clean,
            target_clean,
            if elevated { 1i64 } else { 0i64 },
            outcome_clean,
            detail_clean
        ],
    );

    if let Err(err) = result {
        tracing::warn!("Failed to write audit_log entry: {err}");
    }
}

/// Query recent audit entries, optionally filtered by `module`, ordered newest-first.
pub fn get_audit_log(
    state: &AppState,
    limit: Option<u32>,
    module: Option<String>,
) -> NexusResult<Vec<AuditLogEntry>> {
    let clamped_limit = i64::from(limit.unwrap_or(100).clamp(1, 1000));
    let module_filter = module
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty());

    with_db(state, |conn| {
        let mut entries = Vec::new();
        if let Some(ref mod_name) = module_filter {
            let mut stmt = conn.prepare(
                "SELECT id, timestamp_ms, module, action, target, elevated, outcome, detail
                 FROM audit_log
                 WHERE LOWER(module) = LOWER(?1)
                 ORDER BY timestamp_ms DESC, id DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![mod_name, clamped_limit], map_audit_row)?;
            for row in rows {
                entries.push(row?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT id, timestamp_ms, module, action, target, elevated, outcome, detail
                 FROM audit_log
                 ORDER BY timestamp_ms DESC, id DESC
                 LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![clamped_limit], map_audit_row)?;
            for row in rows {
                entries.push(row?);
            }
        }
        Ok(entries)
    })
}

fn map_audit_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AuditLogEntry> {
    let elevated_int: i64 = row.get(5)?;
    let outcome_str: String = row.get(6)?;
    Ok(AuditLogEntry {
        id: row.get(0)?,
        timestamp_ms: row.get(1)?,
        module: row.get(2)?,
        action: row.get(3)?,
        target: row.get(4)?,
        elevated: elevated_int != 0,
        outcome: parse_outcome(&outcome_str),
        detail: row.get(7)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::init_in_memory_db_in_state;

    #[test]
    fn record_audit_entry_never_panics_without_db() {
        let state = AppState::new();
        record_audit_entry(
            &state,
            "core",
            "test_noop",
            "target",
            false,
            "success",
            Some("no db initialized"),
        );
    }

    #[test]
    fn redacts_secrets_and_filters_audit_log() {
        let state = AppState::new();
        init_in_memory_db_in_state(&state).expect("init test db");

        record_audit_entry(
            &state,
            "ai",
            "configure",
            "openai",
            false,
            "success",
            Some("Authorization: Bearer super_secret_999 and sk-live1234567890 and API_KEY=mykey42"),
        );
        record_audit_entry(
            &state,
            "system",
            "restart_service",
            "docker.service",
            true,
            "denied",
            Some("Polkit authentication cancelled"),
        );

        let all = get_audit_log(&state, Some(50), None).expect("get all audit entries");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].module, "system");
        assert_eq!(all[0].outcome, AuditOutcome::Denied);
        assert!(all[0].elevated);

        let ai_only = get_audit_log(&state, Some(50), Some("ai".to_string()))
            .expect("filter by module");
        assert_eq!(ai_only.len(), 1);
        assert_eq!(ai_only[0].outcome, AuditOutcome::Success);
        assert!(!ai_only[0].detail.contains("super_secret_999"));
        assert!(!ai_only[0].detail.contains("sk-live1234567890"));
        assert!(!ai_only[0].detail.contains("mykey42"));
        assert!(ai_only[0].detail.contains("[REDACTED]"));

        // Verify repeated tokens and provider-specific key headers are all redacted.
        let multi = redact_audit_text(
            "x-api-key: secret_alpha Bearer token_beta Bearer token_gamma AIzaSyD1234567890xyz",
        );
        assert!(!multi.contains("secret_alpha"));
        assert!(!multi.contains("token_beta"));
        assert!(!multi.contains("token_gamma"));
        assert!(!multi.contains("AIzaSyD1234567890xyz"));
    }
}
