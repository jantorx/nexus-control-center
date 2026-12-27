//! Safe Storage Cleanup scanner, two-phase planner, and executor.
//!
//! Safety guarantees:
//! - NEVER includes user config (`~/.config`), user documents, or protected system paths.
//! - Every candidate explains clearly what is removed, measured size, risk/safety label,
//!   and exact `argv` command or validated path target.
//! - Execution holds `state.package_op_lock`, verifies `planHash` against `state.cached_plans`,
//!   and streams progress events (`nexus://pkg-progress`).

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::error::{NexusError, NexusResult};
use crate::models::{
    CleanupCandidate, CleanupExecutionResult, CleanupFailure, CleanupPlan, CleanupSafety,
    CleanupScanResult, StorageCategoryKind,
};
use crate::security::{
    compute_plan_hash, is_essential_package, is_protected_path, validate_package_name,
    SafeCommandSpec,
};
use crate::software::packages::{
    find_unused_flatpak_runtimes, list_flatpak_apps, list_flatpak_runtimes,
    load_native_package_index,
};
use crate::software::storage::measure_journal_disk_usage;
use crate::software::{
    dir_size_bounded, emit_progress, find_binary, invalidate_software_caches, now_ms,
    parse_human_size, record_audit_best_effort, run_safe_command, run_safe_command_streaming,
    runtime_cache, store_plan, summarize_output, validate_path_within_roots,
    verify_and_consume_plan, PlanPayload, ProgressCallback,
};
use crate::state::AppState;

const JOURNAL_KEEP_TARGET_BYTES: u64 = 50 * 1024 * 1024; // 50 MiB

/// Parse `paccache -dk2` dry-run output, e.g.
/// `"==> finished dry run: 309 candidates (disk space saved: 3.54 GiB)"`.
pub(crate) fn parse_paccache_dry_run(output: &str) -> Option<(u64, Option<usize>)> {
    for line in output.lines() {
        let lower = line.to_ascii_lowercase();
        if !lower.contains("disk space saved:") {
            continue;
        }
        let candidates = lower
            .split("dry run:")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|num| num.parse::<usize>().ok());
        if let Some((_, rhs)) = lower.split_once("disk space saved:") {
            let size_str = rhs.split(')').next().unwrap_or(rhs).trim();
            if let Some(bytes) = parse_human_size(size_str) {
                return Some((bytes, candidates));
            }
        }
    }
    if output.to_ascii_lowercase().contains("no candidate packages found") {
        return Some((0, Some(0)));
    }
    None
}

/// Run `paccache -dk2` read-only dry run to measure exact reclaimable Pacman cache bytes.
pub(crate) fn measure_pacman_paccache_reclaimable() -> Option<(u64, Option<usize>)> {
    find_binary("paccache")?;
    let spec = SafeCommandSpec::new("paccache", vec!["-dk2".into()], false).ok()?;
    let out = run_safe_command(&spec).ok()?;
    if out.exit_code != Some(0) {
        return None;
    }
    parse_paccache_dry_run(&out.stdout).or_else(|| parse_paccache_dry_run(&out.stderr))
}

// ============================================================================
// Command 15: scan_cleanup_candidates
// ============================================================================

pub fn scan_cleanup_candidates(_state: &AppState) -> NexusResult<CleanupScanResult> {
    let mut candidates: Vec<CleanupCandidate> = Vec::new();

    // 1. Pacman package cache (`/var/cache/pacman/pkg`)
    let pacman_cache = Path::new("/var/cache/pacman/pkg");
    if find_binary("pacman").is_some() && pacman_cache.is_dir() {
        let (total_bytes, total_count) = dir_size_bounded(pacman_cache, 2, 50_000);
        if total_bytes > 0 {
            let has_paccache = find_binary("paccache").is_some();
            let dry_run = if has_paccache {
                measure_pacman_paccache_reclaimable()
            } else {
                None
            };
            let (size_bytes, item_count, title, description, safety, command_preview) =
                if has_paccache {
                    let (reclaim, cand_count) = match dry_run {
                        Some((b, c)) => (b, c.unwrap_or(total_count)),
                        None => (total_bytes, total_count),
                    };
                    let note = if dry_run.is_some() {
                        format!(
                            "Measured via paccache -dk2 ({item} candidate file(s) reclaimable out of {total_count} cached files). Preserves the latest 2 versions for safe rollback.",
                            item = cand_count
                        )
                    } else {
                        format!(
                            "Estimate: total cache size across {total_count} files (paccache dry-run unavailable). Trims older versions via paccache -rk2 while preserving the last 2 versions."
                        )
                    };
                    (
                        reclaim,
                        cand_count,
                        "Pacman Package Cache (Keep Latest 2 Versions)".to_string(),
                        note,
                        CleanupSafety::Safe,
                        vec!["pkexec".into(), "paccache".into(), "-rk2".into()],
                    )
                } else {
                    (
                        total_bytes,
                        total_count,
                        "Pacman Uninstalled Package Cache".to_string(),
                        format!(
                            "Estimate: total cache size across {total_count} files (paccache unavailable). Clears cached packages for uninstalled software via pacman -Sc."
                        ),
                        CleanupSafety::Caution,
                        vec![
                            "pkexec".into(),
                            "pacman".into(),
                            "-Sc".into(),
                            "--noconfirm".into(),
                        ],
                    )
                };
            if size_bytes > 0 {
                candidates.push(CleanupCandidate {
                    id: "pkg-cache-pacman".into(),
                    category: StorageCategoryKind::PackageCaches,
                    title,
                    description,
                    path_or_target: pacman_cache.to_string_lossy().into_owned(),
                    size_bytes,
                    safety,
                    requires_elevation: true,
                    command_preview,
                    last_modified_epoch: fs::metadata(pacman_cache).map(|m| m.mtime()).ok(),
                    item_count: Some(item_count),
                });
            }
        }
    }

    // 2. AUR helper build caches (`~/.cache/yay`, `~/.cache/paru`)
    if let Some(cache_root) = dirs::cache_dir() {
        for helper in ["yay", "paru"] {
            let dir = cache_root.join(helper);
            if dir.is_dir() {
                let (size_bytes, count) = dir_size_bounded(&dir, 4, 25_000);
                if size_bytes > 0 {
                    candidates.push(CleanupCandidate {
                        id: format!("pkg-cache-{helper}"),
                        category: StorageCategoryKind::PackageCaches,
                        title: format!("{helper} AUR Build Cache"),
                        description: format!(
                            "Removes cached AUR source checkouts and built archives inside {} ({count} files). Installed packages remain untouched.",
                            dir.display()
                        ),
                        path_or_target: dir.to_string_lossy().into_owned(),
                        size_bytes,
                        safety: CleanupSafety::Safe,
                        requires_elevation: false,
                        command_preview: vec![
                            "clean-dir-children".into(),
                            dir.to_string_lossy().into_owned(),
                        ],
                        last_modified_epoch: fs::metadata(&dir).map(|m| m.mtime()).ok(),
                        item_count: Some(count),
                    });
                }
            }
        }
    }

    // 3. APT cache (`/var/cache/apt/archives`)
    let apt_cache = Path::new("/var/cache/apt/archives");
    if find_binary("apt-get").is_some() && apt_cache.is_dir() {
        let (size_bytes, count) = dir_size_bounded(apt_cache, 2, 50_000);
        if size_bytes > 0 {
            candidates.push(CleanupCandidate {
                id: "pkg-cache-apt".into(),
                category: StorageCategoryKind::PackageCaches,
                title: "APT Downloaded Package Archives".into(),
                description: format!(
                    "Removes downloaded .deb archives in /var/cache/apt/archives ({count} files) via apt-get clean."
                ),
                path_or_target: apt_cache.to_string_lossy().into_owned(),
                size_bytes,
                safety: CleanupSafety::Safe,
                requires_elevation: true,
                command_preview: vec!["pkexec".into(), "apt-get".into(), "clean".into()],
                last_modified_epoch: fs::metadata(apt_cache).map(|m| m.mtime()).ok(),
                item_count: Some(count),
            });
        }
    }

    // 4. DNF cache (`/var/cache/dnf`)
    let dnf_cache = Path::new("/var/cache/dnf");
    if find_binary("dnf").is_some() && dnf_cache.is_dir() {
        let (size_bytes, count) = dir_size_bounded(dnf_cache, 3, 50_000);
        if size_bytes > 0 {
            candidates.push(CleanupCandidate {
                id: "pkg-cache-dnf".into(),
                category: StorageCategoryKind::PackageCaches,
                title: "DNF Package Cache".into(),
                description: format!(
                    "Clears cached RPM package downloads in /var/cache/dnf ({count} files) via dnf clean packages."
                ),
                path_or_target: dnf_cache.to_string_lossy().into_owned(),
                size_bytes,
                safety: CleanupSafety::Safe,
                requires_elevation: true,
                command_preview: vec![
                    "pkexec".into(),
                    "dnf".into(),
                    "clean".into(),
                    "packages".into(),
                ],
                last_modified_epoch: fs::metadata(dnf_cache).map(|m| m.mtime()).ok(),
                item_count: Some(count),
            });
        }
    }

    // 5. Flatpak unused runtimes
    if find_binary("flatpak").is_some() {
        let fp_apps = list_flatpak_apps();
        let fp_runtimes = list_flatpak_runtimes();
        let unused = find_unused_flatpak_runtimes(&fp_apps, &fp_runtimes);
        let unused_bytes: u64 = unused.iter().map(|r| r.size_bytes).sum();
        if !unused.is_empty() && unused_bytes > 0 {
            let names: Vec<String> = unused.iter().take(5).map(|r| r.ref_id.clone()).collect();
            candidates.push(CleanupCandidate {
                id: "flatpak-unused-runtimes".into(),
                category: StorageCategoryKind::FlatpakRuntimes,
                title: format!("Unused Flatpak Runtimes ({})", unused.len()),
                description: format!(
                    "Removes Flatpak runtimes no longer referenced by any installed app (e.g., {}).",
                    names.join(", ")
                ),
                path_or_target: "/var/lib/flatpak/runtime".into(),
                size_bytes: unused_bytes,
                safety: CleanupSafety::Safe,
                requires_elevation: false,
                command_preview: vec![
                    "flatpak".into(),
                    "uninstall".into(),
                    "--unused".into(),
                    "-y".into(),
                ],
                last_modified_epoch: None,
                item_count: Some(unused.len()),
            });
        }
    }

    // 6. Native orphan dependency packages
    let native = load_native_package_index();
    let mut orphans: Vec<&crate::models::SystemPackage> = native
        .packages
        .values()
        .filter(|p| p.is_orphan && !p.is_essential)
        .collect();
    orphans.sort_by(|a, b| a.name.cmp(&b.name));
    if !orphans.is_empty() && find_binary("pacman").is_some() {
        let orphan_bytes: u64 = orphans.iter().map(|p| p.installed_size_bytes).sum();
        let orphan_names: Vec<String> = orphans.iter().map(|p| p.name.clone()).collect();
        let mut cmd = vec![
            "pkexec".into(),
            "pacman".into(),
            "-Rns".into(),
            "--noconfirm".into(),
            "--".into(),
        ];
        cmd.extend(orphan_names.iter().cloned());
        candidates.push(CleanupCandidate {
            id: "orphans-pacman".into(),
            category: StorageCategoryKind::OrphanPackages,
            title: format!("Orphan Pacman Dependencies ({})", orphan_names.len()),
            description: format!(
                "Packages installed as dependencies that no other package requires: {}. Review before removing.",
                orphan_names
                    .iter()
                    .take(10)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            path_or_target: orphan_names.join(","),
            size_bytes: orphan_bytes,
            safety: CleanupSafety::Review,
            requires_elevation: true,
            command_preview: cmd,
            last_modified_epoch: None,
            item_count: Some(orphan_names.len()),
        });
    }

    // 7. Systemd journal vacuum (only when exceeding 50 MiB)
    let journal_bytes = measure_journal_disk_usage();
    let reclaimable_journal = journal_bytes.saturating_sub(JOURNAL_KEEP_TARGET_BYTES);
    if find_binary("journalctl").is_some() && reclaimable_journal > 0 {
        candidates.push(CleanupCandidate {
            id: "systemd-journal-vacuum".into(),
            category: StorageCategoryKind::SystemLogs,
            title: "Systemd Journal Logs (Vacuum to 50 MiB)".into(),
            description: format!(
                "Retains the most recent 50 MiB of system logs while reclaiming older archived journal entries (current usage: {:.1} MiB).",
                journal_bytes as f64 / (1024.0 * 1024.0)
            ),
            path_or_target: "/var/log/journal".into(),
            size_bytes: reclaimable_journal,
            safety: CleanupSafety::Safe,
            requires_elevation: true,
            command_preview: vec![
                "pkexec".into(),
                "journalctl".into(),
                "--vacuum-size=50M".into(),
            ],
            last_modified_epoch: None,
            item_count: None,
        });
    }

    // 8. User Thumbnail Cache (`~/.cache/thumbnails`)
    if let Some(cache_root) = dirs::cache_dir() {
        let thumbs = cache_root.join("thumbnails");
        if thumbs.is_dir() {
            let (size_bytes, count) = dir_size_bounded(&thumbs, 3, 50_000);
            if size_bytes > 0 {
                candidates.push(CleanupCandidate {
                    id: "user-thumbnails".into(),
                    category: StorageCategoryKind::UserCaches,
                    title: "Desktop Thumbnail Cache".into(),
                    description: format!(
                        "Clears cached image/video thumbnails inside {} ({count} files). Thumbnails regenerate automatically when browsing folders.",
                        thumbs.display()
                    ),
                    path_or_target: thumbs.to_string_lossy().into_owned(),
                    size_bytes,
                    safety: CleanupSafety::Safe,
                    requires_elevation: false,
                    command_preview: vec![
                        "clean-dir-children".into(),
                        thumbs.to_string_lossy().into_owned(),
                    ],
                    last_modified_epoch: fs::metadata(&thumbs).map(|m| m.mtime()).ok(),
                    item_count: Some(count),
                });
            }
        }
    }

    // 9. XDG Trash (`~/.local/share/Trash/files`)
    if let Some(data_root) = dirs::data_local_dir() {
        let trash_files = data_root.join("Trash/files");
        if trash_files.is_dir() {
            let (size_bytes, count) = dir_size_bounded(&trash_files, 5, 50_000);
            if size_bytes > 0 || count > 0 {
                candidates.push(CleanupCandidate {
                    id: "xdg-trash".into(),
                    category: StorageCategoryKind::Trash,
                    title: "Empty Trash".into(),
                    description: format!(
                        "Permanently deletes {count} item(s) in your Trash ({}). Deleted items cannot be recovered.",
                        trash_files.display()
                    ),
                    path_or_target: trash_files.to_string_lossy().into_owned(),
                    size_bytes,
                    safety: CleanupSafety::Review,
                    requires_elevation: false,
                    command_preview: vec![
                        "empty-trash".into(),
                        trash_files.to_string_lossy().into_owned(),
                    ],
                    last_modified_epoch: fs::metadata(&trash_files).map(|m| m.mtime()).ok(),
                    item_count: Some(count),
                });
            }
        }
    }

    candidates.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
    let total_reclaimable_bytes: u64 = candidates.iter().map(|c| c.size_bytes).sum();
    let safe_reclaimable_bytes: u64 = candidates
        .iter()
        .filter(|c| c.safety == CleanupSafety::Safe)
        .map(|c| c.size_bytes)
        .sum();

    if let Ok(mut cache) = runtime_cache().write() {
        cache.cleanup_candidates.clear();
        for c in &candidates {
            cache.cleanup_candidates.insert(c.id.clone(), c.clone());
        }
    }

    Ok(CleanupScanResult {
        scanned_at_ms: now_ms(),
        total_reclaimable_bytes,
        safe_reclaimable_bytes,
        candidates,
    })
}

// ============================================================================
// Commands 16 & 17: plan_cleanup & execute_cleanup
// ============================================================================

fn compute_cleanup_plan_hash(sorted_ids: &[String], commands_preview: &[Vec<String>]) -> String {
    let mut parts = vec!["cleanup".to_string()];
    parts.extend(sorted_ids.iter().cloned());
    for cmd in commands_preview {
        parts.push(cmd.join(" "));
    }
    compute_plan_hash(&parts)
}

pub fn plan_cleanup(state: &AppState, candidate_ids: Vec<String>) -> NexusResult<CleanupPlan> {
    if candidate_ids.is_empty() {
        return Err(NexusError::validation(
            "Select at least one cleanup candidate to plan",
        ));
    }

    // Ensure candidates are scanned if cache is empty.
    let cache_empty = runtime_cache()
        .read()
        .map(|c| c.cleanup_candidates.is_empty())
        .unwrap_or(true);
    if cache_empty {
        let _ = scan_cleanup_candidates(state)?;
    }

    let mut deduped: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for id in candidate_ids {
        let trimmed = id.trim().to_string();
        if !trimmed.is_empty() && seen.insert(trimmed.clone()) {
            deduped.push(trimmed);
        }
    }
    deduped.sort();

    let selected: Vec<CleanupCandidate> = {
        let cache = runtime_cache()
            .read()
            .map_err(|_| NexusError::internal("Failed to read cleanup cache"))?;
        let mut out = Vec::with_capacity(deduped.len());
        for id in &deduped {
            let item = cache.cleanup_candidates.get(id).cloned().ok_or_else(|| {
                NexusError::not_found(format!(
                    "Cleanup candidate '{id}' not found; re-run cleanup scan"
                ))
            })?;
            out.push(item);
        }
        out
    };

    let mut total_reclaim_bytes: u64 = 0;
    let mut requires_elevation = false;
    let mut commands_preview: Vec<Vec<String>> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    for cand in &selected {
        if cand.safety == CleanupSafety::Protected {
            return Err(NexusError::policy_blocked(
                format!("Protected item '{}' cannot be cleaned", cand.title),
                cand.path_or_target.clone(),
            ));
        }
        total_reclaim_bytes = total_reclaim_bytes.saturating_add(cand.size_bytes);
        requires_elevation |= cand.requires_elevation;
        commands_preview.push(cand.command_preview.clone());

        if cand.safety == CleanupSafety::Review || cand.safety == CleanupSafety::Caution {
            warnings.push(format!("{}: {}", cand.title, cand.description));
        }
    }

    let plan_hash = compute_cleanup_plan_hash(&deduped, &commands_preview);

    store_plan(
        state,
        &plan_hash,
        "cleanup",
        format!("Cleanup {} item(s)", deduped.len()),
        PlanPayload::Cleanup {
            candidate_ids: deduped.clone(),
            candidates: selected,
        },
    )?;

    Ok(CleanupPlan {
        plan_hash,
        candidate_ids: deduped,
        total_reclaim_bytes,
        requires_elevation,
        commands_preview,
        warnings,
    })
}

/// Safely remove direct child files/subdirectories inside an explicitly allowlisted user directory.
/// NEVER deletes the target directory itself and NEVER follows symlinks outside `allowed_parent`.
pub fn clean_children_inside_dir(target_dir: &Path, allowed_parent: &Path) -> NexusResult<u64> {
    let canonical_target = validate_path_within_roots(target_dir, &[allowed_parent.to_path_buf()])?;
    if !canonical_target.is_dir() || is_protected_path(&canonical_target) {
        return Err(NexusError::policy_blocked(
            "Target directory is not eligible for child cleanup",
            canonical_target.display().to_string(),
        ));
    }

    let mut reclaimed: u64 = 0;
    for entry_res in fs::read_dir(&canonical_target)? {
        let Ok(entry) = entry_res else { continue };
        let child = entry.path();
        let Ok(meta) = fs::symlink_metadata(&child) else {
            continue;
        };
        if meta.is_symlink() {
            let _ = fs::remove_file(&child);
            continue;
        }
        if meta.is_dir() {
            let (bytes, _) = dir_size_bounded(&child, 8, 50_000);
            if fs::remove_dir_all(&child).is_ok() {
                reclaimed = reclaimed.saturating_add(bytes);
            }
        } else if meta.is_file() {
            let len = meta.len();
            if fs::remove_file(&child).is_ok() {
                reclaimed = reclaimed.saturating_add(len);
            }
        }
    }
    Ok(reclaimed)
}

pub async fn execute_cleanup(
    state: &AppState,
    plan_hash: String,
    candidate_ids: Vec<String>,
    on_progress: Option<ProgressCallback>,
) -> NexusResult<CleanupExecutionResult> {
    let _op_guard = state.package_op_lock.lock().await;

    let mut requested_sorted: Vec<String> = candidate_ids
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    requested_sorted.sort();
    requested_sorted.dedup();

    let (_cached, payload_opt) = verify_and_consume_plan(state, &plan_hash, "cleanup")?;
    let candidates = match payload_opt {
        Some(PlanPayload::Cleanup {
            candidate_ids: planned_ids,
            candidates,
        }) => {
            if planned_ids != requested_sorted {
                return Err(NexusError::validation(
                    "Requested cleanup candidates do not match the verified cleanup plan",
                ));
            }
            candidates
        }
        _ => {
            return Err(NexusError::validation(
                "Cleanup plan payload missing; generate a new cleanup plan",
            ));
        }
    };

    let op_id = format!("cleanup-{}", uuid::Uuid::new_v4());
    let started = Instant::now();
    let total_items = candidates.len().max(1);
    let mut reclaimed_bytes: u64 = 0;
    let mut items_cleaned: usize = 0;
    let mut failed_items: Vec<CleanupFailure> = Vec::new();
    let mut any_elevated = false;

    for (idx, cand) in candidates.into_iter().enumerate() {
        any_elevated |= cand.requires_elevation;
        let pct = ((idx as f64) / (total_items as f64)) * 100.0;
        emit_progress(
            on_progress.as_ref(),
            &op_id,
            "cleaning",
            Some(pct),
            format!("Cleaning: {}", cand.title),
            false,
            false,
            None,
            None,
        );

        let item_res: NexusResult<u64> = match cand.id.as_str() {
            "pkg-cache-pacman" => {
                let before = dir_size_bounded(Path::new("/var/cache/pacman/pkg"), 2, 50_000).0;
                let spec = if find_binary("paccache").is_some() {
                    SafeCommandSpec::new("paccache", vec!["-rk2".into()], true)?
                } else {
                    SafeCommandSpec::new(
                        "pacman",
                        vec!["-Sc".into(), "--noconfirm".into()],
                        true,
                    )?
                };
                run_cleanup_command(spec, &op_id, on_progress.clone()).await?;
                let after = dir_size_bounded(Path::new("/var/cache/pacman/pkg"), 2, 50_000).0;
                Ok(before.saturating_sub(after))
            }
            "pkg-cache-apt" => {
                let before = dir_size_bounded(Path::new("/var/cache/apt/archives"), 2, 50_000).0;
                let spec = SafeCommandSpec::new("apt-get", vec!["clean".into()], true)?;
                run_cleanup_command(spec, &op_id, on_progress.clone()).await?;
                let after = dir_size_bounded(Path::new("/var/cache/apt/archives"), 2, 50_000).0;
                Ok(before.saturating_sub(after))
            }
            "pkg-cache-dnf" => {
                let before = dir_size_bounded(Path::new("/var/cache/dnf"), 3, 50_000).0;
                let spec =
                    SafeCommandSpec::new("dnf", vec!["clean".into(), "packages".into()], true)?;
                run_cleanup_command(spec, &op_id, on_progress.clone()).await?;
                let after = dir_size_bounded(Path::new("/var/cache/dnf"), 3, 50_000).0;
                Ok(before.saturating_sub(after))
            }
            "flatpak-unused-runtimes" => {
                let spec = SafeCommandSpec::new(
                    "flatpak",
                    vec!["uninstall".into(), "--unused".into(), "-y".into()],
                    false,
                )?;
                run_cleanup_command(spec, &op_id, on_progress.clone()).await?;
                Ok(cand.size_bytes)
            }
            "orphans-pacman" => {
                let pkgs: Vec<String> = cand
                    .path_or_target
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                if pkgs.is_empty() {
                    Ok(0)
                } else {
                    for p in &pkgs {
                        validate_package_name(p)?;
                        if is_essential_package(p) {
                            return Err(NexusError::policy_blocked(
                                format!("Refusing to remove essential package '{p}' during cleanup"),
                                "Protected by NEXUS safety policy.",
                            ));
                        }
                    }
                    let mut args = vec!["-Rns".into(), "--noconfirm".into(), "--".into()];
                    args.extend(pkgs);
                    let spec = SafeCommandSpec::new("pacman", args, true)?;
                    run_cleanup_command(spec, &op_id, on_progress.clone()).await?;
                    Ok(cand.size_bytes)
                }
            }
            "systemd-journal-vacuum" => {
                let before = measure_journal_disk_usage();
                let spec = SafeCommandSpec::new(
                    "journalctl",
                    vec!["--vacuum-size=50M".into()],
                    true,
                )?;
                run_cleanup_command(spec, &op_id, on_progress.clone()).await?;
                let after = measure_journal_disk_usage();
                Ok(before.saturating_sub(after))
            }
            "user-thumbnails" | "pkg-cache-yay" | "pkg-cache-paru" => {
                let cache_root = dirs::cache_dir()
                    .ok_or_else(|| NexusError::internal("Cannot determine XDG cache directory"))?;
                let target = PathBuf::from(&cand.path_or_target);
                tokio::task::spawn_blocking(move || clean_children_inside_dir(&target, &cache_root))
                    .await
                    .map_err(|e| NexusError::internal(format!("cache cleanup panicked: {e}")))?
            }
            "xdg-trash" => {
                let data_root = dirs::data_local_dir()
                    .ok_or_else(|| NexusError::internal("Cannot determine XDG data directory"))?;
                let trash_root = data_root.join("Trash");
                let files_dir = trash_root.join("files");
                let info_dir = trash_root.join("info");
                tokio::task::spawn_blocking(move || {
                    let freed = clean_children_inside_dir(&files_dir, &trash_root)?;
                    if info_dir.is_dir() {
                        let _ = clean_children_inside_dir(&info_dir, &trash_root);
                    }
                    Ok(freed)
                })
                .await
                .map_err(|e| NexusError::internal(format!("trash cleanup panicked: {e}")))?
            }
            other => Err(NexusError::validation(format!(
                "Unsupported cleanup candidate '{other}'"
            ))),
        };

        match item_res {
            Ok(freed) => {
                reclaimed_bytes = reclaimed_bytes.saturating_add(freed);
                items_cleaned += 1;
            }
            Err(err) => {
                failed_items.push(CleanupFailure {
                    candidate_id: cand.id,
                    reason: err.to_string(),
                });
            }
        }
    }

    invalidate_software_caches();
    let success = failed_items.is_empty();
    let duration_ms = started.elapsed().as_millis() as u64;

    record_audit_best_effort(
        state,
        "execute_cleanup",
        &requested_sorted.join(","),
        any_elevated,
        if success { "success" } else { "failed" },
        &format!("cleaned={items_cleaned}, reclaimed={reclaimed_bytes}B"),
    );

    emit_progress(
        on_progress.as_ref(),
        &op_id,
        if success { "completed" } else { "failed" },
        Some(100.0),
        format!(
            "Cleanup finished: {} item(s) cleaned, {} bytes reclaimed",
            items_cleaned, reclaimed_bytes
        ),
        !success,
        true,
        Some(success),
        (!success).then(|| {
            failed_items
                .iter()
                .map(|f| format!("{}: {}", f.candidate_id, f.reason))
                .collect::<Vec<_>>()
                .join("; ")
        }),
    );

    Ok(CleanupExecutionResult {
        success,
        reclaimed_bytes,
        items_cleaned,
        failed_items,
        duration_ms,
    })
}

async fn run_cleanup_command(
    mut spec: SafeCommandSpec,
    op_id: &str,
    on_progress: Option<ProgressCallback>,
) -> NexusResult<()> {
    spec.timeout_secs = Some(300);
    let op_clone = op_id.to_string();
    let out = tokio::task::spawn_blocking(move || {
        run_safe_command_streaming(&spec, &op_clone, on_progress.as_ref())
    })
    .await
    .map_err(|e| NexusError::internal(format!("Cleanup command panicked: {e}")))??;

    if out.exit_code == Some(0) {
        Ok(())
    } else {
        Err(NexusError::command_failed(
            format!("Cleanup command exited with code {:?}", out.exit_code),
            Some(summarize_output(&out.stderr, 1024)),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_children_inside_tempdir_deletes_only_children_and_blocks_escape() {
        let base = std::env::temp_dir().join(format!("nexus-clean-test-{}", uuid::Uuid::new_v4()));
        let thumbs = base.join("thumbnails");
        fs::create_dir_all(thumbs.join("normal")).unwrap();
        fs::write(thumbs.join("normal/img.png"), vec![1u8; 4096]).unwrap();
        fs::write(thumbs.join("top.png"), vec![2u8; 1024]).unwrap();

        let freed = clean_children_inside_dir(&thumbs, &base).expect("clean children");
        assert_eq!(freed, 5120);
        // Directory itself MUST still exist; children removed!
        assert!(thumbs.is_dir());
        assert_eq!(fs::read_dir(&thumbs).unwrap().count(), 0);

        // Trying to clean base itself or `/etc` MUST fail!
        assert!(clean_children_inside_dir(&base, &base).is_err());
        assert!(clean_children_inside_dir(Path::new("/etc"), &base).is_err());

        let _ = fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn cleanup_plan_hash_mismatch_rejected_and_readonly_scan_works() {
        let state = AppState::new();
        let scan = scan_cleanup_candidates(&state).expect("readonly cleanup scan");
        // Verify zero candidates ever point to protected system dirs or ~/.config
        for c in &scan.candidates {
            assert!(!c.path_or_target.contains("/.config"));
            assert!(!is_protected_path(Path::new(&c.path_or_target)));
        }

        if let Some(first) = scan.candidates.first() {
            let plan = plan_cleanup(&state, vec![first.id.clone()]).expect("plan cleanup");
            assert_eq!(plan.plan_hash.len(), 64);

            // Executing with tampered hash MUST fail without touching anything!
            let bad = execute_cleanup(
                &state,
                "f".repeat(64),
                vec![first.id.clone()],
                None,
            )
            .await;
            assert!(bad.is_err());
        }
        eprintln!(
            "[HOST SMOKE] Cleanup: candidates={}, total_reclaimable={}B, safe_reclaimable={}B",
            scan.candidates.len(),
            scan.total_reclaimable_bytes,
            scan.safe_reclaimable_bytes
        );
        for c in &scan.candidates {
            eprintln!(
                "  - {} ({:?}): {}B",
                c.id, c.safety, c.size_bytes
            );
        }
    }
}
