//! Linux systems telemetry, process, service & network domain
//! (owned by `linux-sys`).
//!
//! Submodules:
//! - `host`: Distro, kernel, DE/Wayland/X11, DMI, CPU/RAM specs & package manager probe
//! - `metrics`: Native `/proc` & `/sys` CPU, RAM, GPU, disk I/O, mounts, hwmon, battery
//! - `processes`: `/proc/[pid]` enumeration, inspection, safe signal & renice
//! - `services`: `systemd` system/user unit inspection, Polkit control & `journalctl` logs
//! - `network`: `/sys/class/net` + `/proc/net` interfaces, routing/DNS, sockets & diagnostics

pub mod host;
pub mod metrics;
pub mod network;
pub mod processes;
pub mod services;

pub use host::get_host_info;
pub use metrics::collect_metrics_snapshot;
pub use network::{get_network_overview, list_network_connections, run_network_diagnostic};
pub use processes::{
    get_process_detail, list_processes, send_process_signal, set_process_priority,
};
pub use services::{control_service, get_service_detail, get_service_logs, list_services};

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::error::NexusResult;

/// Default upper limit (4 MiB) on captured stdout/stderr per child process.
pub(crate) const DEFAULT_MAX_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

/// Captured output from a bounded, shell-free `argv` command execution.
#[derive(Debug, Clone)]
pub(crate) struct CommandCapture {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
}

/// Current UTC Unix timestamp in milliseconds.
pub(crate) fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Current UTC Unix timestamp in seconds.
pub(crate) fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Read kernel uptime in seconds from `/proc/uptime`.
pub(crate) fn read_uptime_secs() -> Option<f64> {
    let content = fs::read_to_string("/proc/uptime").ok()?;
    parse_uptime_secs(&content)
}

/// Parse `/proc/uptime` content into elapsed seconds.
pub(crate) fn parse_uptime_secs(content: &str) -> Option<f64> {
    content.split_whitespace().next()?.parse::<f64>().ok()
}

/// Read kernel boot time (`btime`) in Unix seconds from `/proc/stat`.
pub(crate) fn read_boot_time_epoch() -> Option<i64> {
    let content = fs::read_to_string("/proc/stat").ok()?;
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("btime ") {
            if let Ok(btime) = rest.trim().parse::<i64>() {
                return Some(btime);
            }
        }
    }
    None
}

/// Read the trimmed hostname from `/proc/sys/kernel/hostname` (with fallbacks).
pub(crate) fn read_hostname() -> String {
    if let Ok(s) = fs::read_to_string("/proc/sys/kernel/hostname") {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Ok(s) = fs::read_to_string("/etc/hostname") {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let mut buf = [0u8; 256];
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast::<libc::c_char>(), buf.len()) };
    if rc == 0 {
        let len = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        if let Ok(s) = std::str::from_utf8(&buf[..len]) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    "unknown".to_string()
}

/// Locate an executable binary on `PATH` (or verify an explicit path).
pub(crate) fn which_in_path(binary: &str) -> Option<PathBuf> {
    let candidate_path = Path::new(binary);
    if candidate_path.is_absolute() {
        return is_executable_file(candidate_path).then(|| candidate_path.to_path_buf());
    }

    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let full = dir.join(binary);
        if is_executable_file(&full) {
            return Some(full);
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111 != 0),
        Err(_) => false,
    }
}

/// Execute a system binary strictly via `argv` (NEVER via shell interpolation),
/// delegating to [`crate::security::SystemCommandRunner`] for trusted binary resolution,
/// full `DANGEROUS_ENV_VARS` scrubbing, bounded output draining, and timeout enforcement.
pub(crate) fn run_command_bounded(
    program: &str,
    args: &[&str],
    timeout: Duration,
    max_output_bytes: usize,
) -> NexusResult<CommandCapture> {
    use crate::security::{CommandRunner, SafeCommandSpec, SystemCommandRunner};

    let spec = SafeCommandSpec::new(
        program,
        args.iter().map(|s| (*s).to_string()).collect(),
        false,
    )?
    .with_timeout(Some(timeout.as_secs().max(1)));
    let runner = SystemCommandRunner::with_max_output_bytes(max_output_bytes);
    let out = runner.run(&spec)?;
    let truncated = out.stdout.contains("...[output truncated at ")
        || out.stderr.contains("...[output truncated at ");
    Ok(CommandCapture {
        exit_code: out.exit_code,
        stdout: out.stdout,
        stderr: out.stderr,
        truncated,
    })
}
