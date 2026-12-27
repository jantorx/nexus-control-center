# Security Policy — Project NEXUS

**Project NEXUS — Linux Control Center** (`io.github.nexuslinux.nexus`) manages sensitive host inspection, local storage cleanup, process signaling, `systemd` units, and multi-distribution package transactions. Security, least privilege, and operational transparency are treated as first-class architectural invariants.

---

## 1. Supported Versions

| Version | Supported | Notes |
| --- | --- | --- |
| `0.1.x` | Yes | Active development and security fixes |
| `< 0.1.0` | No | Pre-release prototypes |

---

## 2. Threat Model & Trust Boundaries

NEXUS is structured around strict privilege and data-flow boundaries:

```text
[ React/TypeScript WebView (Untrusted Renderer) ]
        │  Strict CSP + Tauri 2 ACL (`core:default` only; no shell/fs plugin)
        ▼
[ Typed #[tauri::command] IPC Surface ]
        │  Input, path, PID, script & SSRF validators (`crate::security`)
        ▼
[ Rust Backend Domain Services (Unprivileged User Process) ]
        │  Native `/proc` & `/sys` reads · Serialized `package_op_lock`
        │  Two-phase SHA-256 `planHash` confirmation gate
        ▼
[ SystemCommandRunner (Allowlisted `argv`-only execution) ]
        │  Trusted binary dir resolution · Env scrubbing · 4 MiB stream cap · Timeouts
        ▼
[ Linux Polkit (`pkexec`) Boundary ]  ◄── Native OS auth dialog (KDE/GNOME/Wayland/X11)
        │
        ▼
[ Targeted System Administrative Helper (Brief, Least-Privilege Scope) ]
```

### Threats Explicitly Addressed

| Threat Vector | Mitigation in NEXUS |
| --- | --- |
| **WebView XSS / renderer compromise** | Strict Content Security Policy (`default-src 'self'`), `tauri-plugin-shell` omitted, `capabilities/default.json` grants only `core:default` (no arbitrary filesystem or shell execute permissions). |
| **OS command injection** | Zero shell interpolation across the entire backend. `SystemCommandRunner` invokes allowlisted binaries strictly via `std::process::Command` explicit `argv` vectors — never `sh -c`. |
| **Argument / flag injection** | Package names, systemd unit names, search queries, host targets, and installer filenames reject leading `-`, control characters, NUL bytes, and shell metacharacters. Positional arguments are separated with `--`. |
| **PATH hijacking & binary spoofing** | `validate_allowed_binary` and `resolve_binary_path` reject relative paths, `..` traversal, and untrusted directories (e.g. `/tmp/pacman`). Binaries are resolved strictly from trusted system directories (`/usr/bin`, `/bin`, `/usr/sbin`, `/sbin`, `/usr/local/bin`, `/usr/local/sbin`, `/snap/bin`). |
| **Path traversal & symlink escape** | `validate_safe_path` and `validate_installer_path` reject raw `..` components, resolve all symlinks via `std::fs::canonicalize`, enforce containment within explicit allowed roots, and block `PROTECTED_PATHS` and protected system subtrees (`/etc`, `/usr`, `/boot`, `/var/lib/pacman`, etc.). |
| **Accidental OS destruction** | Multi-distro `ESSENTIAL_PACKAGES` blocklist protects core kernels, init, libc, bootloaders, and package managers across Arch/CachyOS, Ubuntu/Debian, and Fedora/RHEL/openSUSE. PID guards block PID 0, 1, 2, self PID, signed-int overflow PIDs, and Linux kernel threads. |
| **Two-phase action tampering / TOCTOU** | Destructive and privileged operations require a `plan_*` → user confirmation → `execute_*` handshake verified via deterministic constant-time SHA-256 `planHash` comparison and serialized under `AppState::package_op_lock`. |
| **SSRF via optional AI endpoints** | `validate_ai_endpoint` rejects `file://`, `ftp://`, `gopher://`, embedded URL credentials, cloud metadata IPs (`169.254.169.254`, `169.254.0.0/16`, `metadata.google.internal`), RFC 1918 private IPs, link-local/ULA IPv6, IPv4-mapped IPv6 bypasses, obfuscated decimal/hex IP literals, and remote plaintext `http://`. |
| **Credential & token leakage** | API keys are never persisted in `AppSettings` JSON or SQLite. `redact_sensitive` automatically scrubs `Bearer`, `Basic`, `sk-*`, `AIza*`, `ghp_*`, `x-api-key`, `*_TOKEN=`, `*_PASSWORD=`, and URL credentials from audit logs, errors, and AI context. |
| **Memory exhaustion / hung subprocesses** | `SystemCommandRunner` bounds stdout/stderr capture to `4 MiB` per stream while draining pipes concurrently to prevent deadlocks, and enforces explicit timeouts with forced child termination and zombie reaping. |

---

## 3. Least-Privilege Design

1. **Unprivileged Desktop Application:** `nexus-control-center` runs strictly as the signed-in desktop user. Running the WebView or GTK/WebKitGTK stack as `root` is explicitly unsupported and discouraged.
2. **Native Kernel Telemetry First:** CPU, memory, swap, thermal sensors, battery, disk I/O, mounted partitions, processes, and network interface counters are read directly from `/proc` and `/sys` in Rust without spawning privileged helpers.
3. **Minimal Tauri 2 Capabilities (`src-tauri/capabilities/default.json`):** Only `core:default` is granted to the `main` window. No unrestricted filesystem scopes and no shell execution plugins are exposed to the frontend.
4. **Scoped Process & Path Guardrails:**
   - `validate_pid_for_signal` unconditionally blocks PID `0` (process group), PID `1` (`init`/`systemd`), PID `2` (`kthreadd`), the active NEXUS PID, PIDs exceeding `i32::MAX` (preventing negative wraparound in `kill(2)`), and kernel threads identified via `/proc/[pid]/stat` (`PF_KTHREAD`) and empty `/proc/[pid]/cmdline`.
   - `is_protected_path` protects root containers (`/`, `/home`, `/var`, `/var/lib`, `$HOME`) and entire critical subtrees (`/bin`, `/boot`, `/dev`, `/etc`, `/lib`, `/lib64`, `/proc`, `/root`, `/sbin`, `/sys`, `/usr`, `/var/lib/pacman`, `/var/lib/dpkg`, `/var/lib/rpm`).

---

## 4. Polkit Elevation Model

NEXUS **never** prompts for, intercepts, stores, or caches `sudo` or `root` passwords inside the application UI.

- When an operation genuinely requires elevated privileges (such as system package installation/removal, `systemd` system-scope unit control, or `/var/cache` pruning):
  1. NEXUS generates an explicit execution plan displaying the exact `argv` preview (`pkexec <binary> <args...>`) and computes a deterministic SHA-256 `planHash`.
  2. The user explicitly reviews and confirms the operation in the UI confirmation modal.
  3. `SystemCommandRunner` invokes `/usr/bin/pkexec` with the resolved trusted binary path and explicit `argv`.
  4. The host desktop environment's native Polkit authentication agent (KDE, GNOME, Hyprland/Sway, Cinnamon, XFCE) handles authentication out-of-band.
  5. Polkit dismissal (`exit 126`) and authorization denial (`exit 127`) are mapped cleanly to `CANCELLED` and `PERMISSION_DENIED` without silent retries.
- **Polkit Policy File:** [`packaging/polkit/io.github.nexuslinux.nexus.policy`](packaging/polkit/io.github.nexuslinux.nexus.policy) defines least-privilege action IDs (`io.github.nexuslinux.nexus.*`) with `<allow_any>no</allow_any>`, `<allow_inactive>no</allow_inactive>`, and explicit administrator authentication (`auth_admin` / `auth_admin_keep`), deliberately omitting `allow_gui=true`.

---

## 5. Zero-Shell-Interpolation Guarantee

All external OS commands executed by NEXUS flow through `src-tauri/src/security/runner.rs` (`SystemCommandRunner`):

- **Allowlist Enforcement (`ALLOWED_BINARIES`):** Only vetted Linux administration and inspection binaries (`pacman`, `checkupdates`, `paccache`, `paru`, `yay`, `apt`, `apt-get`, `apt-cache`, `dpkg`, `dpkg-query`, `dnf`, `rpm`, `zypper`, `flatpak`, `snap`, `systemctl`, `journalctl`, `pkexec`, `xdg-open`, `gio`, `ping`, `ss`, `ip`, `iwgetid`, `nmcli`, `nvidia-smi`, `lspci`, `renice`, `secret-tool`, `which`, `getent`, `df`, `findmnt`) may be invoked. Shells (`sh`, `bash`, `zsh`), destructive utilities (`rm`, `dd`, `chmod`), and downloaders (`curl`, `wget`) are excluded.
- **Explicit `argv` Execution:** Arguments are passed directly to `execve(2)` via `std::process::Command::args`, eliminating shell word splitting, globbing, command substitution (`$(...)`, `` `...` ``), and pipeline injection.
- **Environment Hardening:** Every child process strips dangerous loader and interpreter injection variables (`LD_PRELOAD`, `LD_LIBRARY_PATH`, `LD_AUDIT`, `LD_DEBUG`, `BASH_ENV`, `ENV`, `IFS`, `CDPATH`, `SHELLOPTS`, `BASHOPTS`, `PYTHONPATH`, `PERL5OPT`, `RUBYOPT`, `NODE_OPTIONS`, `GCONV_PATH`), sets `LC_ALL=C` and `LANG=C` for deterministic parsing, and closes `stdin` (`Stdio::null()`).
- **Integrated Terminal & Automation Isolation:**
  - The integrated PTY terminal (`portable-pty`) runs strictly as the unprivileged user's interactive login shell and never auto-executes commands without user input.
  - User-authored automation scripts are never executed unless explicitly triggered or explicitly enabled by the user, and are validated by `validate_script_content` to block catastrophically destructive patterns (`rm -rf /`, raw block-device `dd`, `mkfs`, fork bombs, `curl | bash`).

---

## 6. Credential Storage & Local-First Privacy

- **Zero Telemetry by Default:** NEXUS makes zero analytics, crash-reporting, or external network requests unless the user explicitly invokes an online feature (such as repository updates or an explicitly configured AI provider).
- **Optional AI Assistant:** Disabled out of the box (`provider: "disabled"`). Suggested commands returned by any AI model are rendered as read-only / copyable code blocks and are **never** automatically executed.
- **Secure API Key Storage:**
  - Primary storage uses the desktop Freedesktop Secret Service (`secret-tool` backed by GNOME Keyring, KDE KWallet, or KeePassXC).
  - Where Secret Service is unavailable (e.g., minimal window managers), credentials fall back to a dedicated local file (`~/.local/share/nexus/.credentials.json`) created with strict owner-only POSIX `0600` permissions.
  - API keys are never written to `AppSettings` JSON, SQLite tables, audit logs, or frontend console output.
- **Automated Redaction:** `crate::security::redact_sensitive` and `is_sensitive_env_key` sanitize secrets before any text enters SQLite `audit_log`, diagnostic errors, or opt-in AI context summaries.

---

## 7. Wave 3 Cross-Codebase Security Audit Results

**Scope:** `src-tauri/src/{core,system,software,commands,security,lib,state}.rs`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `src-tauri/Cargo.toml`, `package.json`, and `src/`.

### Verified Clean Controls (Pass)
- **Zero shell interpolation:** No `sh -c` / `bash -c` invocations across backend domain modules; all package, service, and network commands pass explicit `argv` with `--` option separators (`packages.rs`, `uninstall.rs`, `installers.rs`, `services.rs`, `network.rs`).
- **Tauri 2 isolation:** `capabilities/default.json` grants strictly `core:default` to `main`; `tauri-plugin-shell` and `fs` plugins are absent; CSP restricts `default-src 'self'` and `connect-src 'self' ipc: http://ipc.localhost`.
- **Two-phase mutation gates & locking:** All mutating `software/` execution paths (`execute_software_uninstall`, `execute_package_operation`, `execute_installer_action`, `execute_cleanup`) acquire `state.package_op_lock` and consume verified `planHash` entries; essential packages are blocked from removal; user data deletion is strictly opt-in and confined to `$HOME` non-protected subpaths.
- **PID & cleanup symlink safety:** `system/processes.rs` blocks PID `<= 0`, `1`, `2`, self, and kernel threads; `core/automation.rs` and `software/cleanup.rs` use `symlink_metadata` and reject symlink traversal.
- **Frontend XSS & secret hygiene:** Zero `dangerouslySetInnerHTML`, `innerHTML`, `outerHTML`, `eval`, `new Function`, `document.write`, or browser-storage secrets in `src/`.
- **Database, credential & TLS hygiene:** `reqwest` uses `rustls-tls` with `redirect::Policy::none()`; SQLite directory/DB enforce `0700`/`0600`; `.credentials.json` fallback enforces `0600`; `Cargo.toml` and `package.json` keep minimal dependencies.

### Findings & Resolution Status
| ID | Severity | Status | Location | Finding & Verified Resolution |
| --- | --- | --- | --- | --- |
| SEC-01 | MEDIUM | **Resolved** | `src-tauri/src/core/ai.rs:56-59` | Replaced weaker local SSRF check by delegating directly to `crate::security::validate_ai_endpoint`. |
| SEC-02 | MEDIUM | **Resolved** | `src-tauri/src/software/installers.rs:810-885` | `IntegrateAppImage` verifies `~/Applications` canonical parent, rejects pre-existing symlinks at both `dest` and `desktop_path`, sanitizes `Name=`/`X-AppImage-Version=`, guards empty `slug`, and escapes `Exec=`. |
| SEC-03 | MEDIUM | **Resolved** | `src-tauri/src/core/{automation,ai,mod}.rs`, `src-tauri/src/system/mod.rs`, `src-tauri/src/software/mod.rs` | Consolidated command runners onto `crate::security::{SystemCommandRunner, run_command_streaming, resolve_binary_path}` with full `DANGEROUS_ENV_VARS` scrubbing, trusted binary dir resolution, and deadlock-free concurrent pipe draining. |
| SEC-04 | LOW | **Resolved** | `src-tauri/src/software/{packages,uninstall}.rs` | Switched plan-hash verification to constant-time `crate::security::verify_plan_hash` and delegated `validate_search_query` to `crate::security::validate_search_query`. |
| SEC-05 | LOW | **Resolved** | `src-tauri/src/software/library.rs:1897` | `launch_software` filters `.desktop` `env_vars` against `crate::security::DANGEROUS_ENV_VARS`. |
| SEC-06 | LOW | **Resolved** | `src/features/software/SoftwareLibraryView.tsx:1070-1084` | Homepage anchor rendering restricted to `/^https?:\/\//i` URLs; non-HTTP(S) values render as plain text. |
| SEC-07 | LOW | **Resolved** | `src-tauri/src/software/mod.rs:388-405` | `record_audit_best_effort` delegates to `crate::core::audit::record_audit_entry`. |
| SEC-08 | INFO | Accepted | `src-tauri/tauri.conf.json:27` | CSP includes `style-src 'self' 'unsafe-inline'` (expected for React/Tailwind inline style attributes); script/connect policies remain strict. |

---

## 8. Reporting a Vulnerability

**Please do NOT report security vulnerabilities via public GitHub issues, pull requests, or discussions.**

If you discover a security vulnerability in Project NEXUS — especially privilege escalation, Polkit policy bypass, command or flag injection, path traversal/symlink escape, IPC capability bypass, or credential exposure — please report it privately:

1. **Preferred Channel:** Use **GitHub Security Advisories (Private Vulnerability Reporting)** on the `nexuslinux/nexus` repository (`Security` tab → `Report a vulnerability`).
2. **What to Include:**
   - Affected NEXUS version / commit hash, Linux distribution, desktop environment, and Polkit version.
   - Clear step-by-step reproduction instructions or minimal proof-of-concept.
   - Impact assessment (e.g., local privilege escalation, arbitrary file deletion, SSRF, secret disclosure).
   - Any suggested remediation or patch if available.

### Response & Coordinated Disclosure Timeline

- **Acknowledgment:** Within **48 hours** of report receipt.
- **Initial Triage & Severity Assessment:** Within **7 calendar days**.
- **Remediation & Release:** Critical/High issues are prioritized for immediate patch development, regression security unit tests, and coordinated advisory publication.
- **Disclosure:** We follow responsible coordinated disclosure (typically up to 90 days or earlier upon patch release) and credit reporters in release advisories unless anonymity is requested.
