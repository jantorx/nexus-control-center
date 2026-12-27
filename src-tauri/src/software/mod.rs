//! Unified software library, installers, packages & storage accounting domain.
//!
//! Submodules:
//! - `library`: Multi-source `.desktop`/native/Flatpak/Snap/AppImage discovery & deduplication
//! - `uninstall`: Two-phase safe uninstall planner & executor with user-data awareness
//! - `installers`: Downloaded `.AppImage`/`.deb`/`.rpm`/`.pkg.tar.zst`/`.flatpakref` scanner
//! - `packages`: Multi-distro adapters (`pacman`/`paru`/`yay`, `flatpak`, `snap`, `apt`, `dnf`, `zypper`)
//! - `storage`: Multi-layer disk accounting (binaries, shared runtimes, caches, configs, logs, trash)
//! - `cleanup`: Two-phase safe cleanup scanner, planner & executor

pub mod cleanup;
pub mod installers;
pub mod library;
pub mod packages;
pub mod storage;
pub mod uninstall;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{NexusError, NexusResult};
use crate::models::{
    CleanupCandidate, DownloadedInstaller, PackageOperationProgressEvent, SoftwareLibrarySnapshot,
    StorageOverview, UpdateSummary,
};
use crate::security::{
    resolve_binary_path, run_command_streaming, validate_safe_path, CommandRunner,
    SafeCommandOutput, SafeCommandSpec, SystemCommandRunner,
};
use crate::state::{AppState, CachedPlan};

/// Maximum age of a cached two-phase confirmation plan before expiration (30 minutes).
const PLAN_TTL_MS: i64 = 30 * 60 * 1000;
/// Default TTL for cached library / storage snapshots (60 seconds).
pub(crate) const SNAPSHOT_TTL_MS: i64 = 60 * 1000;

/// Callback invoked for live progress events (`nexus://pkg-progress`).
pub type ProgressCallback = Arc<dyn Fn(PackageOperationProgressEvent) + Send + Sync>;

/// Detailed cached plan payload paired with `AppState.cached_plans` for exact verification.
#[derive(Debug, Clone)]
pub(crate) enum PlanPayload {
    Uninstall {
        canonical_id: String,
        source: crate::models::SoftwareSource,
        package_id: String,
        optional_user_data_paths: Vec<PathBuf>,
        command_preview: Vec<String>,
        requires_elevation: bool,
        remove_orphans: bool,
        estimated_reclaim_bytes: u64,
    },
    Installer {
        installer_id: String,
        file_path: PathBuf,
        action: crate::models::InstallerActionKind,
        destination_path: Option<PathBuf>,
        requires_elevation: bool,
    },
    PackageOp {
        operation_id: String,
        kind: crate::models::PackageOperationKind,
        source: crate::models::SoftwareSource,
        packages: Vec<String>,
        affected_packages: Vec<String>,
        remove_unused_deps: bool,
        command_preview: Vec<String>,
    },
    Cleanup {
        candidate_ids: Vec<String>,
        candidates: Vec<CleanupCandidate>,
    },
}

/// Process-local runtime cache for expensive scans and active plan payloads.
#[derive(Default)]
pub(crate) struct SoftwareRuntimeCache {
    pub library: Option<(i64, SoftwareLibrarySnapshot, library::LibraryIndex)>,
    pub installers: HashMap<String, DownloadedInstaller>,
    pub installer_allowed_dirs: Vec<PathBuf>,
    pub cleanup_candidates: HashMap<String, CleanupCandidate>,
    pub storage_overview: Option<(i64, StorageOverview)>,
    pub updates: Option<(i64, UpdateSummary)>,
    pub plan_payloads: HashMap<String, PlanPayload>,
}

static RUNTIME_CACHE: OnceLock<RwLock<SoftwareRuntimeCache>> = OnceLock::new();

pub(crate) fn runtime_cache() -> &'static RwLock<SoftwareRuntimeCache> {
    RUNTIME_CACHE.get_or_init(|| RwLock::new(SoftwareRuntimeCache::default()))
}

pub(crate) fn invalidate_software_caches() {
    if let Ok(mut cache) = runtime_cache().write() {
        cache.library = None;
        cache.storage_overview = None;
        cache.cleanup_candidates.clear();
    }
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_progress(
    cb: Option<&ProgressCallback>,
    operation_id: &str,
    stage: &str,
    percent: Option<f64>,
    line: impl Into<String>,
    is_stderr: bool,
    finished: bool,
    success: Option<bool>,
    error_message: Option<String>,
) {
    if let Some(callback) = cb {
        callback(PackageOperationProgressEvent {
            operation_id: operation_id.to_string(),
            stage: stage.to_string(),
            percent,
            line: line.into(),
            is_stderr,
            finished,
            success,
            error_message,
        });
    }
}

/// Store a two-phase confirmation plan in `state.cached_plans` and local payload cache.
pub(crate) fn store_plan(
    state: &AppState,
    plan_hash: &str,
    kind: &str,
    summary: String,
    payload: PlanPayload,
) -> NexusResult<()> {
    let created_at_ms = now_ms();
    {
        let mut plans = state
            .cached_plans
            .write()
            .map_err(|_| NexusError::internal("Failed to lock cached_plans"))?;
        // Prune expired plans opportunistically.
        plans.retain(|_, p| created_at_ms - p.created_at_ms <= PLAN_TTL_MS);
        plans.insert(
            plan_hash.to_string(),
            CachedPlan {
                plan_hash: plan_hash.to_string(),
                kind: kind.to_string(),
                summary,
                created_at_ms,
            },
        );
    }

    if let Ok(mut cache) = runtime_cache().write() {
        cache.plan_payloads.insert(plan_hash.to_string(), payload);
    }

    Ok(())
}

/// Verify and consume a previously generated plan hash from `state.cached_plans`.
pub(crate) fn verify_and_consume_plan(
    state: &AppState,
    plan_hash: &str,
    expected_kind: &str,
) -> NexusResult<(CachedPlan, Option<PlanPayload>)> {
    if plan_hash.trim().is_empty() || plan_hash.len() != 64 {
        return Err(NexusError::validation(
            "Invalid or missing planHash; re-run preview before executing",
        ));
    }

    let now = now_ms();
    let cached = {
        let mut plans = state
            .cached_plans
            .write()
            .map_err(|_| NexusError::internal("Failed to lock cached_plans"))?;
        match plans.get(plan_hash) {
            None => {
                return Err(NexusError::validation(
                    "Plan hash not found or already consumed; please generate a fresh preview",
                ));
            }
            Some(entry) if entry.kind != expected_kind => {
                return Err(NexusError::validation_with_details(
                    "Plan hash does not match this operation type",
                    format!("expected '{}', found '{}'", expected_kind, entry.kind),
                ));
            }
            Some(entry) if now - entry.created_at_ms > PLAN_TTL_MS => {
                plans.remove(plan_hash);
                return Err(NexusError::conflict(
                    "Confirmation plan has expired; please preview the operation again",
                ));
            }
            Some(_) => plans.remove(plan_hash).expect("verified entry"),
        }
    };

    let payload = runtime_cache()
        .write()
        .ok()
        .and_then(|mut c| c.plan_payloads.remove(plan_hash));

    Ok((cached, payload))
}

/// Locate an allowlisted system binary strictly inside `crate::security::TRUSTED_BIN_DIRS`.
pub fn find_binary(name: &str) -> Option<PathBuf> {
    resolve_binary_path(name).ok()
}

pub(crate) fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111 != 0),
        Err(_) => false,
    }
}

/// Execute an allowlisted `SafeCommandSpec` synchronously via `crate::security::SystemCommandRunner`.
pub(crate) fn run_safe_command(spec: &SafeCommandSpec) -> NexusResult<SafeCommandOutput> {
    SystemCommandRunner::default().run(spec)
}

/// Execute an allowlisted `SafeCommandSpec` with line-by-line progress streaming via `crate::security::run_command_streaming`.
pub(crate) fn run_safe_command_streaming(
    spec: &SafeCommandSpec,
    operation_id: &str,
    on_progress: Option<&ProgressCallback>,
) -> NexusResult<SafeCommandOutput> {
    let op_id = operation_id.to_string();
    let cb = on_progress.cloned();
    run_command_streaming(spec, move |line, is_stderr| {
        emit_progress(
            cb.as_ref(),
            &op_id,
            "running",
            None,
            line,
            is_stderr,
            false,
            None,
            None,
        );
    })
}

/// Parse human-readable sizes like `"539.3 MB"`, `"539,3\u{202f}MB"`, `"47.7M"`, `"1.2 GiB"`, `"650.2 kB"`.
pub fn parse_human_size(raw: &str) -> Option<u64> {
    let cleaned = raw
        .trim()
        .replace(['\u{00a0}', '\u{202f}'], " ")
        .replace(',', ".");
    if cleaned.is_empty() {
        return None;
    }

    // Split leading numeric part and trailing unit.
    let mut num_end = 0;
    for (idx, ch) in cleaned.char_indices() {
        if ch.is_ascii_digit() || ch == '.' {
            num_end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    if num_end == 0 {
        return None;
    }

    let value: f64 = cleaned[..num_end].parse().ok()?;
    if !value.is_finite() || value < 0.0 {
        return None;
    }

    let unit = cleaned[num_end..].trim().to_ascii_lowercase();
    let multiplier: f64 = match unit.as_str() {
        "" | "b" | "bytes" => 1.0,
        "k" | "kb" => 1_000.0,
        "kib" => 1_024.0,
        "m" | "mb" => 1_000_000.0,
        "mib" => 1_048_576.0,
        "g" | "gb" => 1_000_000_000.0,
        "gib" => 1_073_741_824.0,
        "t" | "tb" => 1_000_000_000_000.0,
        "tib" => 1_099_511_627_776.0,
        _ => return None,
    };

    Some((value * multiplier).round() as u64)
}

/// Measure total file size and regular file count under `path` without following symlinks.
pub fn dir_size_bounded(path: &Path, max_depth: usize, max_entries: usize) -> (u64, usize) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return (0, 0);
    };
    if meta.is_symlink() {
        return (0, 0);
    }
    if meta.is_file() {
        return (meta.len(), 1);
    }
    if !meta.is_dir() {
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

/// Validate a path is non-empty, contains no parent traversal, is not protected, and stays
/// strictly inside `allowed_roots` (never equal to a root itself).
/// Delegates core validation to [`crate::security::validate_safe_path`].
pub fn validate_path_within_roots(path: &Path, allowed_roots: &[PathBuf]) -> NexusResult<PathBuf> {
    let canonical = validate_safe_path(path, allowed_roots)?;
    if allowed_roots
        .iter()
        .filter_map(|root| fs::canonicalize(root).ok())
        .any(|canon_root| canonical == canon_root)
    {
        return Err(NexusError::policy_blocked(
            "Target path must be strictly inside allowed safe directories",
            canonical.display().to_string(),
        ));
    }
    Ok(canonical)
}

/// Validate a user-owned path inside `$HOME` (rejecting `$HOME` root itself and protected paths).
pub fn validate_user_home_subpath(path: &Path) -> NexusResult<PathBuf> {
    let home = dirs::home_dir()
        .ok_or_else(|| NexusError::internal("Unable to determine user home directory"))?;
    validate_path_within_roots(path, &[home])
}

/// Best-effort audit log write delegating to [`crate::core::audit::record_audit_entry`].
pub(crate) fn record_audit_best_effort(
    state: &AppState,
    action: &str,
    target: &str,
    elevated: bool,
    outcome: &str,
    detail: &str,
) {
    crate::core::audit::record_audit_entry(
        state,
        "software",
        action,
        target,
        elevated,
        outcome,
        if detail.is_empty() {
            None
        } else {
            Some(detail)
        },
    );
}

/// Truncate long stdout/stderr output cleanly for UI summaries.
pub(crate) fn summarize_output(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let truncated: String = trimmed.chars().take(max_chars).collect();
    format!("{truncated}… [truncated]")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::compute_plan_hash;

    #[test]
    fn parses_human_sizes_across_locales_and_units() {
        assert_eq!(parse_human_size("539.3 MB"), Some(539_300_000));
        assert_eq!(parse_human_size("539,3\u{202f}MB"), Some(539_300_000));
        assert_eq!(parse_human_size("539.3\u{00a0}MB"), Some(539_300_000));
        assert_eq!(parse_human_size("650.2 kB"), Some(650_200));
        assert_eq!(parse_human_size("1.7 GB"), Some(1_700_000_000));
        assert_eq!(parse_human_size("47.7M"), Some(47_700_000));
        assert_eq!(parse_human_size("2 GiB"), Some(2_147_483_648));
        assert_eq!(parse_human_size("512 B"), Some(512));
        assert_eq!(parse_human_size(""), None);
        assert_eq!(parse_human_size("invalid"), None);
    }

    #[test]
    fn plan_hash_store_verify_and_mismatch_rejection() {
        let state = AppState::new();
        let hash = compute_plan_hash(&["test".into(), "pkg".into()]);
        store_plan(
            &state,
            &hash,
            "package_op",
            "test summary".into(),
            PlanPayload::PackageOp {
                operation_id: "op-1".into(),
                kind: crate::models::PackageOperationKind::Install,
                source: crate::models::SoftwareSource::Pacman,
                packages: vec!["htop".into()],
                affected_packages: vec!["htop".into()],
                remove_unused_deps: false,
                command_preview: vec!["pkexec".into(), "pacman".into(), "-S".into(), "--noconfirm".into(), "--".into(), "htop".into()],
            },
        )
        .expect("store plan");

        // Wrong kind rejected without consuming valid plan
        assert!(verify_and_consume_plan(&state, &hash, "cleanup").is_err());

        // Mismatched hash rejected
        let wrong_hash = compute_plan_hash(&["other".into()]);
        assert!(verify_and_consume_plan(&state, &wrong_hash, "package_op").is_err());

        // Valid hash verifies and consumes once
        let (cached, payload) =
            verify_and_consume_plan(&state, &hash, "package_op").expect("valid plan");
        assert_eq!(cached.plan_hash, hash);
        assert!(payload.is_some());

        // Replaying the same hash is rejected
        assert!(verify_and_consume_plan(&state, &hash, "package_op").is_err());
    }

    #[test]
    fn path_validation_blocks_traversal_and_protected_roots() {
        let tmp = std::env::temp_dir().join(format!("nexus-path-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).expect("create tempdir");
        let child = tmp.join("safe.deb");
        fs::write(&child, b"test").expect("write child");

        assert!(validate_path_within_roots(&child, &[tmp.clone()]).is_ok());
        // Cannot target the allowed root directory itself
        assert!(validate_path_within_roots(&tmp, &[tmp.clone()]).is_err());
        // Traversal rejected
        let traversal = tmp.join("..").join("etc").join("passwd");
        assert!(validate_path_within_roots(&traversal, &[tmp.clone()]).is_err());
        // Protected path rejected
        assert!(validate_path_within_roots(Path::new("/etc"), &[PathBuf::from("/")]).is_err());

        let _ = fs::remove_dir_all(&tmp);
    }
}
