//! Genuine Linux PTY terminal session manager powered by `portable-pty`.
//!
//! Spawns interactive user shells ONLY; never auto-executes commands on spawn.
//! Cleanly closes PTYs and reaps child processes to guarantee zero zombie processes
//! or leaked file descriptors.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};

use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, PtySize};
use tauri::{AppHandle, Emitter};

use crate::core::audit::record_audit_entry;
use crate::core::db::now_ms;
use crate::error::{NexusError, NexusResult};
use crate::models::{
    TerminalExitEvent, TerminalOutputEvent, TerminalResizeRequest, TerminalSessionInfo,
    TerminalSpawnRequest, TerminalWriteRequest,
};
use crate::state::{AppState, PtySessionHandle};

pub const EVENT_TERMINAL_OUTPUT: &str = "nexus://terminal-output";
pub const EVENT_TERMINAL_EXIT: &str = "nexus://terminal-exit";

const MAX_CONCURRENT_SESSIONS: usize = 16;
const MAX_WRITE_BYTES: usize = 1_048_576; // 1 MiB safety cap per write

const FALLBACK_ALLOWED_SHELLS: &[&str] = &[
    "/bin/bash",
    "/usr/bin/bash",
    "/bin/zsh",
    "/usr/bin/zsh",
    "/usr/bin/fish",
    "/bin/fish",
    "/bin/sh",
    "/usr/bin/sh",
    "/bin/dash",
    "/usr/bin/dash",
    "/usr/bin/nu",
    "/usr/bin/elvish",
    "/usr/bin/ksh",
];

/// Sink trait decoupling PTY event streaming from Tauri `AppHandle` for isolated testing.
pub trait TerminalEventSink: Send + Sync + 'static {
    fn on_output(&self, event: TerminalOutputEvent);
    fn on_exit(&self, event: TerminalExitEvent);
}

struct TauriTerminalSink {
    app_handle: AppHandle,
}

impl TerminalEventSink for TauriTerminalSink {
    fn on_output(&self, event: TerminalOutputEvent) {
        let _ = self.app_handle.emit(EVENT_TERMINAL_OUTPUT, &event);
    }

    fn on_exit(&self, event: TerminalExitEvent) {
        let _ = self.app_handle.emit(EVENT_TERMINAL_EXIT, &event);
    }
}

fn terminal_killers() -> &'static StdMutex<HashMap<String, Box<dyn ChildKiller + Send + Sync>>> {
    static KILLERS: OnceLock<StdMutex<HashMap<String, Box<dyn ChildKiller + Send + Sync>>>> =
        OnceLock::new();
    KILLERS.get_or_init(|| StdMutex::new(HashMap::new()))
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn read_etc_shells() -> Vec<String> {
    let Ok(content) = std::fs::read_to_string("/etc/shells") else {
        return Vec::new();
    };
    content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(ToString::to_string)
        .collect()
}

/// Resolve the current user's login shell from `/etc/passwd`, falling back to `$SHELL` and `/bin/bash`.
pub fn resolve_default_shell() -> String {
    #[cfg(unix)]
    {
        let euid = unsafe { libc::geteuid() };
        if let Ok(passwd) = std::fs::read_to_string("/etc/passwd") {
            for line in passwd.lines() {
                let fields: Vec<&str> = line.split(':').collect();
                if fields.len() >= 7 {
                    if let Ok(uid) = fields[2].parse::<u32>() {
                        if uid == euid {
                            let shell = fields[6].trim();
                            if !shell.is_empty()
                                && !shell.ends_with("nologin")
                                && !shell.ends_with("/false")
                                && is_executable_file(Path::new(shell))
                            {
                                return shell.to_string();
                            }
                        }
                    }
                }
            }
        }
    }

    if let Ok(env_shell) = std::env::var("SHELL") {
        let trimmed = env_shell.trim();
        if !trimmed.is_empty()
            && !trimmed.ends_with("nologin")
            && !trimmed.ends_with("/false")
            && is_executable_file(Path::new(trimmed))
        {
            return trimmed.to_string();
        }
    }

    for candidate in ["/bin/bash", "/usr/bin/bash", "/bin/sh", "/usr/bin/sh"] {
        if is_executable_file(Path::new(candidate)) {
            return candidate.to_string();
        }
    }

    "/bin/sh".to_string()
}

fn resolve_and_validate_shell(requested: Option<&str>) -> NexusResult<String> {
    let Some(raw) = requested.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(resolve_default_shell());
    };

    if raw.contains('\0')
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
        || raw.starts_with('-')
    {
        return Err(NexusError::validation(
            "Requested shell path contains invalid characters",
        ));
    }

    let etc_shells = read_etc_shells();
    let mut allowed: Vec<String> = etc_shells;
    for fallback in FALLBACK_ALLOWED_SHELLS {
        if !allowed.iter().any(|s| s == fallback) {
            allowed.push((*fallback).to_string());
        }
    }

    let candidate = if raw.starts_with('/') {
        PathBuf::from(raw)
    } else {
        // Allow specifying a known shell basename (e.g. "bash", "zsh", "fish").
        allowed
            .iter()
            .find(|entry| {
                Path::new(entry)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n == raw)
                    .unwrap_or(false)
                    && is_executable_file(Path::new(entry))
            })
            .map(PathBuf::from)
            .ok_or_else(|| {
                NexusError::policy_blocked(
                    format!("Shell '{raw}' is not an installed system shell"),
                    "Only valid shells listed in /etc/shells may be spawned.",
                )
            })?
    };

    let candidate_str = candidate.to_string_lossy().into_owned();
    let canonical = std::fs::canonicalize(&candidate).map_err(|_| {
        NexusError::validation_with_details(
            "Requested shell binary does not exist",
            format!("Path: '{candidate_str}'"),
        )
    })?;

    if !is_executable_file(&canonical) {
        return Err(NexusError::validation(
            "Requested shell binary is not executable",
        ));
    }

    let canonical_str = canonical.to_string_lossy();
    let is_allowed = allowed.iter().any(|entry| {
        entry == &candidate_str
            || std::fs::canonicalize(entry)
                .map(|c| c.to_string_lossy() == canonical_str)
                .unwrap_or(false)
    });

    if !is_allowed {
        return Err(NexusError::policy_blocked(
            format!("'{candidate_str}' is not an approved interactive shell"),
            "Only interactive login shells listed in /etc/shells are allowed.",
        ));
    }

    Ok(candidate_str)
}

fn resolve_and_validate_cwd(requested: Option<&str>) -> NexusResult<PathBuf> {
    let path = match requested.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            if raw.contains('\0') || raw.chars().any(|c| c.is_control()) {
                return Err(NexusError::validation(
                    "Terminal working directory contains invalid control characters",
                ));
            }
            if let Some(rest) = raw.strip_prefix("~/") {
                dirs::home_dir()
                    .ok_or_else(|| NexusError::validation("Cannot resolve home directory"))?
                    .join(rest)
            } else if raw == "~" {
                dirs::home_dir()
                    .ok_or_else(|| NexusError::validation("Cannot resolve home directory"))?
            } else {
                PathBuf::from(raw)
            }
        }
        None => dirs::home_dir().unwrap_or_else(|| PathBuf::from("/tmp")),
    };

    let canonical = std::fs::canonicalize(&path).map_err(|err| {
        NexusError::validation_with_details(
            "Terminal working directory does not exist",
            format!("{}: {err}", path.display()),
        )
    })?;

    if !canonical.is_dir() {
        return Err(NexusError::validation(
            "Terminal working directory path is not a directory",
        ));
    }

    Ok(canonical)
}

fn validate_dimensions(cols: u16, rows: u16) -> NexusResult<()> {
    if !(2..=1000).contains(&cols) || !(2..=500).contains(&rows) {
        return Err(NexusError::validation(
            "Terminal dimensions out of bounds (cols: 2..=1000, rows: 2..=500)",
        ));
    }
    Ok(())
}

/// Spawn a new interactive Linux PTY terminal session streaming events to `app_handle`.
pub fn terminal_spawn(
    app_handle: AppHandle,
    state: &AppState,
    request: TerminalSpawnRequest,
) -> NexusResult<TerminalSessionInfo> {
    terminal_spawn_with_sink(state, request, Arc::new(TauriTerminalSink { app_handle }))
}

/// Spawn a new interactive Linux PTY terminal session with a custom event sink (used by Tauri and unit tests).
pub fn terminal_spawn_with_sink(
    state: &AppState,
    request: TerminalSpawnRequest,
    sink: Arc<dyn TerminalEventSink>,
) -> NexusResult<TerminalSessionInfo> {
    validate_dimensions(request.cols, request.rows)?;

    {
        let guard = state
            .terminals
            .lock()
            .map_err(|_| NexusError::internal("Terminal session map lock poisoned"))?;
        if guard.len() >= MAX_CONCURRENT_SESSIONS {
            return Err(NexusError::conflict(format!(
                "Maximum concurrent terminal sessions ({MAX_CONCURRENT_SESSIONS}) reached"
            )));
        }
    }

    let shell = resolve_and_validate_shell(request.shell.as_deref())?;
    let cwd = resolve_and_validate_cwd(request.cwd.as_deref())?;

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: request.rows,
            cols: request.cols,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|err| NexusError::IoError {
            message: "Failed to allocate Linux PTY".to_string(),
            details: Some(err.to_string()),
        })?;

    let mut cmd = CommandBuilder::new(&shell);
    cmd.cwd(&cwd);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env_remove("LD_PRELOAD");
    cmd.env_remove("LD_LIBRARY_PATH");
    cmd.env_remove("BASH_ENV");

    let mut child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|err| NexusError::CommandFailed {
            message: format!("Failed to spawn shell '{shell}'"),
            details: Some(err.to_string()),
        })?;

    // Drop slave FD immediately in parent so master receives clean EOF when shell exits.
    drop(pair.slave);

    let mut reader = pair
        .master
        .try_clone_reader()
        .map_err(|err| NexusError::IoError {
            message: "Failed to clone PTY master reader".to_string(),
            details: Some(err.to_string()),
        })?;

    let writer = pair
        .master
        .take_writer()
        .map_err(|err| NexusError::IoError {
            message: "Failed to obtain PTY master writer".to_string(),
            details: Some(err.to_string()),
        })?;

    let killer = child.clone_killer();
    let session_id = uuid::Uuid::new_v4().to_string();
    let default_title = Path::new(&shell)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("shell")
        .to_string();
    let title = request
        .title
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or(default_title);

    let info = TerminalSessionInfo {
        session_id: session_id.clone(),
        title,
        shell: shell.clone(),
        cwd: cwd.to_string_lossy().into_owned(),
        cols: request.cols,
        rows: request.rows,
        created_at_ms: now_ms(),
        alive: true,
    };

    {
        let mut killers = terminal_killers()
            .lock()
            .map_err(|_| NexusError::internal("Terminal killer registry lock poisoned"))?;
        killers.insert(session_id.clone(), killer);
    }

    {
        let mut sessions = state
            .terminals
            .lock()
            .map_err(|_| NexusError::internal("Terminal session map lock poisoned"))?;
        sessions.insert(
            session_id.clone(),
            PtySessionHandle {
                info: info.clone(),
                master: pair.master,
                writer,
            },
        );
    }

    let terminals_ref = Arc::clone(&state.terminals);
    let sid_clone = session_id.clone();

    std::thread::Builder::new()
        .name(format!("nexus-pty-{}", &session_id[..8]))
        .spawn(move || {
            let mut buf = [0u8; 4096];
            let mut pending: Vec<u8> = Vec::new();

            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        pending.extend_from_slice(&buf[..n]);
                        emit_valid_utf8_chunks(&sid_clone, &mut pending, sink.as_ref());
                    }
                    Err(_) => break,
                }
            }

            if !pending.is_empty() {
                let tail = String::from_utf8_lossy(&pending).into_owned();
                sink.on_output(TerminalOutputEvent {
                    session_id: sid_clone.clone(),
                    data: tail,
                });
            }

            // Reap the child process to prevent zombie processes.
            let exit_code = match child.wait() {
                Ok(status) => i32::try_from(status.exit_code()).ok(),
                Err(_) => None,
            };

            if let Ok(mut killers) = terminal_killers().lock() {
                killers.remove(&sid_clone);
            }
            if let Ok(mut sessions) = terminals_ref.lock() {
                sessions.remove(&sid_clone);
            }

            sink.on_exit(TerminalExitEvent {
                session_id: sid_clone,
                exit_code,
            });
        })
        .map_err(|err| NexusError::IoError {
            message: "Failed to spawn PTY reader thread".to_string(),
            details: Some(err.to_string()),
        })?;

    record_audit_entry(
        state,
        "terminal",
        "terminal_spawn",
        &session_id,
        false,
        "success",
        Some(&format!("shell={shell}, cwd={}", info.cwd)),
    );

    Ok(info)
}

fn emit_valid_utf8_chunks(session_id: &str, pending: &mut Vec<u8>, sink: &dyn TerminalEventSink) {
    loop {
        if pending.is_empty() {
            return;
        }
        match std::str::from_utf8(pending) {
            Ok(valid) => {
                sink.on_output(TerminalOutputEvent {
                    session_id: session_id.to_string(),
                    data: valid.to_string(),
                });
                pending.clear();
                return;
            }
            Err(err) => {
                let valid_up_to = err.valid_up_to();
                if valid_up_to > 0 {
                    let valid_str =
                        String::from_utf8(pending[..valid_up_to].to_vec()).unwrap_or_default();
                    sink.on_output(TerminalOutputEvent {
                        session_id: session_id.to_string(),
                        data: valid_str,
                    });
                    pending.drain(..valid_up_to);
                }

                if let Some(invalid_len) = err.error_len() {
                    sink.on_output(TerminalOutputEvent {
                        session_id: session_id.to_string(),
                        data: "\u{FFFD}".to_string(),
                    });
                    pending.drain(..invalid_len);
                } else {
                    // Incomplete multi-byte UTF-8 sequence at end of chunk; wait for next read.
                    return;
                }
            }
        }
    }
}

/// Write UTF-8 input bytes to an active PTY session.
pub fn terminal_write(state: &AppState, request: TerminalWriteRequest) -> NexusResult<()> {
    if request.data.len() > MAX_WRITE_BYTES {
        return Err(NexusError::validation(
            "Terminal write payload exceeds 1 MiB safety limit",
        ));
    }

    let mut sessions = state
        .terminals
        .lock()
        .map_err(|_| NexusError::internal("Terminal session map lock poisoned"))?;

    let handle = sessions
        .get_mut(&request.session_id)
        .ok_or_else(|| NexusError::not_found(format!("Terminal session '{}' not found", request.session_id)))?;

    handle.writer.write_all(request.data.as_bytes())?;
    handle.writer.flush()?;
    Ok(())
}

/// Resize an active PTY session cleanly.
pub fn terminal_resize(state: &AppState, request: TerminalResizeRequest) -> NexusResult<()> {
    validate_dimensions(request.cols, request.rows)?;

    let mut sessions = state
        .terminals
        .lock()
        .map_err(|_| NexusError::internal("Terminal session map lock poisoned"))?;

    let handle = sessions
        .get_mut(&request.session_id)
        .ok_or_else(|| NexusError::not_found(format!("Terminal session '{}' not found", request.session_id)))?;

    handle
        .master
        .resize(PtySize {
            rows: request.rows,
            cols: request.cols,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|err| NexusError::IoError {
            message: "Failed to resize PTY".to_string(),
            details: Some(err.to_string()),
        })?;

    handle.info.cols = request.cols;
    handle.info.rows = request.rows;
    Ok(())
}

/// Close an active PTY session, dropping master/writer FDs and terminating the child cleanly.
pub fn terminal_close(state: &AppState, session_id: String) -> NexusResult<()> {
    let removed = {
        let mut sessions = state
            .terminals
            .lock()
            .map_err(|_| NexusError::internal("Terminal session map lock poisoned"))?;
        sessions.remove(&session_id)
    };

    let killer = terminal_killers()
        .lock()
        .ok()
        .and_then(|mut map| map.remove(&session_id));

    // Dropping `removed` closes master & writer FDs (sending SIGHUP to the PTY group).
    drop(removed);

    if let Some(mut k) = killer {
        let _ = k.kill();
    }

    record_audit_entry(
        state,
        "terminal",
        "terminal_close",
        &session_id,
        false,
        "success",
        None,
    );

    Ok(())
}

/// List all currently active PTY terminal sessions ordered by creation timestamp.
pub fn terminal_list_sessions(state: &AppState) -> NexusResult<Vec<TerminalSessionInfo>> {
    let sessions = state
        .terminals
        .lock()
        .map_err(|_| NexusError::internal("Terminal session map lock poisoned"))?;

    let mut list: Vec<TerminalSessionInfo> = sessions.values().map(|h| h.info.clone()).collect();
    list.sort_by_key(|s| s.created_at_ms);
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Condvar;
    use std::time::{Duration, Instant};

    struct CaptureSink {
        output: StdMutex<String>,
        exited: StdMutex<Option<TerminalExitEvent>>,
        cv: Condvar,
    }

    impl CaptureSink {
        fn new() -> Self {
            Self {
                output: StdMutex::new(String::new()),
                exited: StdMutex::new(None),
                cv: Condvar::new(),
            }
        }

        fn wait_for_output(&self, needle: &str, timeout: Duration) -> bool {
            let deadline = Instant::now() + timeout;
            let mut guard = self.output.lock().expect("lock output");
            while !guard.contains(needle) {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return false;
                }
                let (next, _) = self.cv.wait_timeout(guard, remaining).expect("wait output");
                guard = next;
            }
            true
        }

        fn wait_for_exit(&self, timeout: Duration) -> Option<TerminalExitEvent> {
            let deadline = Instant::now() + timeout;
            let mut guard = self.exited.lock().expect("lock exited");
            while guard.is_none() {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return None;
                }
                let (next, _) = self.cv.wait_timeout(guard, remaining).expect("wait exit");
                guard = next;
            }
            guard.clone()
        }
    }

    impl TerminalEventSink for CaptureSink {
        fn on_output(&self, event: TerminalOutputEvent) {
            if let Ok(mut guard) = self.output.lock() {
                guard.push_str(&event.data);
                self.cv.notify_all();
            }
        }

        fn on_exit(&self, event: TerminalExitEvent) {
            if let Ok(mut guard) = self.exited.lock() {
                *guard = Some(event);
                self.cv.notify_all();
            }
        }
    }

    #[test]
    fn rejects_invalid_shell_and_dimensions() {
        let state = AppState::new();
        let sink = Arc::new(CaptureSink::new());

        let bad_dims = terminal_spawn_with_sink(
            &state,
            TerminalSpawnRequest {
                title: None,
                cwd: Some("/tmp".to_string()),
                shell: Some("/bin/sh".to_string()),
                cols: 0,
                rows: 24,
            },
            sink.clone(),
        );
        assert!(bad_dims.is_err());

        let bad_shell = terminal_spawn_with_sink(
            &state,
            TerminalSpawnRequest {
                title: None,
                cwd: Some("/tmp".to_string()),
                shell: Some("/usr/bin/python3".to_string()),
                cols: 80,
                rows: 24,
            },
            sink,
        );
        assert!(bad_shell.is_err());
    }

    #[test]
    fn pty_spawn_write_echo_resize_and_clean_close_lifecycle() {
        let state = AppState::new();
        let sink = Arc::new(CaptureSink::new());

        let info = terminal_spawn_with_sink(
            &state,
            TerminalSpawnRequest {
                title: Some("Integration Test PTY".to_string()),
                cwd: Some("/tmp".to_string()),
                shell: Some("/bin/sh".to_string()),
                cols: 80,
                rows: 24,
            },
            sink.clone(),
        )
        .expect("spawn PTY");

        assert!(info.alive);
        assert_eq!(info.cols, 80);
        assert_eq!(info.rows, 24);
        assert_eq!(
            terminal_list_sessions(&state).expect("list sessions").len(),
            1
        );

        terminal_resize(
            &state,
            TerminalResizeRequest {
                session_id: info.session_id.clone(),
                cols: 120,
                rows: 40,
            },
        )
        .expect("resize PTY");

        let sessions = terminal_list_sessions(&state).expect("list after resize");
        assert_eq!(sessions[0].cols, 120);
        assert_eq!(sessions[0].rows, 40);

        terminal_write(
            &state,
            TerminalWriteRequest {
                session_id: info.session_id.clone(),
                data: "echo NEXUS_PTY_VERIFIED_OK\n".to_string(),
            },
        )
        .expect("write echo command");

        assert!(
            sink.wait_for_output("NEXUS_PTY_VERIFIED_OK", Duration::from_secs(5)),
            "expected echoed token from live PTY"
        );

        terminal_close(&state, info.session_id.clone()).expect("close PTY");
        let exit_evt = sink
            .wait_for_exit(Duration::from_secs(5))
            .expect("PTY exit event after close");
        assert_eq!(exit_evt.session_id, info.session_id);
        assert!(terminal_list_sessions(&state)
            .expect("list after close")
            .is_empty());
    }

    #[test]
    fn utf8_chunk_reassembly_handles_split_multibyte_characters() {
        let sink = CaptureSink::new();
        let bytes = "hello 🚀 world".as_bytes();
        let mut pending = Vec::new();
        // Split right in the middle of the 4-byte rocket emoji.
        pending.extend_from_slice(&bytes[..8]);
        emit_valid_utf8_chunks("s1", &mut pending, &sink);
        assert!(!pending.is_empty());
        pending.extend_from_slice(&bytes[8..]);
        emit_valid_utf8_chunks("s1", &mut pending, &sink);
        assert!(pending.is_empty());

        let captured = sink.output.lock().expect("lock output").clone();
        assert_eq!(captured, "hello 🚀 world");
    }
}
