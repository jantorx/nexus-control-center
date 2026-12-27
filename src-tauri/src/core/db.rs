//! SQLite WAL database initialization, idempotent migrations, and retention management.

use std::path::Path;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{NexusError, NexusResult};
use crate::state::AppState;

/// Current highest schema migration version.
pub const CURRENT_SCHEMA_VERSION: i64 = 2;

/// Return current UTC timestamp in milliseconds since Unix epoch.
pub fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

/// Apply required SQLite durability, concurrency, and foreign-key pragmas.
pub fn configure_pragmas(conn: &Connection) -> NexusResult<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;
         PRAGMA temp_store = MEMORY;",
    )?;
    Ok(())
}

/// Ensure the parent directory for a file-backed database exists with private permissions (0700).
pub fn ensure_private_dir(dir: &Path) -> NexusResult<()> {
    if !dir.exists() {
        std::fs::create_dir_all(dir)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(dir) {
            let mode = meta.permissions().mode() & 0o777;
            if mode != 0o700 {
                let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
            }
        }
    }
    Ok(())
}

/// Open a file-backed SQLite database, creating its parent directory, enforcing WAL pragmas,
/// restricting file permissions to `0600`, and running all idempotent schema migrations.
pub fn open_file_db(db_path: &Path) -> NexusResult<Connection> {
    if let Some(parent) = db_path.parent() {
        ensure_private_dir(parent)?;
    }

    let conn = Connection::open(db_path)?;
    configure_pragmas(&conn)?;
    run_migrations(&conn)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(db_path, std::fs::Permissions::from_mode(0o600));
    }

    Ok(conn)
}

/// Open an isolated in-memory SQLite database with pragmas and schema migrations applied.
pub fn open_in_memory_db() -> NexusResult<Connection> {
    let conn = Connection::open_in_memory()?;
    configure_pragmas(&conn)?;
    run_migrations(&conn)?;
    Ok(conn)
}

/// Initialize the production file-backed SQLite database into `AppState`.
pub fn init_db_in_state(state: &AppState) -> NexusResult<()> {
    let conn = open_file_db(&state.db_path)?;
    let mut guard = state
        .db
        .lock()
        .map_err(|_| NexusError::internal("Database mutex poisoned during initialization"))?;
    *guard = Some(conn);
    Ok(())
}

/// Initialize an isolated in-memory SQLite database into `AppState` (primarily for tests).
pub fn init_in_memory_db_in_state(state: &AppState) -> NexusResult<()> {
    let conn = open_in_memory_db()?;
    let mut guard = state
        .db
        .lock()
        .map_err(|_| NexusError::internal("Database mutex poisoned during test initialization"))?;
    *guard = Some(conn);
    Ok(())
}

/// Run a closure with a borrowed reference to the initialized SQLite connection.
pub fn with_db<F, T>(state: &AppState, f: F) -> NexusResult<T>
where
    F: FnOnce(&Connection) -> NexusResult<T>,
{
    let guard = state
        .db
        .lock()
        .map_err(|_| NexusError::internal("Database mutex poisoned"))?;
    let conn = guard.as_ref().ok_or_else(|| NexusError::DatabaseError {
        message: "NEXUS SQLite database is not initialized".to_string(),
        details: Some(state.db_path.to_string_lossy().into_owned()),
    })?;
    f(conn)
}

/// Run idempotent schema migrations up to `CURRENT_SCHEMA_VERSION`.
pub fn run_migrations(conn: &Connection) -> NexusResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version     INTEGER PRIMARY KEY,
            name        TEXT NOT NULL,
            applied_at  INTEGER NOT NULL
        );",
    )?;

    apply_migration(conn, 1, "initial_nexus_schema", MIGRATION_001_INITIAL)?;
    apply_migration(
        conn,
        2,
        "ai_messages_suggestions_column",
        MIGRATION_002_AI_SUGGESTIONS,
    )?;

    Ok(())
}

fn apply_migration(conn: &Connection, version: i64, name: &str, sql: &str) -> NexusResult<()> {
    let already_applied: Option<i64> = conn
        .query_row(
            "SELECT version FROM schema_migrations WHERE version = ?1",
            params![version],
            |row| row.get(0),
        )
        .optional()?;

    if already_applied.is_some() {
        return Ok(());
    }

    conn.execute_batch("BEGIN IMMEDIATE;")?;
    let result = (|| -> NexusResult<()> {
        conn.execute_batch(sql)?;
        conn.execute(
            "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
            params![version, name, now_ms()],
        )?;
        Ok(())
    })();

    match result {
        Ok(()) => {
            conn.execute_batch("COMMIT;")?;
            Ok(())
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK;");
            Err(err)
        }
    }
}

/// Prune telemetry samples older than `retention_hours` from `metrics_samples`.
pub fn prune_metrics_history(conn: &Connection, retention_hours: u32) -> NexusResult<usize> {
    let hours = i64::from(retention_hours.max(1));
    let cutoff_ms = now_ms().saturating_sub(hours.saturating_mul(3_600_000));
    prune_metrics_before(conn, cutoff_ms)
}

/// Prune telemetry samples strictly older than `cutoff_ms`.
pub fn prune_metrics_before(conn: &Connection, cutoff_ms: i64) -> NexusResult<usize> {
    let deleted = conn.execute(
        "DELETE FROM metrics_samples WHERE timestamp_ms < ?1",
        params![cutoff_ms],
    )?;
    Ok(deleted)
}

const MIGRATION_001_INITIAL: &str = r#"
CREATE TABLE IF NOT EXISTS settings (
    key             TEXT PRIMARY KEY,
    value_json      TEXT NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS metrics_samples (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    timestamp_ms    INTEGER NOT NULL,
    cpu_percent     REAL NOT NULL,
    mem_used_bytes  INTEGER NOT NULL,
    mem_total_bytes INTEGER NOT NULL,
    swap_used_bytes INTEGER NOT NULL,
    gpu_percent     REAL,
    disk_read_bps   INTEGER NOT NULL,
    disk_write_bps  INTEGER NOT NULL,
    net_rx_bps      INTEGER NOT NULL,
    net_tx_bps      INTEGER NOT NULL,
    max_temp_c      REAL
);
CREATE INDEX IF NOT EXISTS idx_metrics_samples_ts ON metrics_samples(timestamp_ms);

CREATE TABLE IF NOT EXISTS software_usage (
    canonical_id        TEXT PRIMARY KEY,
    launch_count        INTEGER NOT NULL DEFAULT 0,
    last_launched_epoch INTEGER,
    pinned              INTEGER NOT NULL DEFAULT 0,
    notes               TEXT
);

CREATE TABLE IF NOT EXISTS automation_tasks (
    id                  TEXT PRIMARY KEY,
    name                TEXT NOT NULL,
    description         TEXT NOT NULL DEFAULT '',
    enabled             INTEGER NOT NULL DEFAULT 1,
    trigger_json        TEXT NOT NULL,
    action_json         TEXT NOT NULL,
    requires_elevation  INTEGER NOT NULL DEFAULT 0,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL,
    last_run_at         INTEGER,
    last_status         TEXT
);

CREATE TABLE IF NOT EXISTS automation_runs (
    id              TEXT PRIMARY KEY,
    task_id         TEXT NOT NULL REFERENCES automation_tasks(id) ON DELETE CASCADE,
    started_at      INTEGER NOT NULL,
    finished_at     INTEGER,
    status          TEXT NOT NULL,
    summary         TEXT NOT NULL DEFAULT '',
    output_log      TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_automation_runs_task ON automation_runs(task_id, started_at DESC);

CREATE TABLE IF NOT EXISTS audit_log (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    timestamp_ms    INTEGER NOT NULL,
    module          TEXT NOT NULL,
    action          TEXT NOT NULL,
    target          TEXT NOT NULL,
    elevated        INTEGER NOT NULL DEFAULT 0,
    outcome         TEXT NOT NULL,
    detail          TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_audit_log_ts ON audit_log(timestamp_ms DESC);

CREATE TABLE IF NOT EXISTS ai_messages (
    id              TEXT PRIMARY KEY,
    session_id      TEXT NOT NULL,
    role            TEXT NOT NULL,
    content         TEXT NOT NULL,
    context_scope   TEXT,
    created_at      INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ai_messages_session ON ai_messages(session_id, created_at ASC);
"#;

const MIGRATION_002_AI_SUGGESTIONS: &str = r#"
ALTER TABLE ai_messages ADD COLUMN suggestions_json TEXT NOT NULL DEFAULT '[]';
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_db_applies_idempotent_migrations_and_pragmas() {
        let conn = open_in_memory_db().expect("open in-memory db");
        // Running migrations a second time must be a safe no-op.
        run_migrations(&conn).expect("idempotent second migration run");

        let version: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .expect("query schema_migrations");
        assert_eq!(version, CURRENT_SCHEMA_VERSION);

        let foreign_keys: i64 = conn
            .query_row("PRAGMA foreign_keys;", [], |r| r.get(0))
            .expect("query foreign_keys");
        assert_eq!(foreign_keys, 1);

        // Verify every required table exists.
        let required_tables = [
            "schema_migrations",
            "settings",
            "metrics_samples",
            "software_usage",
            "automation_tasks",
            "automation_runs",
            "audit_log",
            "ai_messages",
        ];
        for table in required_tables {
            let exists: Option<String> = conn
                .query_row(
                    "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    params![table],
                    |r| r.get(0),
                )
                .optional()
                .expect("query sqlite_master");
            assert_eq!(exists.as_deref(), Some(table), "missing table {table}");
        }
    }

    #[test]
    fn file_backed_db_uses_wal_mode_and_creates_directory() {
        let temp_dir =
            std::env::temp_dir().join(format!("nexus-db-test-{}", uuid::Uuid::new_v4()));
        let db_path = temp_dir.join("nested").join("nexus.db");

        let conn = open_file_db(&db_path).expect("open file-backed db");
        let mode: String = conn
            .query_row("PRAGMA journal_mode;", [], |r| r.get(0))
            .expect("read journal_mode");
        assert_eq!(mode.to_ascii_lowercase(), "wal");
        drop(conn);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn prunes_old_metrics_samples_correctly() {
        let conn = open_in_memory_db().expect("open db");
        let now = now_ms();
        let old_ts = now - 48 * 3_600_000;
        let recent_ts = now - 10_000;

        for ts in [old_ts, old_ts + 1000, recent_ts] {
            conn.execute(
                "INSERT INTO metrics_samples (
                    timestamp_ms, cpu_percent, mem_used_bytes, mem_total_bytes,
                    swap_used_bytes, gpu_percent, disk_read_bps, disk_write_bps,
                    net_rx_bps, net_tx_bps, max_temp_c
                ) VALUES (?1, 10.0, 1000, 4000, 0, NULL, 0, 0, 0, 0, 42.0)",
                params![ts],
            )
            .expect("insert sample");
        }

        let deleted = prune_metrics_history(&conn, 24).expect("prune old samples");
        assert_eq!(deleted, 2);

        let remaining: i64 = conn
            .query_row("SELECT COUNT(*) FROM metrics_samples", [], |r| r.get(0))
            .expect("count remaining");
        assert_eq!(remaining, 1);
    }
}
