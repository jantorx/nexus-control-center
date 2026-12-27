//! Pure-Rust Linux process manager reading `/proc/[pid]` directly with zero
//! subprocess spawning, plus safe signal delivery and niceness adjustment.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crate::error::{NexusError, NexusResult};
use crate::models::{
    ProcessActionRequest, ProcessDetail, ProcessInfo, ProcessListResponse, ProcessPriorityRequest,
    ProcessSignal,
};

use super::{now_epoch_ms, now_epoch_secs, read_boot_time_epoch, read_uptime_secs};

// ============================================================================
// Cached Kernel Constants & User Map
// ============================================================================

struct PasswdCache {
    mtime: Option<SystemTime>,
    uid_to_name: HashMap<u32, String>,
}

struct PrevProcCpu {
    timestamp: Instant,
    /// Keyed by `(pid, starttime_ticks)` to avoid PID-reuse artifacts.
    cpu_ticks: HashMap<(i32, u64), u64>,
}

static PASSWD_CACHE: OnceLock<Mutex<PasswdCache>> = OnceLock::new();
static PREV_PROC_CPU: OnceLock<Mutex<Option<PrevProcCpu>>> = OnceLock::new();
static CLK_TCK: OnceLock<u64> = OnceLock::new();
static PAGE_SIZE: OnceLock<u64> = OnceLock::new();
static BOOT_TIME_EPOCH: OnceLock<i64> = OnceLock::new();

fn clk_tck() -> u64 {
    *CLK_TCK.get_or_init(|| {
        let v = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        if v > 0 { v as u64 } else { 100 }
    })
}

fn page_size() -> u64 {
    *PAGE_SIZE.get_or_init(|| {
        let v = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        if v > 0 { v as u64 } else { 4096 }
    })
}

fn boot_time_epoch() -> i64 {
    *BOOT_TIME_EPOCH.get_or_init(|| {
        read_boot_time_epoch().unwrap_or_else(|| {
            let up = read_uptime_secs().unwrap_or(0.0) as i64;
            now_epoch_secs().saturating_sub(up)
        })
    })
}

fn lookup_username(uid: u32) -> String {
    let lock = PASSWD_CACHE.get_or_init(|| {
        Mutex::new(PasswdCache {
            mtime: None,
            uid_to_name: HashMap::new(),
        })
    });
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    let curr_mtime = fs::metadata("/etc/passwd").and_then(|m| m.modified()).ok();

    if guard.uid_to_name.is_empty() || guard.mtime != curr_mtime {
        if let Ok(content) = fs::read_to_string("/etc/passwd") {
            guard.uid_to_name = parse_passwd_uids(&content);
            guard.mtime = curr_mtime;
        }
    }

    guard
        .uid_to_name
        .get(&uid)
        .cloned()
        .unwrap_or_else(|| uid.to_string())
}

pub fn parse_passwd_uids(content: &str) -> HashMap<u32, String> {
    let mut map = HashMap::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split(':');
        let Some(name) = parts.next() else { continue };
        let _pw = parts.next();
        let Some(uid_str) = parts.next() else { continue };
        if let Ok(uid) = uid_str.parse::<u32>() {
            map.entry(uid).or_insert_with(|| name.to_string());
        }
    }
    map
}

// ============================================================================
// Pure `/proc/[pid]` Parsers
// ============================================================================

#[derive(Debug, Clone)]
pub struct ParsedProcStat {
    pub pid: i32,
    pub comm: String,
    pub state: String,
    pub ppid: i32,
    pub utime: u64,
    pub stime: u64,
    pub nice: i32,
    pub threads: u32,
    pub starttime: u64,
    pub vsize: u64,
    pub rss_pages: u64,
}

/// Parse `/proc/<pid>/stat`, safely handling process names containing spaces or parentheses.
pub fn parse_proc_stat_line(content: &str) -> Option<ParsedProcStat> {
    let trimmed = content.trim();
    let open_paren = trimmed.find('(')?;
    let close_paren = trimmed.rfind(')')?;
    if close_paren <= open_paren {
        return None;
    }

    let pid = trimmed[..open_paren].trim().parse::<i32>().ok()?;
    let comm = trimmed[open_paren + 1..close_paren].to_string();
    let rest = trimmed[close_paren + 1..].trim();
    let fields: Vec<&str> = rest.split_whitespace().collect();
    // Fields after `(comm)`: 0=state, 1=ppid, ..., 11=utime, 12=stime, 16=nice, 17=num_threads, 19=starttime, 20=vsize, 21=rss
    if fields.len() < 22 {
        return None;
    }

    let state = fields[0].to_string();
    let ppid = fields[1].parse::<i32>().unwrap_or(0);
    let utime = fields[11].parse::<u64>().unwrap_or(0);
    let stime = fields[12].parse::<u64>().unwrap_or(0);
    let nice = fields[16].parse::<i32>().unwrap_or(0);
    let threads = fields[17].parse::<u32>().unwrap_or(1);
    let starttime = fields[19].parse::<u64>().unwrap_or(0);
    let vsize = fields[20].parse::<u64>().unwrap_or(0);
    let rss_pages = fields[21].parse::<i64>().unwrap_or(0).max(0) as u64;

    Some(ParsedProcStat {
        pid,
        comm,
        state,
        ppid,
        utime,
        stime,
        nice,
        threads,
        starttime,
        vsize,
        rss_pages,
    })
}

#[derive(Debug, Default)]
struct ParsedProcStatus {
    uid: u32,
    vm_rss_bytes: Option<u64>,
    vm_size_bytes: Option<u64>,
    kthread: Option<bool>,
    voluntary_ctxt_switches: Option<u64>,
    nonvoluntary_ctxt_switches: Option<u64>,
}

fn parse_proc_status(content: &str) -> ParsedProcStatus {
    let mut out = ParsedProcStatus::default();
    for line in content.lines() {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let v = val.trim();
        match key.trim() {
            "Uid" => {
                if let Some(real_uid) = v.split_whitespace().next() {
                    if let Ok(u) = real_uid.parse::<u32>() {
                        out.uid = u;
                    }
                }
            }
            "VmRSS" => {
                if let Some(kb) = v.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                    out.vm_rss_bytes = Some(kb.saturating_mul(1024));
                }
            }
            "VmSize" => {
                if let Some(kb) = v.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                    out.vm_size_bytes = Some(kb.saturating_mul(1024));
                }
            }
            "Kthread" => {
                out.kthread = Some(v == "1");
            }
            "voluntary_ctxt_switches" => {
                out.voluntary_ctxt_switches = v.parse::<u64>().ok();
            }
            "nonvoluntary_ctxt_switches" => {
                out.nonvoluntary_ctxt_switches = v.parse::<u64>().ok();
            }
            _ => {}
        }
    }
    out
}

fn parse_proc_io(content: &str) -> (u64, u64) {
    let mut read_bytes = 0u64;
    let mut write_bytes = 0u64;
    for line in content.lines() {
        if let Some(v) = line.strip_prefix("read_bytes:") {
            read_bytes = v.trim().parse::<u64>().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("write_bytes:") {
            write_bytes = v.trim().parse::<u64>().unwrap_or(0);
        }
    }
    (read_bytes, write_bytes)
}

fn read_proc_cmdline(pid_dir: &Path) -> String {
    let Ok(bytes) = fs::read(pid_dir.join("cmdline")) else {
        return String::new();
    };
    if bytes.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = bytes
        .split(|&b| b == 0)
        .filter(|slice| !slice.is_empty())
        .map(|slice| String::from_utf8_lossy(slice).into_owned())
        .collect();
    parts.join(" ")
}

fn read_proc_cgroup(pid_dir: &Path) -> Option<String> {
    let content = fs::read_to_string(pid_dir.join("cgroup")).ok()?;
    for line in content.lines() {
        if let Some(path) = line.strip_prefix("0::") {
            let trimmed = path.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    content
        .lines()
        .next()
        .and_then(|l| l.splitn(3, ':').nth(2))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

struct RawProcessSample {
    info: ProcessInfo,
    total_ticks: u64,
    starttime: u64,
    voluntary_ctxt_switches: Option<u64>,
    nonvoluntary_ctxt_switches: Option<u64>,
}

fn read_single_process(pid: i32) -> Option<RawProcessSample> {
    let pid_dir = Path::new("/proc").join(pid.to_string());
    let stat_raw = fs::read_to_string(pid_dir.join("stat")).ok()?;
    let stat = parse_proc_stat_line(&stat_raw)?;

    let status_raw = fs::read_to_string(pid_dir.join("status")).unwrap_or_default();
    let status = parse_proc_status(&status_raw);

    let cmdline = read_proc_cmdline(&pid_dir);
    let exe_path = fs::read_link(pid_dir.join("exe"))
        .ok()
        .map(|p| p.to_string_lossy().into_owned());

    let memory_rss_bytes = status
        .vm_rss_bytes
        .unwrap_or_else(|| stat.rss_pages.saturating_mul(page_size()));
    let memory_vms_bytes = status.vm_size_bytes.unwrap_or(stat.vsize);

    let memory_shared_bytes = fs::read_to_string(pid_dir.join("statm"))
        .ok()
        .and_then(|s| s.split_whitespace().nth(2)?.parse::<u64>().ok())
        .map(|pages| pages.saturating_mul(page_size()))
        .unwrap_or(0);

    let (disk_read_bytes, disk_write_bytes) = fs::read_to_string(pid_dir.join("io"))
        .map(|s| parse_proc_io(&s))
        .unwrap_or((0, 0));

    let is_kernel_thread = status.kthread.unwrap_or(false)
        || pid == 2
        || stat.ppid == 2
        || (cmdline.is_empty() && stat.vsize == 0);

    let start_time_epoch = boot_time_epoch().saturating_add((stat.starttime / clk_tck()) as i64);
    let cgroup = read_proc_cgroup(&pid_dir);
    let user = lookup_username(status.uid);

    let total_ticks = stat.utime.saturating_add(stat.stime);

    Some(RawProcessSample {
        info: ProcessInfo {
            pid: stat.pid,
            ppid: stat.ppid,
            name: stat.comm,
            exe_path,
            cmdline,
            user,
            uid: status.uid,
            state: stat.state,
            cpu_percent: 0.0,
            memory_rss_bytes,
            memory_vms_bytes,
            memory_shared_bytes,
            disk_read_bytes,
            disk_write_bytes,
            threads: stat.threads,
            nice: stat.nice,
            start_time_epoch,
            cgroup,
            is_kernel_thread,
        },
        total_ticks,
        starttime: stat.starttime,
        voluntary_ctxt_switches: status.voluntary_ctxt_switches,
        nonvoluntary_ctxt_switches: status.nonvoluntary_ctxt_switches,
    })
}

fn collect_all_proc_ticks() -> HashMap<(i32, u64), u64> {
    let mut map = HashMap::new();
    let Ok(entries) = fs::read_dir("/proc") else {
        return map;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        let Ok(pid) = s.parse::<i32>() else { continue };
        if let Ok(raw) = fs::read_to_string(entry.path().join("stat")) {
            if let Some(st) = parse_proc_stat_line(&raw) {
                map.insert((pid, st.starttime), st.utime.saturating_add(st.stime));
            }
        }
    }
    map
}

// ============================================================================
// Public Commands
// ============================================================================

/// List live processes directly from `/proc`, with real delta CPU %, filtering, and sorting.
pub fn list_processes(
    filter: Option<String>,
    sort_by: Option<String>,
) -> NexusResult<ProcessListResponse> {
    let timestamp_ms = now_epoch_ms();
    let lock = PREV_PROC_CPU.get_or_init(|| Mutex::new(None));

    // Take a quick 60ms baseline on the very first invocation so CPU % is live immediately.
    {
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            let baseline = collect_all_proc_ticks();
            *guard = Some(PrevProcCpu {
                timestamp: Instant::now(),
                cpu_ticks: baseline,
            });
            drop(guard);
            thread::sleep(Duration::from_millis(60));
        }
    }

    let entries = fs::read_dir("/proc")?;
    let mut samples = Vec::with_capacity(256);
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        let Ok(pid) = s.parse::<i32>() else { continue };
        if let Some(sample) = read_single_process(pid) {
            samples.push(sample);
        }
    }

    let now = Instant::now();
    let ticks_per_sec = clk_tck() as f64;
    let mut current_ticks: HashMap<(i32, u64), u64> = HashMap::with_capacity(samples.len());
    for s in &samples {
        current_ticks.insert((s.info.pid, s.starttime), s.total_ticks);
    }

    {
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(prev) = guard.as_ref() {
            let dt = now.duration_since(prev.timestamp).as_secs_f64();
            if dt >= 0.02 {
                for s in &mut samples {
                    if let Some(&prev_t) = prev.cpu_ticks.get(&(s.info.pid, s.starttime)) {
                        let delta_ticks = s.total_ticks.saturating_sub(prev_t);
                        let pct = ((delta_ticks as f64 / ticks_per_sec) / dt) * 100.0;
                        s.info.cpu_percent = (pct * 100.0).round() / 100.0;
                    }
                }
                *guard = Some(PrevProcCpu {
                    timestamp: now,
                    cpu_ticks: current_ticks,
                });
            }
        } else {
            *guard = Some(PrevProcCpu {
                timestamp: now,
                cpu_ticks: current_ticks,
            });
        }
    }

    let mut running_count = 0u32;
    let mut sleeping_count = 0u32;
    let mut zombie_count = 0u32;
    for s in &samples {
        match s.info.state.as_str() {
            "R" => running_count += 1,
            "S" | "D" | "I" => sleeping_count += 1,
            "Z" => zombie_count += 1,
            _ => {}
        }
    }
    let total_count = samples.len() as u32;

    let filter_norm = filter
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());

    let mut processes: Vec<ProcessInfo> = samples
        .into_iter()
        .map(|s| s.info)
        .filter(|p| match &filter_norm {
            None => true,
            Some(q) => {
                p.name.to_ascii_lowercase().contains(q)
                    || p.cmdline.to_ascii_lowercase().contains(q)
                    || p.user.to_ascii_lowercase().contains(q)
                    || p.pid.to_string().contains(q)
                    || p.exe_path
                        .as_deref()
                        .is_some_and(|e| e.to_ascii_lowercase().contains(q))
            }
        })
        .collect();

    sort_processes(&mut processes, sort_by.as_deref());

    Ok(ProcessListResponse {
        timestamp_ms,
        total_count,
        running_count,
        sleeping_count,
        zombie_count,
        processes,
    })
}

fn sort_processes(processes: &mut [ProcessInfo], sort_by: Option<&str>) {
    let raw = sort_by.unwrap_or("cpu").trim().to_ascii_lowercase();
    let (field, explicit_dir) = match raw.split_once(':') {
        Some((f, d)) => (f, Some(d)),
        None => (raw.as_str(), None),
    };

    let descending = match explicit_dir {
        Some("asc") => false,
        Some("desc") => true,
        _ => !matches!(field, "pid" | "name" | "user" | "nice" | "state"),
    };

    processes.sort_by(|a, b| {
        let ord = match field {
            "memory" | "mem" | "rss" | "memory_rss_bytes" | "memoryrssbytes" => {
                a.memory_rss_bytes.cmp(&b.memory_rss_bytes)
            }
            "pid" => a.pid.cmp(&b.pid),
            "ppid" => a.ppid.cmp(&b.ppid),
            "name" => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
            "user" => a.user.to_ascii_lowercase().cmp(&b.user.to_ascii_lowercase()),
            "threads" => a.threads.cmp(&b.threads),
            "nice" => a.nice.cmp(&b.nice),
            "state" => a.state.cmp(&b.state),
            "disk" | "io" => (a.disk_read_bytes + a.disk_write_bytes)
                .cmp(&(b.disk_read_bytes + b.disk_write_bytes)),
            _ => a
                .cpu_percent
                .total_cmp(&b.cpu_percent)
                .then_with(|| a.memory_rss_bytes.cmp(&b.memory_rss_bytes)),
        };
        let directed = if descending { ord.reverse() } else { ord };
        directed.then_with(|| a.pid.cmp(&b.pid))
    });
}

/// Inspect deep details for a single PID from `/proc/<pid>`.
pub fn get_process_detail(pid: i32) -> NexusResult<ProcessDetail> {
    if pid <= 0 {
        return Err(NexusError::validation("PID must be a positive integer"));
    }

    let mut sample = read_single_process(pid)
        .ok_or_else(|| NexusError::not_found(format!("Process {pid} does not exist")))?;

    if let Some(lock) = PREV_PROC_CPU.get() {
        if let Ok(guard) = lock.lock() {
            if let Some(prev) = guard.as_ref() {
                let dt = Instant::now().duration_since(prev.timestamp).as_secs_f64();
                if dt >= 0.02 {
                    if let Some(&prev_t) = prev.cpu_ticks.get(&(sample.info.pid, sample.starttime))
                    {
                        let delta_ticks = sample.total_ticks.saturating_sub(prev_t);
                        let pct = ((delta_ticks as f64 / clk_tck() as f64) / dt) * 100.0;
                        sample.info.cpu_percent = (pct * 100.0).round() / 100.0;
                    }
                }
            }
        }
    }

    let parent_name = if sample.info.ppid > 0 {
        fs::read_to_string(format!("/proc/{}/comm", sample.info.ppid))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    let mut children_pids = Vec::new();
    if let Ok(entries) = fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(s) = name.to_str() else { continue };
            let Ok(other_pid) = s.parse::<i32>() else {
                continue;
            };
            if let Ok(stat_raw) = fs::read_to_string(entry.path().join("stat")) {
                if let Some(st) = parse_proc_stat_line(&stat_raw) {
                    if st.ppid == pid {
                        children_pids.push(other_pid);
                    }
                }
            }
        }
    }
    children_pids.sort_unstable();

    let pid_dir = Path::new("/proc").join(pid.to_string());
    let open_files_count = fs::read_dir(pid_dir.join("fd"))
        .ok()
        .map(|it| it.count() as u32);
    let cwd = fs::read_link(pid_dir.join("cwd"))
        .ok()
        .map(|p| p.to_string_lossy().into_owned());

    Ok(ProcessDetail {
        info: sample.info,
        parent_name,
        children_pids,
        open_files_count,
        cwd,
        voluntary_ctxt_switches: sample.voluntary_ctxt_switches,
        nonvoluntary_ctxt_switches: sample.nonvoluntary_ctxt_switches,
    })
}

/// Strictly validate that a PID is safe to signal or reprioritize.
/// Blocks PID <= 0, PID 1 (init), PID 2 (kthreadd), current NEXUS PID, and kernel threads.
pub fn validate_target_pid_safe(pid: i32) -> NexusResult<()> {
    if pid <= 0 {
        return Err(NexusError::policy_blocked(
            "Invalid target PID",
            "PID 0 and negative process group IDs are strictly blocked.",
        ));
    }
    if pid == 1 {
        return Err(NexusError::policy_blocked(
            "Cannot modify PID 1 (init/systemd)",
            "Terminating or altering PID 1 would crash the operating system.",
        ));
    }
    if pid == 2 {
        return Err(NexusError::policy_blocked(
            "Cannot modify PID 2 (kthreadd)",
            "Kernel thread daemon is protected.",
        ));
    }
    let self_pid = std::process::id() as i32;
    if pid == self_pid {
        return Err(NexusError::policy_blocked(
            "Cannot signal or alter NEXUS itself",
            format!("Target PID {pid} matches the running NEXUS process."),
        ));
    }

    let sample = read_single_process(pid)
        .ok_or_else(|| NexusError::not_found(format!("Process {pid} was not found")))?;

    if sample.info.is_kernel_thread {
        return Err(NexusError::policy_blocked(
            format!("Cannot modify kernel thread '{}' (PID {pid})", sample.info.name),
            "Kernel threads are protected from user signals and reprioritization.",
        ));
    }

    Ok(())
}

/// Send a safe POSIX signal to a validated process via `libc::kill` (never silently elevates).
pub fn send_process_signal(request: ProcessActionRequest) -> NexusResult<()> {
    validate_target_pid_safe(request.pid)?;

    let sig = match request.signal {
        ProcessSignal::Term => libc::SIGTERM,
        ProcessSignal::Kill => libc::SIGKILL,
        ProcessSignal::Int => libc::SIGINT,
        ProcessSignal::Hup => libc::SIGHUP,
        ProcessSignal::Stop => libc::SIGSTOP,
        ProcessSignal::Cont => libc::SIGCONT,
    };

    let rc = unsafe { libc::kill(request.pid, sig) };
    if rc == 0 {
        tracing::info!(pid = request.pid, signal = ?request.signal, "Sent signal to process");
        return Ok(());
    }

    let err = std::io::Error::last_os_error();
    match err.raw_os_error() {
        Some(libc::EPERM) => Err(NexusError::PermissionDenied {
            message: format!("Permission denied sending {:?} to PID {}", request.signal, request.pid),
            details: Some("The target process is owned by another user (e.g., root).".to_string()),
        }),
        Some(libc::ESRCH) => Err(NexusError::not_found(format!(
            "Process {} exited before signal could be delivered",
            request.pid
        ))),
        _ => Err(NexusError::IoError {
            message: format!("Failed to send signal to PID {}", request.pid),
            details: Some(err.to_string()),
        }),
    }
}

/// Adjust process scheduling niceness (`-20..=19`) via `libc::setpriority`.
pub fn set_process_priority(request: ProcessPriorityRequest) -> NexusResult<()> {
    if !(-20..=19).contains(&request.nice) {
        return Err(NexusError::validation(
            "Nice value must be between -20 (highest priority) and 19 (lowest priority)",
        ));
    }
    validate_target_pid_safe(request.pid)?;

    let rc = unsafe {
        libc::setpriority(
            libc::PRIO_PROCESS,
            request.pid as libc::id_t,
            request.nice,
        )
    };
    if rc == 0 {
        tracing::info!(pid = request.pid, nice = request.nice, "Updated process priority");
        return Ok(());
    }

    let err = std::io::Error::last_os_error();
    match err.raw_os_error() {
        Some(libc::EPERM) | Some(libc::EACCES) => Err(NexusError::PermissionDenied {
            message: format!(
                "Permission denied setting nice={} on PID {}",
                request.nice, request.pid
            ),
            details: Some(
                "Lowering niceness (increasing priority) or modifying another user's process requires CAP_SYS_NICE / root privileges."
                    .to_string(),
            ),
        }),
        Some(libc::ESRCH) => Err(NexusError::not_found(format!(
            "Process {} no longer exists",
            request.pid
        ))),
        _ => Err(NexusError::IoError {
            message: format!("Failed to update priority for PID {}", request.pid),
            details: Some(err.to_string()),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::NexusErrorCode;

    #[test]
    fn parses_proc_stat_with_spaces_and_nested_parens() {
        let line = "4242 (Web Content (1)) S 1000 4242 1000 0 -1 4194304 100 0 0 0 120 35 0 0 20 5 12 0 98765 524288000 10240 18446744073709551615 0 0 0 0 0 0 0 0 0 0 0 0 17 2 0 0 0 0 0";
        let st = parse_proc_stat_line(line).expect("parse stat");
        assert_eq!(st.pid, 4242);
        assert_eq!(st.comm, "Web Content (1)");
        assert_eq!(st.state, "S");
        assert_eq!(st.ppid, 1000);
        assert_eq!(st.utime, 120);
        assert_eq!(st.stime, 35);
        assert_eq!(st.nice, 5);
        assert_eq!(st.threads, 12);
        assert_eq!(st.starttime, 98765);
        assert_eq!(st.vsize, 524_288_000);
        assert_eq!(st.rss_pages, 10240);
    }

    #[test]
    fn parses_etc_passwd_uids() {
        let fixture = "\
root:x:0:0:root:/root:/bin/bash
jantor:x:1000:1000:Jan:/home/jantor:/bin/zsh
nobody:x:65534:65534:Nobody:/:/usr/bin/nologin
";
        let map = parse_passwd_uids(fixture);
        assert_eq!(map.get(&0).map(String::as_str), Some("root"));
        assert_eq!(map.get(&1000).map(String::as_str), Some("jantor"));
        assert_eq!(map.get(&65534).map(String::as_str), Some("nobody"));
    }

    #[test]
    fn strictly_blocks_pid_zero_one_two_and_self() {
        for forbidden in [0, -1, 1, 2, std::process::id() as i32] {
            let err = send_process_signal(ProcessActionRequest {
                pid: forbidden,
                signal: ProcessSignal::Term,
            })
            .expect_err("forbidden PID must be blocked");
            assert_eq!(err.code(), NexusErrorCode::PolicyBlocked);
        }

        let bad_nice = set_process_priority(ProcessPriorityRequest { pid: 99999, nice: -25 })
            .expect_err("nice out of range must fail");
        assert_eq!(bad_nice.code(), NexusErrorCode::ValidationFailed);
    }

    #[test]
    fn live_list_processes_and_self_detail_smoke_test() {
        let resp = list_processes(None, Some("cpu".to_string())).expect("list_processes");
        assert!(resp.total_count > 0);
        assert!(!resp.processes.is_empty());

        let self_pid = std::process::id() as i32;
        let detail = get_process_detail(self_pid).expect("get_process_detail(self)");
        assert_eq!(detail.info.pid, self_pid);
        assert!(!detail.info.name.is_empty());
        assert!(!detail.info.is_kernel_thread);
    }
}
