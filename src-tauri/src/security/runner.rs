//! Shell-free OS command execution (`SystemCommandRunner`), Polkit elevation,
//! bounded stdout/stderr capture, timeout enforcement, and streaming helpers.

use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::error::{NexusError, NexusResult};
use crate::security::policy::{DANGEROUS_ENV_VARS, TRUSTED_BIN_DIRS};
use crate::security::validators::validate_allowed_binary;

/// Default per-stream capture limit (4 MiB) preventing runaway child output from OOMing NEXUS.
pub const DEFAULT_MAX_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

/// Maximum buffered bytes for a single streaming line before forced flush (64 KiB).
const MAX_STREAM_LINE_BYTES: usize = 64 * 1024;

/// Structured, shell-free OS command specification.
#[derive(Debug, Clone)]
pub struct SafeCommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub elevated: bool,
    pub timeout_secs: Option<u64>,
}

impl SafeCommandSpec {
    pub fn new(program: impl Into<String>, args: Vec<String>, elevated: bool) -> NexusResult<Self> {
        let program = program.into();
        validate_allowed_binary(&program)?;
        for arg in &args {
            if arg.contains('\0') {
                return Err(NexusError::validation(
                    "Command arguments must not contain null bytes",
                ));
            }
        }
        Ok(Self {
            program,
            args,
            elevated,
            timeout_secs: Some(60),
        })
    }

    /// Return a copy of this specification with a custom execution timeout.
    pub fn with_timeout(mut self, timeout_secs: Option<u64>) -> Self {
        self.timeout_secs = timeout_secs;
        self
    }

    /// Exact human-readable command preview matching the executed `argv`.
    pub fn preview_argv(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.args.len() + 2);
        if self.elevated {
            out.push("pkexec".to_string());
        }
        out.push(self.program.clone());
        out.extend(self.args.iter().cloned());
        out
    }
}

/// Output captured from a `SafeCommandSpec` invocation.
#[derive(Debug, Clone)]
pub struct SafeCommandOutput {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
}

impl SafeCommandOutput {
    /// Returns `true` if the process exited cleanly with code `0`.
    pub fn success(&self) -> bool {
        self.exit_code == Some(0)
    }
}

/// Trait allowing domain services to depend on a testable, safe command runner.
pub trait CommandRunner: Send + Sync {
    fn run(&self, spec: &SafeCommandSpec) -> NexusResult<SafeCommandOutput>;
}

/// Production [`CommandRunner`] enforcing NEXUS security invariants:
/// - Re-validates program allowlist and arguments before every execution.
/// - Resolves binaries strictly from [`TRUSTED_BIN_DIRS`] (never untrusted `$PATH` entries).
/// - Executes strictly via `std::process::Command` explicit `argv` (zero shell interpolation).
/// - Wraps elevated calls in `/usr/bin/pkexec` (resolved via trusted dirs).
/// - Strips dangerous loader/shell env vars (`LD_PRELOAD`, `LD_LIBRARY_PATH`, `BASH_ENV`, etc.)
///   and enforces deterministic `LC_ALL=C` / `LANG=C`.
/// - Enforces bounded stdout/stderr capture (default 4 MiB per stream) and clean child timeouts.
#[derive(Debug, Clone)]
pub struct SystemCommandRunner {
    max_output_bytes: usize,
}

impl Default for SystemCommandRunner {
    fn default() -> Self {
        Self {
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
        }
    }
}

impl SystemCommandRunner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a runner with an explicit per-stream memory capture ceiling.
    pub fn with_max_output_bytes(max_output_bytes: usize) -> Self {
        Self { max_output_bytes }
    }

    /// Execute `spec` and stream stdout/stderr lines live to `on_line(line, is_stderr)`.
    pub fn run_streaming<F>(
        &self,
        spec: &SafeCommandSpec,
        on_line: F,
    ) -> NexusResult<SafeCommandOutput>
    where
        F: Fn(&str, bool) + Send + Sync + 'static,
    {
        let cmd = build_hardened_command(spec)?;
        let timeout = spec.timeout_secs.map(Duration::from_secs);
        execute_command_inner(
            cmd,
            timeout,
            self.max_output_bytes,
            Some(Arc::new(on_line)),
        )
    }
}

impl CommandRunner for SystemCommandRunner {
    fn run(&self, spec: &SafeCommandSpec) -> NexusResult<SafeCommandOutput> {
        let cmd = build_hardened_command(spec)?;
        let timeout = spec.timeout_secs.map(Duration::from_secs);
        execute_command_inner(cmd, timeout, self.max_output_bytes, None)
    }
}

/// Check whether `path` is an existing regular file with any execute bit set.
fn is_executable_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|meta| meta.is_file() && (meta.permissions().mode() & 0o111) != 0)
        .unwrap_or(false)
}

/// Resolve an allowlisted binary name or trusted absolute path to a concrete
/// executable path inside [`TRUSTED_BIN_DIRS`].
pub fn resolve_binary_path(program: &str) -> NexusResult<PathBuf> {
    validate_allowed_binary(program)?;

    let candidate = Path::new(program);
    if program.contains('/') {
        if is_executable_file(candidate) {
            return Ok(candidate.to_path_buf());
        }
        return Err(NexusError::not_found(format!(
            "System binary '{program}' was not found or is not executable"
        )));
    }

    for dir in TRUSTED_BIN_DIRS {
        let full = Path::new(dir).join(program);
        if is_executable_file(&full) {
            return Ok(full);
        }
    }

    Err(NexusError::not_found(format!(
        "Required system binary '{program}' was not found in trusted system directories"
    )))
}

/// Build a hardened `std::process::Command` from a validated [`SafeCommandSpec`].
pub(crate) fn build_hardened_command(spec: &SafeCommandSpec) -> NexusResult<Command> {
    // Defense-in-depth re-validation in case `SafeCommandSpec` was constructed directly.
    validate_allowed_binary(&spec.program)?;
    for arg in &spec.args {
        if arg.contains('\0') {
            return Err(NexusError::validation(
                "Command arguments must not contain null bytes",
            ));
        }
    }

    let resolved_program = resolve_binary_path(&spec.program)?;

    let mut cmd = if spec.elevated {
        let basename = Path::new(&spec.program)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&spec.program);
        if basename == "pkexec" {
            return Err(NexusError::validation(
                "Cannot double-wrap pkexec with elevated=true",
            ));
        }
        let pkexec_path = resolve_binary_path("pkexec")?;
        let mut c = Command::new(pkexec_path);
        c.arg(&resolved_program);
        c.args(&spec.args);
        c
    } else {
        let mut c = Command::new(&resolved_program);
        c.args(&spec.args);
        c
    };

    for var in DANGEROUS_ENV_VARS {
        cmd.env_remove(var);
    }
    cmd.env("LC_ALL", "C");
    cmd.env("LANG", "C");
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    Ok(cmd)
}

type LineCallback = Arc<dyn Fn(&str, bool) + Send + Sync>;

/// Read from a child pipe up to `max_bytes` while continuing to drain any excess
/// output until EOF so the child never deadlocks on a full OS pipe buffer.
/// Optionally emits lines live to `callback`.
fn drain_bounded_stream<R: Read>(
    mut reader: R,
    max_bytes: usize,
    is_stderr: bool,
    callback: Option<LineCallback>,
) -> String {
    let mut captured = Vec::with_capacity(max_bytes.min(8192));
    let mut truncated = false;
    let mut line_buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];

    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let slice = &chunk[..n];

                if captured.len() < max_bytes {
                    let remaining = max_bytes - captured.len();
                    let take = n.min(remaining);
                    captured.extend_from_slice(&slice[..take]);
                    if take < n {
                        truncated = true;
                    }
                } else {
                    truncated = true;
                }

                if let Some(ref cb) = callback {
                    for &byte in slice {
                        if byte == b'\n' || byte == b'\r' {
                            if !line_buf.is_empty() {
                                let line = String::from_utf8_lossy(&line_buf);
                                cb(&line, is_stderr);
                                line_buf.clear();
                            }
                        } else {
                            line_buf.push(byte);
                            if line_buf.len() >= MAX_STREAM_LINE_BYTES {
                                let line = String::from_utf8_lossy(&line_buf);
                                cb(&line, is_stderr);
                                line_buf.clear();
                            }
                        }
                    }
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }

    if let Some(ref cb) = callback {
        if !line_buf.is_empty() {
            let line = String::from_utf8_lossy(&line_buf);
            cb(&line, is_stderr);
        }
    }

    let mut out = String::from_utf8_lossy(&captured).into_owned();
    if truncated {
        out.push_str(&format!("\n...[output truncated at {max_bytes} bytes]"));
    }
    out
}

/// Wait on `child` until completion or `timeout`, forcefully killing and reaping on timeout.
fn wait_with_timeout(child: &mut Child, timeout: Option<Duration>, start: Instant) -> NexusResult<Option<i32>> {
    match timeout {
        None => {
            let status = child.wait()?;
            Ok(status.code())
        }
        Some(limit) => {
            let mut poll_ms: u64 = 5;
            loop {
                if let Some(status) = child.try_wait()? {
                    return Ok(status.code());
                }
                if start.elapsed() >= limit {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(NexusError::Timeout {
                        message: format!(
                            "Command timed out after {} ms and was terminated",
                            limit.as_millis()
                        ),
                    });
                }
                let remaining = limit.saturating_sub(start.elapsed());
                let sleep_dur = Duration::from_millis(poll_ms).min(remaining);
                if !sleep_dur.is_zero() {
                    thread::sleep(sleep_dur);
                }
                poll_ms = (poll_ms + 5).min(25);
            }
        }
    }
}

/// Internal executor shared by synchronous, async, and streaming paths.
pub(crate) fn execute_command_inner(
    mut cmd: Command,
    timeout: Option<Duration>,
    max_output_bytes: usize,
    on_line: Option<LineCallback>,
) -> NexusResult<SafeCommandOutput> {
    let start = Instant::now();
    let mut child = cmd.spawn().map_err(|err| {
        NexusError::command_failed(
            "Failed to spawn system command",
            Some(err.to_string()),
        )
    })?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let cb_out = on_line.clone();
    let out_handle = thread::spawn(move || {
        stdout_pipe
            .map(|pipe| drain_bounded_stream(pipe, max_output_bytes, false, cb_out))
            .unwrap_or_default()
    });

    let err_handle = thread::spawn(move || {
        stderr_pipe
            .map(|pipe| drain_bounded_stream(pipe, max_output_bytes, true, on_line))
            .unwrap_or_default()
    });

    let wait_res = wait_with_timeout(&mut child, timeout, start);

    // Always join reader threads (after timeout kill, pipes close immediately).
    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();
    let duration_ms = start.elapsed().as_millis() as u64;

    let exit_code = wait_res?;

    Ok(SafeCommandOutput {
        exit_code,
        stdout,
        stderr,
        duration_ms,
    })
}

/// Map Polkit `pkexec` dismissal (`126`) or authorization failure (`127`) into
/// structured `NexusError` variants when an elevated command fails to authorize.
pub fn check_polkit_exit_status(
    spec: &SafeCommandSpec,
    output: &SafeCommandOutput,
) -> NexusResult<()> {
    if !spec.elevated {
        return Ok(());
    }
    match output.exit_code {
        Some(126) => Err(NexusError::Cancelled {
            message: "Polkit authentication dialog was dismissed by the user".to_string(),
        }),
        Some(127) => Err(NexusError::permission_denied(
            "Polkit authorization was denied or the authentication agent is unavailable",
        )),
        _ => Ok(()),
    }
}

/// Execute a validated [`SafeCommandSpec`] asynchronously on Tokio's blocking thread pool.
pub async fn run_command_async(spec: SafeCommandSpec) -> NexusResult<SafeCommandOutput> {
    tokio::task::spawn_blocking(move || SystemCommandRunner::default().run(&spec))
        .await
        .map_err(|err| NexusError::internal(format!("Command execution task failed: {err}")))?
}

/// Execute a validated [`SafeCommandSpec`] synchronously while streaming stdout/stderr lines
/// to `on_line(line, is_stderr)`.
pub fn run_command_streaming<F>(
    spec: &SafeCommandSpec,
    on_line: F,
) -> NexusResult<SafeCommandOutput>
where
    F: Fn(&str, bool) + Send + Sync + 'static,
{
    SystemCommandRunner::default().run_streaming(spec, on_line)
}

/// Execute a validated [`SafeCommandSpec`] asynchronously on Tokio's blocking pool
/// while streaming stdout/stderr lines live to `on_line(line, is_stderr)`.
pub async fn run_command_streaming_async<F>(
    spec: SafeCommandSpec,
    on_line: F,
) -> NexusResult<SafeCommandOutput>
where
    F: Fn(&str, bool) + Send + Sync + 'static,
{
    tokio::task::spawn_blocking(move || {
        SystemCommandRunner::default().run_streaming(&spec, on_line)
    })
    .await
    .map_err(|err| NexusError::internal(format!("Streaming command task failed: {err}")))?
}
