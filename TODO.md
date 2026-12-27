# NEXUS — Actionable Task Checklist

> Grouped by execution wave and module ownership. Checked items are backed by verified builds, tests, or validation outputs.

---

## Wave 1: Architecture, Governance & Foundation

### Architect (`architect`)
- [x] Initialize git repository (`main` branch) and `.gitignore`
- [x] Write `ARCHITECTURE.md`, `ROADMAP.md`, `TODO.md`, `PROJECT_STATUS.md`, `TECHNICAL_DECISIONS.md`
- [x] Configure root frontend toolchain (`package.json`, `tsconfig.json`, `vite.config.ts`, `index.html`, Tailwind/PostCSS, Vitest)
- [x] Author 1:1 shared contracts (`src-tauri/src/models/{core,system,software}.rs` ↔ `src/types/{core,system,software}.ts`)
- [x] Author typed frontend IPC bridge (`src/lib/tauri.ts`) and compiling minimal React shell
- [x] Scaffold Tauri 2 backend (`src-tauri/Cargo.toml`, `tauri.conf.json`, `build.rs`, `capabilities/default.json`)
- [x] Implement `error.rs`, `state.rs`, domain stubs, and 53 Tauri commands wired into `lib.rs`
- [x] Commit Wave 1 foundation (`d8c527f`)

### Researcher (`researcher`)
- [x] Author `COMPETITIVE_ANALYSIS.md` (benchmarking + naming conflict analysis + differentiation pillars)
- [x] Author `DESIGN_SYSTEM.md` (WCAG-verified Dark & Light tokens, 6 accents, typography, spacing, component specs)

### DevOps (`devops`)
- [x] Author `LICENSE`, `CODE_OF_CONDUCT.md`, `CONTRIBUTING.md`, `CHANGELOG.md`
- [x] Create GitHub issue & PR templates (`.github/ISSUE_TEMPLATE/*`, `.github/PULL_REQUEST_TEMPLATE.md`)
- [x] Create original SVG branding (`assets/branding/nexus-icon.svg`, `nexus-wordmark.svg`)
- [x] Build & verify `scripts/generate_icons.py` (`rsvg-convert` + Pillow fallback) and commit Wave 1 docs/icons (`3df3070`)

---

## Wave 2: Parallel Core, System, Software, Security & Frontend Implementation

### Security Engineer (`src-tauri/src/security/`)
- [x] Implement strict input validators (package names, systemd unit names, PIDs, hostnames/IPs, canonical paths, installer paths, scripts, AI SSRF)
- [x] Implement `SystemCommandRunner` (33 allowlisted binaries, `argv`-only, timeout kill, 4 MiB cap, `DANGEROUS_ENV_VARS` scrubbing, `pkexec` wrapper, streaming)
- [x] Implement multi-distro essential package & protected filesystem path blocklists
- [x] Implement constant-time plan-hash verification (`verify_plan_hash`) and secret redaction utility
- [x] Author `SECURITY.md` and Polkit policy (`packaging/polkit/io.github.nexuslinux.nexus.policy`, XML-validated)
- [x] Add 19 security unit tests (`cargo test --lib security` passing)

### Rust Core Engineer (`src-tauri/src/core/` & `commands/core.rs`)
- [x] Implement SQLite WAL connection manager & idempotent migrations (`db.rs`)
- [x] Implement persisted `AppSettings` DAO + redacted audit log (`settings.rs`, `audit.rs`)
- [x] Implement adaptive monitoring scheduler (`monitor.rs`) emitting `nexus://metrics-tick` and pruning old samples
- [x] Implement `portable-pty` terminal session manager (`terminal.rs`) with spawn/write/resize/close & event streaming
- [x] Implement Automation Center engine (`automation.rs`) with SQLite CRUD, explicit user runs, and history
- [x] Implement Optional AI Assistant client (`ai.rs`) supporting `disabled`, Ollama, OpenAI-compatible, Anthropic, Gemini
- [x] Wire all 23 `commands/core.rs` handlers + `open_path_safely` + 23 unit tests

### Linux Systems Engineer (`src-tauri/src/system/` & `commands/system.rs`)
- [x] Implement `HostInfo` collector (`/etc/os-release`, kernel, DE/Wayland/X11, CPU/RAM/DMI, detected package managers)
- [x] Implement native `/proc` & `/sys` telemetry collectors (CPU deltas, RAM/Swap, GPU DRM/`nvidia-smi`, disk I/O & mounts, hwmon, battery)
- [x] Implement pure-Rust `/proc` Process Manager (list/detail/signal/renice + PID 0/1/2/self/kthread guards)
- [x] Implement `systemd` Service Manager (`systemctl` system/user units, `show`, Polkit control, `journalctl` logs)
- [x] Implement Network Center (`/sys/class/net`, `/proc/net/dev`, `ip`/`ss`, bounded `ping`/`getent` diagnostics)
- [x] Wire all 13 `commands/system.rs` handlers + 25 unit tests

### Package & Storage Engineer (`src-tauri/src/software/` & `commands/software.rs`)
- [x] Implement bulk multi-source package adapters (`pacman`/AUR helpers, `flatpak`, `snap`, `apt`, `dnf`, `zypper`)
- [x] Implement Unified Software Library discovery & deterministic deduplication engine
- [x] Implement safe detached launcher + two-phase Safe Uninstaller (`plan_software_uninstall` / `execute_software_uninstall`)
- [x] Implement Downloaded Installers scanner + AppImage integration & SHA-256 verification
- [x] Implement Package Center search, update checker, orphan detector, and serialized `package_op_lock` executor
- [x] Implement non-double-counted 5-tier Storage Accounting + two-phase Safe Cleanup (`paccache -dk2` dry-run estimates)
- [x] Wire all 17 `commands/software.rs` handlers + 22 unit tests

### UI Studio Engineer (`src/`)
- [x] Implement `DESIGN_SYSTEM.md` tokens (Dark/Light themes + 6 accent colors + `tabular-nums`)
- [x] Build desktop shell (collapsible sidebar, top bar, `Ctrl+K` Command Palette, toasts, visibility-aware monitoring)
- [x] Build shared components (`VirtualizedTable`, `Sparkline`/`MetricChart`, `DetailDrawer`, `ConfirmPlanModal`, empty/error states)
- [x] Build all 12 lazy-loaded views wired exclusively to `src/lib/tauri.ts`
- [x] Write 16 Vitest unit & component tests across 7 files

---

## Wave 3: Integration, Hardening, Review & Profiling
- [x] Integration & contract parity tests (`src-tauri/tests/integration_contracts.rs`, 0 `camelCase` drifts)
- [x] Frontend 12-view integration workflow tests (`src/__tests__/workflows.test.tsx`, 18/18 total passing)
- [x] Independent code review (`@reviewer`) — all BLOCKERs (`#1–2`) & MAJORs (`#3–14`) verified fixed
- [x] Cross-codebase security audit (`@security-eng`) — `SEC-01..SEC-07` verified closed in `SECURITY.md`
- [x] Performance & stability profiling (`scripts/profile_nexus.py`, `PERFORMANCE_REPORT.md`)
- [x] Headless Firefox visual QA screenshots (`docs/screenshots/`)
- [x] Full automated suite green: **94/94 Rust tests**, **18/18 Frontend tests**, **0 lib/bin clippy warnings**, **`tsc` + `vite build` 0 errors**

---

## Wave 4–5: Packaging & Release Readiness
- [x] Promote branded PNG/ICO icons into `src-tauri/icons/`
- [x] Create `.github/workflows/ci.yml` and `.github/workflows/release.yml` (YAML-validated)
- [x] Create & validate `packaging/linux/io.github.nexuslinux.nexus.{desktop,metainfo.xml}`
- [x] Create & validate `packaging/arch/PKGBUILD` + `.SRCINFO`
- [x] Create documented `packaging/flatpak/io.github.nexuslinux.nexus.yml`
- [x] Verify local Linux bundle builds (`NEXUS_0.1.0_amd64.deb` `6.68 MiB`, `NEXUS-0.1.0-1.x86_64.rpm` `6.68 MiB` via `npx tauri build --bundles deb,rpm --no-sign`; fixed `tauri.conf.json` `bundle.category` from invalid `"System"` to `"Utility"`)
- [x] Author flagship `README.md` with wordmark, screenshots, real benchmarks, honest distro matrix, and security overview
- [x] Finalize `CHANGELOG.md`, `PROJECT_STATUS.md`, `ROADMAP.md`, and clean release commit

### Deferred Post-v0.1.0 Follow-Ups
- [ ] Run `scripts/profile_nexus.py --desktop-probe-secs 20 --skip-rust-bench` on a real Wayland/X11 session to measure live WebKitGTK process-tree RAM (`< 120 MB` target)
- [ ] Clean up 7 minor test-only clippy hints (`cloned_ref_to_slice_refs`) in `software/installers.rs` and `software/mod.rs`
- [ ] Add short TTL cache to `scan_cleanup_candidates` and profile `collect_metrics_snapshot` DRM/sysfs wall time
- [ ] Implement Flatpak host-bridge adapter (`flatpak-spawn --host`) if Flathub distribution is pursued
