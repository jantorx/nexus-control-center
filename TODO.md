# NEXUS — Actionable Task Checklist

> Grouped by execution wave and module ownership. Check items off only after code compiles and tests pass.

---

## Wave 1: Architecture, Governance & Foundation

### Architect (`architect`)
- [x] Initialize git repository (`main` branch) and `.gitignore`
- [x] Write `ARCHITECTURE.md` (system design, SQLite schema, IPC registry, security boundaries, performance budget)
- [x] Write `ROADMAP.md` (10-phase roadmap with exit criteria)
- [x] Write `TODO.md` (wave-grouped checklist)
- [x] Write `PROJECT_STATUS.md` (initial Phase 1–2 tracker)
- [x] Write `TECHNICAL_DECISIONS.md` (ADRs 001–010)
- [x] Configure root frontend toolchain (`package.json`, `tsconfig.json`, `vite.config.ts`, `index.html`, Tailwind/PostCSS, Vitest)
- [x] Author 1:1 shared contracts (`src-tauri/src/models/{core,system,software}.rs` ↔ `src/types/{core,system,software}.ts`)
- [x] Author typed frontend IPC wrapper (`src/lib/tauri.ts`) and compiling minimal React shell (`src/main.tsx`, `src/App.tsx`, `src/index.css`)
- [x] Scaffold Tauri 2 backend (`src-tauri/Cargo.toml`, `tauri.conf.json`, `build.rs`, `capabilities/default.json`, valid placeholder icons)
- [x] Implement `error.rs`, `state.rs`, domain stubs (`security/`, `core/`, `system/`, `software/`), and complete `commands/{core,system,software}.rs` wired into `lib.rs`
- [x] Verify `npm install`, `npm run build`, `cargo check`, and `cargo test` with 0 errors and 0 warnings
- [x] Commit Wave 1 foundation cleanly

### Researcher (`researcher`)
- [ ] Author `COMPETITIVE_ANALYSIS.md` (benchmarking + naming conflict research + differentiation pillars)
- [ ] Author `DESIGN_SYSTEM.md` (Dark & Light tokens, accent palette, typography, spacing, component specs)

### DevOps (`devops`)
- [ ] Author `LICENSE`, `CODE_OF_CONDUCT.md`, `CONTRIBUTING.md`, `CHANGELOG.md`
- [ ] Create GitHub issue & PR templates (`.github/ISSUE_TEMPLATE/*`, `.github/PULL_REQUEST_TEMPLATE.md`)
- [ ] Create original SVG branding (`assets/branding/nexus-icon.svg`, `nexus-wordmark.svg`)
- [ ] Build & verify `scripts/generate_icons.py` outputting preview PNG/ICO sets into `assets/branding/icons/`

---

## Wave 2: Parallel Core, System, Software, Security & Frontend Implementation

### Security Engineer (`src-tauri/src/security/`)
- [ ] Implement strict input validators (package names, systemd unit names, PIDs, hostnames/IPs, canonical paths)
- [ ] Implement `SafeCommandRunner` (allowlisted binaries, `argv`-only execution, timeout support, `pkexec` wrapper, output streaming)
- [ ] Implement essential package & protected filesystem path blocklists
- [ ] Implement deterministic plan-hash verification (`compute_plan_hash`) and secret redaction utility
- [ ] Add comprehensive security unit tests (injection attempts, flag injection `-rf`, path traversal `../`, essential package blocking)

### Rust Core Engineer (`src-tauri/src/core/` & `commands/core.rs`)
- [ ] Implement SQLite WAL connection manager & schema migrations (`db.rs`)
- [ ] Implement persisted `AppSettings` DAO + audit log writer/reader (`settings.rs`, `audit.rs`)
- [ ] Implement adaptive monitoring scheduler (`monitor.rs`) emitting `nexus://metrics-tick` and pruning old `metrics_samples`
- [ ] Implement `portable-pty` terminal session manager (`terminal.rs`) with spawn/write/resize/close & event streaming
- [ ] Implement Automation Center engine (`automation.rs`) with safe structured actions, scheduler, manual run, and history
- [ ] Implement Optional AI Assistant client (`ai.rs`) supporting `disabled`, local Ollama, and OpenAI-compatible endpoints with opt-in redacted context
- [ ] Wire all `commands/core.rs` handlers + `open_path_safely` + unit tests

### Linux Systems Engineer (`src-tauri/src/system/` & `commands/system.rs`)
- [ ] Implement `HostInfo` collector (`/etc/os-release`, kernel, DE/Wayland/X11, CPU/RAM specs, detected package managers)
- [ ] Implement native `/proc` & `/sys` telemetry collectors (CPU total/per-core/freq, Memory/Swap, Disk I/O & mounts, hwmon temperatures, battery, GPU DRM/sysfs + `nvidia-smi` fallback)
- [ ] Implement Process Manager (`/proc` enumeration, detail view, safe signal delivery, niceness adjustment)
- [ ] Implement `systemd` Service Manager (`systemctl` system/user units, detail properties, Polkit control, `journalctl` JSON logs)
- [ ] Implement Network Center (interface speeds/addresses, gateway/DNS, TCP/UDP sockets with PIDs, bounded `ping`/DNS diagnostics)
- [ ] Wire all `commands/system.rs` handlers + parser & live-read unit tests

### Package & Storage Engineer (`src-tauri/src/software/` & `commands/software.rs`)
- [ ] Implement multi-source package adapters (`pacman` + AUR helpers, `flatpak`, `snap`, `apt`, `dnf`) with unit-tested parsers
- [ ] Implement Unified Software Library discovery & deterministic deduplication engine (merging `.desktop`, native pkgs, Flatpak, Snap, AppImage)
- [ ] Implement safe app launcher + two-phase Safe Uninstaller (`plan_software_uninstall` / `execute_software_uninstall`)
- [ ] Implement Downloaded Installers scanner (`.AppImage`, `.deb`, `.rpm`, `.pkg.tar.zst`, `.flatpakref`) + AppImage integration & SHA-256 verification
- [ ] Implement Package Center search, update checker, orphan detector, and serialized progress-streaming transaction executor
- [ ] Implement Storage Accounting engine (installs, runtimes, caches, configs, logs, installers, trash) + two-phase Safe Cleanup
- [ ] Wire all `commands/software.rs` handlers + unit tests

### UI Studio Engineer (`src/`)
- [ ] Implement `DESIGN_SYSTEM.md` CSS custom properties (Dark/Light themes + 6 accent colors + `tabular-nums` typography)
- [ ] Build desktop shell: collapsible sidebar, contextual top bar, global Command Palette (`Ctrl+K`), toast manager, window-visibility adaptive polling hook
- [ ] Build shared studio components: Virtualized DataTable, Sparkline/AreaChart, Slide-over Detail Drawer, Safe Confirmation Modal (command preview + impact), Honest Empty/Error states
- [ ] Build all 12 module views wired exclusively to `src/lib/tauri.ts`:
  - [ ] Overview & System Monitor
  - [ ] Software Library (deduplicated view + source badges + detail drawer + safe uninstall)
  - [ ] Downloaded Installers
  - [ ] System Packages
  - [ ] Package Center (updates, search, progress console)
  - [ ] Storage Accounting & Cleanup
  - [ ] Process Manager
  - [ ] Service Manager (`systemd` + journal logs)
  - [ ] Network Center
  - [ ] Integrated Terminal (`@xterm/xterm` + multi-tab)
  - [ ] Automation Center
  - [ ] Optional AI Assistant & Settings
- [ ] Write Vitest unit/component tests for IPC bridge, formatters, and critical flows

---

## Wave 3: Integration, Hardening & Verification
- [ ] End-to-end integration pass connecting all 12 frontend views to real backend commands
- [ ] Rust-to-TypeScript contract parity verification test
- [ ] Security audit of all privileged operations, path validations, and redactions
- [ ] Performance & memory profiling (idle CPU, idle RSS, cold startup, large-table scrolling)
- [ ] Full test run: `cargo test`, `cargo clippy -- -D warnings`, `npm test`, `npm run build`
- [ ] Live release build & smoke verification on host Linux

---

## Wave 4: Packaging & Release Readiness
- [ ] Promote final branded PNG/ICO icons into `src-tauri/icons/`
- [ ] Author Arch `PKGBUILD`, `.desktop` entry (`desktop-file-validate`), AppStream metainfo, and Tauri bundle verification (`.deb`, `.rpm`, AppImage)
- [ ] Author verified `README.md` and `.github/workflows/ci.yml`
- [ ] Finalize `CHANGELOG.md` and `PROJECT_STATUS.md` for `v0.1.0`
