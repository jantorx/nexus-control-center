//! Downloaded Installers scanner, metadata inspector, and two-phase safe action engine.
//!
//! Scans ONLY configured user scan directories (default `~/Downloads` + `~/Applications`)
//! depth-bounded to max depth 2 (NEVER full filesystem). Supports `.deb`, `.rpm`,
//! `.AppImage`, `.flatpak`, `.flatpakref`, `.pkg.tar.zst`, `.pkg.tar.xz`, `.pkg.tar.gz`.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Instant;

use sha2::{Digest, Sha256};

use crate::error::{NexusError, NexusResult};
use crate::models::{
    DownloadedInstaller, InstallerActionKind, InstallerActionPlan, InstallerKind,
    InstallerScanResult, PackageOperationResult, RiskLevel,
};
use crate::security::{compute_plan_hash, is_protected_path, SafeCommandSpec};
use crate::software::packages::{list_flatpak_apps, load_native_package_index};
use crate::software::{
    emit_progress, find_binary, invalidate_software_caches,
    record_audit_best_effort, run_safe_command, run_safe_command_streaming, runtime_cache,
    store_plan, summarize_output, validate_path_within_roots, verify_and_consume_plan,
    PlanPayload, ProgressCallback,
};
use crate::state::AppState;

const MAX_INSTALLER_SCAN_DEPTH: usize = 2;

/// Detect installer format strictly by known file suffix.
pub fn detect_installer_kind(file_name: &str) -> Option<InstallerKind> {
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(".appimage") {
        Some(InstallerKind::Appimage)
    } else if lower.ends_with(".deb") {
        Some(InstallerKind::Deb)
    } else if lower.ends_with(".rpm") {
        Some(InstallerKind::Rpm)
    } else if lower.ends_with(".pkg.tar.zst")
        || lower.ends_with(".pkg.tar.xz")
        || lower.ends_with(".pkg.tar.gz")
    {
        Some(InstallerKind::PkgTarZst)
    } else if lower.ends_with(".flatpakref") {
        Some(InstallerKind::Flatpakref)
    } else if lower.ends_with(".flatpak") {
        Some(InstallerKind::Flatpakbundle)
    } else {
        None
    }
}

/// Extract `(app_name, version)` from an AppImage filename like `Obsidian-1.7.4.AppImage`.
pub fn parse_appimage_filename(file_name: &str) -> (String, Option<String>) {
    let stem = file_name
        .strip_suffix(".AppImage")
        .or_else(|| file_name.strip_suffix(".appimage"))
        .unwrap_or(file_name);

    let tokens: Vec<&str> = stem.split(['-', '_']).filter(|s| !s.is_empty()).collect();
    let mut name_parts = Vec::new();
    let mut version: Option<String> = None;

    for tok in tokens {
        let stripped_v = tok.strip_prefix('v').unwrap_or(tok);
        let looks_like_ver = stripped_v
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false)
            && stripped_v.contains('.');
        if looks_like_ver && version.is_none() {
            version = Some(stripped_v.to_string());
            break;
        }
        if matches!(
            tok.to_ascii_lowercase().as_str(),
            "x86" | "x86_64" | "amd64" | "arm64" | "aarch64" | "linux"
        ) {
            continue;
        }
        name_parts.push(tok);
    }

    let name = if name_parts.is_empty() {
        stem.to_string()
    } else {
        name_parts.join(" ")
    };
    (name, version)
}

/// Extract `(name, version)` from Arch package filename `<pkgname>-<pkgver>-<pkgrel>-<arch>.pkg.tar.*`.
pub fn parse_arch_pkg_filename(file_name: &str) -> (Option<String>, Option<String>) {
    let base = file_name
        .strip_suffix(".pkg.tar.zst")
        .or_else(|| file_name.strip_suffix(".pkg.tar.xz"))
        .or_else(|| file_name.strip_suffix(".pkg.tar.gz"))
        .unwrap_or(file_name);
    let parts: Vec<&str> = base.rsplitn(4, '-').collect();
    if parts.len() == 4 {
        // rsplitn(4, '-') yields [arch, pkgrel, pkgver, pkgname]
        let name = parts[3].to_string();
        let ver = format!("{}-{}", parts[2], parts[1]);
        (Some(name), Some(ver))
    } else {
        (Some(base.to_string()), None)
    }
}

/// Extract `(name, version)` from Debian filename `<name>_<version>_<arch>.deb`.
pub fn parse_deb_filename(file_name: &str) -> (Option<String>, Option<String>) {
    let base = file_name.strip_suffix(".deb").unwrap_or(file_name);
    let parts: Vec<&str> = base.split('_').collect();
    match parts.as_slice() {
        [name, ver, ..] => (Some((*name).to_string()), Some((*ver).to_string())),
        [name] => (Some((*name).to_string()), None),
        _ => (None, None),
    }
}

/// Extract `(name, version)` from RPM filename `<name>-<version>-<release>.<arch>.rpm`.
pub fn parse_rpm_filename(file_name: &str) -> (Option<String>, Option<String>) {
    let base = file_name.strip_suffix(".rpm").unwrap_or(file_name);
    // Strip `.arch`
    let without_arch = base.rsplit_once('.').map(|(lhs, _)| lhs).unwrap_or(base);
    let parts: Vec<&str> = without_arch.rsplitn(3, '-').collect();
    if parts.len() == 3 {
        // [release, version, name]
        (
            Some(parts[2].to_string()),
            Some(format!("{}-{}", parts[1], parts[0])),
        )
    } else {
        (Some(without_arch.to_string()), None)
    }
}

/// Parse `.flatpakref` INI metadata (`Name=`, `Title=`, `Url=`).
pub fn parse_flatpakref_ini(content: &str) -> (Option<String>, Option<String>, Option<String>) {
    let mut name = None;
    let mut title = None;
    let mut url = None;
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            match k.trim() {
                "Name" => name = Some(v.trim().to_string()),
                "Title" => title = Some(v.trim().to_string()),
                "Url" => url = Some(v.trim().to_string()),
                _ => {}
            }
        }
    }
    (name, title, url)
}

/// Compute a deterministic installer ID from its canonical file path.
fn installer_id_for_path(path: &Path) -> String {
    let mut hasher = Sha256::new();
    hasher.update(path.to_string_lossy().as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(16);
    for byte in &digest[..8] {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    format!("inst-{hex}")
}

/// Compute full SHA-256 hex digest of a file (streaming 64 KiB chunks).
fn compute_file_sha256(path: &Path) -> NexusResult<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

/// Inspect file header magic bytes safely (first 16 bytes only) for format verification.
fn inspect_header_notes(path: &Path, kind: InstallerKind, is_executable: bool) -> Vec<String> {
    let mut notes = Vec::new();
    let mut header = [0u8; 16];
    let bytes_read = File::open(path)
        .and_then(|mut f| f.read(&mut header))
        .unwrap_or(0);

    match kind {
        InstallerKind::Appimage => {
            if bytes_read >= 4 && &header[..4] == b"\x7fELF" {
                if bytes_read >= 11 && (&header[8..11] == b"AI\x02" || &header[8..11] == b"AI\x01") {
                    notes.push("Verified ELF AppImage header signature".into());
                } else {
                    notes.push("Valid ELF binary (AppImage magic absent or custom runtime)".into());
                }
            } else {
                notes.push("Warning: file does not begin with an ELF binary header".into());
            }
            if !is_executable {
                notes.push("Not currently marked executable (+x required to run)".into());
            }
            notes.push("AppImages are not managed or verified by your system package keyring".into());
        }
        InstallerKind::Deb => {
            if bytes_read >= 8 && &header[..8] == b"!<arch>\n" {
                notes.push("Verified Debian ar archive header".into());
            } else {
                notes.push("Warning: invalid .deb archive header".into());
            }
        }
        InstallerKind::Rpm => {
            if bytes_read >= 4 && header[..4] == [0xed, 0xab, 0xee, 0xdb] {
                notes.push("Verified RPM lead header signature".into());
            } else {
                notes.push("Warning: invalid .rpm header".into());
            }
        }
        InstallerKind::PkgTarZst => {
            if bytes_read >= 4 && header[..4] == [0x28, 0xb5, 0x2f, 0xfd] {
                notes.push("Verified Zstandard-compressed Arch package archive".into());
            } else {
                notes.push("Arch package archive (inspect PKGBUILD/origin before installing)".into());
            }
        }
        InstallerKind::Flatpakref => {
            notes.push("Flatpak reference file — review remote URL before installing".into());
        }
        InstallerKind::Flatpakbundle => {
            notes.push("Self-contained Flatpak bundle".into());
        }
        _ => {}
    }

    notes
}

/// Core pure/testable directory scanner over explicit root directories & installed sets.
pub fn scan_installer_dirs(
    roots: &[PathBuf],
    installed_native_names: &HashSet<String>,
    installed_flatpak_ids: &HashSet<String>,
    integrated_appimage_dir: Option<&Path>,
) -> InstallerScanResult {
    let mut scanned_dirs = Vec::new();
    let mut installers = Vec::new();
    let mut seen_canonical: HashSet<PathBuf> = HashSet::new();

    for root in roots {
        if !root.is_dir() || is_protected_path(root) {
            continue;
        }
        let Ok(canon_root) = fs::canonicalize(root) else {
            continue;
        };
        let root_str = canon_root.to_string_lossy().into_owned();
        if scanned_dirs.contains(&root_str) {
            continue;
        }
        scanned_dirs.push(root_str.clone());

        let mut stack: Vec<(PathBuf, usize)> = vec![(canon_root.clone(), 0)];
        while let Some((dir, depth)) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if meta.is_symlink() {
                    continue;
                }
                if meta.is_dir() {
                    if depth < MAX_INSTALLER_SCAN_DEPTH {
                        stack.push((path, depth + 1));
                    }
                    continue;
                }
                if !meta.is_file() {
                    continue;
                }
                let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                let Some(kind) = detect_installer_kind(file_name) else {
                    continue;
                };
                let Ok(canon_file) = fs::canonicalize(&path) else {
                    continue;
                };
                if !seen_canonical.insert(canon_file.clone()) {
                    continue;
                }

                let is_executable = meta.permissions().mode() & 0o111 != 0;
                let mut security_notes = inspect_header_notes(&canon_file, kind, is_executable);

                let (detected_app_name, detected_version, lookup_key) = match kind {
                    InstallerKind::Appimage => {
                        let (name, ver) = parse_appimage_filename(file_name);
                        let key = name.to_ascii_lowercase();
                        (Some(name), ver, Some(key))
                    }
                    InstallerKind::PkgTarZst => {
                        let (name, ver) = parse_arch_pkg_filename(file_name);
                        let key = name.clone();
                        (name, ver, key)
                    }
                    InstallerKind::Deb => {
                        let (name, ver) = parse_deb_filename(file_name);
                        let key = name.clone();
                        (name, ver, key)
                    }
                    InstallerKind::Rpm => {
                        let (name, ver) = parse_rpm_filename(file_name);
                        let key = name.clone();
                        (name, ver, key)
                    }
                    InstallerKind::Flatpakref => {
                        if let Ok(content) = fs::read_to_string(&canon_file) {
                            let (fp_id, title, url) = parse_flatpakref_ini(&content);
                            if let Some(u) = url {
                                security_notes.push(format!("Remote URL: {u}"));
                            }
                            let display = title.or_else(|| fp_id.clone());
                            (display, None, fp_id)
                        } else {
                            (None, None, None)
                        }
                    }
                    InstallerKind::Flatpakbundle => {
                        let stem = file_name
                            .strip_suffix(".flatpak")
                            .unwrap_or(file_name)
                            .to_string();
                        (Some(stem.clone()), None, Some(stem))
                    }
                    _ => (None, None, None),
                };

                let matches_installed_app_id = lookup_key.as_deref().and_then(|key| {
                    if installed_flatpak_ids.contains(key) || installed_native_names.contains(key) {
                        Some(key.to_string())
                    } else {
                        let lower = key.to_ascii_lowercase();
                        if installed_native_names.contains(&lower) {
                            Some(lower)
                        } else {
                            None
                        }
                    }
                });

                let is_integrated = kind == InstallerKind::Appimage
                    && integrated_appimage_dir
                        .and_then(|d| fs::canonicalize(d).ok())
                        .map(|d| canon_file.starts_with(&d))
                        .unwrap_or(false)
                    && is_executable;

                installers.push(DownloadedInstaller {
                    id: installer_id_for_path(&canon_file),
                    file_name: file_name.to_string(),
                    file_path: canon_file.to_string_lossy().into_owned(),
                    kind,
                    size_bytes: meta.len(),
                    modified_at_epoch: meta.mtime(),
                    sha256: None,
                    is_executable,
                    is_integrated,
                    detected_app_name,
                    detected_version,
                    matches_installed_app_id,
                    scan_dir: root_str.clone(),
                    security_notes,
                });
            }
        }
    }

    installers.sort_by_key(|a| std::cmp::Reverse(a.modified_at_epoch));
    let total_size_bytes = installers.iter().map(|i| i.size_bytes).sum();
    let total_count = installers.len();

    InstallerScanResult {
        scanned_dirs,
        total_count,
        total_size_bytes,
        installers,
    }
}

// ============================================================================
// Commands 6, 7, 8: scan, plan, execute downloaded installer actions
// ============================================================================

pub fn scan_downloaded_installers(
    state: &AppState,
    extra_dirs: Option<Vec<String>>,
) -> NexusResult<InstallerScanResult> {
    let native_index = load_native_package_index();
    let native_names: HashSet<String> = native_index.packages.keys().cloned().collect();
    let flatpak_ids: HashSet<String> = list_flatpak_apps()
        .into_iter()
        .map(|a| a.app_id)
        .collect();
    scan_downloaded_installers_with_index(state, extra_dirs, &native_names, &flatpak_ids)
}

pub(crate) fn scan_downloaded_installers_with_index(
    state: &AppState,
    extra_dirs: Option<Vec<String>>,
    native_names: &HashSet<String>,
    flatpak_ids: &HashSet<String>,
) -> NexusResult<InstallerScanResult> {
    let mut scan_roots: Vec<PathBuf> = state
        .current_settings()
        .security
        .installer_scan_dirs
        .into_iter()
        .map(PathBuf::from)
        .collect();

    if scan_roots.is_empty() {
        if let Some(dl) = dirs::download_dir() {
            scan_roots.push(dl);
        }
        if let Some(home) = dirs::home_dir() {
            scan_roots.push(home.join("Applications"));
        }
    }

    if let Some(extras) = extra_dirs {
        for raw in extras {
            let p = PathBuf::from(raw.trim());
            if p.as_os_str().is_empty() || is_protected_path(&p) {
                continue;
            }
            if !scan_roots.contains(&p) {
                scan_roots.push(p);
            }
        }
    }

    let apps_dir = dirs::home_dir().map(|h| h.join("Applications"));

    let result = scan_installer_dirs(
        &scan_roots,
        native_names,
        flatpak_ids,
        apps_dir.as_deref(),
    );

    if let Ok(mut cache) = runtime_cache().write() {
        cache.installers.clear();
        for inst in &result.installers {
            cache.installers.insert(inst.id.clone(), inst.clone());
        }
        cache.installer_allowed_dirs = result.scanned_dirs.iter().map(PathBuf::from).collect();
    }

    Ok(result)
}

fn compute_installer_plan_hash(
    installer_id: &str,
    action: InstallerActionKind,
    file_path: &Path,
    command_preview: &[String],
) -> String {
    let mut parts = vec![
        "installer".to_string(),
        installer_id.to_string(),
        format!("{action:?}"),
        file_path.to_string_lossy().into_owned(),
    ];
    parts.extend(command_preview.iter().cloned());
    compute_plan_hash(&parts)
}

pub fn plan_installer_action(
    state: &AppState,
    installer_id: String,
    action: InstallerActionKind,
) -> NexusResult<InstallerActionPlan> {
    if installer_id.trim().is_empty() {
        return Err(NexusError::validation("installerId must not be empty"));
    }

    // Populate cache if empty.
    let (installer, allowed_dirs) = {
        let mut found = runtime_cache().read().ok().and_then(|c| {
            c.installers
                .get(&installer_id)
                .cloned()
                .map(|i| (i, c.installer_allowed_dirs.clone()))
        });
        if found.is_none() {
            let _ = scan_downloaded_installers(state, None)?;
            found = runtime_cache().read().ok().and_then(|c| {
                c.installers
                    .get(&installer_id)
                    .cloned()
                    .map(|i| (i, c.installer_allowed_dirs.clone()))
            });
        }
        found.ok_or_else(|| {
            NexusError::not_found(format!("Installer '{installer_id}' not found; re-scan folders"))
        })?
    };

    let validated_file =
        validate_path_within_roots(Path::new(&installer.file_path), &allowed_dirs)?;
    if !validated_file.is_file() {
        return Err(NexusError::not_found("Installer file no longer exists"));
    }

    let file_str = validated_file.to_string_lossy().into_owned();
    let mut warnings = Vec::new();
    let mut destination_path: Option<PathBuf> = None;

    let (command_preview, requires_elevation, risk_level) = match action {
        InstallerActionKind::OpenFolder => {
            let parent = validated_file
                .parent()
                .ok_or_else(|| NexusError::validation("File has no parent directory"))?;
            let spec = SafeCommandSpec::new(
                "xdg-open",
                vec![parent.to_string_lossy().into_owned()],
                false,
            )?;
            (spec.preview_argv(), false, RiskLevel::Safe)
        }
        InstallerActionKind::VerifyChecksum => (
            vec!["sha256".into(), "--".into(), file_str.clone()],
            false,
            RiskLevel::Safe,
        ),
        InstallerActionKind::IntegrateAppImage => {
            if installer.kind != InstallerKind::Appimage {
                return Err(NexusError::validation(
                    "AppImage integration is only available for .AppImage files",
                ));
            }
            let home = dirs::home_dir()
                .ok_or_else(|| NexusError::internal("Unable to locate user home directory"))?;
            let dest = home.join("Applications").join(&installer.file_name);
            destination_path = Some(dest.clone());
            warnings.push(
                "Copies the AppImage to ~/Applications, sets the executable bit (+x), and creates a user desktop launcher without executing the AppImage."
                    .into(),
            );
            (
                vec![
                    "integrate-appimage".into(),
                    file_str.clone(),
                    dest.to_string_lossy().into_owned(),
                ],
                false,
                RiskLevel::Caution,
            )
        }
        InstallerActionKind::InstallPackage => {
            let spec = match installer.kind {
                InstallerKind::PkgTarZst => {
                    if find_binary("pacman").is_none() {
                        return Err(NexusError::policy_blocked(
                            "Cannot install .pkg.tar.* package: pacman is not available on this OS",
                            file_str,
                        ));
                    }
                    warnings.push(
                        "Installing a local Arch package bypasses repository signature checks unless configured."
                            .into(),
                    );
                    SafeCommandSpec::new(
                        "pacman",
                        vec!["-U".into(), "--noconfirm".into(), "--".into(), file_str.clone()],
                        true,
                    )?
                }
                InstallerKind::Deb => {
                    if find_binary("apt-get").is_none() {
                        return Err(NexusError::policy_blocked(
                            "Cannot install .deb package: apt-get is not available on this OS",
                            file_str,
                        ));
                    }
                    SafeCommandSpec::new(
                        "apt-get",
                        vec!["install".into(), "-y".into(), "--".into(), file_str.clone()],
                        true,
                    )?
                }
                InstallerKind::Rpm => {
                    if find_binary("dnf").is_none() {
                        return Err(NexusError::policy_blocked(
                            "Cannot install .rpm package: dnf is not available on this OS",
                            file_str,
                        ));
                    }
                    SafeCommandSpec::new(
                        "dnf",
                        vec!["install".into(), "-y".into(), "--".into(), file_str.clone()],
                        true,
                    )?
                }
                InstallerKind::Flatpakref | InstallerKind::Flatpakbundle => {
                    if find_binary("flatpak").is_none() {
                        return Err(NexusError::policy_blocked(
                            "Cannot install Flatpak file: flatpak is not installed on this OS",
                            file_str,
                        ));
                    }
                    SafeCommandSpec::new(
                        "flatpak",
                        vec!["install".into(), "-y".into(), "--".into(), file_str.clone()],
                        false,
                    )?
                }
                InstallerKind::Appimage => {
                    return Err(NexusError::validation(
                        "AppImages are portable executables; use IntegrateAppImage instead of InstallPackage",
                    ));
                }
                _ => {
                    return Err(NexusError::validation(
                        "Native package installation is not supported for this file format",
                    ));
                }
            };
            (spec.preview_argv(), spec.elevated, RiskLevel::Caution)
        }
        InstallerActionKind::TrashFile => {
            if find_binary("gio").is_none() {
                return Err(NexusError::not_found(
                    "Cannot move installer to Trash: 'gio' utility is not installed on this host",
                ));
            }
            warnings.push(format!(
                "Moves installer file '{}' ({} bytes) to the desktop Trash.",
                installer.file_name, installer.size_bytes
            ));
            let preview = SafeCommandSpec::new(
                "gio",
                vec!["trash".into(), "--".into(), file_str.clone()],
                false,
            )?
            .preview_argv();
            (preview, false, RiskLevel::Caution)
        }
    };

    let plan_hash =
        compute_installer_plan_hash(&installer_id, action, &validated_file, &command_preview);

    store_plan(
        state,
        &plan_hash,
        "installer",
        format!("{action:?} on {}", installer.file_name),
        PlanPayload::Installer {
            installer_id: installer_id.clone(),
            file_path: validated_file,
            action,
            destination_path: destination_path.clone(),
            requires_elevation,
        },
    )?;

    Ok(InstallerActionPlan {
        plan_hash,
        installer_id,
        action,
        command_preview,
        requires_elevation,
        risk_level,
        warnings,
        destination_path: destination_path.map(|p| p.to_string_lossy().into_owned()),
    })
}

pub async fn execute_installer_action(
    state: &AppState,
    installer_id: String,
    action: InstallerActionKind,
    plan_hash: String,
    on_progress: Option<ProgressCallback>,
) -> NexusResult<PackageOperationResult> {
    let _op_guard = state.package_op_lock.lock().await;

    let (_cached, payload_opt) = verify_and_consume_plan(state, &plan_hash, "installer")?;
    let (file_path, destination_path, requires_elevation) = match payload_opt {
        Some(PlanPayload::Installer {
            installer_id: planned_id,
            file_path,
            action: planned_action,
            destination_path,
            requires_elevation,
            ..
        }) => {
            if planned_id != installer_id || planned_action != action {
                return Err(NexusError::validation(
                    "Installer action request does not match the verified plan",
                ));
            }
            (file_path, destination_path, requires_elevation)
        }
        _ => {
            return Err(NexusError::validation(
                "Installer plan payload missing; re-run preview",
            ));
        }
    };

    let allowed_dirs = runtime_cache()
        .read()
        .map(|c| c.installer_allowed_dirs.clone())
        .unwrap_or_default();
    let validated_file = validate_path_within_roots(&file_path, &allowed_dirs)?;
    let file_str = validated_file.to_string_lossy().into_owned();
    let op_id = format!("installer-{}", uuid::Uuid::new_v4());
    let started = Instant::now();

    emit_progress(
        on_progress.as_ref(),
        &op_id,
        "starting",
        Some(5.0),
        format!("Running {action:?} on {}", validated_file.display()),
        false,
        false,
        None,
        None,
    );

    let result = match action {
        InstallerActionKind::OpenFolder => {
            let parent = validated_file
                .parent()
                .ok_or_else(|| NexusError::validation("Installer has no parent directory"))?;
            let spec = SafeCommandSpec::new(
                "xdg-open",
                vec![parent.to_string_lossy().into_owned()],
                false,
            )?;
            let out = tokio::task::spawn_blocking(move || run_safe_command(&spec))
                .await
                .map_err(|e| NexusError::internal(format!("open_folder failed: {e}")))??;
            PackageOperationResult {
                operation_id: op_id.clone(),
                success: out.exit_code == Some(0),
                exit_code: out.exit_code,
                duration_ms: started.elapsed().as_millis() as u64,
                stdout_summary: format!("Opened {}", parent.display()),
                stderr_summary: summarize_output(&out.stderr, 512),
                affected_packages: vec![file_str.clone()],
            }
        }
        InstallerActionKind::VerifyChecksum => {
            let path_clone = validated_file.clone();
            let sha = tokio::task::spawn_blocking(move || compute_file_sha256(&path_clone))
                .await
                .map_err(|e| NexusError::internal(format!("checksum task failed: {e}")))??;
            if let Ok(mut cache) = runtime_cache().write() {
                if let Some(inst) = cache.installers.get_mut(&installer_id) {
                    inst.sha256 = Some(sha.clone());
                }
            }
            PackageOperationResult {
                operation_id: op_id.clone(),
                success: true,
                exit_code: Some(0),
                duration_ms: started.elapsed().as_millis() as u64,
                stdout_summary: format!("SHA-256: {sha}"),
                stderr_summary: String::new(),
                affected_packages: vec![file_str.clone()],
            }
        }
        InstallerActionKind::IntegrateAppImage => {
            let dest = destination_path
                .ok_or_else(|| NexusError::validation("Missing destination path for AppImage"))?;
            let src_file = validated_file.clone();
            let (dest_out, desktop_out) = tokio::task::spawn_blocking(move || -> NexusResult<(PathBuf, PathBuf)> {
                let home = dirs::home_dir()
                    .ok_or_else(|| NexusError::internal("Unable to locate user home directory"))?;
                let apps_dir = home.join("Applications");
                fs::create_dir_all(&apps_dir)?;
                let canon_apps = fs::canonicalize(&apps_dir)?;

                let dest_parent = dest
                    .parent()
                    .ok_or_else(|| NexusError::validation("Destination AppImage has no parent directory"))?;
                let canon_parent = fs::canonicalize(dest_parent)?;
                if canon_parent != canon_apps {
                    return Err(NexusError::policy_blocked(
                        "AppImage destination must be directly inside ~/Applications",
                        dest.display().to_string(),
                    ));
                }

                // Refuse pre-existing symlink at destination so copy/chmod cannot overwrite arbitrary targets.
                if let Ok(meta) = fs::symlink_metadata(&dest) {
                    if meta.file_type().is_symlink() {
                        return Err(NexusError::policy_blocked(
                            "Refusing to overwrite symlink at AppImage destination",
                            dest.display().to_string(),
                        ));
                    }
                    if !meta.is_file() {
                        return Err(NexusError::validation(
                            "AppImage destination exists and is not a regular file",
                        ));
                    }
                }

                if src_file != dest {
                    fs::copy(&src_file, &dest)?;
                }
                let mut perms = fs::metadata(&dest)?.permissions();
                perms.set_mode(0o755);
                fs::set_permissions(&dest, perms)?;

                // Write sanitized Freedesktop desktop entry in `~/.local/share/applications/` (NEVER executes the AppImage!).
                let fname = dest
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("AppImage");
                let (app_name, ver) = parse_appimage_filename(fname);
                let safe_name = sanitize_desktop_value(&app_name);
                let safe_name = if safe_name.is_empty() {
                    "AppImage".to_string()
                } else {
                    safe_name
                };
                let slug_raw: String = safe_name
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                    .map(|c| c.to_ascii_lowercase())
                    .collect();
                let slug = if slug_raw.is_empty() {
                    "app".to_string()
                } else {
                    slug_raw
                };
                let desktop_dir = dirs::data_local_dir()
                    .unwrap_or_else(|| home.join(".local/share"))
                    .join("applications");
                fs::create_dir_all(&desktop_dir)?;
                let desktop_path = desktop_dir.join(format!("nexus-appimage-{slug}.desktop"));
                if let Ok(meta) = fs::symlink_metadata(&desktop_path) {
                    if meta.file_type().is_symlink() {
                        return Err(NexusError::policy_blocked(
                            "Refusing to overwrite symlink desktop entry",
                            desktop_path.display().to_string(),
                        ));
                    }
                }
                let escaped_exec = escape_desktop_exec_path(&dest.to_string_lossy());
                let mut desktop_content = format!(
                    "[Desktop Entry]\nType=Application\nName={safe_name}\nExec=\"{escaped_exec}\"\nCategories=Utility;\nComment=AppImage integrated by NEXUS\n"
                );
                if let Some(v) = ver {
                    let safe_ver = sanitize_desktop_value(&v);
                    if !safe_ver.is_empty() {
                        desktop_content.push_str(&format!("X-AppImage-Version={safe_ver}\n"));
                    }
                }
                fs::write(&desktop_path, desktop_content)?;
                Ok((dest, desktop_path))
            })
            .await
            .map_err(|e| NexusError::internal(format!("AppImage integration task failed: {e}")))??;
            invalidate_software_caches();

            PackageOperationResult {
                operation_id: op_id.clone(),
                success: true,
                exit_code: Some(0),
                duration_ms: started.elapsed().as_millis() as u64,
                stdout_summary: format!(
                    "Integrated AppImage at {} and created desktop launcher {}",
                    dest_out.display(),
                    desktop_out.display()
                ),
                stderr_summary: String::new(),
                affected_packages: vec![dest_out.to_string_lossy().into_owned()],
            }
        }
        InstallerActionKind::InstallPackage => {
            let kind = detect_installer_kind(
                validated_file
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(""),
            )
            .ok_or_else(|| NexusError::validation("Unsupported installer file extension"))?;

            let mut spec = match kind {
                InstallerKind::PkgTarZst => SafeCommandSpec::new(
                    "pacman",
                    vec!["-U".into(), "--noconfirm".into(), "--".into(), file_str.clone()],
                    true,
                )?,
                InstallerKind::Deb => SafeCommandSpec::new(
                    "apt-get",
                    vec!["install".into(), "-y".into(), "--".into(), file_str.clone()],
                    true,
                )?,
                InstallerKind::Rpm => SafeCommandSpec::new(
                    "dnf",
                    vec!["install".into(), "-y".into(), "--".into(), file_str.clone()],
                    true,
                )?,
                InstallerKind::Flatpakref | InstallerKind::Flatpakbundle => SafeCommandSpec::new(
                    "flatpak",
                    vec!["install".into(), "-y".into(), "--".into(), file_str.clone()],
                    false,
                )?,
                _ => {
                    return Err(NexusError::validation(
                        "InstallPackage not supported for this format",
                    ));
                }
            };
            spec.timeout_secs = Some(600);
            let op_clone = op_id.clone();
            let progress_clone = on_progress.clone();
            let out = tokio::task::spawn_blocking(move || {
                run_safe_command_streaming(&spec, &op_clone, progress_clone.as_ref())
            })
            .await
            .map_err(|e| NexusError::internal(format!("Installer execution panicked: {e}")))??;
            let ok = out.exit_code == Some(0);
            if ok {
                invalidate_software_caches();
            }
            PackageOperationResult {
                operation_id: op_id.clone(),
                success: ok,
                exit_code: out.exit_code,
                duration_ms: started.elapsed().as_millis() as u64,
                stdout_summary: summarize_output(&out.stdout, 4096),
                stderr_summary: summarize_output(&out.stderr, 2048),
                affected_packages: vec![file_str.clone()],
            }
        }
        InstallerActionKind::TrashFile => {
            if find_binary("gio").is_none() {
                return Err(NexusError::not_found(
                    "Cannot move installer to Trash: 'gio' is not installed (refusing silent permanent delete)",
                ));
            }
            let spec = SafeCommandSpec::new(
                "gio",
                vec!["trash".into(), "--".into(), file_str.clone()],
                false,
            )?;
            let out = tokio::task::spawn_blocking(move || run_safe_command(&spec))
                .await
                .map_err(|e| NexusError::internal(format!("gio trash panicked: {e}")))??;
            if out.exit_code != Some(0) {
                return Err(NexusError::command_failed(
                    format!("Failed to move '{}' to Trash via gio", validated_file.display()),
                    Some(summarize_output(&out.stderr, 512)),
                ));
            }
            let deleted_msg = format!("Moved '{}' to Trash", validated_file.display());

            if let Ok(mut cache) = runtime_cache().write() {
                cache.installers.remove(&installer_id);
            }
            invalidate_software_caches();

            PackageOperationResult {
                operation_id: op_id.clone(),
                success: true,
                exit_code: Some(0),
                duration_ms: started.elapsed().as_millis() as u64,
                stdout_summary: deleted_msg,
                stderr_summary: String::new(),
                affected_packages: vec![file_str.clone()],
            }
        }
    };

    record_audit_best_effort(
        state,
        &format!("installer_{action:?}").to_ascii_lowercase(),
        &file_str,
        requires_elevation,
        if result.success { "success" } else { "failed" },
        &result.stdout_summary,
    );

    emit_progress(
        on_progress.as_ref(),
        &op_id,
        if result.success { "completed" } else { "failed" },
        Some(100.0),
        if result.success {
            result.stdout_summary.clone()
        } else {
            result.stderr_summary.clone()
        },
        !result.success,
        true,
        Some(result.success),
        (!result.success).then(|| result.stderr_summary.clone()),
    );

    Ok(result)
}

/// Strip control characters (`\r`, `\n`, `\0`) from Freedesktop `.desktop` string values.
fn sanitize_desktop_value(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

/// Escape a quoted executable path for Freedesktop `Exec="..."` entries per spec
/// (strip control chars, escape `\`, `"`, `` ` ``, `$`, and double `%` -> `%%`).
fn escape_desktop_exec_path(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        match ch {
            '\\' | '"' | '`' | '$' => {
                out.push('\\');
                out.push(ch);
            }
            '%' => out.push_str("%%"),
            other => out.push(other),
        }
    }
    out
}

/// Remove a validated installer file strictly inside `allowed_roots` (used in isolated tests).
#[cfg(test)]
pub fn delete_installer_in_sandbox(path: &Path, allowed_roots: &[PathBuf]) -> NexusResult<()> {
    let canonical = validate_path_within_roots(path, allowed_roots)?;
    let fname = canonical
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if detect_installer_kind(fname).is_none() {
        return Err(NexusError::validation("File is not a recognized installer"));
    }
    fs::remove_file(&canonical)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_mock_installers_in_tempdir_and_safely_deletes_only_inside_tempdir() {
        let tmp = std::env::temp_dir().join(format!("nexus-inst-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).expect("create tempdir");

        // Create mock installer files covering all supported formats.
        let deb = tmp.join("code_1.96.0-1734_amd64.deb");
        fs::write(&deb, b"!<arch>\nmock deb payload").unwrap();

        let rpm = tmp.join("vlc-3.0.21-1.fc41.x86_64.rpm");
        fs::write(&rpm, b"\xed\xab\xee\xdbmock rpm payload").unwrap();

        let appimage = tmp.join("Obsidian-1.7.4-x86_64.AppImage");
        fs::write(&appimage, b"\x7fELF\x02\x01\x01\x00AI\x02mock appimage").unwrap();
        let mut perms = fs::metadata(&appimage).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&appimage, perms).unwrap();

        let flatpakref = tmp.join("org.gimp.GIMP.flatpakref");
        fs::write(
            &flatpakref,
            "[Flatpak Ref]\nName=org.gimp.GIMP\nTitle=GIMP\nUrl=https://dl.flathub.org/repo/\n",
        )
        .unwrap();

        let arch_pkg = tmp.join("ripgrep-14.1.1-1-x86_64.pkg.tar.zst");
        fs::write(&arch_pkg, b"\x28\xb5\x2f\xfdmock zstd arch pkg").unwrap();

        // Non-installer file must be ignored.
        let ignored = tmp.join("notes.txt");
        fs::write(&ignored, b"hello").unwrap();

        let mut installed_native = HashSet::new();
        installed_native.insert("ripgrep".to_string());
        let mut installed_fp = HashSet::new();
        installed_fp.insert("org.gimp.GIMP".to_string());

        let result = scan_installer_dirs(&[tmp.clone()], &installed_native, &installed_fp, None);
        assert_eq!(result.total_count, 5, "should find all 5 mock installers and ignore notes.txt");

        let found_deb = result
            .installers
            .iter()
            .find(|i| i.kind == InstallerKind::Deb)
            .expect("deb");
        assert_eq!(found_deb.detected_app_name.as_deref(), Some("code"));
        assert_eq!(found_deb.detected_version.as_deref(), Some("1.96.0-1734"));

        let found_rpm = result
            .installers
            .iter()
            .find(|i| i.kind == InstallerKind::Rpm)
            .expect("rpm");
        assert_eq!(found_rpm.detected_app_name.as_deref(), Some("vlc"));

        let found_ai = result
            .installers
            .iter()
            .find(|i| i.kind == InstallerKind::Appimage)
            .expect("appimage");
        assert!(found_ai.is_executable);
        assert_eq!(found_ai.detected_app_name.as_deref(), Some("Obsidian"));
        assert_eq!(found_ai.detected_version.as_deref(), Some("1.7.4"));
        assert!(found_ai
            .security_notes
            .iter()
            .any(|n| n.contains("Verified ELF AppImage")));

        let found_fp = result
            .installers
            .iter()
            .find(|i| i.kind == InstallerKind::Flatpakref)
            .expect("flatpakref");
        assert_eq!(
            found_fp.matches_installed_app_id.as_deref(),
            Some("org.gimp.GIMP")
        );

        let found_arch = result
            .installers
            .iter()
            .find(|i| i.kind == InstallerKind::PkgTarZst)
            .expect("arch pkg");
        assert_eq!(found_arch.detected_app_name.as_deref(), Some("ripgrep"));
        assert_eq!(found_arch.matches_installed_app_id.as_deref(), Some("ripgrep"));

        // Safe delete inside tempdir succeeds; deleting outside or non-installer fails!
        assert!(delete_installer_in_sandbox(&ignored, &[tmp.clone()]).is_err());
        assert!(delete_installer_in_sandbox(Path::new("/etc/hosts"), &[tmp.clone()]).is_err());
        delete_installer_in_sandbox(&deb, &[tmp.clone()]).expect("safe delete deb in tempdir");
        assert!(!deb.exists());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parses_filename_metadata_helpers() {
        assert_eq!(
            parse_arch_pkg_filename("firefox-133.0.3-1.1-x86_64_v4.pkg.tar.zst"),
            (Some("firefox".into()), Some("133.0.3-1.1".into()))
        );
        assert_eq!(
            parse_deb_filename("discord_0.0.75_amd64.deb"),
            (Some("discord".into()), Some("0.0.75".into()))
        );
        assert_eq!(
            parse_rpm_filename("steam-launcher-1.0.0.81-2.noarch.rpm"),
            (Some("steam-launcher".into()), Some("1.0.0.81-2".into()))
        );
    }

    #[tokio::test]
    async fn two_phase_installer_checksum_and_plan_hash_verification_in_tempdir() {
        let tmp = std::env::temp_dir().join(format!("nexus-inst-exec-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).expect("create tempdir");
        let pkg = tmp.join("demo-1.0.0-1-x86_64.pkg.tar.zst");
        fs::write(&pkg, b"\x28\xb5\x2f\xfdhello-nexus-checksum").unwrap();

        let state = AppState::new();
        {
            let mut settings = state.settings.write().unwrap();
            settings.security.installer_scan_dirs = vec![tmp.to_string_lossy().into_owned()];
        }

        let scan = scan_downloaded_installers(&state, None).expect("scan tempdir");
        assert_eq!(scan.total_count, 1);
        let inst_id = scan.installers[0].id.clone();

        let plan = plan_installer_action(&state, inst_id.clone(), InstallerActionKind::VerifyChecksum)
            .expect("plan checksum");
        assert_eq!(plan.plan_hash.len(), 64);

        // Wrong plan hash rejected
        let bad = execute_installer_action(
            &state,
            inst_id.clone(),
            InstallerActionKind::VerifyChecksum,
            "a".repeat(64),
            None,
        )
        .await;
        assert!(bad.is_err());

        // Valid plan hash executes checksum cleanly inside tempdir
        let ok = execute_installer_action(
            &state,
            inst_id,
            InstallerActionKind::VerifyChecksum,
            plan.plan_hash,
            None,
        )
        .await
        .expect("execute checksum");
        assert!(ok.success);
        assert!(ok.stdout_summary.starts_with("SHA-256: "));
        assert_eq!(ok.stdout_summary.len(), "SHA-256: ".len() + 64);

        let _ = fs::remove_dir_all(&tmp);
    }
}
