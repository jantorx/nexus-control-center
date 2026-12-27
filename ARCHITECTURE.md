# NEXUS — System Architecture

> **Product:** NEXUS — Linux Control Center  
> **Application ID:** `io.github.nexuslinux.nexus`  
> **Stack:** Rust (2021) · Tauri 2 · React 18 · TypeScript 5 · Vite · Tailwind CSS · SQLite (`rusqlite` bundled)

---

## 1. Architectural Vision & Core Invariants

NEXUS is a unified, native-performance Linux desktop control center designed to replace fragmented system monitors, package frontends, AppImage managers, disk cleaners, and service GUIs with a single, cohesive, studio-grade desktop application.

Every subsystem enforces five non-negotiable architectural invariants:

1. **Honest System Truth:** Telemetry, package states, disk usage, and service statuses are read directly from the Linux kernel (`/proc`, `/sys`), `systemd`, and installed package managers. NEXUS never fabricates mock metrics or hides missing capabilities; unavailable hardware sensors or tools report explicit `null`/unsupported states.
2. **Zero Shell Interpolation:** All OS commands (including `pkexec` privileged calls) execute strictly via `std::process::Command` with explicit argument vectors (`argv`). No user-supplied or discovered string is ever interpolated into `sh -c`.
3. **Adaptive Low Overhead:** Background resource usage is strictly budgeted. Telemetry polling automatically adapts to the active view and window visibility, suspending high-frequency sampling when minimized or unfocused.
4. **Strict Module Boundaries:** Backend domains (`core`, `system`, `software`, `security`) and frontend modules communicate through strongly typed, 1:1 mirrored Serde/TypeScript contracts using `camelCase` JSON serialization.
5. **Local-First Privacy:** Zero third-party telemetry, analytics, or external network calls by default. The optional AI Assistant is disabled until explicitly configured by the user and never executes system actions automatically.

---

## 2. System Context Diagram

```mermaid
flowchart TB
    subgraph UI["Frontend WebView (React + TypeScript + Vite + Tailwind)"]
        Shell["App Shell & Navigation (12 Modules)"]
        Store["Client State & Event Subscriptions"]
        Bridge["Typed IPC Client (src/lib/tauri.ts)"]
        XTerm["Integrated Terminal (@xterm/xterm)"]
    end

    subgraph IPC["Tauri 2 IPC & Event Bus (Least-Privilege Capabilities)"]
        Cmds["#[tauri::command] Layer (commands/core, system, software)"]
        Events["Typed Push Events (nexus://*)"]
    end

    subgraph Security["Security & Policy Gate (src-tauri/src/security/)"]
        Validator["Input & Path Validators"]
        SafeRunner["SafeCommandRunner (argv-only + pkexec)"]
        Guard["Essential Package & Destructive Action Guards"]
        Audit["Audit Logger"]
    end

    subgraph Domains["Rust Backend Domain Services"]
        Core["core/: SQLite, Settings, Monitor Scheduler, PTY, Automation, AI"]
        System["system/: /proc, /sys, GPU, Processes, systemd, Network"]
        Software["software/: Unified Library, Installers, Pkg Managers, Storage/Cleanup"]
    end

    subgraph OS["Host Linux Operating System"]
        Kernel["/proc · /sys · /dev · netlink/ss"]
        Systemd["systemctl · journalctl"]
        PkgMgrs["pacman / paru / yay / apt / dnf / flatpak / snap"]
        FS["XDG Dirs · ~/.local/share/applications · ~/Downloads"]
        PTY["Linux PTY (/dev/ptmx)"]
        DB["SQLite WAL (~/.local/share/nexus/nexus.db)"]
    end

    Shell --> Store --> Bridge
    XTerm --> Bridge
    Bridge <--> Cmds
    Events --> Store
    Events --> XTerm

    Cmds --> Security
    Cmds --> Core
    Cmds --> System
    Cmds --> Software

    Core --> DB
    Core --> PTY
    Core --> Events
    System --> Kernel
    System --> Systemd
    Software --> PkgMgrs
    Software --> FS
    Software --> SafeRunner
    System --> SafeRunner
    Core --> SafeRunner
    SafeRunner --> Audit --> DB
```

---

## 3. Repository & Module Ownership Map

The codebase is explicitly partitioned to allow concurrent multi-engineer development with zero file collisions.

| Path / Module | Owner Role | Responsibilities |
|---|---|---|
| `ARCHITECTURE.md`, `ROADMAP.md`, `TODO.md`, `PROJECT_STATUS.md`, `TECHNICAL_DECISIONS.md` | Chief Architect | Architecture specification, ADRs, roadmap, living status |
| `COMPETITIVE_ANALYSIS.md`, `DESIGN_SYSTEM.md` | Research & Design Lead | Market benchmarking, design tokens, visual specs |
| `src-tauri/src/models/{core,system,software}.rs` & `src/types/{core,system,software}.ts` | Chief Architect (shared contract) | Exact 1:1 Rust Serde ↔ TypeScript IPC contract definitions |
| `src-tauri/src/error.rs`, `src-tauri/src/state.rs`, `src-tauri/src/lib.rs` | Chief Architect | Error envelope, `AppState` concurrency locks, Tauri bootstrap |
| `src-tauri/src/security/` | Security Engineer | Input validators, path canonicalizers, `SafeCommandRunner`, Polkit wrappers, essential-package blocklists, redaction |
| `src-tauri/src/core/` & `src-tauri/src/commands/core.rs` | Rust Core Engineer | SQLite migrations/DAO, settings persistence, adaptive monitor loop, PTY terminal sessions, automation scheduler, optional AI client |
| `src-tauri/src/system/` & `src-tauri/src/commands/system.rs` | Linux Systems Engineer | Host info, `/proc` & `/sys` CPU/RAM/GPU/disk/temp/battery readers, process manager, `systemd` service & journald manager, network/socket inspection |
| `src-tauri/src/software/` & `src-tauri/src/commands/software.rs` | Package & Storage Engineer | Deduplicated Software Library, Downloaded Installers scanner, multi-distro Package Center, Storage Accounting, Safe Cleanup & Uninstall planners |
| `src/` (components, pages, hooks, styles, stores) | UI Studio Engineer | Complete 12-module desktop UI implementing `DESIGN_SYSTEM.md`, virtualized tables, canvas/SVG charts, xterm.js terminal, Command Palette |
| `LICENSE`, `.github/`, `assets/branding/`, `packaging/`, `README.md` | DevOps & Packaging Engineer | Open-source governance, branding assets, CI workflows, PKGBUILD / `.deb` / `.rpm` / AppImage packaging |

---

## 4. State Management & Concurrency Model (`AppState`)

`src-tauri/src/state.rs` manages shared runtime state via fine-grained synchronization primitives to prevent lock contention between live telemetry and long-running package operations:

- `db: Arc<Mutex<Option<rusqlite::Connection>>>` — SQLite connection initialized in WAL mode with `busy_timeout = 5000ms`. (Heavy queries run via `tokio::task::spawn_blocking`.)
- `settings: Arc<RwLock<AppSettings>>` — Read-optimized in-memory cache synchronized with SQLite on update.
- `monitoring: Arc<Mutex<MonitoringController>>` — Tracks polling mode (`Active`, `Background`, `Paused`), interval ms, focus state, and cancellation handle for the background sampling loop.
- `package_op_lock: Arc<tokio::sync::Mutex<()>>` — Serializes mutating package manager transactions (`install`, `remove`, `upgrade`, `cleanup`) so `pacman`/`apt`/`dnf` lockfiles are never raced.
- `uninstall_plans` / `cleanup_plans` / `package_plans: Arc<RwLock<HashMap<String, CachedPlan>>>` — Cryptographic/deterministic plan hashes stored briefly in memory so execution commands verify the user explicitly confirmed the exact previewed plan.
- `terminals: Arc<Mutex<HashMap<String, PtySessionHandle>>>` — Active `portable-pty` writer/master handles keyed by session UUID.
- `latest_metrics: Arc<RwLock<Option<SystemMetricsSnapshot>>>` — Most recent telemetry sample for instant view hydration.

---

## 5. SQLite Persistence Schema

Database location: `$XDG_DATA_HOME/nexus/nexus.db` (fallback `~/.local/share/nexus/nexus.db`).
Pragmas enforced on open:
- `PRAGMA journal_mode = WAL;`
- `PRAGMA synchronous = NORMAL;`
- `PRAGMA foreign_keys = ON;`
- `PRAGMA busy_timeout = 5000;`
- `PRAGMA temp_store = MEMORY;`

```sql
-- Schema migration tracking
CREATE TABLE IF NOT EXISTS schema_migrations (
    version         INTEGER PRIMARY KEY,
    name            TEXT NOT NULL,
    applied_at      INTEGER NOT NULL
);

-- Key-value application settings (JSON values)
CREATE TABLE IF NOT EXISTS settings (
    key             TEXT PRIMARY KEY,
    value_json      TEXT NOT NULL,
    updated_at      INTEGER NOT NULL
);

-- Rolling telemetry history (default retention: 24h at 5s-60s resolution, pruned hourly)
CREATE TABLE IF NOT EXISTS metrics_samples (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    timestamp_ms    INTEGER NOT NULL,
    cpu_percent     REAL NOT NULL,
    mem_used_bytes  INTEGER NOT NULL,
    mem_total_bytes INTEGER NOT NULL,
    swap_used_bytes INTEGER NOT NULL,
    gpu_percent     REAL,
    disk_read_bps   INTEGER NOT NULL,
    disk_write_bps  INTEGER NOT NULL,
    net_rx_bps      INTEGER NOT NULL,
    net_tx_bps      INTEGER NOT NULL,
    max_temp_c      REAL
);
CREATE INDEX IF NOT EXISTS idx_metrics_samples_ts ON metrics_samples(timestamp_ms);

-- Software library metadata & launch tracking
CREATE TABLE IF NOT EXISTS software_usage (
    canonical_id        TEXT PRIMARY KEY,
    launch_count        INTEGER NOT NULL DEFAULT 0,
    last_launched_epoch INTEGER,
    pinned              INTEGER NOT NULL DEFAULT 0,
    notes               TEXT
);

-- Automation task definitions
CREATE TABLE IF NOT EXISTS automation_tasks (
    id                  TEXT PRIMARY KEY,
    name                TEXT NOT NULL,
    description         TEXT NOT NULL DEFAULT '',
    enabled             INTEGER NOT NULL DEFAULT 1,
    trigger_json        TEXT NOT NULL,
    action_json         TEXT NOT NULL,
    requires_elevation  INTEGER NOT NULL DEFAULT 0,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL,
    last_run_at         INTEGER,
    last_status         TEXT
);

-- Automation execution history
CREATE TABLE IF NOT EXISTS automation_runs (
    id              TEXT PRIMARY KEY,
    task_id         TEXT NOT NULL REFERENCES automation_tasks(id) ON DELETE CASCADE,
    started_at      INTEGER NOT NULL,
    finished_at     INTEGER,
    status          TEXT NOT NULL, -- 'running' | 'succeeded' | 'failed' | 'cancelled'
    summary         TEXT NOT NULL DEFAULT '',
    output_log      TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_automation_runs_task ON automation_runs(task_id, started_at DESC);

-- Security & operational audit log (append-only, redacted)
CREATE TABLE IF NOT EXISTS audit_log (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    timestamp_ms    INTEGER NOT NULL,
    module          TEXT NOT NULL,
    action          TEXT NOT NULL,
    target          TEXT NOT NULL,
    elevated        INTEGER NOT NULL DEFAULT 0,
    outcome         TEXT NOT NULL, -- 'success' | 'denied' | 'failed'
    detail          TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_audit_log_ts ON audit_log(timestamp_ms DESC);

-- Optional AI Assistant conversation history (only written if AI enabled)
CREATE TABLE IF NOT EXISTS ai_messages (
    id              TEXT PRIMARY KEY,
    session_id      TEXT NOT NULL,
    role            TEXT NOT NULL, -- 'user' | 'assistant' | 'system'
    content         TEXT NOT NULL,
    context_scope   TEXT,
    created_at      INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ai_messages_session ON ai_messages(session_id, created_at ASC);
```

---

## 6. IPC Command & Event Registry

All Tauri commands return `Result<T, NexusError>` where `NexusError` serializes as:
```json
{
  "code": "NOT_IMPLEMENTED | VALIDATION_FAILED | PERMISSION_DENIED | POLICY_BLOCKED | NOT_FOUND | CONFLICT | COMMAND_FAILED | IO_ERROR | DATABASE_ERROR | NETWORK_ERROR | PARSE_ERROR | TIMEOUT | CANCELLED | INTERNAL",
  "message": "Human-readable explanation",
  "details": "Optional technical context (redacted)",
  "recoverable": true
}
```

### 6.1 Core Commands (`src-tauri/src/commands/core.rs`)

| Command | Input | Output | Purpose |
|---|---|---|---|
| `get_app_bootstrap` | — | `AppBootstrapInfo` | App version, data dir, DB status, active capabilities, settings |
| `get_settings` | — | `AppSettings` | Read persisted settings |
| `update_settings` | `settings: AppSettings` | `AppSettings` | Validate, persist, and apply settings |
| `get_monitoring_state` | — | `MonitoringState` | Current polling mode & interval |
| `set_monitoring_mode` | `mode: PollingMode, activeModule: Option<String>` | `MonitoringState` | Adjust adaptive polling frequency |
| `get_metrics_history` | `query: MetricsHistoryQuery` | `Vec<MetricsHistoryPoint>` | Historical time-series samples from SQLite |
| `get_audit_log` | `limit: Option<u32>, module: Option<String>` | `Vec<AuditLogEntry>` | Recent audited actions |
| `terminal_spawn` | `request: TerminalSpawnRequest` | `TerminalSessionInfo` | Spawn PTY session with safe shell env |
| `terminal_write` | `request: TerminalWriteRequest` | `()` | Send UTF-8 input to PTY |
| `terminal_resize` | `request: TerminalResizeRequest` | `()` | Resize PTY columns/rows |
| `terminal_close` | `sessionId: String` | `()` | Terminate PTY cleanly |
| `terminal_list_sessions` | — | `Vec<TerminalSessionInfo>` | List active PTY sessions |
| `list_automation_tasks` | — | `Vec<AutomationTask>` | List configured automation tasks |
| `create_automation_task` | `request: CreateAutomationTaskRequest` | `AutomationTask` | Validate & save task |
| `update_automation_task` | `request: UpdateAutomationTaskRequest` | `AutomationTask` | Update task config or enabled flag |
| `delete_automation_task` | `taskId: String` | `()` | Delete task & cascade runs |
| `run_automation_task_now` | `taskId: String` | `AutomationRunRecord` | Trigger task manually |
| `list_automation_runs` | `taskId: Option<String>, limit: Option<u32>` | `Vec<AutomationRunRecord>` | Execution history |
| `get_ai_status` | — | `AiStatus` | Configured provider, reachability, enabled state |
| `ai_send_message` | `request: AiChatRequest` | `AiChatResponse` | Send prompt with explicit opt-in system context |
| `ai_list_messages` | `sessionId: String` | `Vec<AiChatMessage>` | Fetch conversation messages |
| `ai_clear_session` | `sessionId: String` | `()` | Wipe conversation history |
| `open_path_safely` | `path: String` | `()` | Open validated local path in file manager via `xdg-open` |

### 6.2 System Commands (`src-tauri/src/commands/system.rs`)

| Command | Input | Output | Purpose |
|---|---|---|---|
| `get_host_info` | — | `HostInfo` | Static & semi-static OS/kernel/DE/hardware/package-manager facts |
| `get_system_metrics` | — | `SystemMetricsSnapshot` | Immediate live CPU, RAM, GPU, disk I/O, mounts, net, temps, battery |
| `list_processes` | `filter: Option<String>, sortBy: Option<String>` | `ProcessListResponse` | Live process table from `/proc` |
| `get_process_detail` | `pid: i32` | `ProcessDetail` | Deep inspection for single PID |
| `send_process_signal` | `request: ProcessActionRequest` | `()` | SIGTERM / SIGKILL / SIGSTOP / SIGCONT with safety checks |
| `set_process_priority` | `request: ProcessPriorityRequest` | `()` | Adjust niceness (`renice`, elevates only if lowering nice) |
| `list_services` | `scope: ServiceScope` | `Vec<ServiceUnitInfo>` | System or user `systemd` service units |
| `get_service_detail` | `name: String, scope: ServiceScope` | `ServiceUnitDetail` | Unit dependencies, exec path, resource stats |
| `control_service` | `name: String, scope: ServiceScope, action: ServiceAction` | `ServiceUnitInfo` | Start/stop/restart/reload/enable/disable with Polkit for system scope |
| `get_service_logs` | `request: ServiceLogsRequest` | `ServiceLogsResponse` | Structured `journalctl` output for unit |
| `get_network_overview` | — | `NetworkOverview` | Interfaces, IPs, gateway, DNS, throughput |
| `list_network_connections` | `listeningOnly: Option<bool>` | `Vec<SocketConnection>` | Active TCP/UDP sockets & owning processes |
| `run_network_diagnostic` | `kind: String, target: String` | `NetworkDiagnosticResult` | Safe bounded `ping` or DNS lookup |

### 6.3 Software & Storage Commands (`src-tauri/src/commands/software.rs`)

| Command | Input | Output | Purpose |
|---|---|---|---|
| `get_software_library` | `forceRefresh: Option<bool>` | `SoftwareLibrarySnapshot` | Deduplicated cross-source app catalog |
| `get_software_detail` | `canonicalId: String` | `SoftwareAppDetail` | Storage breakdown, instances, paths, reverse deps |
| `launch_software` | `canonicalId: String, source: Option<SoftwareSource>` | `SoftwareLaunchResult` | Safe detached launch via desktop entry / binary |
| `plan_software_uninstall` | `canonicalId: String, source: SoftwareSource, packageId: String` | `UninstallPlan` | Preview exact command, impact, reverse deps, reclaimable space |
| `execute_software_uninstall` | `request: UninstallRequest` | `UninstallResult` | Execute verified uninstall plan |
| `scan_downloaded_installers` | `extraDirs: Option<Vec<String>>` | `InstallerScanResult` | Detect `.AppImage`, `.deb`, `.rpm`, `.pkg.tar.zst`, `.flatpakref` |
| `plan_installer_action` | `installerId: String, action: InstallerActionKind` | `InstallerActionPlan` | Preview AppImage integration, package install, or trash |
| `execute_installer_action` | `installerId: String, action: InstallerActionKind, planHash: String` | `PackageOperationResult` | Run verified installer action |
| `get_package_managers` | — | `Vec<PackageManagerStatus>` | Detect available native & universal managers |
| `search_packages` | `query: PackageSearchQuery` | `PackageSearchResult` | Search installed or repository packages |
| `check_package_updates` | `forceSync: Option<bool>` | `UpdateSummary` | Check pending updates across all active managers |
| `plan_package_operation` | `kind: PackageOperationKind, source: SoftwareSource, packages: Vec<String>` | `PackageOperationPlan` | Preview exact transaction command & warnings |
| `execute_package_operation` | `request: PackageOperationRequest` | `PackageOperationResult` | Execute serialized package operation with live progress events |
| `get_storage_overview` | `forceRefresh: Option<bool>` | `StorageOverview` | Transparent multi-layer disk accounting across mounts & categories |
| `scan_cleanup_candidates` | — | `CleanupScanResult` | Categorized, safety-labeled reclaimable items |
| `plan_cleanup` | `candidateIds: Vec<String>` | `CleanupPlan` | Compute exact cleanup commands & total space recovery |
| `execute_cleanup` | `planHash: String, candidateIds: Vec<String>` | `CleanupExecutionResult` | Execute verified cleanup safely |

### 6.4 Real-Time Push Events

| Event Name | Payload Type | Emitter |
|---|---|---|
| `nexus://metrics-tick` | `SystemMetricsSnapshot` | Monitor scheduler loop |
| `nexus://terminal-output` | `TerminalOutputEvent` | PTY reader thread |
| `nexus://terminal-exit` | `TerminalExitEvent` | PTY wait watcher |
| `nexus://pkg-progress` | `PackageOperationProgressEvent` | Package/Cleanup/Uninstall runner |
| `nexus://automation-event` | `AutomationRunRecord` | Automation scheduler |
| `nexus://alert` | `SystemAlert` | Threshold monitor |

---

## 7. Security Boundaries & Privilege Model

1. **WebView Isolation & Capabilities (`src-tauri/capabilities/default.json`):**
   - Strictly grants `core:default` (basic window/event/IPC plumbing).
   - `tauri-plugin-shell` is deliberately omitted; the WebView cannot spawn binaries directly.
   - Strict CSP configured in `tauri.conf.json` preventing remote script execution.
2. **Safe Command Execution (`src-tauri/src/security/`):**
   - Every external binary is resolved from an allowlisted set of absolute/known system binaries (`pacman`, `apt-get`, `dnf`, `flatpak`, `snap`, `systemctl`, `journalctl`, `pkexec`, `xdg-open`, `ping`, etc.).
   - All arguments pass strictly through `Command::args(&[...])`; flags like `--` separate options from positional targets so crafted filenames starting with `-` cannot inject flags.
   - Privileged actions invoke `pkexec <binary> <validated-args...>` so Linux Polkit displays a native OS authentication dialog. NEXUS never caches or asks for the user's sudo password inside the UI.
3. **Plan-Hash Confirmation Protocol:**
   - Destructive or privileged actions (`execute_software_uninstall`, `execute_package_operation`, `execute_cleanup`, `execute_installer_action`) require a two-phase flow: `plan_*` computes exact command previews, warnings, and a deterministic `planHash`; `execute_*` verifies the hash matches the cached plan before invoking anything.
4. **Essential System Protection:**
   - Core packages (`linux`, `systemd`, `glibc`, `bash`, `pacman`, `apt`, `dpkg`, `rpm`, `sudo`, `polkit`, `dbus`, `xorg-server`, `wayland`, etc.) and protected directories (`/`, `/boot`, `/etc`, `/usr`, `/var/lib/pacman`, `$HOME` root) are guarded against accidental removal or recursive cleanup.
5. **Sensitive Data Redaction:**
   - Audit logs, diagnostics, and optional AI context builders strip environment variables containing `TOKEN`, `SECRET`, `KEY`, `PASS`, `AUTH`, and redact API keys stored in settings.

---

## 8. Adaptive Polling & Performance Budget

| Operating State | Telemetry Interval | Process / Service Polling | Target CPU | Target RSS |
|---|---|---|---|---|
| **Monitor / Overview Focused** | 1,000 ms (configurable 500–5,000 ms) | On-demand (2,000 ms when Process view active) | < 2.5% single core | < 140 MB |
| **Non-Telemetry View Focused** (e.g. Software / Settings) | 3,000 ms (lightweight sidebar sparkline) | Paused | < 1.0% single core | < 130 MB |
| **Window Minimized / Unfocused** | Paused (SQLite sample optional every 15s) | Paused | < 0.2% | < 110 MB |
| **Cold Startup** | First paint + `HostInfo` hydrated | Lazy-loaded per route | — | < 1.2s launch |

Frontend rendering enforces `@tanstack/react-virtual` for any list exceeding 100 rows (System Packages, Processes, Services, Journal Logs) and uses lightweight SVG/Canvas sparklines with bounded ring buffers (max 120 points per metric series in memory).
