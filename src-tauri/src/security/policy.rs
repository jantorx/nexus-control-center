//! Security policy constants, essential system guardrails, plan hashing, and secret redaction.

use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use sha2::{Digest, Sha256};

use crate::error::{NexusError, NexusResult};

/// Allowlisted system binaries that NEXUS is permitted to invoke via explicit `argv`.
///
/// Shells (`sh`, `bash`, `zsh`), raw disk/file destroyers (`rm`, `dd`, `mkfs`),
/// and arbitrary network fetchers (`curl`, `wget`) are intentionally excluded.
pub const ALLOWED_BINARIES: &[&str] = &[
    // Package managers & repository helpers
    "pacman",
    "checkupdates",
    "paccache",
    "paru",
    "yay",
    "apt",
    "apt-get",
    "apt-cache",
    "dpkg",
    "dpkg-query",
    "dnf",
    "rpm",
    "zypper",
    "flatpak",
    "snap",
    // systemd & Polkit elevation
    "systemctl",
    "journalctl",
    "pkexec",
    // Desktop opening & Secret Service keyring
    "xdg-open",
    "gio",
    "secret-tool",
    // Network inspection & bounded diagnostics
    "ping",
    "ss",
    "ip",
    "iwgetid",
    "nmcli",
    // Hardware, filesystem, process priority & lookup utilities
    "nvidia-smi",
    "lspci",
    "renice",
    "which",
    "getent",
    "df",
    "findmnt",
];

/// Trusted system binary directories searched when resolving allowlisted commands.
/// Prevents `PATH` hijacking or spoofing via `/tmp` or user-writable folders.
pub const TRUSTED_BIN_DIRS: &[&str] = &[
    "/usr/bin",
    "/bin",
    "/usr/sbin",
    "/sbin",
    "/usr/local/bin",
    "/usr/local/sbin",
    "/snap/bin",
];

/// Environment variables stripped from every child process spawned by NEXUS.
pub const DANGEROUS_ENV_VARS: &[&str] = &[
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "LD_AUDIT",
    "LD_DEBUG",
    "LD_ORIGIN_PATH",
    "LD_DYNAMIC_WEAK",
    "BASH_ENV",
    "ENV",
    "CDPATH",
    "GLOBIGNORE",
    "IFS",
    "SHELLOPTS",
    "BASHOPTS",
    "PYTHONPATH",
    "PYTHONSTARTUP",
    "PERL5OPT",
    "PERL5LIB",
    "RUBYOPT",
    "NODE_OPTIONS",
    "GCONV_PATH",
];

/// Essential system packages guarded against accidental removal across
/// Arch/CachyOS, Ubuntu/Debian, Fedora/RHEL, and openSUSE distributions.
pub const ESSENTIAL_PACKAGES: &[&str] = &[
    // Arch Linux / CachyOS core
    "base",
    "linux",
    "linux-lts",
    "linux-zen",
    "linux-hardened",
    "linux-cachyos",
    "linux-cachyos-lts",
    "linux-cachyos-bore",
    "linux-cachyos-eevdf",
    "linux-firmware",
    "glibc",
    "filesystem",
    "pacman",
    "pacman-mirrorlist",
    "mkinitcpio",
    "dracut",
    "grub",
    "efibootmgr",
    "limine",
    "archlinux-keyring",
    "cachyos-keyring",
    // Ubuntu / Debian core
    "ubuntu-minimal",
    "ubuntu-standard",
    "debianutils",
    "base-files",
    "base-passwd",
    "init",
    "init-system-helpers",
    "libc6",
    "libc-bin",
    "apt",
    "dpkg",
    "systemd-sysv",
    "login",
    "mount",
    "findutils",
    "linux-image-generic",
    "linux-generic",
    "grub-pc",
    "grub-efi-amd64",
    "shim-signed",
    // Fedora / RHEL / openSUSE core
    "dnf",
    "dnf5",
    "rpm",
    "glibc-common",
    "kernel",
    "kernel-core",
    "kernel-modules",
    "kernel-default",
    "selinux-policy",
    "selinux-policy-targeted",
    "basesystem",
    "setup",
    "zypper",
    "grub2-common",
    "grub2-efi-x64",
    // Shared core plumbing, init, privilege & security
    "systemd",
    "systemd-libs",
    "systemd-sysvcompat",
    "bash",
    "coreutils",
    "sudo",
    "polkit",
    "polkitd",
    "dbus",
    "dbus-broker",
    "dbus-daemon",
    "shadow",
    "shadow-utils",
    "util-linux",
    "networkmanager",
    "openssh",
    "openssh-client",
    "openssh-server",
    "ca-certificates",
    "openssl",
    "gnupg",
    "gnupg2",
    "pam",
    "linux-pam",
    "kmod",
    "udev",
    "eudev",
    "xorg-server",
    "wayland",
    "mesa",
];

/// Prefix patterns for dynamically versioned kernel and bootloader packages
/// that must also be protected from removal.
const ESSENTIAL_PACKAGE_PREFIXES: &[&str] = &[
    "linux-image-",
    "linux-cachyos",
    "linux-lts",
    "linux-zen",
    "linux-hardened",
    "linux-rt",
    "linux-generic",
    "linux-firmware",
    "kernel-core",
    "kernel-modules",
    "grub-efi",
    "grub2-",
];

/// Critical system paths that cleanup and file operations must never delete.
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

/// System directories whose entire subtree is protected from deletion or mutation.
/// Note that container parents like `/`, `/home`, `/var`, and `/var/lib` are
/// protected as exact targets only, because legitimate caches live under
/// `/var/cache/...` and `$HOME/.cache/...`.
const PROTECTED_SUBTREE_ROOTS: &[&str] = &[
    "/bin",
    "/boot",
    "/dev",
    "/etc",
    "/lib",
    "/lib64",
    "/proc",
    "/root",
    "/sbin",
    "/sys",
    "/usr",
    "/var/lib/pacman",
    "/var/lib/dpkg",
    "/var/lib/rpm",
];

/// Allowed installer file extensions (lowercased, multi-part extensions listed first).
pub const ALLOWED_INSTALLER_EXTENSIONS: &[&str] = &[
    ".pkg.tar.zst",
    ".pkg.tar.xz",
    ".pkg.tar.gz",
    ".appimage",
    ".flatpakref",
    ".flatpak",
    ".deb",
    ".rpm",
];

/// Returns `true` if removing the given package could break core OS functionality.
///
/// Handles case-insensitivity, Debian multi-arch suffixes (e.g. `libc6:amd64`),
/// and versioned kernel/bootloader package families across Arch/CachyOS, Debian/Ubuntu,
/// and Fedora/RHEL.
pub fn is_essential_package(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }

    let lower = trimmed.to_ascii_lowercase();
    // Strip Debian multi-arch qualifier like `libc6:amd64` if present.
    let base = lower.split(':').next().unwrap_or(lower.as_str());

    if ESSENTIAL_PACKAGES.contains(&base) {
        return true;
    }

    ESSENTIAL_PACKAGE_PREFIXES
        .iter()
        .any(|prefix| base.starts_with(prefix))
}

/// Lexically normalize `.` segments and trailing slashes without hitting the filesystem.
fn normalize_lexical(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            other => normalized.push(other.as_os_str()),
        }
    }
    if normalized.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        normalized
    }
}

/// Returns `true` if the path is a protected root/system path, lies inside a
/// protected system subtree (such as `/etc`, `/usr`, `/boot`, `/var/lib/pacman`),
/// or is the user's home root directory.
pub fn is_protected_path(path: &Path) -> bool {
    let normalized_path = normalize_lexical(path);
    let as_str = normalized_path.to_string_lossy();
    let trimmed = as_str.trim_end_matches('/');
    let compare = if trimmed.is_empty() { "/" } else { trimmed };

    if PROTECTED_PATHS.contains(&compare) {
        return true;
    }

    for root in PROTECTED_SUBTREE_ROOTS {
        if normalized_path.starts_with(Path::new(root)) {
            return true;
        }
    }

    if let Some(home) = dirs::home_dir() {
        let norm_home = normalize_lexical(&home);
        if normalized_path == norm_home {
            return true;
        }
    }

    false
}

/// Returns `true` if an environment variable name is likely to hold a secret or credential.
pub fn is_sensitive_env_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    [
        "TOKEN",
        "SECRET",
        "KEY",
        "PASS",
        "AUTH",
        "CREDENTIAL",
        "PRIVATE",
        "COOKIE",
        "SESSION",
    ]
    .iter()
    .any(|needle| upper.contains(needle))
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

/// Verify two plan hashes using constant-time byte comparison.
pub fn verify_plan_hash(expected: &str, actual: &str) -> NexusResult<()> {
    let a = expected.as_bytes();
    let b = actual.as_bytes();
    if a.len() != b.len() || a.is_empty() {
        return Err(NexusError::conflict(
            "Action plan hash mismatch; please re-preview the operation before executing",
        ));
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    if diff == 0 {
        Ok(())
    } else {
        Err(NexusError::conflict(
            "Action plan hash mismatch; please re-preview the operation before executing",
        ))
    }
}

struct RedactionPatterns {
    url_creds: Regex,
    env_assign: Regex,
    api_headers: Regex,
    auth_scheme: Regex,
    sk_key: Regex,
    google_key: Regex,
    github_token: Regex,
}

fn redaction_patterns() -> &'static RedactionPatterns {
    static PATTERNS: OnceLock<RedactionPatterns> = OnceLock::new();
    PATTERNS.get_or_init(|| RedactionPatterns {
        url_creds: Regex::new(r"(?i)(https?://)([^/\s@]+:[^/\s@]+)@")
            .expect("valid url_creds regex"),
        env_assign: Regex::new(
            r#"(?i)\b([A-Z0-9_]*(?:API_KEY|AUTH_TOKEN|ACCESS_TOKEN|REFRESH_TOKEN|TOKEN|SECRET|PASSWORD|PASSWD)\s*=\s*)(?:"[^"]*"|'[^']*'|[^\s"';,]+)"#,
        )
        .expect("valid env_assign regex"),
        api_headers: Regex::new(
            r#"(?i)\b((?:x-api-key|anthropic-api-key|api-key|x-auth-token)\s*[:=]\s*)(?:"[^"]*"|'[^']*'|[^\s"';,]+)"#,
        )
        .expect("valid api_headers regex"),
        auth_scheme: Regex::new(r#"(?i)\b((?:Bearer|Basic)\s+)([^\s"';,]+)"#)
            .expect("valid auth_scheme regex"),
        sk_key: Regex::new(r"\bsk-[A-Za-z0-9_-]{4,}").expect("valid sk_key regex"),
        google_key: Regex::new(r"\bAIza[0-9A-Za-z_-]{8,}").expect("valid google_key regex"),
        github_token: Regex::new(r"\b(?:gh[pousr]_[A-Za-z0-9]{10,}|github_pat_[A-Za-z0-9_]{10,})")
            .expect("valid github_token regex"),
    })
}

/// Redact credentials, API keys, bearer tokens, and secret assignments before
/// writing to audit logs, error details, or optional AI diagnostic context.
pub fn redact_sensitive(input: &str) -> String {
    let p = redaction_patterns();
    let s = p.url_creds.replace_all(input, "${1}[REDACTED]@");
    let s = p.env_assign.replace_all(&s, "${1}[REDACTED]");
    let s = p.api_headers.replace_all(&s, "${1}[REDACTED]");
    let s = p.auth_scheme.replace_all(&s, "${1}[REDACTED]");
    let s = p.sk_key.replace_all(&s, "sk-[REDACTED]");
    let s = p.google_key.replace_all(&s, "AIza[REDACTED]");
    let s = p.github_token.replace_all(&s, "[REDACTED]");
    s.into_owned()
}
