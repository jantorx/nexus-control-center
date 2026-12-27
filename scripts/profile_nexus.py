#!/usr/bin/env python3
"""Reproducible performance profiler for Project NEXUS.

Measures:
  1. Frontend `dist/` bundle and chunk sizes (raw + gzip-9).
  2. Release binary size, ELF section breakdown, and linked shared libraries.
  3. Real Rust backend latencies (cold & warm) via a temporary harness crate
     linked against `nexus_lib` (non-destructive; uses an isolated temp SQLite DB).
  4. 30-second sustained 1 Hz telemetry polling stability (VmRSS, PSS, VmHWM,
     average CPU% of 1 core and of all logical cores).
  5. Optional full desktop process-tree probe (main + WebKitWebProcess +
     WebKitNetworkProcess) with clean SIGTERM teardown.

Never modifies `src-tauri/src/**`, `src/**`, or user data in `~/.local/share/nexus`.
"""

from __future__ import annotations

import argparse
import gzip
import json
import os
import pathlib
import platform
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from typing import Any

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC_TAURI = REPO_ROOT / "src-tauri"
DIST_DIR = REPO_ROOT / "dist"
RELEASE_BIN = SRC_TAURI / "target" / "release" / "nexus-control-center"

BENCH_CARGO_TOML = """[package]
name = "nexus_perf_harness"
version = "0.1.0"
edition = "2021"

[dependencies]
nexus = {{ path = "{src_tauri}" }}
serde_json = "1"
chrono = "0.4"

[profile.release]
codegen-units = 1
lto = "thin"
opt-level = 3
strip = true
"""

BENCH_MAIN_RS = r"""use std::fs;
use std::time::{Duration, Instant};

use nexus_lib::core::db::{init_db_in_state, now_ms};
use nexus_lib::core::monitor::{persist_metrics_point, snapshot_to_history_point};
use nexus_lib::software::{cleanup, library, storage};
use nexus_lib::state::AppState;
use nexus_lib::system;
use serde_json::{json, Value};

fn read_proc_status_kb(key: &str) -> Option<u64> {
    let text = fs::read_to_string("/proc/self/status").ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(key) {
            let val = rest.trim().split_whitespace().next()?;
            return val.parse::<u64>().ok();
        }
    }
    None
}

fn read_smaps_rollup_kb() -> Value {
    let text = match fs::read_to_string("/proc/self/smaps_rollup") {
        Ok(t) => t,
        Err(_) => return Value::Null,
    };
    let mut rss = None;
    let mut pss = None;
    let mut private_clean = None;
    let mut private_dirty = None;
    let mut shared_clean = None;
    let mut shared_dirty = None;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(k) = parts.next() else { continue };
        let Some(v) = parts.next().and_then(|s| s.parse::<u64>().ok()) else { continue };
        match k {
            "Rss:" => rss = Some(v),
            "Pss:" => pss = Some(v),
            "Private_Clean:" => private_clean = Some(v),
            "Private_Dirty:" => private_dirty = Some(v),
            "Shared_Clean:" => shared_clean = Some(v),
            "Shared_Dirty:" => shared_dirty = Some(v),
            _ => {}
        }
    }
    json!({
        "rss_kib": rss,
        "pss_kib": pss,
        "private_clean_kib": private_clean,
        "private_dirty_kib": private_dirty,
        "shared_clean_kib": shared_clean,
        "shared_dirty_kib": shared_dirty,
    })
}

fn read_cpu_ticks() -> Option<u64> {
    let stat = fs::read_to_string("/proc/self/stat").ok()?;
    let rparen = stat.rfind(')')?;
    let fields: Vec<&str> = stat[rparen + 2..].split_whitespace().collect();
    // fields[0] = state (field 3), utime = field 14 -> idx 11, stime = field 15 -> idx 12
    let utime: u64 = fields.get(11)?.parse().ok()?;
    let stime: u64 = fields.get(12)?.parse().ok()?;
    Some(utime + stime)
}

fn stats_ms(samples: &[f64]) -> Value {
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = sorted.len();
    let mean = if n == 0 {
        0.0
    } else {
        sorted.iter().sum::<f64>() / (n as f64)
    };
    let median = if n == 0 {
        0.0
    } else if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    };
    let p95_idx = (((n as f64) * 0.95).ceil() as usize).saturating_sub(1);
    let p95 = if n == 0 { 0.0 } else { sorted[p95_idx.min(n - 1)] };
    json!({
        "n": n,
        "min_ms": sorted.first().copied().unwrap_or(0.0),
        "median_ms": median,
        "mean_ms": mean,
        "p95_ms": p95,
        "max_ms": sorted.last().copied().unwrap_or(0.0),
        "samples_ms": samples,
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let poll_secs: u64 = args
        .iter()
        .position(|a| a == "--poll-secs")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(30);
    let warm_iters: usize = args
        .iter()
        .position(|a| a == "--warm-iters")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);

    let clk_tck_hz: f64 = args
        .iter()
        .position(|a| a == "--clk-tck")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(100.0);

    let tmp_dir = std::env::temp_dir().join(format!("nexus_perf_{}", now_ms()));
    fs::create_dir_all(&tmp_dir).expect("create temp dir");
    let mut state = AppState::new();
    state.data_dir = tmp_dir.clone();
    state.db_path = tmp_dir.join("nexus_bench.db");
    init_db_in_state(&state).expect("init temp sqlite db");

    let baseline_rss_kib = read_proc_status_kb("VmRSS:");
    let baseline_smaps = read_smaps_rollup_kb();

    // 1. get_host_info (cold + warm)
    let t0 = Instant::now();
    let host = system::get_host_info().expect("get_host_info");
    let host_cold_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let host_payload_bytes = serde_json::to_vec(&host).map(|v| v.len()).unwrap_or(0);
    let mut host_warm = Vec::with_capacity(warm_iters);
    for _ in 0..warm_iters {
        let t = Instant::now();
        let _ = system::get_host_info().expect("get_host_info warm");
        host_warm.push(t.elapsed().as_secs_f64() * 1000.0);
    }

    // 2. collect_metrics_snapshot (cold + warm)
    let t0 = Instant::now();
    let snap = system::collect_metrics_snapshot().expect("collect_metrics_snapshot");
    let metrics_cold_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let metrics_payload_bytes = serde_json::to_vec(&snap).map(|v| v.len()).unwrap_or(0);
    let mut metrics_warm = Vec::with_capacity(warm_iters);
    for _ in 0..warm_iters {
        std::thread::sleep(Duration::from_millis(20));
        let t = Instant::now();
        let _ = system::collect_metrics_snapshot().expect("collect_metrics_snapshot warm");
        metrics_warm.push(t.elapsed().as_secs_f64() * 1000.0);
    }

    // 3. list_processes (cold + warm)
    let t0 = Instant::now();
    let procs = system::list_processes(None, Some("cpu".to_string())).expect("list_processes");
    let procs_cold_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let procs_payload_bytes = serde_json::to_vec(&procs).map(|v| v.len()).unwrap_or(0);
    let mut procs_warm = Vec::with_capacity(warm_iters);
    for _ in 0..warm_iters {
        let t = Instant::now();
        let _ = system::list_processes(None, Some("cpu".to_string())).expect("list_processes warm");
        procs_warm.push(t.elapsed().as_secs_f64() * 1000.0);
    }

    // 4. get_software_library (cold force_refresh=true, warm cached force_refresh=false, and uncached rescan)
    let t0 = Instant::now();
    let lib = library::get_software_library(&state, Some(true)).expect("get_software_library cold");
    let lib_cold_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let lib_payload_bytes = serde_json::to_vec(&lib).map(|v| v.len()).unwrap_or(0);
    let mut lib_warm_cached = Vec::with_capacity(warm_iters);
    for _ in 0..warm_iters {
        let t = Instant::now();
        let _ = library::get_software_library(&state, Some(false)).expect("get_software_library cached");
        lib_warm_cached.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let t_rescan = Instant::now();
    let _ = library::get_software_library(&state, Some(true)).expect("get_software_library rescan");
    let lib_warm_rescan_ms = t_rescan.elapsed().as_secs_f64() * 1000.0;

    // 5. get_storage_overview (cold force_refresh=true, warm cached force_refresh=false, and uncached rescan)
    let t0 = Instant::now();
    let stor = storage::get_storage_overview(&state, Some(true)).expect("get_storage_overview cold");
    let stor_cold_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let stor_payload_bytes = serde_json::to_vec(&stor).map(|v| v.len()).unwrap_or(0);
    let mut stor_warm_cached = Vec::with_capacity(warm_iters);
    for _ in 0..warm_iters {
        let t = Instant::now();
        let _ = storage::get_storage_overview(&state, Some(false)).expect("get_storage_overview cached");
        stor_warm_cached.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let t_rescan = Instant::now();
    let _ = storage::get_storage_overview(&state, Some(true)).expect("get_storage_overview rescan");
    let stor_warm_rescan_ms = t_rescan.elapsed().as_secs_f64() * 1000.0;

    // 6. scan_cleanup_candidates (cold + warm)
    let t0 = Instant::now();
    let cln = cleanup::scan_cleanup_candidates(&state).expect("scan_cleanup_candidates cold");
    let cln_cold_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let cln_payload_bytes = serde_json::to_vec(&cln).map(|v| v.len()).unwrap_or(0);
    let mut cln_warm = Vec::with_capacity(3);
    for _ in 0..3 {
        let t = Instant::now();
        let _ = cleanup::scan_cleanup_candidates(&state).expect("scan_cleanup_candidates warm");
        cln_warm.push(t.elapsed().as_secs_f64() * 1000.0);
    }

    // 7. get_network_overview (cold + warm)
    let t0 = Instant::now();
    let net = system::get_network_overview().expect("get_network_overview cold");
    let net_cold_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let net_payload_bytes = serde_json::to_vec(&net).map(|v| v.len()).unwrap_or(0);
    let mut net_warm = Vec::with_capacity(warm_iters);
    for _ in 0..warm_iters {
        let t = Instant::now();
        let _ = system::get_network_overview().expect("get_network_overview warm");
        net_warm.push(t.elapsed().as_secs_f64() * 1000.0);
    }

    // 8. Sustained polling stability test (1 Hz real tick: collect + persist SQLite WAL)
    // Run 2 warmup ticks first so lazy caches settle.
    for _ in 0..2 {
        let s = system::collect_metrics_snapshot().expect("warmup tick");
        let p = snapshot_to_history_point(&s);
        persist_metrics_point(&state, &p).expect("warmup persist");
    }

    let rss_start_kib = read_proc_status_kb("VmRSS:").unwrap_or(0);
    let hwm_start_kib = read_proc_status_kb("VmHWM:").unwrap_or(0);
    let smaps_start = read_smaps_rollup_kb();
    let ticks_start = read_cpu_ticks().unwrap_or(0);
    let loop_start = Instant::now();

    let mut rss_timeline = Vec::new();
    let mut tick_latencies_ms = Vec::new();
    let mut next_tick = loop_start;

    for sec in 0..poll_secs {
        let t_tick = Instant::now();
        let s = system::collect_metrics_snapshot().expect("poll tick");
        let p = snapshot_to_history_point(&s);
        persist_metrics_point(&state, &p).expect("poll persist");
        if let Ok(mut guard) = state.latest_metrics.write() {
            *guard = Some(s);
        }
        tick_latencies_ms.push(t_tick.elapsed().as_secs_f64() * 1000.0);

        let rss_now = read_proc_status_kb("VmRSS:").unwrap_or(0);
        let hwm_now = read_proc_status_kb("VmHWM:").unwrap_or(0);
        rss_timeline.push(json!({
            "sec": sec,
            "vm_rss_kib": rss_now,
            "vm_hwm_kib": hwm_now,
        }));

        next_tick += Duration::from_secs(1);
        let now = Instant::now();
        if next_tick > now {
            std::thread::sleep(next_tick - now);
        }
    }

    let wall_secs = loop_start.elapsed().as_secs_f64();
    let ticks_end = read_cpu_ticks().unwrap_or(0);
    let rss_end_kib = read_proc_status_kb("VmRSS:").unwrap_or(0);
    let hwm_end_kib = read_proc_status_kb("VmHWM:").unwrap_or(0);
    let smaps_end = read_smaps_rollup_kb();
    let cpu_secs = (ticks_end.saturating_sub(ticks_start) as f64) / clk_tck_hz;
    let cpu_pct_one_core = if wall_secs > 0.0 {
        (cpu_secs / wall_secs) * 100.0
    } else {
        0.0
    };

    let db_size_bytes = fs::metadata(&state.db_path).map(|m| m.len()).unwrap_or(0);
    let _ = fs::remove_dir_all(&tmp_dir);

    let out = json!({
        "baseline_process_memory": {
            "vm_rss_kib": baseline_rss_kib,
            "smaps_rollup": baseline_smaps,
        },
        "benchmarks": {
            "get_host_info": {
                "cold_ms": host_cold_ms,
                "warm": stats_ms(&host_warm),
                "payload_bytes": host_payload_bytes,
                "meta": {
                    "hostname": host.hostname,
                    "distro": host.distro_name,
                    "kernel": host.kernel_version,
                    "cpu_model": host.cpu_model,
                    "logical_cores": host.cpu_cores_logical,
                },
            },
            "collect_metrics_snapshot": {
                "cold_ms": metrics_cold_ms,
                "warm": stats_ms(&metrics_warm),
                "payload_bytes": metrics_payload_bytes,
                "meta": {
                    "gpus": snap.gpus.len(),
                    "disks": snap.disks.len(),
                    "mounts": snap.mounts.len(),
                    "networks": snap.networks.len(),
                    "temperatures": snap.temperatures.len(),
                    "process_count": snap.process_count,
                },
            },
            "list_processes": {
                "cold_ms": procs_cold_ms,
                "warm": stats_ms(&procs_warm),
                "payload_bytes": procs_payload_bytes,
                "meta": {
                    "total_count": procs.total_count,
                    "running_count": procs.running_count,
                    "sleeping_count": procs.sleeping_count,
                },
            },
            "get_software_library": {
                "cold_ms": lib_cold_ms,
                "warm_cached": stats_ms(&lib_warm_cached),
                "warm_uncached_rescan_ms": lib_warm_rescan_ms,
                "payload_bytes": lib_payload_bytes,
                "meta": {
                    "total_apps": lib.total_apps,
                    "total_instances": lib.total_instances,
                    "duplicates_merged": lib.duplicates_merged,
                    "total_footprint_bytes": lib.total_footprint_bytes,
                    "by_source_counts": lib.by_source_counts,
                },
            },
            "get_storage_overview": {
                "cold_ms": stor_cold_ms,
                "warm_cached": stats_ms(&stor_warm_cached),
                "warm_uncached_rescan_ms": stor_warm_rescan_ms,
                "payload_bytes": stor_payload_bytes,
                "meta": {
                    "mounts": stor.mounts.len(),
                    "categories": stor.categories.len(),
                    "top_consumers": stor.top_consumers.len(),
                    "total_accounted_bytes": stor.total_accounted_bytes,
                    "total_reclaimable_bytes": stor.total_reclaimable_bytes,
                },
            },
            "scan_cleanup_candidates": {
                "cold_ms": cln_cold_ms,
                "warm": stats_ms(&cln_warm),
                "payload_bytes": cln_payload_bytes,
                "meta": {
                    "candidate_count": cln.candidates.len(),
                    "total_reclaimable_bytes": cln.total_reclaimable_bytes,
                    "safe_reclaimable_bytes": cln.safe_reclaimable_bytes,
                },
            },
            "get_network_overview": {
                "cold_ms": net_cold_ms,
                "warm": stats_ms(&net_warm),
                "payload_bytes": net_payload_bytes,
                "meta": {
                    "interfaces": net.interfaces.len(),
                    "active_connections_count": net.active_connections_count,
                    "listening_ports_count": net.listening_ports_count,
                    "connectivity_state": net.connectivity_state,
                },
            },
        },
        "polling_stability": {
            "duration_secs": wall_secs,
            "ticks": poll_secs,
            "tick_latency": stats_ms(&tick_latencies_ms),
            "cpu_secs": cpu_secs,
            "cpu_pct_one_core": cpu_pct_one_core,
            "vm_rss_start_kib": rss_start_kib,
            "vm_rss_end_kib": rss_end_kib,
            "vm_rss_delta_kib": (rss_end_kib as i64) - (rss_start_kib as i64),
            "vm_hwm_start_kib": hwm_start_kib,
            "vm_hwm_end_kib": hwm_end_kib,
            "smaps_start": smaps_start,
            "smaps_end": smaps_end,
            "sqlite_db_bytes": db_size_bytes,
            "rss_timeline": rss_timeline,
        },
    });

    println!("{}", serde_json::to_string_pretty(&out).expect("serialize json"));
}
"""


def run_cmd(cmd: list[str], cwd: pathlib.Path | None = None, timeout: int = 30) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, cwd=cwd, text=True, capture_output=True, timeout=timeout)


def measure_dist() -> dict[str, Any]:
    if not DIST_DIR.is_dir():
        return {"present": False}
    files: list[dict[str, Any]] = []
    total_raw = 0
    total_gz = 0
    for p in sorted(DIST_DIR.rglob("*")):
        if not p.is_file():
            continue
        data = p.read_bytes()
        gz = gzip.compress(data, compresslevel=9)
        rel = str(p.relative_to(DIST_DIR))
        total_raw += len(data)
        total_gz += len(gz)
        files.append({"path": rel, "raw_bytes": len(data), "gzip_bytes": len(gz)})
    files.sort(key=lambda x: -x["raw_bytes"])
    return {
        "present": True,
        "file_count": len(files),
        "total_raw_bytes": total_raw,
        "total_gzip_bytes": total_gz,
        "files": files,
    }


def measure_binary() -> dict[str, Any]:
    if not RELEASE_BIN.is_file():
        return {"present": False, "path": str(RELEASE_BIN)}
    stat = RELEASE_BIN.stat()
    info: dict[str, Any] = {
        "present": True,
        "path": str(RELEASE_BIN),
        "size_bytes": stat.st_size,
    }
    if shutil.which("size"):
        res = run_cmd(["size", str(RELEASE_BIN)])
        if res.returncode == 0:
            info["elf_size_output"] = res.stdout.strip()
    if shutil.which("ldd"):
        res = run_cmd(["ldd", str(RELEASE_BIN)])
        if res.returncode == 0:
            libs = [line.strip() for line in res.stdout.splitlines() if line.strip()]
            info["shared_lib_count"] = len(libs)
            info["key_libs"] = [
                line for line in libs
                if any(k in line for k in ("webkit", "gtk-3", "javascriptcore", "soup", "glib-2", "gdk-3", "wayland"))
            ]
    return info


def count_host_pacman_packages() -> int | None:
    if not shutil.which("pacman"):
        return None
    res = run_cmd(["pacman", "-Qq"])
    if res.returncode != 0:
        return None
    return len([line for line in res.stdout.splitlines() if line.strip()])


def run_rust_bench(poll_secs: int, warm_iters: int) -> dict[str, Any]:
    tmp_root = pathlib.Path(tempfile.mkdtemp(prefix="nexus_perf_harness_"))
    bench_bin_path = SRC_TAURI / "target" / "release" / "nexus_perf_harness"
    try:
        (tmp_root / "src").mkdir()
        (tmp_root / "Cargo.toml").write_text(BENCH_CARGO_TOML.format(src_tauri=SRC_TAURI))
        (tmp_root / "src" / "main.rs").write_text(BENCH_MAIN_RS)

        env = os.environ.copy()
        env["CARGO_TARGET_DIR"] = str(SRC_TAURI / "target")
        build = subprocess.run(
            ["cargo", "build", "--release", "--offline"],
            cwd=tmp_root,
            env=env,
            text=True,
            capture_output=True,
            timeout=300,
        )
        if build.returncode != 0:
            # Retry without --offline in case Cargo needs cache metadata
            build = subprocess.run(
                ["cargo", "build", "--release"],
                cwd=tmp_root,
                env=env,
                text=True,
                capture_output=True,
                timeout=300,
            )
        if build.returncode != 0:
            return {"ok": False, "stage": "build", "stderr": build.stderr[-4000:]}

        run = subprocess.run(
            [
                str(bench_bin_path),
                "--poll-secs",
                str(poll_secs),
                "--warm-iters",
                str(warm_iters),
                "--clk-tck",
                str(os.sysconf("SC_CLK_TCK")),
            ],
            text=True,
            capture_output=True,
            timeout=max(120, poll_secs + 120),
        )
        if run.returncode != 0:
            return {"ok": False, "stage": "run", "stderr": run.stderr[-4000:]}
        data = json.loads(run.stdout)
        data["ok"] = True
        return data
    finally:
        shutil.rmtree(tmp_root, ignore_errors=True)
        # Keep src-tauri/target/release clean of the temporary harness binary.
        for extra in (bench_bin_path, bench_bin_path.with_suffix(".d")):
            if extra.exists():
                try:
                    extra.unlink()
                except OSError:
                    pass


def read_proc_tree(root_pid: int) -> list[int]:
    children_map: dict[int, list[int]] = {}
    for entry in pathlib.Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        pid = int(entry.name)
        try:
            stat = (entry / "stat").read_text()
            rparen = stat.rfind(")")
            fields = stat[rparen + 2:].split()
            ppid = int(fields[1])
            children_map.setdefault(ppid, []).append(pid)
        except OSError:
            continue
        except (ValueError, IndexError):
            continue
    seen: list[int] = []
    stack = [root_pid]
    while stack:
        cur = stack.pop()
        if cur in seen:
            continue
        if pathlib.Path(f"/proc/{cur}").exists():
            seen.append(cur)
            stack.extend(children_map.get(cur, []))
    return seen


def read_pid_metrics(pid: int) -> dict[str, Any] | None:
    pdir = pathlib.Path(f"/proc/{pid}")
    if not pdir.exists():
        return None
    try:
        comm = (pdir / "comm").read_text().strip()
        stat = (pdir / "stat").read_text()
        rparen = stat.rfind(")")
        fields = stat[rparen + 2:].split()
        utime = int(fields[11])
        stime = int(fields[12])
        rss_pages = int(fields[21])
        rss_kib = rss_pages * (os.sysconf("SC_PAGE_SIZE") // 1024)
        pss_kib = None
        private_dirty_kib = None
        rollup_rss_kib = None
        smaps_path = pdir / "smaps_rollup"
        if smaps_path.exists():
            for line in smaps_path.read_text().splitlines():
                parts = line.split()
                if len(parts) >= 2 and parts[1].isdigit():
                    val = int(parts[1])
                    if parts[0] == "Rss:":
                        rollup_rss_kib = val
                    elif parts[0] == "Pss:":
                        pss_kib = val
                    elif parts[0] == "Private_Dirty:":
                        private_dirty_kib = val
        return {
            "pid": pid,
            "comm": comm,
            "cpu_ticks": utime + stime,
            "vm_rss_kib": rollup_rss_kib if rollup_rss_kib is not None else rss_kib,
            "pss_kib": pss_kib,
            "private_dirty_kib": private_dirty_kib,
        }
    except (OSError, ValueError, IndexError):
        return None


def probe_desktop(duration_secs: int) -> dict[str, Any]:
    if not RELEASE_BIN.is_file():
        return {"ok": False, "reason": "release binary missing"}
    tmp_home = pathlib.Path(tempfile.mkdtemp(prefix="nexus_desktop_probe_"))
    env = os.environ.copy()
    env["XDG_DATA_HOME"] = str(tmp_home / "data")
    env["XDG_CONFIG_HOME"] = str(tmp_home / "config")
    env["XDG_CACHE_HOME"] = str(tmp_home / "cache")
    clk_tck = os.sysconf("SC_CLK_TCK")

    proc = subprocess.Popen(
        [str(RELEASE_BIN)],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    t_start = time.monotonic()
    samples: list[dict[str, Any]] = []
    start_ticks: dict[int, int] = {}
    end_ticks: dict[int, int] = {}
    exited_early = False

    try:
        while time.monotonic() - t_start < duration_secs:
            if proc.poll() is not None:
                exited_early = True
                break
            elapsed = time.monotonic() - t_start
            pids = read_proc_tree(proc.pid)
            procs_info = []
            for pid in pids:
                m = read_pid_metrics(pid)
                if m is not None:
                    procs_info.append(m)
                    if elapsed >= 3.0 and pid not in start_ticks:
                        start_ticks[pid] = m["cpu_ticks"]
                    end_ticks[pid] = m["cpu_ticks"]
            if procs_info:
                samples.append({
                    "elapsed_s": round(elapsed, 2),
                    "total_rss_kib": sum(p["vm_rss_kib"] for p in procs_info),
                    "total_pss_kib": sum(p["pss_kib"] for p in procs_info if p["pss_kib"] is not None),
                    "process_count": len(procs_info),
                    "processes": procs_info,
                })
            time.sleep(1.0)
    finally:
        if proc.poll() is None:
            proc.send_signal(signal.SIGTERM)
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=5)
        stdout, stderr = proc.communicate(timeout=5)
        shutil.rmtree(tmp_home, ignore_errors=True)

    result: dict[str, Any] = {
        "ok": not exited_early and bool(samples),
        "exited_early": exited_early,
        "returncode": proc.returncode,
        "elapsed_s": round(time.monotonic() - t_start, 2),
        "display_env": {
            "DISPLAY": os.environ.get("DISPLAY"),
            "WAYLAND_DISPLAY": os.environ.get("WAYLAND_DISPLAY"),
            "XDG_RUNTIME_DIR": os.environ.get("XDG_RUNTIME_DIR"),
        },
        "sample_count": len(samples),
        "stdout_tail": stdout[-1000:],
        "stderr_tail": stderr[-1500:],
    }
    if samples:
        steady = samples[-1]
        idle_window = max(0.0, steady["elapsed_s"] - 3.0)
        cpu_ticks_delta = sum(
            max(0, end_ticks.get(pid, 0) - st) for pid, st in start_ticks.items()
        )
        result["steady_state"] = steady
        result["peak_total_rss_kib"] = max(s["total_rss_kib"] for s in samples)
        result["peak_total_pss_kib"] = max(s["total_pss_kib"] for s in samples)
        if idle_window > 0.5:
            result["idle_cpu_pct_one_core"] = round(
                (cpu_ticks_delta / clk_tck) / idle_window * 100.0, 3
            )
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description="Project NEXUS reproducible performance profiler")
    parser.add_argument("--poll-secs", type=int, default=30, help="Sustained polling duration in seconds")
    parser.add_argument("--warm-iters", type=int, default=10, help="Warm benchmark iterations per command")
    parser.add_argument("--skip-rust-bench", action="store_true", help="Skip Rust backend harness")
    parser.add_argument("--desktop-probe-secs", type=int, default=0, help="Launch desktop binary for N seconds")
    parser.add_argument("--json", type=pathlib.Path, default=None, help="Write JSON report to path")
    args = parser.parse_args()

    report: dict[str, Any] = {
        "timestamp_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "host": {
            "platform": platform.platform(),
            "machine": platform.machine(),
            "logical_cpus": os.cpu_count(),
            "pacman_package_count": count_host_pacman_packages(),
        },
        "dist": measure_dist(),
        "binary": measure_binary(),
    }

    if not args.skip_rust_bench:
        report["rust_backend"] = run_rust_bench(args.poll_secs, args.warm_iters)

    if args.desktop_probe_secs > 0:
        report["desktop_probe"] = probe_desktop(args.desktop_probe_secs)

    rendered = json.dumps(report, indent=2)
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(rendered + "\n")
    print(rendered)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
