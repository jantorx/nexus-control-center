# Project NEXUS — Performance & Footprint Report

**Measured:** 2026-12-27 (`15:24:40Z`)  
**Profiler:** [`scripts/profile_nexus.py`](scripts/profile_nexus.py) (reproducible, non-destructive; isolated temp SQLite WAL database)  
**Build profile:** `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = true` (`cargo build --release` finished in `2m 17s`; `vite build` finished in `1.68s`)

---

## 1. Host & Measurement Environment

| Property | Measured Value |
|---|---|
| OS / Kernel | CachyOS Linux `7.4.0-6-cachyos` (`x86_64`, `glibc 2.44`) |
| CPU | AMD Ryzen 5 7500F 6-Core Processor (`6C / 12T`) |
| RAM | `15 GiB` total (`15 GiB` swap) |
| GPU | AMD Radeon RX 7600 (Navi 33) |
| Installed Packages | `1,554` `pacman` packages (`82` deduplicated desktop apps discovered) |
| Sandbox Limitations | PID namespace exposes `16` processes; network namespace is `disconnected` (`0` sockets); `DISPLAY` and `XDG_RUNTIME_DIR` are unset (Wayland/GTK display unavailable inside sandbox) |

All backend numbers below were measured directly on this host against compiled release `nexus_lib`. No numbers are estimated or mocked.

---

## 2. Executive Scorecard vs Engineering Targets

Budget definitions from [`ARCHITECTURE.md §8`](ARCHITECTURE.md):

| Metric | Target | Measured | Status |
|---|---|---|---|
| Release binary size | ~10–20 MB (`TECHNICAL_DECISIONS.md` ADR-001) | **`15.86 MB`** (`15,859,336 B`, stripped) | **PASS** |
| Initial frontend payload (`index` JS + CSS + HTML) | Lightweight lazy-loaded shell | **`239.56 KiB`** raw / **`72.27 KiB`** gzip-9 | **PASS** |
| Backend idle CPU (1 Hz polling + SQLite WAL insert) | `< 1.0%` single core (non-telemetry) / `< 2.5%` (active monitor) | **`0.333%`** of 1 core (`0.028%` of 12T) | **PASS** |
| 30s sustained memory stability (leak check) | Zero steady-state growth | **`0 KiB` `VmRSS` delta**, **`0 KiB` PSS delta** (`VmHWM` flat at `25.20 MiB`) | **PASS** |
| Headless Rust backend footprint (post-inventory) | Low native baseline | **`25.20 MiB` RSS / `22.71 MiB` PSS** (`5.43 MiB` pre-scan) | **PASS** |
| Warm software library / storage overview | Sub-millisecond cached response | **`0.052 ms`** (library) / **`0.0024 ms`** (storage) | **PASS** |
| Full desktop GUI idle RAM (`< 120 MB` target) | `< 110–140 MB` RSS (`main` + WebKitGTK children) | **Not measured** (sandbox lacks GTK/Wayland socket) | **UNVERIFIED** |
| Cold desktop GUI startup (`< 1.2s` launch) | `< 1,200 ms` first paint + `HostInfo` | **Not measured** (backend `get_host_info` = `0.75 ms`) | **UNVERIFIED** |

> **Honest Disclosure:** Because the build sandbox lacks `DISPLAY`/`XDG_RUNTIME_DIR`, the desktop GUI probe exited at `gtk::rt::init` (code `101`) before spawning `WebKitWebProcess` or `WebKitNetworkProcess`. The `< 120 MB` desktop idle RAM target is **explicitly marked UNVERIFIED** and is not claimed met. See [§6](#6-desktop-process-tree-probe--webkitgtk-context) for exact verification steps on a live Wayland/X11 session.

---

## 3. Release Artifact & Frontend Bundle Sizes

### Rust Release Binary (`src-tauri/target/release/nexus-control-center`)

| Metric | Value |
|---|---|
| File size (stripped) | `15,859,336 B` (`15.12 MiB` / `15.86 MB`) |
| ELF `.text` / `.data` / `.bss` | `15,436,928 B` / `417,600 B` / `18,184 B` |
| Dynamically linked shared libs | `150` (`ldd`) |
| Key runtime libs | `libwebkit2gtk-4.1.so.0`, `libgtk-3.so.0`, `libjavascriptcoregtk-4.1.so.0`, `libsoup-3.0.so.0`, `libgdk-3.so.0`, `libglib-2.0.so.0`, `libwayland-{client,cursor,egl,server}.so.0` |

### Frontend Production Bundle (`dist/`)

Sizes measured with Python `gzip.compress(..., compresslevel=9)` (`vite build` reports slightly higher decimal kB due to header/compression settings).

| Bundle / Chunk | Raw Bytes | Raw (KiB) | Gzip-9 Bytes | Gzip-9 (KiB) | Loading |
|---|---:|---:|---:|---:|---|
| `assets/TerminalView-CSXxrlo4.js` (xterm.js) | 298,179 | 291.19 | 74,736 | 72.98 | Lazy |
| `assets/index-1jz2nGVW.js` (app shell + React) | 211,743 | 206.78 | 66,327 | 64.77 | Initial |
| `assets/VirtualizedTable-CWWzb6-j.js` | 50,863 | 49.67 | 15,226 | 14.87 | Lazy |
| `assets/index-DxYkLyH8.css` | 33,014 | 32.24 | 7,324 | 7.15 | Initial |
| `assets/SoftwareLibraryView-DFbs3KUb.js` | 20,443 | 19.96 | 6,651 | 6.50 | Lazy |
| `assets/SettingsView-B_4AUuSG.js` | 18,411 | 17.98 | 5,471 | 5.34 | Lazy |
| `assets/OverviewView-CRNAtpSX.js` | 17,860 | 17.44 | 4,756 | 4.64 | Lazy |
| `assets/PackagesView-DVphPHxI.js` | 17,342 | 16.94 | 5,314 | 5.19 | Lazy |
| `assets/AutomationView-CE_6wgEC.js` | 14,846 | 14.50 | 4,819 | 4.71 | Lazy |
| `assets/ProcessesView-BtQpO1N7.js` | 14,691 | 14.35 | 5,430 | 5.30 | Lazy |
| `assets/StorageView-BzG9mDa0.js` | 12,009 | 11.73 | 4,161 | 4.06 | Lazy |
| `assets/NetworkView-DfPoq2T-.js` | 11,667 | 11.39 | 3,916 | 3.82 | Lazy |
| `assets/DownloadsView-CbHiKPce.js` | 11,572 | 11.30 | 4,123 | 4.03 | Lazy |
| `assets/ServicesView-BIkpJyXt.js` | 11,533 | 11.26 | 4,226 | 4.13 | Lazy |
| `index.html` + 17 small shared/icon chunks | 45,483 | 44.42 | 15,965 | 15.59 | Mixed |
| **Initial Shell (`index.html` + `index` JS/CSS)** | **245,311** | **239.56** | **74,007** | **72.27** | Boot |
| **Total `dist/` (32 files)** | **781,656** | **763.34** | **228,439** | **223.08** | All routes |

Code splitting keeps `TerminalView` (`291.19 KiB` raw, `38%` of total `dist/`) completely off the initial boot path.

---

## 4. Real Rust Backend Latency Benchmarks

Run via temporary release harness crate linked directly against `nexus_lib` (reusing `src-tauri/target/release`). Warm iterations: `n = 10` (`n = 3` for `scan_cleanup_candidates`).

| Function | Cold (ms) | Warm Median (ms) | Warm P95 (ms) | Min / Max (ms) | JSON Payload | Measured Scope / Notes |
|---|---:|---:|---:|---:|---:|---|
| `get_host_info` | `0.75` | `0.47` | `0.73` | `0.44 / 0.73` | `467 B` | Ryzen 5 7500F, CachyOS, kernel `7.4.0-6` |
| `collect_metrics_snapshot` | `115.40` | `26.42` | `36.40` | `23.92 / 36.40` | `3,761 B` | 1 GPU, 2 disks, 5 mounts, 13 temps; cold includes intentional `80 ms` first-delta sleep (`metrics.rs:298`) |
| `list_processes` | `63.01` | `1.98` | `2.15` | `1.83 / 2.15` | `7,377 B` | **16 PIDs visible** in sandbox PID namespace (host desktops with 250–400 PIDs will scale roughly linearly) |
| `get_software_library` | `398.22` | `0.052` *(cached)* | `0.108` | `0.037 / 0.108` | `103,067 B` | `82` apps (`74` pacman, `6` flatpak, `2` desktop; `7.82 GB` footprint); uncached rescan = `424.66 ms` |
| `get_storage_overview` | `144.47` | `0.0024` *(cached)* | `0.0050` | `0.0020 / 0.0050` | `7,883 B` | `5` mounts, `10` categories, `20` top consumers (`42.85 GB` accounted); uncached rescan = `133.51 ms` |
| `scan_cleanup_candidates` | `416.55` | `414.92` | `415.66` | `414.19 / 415.66` | `2,063 B` | `4` candidates (`4.47 GB` total / `4.19 GB` safe; includes `paccache -dk2` dry-run + bounded walks) |
| `get_network_overview` | `38.99` | `29.04` | `29.39` | `28.74 / 29.39` | `1,931 B` | `6` interfaces, `0` sockets (`disconnected` in sandbox netns) |

> **IPC Payload Note:** `get_software_library` produces the largest payload (`103.1 KiB` JSON for 82 apps), well within Tauri IPC limits and TTL-cached for `0.052 ms` repeat reads. All telemetry ticks are compact (`3.76 KiB` JSON).

---

## 5. 30-Second Sustained 1 Hz Polling Stability

Simulates the real background monitor tick (`collect_metrics_snapshot` → `snapshot_to_history_point` → `persist_metrics_point` into a temp SQLite WAL file DB + `state.latest_metrics` update) after 2 warmup ticks.

| Metric | Value |
|---|---|
| Duration / Ticks | `30.000 s` / `30` ticks (`1 Hz`) |
| Tick wall-clock latency | min `27.91 ms`, median `39.05 ms`, mean `44.12 ms`, p95 `80.44 ms`, max `81.50 ms` |
| CPU time consumed | `0.10 s` across `30.000 s` wall (`3.3 ms` CPU/tick avg) |
| Average CPU% (1 core / 12T) | **`0.333%` of 1 core** / **`0.028%` of 12 logical cores** |
| Pre-scan baseline memory | `5,556 KiB` (`5.43 MiB`) `VmRSS` / `3,132 KiB` (`3.06 MiB`) `PSS` |
| Polling `VmRSS` start → end | `25,804 KiB` (`25.20 MiB`) → `25,804 KiB` (`25.20 MiB`) (**delta: `0 KiB`**) |
| Polling `VmHWM` (peak RSS) | `25,804 KiB` (`25.20 MiB`) flat across all 30 samples |
| Polling `PSS` start → end | `23,254 KiB` (`22.71 MiB`) → `23,254 KiB` (`22.71 MiB`) (**delta: `0 KiB`**) |
| `Private_Dirty` / `Private_Clean` | `23,228 → 19,980 KiB` / `0 → 3,248 KiB` (kernel reclaimed clean pages; PSS unchanged) |
| `Shared_Clean` | `2,576 KiB` (`2.52 MiB`) |
| SQLite main `.db` file | `4,096 B` (WAL mode holds recent frames in `-wal` until checkpoint) |

---

## 6. Desktop Process-Tree Probe & WebKitGTK Context

Running `python3 scripts/profile_nexus.py --desktop-probe-secs 18` launched `src-tauri/target/release/nexus-control-center` with isolated `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, and `XDG_CACHE_HOME`:

| Field | Measured Result |
|---|---|
| `DISPLAY` / `XDG_RUNTIME_DIR` | `None` / `None` (`WAYLAND_DISPLAY="wayland-1"` present, socket inaccessible in sandbox) |
| Exit status / elapsed | Code `101` after `1.0 s` |
| Failure | `tao-0.38.0` panicked: `Failed to initialize GTK` (`gtk::rt::init`) |
| Pre-GTK process footprint | `6,656 KiB` (`6.50 MiB`) `VmRSS` / `2,068 KiB` (`2.02 MiB`) `PSS` (1 process) |
| WebKit child processes spawned | None (exited before window/webview creation) |

### WebKitGTK Architectural Context (Qualitative, Not Measured Here)

On a live Wayland/X11 Linux desktop, Tauri 2 runs a multi-process `webkit2gtk-4.1` tree:
1. **`nexus-control-center`** (Rust + GTK3 + SQLite): backend runtime (`~25 MiB` RSS post-inventory in headless measurement).
2. **`WebKitNetworkProcess`**: HTTP/custom-protocol IPC handler.
3. **`WebKitWebProcess`**: JavaScriptCore + DOM/CSS/layout engine for the active React SPA (`dist/` shell is `72 KiB` gz).
4. **Shared libraries (`150` libs)**: Because `libwebkit2gtk-4.1`, `libgtk-3`, and `libjavascriptcoregtk-4.1` are system-shared, **summed `VmRSS` across processes double-counts shared pages**; **`PSS` (`smaps_rollup`)** is the accurate metric for true incremental RAM cost.

### Live Desktop Verification Command

Run on a real Wayland/X11 desktop session (no source modifications required):

```bash
python3 scripts/profile_nexus.py --desktop-probe-secs 20 --skip-rust-bench --json /tmp/nexus_desktop_profile.json
```

---

## 7. Grounded Optimization Opportunities

1. **Reduce warm `collect_metrics_snapshot` wall latency (`26.4 ms` median, `80.4 ms` p95 tick vs `3.3 ms` CPU/tick):** The wide gap between wall-clock time (`26–80 ms`) and CPU time (`3.3 ms`/tick) indicates blocking kernel/sysfs I/O waits (likely AMD Navi 33 `amdgpu` hwmon/DRM reads or `/proc/mounts` `statvfs` scans). Profile per-subsystem durations inside `metrics.rs` and consider throttling slower fields (mounts/GPU metadata) to every 3–5 ticks.
2. **Cache `scan_cleanup_candidates` (`415 ms` per call):** Unlike `get_software_library` (`0.052 ms` warm) and `get_storage_overview` (`0.0024 ms` warm), `scan_cleanup_candidates` has no short TTL cache and re-runs `paccache -dk2` + bounded walks every call. Adding a 30–60s cache (invalidated after `execute_cleanup`) would eliminate repeat stalls when switching tabs.
3. **Keep `list_processes` benchmarked on a full desktop host:** Re-run `scripts/profile_nexus.py` outside the PID-namespaced sandbox to capture real 250–400 process scaling.
4. **Frontend shell already well optimized:** `TerminalView` (xterm.js, `291 KiB` raw) and `VirtualizedTable` (`50 KiB` raw) are already split cleanly out of initial boot (`72 KiB` gz). No urgent bundle-size action required.
