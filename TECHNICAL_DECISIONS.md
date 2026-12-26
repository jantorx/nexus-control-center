# NEXUS — Technical Decisions (Architecture Decision Records)

This document records the foundational technical choices for Project NEXUS, their rationale, trade-offs, and consequences.

---

## ADR-001: Tauri 2 + Rust Backend + React/TypeScript Frontend

- **Status:** Accepted
- **Context:** NEXUS must deliver native Linux systems performance (low idle CPU/RAM, direct `/proc`/`/sys` access, real PTYs, safe Polkit execution) alongside a dense, commercial-grade desktop UI with virtualized tables, custom sparklines, theming, and an embedded terminal.
- **Options Considered:**
  1. **Electron + Node/Rust native addon:** High memory footprint (~250–400 MB baseline) and bloated bundles (~120 MB+), poorly aligned with a lightweight Linux system control center.
  2. **Pure GTK4/Libadwaita or Qt6/Kirigami:** Native footprint, but either locks visual aesthetics tightly to GNOME/KDE HIGs, makes rich embedded terminals/custom cross-DE design systems heavier to maintain, or slows rapid UI iteration.
  3. **Tauri 2 (Rust + system `webkit2gtk-4.1`) + React/TypeScript/Tailwind:** Reuses the OS WebKitGTK runtime (~10–20 MB binary), keeps all systems logic in compiled safe Rust, enforces explicit IPC capability boundaries, and enables studio-grade React UI engineering.
- **Decision:** Adopt **Tauri 2** with Rust backend and React + TypeScript + Vite + Tailwind CSS frontend.
- **Consequences:** Requires `webkit2gtk-4.1` and `gtk+-3.0` on Linux hosts (widely available on modern distros). Must carefully manage frontend DOM overhead (virtualized tables, bounded chart arrays) to keep total WebKit + Rust RSS well under budget.

---

## ADR-002: `rusqlite` with `bundled` SQLite and WAL Mode

- **Status:** Accepted
- **Context:** NEXUS persists settings, rolling telemetry history, software launch metrics, automation tasks/runs, audit logs, and optional AI history locally.
- **Decision:** Use `rusqlite` with the `bundled` feature, configured in `WAL` journal mode with `foreign_keys = ON` and a `5000ms` busy timeout.
- **Rationale:**
  - Bundling SQLite eliminates ABI and SQL feature mismatches across Debian Stable, Ubuntu LTS, Fedora, and rolling Arch/CachyOS distributions.
  - Synchronous `rusqlite` wrapped in `tokio::task::spawn_blocking` avoids async ORM bloat (`sqlx` compile-time DB macros or heavy query builders) while delivering microsecond query latency and full SQL control.
  - WAL mode allows concurrent reads while background telemetry writes occur without UI stalls.

---

## ADR-003: Integrated Terminal via `portable-pty` + `@xterm/xterm`

- **Status:** Accepted
- **Context:** Linux power users frequently inspect logs, run ad-hoc checks, or follow up on package/service actions. Spawning an external terminal loses application context; faking a terminal with line-buffered command execution breaks interactive TUIs (`htop`, `vim`, `pacman` prompts, ANSI colors).
- **Decision:** Pair Rust's `portable-pty` (managing real OS pseudo-terminals with resize support and clean child teardown) with `@xterm/xterm` + `@xterm/addon-fit` in the React frontend, streaming output via `nexus://terminal-output` events.
- **Consequences:** Full interactive shell fidelity (`$SHELL` fallback `/bin/bash`, proper `TERM=xterm-256color`, real `SIGWINCH` resizing). Must bound output chunk sizes and ensure child processes are terminated cleanly when a tab or the app closes.

---

## ADR-004: Privilege Elevation via Polkit `pkexec` with Zero Shell Interpolation

- **Status:** Accepted
- **Context:** System-wide package operations, `systemd` system service control, and `/var/cache` cleanups require elevated privileges. Handling root passwords in-app or invoking `sh -c` introduces severe command-injection and credential-handling vulnerabilities.
- **Decision:**
  - Never prompt for or store root/sudo passwords in NEXUS.
  - Use Linux Polkit (`pkexec`) invoking allowlisted binaries with explicit `argv` arrays (`std::process::Command::args(...)`).
  - Require two-phase **Plan → Confirm → Execute** workflows backed by deterministic plan hashes for every mutating package, uninstall, installer, and cleanup command.
- **Consequences:** Integrates seamlessly with KDE, GNOME, Sway/Hyprland, and Cinnamon Polkit authentication agents. Every command preview shown to the user is guaranteed to be the exact `argv` executed.

---

## ADR-005: Native `/proc` and `/sys` Telemetry Readers First

- **Status:** Accepted
- **Context:** Spawning shell utilities (`top`, `free`, `df`, `ps`, `sensors`) every second creates unacceptable fork/exec overhead and breaks across localized CLI outputs.
- **Decision:** Read CPU (`/proc/stat`, `/sys/devices/system/cpu`), memory (`/proc/meminfo`), disk I/O (`/proc/diskstats`), mounts (`/proc/self/mountinfo` + `statvfs`), network (`/proc/net/dev`, `/sys/class/net`), thermal sensors (`/sys/class/hwmon`), battery (`/sys/class/power_supply`), GPU (`/sys/class/drm/card*/device`), and processes (`/proc/[pid]/*`) natively in Rust.
- **Fallbacks:** Only invoke specialized system binaries when no kernel virtual file exists or when vendor-specific data requires it (e.g., `nvidia-smi` for proprietary NVIDIA GPUs, `systemctl`/`journalctl` for systemd, `ss`/native `/proc/net/tcp*` for sockets).
- **Consequences:** Sub-millisecond sampling latency, locale independence, and minimal CPU footprint.

---

## ADR-006: Unified Software Library Multi-Source Deduplication Strategy

- **Status:** Accepted
- **Context:** Linux users routinely have apps installed across native packages (`pacman`/`apt`/`dnf`), Flatpak, Snap, integrated AppImages, and manual `.desktop` files. Existing tools either show only one ecosystem or display confusing duplicate cards for the same application.
- **Decision:** Model every application as a canonical `SoftwareApp` containing one or more `SoftwareInstallInstance` records. Deduplication matches across sources using a deterministic priority pipeline:
  1. **Normalized Reverse-DNS App ID** (e.g. `org.mozilla.firefox` / Flatpak ID / desktop basename).
  2. **Canonical Executable Target** (resolved symlink target basename excluding generic wrappers like `env`, `flatpak`, `snap`, `python3`, `bash`).
  3. **Normalized Display Name + StartupWMClass** (lowercased, stripped of punctuation/suffixes like `(Flatpak)` or `Nightly` preserved carefully so distinct release channels are NOT falsely merged).
- **Consequences:** Users see one clean row per application with clear source badges (e.g., `pacman` + `Flatpak`), accurate summed disk footprint, explicit instance switcher in the detail drawer, and unambiguous per-instance launch/uninstall actions.

---

## ADR-007: Transparent Multi-Layer Storage Accounting & Safe Cleanup Guardrails

- **Status:** Accepted
- **Context:** Package managers only report installed binary sizes, ignoring gigabytes stored in `~/.cache`, `~/.local/share`, `~/.var/app/<id>`, shared Flatpak runtimes, `/var/cache/pacman/pkg`, journald logs, and forgotten `.AppImage`/`.deb` downloads.
- **Decision:** Compute storage in explicit, non-overlapping layers (`install`, `sharedRuntime`, `config`, `data`, `cache`, `log`, `installer`, `trash`) and clearly distinguish **safe-to-clean caches** from **review-required user data** and **protected system paths**.
- **Consequences:** Never double-counts shared Flatpak runtimes as reclaimable when uninstalling a single app; prevents catastrophic deletion by strictly canonicalizing and verifying every target path against protected root/system lists before cleanup.

---

## ADR-008: Strict Least-Privilege Tauri 2 Capabilities & Optional Tray Omission

- **Status:** Accepted
- **Context:** Tauri 2 introduces granular ACL capabilities; meanwhile, Linux system tray support via `tauri`'s `tray-icon` feature links against `libayatana-appindicator3`, which is not installed on many modern KDE/Wayland/Arch systems (verified absent on our target host).
- **Decision:**
  - Keep `capabilities/default.json` strictly scoped to `core:default` (no `shell:allow-execute`, no unrestricted `fs:allow-*`).
  - Do **not** enable `tray-icon` in `src-tauri/Cargo.toml` by default so NEXUS builds and runs cleanly without requiring `libayatana-appindicator3`.
- **Consequences:** Smaller attack surface, cleaner packaging dependency list across distros, and zero link errors on minimal KDE/Wayland desktops.

---

## ADR-009: Multi-Distro Packaging Targets

- **Status:** Accepted
- **Context:** Linux users install desktop apps through distro-native repositories or portable formats.
- **Decision:** Target four first-class distribution formats configured in `tauri.conf.json` and `packaging/`:
  1. **Arch Linux (`PKGBUILD`)** — verified natively on CachyOS/Arch via `makepkg`.
  2. **Debian/Ubuntu (`.deb`)** — via Tauri bundler.
  3. **Fedora/RHEL/openSUSE (`.rpm`)** — via Tauri bundler.
  4. **Portable (`AppImage`)** — via Tauri bundler, plus standard FreeDesktop `.desktop` entry validated with `desktop-file-validate`.
- **Consequences:** Consistent `io.github.nexuslinux.nexus` reverse-DNS identifier across `.desktop`, AppStream XML, icons, and bundle configs.

---

## ADR-010: Project Naming, Conflict Analysis & Brand Differentiation

- **Status:** Accepted
- **Context:** Competitive research (`COMPETITIVE_ANALYSIS.md`) identified critical/high collisions for bare `"nexus"` across **hello-nexus/nexus** (AGPL-3.0 Linux hardware/cooling/RGB dashboard), **Sonatype Nexus Repository** (`sonatype/nexus-public`, AUR `nexus`/`nexus-oss`), **Nexus Mods** (`NexusMods.App`), and AUR `nexus-shell`.
- **Decision:**
  - Use **"NEXUS"** as the concise desktop product title paired with the explicit subtitle **"Linux Control Center"** (`NEXUS — Linux Control Center`) in documentation, desktop metadata, and window/about strings.
  - Adopt the unambiguous reverse-DNS application ID **`io.github.nexuslinux.nexus`** and desktop entry `io.github.nexuslinux.nexus.desktop` to avoid collisions with server software, Flatpak/AppStream IDs, or existing Linux apps.
  - Use **`nexus-control-center`** as the installed Linux binary (`[[bin]] name = "nexus-control-center"`, `mainBinaryName: "nexus-control-center"`) and distribution package slug (never bare `/usr/bin/nexus` or bare AUR `nexus`).
- **Consequences:** Zero brand confusion with Sonatype Nexus or Nexus Mods, clean Flathub/AppStream compliance, and crisp desktop presentation.
