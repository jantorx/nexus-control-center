# NEXUS — Engineering Roadmap

This 10-phase roadmap guides Project NEXUS from initial architecture through a verified, packaged, release-ready Linux desktop control center (`v0.1.0`). **Status: All 10 phases complete for `v0.1.0` (see `PROJECT_STATUS.md` for verified metrics and honest post-v0.1.0 follow-ups).**

---

## Phase 1: Architecture, Research & Visual Design System
- **Goals:** Establish rock-solid system boundaries, competitive differentiation, open-source governance, and a studio-grade visual design language before writing feature code.
- **Deliverables:**
  - `ARCHITECTURE.md`, `ROADMAP.md`, `TODO.md`, `PROJECT_STATUS.md`, `TECHNICAL_DECISIONS.md`
  - `COMPETITIVE_ANALYSIS.md` (benchmarking Mission Center, Bauh, Discover, GNOME Software, Pamac, Gear Lever, Cockpit, Stacer, BleachBit + naming conflict research)
  - `DESIGN_SYSTEM.md` (Dark & Light themes, configurable accent color palette, tabular-nums typography, spacing/radius rules, component specs)
  - Open-source governance files (`LICENSE`, `CODE_OF_CONDUCT.md`, `CONTRIBUTING.md`, `CHANGELOG.md`, GitHub templates) and original vector branding assets (`assets/branding/`).
- **Exit Criteria:** All planning, design, and governance docs completed and cross-referenced; zero ambiguity on module ownership.

## Phase 2: Compiling Foundation & Shared IPC Contracts
- **Goals:** Create a clean, zero-warning Tauri 2 + React + TypeScript + Tailwind + SQLite scaffold with complete 1:1 Rust/TypeScript contracts for all 12 modules.
- **Deliverables:**
  - Initialized git repository with `.gitignore`.
  - Complete Rust models (`src-tauri/src/models/{core,system,software}.rs`) and TypeScript mirrors (`src/types/{core,system,software}.ts`).
  - Complete Tauri command registry wired into `generate_handler![]` with structured `NexusError` serialization.
  - Typed frontend IPC bridge (`src/lib/tauri.ts`) and minimal compiling React shell.
  - Valid placeholder app icons in `src-tauri/icons/` so `tauri::generate_context!()` builds cleanly.
- **Exit Criteria:** `npm run build` (TypeScript + Vite), `cargo check`, and `cargo test` all pass with 0 errors and 0 warnings.

## Phase 3: Core Infrastructure, Security Gate & Native Linux Telemetry
- **Goals:** Implement SQLite persistence, security guardrails, adaptive telemetry scheduling, and native `/proc`/`/sys` monitoring + Process & Service management.
- **Deliverables:**
  - `src-tauri/src/security/`: `SafeCommandRunner` (argv-only, Polkit `pkexec`), input/path validators, essential-package blocklist, log redaction, unit tests.
  - `src-tauri/src/core/`: SQLite WAL migrations, settings DAO, audit logger, adaptive monitoring loop emitting `nexus://metrics-tick` and recording bounded history.
  - `src-tauri/src/system/`: Host detection, CPU (total + per-core + freq + wait), RAM/Swap, GPU (DRM/sysfs + `nvidia-smi` fallback), disk I/O + mounts, hwmon thermal sensors, battery, `/proc` process manager (list/detail/signal/renice), `systemd` unit manager + `journalctl` log viewer.
- **Exit Criteria:** Real live metrics verified on host Linux system; process/service read & safe-action unit/integration tests pass.

## Phase 4: Unified Software Library & Downloaded Installers
- **Goals:** Build NEXUS's signature unified application catalog that eliminates duplicate clutter across package formats and brings order to downloaded `.AppImage`/`.deb`/`.rpm`/`.pkg.tar.zst` files.
- **Deliverables:**
  - Multi-source discovery: `.desktop` entries, native package DBs (`pacman`/`apt`/`dnf`), `flatpak`, `snap`, integrated AppImages, local binaries.
  - Deterministic cross-source deduplication engine merging multiple installations of the same app into one `SoftwareApp` with explicit `instances[]` badges and per-source actions.
  - Safe application launcher (`launch_software`) with SQLite launch-frequency tracking.
  - Two-phase safe uninstaller (`plan_software_uninstall` → `execute_software_uninstall`) showing exact commands, reverse dependencies, essential warnings, and optional user-data cleanup.
  - Downloaded Installers scanner (`~/Downloads`, `~/Applications`, configurable extra dirs) with AppImage integration, SHA-256 verification, and safe package installation/trash workflows.
- **Exit Criteria:** Live scan on host OS produces clean deduplicated apps with accurate instance attribution and zero crashes on malformed `.desktop` files.

## Phase 5: Multi-Distro Package Center & Transparent Storage Accounting
- **Goals:** Provide unified native + universal package management and honest, category-by-category disk space accounting with safe cleanup.
- **Deliverables:**
  - Distro-aware package adapters: `pacman` (+ optional AUR helper detection `paru`/`yay`), `flatpak`, `snap`, plus clean `apt` and `dnf` adapters with unit-tested output parsers.
  - Package search, orphan detection, update checks, serialized execution lock (`package_op_lock`), and real-time `nexus://pkg-progress` streaming.
  - Transparent Storage Accounting separating installed binaries, shared Flatpak runtimes, package caches, user caches, config/data directories, journald logs, downloaded installers, and trash.
  - Two-phase Safe Cleanup Planner (`scan_cleanup_candidates` → `plan_cleanup` → `execute_cleanup`) enforcing protected-path checks and honest reclaim estimates.
- **Exit Criteria:** Package search, update detection, storage breakdown, and dry-run/safe cleanup verified on host Linux with full unit test coverage for all distro parsers.

## Phase 6: Network Center, Integrated PTY Terminal, Automation & Optional AI
- **Goals:** Complete the remaining operational workbench modules so power users rarely need to leave NEXUS.
- **Deliverables:**
  - Network Center: `/sys/class/net` + `/proc/net` interface stats, IP/gateway/DNS resolution, active TCP/UDP socket table with owning PIDs, bounded safe `ping`/DNS diagnostics.
  - Integrated Terminal: real Linux PTY sessions via `portable-pty` wired to `@xterm/xterm` with fit/resize, multiple tabs, and clean session teardown.
  - Automation Center: SQLite-persisted scheduled/manual/threshold safe workflows (cache hygiene, update checks, service checks, approved tasks) with run history and audit logging.
  - Optional AI Assistant: disabled by default; clean adapter for local Ollama and user-configured OpenAI-compatible endpoints; explicit opt-in context attachment; strictly advisory action suggestions (never auto-executed).
- **Exit Criteria:** Interactive PTY shell verified end-to-end; automation run records persisted; network sockets & AI disabled/opt-in paths unit tested.

## Phase 7: Studio-Grade Desktop Frontend (All 12 Modules)
- **Goals:** Deliver a calm, dense, commercial-grade desktop interface faithful to `DESIGN_SYSTEM.md`.
- **Deliverables:**
  - Responsive desktop shell: refined collapsible sidebar, contextual top bar, global Command Palette (`Ctrl+K`), Dark & Light theme switcher, configurable Accent Color system.
  - Complete views for all 12 modules: Overview/Monitor, Software Library (with slide-over detail drawer & uninstall planner modal), Downloaded Installers, System Packages, Package Center, Storage Accounting & Cleanup, Process Manager, Service Manager, Network Center, Integrated Terminal (`xterm.js`), Automation Center, Optional AI Assistant, and Settings.
  - Virtualized tables (`@tanstack/react-virtual`), crisp tabular-nums sparklines/charts, safe confirmation dialogs displaying exact command previews, toast notifications, loading skeletons, and honest empty/unsupported states.
- **Exit Criteria:** Zero TypeScript errors, clean production Vite build, Vitest UI component & hook tests passing, visual verification across Dark/Light themes and window sizes (960px–2560px).

## Phase 8: Security Hardening & Performance Optimization
- **Goals:** Audit every privilege boundary, validate performance targets, and eliminate UI or backend bottlenecks.
- **Deliverables:**
  - Full security audit across all Tauri commands, path handlers, `pkexec` invocations, PTY environment sanitization, and AI prompt/redaction boundaries.
  - Adaptive polling validation (window focus/blur/visibility hooks driving `set_monitoring_mode`).
  - Memory & CPU profiling confirming idle RSS and CPU targets, bounded SQLite retention pruning, and zero resource/file-descriptor leaks on terminal close or rapid tab switching.
- **Exit Criteria:** Security review checklist 100% green; benchmark measurements recorded in `PROJECT_STATUS.md`.

## Phase 9: Comprehensive QA & Live Linux Verification
- **Goals:** Prove end-to-end stability with automated test suites and real-world desktop runtime checks.
- **Deliverables:**
  - Rust unit & integration test suite (`cargo test` covering parsers, deduplication, security guards, SQLite migrations, telemetry readers).
  - Frontend unit & contract parity test suite (`vitest` verifying Rust↔TS IPC shapes, formatters, components, error handling).
  - `cargo clippy -- -D warnings` clean pass and `tsc --noEmit` strict check.
  - Live Tauri desktop binary build (`cargo build --release` / `tauri build`) and smoke testing on the host Linux environment.
- **Exit Criteria:** 100% passing automated tests, zero compiler/clippy/TypeScript warnings, verified runnable release binary.

## Phase 10: Linux Packaging, Branded Assets & v0.1.0 Release Readiness
- **Goals:** Package NEXUS cleanly for major Linux ecosystems and finalize public open-source documentation.
- **Deliverables:**
  - Final branded PNG/ICO icons promoted from `assets/branding/icons/` into `src-tauri/icons/`.
  - Linux distribution packaging artifacts: Arch Linux `PKGBUILD`, `.desktop` file validated with `desktop-file-validate`, AppStream metainfo XML, Polkit policy notes, Tauri bundle configs (`.deb`, `.rpm`, AppImage).
  - Production `README.md` with accurate build instructions, verified screenshots/architecture overview, and CI workflow (`.github/workflows/ci.yml`) matching real verified commands.
  - Clean release commit history and updated `CHANGELOG.md` & `PROJECT_STATUS.md`.
- **Exit Criteria:** Verified packages/builds, clean git tree, all release verification gates documented and passing.
