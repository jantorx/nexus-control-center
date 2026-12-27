<div align="center">
  <picture>
    <img src="assets/branding/nexus-wordmark.svg" alt="NEXUS — Linux Control Center" width="460" />
  </picture>

  <p><strong>A lightweight, studio-grade Linux Control Center built with Rust, Tauri 2, React, TypeScript, and Tailwind CSS.</strong></p>

  <p>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT License" /></a>
    <img src="https://img.shields.io/badge/version-0.1.0-slate.svg" alt="Version 0.1.0" />
    <img src="https://img.shields.io/badge/platform-Linux%20(Wayland%20%26%20X11)-2563EB.svg" alt="Linux Platform" />
    <img src="https://img.shields.io/badge/stack-Rust%20%2B%20Tauri%202%20%2B%20React-1E293B.svg" alt="Tech Stack" />
  </p>

  <p>
    <a href="#features-12-modules">Features</a> ·
    <a href="#screenshots">Screenshots</a> ·
    <a href="#supported-distributions">Distributions</a> ·
    <a href="#measured-performance">Performance</a> ·
    <a href="#security-model">Security</a> ·
    <a href="#installation">Installation</a> ·
    <a href="#development">Development</a>
  </p>
</div>

---

## Why NEXUS?

Managing a modern Linux desktop is routinely fragmented across five or more single-purpose utilities: one app for CPU/GPU monitoring, another for Flatpaks, another for AppImages, a distro-specific package manager, a storage cleaner that double-counts OSTree runtimes, and a separate terminal for `systemd` logs.

**NEXUS — Linux Control Center** unifies day-to-day Linux visibility and maintenance into a single, calm, keyboard-first desktop application with:

- **Native Rust telemetry** directly from `/proc` and `/sys` — zero Electron overhead and zero fabricated metrics.
- **Deduplicated Software Library** merging `.desktop` entries, native packages, Flatpak, Snap, and AppImages into one clean view with instance attribution.
- **Honest 5-tier Storage Accounting** that separates installed apps, shared runtimes (counted once), caches, user data, and reclaimable space (`paccache -dk2` dry-run estimates).
- **Least-privilege Polkit execution** with strict `argv`-only commands, zero shell interpolation, and two-phase `planHash` confirmation dialogs showing the exact command before running.
- **Optional local-first AI Assistant** — disabled by default; NEXUS works 100% offline without AI.

> **Naming Note:** The public brand is **NEXUS — Linux Control Center** (`io.github.nexuslinux.nexus`), and the installed package/binary slug is `nexus-control-center` to avoid colliding with Sonatype Nexus or unrelated AUR packages named `nexus`.

---

## Screenshots

Captured via headless Firefox against the production `dist/` bundle (see [Visual QA Notes](#honest-notes--known-limitations) — screenshots show the honest offline browser preview state with zero fabricated metrics):

| Dark Theme (`1280×820`) | Light Theme (`1280×820`) |
| :---: | :---: |
| ![NEXUS Dark Theme 1280x820](docs/screenshots/overview-dark-1280x820.png) | ![NEXUS Light Theme 1280x820](docs/screenshots/overview-light-1280x820.png) |

<p align="center">
  <img src="docs/screenshots/overview-dark-960x640.png" alt="NEXUS Dark Theme 960x640 responsive collapsed sidebar" width="680" /><br />
  <sub><em>Responsive minimum desktop width (960×640) with auto-collapsed 56px icon rail</em></sub>
</p>

---

## Features (12 Modules)

1. **Overview & System Monitor** — Live CPU (overall, per-core, frequency, load), memory/swap, GPU (native AMD/Intel DRM sysfs + throttled `nvidia-smi`), disk I/O & mounts, network rates, `hwmon` temperatures, and battery (honestly omitted on desktops). Adaptive `Active` / `Background` / `Paused` polling.
2. **Unified Software Library** — Bulk native discovery across `.desktop`, Pacman/AUR, APT/DPKG, DNF/RPM, Zypper, Flatpak, Snap, and AppImages with deterministic cross-source deduplication, 440px slide-over inspector drawer, safe detached launch, and two-phase uninstallation with opt-in user-data removal.
3. **Downloaded Installers** — Depth-bounded scanner (`~/Downloads`, `~/Applications`, configurable dirs) for `.deb`, `.rpm`, `.AppImage`, `.flatpak`, `.flatpakref`, and `.pkg.tar.{zst,xz,gz}` with metadata extraction, SHA-256 verification, AppImage desktop integration, and safe install/trash plans.
4. **System Packages** — Bulk inventory distinguishing user applications, system packages, libraries, dependencies, and protected essential packages across distros.
5. **Package Center** — Multi-manager repository search, non-destructive update checks, orphan detection, serialized `package_op_lock` execution, and live `nexus://pkg-progress` output console.
6. **Storage Accounting & Cleanup** — Real mounted partitions (`statvfs`), non-double-counted 5-tier breakdown (installed apps, shared runtimes, package caches, user data, reclaimable), and safe cache/orphan/thumbnail/trash cleanup with `paccache -dk2` dry-run estimates.
7. **Process Manager** — Pure-Rust `/proc/[pid]` virtualized table with flat and tree views, search/sort/filter, detail inspector, `SIGTERM`/`SIGKILL`/`SIGSTOP`/`SIGCONT`, and `renice` with strict PID `0`/`1`/`2`/self/kernel-thread protection.
8. **Service Manager (`systemd`)** — System and User scope tabs, active/startup state merging, unit detail inspector, `journalctl` log viewer, and Polkit-guarded start/stop/restart/enable/disable (graceful empty state when `systemd` is unavailable).
9. **Network Center** — `/sys/class/net` interface stats, link speeds, IPv4/IPv6 & DNS info, active TCP/UDP socket table (`ss -tunapH` with `/proc/net` fallback), and validated bounded `ping` / `getent` diagnostics.
10. **Integrated Terminal (PTY)** — Real multi-tab Linux shell powered by `portable-pty` and `@xterm/xterm` (`xterm-addon-fit`), theme-synchronized with Dark/Light tokens and clean session teardown.
11. **Automation Center** — SQLite-persisted reusable tasks (health checks, cache hygiene, package refresh, service restarts, policy-gated commands) with explicit user-triggered execution, run history, and audit logging.
12. **Optional AI Assistant & Settings** — Disabled by default (zero network calls). Opt-in support for local Ollama, OpenAI-compatible endpoints, Anthropic, and Gemini with SSRF validation, `secret-tool` / `0600` credential storage, and copy-only command suggestions (never auto-executed). Settings include Dark/Light themes, 6 WCAG-verified accents (`cobalt`, `emerald`, `amber`, `violet`, `rose`, `slate`), polling intervals, scan dirs, keyboard shortcuts, and redacted audit log viewer.

Global productivity: **`Ctrl+K`** Command Palette · **`Ctrl+B`** collapsible sidebar · virtualized tables (`@tanstack/react-virtual`) · strict `tabular-nums` alignment.

---

## Supported Distributions

| Distribution / Ecosystem | Package Backend | Verification Status (`v0.1.0`) |
| --- | --- | --- |
| **CachyOS / Arch Linux** | `pacman`, `yay`, `paru`, `flatpak`, AppImage | **Live read-only verified** on CachyOS (kernel `7.4.0-6`, 1,554 pacman pkgs, 6 Flatpak apps / 15 runtimes) + `archlinux:base-devel` CI check + `PKGBUILD` |
| **Ubuntu / Debian** | `apt`, `dpkg`, `flatpak`, `snap`, AppImage | Parser & adapter **fixture-tested** + `ubuntu-24.04` CI build/test check |
| **Fedora** | `dnf`, `rpm`, `flatpak`, AppImage | Parser & adapter **fixture-tested** + `fedora:41` CI build check |
| **openSUSE** | `zypper`, `rpm`, `flatpak`, AppImage | Parser & adapter **fixture-tested** (not live-verified on host) |

---

## Measured Performance

All numbers below are real measurements recorded in [`PERFORMANCE_REPORT.md`](PERFORMANCE_REPORT.md) via `scripts/profile_nexus.py` on **CachyOS (`7.4.0-6`)**, **AMD Ryzen 5 7500F (6C/12T)**, **15 GiB RAM**, **AMD Radeon RX 7600**, **1,554 Pacman packages**:

| Metric | Measured Result | Target | Status |
| --- | --- | --- | --- |
| Stripped release binary (`nexus-control-center`) | `15.86 MB` (`15,859,336 B`) | ~10–20 MB | PASS |
| Initial frontend shell (`index` JS + CSS + HTML) | `239.56 KiB` raw / `72.27 KiB` gzip-9 | Lightweight lazy shell | PASS |
| Total `dist/` (32 files; `TerminalView` lazy `291.19 KiB` raw) | `763.34 KiB` raw / `223.08 KiB` gzip-9 | Code-split | PASS |
| `get_host_info` (cold / warm median) | `0.75 ms` / `0.47 ms` | Low | PASS |
| `collect_metrics_snapshot` (cold / warm median) | `115.40 ms` / `26.42 ms` | Low | PASS |
| `list_processes` (cold / warm median, sandbox PIDs) | `63.01 ms` / `1.98 ms` | Fast | PASS |
| `get_software_library` (82 apps: cold / cached) | `398.22 ms` / `0.052 ms` | Fast | PASS |
| `get_storage_overview` (5 mounts: cold / cached) | `144.47 ms` / `0.0024 ms` | Fast | PASS |
| `scan_cleanup_candidates` (cold / warm uncached) | `416.55 ms` / `414.92 ms` | On-demand | PASS |
| `get_network_overview` (6 interfaces: cold / warm) | `38.99 ms` / `29.04 ms` | Fast | PASS |
| 30s 1 Hz polling CPU (Rust + SQLite WAL) | **`0.333%` 1-core** (`0.028%` of 12T) | `< 1.0%` | PASS |
| 30s 1 Hz polling RAM drift (Rust + SQLite WAL) | `25,804 → 25,804 KiB` (**`0 KiB` drift**, `22.71 MiB` PSS) | Zero leaks | PASS |
| Live WebKitGTK GUI process-tree RSS/PSS | Exited `101` at `gtk::rt::init` (no `DISPLAY` in sandbox) | `< 120 MB` | **UNVERIFIED** |

To measure full live GUI memory on your desktop session:

```bash
python3 scripts/profile_nexus.py --desktop-probe-secs 20 --skip-rust-bench
```

---

## Security Model

Full threat model, Polkit design, and audit results are documented in [`SECURITY.md`](SECURITY.md):

- **Zero Shell Interpolation:** All external tools run via `SystemCommandRunner` using explicit `argv` slices (`std::process::Command`), never `sh -c` or `bash -c`.
- **33-Binary Allowlist & Env Hygiene:** Binaries resolve strictly from trusted system directories, scrubbing `DANGEROUS_ENV_VARS` (`LD_PRELOAD`, `LD_LIBRARY_PATH`, `BASH_ENV`, etc.) with 4 MiB capture caps and timeouts.
- **Least-Privilege Polkit:** GUI never runs as root. System mutations invoke `/usr/bin/pkexec` with validated arguments. Policy file: [`packaging/polkit/io.github.nexuslinux.nexus.policy`](packaging/polkit/io.github.nexuslinux.nexus.policy).
- **Two-Phase Plan Verification:** Uninstall, package, installer, and cleanup mutations require a deterministic, constant-time-verified `planHash` bound to the exact command preview and flags, serialized under `package_op_lock`.
- **Multi-Distro Protection:** Blocks removal of essential packages (`base`, `systemd`, `glibc`, `pacman`, `apt`, `dpkg`, `dnf`, `rpm`, kernels, etc.), protected paths, symlink escapes, and PID `0`/`1`/`2`/self/kernel-thread signals.
- **Audit Redaction & Local-First Privacy:** Redacts `Bearer`, `sk-*`, `AIza*`, `ghp_*`, `x-api-key`, and URL credentials from logs/SQLite. AI endpoints enforce strict SSRF guards (`127.0.0.1`/`localhost` HTTP allowed for local Ollama; remote endpoints require `https://`).
- **Audit Status:** All 7 findings (`SEC-01` through `SEC-07`) from the cross-codebase security audit are resolved and verified closed.

---

## Installation

### Native Packages & Manifests

| Format | Location / Notes |
| --- | --- |
| **Debian / Ubuntu (`.deb`)** | Verified locally: `NEXUS_0.1.0_amd64.deb` (`6.68 MiB`) via `npx tauri build --bundles deb,rpm --no-sign` (automated in [`.github/workflows/release.yml`](.github/workflows/release.yml)) |
| **Fedora / RHEL (`.rpm`)** | Verified locally: `NEXUS-0.1.0-1.x86_64.rpm` (`6.68 MiB`) via `npx tauri build --bundles deb,rpm --no-sign` (automated in [`.github/workflows/release.yml`](.github/workflows/release.yml)) |
| **AppImage** | Built via GitHub Actions release workflow (requires `linuxdeploy` download on build host) |
| **Arch Linux / CachyOS (`PKGBUILD`)** | [`packaging/arch/PKGBUILD`](packaging/arch/PKGBUILD) + [`.SRCINFO`](packaging/arch/.SRCINFO) (slug: `nexus-control-center`) |
| **Desktop / AppStream / Polkit** | [`packaging/linux/io.github.nexuslinux.nexus.desktop`](packaging/linux/io.github.nexuslinux.nexus.desktop), [`metainfo.xml`](packaging/linux/io.github.nexuslinux.nexus.metainfo.xml), [`polkit policy`](packaging/polkit/io.github.nexuslinux.nexus.policy) |
| **Flatpak (Experimental)** | [`packaging/flatpak/io.github.nexuslinux.nexus.yml`](packaging/flatpak/io.github.nexuslinux.nexus.yml) — documented sandbox caveats; native packages are recommended |

> **Note:** On Arch/CachyOS, build & install from `packaging/arch/`:
> ```bash
> cd packaging/arch && makepkg -si
> ```

---

## Development

### 1. System Dependencies (WebKitGTK 4.1)

**Ubuntu / Debian:**
```bash
sudo apt update && sudo apt install -y \
  build-essential curl wget file pkg-config libssl-dev \
  libgtk-3-dev libwebkit2gtk-4.1-dev libsoup-3.0-dev \
  libjavascriptcoregtk-4.1-dev librsvg2-dev libxdo-dev patchelf
```

**Fedora:**
```bash
sudo dnf install -y \
  gcc gcc-c++ make curl wget file pkgconf-pkg-config openssl-devel \
  gtk3-devel webkit2gtk4.1-devel libsoup3-devel \
  javascriptcoregtk4.1-devel librsvg2-devel patchelf
```

**Arch Linux / CachyOS:**
```bash
sudo pacman -S --needed \
  base-devel curl wget file pkgconf openssl \
  gtk3 webkit2gtk-4.1 libsoup3 librsvg patchelf
```

*(Tauri's `tray-icon` feature is intentionally disabled so `libayatana-appindicator3` is not required.)*

### 2. Build, Run & Test

```bash
git clone https://github.com/jantorx/nexus-control-center.git
cd nexus-control-center

# Frontend install, typecheck, test, build
npm install
npm test
npm run build

# Rust backend check, clippy, unit + integration tests
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --all-targets

# Launch desktop app in dev mode
npm run tauri dev
```

### Verified Test Suite (`v0.1.0`)

- **Rust:** **94 passed, 0 failed** (89 unit tests + 5 integration/contract tests verifying 0 Rust↔TS `camelCase` drifts)
- **Frontend:** **18 passed, 0 failed** (8 Vitest suites including all 12 lazy-loaded views)
- **Static checks:** `tsc --noEmit` 0 errors · `vite build` 0 errors · `cargo clippy --all-targets` 0 lib/bin warnings

---

## Honest Notes & Known Limitations

- **Live GUI RAM/Startup:** WebKitGTK multi-process RSS/PSS (`< 120 MB` target) could not be captured inside the headless build sandbox because `DISPLAY`/`XDG_RUNTIME_DIR` are unset.
- **Screenshots:** Visual QA captures show the production frontend running in headless Firefox without a live Tauri backend, displaying the honest offline state with zero fabricated metrics.
- **Systemd & Non-Arch Adapters:** `/run/systemd/system` is unmounted in the sandbox, and `apt`/`dnf`/`zypper`/`snap` are absent on the CachyOS host; those paths are verified via fixture tests and CI container checks.
- **Flatpak:** Sandboxing restricts direct access to host package databases, `/proc`, `/sys`, `systemd`, and `pkexec`; prefer `.deb`, `.rpm`, `PKGBUILD`, or `AppImage`.

---

## Documentation

- [`ARCHITECTURE.md`](ARCHITECTURE.md) — System design, SQLite WAL schema, IPC contracts, polling budget
- [`DESIGN_SYSTEM.md`](DESIGN_SYSTEM.md) — Dark/Light tokens, 6 accents, typography, component specs
- [`TECHNICAL_DECISIONS.md`](TECHNICAL_DECISIONS.md) — Architecture Decision Records (ADRs 001–010)
- [`COMPETITIVE_ANALYSIS.md`](COMPETITIVE_ANALYSIS.md) — Ecosystem comparison & naming conflict analysis
- [`SECURITY.md`](SECURITY.md) — Threat model, Polkit design, security audit results
- [`PERFORMANCE_REPORT.md`](PERFORMANCE_REPORT.md) — Real benchmark & 30s stability measurements
- [`ROADMAP.md`](ROADMAP.md) · [`PROJECT_STATUS.md`](PROJECT_STATUS.md) · [`TODO.md`](TODO.md) · [`CHANGELOG.md`](CHANGELOG.md)

---

## Contributing & License

Contributions are welcome — please read [`CONTRIBUTING.md`](CONTRIBUTING.md) and abide by our [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md). Security vulnerabilities should be reported privately per [`SECURITY.md`](SECURITY.md).

Licensed under the [MIT License](LICENSE) © 2026 Project NEXUS Contributors.
