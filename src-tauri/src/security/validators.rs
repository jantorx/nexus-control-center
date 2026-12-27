//! Strict input, path, PID, script, and endpoint validators for Project NEXUS.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;

use crate::error::{NexusError, NexusResult};
use crate::security::policy::{
    is_protected_path, ALLOWED_BINARIES, ALLOWED_INSTALLER_EXTENSIONS, TRUSTED_BIN_DIRS,
};

/// Linux `PF_KTHREAD` process flag in `/proc/[pid]/stat` (`include/linux/sched.h`).
const PF_KTHREAD: u64 = 0x0020_0000;

/// Maximum permitted length for user-authored automation scripts (64 KiB).
pub const MAX_SCRIPT_BYTES: usize = 64 * 1024;

/// Critical system/session processes that require `allow_force = true` before signaling.
const CRITICAL_SESSION_PROCESSES: &[&str] = &[
    "systemd",
    "init",
    "dbus-daemon",
    "dbus-broker",
    "polkitd",
    "sshd",
    "networkmanager",
    "xorg",
    "xwayland",
    "kwin_wayland",
    "kwin_x11",
    "gnome-shell",
    "sway",
    "hyprland",
];

/// Verify that a binary name or absolute path is present in the NEXUS allowlist.
///
/// If a path with `/` is supplied, it must be absolute, free of `..` traversal,
/// and reside inside one of [`TRUSTED_BIN_DIRS`] to prevent binary spoofing via
/// untrusted directories such as `/tmp`.
pub fn validate_allowed_binary(program: &str) -> NexusResult<()> {
    if program.is_empty()
        || program.len() > 256
        || program.contains('\0')
        || program.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(NexusError::validation(
            "Program name must be non-empty and free of whitespace or control characters",
        ));
    }

    let path = Path::new(program);
    if program.contains('/') {
        if !path.is_absolute() {
            return Err(NexusError::policy_blocked(
                "Relative binary paths are not permitted",
                format!("Rejected program path: '{program}'"),
            ));
        }
        if path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
        {
            return Err(NexusError::policy_blocked(
                "Binary path must not contain traversal segments",
                format!("Rejected program path: '{program}'"),
            ));
        }
        let parent = path.parent().and_then(|p| p.to_str()).unwrap_or("");
        if !TRUSTED_BIN_DIRS.contains(&parent) {
            return Err(NexusError::policy_blocked(
                format!("Binary directory '{parent}' is not a trusted system location"),
                "Only vetted binaries from trusted system directories may be executed.",
            ));
        }
    }

    let basename = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(program);

    if ALLOWED_BINARIES.contains(&basename) {
        Ok(())
    } else {
        Err(NexusError::policy_blocked(
            format!("Program '{basename}' is not on the NEXUS command allowlist"),
            "Only vetted system binaries may be invoked directly.",
        ))
    }
}

/// Validate a Linux package identifier (rejects flag injection, whitespace, shell metacharacters).
pub fn validate_package_name(name: &str) -> NexusResult<()> {
    if name.is_empty() || name.len() > 128 {
        return Err(NexusError::validation(
            "Package name must be between 1 and 128 characters",
        ));
    }
    if name.starts_with('-') {
        return Err(NexusError::validation(
            "Package name must not start with '-' (flag injection prevented)",
        ));
    }
    if name.contains("..") || !name.chars().any(|c| c.is_ascii_alphanumeric()) {
        return Err(NexusError::validation(
            "Package name must contain alphanumeric characters and must not contain '..'",
        ));
    }
    let valid = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-' | '@' | ':'));
    if !valid {
        return Err(NexusError::validation_with_details(
            "Invalid characters in package name",
            format!("Rejected input: '{name}'"),
        ));
    }
    Ok(())
}

/// Validate a `systemd` unit name.
pub fn validate_unit_name(name: &str) -> NexusResult<()> {
    if name.is_empty()
        || name.len() > 256
        || name.starts_with('-')
        || name.contains("..")
        || !name.chars().any(|c| c.is_ascii_alphanumeric())
    {
        return Err(NexusError::validation("Invalid systemd unit name"));
    }
    let valid = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '@' | ':' | '\\'));
    if !valid {
        return Err(NexusError::validation_with_details(
            "Invalid characters in systemd unit name",
            format!("Rejected unit: '{name}'"),
        ));
    }
    Ok(())
}

/// Validate a hostname or IP address for safe network diagnostics (`ping` / DNS).
pub fn validate_host_target(target: &str) -> NexusResult<()> {
    if target.is_empty()
        || target.len() > 253
        || target.starts_with('-')
        || target.ends_with('-')
        || target.starts_with('.')
        || target.contains("..")
        || !target.chars().any(|c| c.is_ascii_alphanumeric())
    {
        return Err(NexusError::validation("Invalid network target"));
    }
    let valid = target
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
    if !valid {
        return Err(NexusError::validation(
            "Network target contains disallowed characters",
        ));
    }
    Ok(())
}

/// Validate a package/app search query string (prevents flag injection and control chars).
pub fn validate_search_query(query: &str) -> NexusResult<()> {
    let trimmed = query.trim();
    if trimmed.len() > 128 {
        return Err(NexusError::validation(
            "Search query must not exceed 128 characters",
        ));
    }
    if trimmed.starts_with('-') {
        return Err(NexusError::validation(
            "Search query must not start with '-' (flag injection prevented)",
        ));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || matches!(c, '\0' | ';' | '|' | '&' | '`' | '$'))
    {
        return Err(NexusError::validation(
            "Search query contains disallowed control or shell metacharacters",
        ));
    }
    Ok(())
}

/// Validate a POSIX process niceness value (`-20..=19`).
pub fn validate_nice_value(nice: i32) -> NexusResult<()> {
    if (-20..=19).contains(&nice) {
        Ok(())
    } else {
        Err(NexusError::validation(
            "Process nice priority must be between -20 and 19",
        ))
    }
}

/// Validate and canonicalize a filesystem path, ensuring:
/// 1. No NUL bytes, control characters, or raw `..` parent traversal segments.
/// 2. Symlinks are resolved via `std::fs::canonicalize`.
/// 3. The canonical target is not in [`crate::security::PROTECTED_PATHS`] or a protected subtree.
/// 4. The canonical target resides strictly within at least one canonicalized root in `allowed_roots`.
pub fn validate_safe_path(path: &Path, allowed_roots: &[PathBuf]) -> NexusResult<PathBuf> {
    let raw = path.to_string_lossy();
    if raw.is_empty() || raw.contains('\0') || raw.chars().any(|c| c.is_control()) {
        return Err(NexusError::validation(
            "Path must be non-empty and free of control characters",
        ));
    }

    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(NexusError::policy_blocked(
            "Path traversal ('..') is not permitted",
            format!("Rejected path: '{raw}'"),
        ));
    }

    if allowed_roots.is_empty() {
        return Err(NexusError::policy_blocked(
            "No allowed directory roots configured for path operation",
            "Refusing path access without an explicit containment boundary.",
        ));
    }

    let canonical = std::fs::canonicalize(path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            NexusError::not_found(format!("Path does not exist: '{raw}'"))
        } else {
            NexusError::from(err)
        }
    })?;

    if is_protected_path(&canonical) {
        return Err(NexusError::policy_blocked(
            "Target path is a protected system or root location",
            canonical.to_string_lossy().into_owned(),
        ));
    }

    let mut within_allowed = false;
    for root in allowed_roots {
        if let Ok(canon_root) = std::fs::canonicalize(root) {
            if canonical.starts_with(&canon_root) {
                within_allowed = true;
                break;
            }
        }
    }

    if !within_allowed {
        return Err(NexusError::policy_blocked(
            "Target path resolves outside allowed directories",
            canonical.to_string_lossy().into_owned(),
        ));
    }

    Ok(canonical)
}

/// Returns `true` if `file_name` ends with one of [`ALLOWED_INSTALLER_EXTENSIONS`]
/// (matched case-insensitively).
pub fn has_allowed_installer_extension(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    ALLOWED_INSTALLER_EXTENSIONS
        .iter()
        .any(|ext| lower.ends_with(ext) && lower.len() > ext.len())
}

/// Validate a downloaded installer path:
/// - Must pass [`validate_safe_path`] (canonicalized, non-protected, inside `allowed_roots`).
/// - Must be a regular file (rejects directories, FIFOs, sockets, device nodes).
/// - Both the supplied filename and the canonical target filename must carry an
///   allowed installer extension (`.deb`, `.rpm`, `.AppImage`, `.flatpak`,
///   `.flatpakref`, `.pkg.tar.zst`, `.pkg.tar.xz`, `.pkg.tar.gz`) and must not
///   start with `-`.
pub fn validate_installer_path(path: &Path, allowed_roots: &[PathBuf]) -> NexusResult<PathBuf> {
    let orig_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| NexusError::validation("Installer path must include a valid UTF-8 filename"))?;

    if orig_name.starts_with('-') {
        return Err(NexusError::validation(
            "Installer filename must not start with '-' (flag injection prevented)",
        ));
    }
    if !has_allowed_installer_extension(orig_name) {
        return Err(NexusError::validation_with_details(
            "Unsupported installer file extension",
            format!("File '{orig_name}' does not match an allowed package/installer format"),
        ));
    }

    let canonical = validate_safe_path(path, allowed_roots)?;

    let canon_name = canonical
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| NexusError::validation("Canonical installer path has invalid filename"))?;

    if canon_name.starts_with('-') || !has_allowed_installer_extension(canon_name) {
        return Err(NexusError::policy_blocked(
            "Canonical installer target does not have an allowed installer extension",
            canonical.to_string_lossy().into_owned(),
        ));
    }

    let metadata = std::fs::metadata(&canonical)?;
    if !metadata.is_file() {
        return Err(NexusError::validation(
            "Installer target must be a regular file",
        ));
    }

    Ok(canonical)
}

/// Parse `/proc/[pid]/stat` contents and determine whether the entry represents
/// a Linux kernel thread.
pub(crate) fn is_kernel_thread_stat(stat_content: &str, cmdline_empty: bool) -> bool {
    let Some(close_paren) = stat_content.rfind(')') else {
        return false;
    };
    let rest = stat_content.get(close_paren + 1..).unwrap_or("");
    let fields: Vec<&str> = rest.split_whitespace().collect();
    // Fields after `(comm)`:
    // 0: state, 1: ppid, 2: pgrp, 3: session, 4: tty_nr, 5: tpgid, 6: flags
    let state = fields.first().copied().unwrap_or("");
    let ppid = fields
        .get(1)
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(-1);
    let flags = fields
        .get(6)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);

    if (flags & PF_KTHREAD) != 0 {
        return true;
    }

    if ppid == 2 && cmdline_empty {
        return true;
    }

    // Kernel threads have empty cmdline and are not zombie user processes.
    // PID 0/2 are already handled separately; check ppid == 0 for early kernel tasks.
    if ppid == 0 && cmdline_empty && state != "Z" {
        return true;
    }

    false
}

/// Extract the process `comm` name from `/proc/[pid]/stat`.
fn extract_comm_from_stat(stat_content: &str) -> Option<&str> {
    let open = stat_content.find('(')?;
    let close = stat_content.rfind(')')?;
    if close > open + 1 {
        stat_content.get(open + 1..close)
    } else {
        None
    }
}

/// Validate that a PID is safe to receive a POSIX signal.
///
/// Strictly blocks:
/// - PID `0` (entire process group)
/// - PID `1` (system init / `systemd`)
/// - PID `2` (`kthreadd`)
/// - Current NEXUS process PID
/// - Out-of-range PIDs (`> i32::MAX`, which would wrap negative in `kill(2)`)
/// - Linux kernel threads (detected via `/proc/[pid]/stat` `PF_KTHREAD` / empty cmdline)
///
/// When `allow_force` is `false`, also guards critical session/system daemons
/// (such as `dbus-daemon`, `polkitd`, `sshd`, `kwin_wayland`, `gnome-shell`).
pub fn validate_pid_for_signal(pid: u32, allow_force: bool) -> NexusResult<()> {
    if pid == 0 {
        return Err(NexusError::policy_blocked(
            "Signaling PID 0 is strictly forbidden",
            "PID 0 targets the entire caller process group.",
        ));
    }
    if pid == 1 {
        return Err(NexusError::policy_blocked(
            "Signaling PID 1 (system init) is strictly forbidden",
            "Terminating init would crash or halt the operating system.",
        ));
    }
    if pid == 2 {
        return Err(NexusError::policy_blocked(
            "Signaling PID 2 (kthreadd) is strictly forbidden",
            "Kernel threads cannot be terminated safely from user space.",
        ));
    }
    if pid > i32::MAX as u32 {
        return Err(NexusError::validation(
            "PID exceeds valid signed 32-bit POSIX PID range",
        ));
    }
    if pid == std::process::id() {
        return Err(NexusError::policy_blocked(
            "Signaling the active NEXUS process is not permitted",
            format!("Refused signal targeting self PID {pid}."),
        ));
    }

    let proc_dir = PathBuf::from(format!("/proc/{pid}"));
    if proc_dir.exists() {
        let stat_content = std::fs::read_to_string(proc_dir.join("stat")).ok();
        let cmdline_bytes = std::fs::read(proc_dir.join("cmdline")).ok();
        let cmdline_empty = cmdline_bytes
            .as_ref()
            .map(|b| b.is_empty())
            .unwrap_or(false);

        if let Some(ref stat) = stat_content {
            if is_kernel_thread_stat(stat, cmdline_empty) {
                return Err(NexusError::policy_blocked(
                    format!("PID {pid} is a Linux kernel thread and cannot be signaled"),
                    "Kernel threads are managed exclusively by the Linux kernel.",
                ));
            }

            if !allow_force {
                if let Some(comm) = extract_comm_from_stat(stat) {
                    let lower = comm.to_ascii_lowercase();
                    if CRITICAL_SESSION_PROCESSES.contains(&lower.as_str()) {
                        return Err(NexusError::policy_blocked(
                            format!(
                                "Process '{comm}' (PID {pid}) is a critical system/session daemon"
                            ),
                            "Explicit force confirmation is required before signaling core desktop or system daemons.",
                        ));
                    }
                }
            }
        }
    }

    Ok(())
}

struct DangerousScriptRules {
    rules: Vec<(&'static str, Regex)>,
}

fn dangerous_script_rules() -> &'static DangerousScriptRules {
    static RULES: OnceLock<DangerousScriptRules> = OnceLock::new();
    RULES.get_or_init(|| {
        let defs: &[(&str, &str)] = &[
            (
                "Destructive recursive root or system directory deletion (`rm`)",
                r"(?i)\brm\s+(?:-[A-Za-z]*[rR][A-Za-z]*\s+|-[A-Za-z]*f[A-Za-z]*\s+|--recursive\s+|--force\s+|--no-preserve-root\s+)*--no-preserve-root\b|(?i)\brm\s+-[A-Za-z]*[rR][A-Za-z]*\s+(?:-[A-Za-z]+\s+)*/(?:(?:etc|boot|usr|bin|sbin|lib|lib64|sys|proc|dev)\b|\*|\s|$|;|\||&)",
            ),
            (
                "Raw block device overwrite via `dd`",
                r"(?i)\bdd\b[^\n]*\bof=/dev/(?:sd|hd|vd|nvme|mmcblk|xvd|loop|mapper/)",
            ),
            (
                "Direct shell redirection to a raw block device",
                r"(?i)>\s*/dev/(?:sd|hd|vd|nvme|mmcblk|xvd)",
            ),
            (
                "Filesystem creation or partition table destruction (`mkfs`/`wipefs`)",
                r"(?i)\b(?:mkfs(?:\.[a-z0-9]+)?|wipefs|sfdisk|gdisk)\b",
            ),
            (
                "Shell fork bomb pattern",
                r":\s*\(\s*\)\s*\{\s*:\s*\|\s*:\s*&\s*\}\s*;\s*:",
            ),
            (
                "Remote download piped directly to a shell interpreter",
                r"(?i)\b(?:curl|wget)\b[^\n|]*\|\s*(?:sudo\s+)?(?:sh|bash|zsh|dash|ksh)\b",
            ),
            (
                "Recursive destructive `chmod` on filesystem root",
                r"(?i)\bchmod\s+-[A-Za-z]*R[A-Za-z]*\s+[0-7]{3,4}\s+/(?:\s|$|;)",
            ),
            (
                "Direct write to `/etc/shadow` or `/etc/sudoers`",
                r"(?i)>\s*/etc/(?:shadow|sudoers)\b",
            ),
        ];

        let rules = defs
            .iter()
            .map(|(reason, pat)| (*reason, Regex::new(pat).expect("valid script rule regex")))
            .collect();

        DangerousScriptRules { rules }
    })
}

/// Validate user-defined automation script content against size limits,
/// NUL-byte injection, and catastrophically destructive command patterns.
pub fn validate_script_content(content: &str) -> NexusResult<()> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err(NexusError::validation(
            "Script content must not be empty",
        ));
    }
    if content.len() > MAX_SCRIPT_BYTES {
        return Err(NexusError::validation(format!(
            "Script content exceeds maximum size of {MAX_SCRIPT_BYTES} bytes"
        )));
    }
    if content.contains('\0') {
        return Err(NexusError::validation(
            "Script content must not contain NUL bytes",
        ));
    }

    for (reason, regex) in &dangerous_script_rules().rules {
        if regex.is_match(content) {
            return Err(NexusError::policy_blocked(
                "Script contains a blocked destructive or unsafe pattern",
                *reason,
            ));
        }
    }

    Ok(())
}

/// Classify an IPv4 address for AI endpoint SSRF protection.
fn validate_endpoint_ipv4(ip: Ipv4Addr, is_https: bool) -> NexusResult<()> {
    let octets = ip.octets();

    // Always allow explicit local loopback (e.g. local Ollama at 127.0.0.1:11434)
    if ip.is_loopback() {
        return Ok(());
    }

    // Block link-local / cloud metadata (169.254.0.0/16 including 169.254.169.254)
    if ip.is_link_local() {
        return Err(NexusError::policy_blocked(
            "Link-local and cloud metadata IP addresses are blocked",
            format!("Rejected endpoint IP: {ip}"),
        ));
    }

    // Block unspecified 0.0.0.0/8
    if octets[0] == 0 {
        return Err(NexusError::policy_blocked(
            "Unspecified IPv4 addresses (0.0.0.0/8) are blocked",
            format!("Rejected endpoint IP: {ip}"),
        ));
    }

    // Block RFC 1918 private networks (10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16)
    if ip.is_private() {
        return Err(NexusError::policy_blocked(
            "Private RFC1918 IP addresses are blocked for AI endpoints",
            format!("Rejected endpoint IP: {ip}"),
        ));
    }

    // Block Carrier-Grade NAT 100.64.0.0/10
    if octets[0] == 100 && (octets[1] & 0xc0) == 64 {
        return Err(NexusError::policy_blocked(
            "Shared address space (100.64.0.0/10) is blocked for AI endpoints",
            format!("Rejected endpoint IP: {ip}"),
        ));
    }

    // Block multicast, broadcast, and reserved ranges (240.0.0.0/4)
    if ip.is_multicast() || ip.is_broadcast() || octets[0] >= 240 {
        return Err(NexusError::policy_blocked(
            "Non-routable or reserved IPv4 address is blocked",
            format!("Rejected endpoint IP: {ip}"),
        ));
    }

    if !is_https {
        return Err(NexusError::policy_blocked(
            "Plaintext HTTP is only permitted for local loopback endpoints (127.0.0.1 / localhost)",
            format!("Use HTTPS for remote endpoint {ip}."),
        ));
    }

    Ok(())
}

/// Returns `true` if a hostname label looks like a decimal, octal, or hexadecimal integer
/// (used to block SSRF IP-obfuscation payloads like `2852039166`, `0xa9fea9fe`, or `0251.0376.0251.0376`).
fn is_numeric_ip_label(label: &str) -> bool {
    if label.is_empty() {
        return false;
    }
    if let Some(hex) = label.strip_prefix("0x").or_else(|| label.strip_prefix("0X")) {
        return !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit());
    }
    label.chars().all(|c| c.is_ascii_digit())
}

/// Validate an optional AI provider endpoint URL against SSRF and protocol downgrade attacks.
///
/// Rules:
/// - Rejects non-HTTP(S) schemes (`file://`, `ftp://`, `gopher://`, `javascript:`, etc.).
/// - Rejects embedded URL credentials (`user:pass@host`).
/// - Rejects cloud metadata IPs (`169.254.169.254`, `169.254.0.0/16`), metadata hostnames
///   (`metadata.google.internal`, `metadata.goog`), RFC 1918 private IPs, link-local /
///   unique-local IPv6, IPv4-mapped IPv6 bypasses (`[::ffff:169.254.169.254]`), and
///   obfuscated numeric/hex IP literals.
/// - Permits `http://127.0.0.1`, `http://localhost`, and `http://[::1]` for local runtimes
///   such as Ollama.
/// - Requires `https://` for all remote cloud providers.
///
/// Returns the normalized endpoint URL on success.
pub fn validate_ai_endpoint(endpoint: &str) -> NexusResult<String> {
    let trimmed = endpoint.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err(NexusError::validation(
            "AI endpoint URL must be between 1 and 2048 characters",
        ));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(NexusError::validation(
            "AI endpoint URL contains disallowed whitespace, backslash, or control characters",
        ));
    }

    let Some((scheme_raw, after_scheme)) = trimmed.split_once("://") else {
        return Err(NexusError::validation(
            "AI endpoint URL must specify an explicit http:// or https:// scheme",
        ));
    };

    let scheme = scheme_raw.to_ascii_lowercase();
    let is_https = match scheme.as_str() {
        "https" => true,
        "http" => false,
        _ => {
            return Err(NexusError::policy_blocked(
                format!("URL scheme '{scheme_raw}' is not permitted for AI endpoints"),
                "Only https:// (or http:// for localhost/127.0.0.1) endpoints are allowed.",
            ));
        }
    };

    let sep_idx = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..sep_idx];
    let suffix = &after_scheme[sep_idx..];

    if authority.is_empty() {
        return Err(NexusError::validation(
            "AI endpoint URL must include a host",
        ));
    }
    if authority.contains('@') {
        return Err(NexusError::policy_blocked(
            "Embedded credentials in AI endpoint URL are not permitted",
            "Store API keys via the secure credential store instead of URL userinfo.",
        ));
    }

    // Parse host and optional port
    if authority.starts_with('[') {
        // Bracketed IPv6 literal
        let Some(close_bracket) = authority.find(']') else {
            return Err(NexusError::validation(
                "Malformed IPv6 host in AI endpoint URL",
            ));
        };
        let ipv6_str = &authority[1..close_bracket];
        let remainder = &authority[close_bracket + 1..];
        if !remainder.is_empty() {
            let Some(port_str) = remainder.strip_prefix(':') else {
                return Err(NexusError::validation(
                    "Invalid authority syntax after IPv6 literal",
                ));
            };
            let port: u16 = port_str
                .parse()
                .map_err(|_| NexusError::validation("Invalid port in AI endpoint URL"))?;
            if port == 0 {
                return Err(NexusError::validation(
                    "Port 0 is not valid for AI endpoint URLs",
                ));
            }
        }

        let ipv6: Ipv6Addr = ipv6_str
            .parse()
            .map_err(|_| NexusError::validation("Invalid IPv6 address in AI endpoint URL"))?;

        if ipv6.is_loopback() {
            // [::1] allowed over http or https
        } else if let Some(mapped_v4) = ipv6.to_ipv4_mapped() {
            validate_endpoint_ipv4(mapped_v4, is_https)?;
        } else if ipv6.to_ipv4().is_some() {
            return Err(NexusError::policy_blocked(
                "Deprecated IPv4-compatible IPv6 addresses are blocked",
                format!("Rejected IPv6 endpoint: {ipv6}"),
            ));
        } else {
            let segs = ipv6.segments();
            let is_link_local = (segs[0] & 0xffc0) == 0xfe80;
            let is_unique_local = (segs[0] & 0xfe00) == 0xfc00;
            let is_nat64 = segs[0] == 0x0064 && segs[1] == 0xff9b;
            let is_doc = segs[0] == 0x2001 && segs[1] == 0x0db8;
            if ipv6.is_unspecified()
                || ipv6.is_multicast()
                || is_link_local
                || is_unique_local
                || is_nat64
                || is_doc
            {
                return Err(NexusError::policy_blocked(
                    "Private, link-local, or non-routable IPv6 endpoint is blocked",
                    format!("Rejected IPv6 endpoint: {ipv6}"),
                ));
            }
            if !is_https {
                return Err(NexusError::policy_blocked(
                    "Plaintext HTTP is only permitted for local loopback endpoints",
                    format!("Use HTTPS for remote IPv6 endpoint [{ipv6}]."),
                ));
            }
        }
    } else {
        // IPv4 or DNS hostname with optional :port
        let (host_raw, port_opt) = match authority.split_once(':') {
            Some((h, p)) => {
                if p.contains(':') {
                    return Err(NexusError::validation(
                        "Invalid host/port syntax (IPv6 literals must be bracketed)",
                    ));
                }
                (h, Some(p))
            }
            None => (authority, None),
        };

        if let Some(port_str) = port_opt {
            let port: u16 = port_str
                .parse()
                .map_err(|_| NexusError::validation("Invalid port in AI endpoint URL"))?;
            if port == 0 {
                return Err(NexusError::validation(
                    "Port 0 is not valid for AI endpoint URLs",
                ));
            }
        }

        let host = host_raw.to_ascii_lowercase();
        if host.is_empty()
            || host.len() > 253
            || host.starts_with('.')
            || host.ends_with('.')
            || host.contains("..")
        {
            return Err(NexusError::validation(
                "Invalid host in AI endpoint URL",
            ));
        }

        if let Ok(ipv4) = host.parse::<Ipv4Addr>() {
            validate_endpoint_ipv4(ipv4, is_https)?;
        } else {
            // Validate DNS hostname labels and block numeric/hex/octal IP obfuscation
            let labels: Vec<&str> = host.split('.').collect();
            for label in &labels {
                if label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-')
                {
                    return Err(NexusError::validation(
                        "AI endpoint hostname contains invalid label syntax",
                    ));
                }
            }

            if labels.iter().all(|l| is_numeric_ip_label(l)) {
                return Err(NexusError::policy_blocked(
                    "Obfuscated numeric or hexadecimal IP hostnames are blocked",
                    format!("Rejected host: '{host}'"),
                ));
            }

            // Block well-known cloud metadata hostnames
            if matches!(
                host.as_str(),
                "metadata" | "metadata.google.internal" | "metadata.goog" | "instance-data"
            ) || host.ends_with(".internal")
            {
                return Err(NexusError::policy_blocked(
                    "Cloud metadata and internal-only hostnames are blocked",
                    format!("Rejected host: '{host}'"),
                ));
            }

            if host == "localhost" {
                // Localhost allowed for http (e.g. Ollama) and https
            } else if !is_https {
                return Err(NexusError::policy_blocked(
                    "Plaintext HTTP is only permitted for local loopback endpoints (localhost / 127.0.0.1)",
                    format!("Use HTTPS for remote AI host '{host}'."),
                ));
            }
        }
    }

    let normalized_suffix = if suffix == "/" { "" } else { suffix };
    Ok(format!("{scheme}://{authority}{normalized_suffix}"))
}
