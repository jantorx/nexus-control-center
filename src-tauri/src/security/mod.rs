//! Security & Policy Gate for Project NEXUS.
//!
//! Wave 1 provides core validation primitives, essential-system blocklists,
//! deterministic plan-hash helpers, and the `SafeCommandSpec` / `CommandRunner`
//! abstraction so Wave 2 parallel domain engineers can build cleanly against it.
//! Wave 2 `security-eng` expands this module with full `SafeCommandRunner`,
//! Polkit `pkexec` streaming execution, path canonicalization, and audit integration.

use std::path::Path;
use sha2::{Digest, Sha256};

use crate::error::{NexusError, NexusResult};

/// Allowlisted system binaries that NEXUS is permitted to invoke via `argv`.
pub const ALLOWED_BINARIES: &[&str] = &[
    "pacman",
    "checkupdates",
    "paccache",
    "paru",
    "yay",
    "apt-get",
    "apt-cache",
    "dpkg",
    "dpkg-query",
    "dnf",
    "rpm",
    "zypper",
    "flatpak",
    "snap",
    "systemctl",
    "journalctl",
    "pkexec",
    "xdg-open",
    "gio",
    "ping",
    "ss",
    "ip",
    "iwgetid",
    "nmcli",
    "nvidia-smi",
    "renice",
];

/// Essential system packages guarded against accidental removal.
pub const ESSENTIAL_PACKAGES: &[&str] = &[
    "base",
    "linux",
    "linux-lts",
    "linux-zen",
    "linux-cachyos",
    "linux-firmware",
    "glibc",
    "systemd",
    "systemd-libs",
    "systemd-sysvcompat",
    "bash",
    "coreutils",
    "filesystem",
    "pacman",
    "apt",
    "dpkg",
    "dnf",
    "rpm",
    "sudo",
    "polkit",
    "dbus",
    "dbus-broker",
    "shadow",
    "util-linux",
    "networkmanager",
    "openssh",
    "ca-certificates",
    "openssl",
];

/// Critical system paths that cleanup operations must never delete.
pub const PROTECTED_PATHS: &[&str] = &[
    "/",
    "/bin",
    "/boot",
    "/dev",
    "/etc",
    "/home",
    "/lib",
    "/lib64",
    "/opt",
    "/proc",
    "/root",
    "/run",
    "/sbin",
    "/srv",
    "/sys",
    "/usr",
    "/var",
    "/var/lib",
    "/var/lib/pacman",
    "/var/lib/dpkg",
    "/var/lib/rpm",
];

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

/// Trait allowing domain services to depend on a testable, safe command runner.
pub trait CommandRunner: Send + Sync {
    fn run(&self, spec: &SafeCommandSpec) -> NexusResult<SafeCommandOutput>;
}

/// Verify that a binary name is present in the NEXUS allowlist.
pub fn validate_allowed_binary(program: &str) -> NexusResult<()> {
    let basename = Path::new(program)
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
    if name.is_empty() || name.len() > 256 || name.starts_with('-') {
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
    if target.is_empty() || target.len() > 253 || target.starts_with('-') {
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

/// Returns `true` if removing the given package could break core OS functionality.
pub fn is_essential_package(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ESSENTIAL_PACKAGES.iter().any(|p| *p == lower)
}

/// Returns `true` if the path is a protected root/system path or the user's home root.
pub fn is_protected_path(path: &Path) -> bool {
    let normalized = path.to_string_lossy();
    let trimmed = normalized.trim_end_matches('/');
    let compare = if trimmed.is_empty() { "/" } else { trimmed };

    if PROTECTED_PATHS.contains(&compare) {
        return true;
    }

    if let Some(home) = dirs::home_dir() {
        if path == home {
            return true;
        }
    }

    false
}

/// Compute a deterministic SHA-256 hex digest for a two-phase action plan.
pub fn compute_plan_hash(parts: &[String]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update(b"\x1f");
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

/// Redact obvious credentials or bearer tokens before writing to audit logs or AI context.
pub fn redact_sensitive(input: &str) -> String {
    let mut result = input.to_string();
    for marker in ["Bearer ", "sk-", "API_KEY=", "TOKEN=", "PASSWORD="] {
        if let Some(idx) = result.find(marker) {
            let prefix_end = idx + marker.len();
            let rest = &result[prefix_end..];
            let token_len = rest
                .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ';' | ','))
                .unwrap_or(rest.len());
            if token_len > 0 {
                result.replace_range(prefix_end..prefix_end + token_len, "[REDACTED]");
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_flag_and_shell_injection_in_package_names() {
        assert!(validate_package_name("firefox").is_ok());
        assert!(validate_package_name("org.mozilla.firefox").is_ok());
        assert!(validate_package_name("g++").is_ok());
        assert!(validate_package_name("-rf").is_err());
        assert!(validate_package_name("vim; rm -rf /").is_err());
        assert!(validate_package_name("pkg$(id)").is_err());
    }

    #[test]
    fn enforces_binary_allowlist_and_preview() {
        assert!(SafeCommandSpec::new("sh", vec!["-c".into(), "id".into()], false).is_err());
        let spec = SafeCommandSpec::new("pacman", vec!["-Qu".into()], false)
            .expect("pacman allowlisted");
        assert_eq!(spec.preview_argv(), vec!["pacman", "-Qu"]);

        let elevated = SafeCommandSpec::new(
            "systemctl",
            vec!["restart".into(), "docker.service".into()],
            true,
        )
        .expect("systemctl allowlisted");
        assert_eq!(
            elevated.preview_argv(),
            vec!["pkexec", "systemctl", "restart", "docker.service"]
        );
    }

    #[test]
    fn protects_essential_packages_and_paths() {
        assert!(is_essential_package("systemd"));
        assert!(is_essential_package("LINUX"));
        assert!(!is_essential_package("firefox"));
        assert!(is_protected_path(Path::new("/")));
        assert!(is_protected_path(Path::new("/etc")));
        assert!(!is_protected_path(Path::new("/tmp/nexus-test-cache")));
    }

    #[test]
    fn redacts_tokens_cleanly() {
        let line = "Authorization: Bearer super_secret_token_12345 failed";
        assert_eq!(
            redact_sensitive(line),
            "Authorization: Bearer [REDACTED] failed"
        );
    }

    #[test]
    fn plan_hash_is_deterministic() {
        let a = compute_plan_hash(&["uninstall".into(), "pacman".into(), "vlc".into()]);
        let b = compute_plan_hash(&["uninstall".into(), "pacman".into(), "vlc".into()]);
        let c = compute_plan_hash(&["uninstall".into(), "flatpak".into(), "vlc".into()]);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.len(), 64);
    }
}
