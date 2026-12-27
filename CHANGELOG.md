# Changelog

All notable changes to **Project NEXUS** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-27

### Added
- **Architecture, Research & Design System**: `ARCHITECTURE.md`, `TECHNICAL_DECISIONS.md` (ADRs 001–010), `COMPETITIVE_ANALYSIS.md` (naming conflict analysis establishing `NEXUS — Linux Control Center`, `io.github.nexuslinux.nexus`, and `nexus-control-center` binary slug), `DESIGN_SYSTEM.md` (WCAG-verified Dark/Light themes + 6 calibrated accents), `ROADMAP.md`, `TODO.md`, and `PROJECT_STATUS.md`.
- **Open-Source Governance & Branding**: MIT `LICENSE`, `CODE_OF_CONDUCT.md` (Contributor Covenant v2.1), `CONTRIBUTING.md`, GitHub issue/PR templates, original vector branding (`assets/branding/nexus-icon.svg`, `assets/branding/nexus-wordmark.svg`), and `scripts/generate_icons.py` (`rsvg-convert` + Pillow fallback).
- **Security Layer (`src-tauri/src/security/`)**: `SystemCommandRunner` (33 allowlisted binaries, `argv`-only execution, `DANGEROUS_ENV_VARS` scrubbing, 4 MiB output cap, timeouts, `pkexec` elevation, streaming), multi-distro `ESSENTIAL_PACKAGES` & protected-path blocklists, strict input/path/installer/PID/script/SSRF validators, constant-time `verify_plan_hash`, secret redaction, `SECURITY.md`, and validated Polkit policy (`packaging/polkit/io.github.nexuslinux.nexus.policy`).
- **Core Backend (`src-tauri/src/core/`)**: SQLite WAL persistence with idempotent migrations, validated `AppSettings`, redacted append-only audit log, adaptive Tokio monitoring scheduler (`Active`/`Background`/`Paused`), native `portable-pty` terminal sessions, SQLite-backed Automation Center, and optional disabled-by-default AI Assistant (Ollama, OpenAI-compatible, Anthropic, Gemini with `secret-tool` / `0600` credential storage).
- **Linux Systems Backend (`src-tauri/src/system/`)**: Host metadata reader, live delta `/proc` & `/sys` telemetry (CPU, RAM/Swap, GPU DRM/`nvidia-smi`, disk I/O & mounts, hwmon, battery), pure-Rust Process Manager with PID 0/1/2/self/kthread guards, `systemd` Service Manager & `journalctl` viewer, and Network Center with bounded `ping`/`getent` diagnostics.
- **Software, Packages & Storage Backend (`src-tauri/src/software/`)**: Unified deduplicated Software Library (`.desktop`, Pacman/AUR, APT/DPKG, DNF/RPM, Zypper, Flatpak, Snap, AppImage), Downloaded Installers triage & AppImage integration, multi-distro Package Center with `package_op_lock` & `nexus://pkg-progress`, two-phase Safe Uninstaller, non-double-counted 5-tier Storage Accounting, and Safe Cleanup scanner using `paccache -dk2` dry-run estimates.
- **Studio-Grade Desktop Frontend (`src/`)**: 12 lazy-loaded views, Dark/Light themes, 6 configurable accents, `tabular-nums` typography, virtualized tables (`@tanstack/react-virtual`), `Ctrl+K` Command Palette, `ConfirmPlanModal` exact `argv` preview, visibility-aware monitoring hook, and `xterm.js` multi-tab terminal.
- **Verification, Profiling & Visual QA**: 94 Rust tests (89 unit + 5 integration/contract tests confirming 0 `camelCase` drift), 18 Vitest frontend tests (8 suites), `scripts/profile_nexus.py`, `PERFORMANCE_REPORT.md` (`15.86 MB` stripped binary, `0.333%` 1-core CPU & `0 KiB` RSS drift over 30s 1 Hz polling), and headless Firefox screenshots in `docs/screenshots/`.
- **CI & Linux Packaging**: `.github/workflows/ci.yml` (Ubuntu 24.04 + Fedora 41 + Arch container checks), `.github/workflows/release.yml` (`.deb`, `.rpm`, `.AppImage`, `SHA256SUMS`), validated `.desktop` & AppStream metainfo XML, Arch `PKGBUILD` + `.SRCINFO`, documented experimental Flatpak manifest, and locally verified `.deb` (`NEXUS_0.1.0_amd64.deb`, `6.68 MiB`) and `.rpm` (`NEXUS-0.1.0-1.x86_64.rpm`, `6.68 MiB`) bundles (with `tauri.conf.json` `bundle.category` corrected from invalid `"System"` to `"Utility"`).

### Security
- Resolved all 7 findings (`SEC-01` through `SEC-07`) from the cross-codebase security audit: unified SSRF validation, AppImage integration symlink/desktop-escaping guards, consolidated `SystemCommandRunner` env hygiene, reused validators/plan-hash helpers, `.desktop` `DANGEROUS_ENV_VARS` filtering, `https?://` link guard in `SoftwareLibraryView`, and unified redacted audit logging.
- Closed all BLOCKER and MAJOR code-review defects: fail-closed `execute_package_operation` plan verification, scoped user-file deletion guards with pre-unlink `symlink_metadata`, flag/preview plan-hash binding, explicit `gio trash` handling, `zypper` orphan removal, and `spawn_blocking` offloading.

### Known Limitations
- Live WebKitGTK GUI process-tree RAM (`< 120 MB` target) and GUI cold startup remain unverified inside the headless build sandbox (`DISPLAY`/`XDG_RUNTIME_DIR` unset); re-verify with `scripts/profile_nexus.py --desktop-probe-secs 20 --skip-rust-bench` on a live Wayland/X11 desktop.
- Non-Arch package adapters (`apt`, `dnf`, `zypper`, `snap`) and live `systemd` control are verified via realistic fixtures and CI container build checks rather than live execution on those distros.

[0.1.0]: https://github.com/nexuslinux/nexus/releases/tag/v0.1.0
