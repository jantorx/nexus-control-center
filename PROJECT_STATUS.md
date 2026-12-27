# NEXUS — Project Status

> **Current Version:** `0.1.0`  
> **Active Phase:** All 10 phases complete (v0.1.0 release-ready candidate)  
> **Target OS:** Linux Desktop (Arch/CachyOS, Ubuntu/Debian, Fedora, openSUSE — Wayland & X11)

---

## Phase Progress Summary

| Phase | Name | Status | Evidence |
|---|---|---|---|
| 1 | Architecture, Competitive Research & Design System | **Complete** | `ARCHITECTURE.md`, `COMPETITIVE_ANALYSIS.md`, `DESIGN_SYSTEM.md`, `TECHNICAL_DECISIONS.md`, governance & branded SVGs |
| 2 | Compiling Foundation & Shared IPC Contracts | **Complete** | Tauri 2 + React 18 + TS + Tailwind + SQLite; 53 IPC commands, 0 Rust↔TS `camelCase` contract drifts |
| 3 | Core Infrastructure, Security Gate & Native Linux Telemetry | **Complete** | `security/`, `core/`, `system/` implemented; all BLOCKER/MAJOR findings resolved; `SEC-01..SEC-07` verified closed |
| 4 | Unified Software Library & Downloaded Installers | **Complete** | Bulk `.desktop` + native DB discovery, deterministic deduplication, 2-phase safe uninstall & installer triage |
| 5 | Multi-Distro Package Center & Storage Accounting | **Complete** | Pacman/Yay/Paru/APT/DNF/Zypper/Flatpak/Snap adapters, 5-tier non-double-counted storage, `paccache -dk2` honest reclaim estimates |
| 6 | Network, PTY Terminal, Automation & Optional AI | **Complete** | `/sys/class/net` + `ss`/`ip` + bounded diagnostics, `portable-pty` + `xterm.js`, SQLite automation, opt-in SSRF-guarded AI |
| 7 | Studio-Grade Desktop Frontend (12 Modules) | **Complete** | Dark & Light themes, 6 calibrated accents, `tabular-nums`, virtualized tables, `Ctrl+K` palette, 12 lazy routes |
| 8 | Security Hardening & Performance Tuning | **Complete** | Consolidated `SystemCommandRunner`, `SECURITY.md` audit resolved, `PERFORMANCE_REPORT.md` & `scripts/profile_nexus.py` |
| 9 | Comprehensive QA & Live Linux Verification | **Complete** | **112 automated tests passing** (94 Rust + 18 Frontend), 0 lib/bin clippy warnings, headless Firefox visual QA (`docs/screenshots/`) |
| 10 | Packaging & Release Readiness | **Complete** | Branded icons, CI & release workflows, `.desktop`/AppStream/Polkit, Arch `PKGBUILD`/`.SRCINFO`, Flatpak manifest, **verified `.deb` (`6.68 MiB`) & `.rpm` (`6.68 MiB`)**, `README.md` |

---

## Verified Host Environment

| Component | Verified Value |
|---|---|
| Host Distribution | CachyOS Linux (Arch-based rolling) |
| Kernel | Linux `7.4.0-6-cachyos` (`x86_64`) |
| CPU / RAM / GPU | AMD Ryzen 5 7500F (6C/12T), 15.5 GiB RAM, AMD Radeon RX 7600 |
| Desktop Session | KDE Plasma on Wayland (note: sandbox lacks `DISPLAY`/`XDG_RUNTIME_DIR`) |
| Native WebKit / GTK | `webkit2gtk-4.1` (2.54.6), `gtk+-3.0` (3.24.52), `libsoup-3.0` (3.8.2), `openssl` (4.1.1) |
| Detected Package Managers | `pacman` (1,554 pkgs), `yay`, `flatpak` (6 apps + 15 runtimes); `apt`/`dnf`/`zypper`/`snap` absent (fixture-tested) |
| Known Host Constraint | `ayatana-appindicator3-0.1` is **not installed**; Tauri `tray-icon` feature is intentionally kept disabled |

---

## Module Verification Matrix

| Module | Verdict (`reviewer`) | Automated Verification |
|---|---|---|
| `security-eng` (`src-tauri/src/security/**`, `SECURITY.md`, Polkit) | **PASS** | 19 unit tests + `SEC-01..SEC-07` verified resolved + Polkit XML validated |
| `rust-core` (`src-tauri/src/core/**`, `commands/core.rs`, `lib.rs`) | **PASS** | 23 unit tests, 0 clippy warnings, runner/SSRF/audit consolidated |
| `linux-sys` (`src-tauri/src/system/**`, `commands/system.rs`) | **PASS** | 25 unit tests, 0 clippy warnings, live CachyOS telemetry verified |
| `pkg-engine` (`src-tauri/src/software/**`, `commands/software.rs`) | **PASS-with-minors** | 22 unit tests, 0 lib clippy warnings (7 minor test-only clippy hints remain) |
| `ui-studio` (`src/**`) | **PASS** | 18/18 Vitest tests (8 suites), `tsc --noEmit` + `vite build` 0 errors, Dark/Light screenshots verified |
| Integration & Contracts (`src-tauri/tests/`, `src/__tests__/`) | **PASS** | 5 Rust integration/contract tests (0 `camelCase` drifts) + 2 frontend 12-view workflow tests |

---

## Measured Benchmarks Summary (`PERFORMANCE_REPORT.md`)

- **Release binary (stripped):** `15.86 MB` (`15,859,336 B`)
- **Frontend `dist/`:** `239.56 KiB` raw / `72.27 KiB` gzip-9 initial shell; `763.34 KiB` raw / `223.08 KiB` gzip-9 total (32 files, `TerminalView` lazy-isolated at `291.19 KiB` raw)
- **Warm medians:** `get_host_info` `0.47 ms`, `collect_metrics_snapshot` `26.42 ms`, `list_processes` `1.98 ms` (sandbox PIDs), `get_software_library` `0.052 ms` cached (`398.22 ms` cold on 82 apps), `get_storage_overview` `0.0024 ms` cached (`144.47 ms` cold), `scan_cleanup_candidates` `414.92 ms` (uncached), `get_network_overview` `29.04 ms`
- **30s 1 Hz polling stability (Rust + SQLite WAL):** **`0.333%` 1-core CPU** (`0.028%` of 12T), **`0 KiB` RSS drift** (`25,804 KiB` flat), **`22.71 MiB` PSS**

---

## Honest Limitations & Known Follow-Ups

- **Live GUI WebKitGTK RAM/startup:** Unverified in sandbox because `DISPLAY`/`XDG_RUNTIME_DIR` are unset (`gtk::rt::init` exits `101`). Re-run `python3 scripts/profile_nexus.py --desktop-probe-secs 20 --skip-rust-bench` on a real Wayland/X11 session to measure the full `nexus-control-center` + `WebKitWebProcess` + `WebKitNetworkProcess` tree against the `< 120 MB` target.
- **Systemd live control:** `/run/systemd/system` is unmounted inside the build sandbox; `systemctl`/`journalctl` parsers and guards are thoroughly fixture-tested and fail gracefully when unavailable.
- **Non-Arch package managers (`apt`, `dnf`, `zypper`, `snap`):** Verified via realistic fixture tests and CI container build checks (`fedora:41`, `archlinux:base-devel`, `ubuntu-24.04`), not live-executed on those distros yet.
- **Flatpak packaging:** Manifest is documented with explicit sandbox caveats; native packages (`.deb`, `.rpm`, Arch `PKGBUILD`, `AppImage`) are recommended.
- **7 minor test-only clippy hints:** `cloned_ref_to_slice_refs` in test modules of `software/installers.rs` and `software/mod.rs` (0 warnings in lib/bin code).
- **Perf polish candidates:** Short TTL cache for `scan_cleanup_candidates` (~415 ms uncached) and sysfs/DRM read inspection for `collect_metrics_snapshot` wall-time tail (p95 `80.4 ms` vs `3.3 ms` CPU/tick).
