//! Two-phase safe application uninstallation planner and executor.
//!
//! Safety invariants:
//! - Essential OS packages are strictly blocked (`RiskLevel::Blocked`, `PolicyBlocked`).
//! - User config/data/cache cleanup is STRICTLY opt-in (`request.remove_user_data`, default false)
//!   and every deleted path is re-validated inside `$HOME` and never protected.
//! - Every execution verifies `plan_hash` against `state.cached_plans` and holds `state.package_op_lock`.
//! - Native commands execute strictly via explicit `argv` (with `pkexec` when elevated).

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use crate::error::{NexusError, NexusResult};
use crate::models::{
    RiskLevel, SoftwareSource, StoragePathItem, UninstallPlan, UninstallRequest, UninstallResult,
};
use crate::security::{
    compute_plan_hash, is_essential_package, is_protected_path, validate_package_name,
    SafeCommandSpec,
};
use crate::software::library::{discover_app_user_paths, ensure_library_cached};
use crate::software::{
    emit_progress, invalidate_software_caches, record_audit_best_effort,
    run_safe_command_streaming, store_plan, summarize_output, validate_path_within_roots,
    validate_user_home_subpath, verify_and_consume_plan, PlanPayload, ProgressCallback,
};
use crate::state::AppState;

fn compute_uninstall_plan_hash(
    canonical_id: &str,
    source: SoftwareSource,
    package_id: &str,
    remove_orphans: bool,
    command_preview: &[String],
) -> String {
    let mut parts = vec![
        "uninstall".to_string(),
        canonical_id.to_string(),
        format!("{source:?}"),
        package_id.to_string(),
        format!("remove_orphans={remove_orphans}"),
    ];
    parts.extend(command_preview.iter().cloned());
    compute_plan_hash(&parts)
}

fn allowed_appimage_roots(state: &AppState) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = state
        .current_settings()
        .security
        .installer_scan_dirs
        .into_iter()
        .map(PathBuf::from)
        .collect();
    if roots.is_empty() {
        if let Some(dl) = dirs::download_dir() {
            roots.push(dl);
        }
    }
    if let Some(home) = dirs::home_dir() {
        let apps_dir = home.join("Applications");
        if !roots.contains(&apps_dir) {
            roots.push(apps_dir);
        }
    }
    roots
}

fn user_applications_dir() -> NexusResult<PathBuf> {
    let base = dirs::data_local_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join(".local/share")))
        .ok_or_else(|| NexusError::internal("Unable to determine user data directory"))?;
    Ok(base.join("applications"))
}

/// Strictly validate that a user-owned AppImage or `.desktop` file is non-symlink,
/// matches the expected extension, and lives inside its allowed directory.
fn validate_removable_user_file(
    state: &AppState,
    source: SoftwareSource,
    target_path: &std::path::Path,
) -> NexusResult<PathBuf> {
    let meta = fs::symlink_metadata(target_path).map_err(|err| {
        NexusError::not_found(format!(
            "Target file '{}' does not exist: {err}",
            target_path.display()
        ))
    })?;
    if meta.file_type().is_symlink() {
        return Err(NexusError::policy_blocked(
            "Refusing to remove symlink target directly",
            target_path.display().to_string(),
        ));
    }
    if !meta.is_file() {
        return Err(NexusError::validation(
            "Target path is not a regular file",
        ));
    }

    let file_name = target_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match source {
        SoftwareSource::Appimage => {
            if !file_name.ends_with(".appimage") {
                return Err(NexusError::policy_blocked(
                    "AppImage uninstall only permits files ending in .appimage",
                    target_path.display().to_string(),
                ));
            }
            let roots = allowed_appimage_roots(state);
            validate_path_within_roots(target_path, &roots)
        }
        SoftwareSource::Desktop => {
            if !file_name.ends_with(".desktop") {
                return Err(NexusError::policy_blocked(
                    "Desktop entry uninstall only permits .desktop files",
                    target_path.display().to_string(),
                ));
            }
            let apps_dir = user_applications_dir()?;
            validate_path_within_roots(target_path, &[apps_dir])
        }
        other => Err(NexusError::validation(format!(
            "Direct user-file removal is not supported for source '{other:?}'"
        ))),
    }
}

fn build_uninstall_spec(
    source: SoftwareSource,
    package_id: &str,
    remove_orphans: bool,
) -> NexusResult<Option<SafeCommandSpec>> {
    match source {
        SoftwareSource::Pacman | SoftwareSource::Aur => {
            validate_package_name(package_id)?;
            let flag = if remove_orphans { "-Rns" } else { "-R" };
            Ok(Some(SafeCommandSpec::new(
                "pacman",
                vec![flag.into(), "--noconfirm".into(), "--".into(), package_id.into()],
                true,
            )?))
        }
        SoftwareSource::Apt => {
            validate_package_name(package_id)?;
            Ok(Some(SafeCommandSpec::new(
                "apt-get",
                vec!["remove".into(), "-y".into(), "--".into(), package_id.into()],
                true,
            )?))
        }
        SoftwareSource::Dnf => {
            validate_package_name(package_id)?;
            Ok(Some(SafeCommandSpec::new(
                "dnf",
                vec!["remove".into(), "-y".into(), "--".into(), package_id.into()],
                true,
            )?))
        }
        SoftwareSource::Zypper => {
            validate_package_name(package_id)?;
            Ok(Some(SafeCommandSpec::new(
                "zypper",
                vec![
                    "--non-interactive".into(),
                    "remove".into(),
                    "--".into(),
                    package_id.into(),
                ],
                true,
            )?))
        }
        SoftwareSource::Flatpak => {
            validate_package_name(package_id)?;
            Ok(Some(SafeCommandSpec::new(
                "flatpak",
                vec![
                    "uninstall".into(),
                    "-y".into(),
                    "--".into(),
                    package_id.into(),
                ],
                false,
            )?))
        }
        SoftwareSource::Snap => {
            validate_package_name(package_id)?;
            Ok(Some(SafeCommandSpec::new(
                "snap",
                vec!["remove".into(), "--".into(), package_id.into()],
                true,
            )?))
        }
        SoftwareSource::Appimage | SoftwareSource::Desktop | SoftwareSource::LocalBinary => {
            // Handled via validated in-home file removal, not a package manager command.
            Ok(None)
        }
        other => Err(NexusError::validation(format!(
            "Uninstalling source '{other:?}' is not supported automatically"
        ))),
    }
}

/// Command 4: Preview uninstall plan with exact command, reverse deps, and opt-in user paths.
pub fn plan_software_uninstall(
    state: &AppState,
    canonical_id: String,
    source: SoftwareSource,
    package_id: String,
) -> NexusResult<UninstallPlan> {
    if canonical_id.trim().is_empty() || package_id.trim().is_empty() {
        return Err(NexusError::validation(
            "canonicalId and packageId must not be empty",
        ));
    }

    let (snapshot, index) = ensure_library_cached(state)?;
    let app_opt = snapshot.apps.iter().find(|a| a.canonical_id == canonical_id);

    let is_essential = is_essential_package(&package_id)
        || app_opt.map(|a| a.is_essential).unwrap_or(false);

    let mut warnings = Vec::new();
    let mut reverse_dependencies = Vec::new();
    let mut estimated_reclaim_bytes: u64 = 0;

    if let Some(pkg) = index.native_index.packages.get(&package_id) {
        reverse_dependencies = pkg.required_by.clone();
        estimated_reclaim_bytes = pkg.installed_size_bytes;
    } else if source == SoftwareSource::Flatpak {
        if let Some(fp) = index.flatpak_apps.get(&package_id) {
            estimated_reclaim_bytes = fp.size_bytes;
        }
    } else if let Some(app) = app_opt {
        if let Some(inst) = app
            .instances
            .iter()
            .find(|i| i.source == source && i.package_id == package_id)
        {
            estimated_reclaim_bytes = inst.install_size_bytes;
        }
    }

    // Build exact command preview (or file removal preview for AppImage/Desktop).
    let (command_preview, requires_elevation) = match build_uninstall_spec(source, &package_id, false)? {
        Some(spec) => (spec.preview_argv(), spec.elevated),
        None => {
            let app = app_opt.ok_or_else(|| {
                NexusError::not_found(format!(
                    "Application '{canonical_id}' not found in software library"
                ))
            })?;
            let inst = app
                .instances
                .iter()
                .find(|i| i.source == source && i.package_id == package_id)
                .ok_or_else(|| {
                    NexusError::policy_blocked(
                        "Requested packageId does not match any discovered instance for this app",
                        format!("{canonical_id}: {source:?} {package_id}"),
                    )
                })?;

            // Validate user-owned AppImage or `.desktop` file strictly within allowed dirs & non-symlink.
            let target_file = if source == SoftwareSource::Appimage {
                PathBuf::from(&inst.package_id)
            } else {
                app.desktop_file_path
                    .as_ref()
                    .map(PathBuf::from)
                    .ok_or_else(|| {
                        NexusError::not_found(
                            "No removable user desktop launcher found for this entry",
                        )
                    })?
            };
            let validated = validate_removable_user_file(state, source, &target_file)?;
            (
                vec!["remove-user-file".into(), validated.to_string_lossy().into_owned()],
                false,
            )
        }
    };

    if is_essential {
        warnings.push(format!(
            "BLOCKED: '{}' is an essential operating system package and cannot be uninstalled through NEXUS.",
            package_id
        ));
    }

    if !reverse_dependencies.is_empty() {
        warnings.push(format!(
            "{} other package(s) depend on '{}': {}. Removing it may break dependent software.",
            reverse_dependencies.len(),
            package_id,
            reverse_dependencies
                .iter()
                .take(8)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    // Optional user config/data/cache paths — strictly opt-in!
    let fp_ids = if source == SoftwareSource::Flatpak {
        vec![package_id.clone()]
    } else {
        Vec::new()
    };
    let optional_user_data_paths: Vec<StoragePathItem> =
        discover_app_user_paths(&canonical_id, std::slice::from_ref(&package_id), &fp_ids);

    if !optional_user_data_paths.is_empty() {
        warnings.push(
            "User configuration and data directories are kept by default unless you explicitly opt in to remove them."
                .into(),
        );
    }

    let risk_level = if is_essential {
        RiskLevel::Blocked
    } else if !reverse_dependencies.is_empty()
        || app_opt.map(|a| a.is_system_component).unwrap_or(false)
    {
        RiskLevel::Danger
    } else if requires_elevation {
        RiskLevel::Caution
    } else {
        RiskLevel::Safe
    };

    let plan_hash = compute_uninstall_plan_hash(
        &canonical_id,
        source,
        &package_id,
        false,
        &command_preview,
    );

    if !is_essential {
        let user_path_bufs: Vec<PathBuf> = optional_user_data_paths
            .iter()
            .map(|p| PathBuf::from(&p.path))
            .collect();
        store_plan(
            state,
            &plan_hash,
            "uninstall",
            format!("Uninstall {} ({:?}: {})", canonical_id, source, package_id),
            PlanPayload::Uninstall {
                canonical_id: canonical_id.clone(),
                source,
                package_id: package_id.clone(),
                optional_user_data_paths: user_path_bufs,
                command_preview: command_preview.clone(),
                requires_elevation,
                remove_orphans: false,
                estimated_reclaim_bytes,
            },
        )?;
    }

    Ok(UninstallPlan {
        plan_hash,
        canonical_id,
        target_source: source,
        package_id: package_id.clone(),
        command_preview,
        requires_elevation,
        affected_packages: vec![package_id],
        reverse_dependencies,
        estimated_reclaim_bytes,
        optional_user_data_paths,
        is_essential,
        risk_level,
        warnings,
    })
}

/// Command 5: Execute verified uninstall plan under `state.package_op_lock`.
pub async fn execute_software_uninstall(
    state: &AppState,
    request: UninstallRequest,
    on_progress: Option<ProgressCallback>,
) -> NexusResult<UninstallResult> {
    let _op_guard = state.package_op_lock.lock().await;

    if is_essential_package(&request.package_id) {
        record_audit_best_effort(
            state,
            "uninstall_software",
            &request.package_id,
            true,
            "denied",
            "Essential package removal blocked",
        );
        return Err(NexusError::policy_blocked(
            format!("Essential system package '{}' cannot be uninstalled", request.package_id),
            "Protected by NEXUS safety policy.",
        ));
    }

    let (_cached, payload_opt) = verify_and_consume_plan(state, &request.plan_hash, "uninstall")?;
    let (planned_paths, planned_preview, planned_elevated, planned_remove_orphans, estimated_reclaim) =
        match payload_opt {
            Some(PlanPayload::Uninstall {
                canonical_id,
                source,
                package_id,
                optional_user_data_paths,
                command_preview,
                requires_elevation,
                remove_orphans,
                estimated_reclaim_bytes,
            }) => {
                if canonical_id != request.canonical_id
                    || source != request.source
                    || package_id != request.package_id
                {
                    return Err(NexusError::validation(
                        "Uninstall request does not match the verified plan parameters",
                    ));
                }
                if request.remove_orphans != remove_orphans {
                    return Err(NexusError::validation(
                        "Uninstall flags do not match the verified plan; generate a fresh preview",
                    ));
                }
                let expected_hash = compute_uninstall_plan_hash(
                    &canonical_id,
                    source,
                    &package_id,
                    remove_orphans,
                    &command_preview,
                );
                crate::security::verify_plan_hash(&request.plan_hash, &expected_hash)?;
                (
                    optional_user_data_paths,
                    command_preview,
                    requires_elevation,
                    remove_orphans,
                    estimated_reclaim_bytes,
                )
            }
            _ => {
                return Err(NexusError::validation(
                    "Uninstall plan payload missing; generate a new uninstall plan",
                ));
            }
        };

    let op_id = format!("uninstall-{}", uuid::Uuid::new_v4());
    let started = Instant::now();

    emit_progress(
        on_progress.as_ref(),
        &op_id,
        "starting",
        Some(5.0),
        format!(
            "Uninstalling '{}' ({:?}): {}",
            request.package_id,
            request.source,
            planned_preview.join(" ")
        ),
        false,
        false,
        None,
        None,
    );

    let (success, output_summary) =
        match build_uninstall_spec(request.source, &request.package_id, planned_remove_orphans)? {
            Some(mut spec) => {
                if spec.preview_argv() != planned_preview {
                    return Err(NexusError::validation(
                        "Resolved uninstall command no longer matches the verified plan preview",
                    ));
                }
                spec.timeout_secs = Some(600);
                let op_clone = op_id.clone();
                let progress_clone = on_progress.clone();
                let out = tokio::task::spawn_blocking(move || {
                    run_safe_command_streaming(&spec, &op_clone, progress_clone.as_ref())
                })
                .await
                .map_err(|e| NexusError::internal(format!("Uninstall task panicked: {e}")))??;

                let ok = out.exit_code == Some(0);
                let combined = if ok {
                    summarize_output(&out.stdout, 2048)
                } else {
                    summarize_output(
                        if out.stderr.trim().is_empty() {
                            &out.stdout
                        } else {
                            &out.stderr
                        },
                        2048,
                    )
                };
                (ok, combined)
            }
            None => {
                // Safe user-owned AppImage or `.desktop` removal strictly inside allowed dirs, never following symlinks.
                let file_target = planned_preview
                    .get(1)
                    .map(PathBuf::from)
                    .ok_or_else(|| NexusError::validation("Missing file target in uninstall plan"))?;
                let validated = validate_removable_user_file(state, request.source, &file_target)?;
                // Re-verify symlink_metadata immediately before unlink.
                let meta = fs::symlink_metadata(&validated)?;
                if meta.file_type().is_symlink() {
                    return Err(NexusError::policy_blocked(
                        "Refusing to remove symlink target directly",
                        validated.display().to_string(),
                    ));
                }
                if meta.is_file() {
                    fs::remove_file(&validated)?;
                    (
                        true,
                        format!("Removed user file '{}'", validated.display()),
                    )
                } else {
                    (false, format!("File '{}' no longer exists", validated.display()))
                }
            }
        };

    // Opt-in user data removal (ONLY if uninstall succeeded AND user explicitly set remove_user_data = true).
    let mut removed_data_paths = Vec::new();
    let mut reclaimed_user_bytes: u64 = 0;

    if success && request.remove_user_data {
        emit_progress(
            on_progress.as_ref(),
            &op_id,
            "cleaning_user_data",
            Some(85.0),
            "Removing explicitly opted-in user application data directories…",
            false,
            false,
            None,
            None,
        );

        for raw_path in &planned_paths {
            if let Ok(validated) = validate_user_home_subpath(raw_path) {
                if !is_protected_path(&validated) && validated.exists() {
                    let (bytes, _) = crate::software::dir_size_bounded(&validated, 6, 50_000);
                    let rm_res = if validated.is_dir() {
                        fs::remove_dir_all(&validated)
                    } else {
                        fs::remove_file(&validated)
                    };
                    if rm_res.is_ok() {
                        reclaimed_user_bytes = reclaimed_user_bytes.saturating_add(bytes);
                        removed_data_paths.push(validated.to_string_lossy().into_owned());
                    }
                }
            }
        }
    }

    if success {
        invalidate_software_caches();
    }

    let reclaimed_bytes = if success {
        estimated_reclaim.saturating_add(reclaimed_user_bytes)
    } else {
        0
    };
    let duration_ms = started.elapsed().as_millis() as u64;

    record_audit_best_effort(
        state,
        "uninstall_software",
        &format!("{:?}:{}", request.source, request.package_id),
        planned_elevated,
        if success { "success" } else { "failed" },
        &output_summary,
    );

    emit_progress(
        on_progress.as_ref(),
        &op_id,
        if success { "completed" } else { "failed" },
        Some(100.0),
        if success {
            format!("Uninstalled '{}'", request.package_id)
        } else {
            format!("Failed to uninstall '{}'", request.package_id)
        },
        !success,
        true,
        Some(success),
        (!success).then(|| output_summary.clone()),
    );

    Ok(UninstallResult {
        success,
        canonical_id: request.canonical_id,
        source: request.source,
        package_id: request.package_id,
        reclaimed_bytes,
        removed_data_paths,
        output_summary,
        duration_ms,
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn blocks_essential_package_uninstall_plan_and_execution() {
        let state = AppState::new();
        let plan = plan_software_uninstall(
            &state,
            "systemd".into(),
            SoftwareSource::Pacman,
            "systemd".into(),
        )
        .expect("plan builds blocked response");

        assert!(plan.is_essential);
        assert_eq!(plan.risk_level, RiskLevel::Blocked);
        assert!(!plan.warnings.is_empty());

        let exec_res = execute_software_uninstall(
            &state,
            UninstallRequest {
                canonical_id: "systemd".into(),
                source: SoftwareSource::Pacman,
                package_id: "systemd".into(),
                remove_user_data: false,
                remove_orphans: false,
                plan_hash: plan.plan_hash,
            },
            None,
        )
        .await;
        assert!(exec_res.is_err());
        assert_eq!(
            exec_res.unwrap_err().code(),
            crate::error::NexusErrorCode::PolicyBlocked
        );
    }

    #[tokio::test]
    async fn rejects_mismatched_uninstall_plan_hash() {
        let state = AppState::new();
        let plan = plan_software_uninstall(
            &state,
            "vlc".into(),
            SoftwareSource::Pacman,
            "vlc".into(),
        )
        .expect("plan vlc");
        assert!(!plan.is_essential);
        assert_eq!(
            plan.command_preview,
            vec!["pkexec", "pacman", "-R", "--noconfirm", "--", "vlc"]
        );

        // Wrong hash fails cleanly without spawning anything
        let res = execute_software_uninstall(
            &state,
            UninstallRequest {
                canonical_id: "vlc".into(),
                source: SoftwareSource::Pacman,
                package_id: "vlc".into(),
                remove_user_data: false,
                remove_orphans: false,
                plan_hash: "0".repeat(64),
            },
            None,
        )
        .await;
        assert!(res.is_err());

        // Valid hash with mismatched package_id also fails cleanly!
        let res2 = execute_software_uninstall(
            &state,
            UninstallRequest {
                canonical_id: "vlc".into(),
                source: SoftwareSource::Pacman,
                package_id: "gimp".into(),
                remove_user_data: false,
                remove_orphans: false,
                plan_hash: plan.plan_hash,
            },
            None,
        )
        .await;
        assert!(res2.is_err());
    }
}
