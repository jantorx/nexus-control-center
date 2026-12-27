//! Honest, non-double-counted multi-layer Storage Accounting and real mount reader.
//!
//! 5-tier package & disk accounting guarantees:
//! 1. Package-reported installed sizes (System native packages + Flatpak apps + Snap + AppImages)
//! 2. Measured user application config/data (`~/.config`, `~/.local/share` — bounded scan, protected)
//! 3. Downloaded installer files (`~/Downloads` / configured scan dirs)
//! 4. Shared Flatpak runtimes counted ONCE in their own bucket (NEVER duplicated per app!)
//! 5. Reclaimable estimates clearly labeled (package caches, unused runtimes, trash, journals, orphans)

use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::NexusResult;
use crate::models::{
    AppStorageSummary, CleanupSafety, DiskUsageInfo, SoftwareApp, SoftwareSource,
    StorageCategoryBreakdown, StorageCategoryKind, StorageOverview,
};
use crate::security::SafeCommandSpec;
use crate::software::cleanup::measure_pacman_paccache_reclaimable;
use crate::software::installers::scan_downloaded_installers_with_index;
use crate::software::library::ensure_library_cached;
use crate::software::packages::{
    find_unused_flatpak_runtimes, FlatpakAppEntry, FlatpakRuntimeEntry,
};
use crate::software::{
    dir_size_bounded, find_binary, now_ms, parse_human_size, run_safe_command, runtime_cache,
    SNAPSHOT_TTL_MS,
};
use crate::state::AppState;

/// Pseudo and virtual filesystem types excluded from mounted storage partition listings.
const VIRTUAL_FS_TYPES: &[&str] = &[
    "proc",
    "sysfs",
    "tmpfs",
    "devtmpfs",
    "devpts",
    "cgroup",
    "cgroup2",
    "pstore",
    "bpf",
    "tracefs",
    "debugfs",
    "securityfs",
    "autofs",
    "mqueue",
    "hugetlbfs",
    "configfs",
    "fusectl",
    "nsfs",
    "overlay",
    "squashfs",
    "ramfs",
    "efivarfs",
    "binfmt_misc",
    "rpc_pipefs",
    "fuse.portal",
    "fuse.gvfsd-fuse",
    "fuse.doc",
];

#[derive(Debug, Clone)]
pub struct ParsedMountRow {
    pub device: String,
    pub mount_point: String,
    pub filesystem: String,
    pub options: String,
    pub subvol: Option<String>,
}

/// Unescape octal escape sequences in `/proc/mounts` (e.g., `\040` -> space).
fn unescape_mount_field(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            if let Ok(oct_str) = std::str::from_utf8(&bytes[i + 1..i + 4]) {
                if let Ok(val) = u8::from_str_radix(oct_str, 8) {
                    out.push(val as char);
                    i += 4;
                    continue;
                }
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

/// Parse `/proc/mounts` keeping real mounted filesystems and deduplicating duplicate bind mounts.
pub fn parse_proc_mounts(content: &str) -> Vec<ParsedMountRow> {
    let mut by_volume_key: HashMap<(String, Option<String>), ParsedMountRow> = HashMap::new();

    for line in content.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 4 {
            continue;
        }
        let device = unescape_mount_field(parts[0]);
        let mount_point = unescape_mount_field(parts[1]);
        let filesystem = parts[2].to_string();
        let options = parts[3].to_string();

        if VIRTUAL_FS_TYPES.contains(&filesystem.as_str()) {
            continue;
        }
        // Skip pseudo devices without path/remote mount prefix
        if device.is_empty() || (!device.starts_with('/') && !device.contains(':')) {
            continue;
        }
        // Skip internal container/snap bind noise
        if mount_point.starts_with("/snap/") || mount_point.starts_with("/var/lib/docker/") {
            continue;
        }

        let subvol = options
            .split(',')
            .find_map(|opt| opt.strip_prefix("subvol=").map(|s| s.to_string()));
        let key = (device.clone(), subvol.clone());

        let candidate = ParsedMountRow {
            device,
            mount_point,
            filesystem,
            options,
            subvol,
        };

        // Keep the shortest / most canonical mount point per `(device, subvol)` so btrfs bind mounts don't duplicate!
        match by_volume_key.get(&key) {
            Some(existing) if existing.mount_point.len() <= candidate.mount_point.len() => {}
            _ => {
                by_volume_key.insert(key, candidate);
            }
        }
    }

    let mut rows: Vec<ParsedMountRow> = by_volume_key.into_values().collect();
    rows.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    rows
}

fn check_device_removable(device: &str) -> bool {
    let Some(dev_name) = Path::new(device).file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    // Strip partition suffix: `nvme0n1p2` -> `nvme0n1`, `sda1` -> `sda`
    let base_dev = if dev_name.starts_with("nvme") || dev_name.starts_with("mmcblk") {
        dev_name
            .rsplit_once('p')
            .filter(|(_, tail)| tail.chars().all(|c| c.is_ascii_digit()))
            .map(|(head, _)| head)
            .unwrap_or(dev_name)
    } else {
        dev_name.trim_end_matches(|c: char| c.is_ascii_digit())
    };
    let sys_path = format!("/sys/block/{base_dev}/removable");
    fs::read_to_string(sys_path)
        .map(|s| s.trim() == "1")
        .unwrap_or(false)
}

/// Query real mounted partitions via `/proc/mounts` + `libc::statvfs`.
pub fn read_mounted_partitions() -> Vec<DiskUsageInfo> {
    let Ok(content) = fs::read_to_string("/proc/mounts") else {
        return Vec::new();
    };
    let rows = parse_proc_mounts(&content);
    let mut mounts = Vec::with_capacity(rows.len());

    for row in rows {
        let Ok(c_path) = CString::new(row.mount_point.as_str()) else {
            continue;
        };
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
        if rc != 0 {
            continue;
        }

        let frag_size = if stat.f_frsize > 0 {
            stat.f_frsize as u64
        } else {
            stat.f_bsize as u64
        };
        let total_bytes = (stat.f_blocks as u64).saturating_mul(frag_size);
        if total_bytes == 0 {
            continue;
        }
        let available_bytes = (stat.f_bavail as u64).saturating_mul(frag_size);
        let free_bytes = (stat.f_bfree as u64).saturating_mul(frag_size);
        let used_bytes = total_bytes.saturating_sub(free_bytes);
        let usage_percent = ((used_bytes as f64 / total_bytes as f64) * 100.0).clamp(0.0, 100.0);
        let is_read_only = row.options.split(',').any(|o| o == "ro")
            || (stat.f_flag & libc::ST_RDONLY != 0);
        let is_removable = check_device_removable(&row.device);

        mounts.push(DiskUsageInfo {
            device: row.device,
            mount_point: row.mount_point,
            filesystem: row.filesystem,
            total_bytes,
            used_bytes,
            available_bytes,
            usage_percent: (usage_percent * 10.0).round() / 10.0,
            is_removable,
            is_read_only,
        });
    }

    mounts
}

/// Read actual systemd journal disk usage via `journalctl --disk-usage` (with `/var/log/journal` fallback).
pub fn measure_journal_disk_usage() -> u64 {
    if find_binary("journalctl").is_some() {
        if let Ok(spec) = SafeCommandSpec::new("journalctl", vec!["--disk-usage".into()], false) {
            if let Ok(out) = run_safe_command(&spec) {
                // Typical line: "Archived and active journals take up 47.7M in the file system."
                for token in out.stdout.split_whitespace() {
                    if token
                        .chars()
                        .next()
                        .map(|c| c.is_ascii_digit())
                        .unwrap_or(false)
                    {
                        if let Some(bytes) = parse_human_size(token.trim_end_matches('.')) {
                            return bytes;
                        }
                    }
                }
            }
        }
    }

    let journal_dir = Path::new("/var/log/journal");
    if journal_dir.is_dir() {
        dir_size_bounded(journal_dir, 4, 20_000).0
    } else {
        0
    }
}

/// Pure, testable 5-tier storage accounting builder guaranteeing ZERO double-counting
/// of shared Flatpak runtimes or orphan package subsets.
#[allow(clippy::too_many_arguments)]
pub fn compute_storage_accounting(
    native_total_bytes: u64,
    native_count: usize,
    orphan_bytes: u64,
    orphan_count: usize,
    flatpak_apps: &[FlatpakAppEntry],
    flatpak_runtimes: &[FlatpakRuntimeEntry],
    appimage_bytes: u64,
    appimage_count: usize,
    pkg_cache_bytes: u64,
    pkg_cache_count: usize,
    pkg_cache_paths: Vec<String>,
    user_cache_bytes: u64,
    user_cache_reclaimable: u64,
    user_cache_paths: Vec<String>,
    app_config_data_bytes: u64,
    app_config_data_paths: Vec<String>,
    journal_bytes: u64,
    trash_bytes: u64,
    trash_count: usize,
    trash_path: Option<String>,
    installers_bytes: u64,
    installers_count: usize,
    installers_paths: Vec<String>,
    apps: &[SoftwareApp],
    shared_runtime_by_app: &HashMap<String, u64>,
) -> (Vec<StorageCategoryBreakdown>, u64, u64, Vec<AppStorageSummary>) {
    let flatpak_app_bytes: u64 = flatpak_apps.iter().map(|a| a.size_bytes).sum();
    let flatpak_runtime_total_bytes: u64 = flatpak_runtimes.iter().map(|r| r.size_bytes).sum();
    let unused_runtimes = find_unused_flatpak_runtimes(flatpak_apps, flatpak_runtimes);
    let unused_runtime_bytes: u64 = unused_runtimes.iter().map(|r| r.size_bytes).sum();

    let journal_keep_floor: u64 = 50 * 1024 * 1024;
    let journal_reclaimable = journal_bytes.saturating_sub(journal_keep_floor);

    let mut categories = vec![
        StorageCategoryBreakdown {
            kind: StorageCategoryKind::SystemPackages,
            label: "System Packages (Installed Size)".into(),
            description: "Package-manager-reported uncompressed installed footprint of native OS packages (estimate; excludes shared Flatpak runtimes).".into(),
            total_bytes: native_total_bytes,
            reclaimable_bytes: 0,
            item_count: native_count,
            safety: CleanupSafety::Protected,
            paths: vec!["/usr".into()],
        },
        StorageCategoryBreakdown {
            kind: StorageCategoryKind::FlatpakApps,
            label: "Flatpak Applications".into(),
            description: "Installed Flatpak app bundles only (shared runtimes accounted separately to prevent double-counting).".into(),
            total_bytes: flatpak_app_bytes,
            reclaimable_bytes: 0,
            item_count: flatpak_apps.len(),
            safety: CleanupSafety::Protected,
            paths: vec!["/var/lib/flatpak/app".into()],
        },
        StorageCategoryBreakdown {
            kind: StorageCategoryKind::FlatpakRuntimes,
            label: "Shared Flatpak Runtimes".into(),
            description: "Shared platform runtimes & SDKs counted ONCE globally across all Flatpak apps; only unused runtimes are reclaimable.".into(),
            total_bytes: flatpak_runtime_total_bytes,
            reclaimable_bytes: unused_runtime_bytes,
            item_count: flatpak_runtimes.len(),
            safety: if unused_runtime_bytes > 0 {
                CleanupSafety::Safe
            } else {
                CleanupSafety::Protected
            },
            paths: vec!["/var/lib/flatpak/runtime".into()],
        },
        StorageCategoryBreakdown {
            kind: StorageCategoryKind::AppImages,
            label: "AppImages".into(),
            description: "Standalone portable AppImage binaries discovered in ~/Applications and scan folders.".into(),
            total_bytes: appimage_bytes,
            reclaimable_bytes: 0,
            item_count: appimage_count,
            safety: CleanupSafety::Protected,
            paths: Vec::new(),
        },
        StorageCategoryBreakdown {
            kind: StorageCategoryKind::AppConfigData,
            label: "User App Config & Data".into(),
            description: "Measured bounded size of ~/.config and ~/.local/share (excluding Trash). Protected by default; never auto-cleaned.".into(),
            total_bytes: app_config_data_bytes,
            reclaimable_bytes: 0,
            item_count: app_config_data_paths.len(),
            safety: CleanupSafety::Protected,
            paths: app_config_data_paths,
        },
        StorageCategoryBreakdown {
            kind: StorageCategoryKind::PackageCaches,
            label: "Package Manager Caches".into(),
            description: "Cached downloaded package archives (Pacman/APT/DNF/AUR). Safe to trim keeping recent rollback versions.".into(),
            total_bytes: pkg_cache_bytes,
            reclaimable_bytes: pkg_cache_bytes,
            item_count: pkg_cache_count,
            safety: CleanupSafety::Safe,
            paths: pkg_cache_paths,
        },
        StorageCategoryBreakdown {
            kind: StorageCategoryKind::UserCaches,
            label: "User Caches (~/.cache)".into(),
            description: "Application caches under ~/.cache (bounded measurement; thumbnail cache is safely reclaimable).".into(),
            total_bytes: user_cache_bytes,
            reclaimable_bytes: user_cache_reclaimable,
            item_count: user_cache_paths.len(),
            safety: CleanupSafety::Review,
            paths: user_cache_paths,
        },
        StorageCategoryBreakdown {
            kind: StorageCategoryKind::DownloadedInstallers,
            label: "Downloaded Installers".into(),
            description: "Installer files (.deb, .rpm, .AppImage, .pkg.tar.zst, .flatpakref) found in configured download directories.".into(),
            total_bytes: installers_bytes,
            reclaimable_bytes: installers_bytes,
            item_count: installers_count,
            safety: CleanupSafety::Review,
            paths: installers_paths,
        },
        StorageCategoryBreakdown {
            kind: StorageCategoryKind::SystemLogs,
            label: "Systemd Journal Logs".into(),
            description: "Active and archived journald logs reported by systemd. Vacuuming to 50 MiB safely reclaims excess space.".into(),
            total_bytes: journal_bytes,
            reclaimable_bytes: journal_reclaimable,
            item_count: usize::from(journal_bytes > 0),
            safety: CleanupSafety::Safe,
            paths: vec!["/var/log/journal".into()],
        },
        StorageCategoryBreakdown {
            kind: StorageCategoryKind::Trash,
            label: "Trash".into(),
            description: "Deleted files awaiting permanent removal in ~/.local/share/Trash/files.".into(),
            total_bytes: trash_bytes,
            reclaimable_bytes: trash_bytes,
            item_count: trash_count,
            safety: CleanupSafety::Review,
            paths: trash_path.into_iter().collect(),
        },
        StorageCategoryBreakdown {
            kind: StorageCategoryKind::OrphanPackages,
            label: "Orphan Dependencies (Subset of System Packages)".into(),
            description: "Dependency packages no longer required by any installed software (already included in System Packages total — not double-counted).".into(),
            total_bytes: orphan_bytes,
            reclaimable_bytes: orphan_bytes,
            item_count: orphan_count,
            safety: CleanupSafety::Review,
            paths: Vec::new(),
        },
    ];

    // Drop completely empty optional categories like AppImages if 0, keeping core 5-tier categories visible.
    categories.retain(|c| {
        c.total_bytes > 0
            || matches!(
                c.kind,
                StorageCategoryKind::SystemPackages
                    | StorageCategoryKind::PackageCaches
                    | StorageCategoryKind::AppConfigData
                    | StorageCategoryKind::DownloadedInstallers
                    | StorageCategoryKind::Trash
            )
    });

    // Disjoint sum: exclude `OrphanPackages` because it is a subset of `SystemPackages`!
    // Flatpak runtimes are in `FlatpakRuntimes` ONCE, never multiplied across apps!
    let total_accounted_bytes: u64 = categories
        .iter()
        .filter(|c| c.kind != StorageCategoryKind::OrphanPackages)
        .map(|c| c.total_bytes)
        .sum();

    let total_reclaimable_bytes: u64 = categories.iter().map(|c| c.reclaimable_bytes).sum();

    // Top app storage consumers: `total_bytes = binary + data + cache` (shared runtime shown separately, NOT added!).
    let mut top_consumers: Vec<AppStorageSummary> = apps
        .iter()
        .map(|app| {
            let shared = shared_runtime_by_app
                .get(&app.canonical_id)
                .copied()
                .unwrap_or(0);
            let total = app
                .install_size_bytes
                .saturating_add(app.user_data_bytes)
                .saturating_add(app.cache_bytes);
            AppStorageSummary {
                canonical_id: app.canonical_id.clone(),
                name: app.name.clone(),
                primary_source: app.primary_source,
                binary_size_bytes: app.install_size_bytes,
                data_size_bytes: app.user_data_bytes,
                cache_size_bytes: app.cache_bytes,
                runtime_shared_bytes: shared,
                total_bytes: total,
            }
        })
        .filter(|s| s.total_bytes > 0)
        .collect();

    top_consumers.sort_by_key(|a| std::cmp::Reverse(a.total_bytes));
    top_consumers.truncate(20);

    (
        categories,
        total_accounted_bytes,
        total_reclaimable_bytes,
        top_consumers,
    )
}

// ============================================================================
// Command 14: get_storage_overview
// ============================================================================

/// Measure bounded directory size skipping any direct child directory matching `exclude_name`.
fn dir_size_bounded_excluding(
    path: &Path,
    max_depth: usize,
    max_entries: usize,
    exclude_name: &str,
) -> (u64, usize) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return (0, 0);
    };
    if meta.is_symlink() || !meta.is_dir() {
        return (0, 0);
    }

    let mut total_bytes: u64 = 0;
    let mut file_count: usize = 0;
    let mut visited: usize = 0;
    let mut stack: Vec<(PathBuf, usize)> = vec![(path.to_path_buf(), 0)];

    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry_res in entries {
            if visited >= max_entries {
                return (total_bytes, file_count);
            }
            visited += 1;
            let Ok(entry) = entry_res else {
                continue;
            };
            if depth == 0 && entry.file_name().to_string_lossy() == exclude_name {
                continue;
            }
            let entry_path = entry.path();
            let Ok(entry_meta) = fs::symlink_metadata(&entry_path) else {
                continue;
            };
            if entry_meta.is_symlink() {
                continue;
            }
            if entry_meta.is_file() {
                total_bytes = total_bytes.saturating_add(entry_meta.len());
                file_count += 1;
            } else if entry_meta.is_dir() && depth < max_depth {
                stack.push((entry_path, depth + 1));
            }
        }
    }

    (total_bytes, file_count)
}

pub fn get_storage_overview(
    state: &AppState,
    force_refresh: Option<bool>,
) -> NexusResult<StorageOverview> {
    let force = force_refresh.unwrap_or(false);
    if !force {
        if let Ok(cache) = runtime_cache().read() {
            if let Some((ts, ref overview)) = cache.storage_overview {
                if now_ms() - ts <= SNAPSHOT_TTL_MS {
                    return Ok(overview.clone());
                }
            }
        }
    }

    let mounts = read_mounted_partitions();
    let (lib_snapshot, lib_index) = ensure_library_cached(state)?;
    // Reuse already-loaded native & Flatpak indexes from `lib_index` (no duplicate disk/subprocess scans).
    let native_index = &lib_index.native_index;
    let flatpak_apps: Vec<FlatpakAppEntry> = lib_index.flatpak_apps.values().cloned().collect();
    let flatpak_runtimes: Vec<FlatpakRuntimeEntry> =
        lib_index.flatpak_runtimes.values().cloned().collect();
    let native_names: HashSet<String> = native_index.packages.keys().cloned().collect();
    let flatpak_ids: HashSet<String> = lib_index.flatpak_apps.keys().cloned().collect();
    let installer_scan =
        scan_downloaded_installers_with_index(state, None, &native_names, &flatpak_ids)?;

    let native_total_bytes: u64 = native_index
        .packages
        .values()
        .map(|p| p.installed_size_bytes)
        .sum();
    let native_count = native_index.packages.len();
    let orphan_bytes: u64 = native_index
        .packages
        .values()
        .filter(|p| p.is_orphan && !p.is_essential)
        .map(|p| p.installed_size_bytes)
        .sum();
    let orphan_count = native_index
        .packages
        .values()
        .filter(|p| p.is_orphan && !p.is_essential)
        .count();

    let mut appimage_bytes: u64 = 0;
    let mut appimage_count: usize = 0;
    let mut seen_appimage_paths: HashSet<String> = HashSet::new();
    for app in &lib_snapshot.apps {
        for inst in &app.instances {
            if inst.source == SoftwareSource::Appimage
                && seen_appimage_paths.insert(inst.package_id.clone())
            {
                appimage_bytes = appimage_bytes.saturating_add(inst.install_size_bytes);
                appimage_count += 1;
            }
        }
    }

    // Measure package caches across all supported distros + honest paccache dry-run reclaimable bytes.
    let mut pkg_cache_bytes: u64 = 0;
    let mut pkg_cache_reclaimable: u64 = 0;
    let mut pkg_cache_count: usize = 0;
    let mut pkg_cache_paths: Vec<String> = Vec::new();
    for dir_str in [
        "/var/cache/pacman/pkg",
        "/var/cache/apt/archives",
        "/var/cache/dnf",
        "/var/cache/zypp",
    ] {
        let p = Path::new(dir_str);
        if p.is_dir() {
            let (bytes, count) = dir_size_bounded(p, 3, 50_000);
            if bytes > 0 {
                pkg_cache_bytes = pkg_cache_bytes.saturating_add(bytes);
                let reclaim = if dir_str == "/var/cache/pacman/pkg" {
                    measure_pacman_paccache_reclaimable()
                        .map(|(b, _)| b.min(bytes))
                        .unwrap_or(bytes)
                } else {
                    bytes
                };
                pkg_cache_reclaimable = pkg_cache_reclaimable.saturating_add(reclaim);
                pkg_cache_count += count;
                pkg_cache_paths.push(dir_str.to_string());
            }
        }
    }

    // Measure user XDG directories safely (bounded depth & entry cap!).
    let home = dirs::home_dir();
    let config_dir = dirs::config_dir().or_else(|| home.as_ref().map(|h| h.join(".config")));
    let data_dir = dirs::data_local_dir().or_else(|| home.as_ref().map(|h| h.join(".local/share")));
    let cache_dir = dirs::cache_dir().or_else(|| home.as_ref().map(|h| h.join(".cache")));

    let mut trash_bytes: u64 = 0;
    let mut trash_count: usize = 0;
    let mut trash_path_str: Option<String> = None;
    if let Some(ref dd) = data_dir {
        let trash_files = dd.join("Trash/files");
        if trash_files.is_dir() {
            let (b, c) = dir_size_bounded(&trash_files, 5, 25_000);
            trash_bytes = b;
            trash_count = c;
            trash_path_str = Some(trash_files.to_string_lossy().into_owned());
        }
    }

    let mut app_config_data_bytes: u64 = 0;
    let mut app_config_data_paths: Vec<String> = Vec::new();
    if let Some(ref cfg) = config_dir {
        if cfg.is_dir() {
            let (b, _) = dir_size_bounded(cfg, 4, 25_000);
            app_config_data_bytes = app_config_data_bytes.saturating_add(b);
            app_config_data_paths.push(cfg.to_string_lossy().into_owned());
        }
    }
    if let Some(ref dd) = data_dir {
        if dd.is_dir() {
            // Exclude Trash during traversal so depth/entry caps can never skew subtraction!
            let (b, _) = dir_size_bounded_excluding(dd, 4, 25_000, "Trash");
            app_config_data_bytes = app_config_data_bytes.saturating_add(b);
            app_config_data_paths.push(dd.to_string_lossy().into_owned());
        }
    }

    let mut user_cache_bytes: u64 = 0;
    let mut user_cache_reclaimable: u64 = 0;
    let mut user_cache_paths: Vec<String> = Vec::new();
    if let Some(ref cd) = cache_dir {
        if cd.is_dir() {
            let (b, _) = dir_size_bounded(cd, 4, 30_000);
            user_cache_bytes = b;
            user_cache_paths.push(cd.to_string_lossy().into_owned());

            let thumbs = cd.join("thumbnails");
            if thumbs.is_dir() {
                user_cache_reclaimable =
                    user_cache_reclaimable.saturating_add(dir_size_bounded(&thumbs, 3, 25_000).0);
            }
            // Align ~/.cache/{yay,paru} into PackageCaches (matching cleanup.rs), removing from UserCaches.
            for aur_cache in ["yay", "paru"] {
                let p = cd.join(aur_cache);
                if p.is_dir() {
                    let (aur_b, aur_c) = dir_size_bounded(&p, 3, 20_000);
                    if aur_b > 0 {
                        pkg_cache_bytes = pkg_cache_bytes.saturating_add(aur_b);
                        pkg_cache_reclaimable = pkg_cache_reclaimable.saturating_add(aur_b);
                        pkg_cache_count += aur_c;
                        pkg_cache_paths.push(p.to_string_lossy().into_owned());
                        user_cache_bytes = user_cache_bytes.saturating_sub(aur_b);
                    }
                }
            }
            // Never allow subset reclaimable bytes to exceed parent cache bytes.
            user_cache_reclaimable = user_cache_reclaimable.min(user_cache_bytes);
        }
    }

    // Exclude already-counted installed AppImages in ~/Applications from DownloadedInstallers!
    let mut installers_bytes: u64 = 0;
    let mut installers_count: usize = 0;
    for inst in &installer_scan.installers {
        if inst.is_integrated && seen_appimage_paths.contains(&inst.file_path) {
            continue;
        }
        installers_bytes = installers_bytes.saturating_add(inst.size_bytes);
        installers_count += 1;
    }

    let journal_bytes = measure_journal_disk_usage();

    let (mut categories, total_accounted_bytes, mut total_reclaimable_bytes, top_consumers) =
        compute_storage_accounting(
            native_total_bytes,
            native_count,
            orphan_bytes,
            orphan_count,
            &flatpak_apps,
            &flatpak_runtimes,
            appimage_bytes,
            appimage_count,
            pkg_cache_bytes,
            pkg_cache_count,
            pkg_cache_paths,
            user_cache_bytes,
            user_cache_reclaimable,
            user_cache_paths,
            app_config_data_bytes,
            app_config_data_paths,
            journal_bytes,
            trash_bytes,
            trash_count,
            trash_path_str,
            installers_bytes,
            installers_count,
            installer_scan.scanned_dirs,
            &lib_snapshot.apps,
            &lib_index.app_shared_runtime,
        );

    // Replace Pacman cache reclaimable estimate with honest paccache -dk2 measurement.
    if let Some(pkg_cat) = categories
        .iter_mut()
        .find(|c| c.kind == StorageCategoryKind::PackageCaches)
    {
        pkg_cat.reclaimable_bytes = pkg_cache_reclaimable.min(pkg_cat.total_bytes);
        total_reclaimable_bytes = categories.iter().map(|c| c.reclaimable_bytes).sum();
    }

    let overview = StorageOverview {
        generated_at_ms: now_ms(),
        mounts,
        categories,
        total_accounted_bytes,
        total_reclaimable_bytes,
        top_consumers,
    };

    if let Ok(mut cache) = runtime_cache().write() {
        cache.storage_overview = Some((overview.generated_at_ms, overview.clone()));
    }

    Ok(overview)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_accounting_does_not_double_count_shared_runtimes_or_orphans() {
        // Two Flatpak apps both sharing a single 700 MB runtime.
        let fp_apps = vec![
            FlatpakAppEntry {
                app_id: "com.brave.Browser".into(),
                name: "Brave".into(),
                version: "1.0".into(),
                branch: "stable".into(),
                installation: "system".into(),
                size_bytes: 500_000_000,
                origin: "flathub".into(),
                runtime: Some("org.freedesktop.Platform/x86_64/25.08".into()),
                arch: Some("x86_64".into()),
            },
            FlatpakAppEntry {
                app_id: "org.kde.krita".into(),
                name: "Krita".into(),
                version: "5.3".into(),
                branch: "stable".into(),
                installation: "system".into(),
                size_bytes: 600_000_000,
                origin: "flathub".into(),
                runtime: Some("org.freedesktop.Platform/x86_64/25.08".into()),
                arch: Some("x86_64".into()),
            },
        ];
        let fp_runtimes = vec![
            FlatpakRuntimeEntry {
                app_id: "org.freedesktop.Platform".into(),
                name: "Freedesktop Platform".into(),
                version: "25.08".into(),
                branch: "25.08".into(),
                arch: "x86_64".into(),
                installation: "system".into(),
                size_bytes: 700_000_000,
                origin: "flathub".into(),
                ref_id: "org.freedesktop.Platform/x86_64/25.08".into(),
            },
            FlatpakRuntimeEntry {
                app_id: "org.gnome.Platform".into(),
                name: "Old Unused GNOME Platform".into(),
                version: "46".into(),
                branch: "46".into(),
                arch: "x86_64".into(),
                installation: "system".into(),
                size_bytes: 400_000_000,
                origin: "flathub".into(),
                ref_id: "org.gnome.Platform/x86_64/46".into(),
            },
        ];

        let mut shared_map = HashMap::new();
        shared_map.insert("brave".into(), 700_000_000);
        shared_map.insert("krita".into(), 700_000_000);

        let apps = vec![SoftwareApp {
            canonical_id: "brave".into(),
            name: "Brave".into(),
            generic_name: None,
            summary: None,
            description: None,
            developer: None,
            homepage: None,
            license: None,
            icon_name: None,
            icon_path: None,
            categories: vec![],
            primary_source: SoftwareSource::Flatpak,
            sources: vec![SoftwareSource::Flatpak],
            instances: vec![],
            version: "1.0".into(),
            total_footprint_bytes: 550_000_000,
            install_size_bytes: 500_000_000,
            user_data_bytes: 40_000_000,
            cache_bytes: 10_000_000,
            desktop_file_path: None,
            exec_command: None,
            last_launched_epoch: None,
            launch_count: 0,
            is_essential: false,
            is_system_component: false,
            update_available: false,
            available_version: None,
            deduplication_reason: None,
        }];

        let (cats, total_accounted, total_reclaimable, consumers) = compute_storage_accounting(
            10_000_000_000, // native system packages (includes 200M orphans)
            1000,
            200_000_000, // orphans (subset of native!)
            5,
            &fp_apps,
            &fp_runtimes,
            0,
            0,
            1_000_000_000, // pkg cache
            50,
            vec!["/var/cache/pacman/pkg".into()],
            300_000_000, // user cache
            50_000_000,  // reclaimable subset of user cache
            vec!["/home/u/.cache".into()],
            500_000_000, // user config/data (protected!)
            vec!["/home/u/.config".into()],
            100_000_000, // journals
            25_000_000,  // trash
            3,
            Some("/home/u/.local/share/Trash/files".into()),
            150_000_000, // downloaded installers
            2,
            vec!["/home/u/Downloads".into()],
            &apps,
            &shared_map,
        );

        // Expected exact non-double-counted sum:
        // 10B (native) + 1.1B (fp apps) + 1.1B (fp runtimes ONCE) + 500M (config/data)
        // + 1B (pkg cache) + 300M (user cache) + 150M (installers) + 100M (journal) + 25M (trash)
        // Orphans (200M) MUST NOT be added again!
        let expected_total = 10_000_000_000u64
            + 1_100_000_000
            + 1_100_000_000
            + 500_000_000
            + 1_000_000_000
            + 300_000_000
            + 150_000_000
            + 100_000_000
            + 25_000_000;
        assert_eq!(total_accounted, expected_total);

        // Unused Flatpak runtime (400M) is reclaimable; active 700M runtime is NOT!
        let rt_cat = cats
            .iter()
            .find(|c| c.kind == StorageCategoryKind::FlatpakRuntimes)
            .unwrap();
        assert_eq!(rt_cat.total_bytes, 1_100_000_000);
        assert_eq!(rt_cat.reclaimable_bytes, 400_000_000);

        // App consumer summary separates `runtime_shared_bytes` without adding it to `total_bytes`!
        assert_eq!(consumers[0].runtime_shared_bytes, 700_000_000);
        assert_eq!(consumers[0].total_bytes, 550_000_000);
        assert!(total_reclaimable > 1_000_000_000);
    }

    #[test]
    fn parses_proc_mounts_filtering_virtual_and_deduplicating_btrfs_subvols() {
        let sample = "\
proc /proc proc rw 0 0
tmpfs /tmp tmpfs rw 0 0
/dev/nvme0n1p2 / btrfs rw,subvol=/@ 0 0
/dev/nvme0n1p2 /etc btrfs ro,subvol=/@ 0 0
/dev/nvme0n1p2 /home btrfs rw,subvol=/@home 0 0
/dev/nvme0n1p2 /home/user/.cache btrfs rw,subvol=/@home 0 0
/dev/nvme0n1p1 /boot/efi vfat rw 0 0
";
        let rows = parse_proc_mounts(sample);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].mount_point, "/");
        assert_eq!(rows[1].mount_point, "/boot/efi");
        assert_eq!(rows[2].mount_point, "/home");
    }

    #[test]
    fn live_readonly_host_storage_overview_smoke() {
        let state = AppState::new();
        let overview = get_storage_overview(&state, Some(true)).expect("storage overview");
        assert!(!overview.categories.is_empty());
        assert!(overview.total_accounted_bytes > 0);
        eprintln!(
            "[HOST SMOKE] Storage: mounts={}, categories={}, accounted={}B, reclaimable={}B, top_consumers={}",
            overview.mounts.len(),
            overview.categories.len(),
            overview.total_accounted_bytes,
            overview.total_reclaimable_bytes,
            overview.top_consumers.len()
        );
        for cat in &overview.categories {
            eprintln!(
                "  - {:?}: total={}B reclaimable={}B items={}",
                cat.kind, cat.total_bytes, cat.reclaimable_bytes, cat.item_count
            );
        }
    }
}
