//! Multi-distro system package readers, repository search, update checker,
//! and serialized two-phase package transaction planner & executor.
//!
//! Performance mandate: NEVER spawns 1 subprocess per package.
//! - Pacman: reads `/var/lib/pacman/local/*/desc` and `files` directly in Rust (~25ms for 1,500 pkgs)
//! - DPKG/APT: parses `/var/lib/dpkg/status` directly in Rust
//! - RPM/DNF: single `rpm -qa --qf ...` invocation
//! - Flatpak: single `flatpak list --app` + single `flatpak list --runtime` invocation
//! - Snap: single `snap list` invocation

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::Instant;

use crate::error::{NexusError, NexusResult};
use crate::models::{
    InstallReason, PackageManagerKind, PackageManagerStatus, PackageOperationKind,
    PackageOperationPlan, PackageOperationRequest, PackageOperationResult, PackageSearchQuery,
    PackageSearchResult, PackageUpdateItem, RiskLevel, SoftwareSource, SystemPackage,
    UpdateSummary,
};
use crate::security::{
    compute_plan_hash, is_essential_package, validate_package_name, SafeCommandSpec,
};
use crate::software::{
    dir_size_bounded, emit_progress, find_binary, invalidate_software_caches, now_ms,
    parse_human_size, record_audit_best_effort, run_safe_command, run_safe_command_streaming,
    runtime_cache, store_plan, summarize_output, verify_and_consume_plan, PlanPayload,
    ProgressCallback,
};
use crate::state::AppState;

const PACMAN_LOCAL_DB: &str = "/var/lib/pacman/local";
const DPKG_STATUS_PATH: &str = "/var/lib/dpkg/status";
const DPKG_INFO_DIR: &str = "/var/lib/dpkg/info";

/// Parsed entry from `/var/lib/pacman/local/<pkg>/desc`.
#[derive(Debug, Clone)]
pub struct PacmanLocalPkg {
    pub name: String,
    pub version: String,
    pub base: Option<String>,
    pub description: String,
    pub url: Option<String>,
    pub arch: Option<String>,
    pub install_date: Option<i64>,
    pub packager: Option<String>,
    pub size_bytes: u64,
    pub reason: InstallReason,
    pub licenses: Vec<String>,
    pub groups: Vec<String>,
    pub depends: Vec<String>,
    pub optdepends: Vec<String>,
    pub provides: Vec<String>,
}

/// Bulk file ownership index built directly from native package DB metadata.
#[derive(Debug, Default, Clone)]
pub struct NativeFileIndex {
    /// Maps normalized absolute `.desktop` path (e.g. `/usr/share/applications/foo.desktop`) -> package name.
    pub desktop_to_pkg: HashMap<String, String>,
    /// Maps executable absolute path (`/usr/bin/foo`) AND binary basename (`foo`) -> package name.
    pub bin_to_pkg: HashMap<String, String>,
    /// Package metadata keyed by package name.
    pub packages: HashMap<String, SystemPackage>,
    /// Extra metadata not directly in `SystemPackage` (url, packager).
    pub pkg_urls: HashMap<String, String>,
    pub pkg_packagers: HashMap<String, String>,
    /// Authoritative native source for packages in this index.
    pub primary_native_source: Option<SoftwareSource>,
}

/// Parsed Flatpak application row.
#[derive(Debug, Clone)]
pub struct FlatpakAppEntry {
    pub app_id: String,
    pub name: String,
    pub version: String,
    pub branch: String,
    pub installation: String,
    pub size_bytes: u64,
    pub origin: String,
    pub runtime: Option<String>,
    pub arch: Option<String>,
}

/// Parsed Flatpak runtime row.
#[derive(Debug, Clone)]
pub struct FlatpakRuntimeEntry {
    pub app_id: String,
    pub name: String,
    pub version: String,
    pub branch: String,
    pub arch: String,
    pub installation: String,
    pub size_bytes: u64,
    pub origin: String,
    pub ref_id: String,
}

/// Parsed Snap entry row.
#[derive(Debug, Clone)]
pub struct SnapEntry {
    pub name: String,
    pub version: String,
    pub revision: String,
    pub tracking: String,
    pub publisher: String,
    pub notes: String,
}

// ============================================================================
// Pure Parsers (thoroughly unit-testable on synthetic fixtures)
// ============================================================================

/// Strip version constraints (`>=1.2`, `=2.0`, `<3`) from dependency or provides names.
fn strip_dep_version(raw: &str) -> String {
    // Handle optdepends formatted as `"pkg: description"`
    let before_colon = raw.split(':').next().unwrap_or(raw).trim();
    for sep in [">=", "<=", "=", ">", "<"] {
        if let Some((name, _)) = before_colon.split_once(sep) {
            return name.trim().to_string();
        }
    }
    before_colon.to_string()
}

/// Parse a single Pacman `/var/lib/pacman/local/*/desc` file directly in Rust.
pub fn parse_pacman_desc(content: &str) -> Option<PacmanLocalPkg> {
    let mut sections: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut current_section: Option<&str> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.starts_with('%') && line.ends_with('%') && line.len() > 2 {
            current_section = Some(&line[1..line.len() - 1]);
            continue;
        }
        if line.is_empty() {
            continue;
        }
        if let Some(sec) = current_section {
            sections.entry(sec).or_default().push(line);
        }
    }

    let first = |k: &str| -> Option<String> {
        sections
            .get(k)
            .and_then(|v| v.first())
            .map(|s| (*s).to_string())
    };
    let list = |k: &str| -> Vec<String> {
        sections
            .get(k)
            .map(|v| v.iter().map(|s| (*s).to_string()).collect())
            .unwrap_or_default()
    };

    let name = first("NAME")?;
    let version = first("VERSION").unwrap_or_default();
    let reason = match first("REASON").as_deref() {
        Some("1") => InstallReason::Dependency,
        _ => InstallReason::Explicit,
    };

    Some(PacmanLocalPkg {
        name,
        version,
        base: first("BASE"),
        description: first("DESC").unwrap_or_default(),
        url: first("URL"),
        arch: first("ARCH"),
        install_date: first("INSTALLDATE").and_then(|s| s.parse::<i64>().ok()),
        packager: first("PACKAGER"),
        size_bytes: first("SIZE").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0),
        reason,
        licenses: list("LICENSE"),
        groups: list("GROUPS"),
        depends: list("DEPENDS").into_iter().map(|d| strip_dep_version(&d)).collect(),
        optdepends: list("OPTDEPENDS")
            .into_iter()
            .map(|d| strip_dep_version(&d))
            .collect(),
        provides: list("PROVIDES")
            .into_iter()
            .map(|d| strip_dep_version(&d))
            .collect(),
    })
}

/// Convert raw Pacman local entries into `SystemPackage`s with reverse-dependency graph & orphan detection.
pub fn build_pacman_packages(
    entries: Vec<PacmanLocalPkg>,
    foreign_pkgs: &HashSet<String>,
) -> Vec<SystemPackage> {
    // Map virtual provides -> concrete package names so reverse-deps and orphans are accurate.
    let mut provider_map: HashMap<String, Vec<String>> = HashMap::new();
    for pkg in &entries {
        provider_map
            .entry(pkg.name.clone())
            .or_default()
            .push(pkg.name.clone());
        for prov in &pkg.provides {
            if !prov.is_empty() {
                provider_map
                    .entry(prov.clone())
                    .or_default()
                    .push(pkg.name.clone());
            }
        }
    }

    let mut required_by_hard: HashMap<String, HashSet<String>> = HashMap::new();
    let mut required_by_any: HashMap<String, HashSet<String>> = HashMap::new();

    for pkg in &entries {
        for dep in &pkg.depends {
            if let Some(targets) = provider_map.get(dep) {
                for target in targets {
                    if target != &pkg.name {
                        required_by_hard
                            .entry(target.clone())
                            .or_default()
                            .insert(pkg.name.clone());
                        required_by_any
                            .entry(target.clone())
                            .or_default()
                            .insert(pkg.name.clone());
                    }
                }
            }
        }
        for opt in &pkg.optdepends {
            if let Some(targets) = provider_map.get(opt) {
                for target in targets {
                    if target != &pkg.name {
                        required_by_any
                            .entry(target.clone())
                            .or_default()
                            .insert(pkg.name.clone());
                    }
                }
            }
        }
    }

    entries
        .into_iter()
        .map(|pkg| {
            let mut rdeps: Vec<String> = required_by_hard
                .remove(&pkg.name)
                .map(|s| s.into_iter().collect())
                .unwrap_or_default();
            rdeps.sort();

            let is_required_at_all = required_by_any
                .get(&pkg.name)
                .map(|s| !s.is_empty())
                .unwrap_or(false);
            let is_orphan = pkg.reason == InstallReason::Dependency && !is_required_at_all;
            let is_foreign = foreign_pkgs.contains(&pkg.name);
            let source = if is_foreign {
                SoftwareSource::Aur
            } else {
                SoftwareSource::Pacman
            };
            let repository = if is_foreign {
                Some("aur".to_string())
            } else {
                Some("local".to_string())
            };
            let is_essential = is_essential_package(&pkg.name);

            SystemPackage {
                name: pkg.name,
                version: pkg.version,
                available_version: None,
                source,
                repository,
                description: pkg.description,
                architecture: pkg.arch,
                installed_size_bytes: pkg.size_bytes,
                download_size_bytes: None,
                install_date_epoch: pkg.install_date,
                reason: pkg.reason,
                is_orphan,
                is_essential,
                is_pinned: false,
                groups: pkg.groups,
                licenses: pkg.licenses,
                depends_on: pkg.depends,
                required_by: rdeps,
            }
        })
        .collect()
}

/// Return tuple from [`read_pacman_db_from_dir`].
pub type PacmanDbReadResult = (
    Vec<SystemPackage>,
    HashMap<String, String>,
    HashMap<String, String>,
    HashMap<String, String>,
    HashMap<String, String>,
);

/// Read Pacman local database directly from disk (`desc` + `files`) in one pass.
pub fn read_pacman_db_from_dir(
    local_dir: &Path,
    foreign_pkgs: &HashSet<String>,
) -> NexusResult<PacmanDbReadResult> {
    let read_dir = fs::read_dir(local_dir)?;
    let mut raw_entries = Vec::with_capacity(1024);
    let mut desktop_to_pkg = HashMap::new();
    let mut bin_to_pkg = HashMap::new();
    let mut pkg_urls = HashMap::new();
    let mut pkg_packagers = HashMap::new();

    for entry_res in read_dir {
        let Ok(entry) = entry_res else { continue };
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let desc_path = path.join("desc");
        let Ok(desc_content) = fs::read_to_string(&desc_path) else {
            continue;
        };
        let Some(pkg) = parse_pacman_desc(&desc_content) else {
            continue;
        };

        if let Some(ref url) = pkg.url {
            pkg_urls.insert(pkg.name.clone(), url.clone());
        }
        if let Some(ref packager) = pkg.packager {
            pkg_packagers.insert(pkg.name.clone(), packager.clone());
        }

        // Parse `files` manifest directly to map `.desktop` entries and binaries to owning package.
        let files_path = path.join("files");
        if let Ok(files_content) = fs::read_to_string(&files_path) {
            for raw_line in files_content.lines() {
                let line = raw_line.trim();
                if line.is_empty() || line.starts_with('%') || line.ends_with('/') {
                    continue;
                }
                if line.ends_with(".desktop") && line.contains("applications/") {
                    let abs = format!("/{line}");
                    desktop_to_pkg.insert(abs, pkg.name.clone());
                } else if line.starts_with("usr/bin/")
                    || line.starts_with("usr/local/bin/")
                    || line.starts_with("opt/")
                {
                    let abs = format!("/{line}");
                    if let Some(fname) = Path::new(&abs).file_name().and_then(|s| s.to_str()) {
                        bin_to_pkg.entry(fname.to_string()).or_insert_with(|| pkg.name.clone());
                    }
                    bin_to_pkg.insert(abs, pkg.name.clone());
                }
            }
        }

        raw_entries.push(pkg);
    }

    let pkgs = build_pacman_packages(raw_entries, foreign_pkgs);
    Ok((pkgs, desktop_to_pkg, bin_to_pkg, pkg_urls, pkg_packagers))
}

/// Parse Debian/Ubuntu `/var/lib/dpkg/status` directly in Rust.
pub fn parse_dpkg_status(content: &str) -> Vec<SystemPackage> {
    let mut results = Vec::new();
    let mut depends_map: HashMap<String, Vec<String>> = HashMap::new();

    for stanza in content.split("\n\n") {
        let stanza = stanza.trim();
        if stanza.is_empty() {
            continue;
        }

        let mut fields: HashMap<String, String> = HashMap::new();
        let mut last_key: Option<String> = None;

        for line in stanza.lines() {
            if line.starts_with(' ') || line.starts_with('\t') {
                if let Some(ref key) = last_key {
                    if let Some(val) = fields.get_mut(key) {
                        val.push('\n');
                        val.push_str(line.trim());
                    }
                }
                continue;
            }
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim().to_string();
                fields.insert(key.clone(), val);
                last_key = Some(key);
            }
        }

        let status = fields.get("status").map(|s| s.as_str()).unwrap_or("");
        if !status.contains("install ok installed") {
            continue;
        }
        let Some(name) = fields.get("package").cloned() else {
            continue;
        };
        let version = fields.get("version").cloned().unwrap_or_default();
        let arch = fields.get("architecture").cloned();
        // Installed-Size in dpkg status is measured in KiB.
        let installed_size_bytes = fields
            .get("installed-size")
            .and_then(|s| s.parse::<u64>().ok())
            .map(|kib| kib.saturating_mul(1024))
            .unwrap_or(0);
        let description = fields
            .get("description")
            .and_then(|d| d.lines().next())
            .unwrap_or("")
            .to_string();
        let section = fields.get("section").cloned();
        let essential_flag = fields
            .get("essential")
            .map(|v| v.eq_ignore_ascii_case("yes"))
            .unwrap_or(false);
        let priority_required = fields
            .get("priority")
            .map(|v| v.eq_ignore_ascii_case("required"))
            .unwrap_or(false);
        let depends_on: Vec<String> = fields
            .get("depends")
            .map(|d| {
                d.split(',')
                    .filter_map(|part| {
                        let first_alt = part.split('|').next()?.trim();
                        let pkg_name = first_alt
                            .split(|c: char| c.is_whitespace() || c == '(' || c == ':')
                            .next()?
                            .trim();
                        if pkg_name.is_empty() {
                            None
                        } else {
                            Some(pkg_name.to_string())
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        depends_map.insert(name.clone(), depends_on.clone());

        results.push(SystemPackage {
            is_essential: essential_flag || priority_required || is_essential_package(&name),
            name,
            version,
            available_version: None,
            source: SoftwareSource::Apt,
            repository: section.clone(),
            description,
            architecture: arch,
            installed_size_bytes,
            download_size_bytes: None,
            install_date_epoch: None,
            reason: InstallReason::Unknown,
            is_orphan: false,
            is_pinned: status.contains("hold"),
            groups: section.into_iter().collect(),
            licenses: Vec::new(),
            depends_on,
            required_by: Vec::new(),
        });
    }

    // Populate reverse dependencies in O(E).
    let mut rdeps: HashMap<String, Vec<String>> = HashMap::new();
    for (pkg_name, deps) in &depends_map {
        for dep in deps {
            rdeps.entry(dep.clone()).or_default().push(pkg_name.clone());
        }
    }
    for pkg in &mut results {
        if let Some(mut list) = rdeps.remove(&pkg.name) {
            list.sort();
            list.dedup();
            pkg.required_by = list;
        }
    }

    results
}

/// Parse single-invocation `rpm -qa --qf ...` tab-separated output.
pub fn parse_rpm_qa_output(output: &str, source: SoftwareSource) -> Vec<SystemPackage> {
    let mut pkgs = Vec::new();
    for line in output.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 8 {
            continue;
        }
        let name = parts[0].trim().to_string();
        if name.is_empty() {
            continue;
        }
        pkgs.push(SystemPackage {
            is_essential: is_essential_package(&name),
            name,
            version: parts[1].trim().to_string(),
            available_version: None,
            source,
            repository: None,
            description: parts[7].trim().to_string(),
            architecture: Some(parts[2].trim().to_string()).filter(|s| !s.is_empty()),
            installed_size_bytes: parts[3].trim().parse::<u64>().unwrap_or(0),
            download_size_bytes: None,
            install_date_epoch: parts[4].trim().parse::<i64>().ok(),
            reason: InstallReason::Unknown,
            is_orphan: false,
            is_pinned: false,
            groups: Some(parts[6].trim().to_string())
                .filter(|s| !s.is_empty() && s != "(none)")
                .into_iter()
                .collect(),
            licenses: Some(parts[5].trim().to_string())
                .filter(|s| !s.is_empty() && s != "(none)")
                .into_iter()
                .collect(),
            depends_on: Vec::new(),
            required_by: Vec::new(),
        });
    }
    pkgs
}

/// Parse `flatpak list --app --columns=application,name,version,branch,installation,size,origin,runtime,arch`.
pub fn parse_flatpak_apps_output(output: &str) -> Vec<FlatpakAppEntry> {
    let mut out = Vec::new();
    for line in output.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 7 {
            continue;
        }
        let app_id = cols[0].trim().to_string();
        if app_id.is_empty() {
            continue;
        }
        out.push(FlatpakAppEntry {
            app_id,
            name: cols[1].trim().to_string(),
            version: cols[2].trim().to_string(),
            branch: cols[3].trim().to_string(),
            installation: cols[4].trim().to_string(),
            size_bytes: parse_human_size(cols[5]).unwrap_or(0),
            origin: cols[6].trim().to_string(),
            runtime: cols
                .get(7)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            arch: cols
                .get(8)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
        });
    }
    out
}

/// Parse `flatpak list --runtime --columns=application,name,version,branch,arch,installation,size,origin,ref`.
pub fn parse_flatpak_runtimes_output(output: &str) -> Vec<FlatpakRuntimeEntry> {
    let mut out = Vec::new();
    for line in output.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 9 {
            continue;
        }
        let app_id = cols[0].trim().to_string();
        if app_id.is_empty() {
            continue;
        }
        out.push(FlatpakRuntimeEntry {
            app_id,
            name: cols[1].trim().to_string(),
            version: cols[2].trim().to_string(),
            branch: cols[3].trim().to_string(),
            arch: cols[4].trim().to_string(),
            installation: cols[5].trim().to_string(),
            size_bytes: parse_human_size(cols[6]).unwrap_or(0),
            origin: cols[7].trim().to_string(),
            ref_id: cols[8].trim().to_string(),
        });
    }
    out
}

/// Parse `snap list` stdout (skipping header line).
pub fn parse_snap_list_output(output: &str) -> Vec<SnapEntry> {
    let mut out = Vec::new();
    for (idx, line) in output.lines().enumerate() {
        if idx == 0 || line.trim().is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 5 {
            continue;
        }
        out.push(SnapEntry {
            name: parts[0].to_string(),
            version: parts[1].to_string(),
            revision: parts[2].to_string(),
            tracking: parts[3].to_string(),
            publisher: parts[4].to_string(),
            notes: parts.get(5).copied().unwrap_or("").to_string(),
        });
    }
    out
}

// ============================================================================
// Live Bulk Data Loaders (gracefully handle absent managers)
// ============================================================================

/// Query foreign (AUR / manually installed) Pacman package names via a single `pacman -Qmq` call.
fn query_pacman_foreign_set() -> HashSet<String> {
    let Ok(spec) = SafeCommandSpec::new("pacman", vec!["-Qmq".into()], false) else {
        return HashSet::new();
    };
    let Ok(out) = run_safe_command(&spec) else {
        return HashSet::new();
    };
    out.stdout
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

/// Load native package manager bulk database + desktop/binary file ownership index.
pub fn load_native_package_index() -> NativeFileIndex {
    let mut index = NativeFileIndex::default();

    // 1. Pacman (Arch / CachyOS / Manjaro / EndeavourOS)
    let pacman_dir = Path::new(PACMAN_LOCAL_DB);
    if pacman_dir.is_dir() {
        let foreign = query_pacman_foreign_set();
        if let Ok((pkgs, desktop_to_pkg, bin_to_pkg, pkg_urls, pkg_packagers)) =
            read_pacman_db_from_dir(pacman_dir, &foreign)
        {
            index.desktop_to_pkg = desktop_to_pkg;
            index.bin_to_pkg = bin_to_pkg;
            index.pkg_urls = pkg_urls;
            index.pkg_packagers = pkg_packagers;
            index.primary_native_source = Some(SoftwareSource::Pacman);
            for pkg in pkgs {
                index.packages.insert(pkg.name.clone(), pkg);
            }
            return index;
        }
    }

    // 2. DPKG / APT (Debian / Ubuntu / Pop!_OS / Mint)
    let dpkg_status = Path::new(DPKG_STATUS_PATH);
    if dpkg_status.is_file() {
        if let Ok(content) = fs::read_to_string(dpkg_status) {
            let pkgs = parse_dpkg_status(&content);
            for pkg in pkgs {
                index.packages.insert(pkg.name.clone(), pkg);
            }
            index.primary_native_source = Some(SoftwareSource::Apt);
            // Bulk read `/var/lib/dpkg/info/*.list` for desktop/binary ownership.
            if let Ok(entries) = fs::read_dir(DPKG_INFO_DIR) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) != Some("list") {
                        continue;
                    }
                    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                        continue;
                    };
                    let pkg_name = stem.split(':').next().unwrap_or(stem).to_string();
                    if let Ok(list_content) = fs::read_to_string(&path) {
                        for line in list_content.lines() {
                            let p = line.trim();
                            if p.ends_with(".desktop") && p.contains("applications/") {
                                index.desktop_to_pkg.insert(p.to_string(), pkg_name.clone());
                            } else if p.starts_with("/usr/bin/") || p.starts_with("/bin/") {
                                if let Some(fname) = Path::new(p).file_name().and_then(|s| s.to_str())
                                {
                                    index
                                        .bin_to_pkg
                                        .entry(fname.to_string())
                                        .or_insert_with(|| pkg_name.clone());
                                }
                                index.bin_to_pkg.insert(p.to_string(), pkg_name.clone());
                            }
                        }
                    }
                }
            }
            return index;
        }
    }

    // 3. RPM / DNF / Zypper (Fedora / RHEL / openSUSE)
    if find_binary("rpm").is_some() {
        let source = if find_binary("dnf").is_some() {
            SoftwareSource::Dnf
        } else if find_binary("zypper").is_some() {
            SoftwareSource::Zypper
        } else {
            SoftwareSource::Dnf
        };
        if let Ok(spec) = SafeCommandSpec::new(
            "rpm",
            vec![
                "-qa".into(),
                "--qf".into(),
                "%{NAME}\t%{VERSION}-%{RELEASE}\t%{ARCH}\t%{SIZE}\t%{INSTALLTIME}\t%{LICENSE}\t%{GROUP}\t%{SUMMARY}\n".into(),
            ],
            false,
        ) {
            if let Ok(out) = run_safe_command(&spec) {
                for pkg in parse_rpm_qa_output(&out.stdout, source) {
                    index.packages.insert(pkg.name.clone(), pkg);
                }
                index.primary_native_source = Some(source);
            }
        }
    }

    index
}

/// Bulk-list installed Flatpak apps via a single `flatpak list --app` call.
pub fn list_flatpak_apps() -> Vec<FlatpakAppEntry> {
    if find_binary("flatpak").is_none() {
        return Vec::new();
    }
    let Ok(spec) = SafeCommandSpec::new(
        "flatpak",
        vec![
            "list".into(),
            "--app".into(),
            "--columns=application,name,version,branch,installation,size,origin,runtime,arch".into(),
        ],
        false,
    ) else {
        return Vec::new();
    };
    match run_safe_command(&spec) {
        Ok(out) if out.exit_code == Some(0) => parse_flatpak_apps_output(&out.stdout),
        _ => Vec::new(),
    }
}

/// Bulk-list installed Flatpak runtimes via a single `flatpak list --runtime` call.
pub fn list_flatpak_runtimes() -> Vec<FlatpakRuntimeEntry> {
    if find_binary("flatpak").is_none() {
        return Vec::new();
    }
    let Ok(spec) = SafeCommandSpec::new(
        "flatpak",
        vec![
            "list".into(),
            "--runtime".into(),
            "--columns=application,name,version,branch,arch,installation,size,origin,ref".into(),
        ],
        false,
    ) else {
        return Vec::new();
    };
    match run_safe_command(&spec) {
        Ok(out) if out.exit_code == Some(0) => parse_flatpak_runtimes_output(&out.stdout),
        _ => Vec::new(),
    }
}

/// Identify Flatpak runtimes not referenced by any installed Flatpak application.
pub fn find_unused_flatpak_runtimes(
    apps: &[FlatpakAppEntry],
    runtimes: &[FlatpakRuntimeEntry],
) -> Vec<FlatpakRuntimeEntry> {
    // Collect active runtime refs and `(platform_prefix, branch)` pairs referenced by apps.
    let mut used_refs: HashSet<String> = HashSet::new();
    let mut used_branches: HashSet<String> = HashSet::new();
    for app in apps {
        if let Some(ref rt) = app.runtime {
            used_refs.insert(rt.clone());
            // rt format: `org.freedesktop.Platform/x86_64/25.08`
            if let Some(branch) = rt.rsplit('/').next() {
                used_branches.insert(branch.to_string());
                used_branches.insert(format!("{branch}-extra"));
            }
        }
    }

    runtimes
        .iter()
        .filter(|rt| {
            if used_refs.contains(&rt.ref_id) {
                return false;
            }
            // Locale/GL/codecs/GtkTheme extensions attached to an active branch are considered in-use.
            let is_extension = rt.app_id.contains(".GL.")
                || rt.app_id.contains(".Locale")
                || rt.app_id.contains(".codecs")
                || rt.app_id.contains(".Extension.")
                || rt.app_id.contains(".Gtk3theme.")
                || rt.app_id.contains(".VAAPI.")
                || rt.app_id.contains(".amd.")
                || rt.app_id.contains(".nvidia")
                || rt.app_id.contains("LinuxAudio.Plugins");
            if is_extension && (used_branches.contains(&rt.branch) || rt.app_id.contains(".Gtk3theme."))
            {
                return false;
            }
            // Keep Sdk if an app uses its matching Platform branch or vice versa? Only keep if explicitly referenced.
            true
        })
        .cloned()
        .collect()
}

/// Bulk-list installed Snap packages via a single `snap list` call.
pub fn list_snap_packages() -> Vec<SnapEntry> {
    if find_binary("snap").is_none() {
        return Vec::new();
    }
    let Ok(spec) = SafeCommandSpec::new("snap", vec!["list".into()], false) else {
        return Vec::new();
    };
    match run_safe_command(&spec) {
        Ok(out) if out.exit_code == Some(0) => parse_snap_list_output(&out.stdout),
        _ => Vec::new(),
    }
}

/// Collect all installed `SystemPackage` entries across active native manager, Flatpak, and Snap.
pub fn collect_all_installed_packages() -> Vec<SystemPackage> {
    let native = load_native_package_index();
    let mut all: Vec<SystemPackage> = native.packages.into_values().collect();

    for fp in list_flatpak_apps() {
        all.push(SystemPackage {
            name: fp.app_id,
            version: fp.version,
            available_version: None,
            source: SoftwareSource::Flatpak,
            repository: Some(fp.origin),
            description: fp.name,
            architecture: fp.arch,
            installed_size_bytes: fp.size_bytes,
            download_size_bytes: None,
            install_date_epoch: None,
            reason: InstallReason::Explicit,
            is_orphan: false,
            is_essential: false,
            is_pinned: false,
            groups: vec!["flatpak-app".into()],
            licenses: Vec::new(),
            depends_on: fp.runtime.into_iter().collect(),
            required_by: Vec::new(),
        });
    }

    for snap in list_snap_packages() {
        all.push(SystemPackage {
            name: snap.name,
            version: snap.version,
            available_version: None,
            source: SoftwareSource::Snap,
            repository: Some(snap.tracking),
            description: format!("Snap package by {}", snap.publisher),
            architecture: None,
            installed_size_bytes: 0,
            download_size_bytes: None,
            install_date_epoch: None,
            reason: InstallReason::Explicit,
            is_orphan: false,
            is_essential: false,
            is_pinned: false,
            groups: vec!["snap".into()],
            licenses: Vec::new(),
            depends_on: Vec::new(),
            required_by: Vec::new(),
        });
    }

    // Enrich with cached update info if available.
    if let Ok(cache) = runtime_cache().read() {
        if let Some((_, ref summary)) = cache.updates {
            let update_map: HashMap<(SoftwareSource, &str), &str> = summary
                .items
                .iter()
                .map(|u| ((u.source, u.name.as_str()), u.new_version.as_str()))
                .collect();
            for pkg in &mut all {
                if let Some(new_ver) = update_map.get(&(pkg.source, pkg.name.as_str())) {
                    pkg.available_version = Some((*new_ver).to_string());
                } else if pkg.source == SoftwareSource::Aur {
                    if let Some(new_ver) =
                        update_map.get(&(SoftwareSource::Pacman, pkg.name.as_str()))
                    {
                        pkg.available_version = Some((*new_ver).to_string());
                    }
                }
            }
        }
    }

    all.sort_by_key(|a| a.name.to_ascii_lowercase());
    all
}

// ============================================================================
// Command 9: get_package_managers
// ============================================================================

fn extract_binary_version(program: &str, flag: &str) -> Option<String> {
    let spec = SafeCommandSpec::new(program, vec![flag.into()], false).ok()?;
    let out = run_safe_command(&spec).ok()?;
    let combined = if out.stdout.trim().is_empty() {
        out.stderr
    } else {
        out.stdout
    };
    combined
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty() && !l.starts_with('.'))
        .map(|l| l.chars().take(80).collect())
}

pub fn get_package_managers() -> NexusResult<Vec<PackageManagerStatus>> {
    let native_index = load_native_package_index();
    let native_count = native_index.packages.len();
    let aur_count = native_index
        .packages
        .values()
        .filter(|p| p.source == SoftwareSource::Aur)
        .count();
    let primary_native = native_index.primary_native_source;

    let flatpak_apps = list_flatpak_apps();
    let flatpak_runtimes = list_flatpak_runtimes();
    let snap_pkgs = list_snap_packages();

    let cached_update_counts: HashMap<SoftwareSource, usize> = runtime_cache()
        .read()
        .ok()
        .and_then(|c| c.updates.as_ref().map(|(_, s)| {
            let mut counts = HashMap::new();
            for item in &s.items {
                *counts.entry(item.source).or_insert(0) += 1;
            }
            counts
        }))
        .unwrap_or_default();

    let managers = [
        (PackageManagerKind::Pacman, "pacman", "--version", Some(SoftwareSource::Pacman)),
        (PackageManagerKind::Paru, "paru", "--version", Some(SoftwareSource::Aur)),
        (PackageManagerKind::Yay, "yay", "--version", Some(SoftwareSource::Aur)),
        (PackageManagerKind::Apt, "apt-get", "--version", Some(SoftwareSource::Apt)),
        (PackageManagerKind::Dnf, "dnf", "--version", Some(SoftwareSource::Dnf)),
        (PackageManagerKind::Zypper, "zypper", "--version", Some(SoftwareSource::Zypper)),
        (PackageManagerKind::Flatpak, "flatpak", "--version", Some(SoftwareSource::Flatpak)),
        (PackageManagerKind::Snap, "snap", "version", Some(SoftwareSource::Snap)),
    ];

    let mut statuses = Vec::with_capacity(managers.len());

    for (kind, bin, ver_flag, src_opt) in managers {
        let bin_path = find_binary(bin);
        let available = bin_path.is_some();
        let version = if available {
            extract_binary_version(bin, ver_flag)
        } else {
            None
        };

        let is_primary = available && src_opt.is_some() && src_opt == primary_native;

        let installed_count = if !available {
            None
        } else {
            match kind {
                PackageManagerKind::Pacman if primary_native == Some(SoftwareSource::Pacman) => {
                    Some(native_count)
                }
                PackageManagerKind::Paru | PackageManagerKind::Yay => Some(aur_count),
                PackageManagerKind::Apt if primary_native == Some(SoftwareSource::Apt) => {
                    Some(native_count)
                }
                PackageManagerKind::Dnf if primary_native == Some(SoftwareSource::Dnf) => {
                    Some(native_count)
                }
                PackageManagerKind::Zypper if primary_native == Some(SoftwareSource::Zypper) => {
                    Some(native_count)
                }
                PackageManagerKind::Flatpak => Some(flatpak_apps.len() + flatpak_runtimes.len()),
                PackageManagerKind::Snap => Some(snap_pkgs.len()),
                _ => Some(0),
            }
        };

        let cache_size_bytes = if !available {
            None
        } else {
            match kind {
                PackageManagerKind::Pacman => {
                    let p = Path::new("/var/cache/pacman/pkg");
                    p.is_dir().then(|| dir_size_bounded(p, 2, 50_000).0)
                }
                PackageManagerKind::Yay => dirs::cache_dir()
                    .map(|c| c.join("yay"))
                    .filter(|p| p.is_dir())
                    .map(|p| dir_size_bounded(&p, 3, 20_000).0),
                PackageManagerKind::Paru => dirs::cache_dir()
                    .map(|c| c.join("paru"))
                    .filter(|p| p.is_dir())
                    .map(|p| dir_size_bounded(&p, 3, 20_000).0),
                PackageManagerKind::Apt => {
                    let p = Path::new("/var/cache/apt/archives");
                    p.is_dir().then(|| dir_size_bounded(p, 2, 50_000).0)
                }
                PackageManagerKind::Dnf => {
                    let p = Path::new("/var/cache/dnf");
                    p.is_dir().then(|| dir_size_bounded(p, 3, 50_000).0)
                }
                PackageManagerKind::Zypper => {
                    let p = Path::new("/var/cache/zypp");
                    p.is_dir().then(|| dir_size_bounded(p, 3, 50_000).0)
                }
                PackageManagerKind::Flatpak => {
                    let unused = find_unused_flatpak_runtimes(&flatpak_apps, &flatpak_runtimes);
                    Some(unused.iter().map(|r| r.size_bytes).sum())
                }
                PackageManagerKind::Snap => None,
            }
        };

        let pending_updates_count = if !available {
            None
        } else {
            src_opt.and_then(|s| cached_update_counts.get(&s).copied())
        };

        statuses.push(PackageManagerStatus {
            kind,
            available,
            binary_path: bin_path.map(|p| p.to_string_lossy().into_owned()),
            version,
            is_primary,
            supports_search: available,
            supports_updates: available,
            supports_orphans: available
                && matches!(
                    kind,
                    PackageManagerKind::Pacman
                        | PackageManagerKind::Apt
                        | PackageManagerKind::Dnf
                        | PackageManagerKind::Flatpak
                ),
            supports_cache_clean: available
                && matches!(
                    kind,
                    PackageManagerKind::Pacman
                        | PackageManagerKind::Paru
                        | PackageManagerKind::Yay
                        | PackageManagerKind::Apt
                        | PackageManagerKind::Dnf
                        | PackageManagerKind::Zypper
                        | PackageManagerKind::Flatpak
                ),
            installed_count,
            pending_updates_count,
            cache_size_bytes,
        });
    }

    Ok(statuses)
}

// ============================================================================
// Command 10: search_packages
// ============================================================================

/// Validate a search query string (delegates to [`crate::security::validate_search_query`]).
pub fn validate_search_query(query: &str) -> NexusResult<()> {
    crate::security::validate_search_query(query)
}

/// Parse `pacman -Ss <query>` output into repository `SystemPackage` rows.
pub fn parse_pacman_search_output(
    output: &str,
    installed_map: &HashMap<String, SystemPackage>,
) -> Vec<SystemPackage> {
    let mut items = Vec::new();
    let lines: Vec<&str> = output.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let header = lines[i];
        if !header.starts_with(' ') && header.contains('/') {
            let desc = lines
                .get(i + 1)
                .map(|l| l.trim().to_string())
                .unwrap_or_default();
            if let Some((repo, rest)) = header.split_once('/') {
                let mut tokens = rest.split_whitespace();
                if let Some(name) = tokens.next() {
                    let version = tokens.next().unwrap_or("").to_string();
                    if let Some(inst) = installed_map.get(name) {
                        let mut pkg = inst.clone();
                        pkg.repository = Some(repo.to_string());
                        if pkg.version != version && !version.is_empty() {
                            pkg.available_version = Some(version);
                        }
                        items.push(pkg);
                    } else {
                        items.push(SystemPackage {
                            is_essential: is_essential_package(name),
                            name: name.to_string(),
                            version,
                            available_version: None,
                            source: SoftwareSource::Pacman,
                            repository: Some(repo.to_string()),
                            description: desc,
                            architecture: None,
                            installed_size_bytes: 0,
                            download_size_bytes: None,
                            install_date_epoch: None,
                            reason: InstallReason::Unknown,
                            is_orphan: false,
                            is_pinned: false,
                            groups: Vec::new(),
                            licenses: Vec::new(),
                            depends_on: Vec::new(),
                            required_by: Vec::new(),
                        });
                    }
                }
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    items
}

pub fn search_packages(query: PackageSearchQuery) -> NexusResult<PackageSearchResult> {
    let q_trimmed = query.query.trim();
    validate_search_query(q_trimmed)?;

    let installed = collect_all_installed_packages();
    let q_lower = q_trimmed.to_ascii_lowercase();

    // Installed-only mode (or empty query / filter-only mode): pure fast in-memory filtering!
    if query.installed_only || q_trimmed.is_empty() || query.orphans_only || query.updates_only {
        let mut filtered: Vec<SystemPackage> = installed
            .into_iter()
            .filter(|pkg| {
                if !query.sources.is_empty() && !query.sources.contains(&pkg.source) {
                    return false;
                }
                if query.orphans_only && !pkg.is_orphan {
                    return false;
                }
                if query.updates_only && pkg.available_version.is_none() {
                    return false;
                }
                if !q_lower.is_empty() {
                    let in_name = pkg.name.to_ascii_lowercase().contains(&q_lower);
                    let in_desc = pkg.description.to_ascii_lowercase().contains(&q_lower);
                    let in_group = pkg
                        .groups
                        .iter()
                        .any(|g| g.to_ascii_lowercase().contains(&q_lower));
                    if !in_name && !in_desc && !in_group {
                        return false;
                    }
                }
                true
            })
            .collect();

        if !q_lower.is_empty() {
            filtered.sort_by(|a, b| {
                let rank = |p: &SystemPackage| -> u8 {
                    let nl = p.name.to_ascii_lowercase();
                    if nl == q_lower {
                        0
                    } else if nl.starts_with(&q_lower) {
                        1
                    } else if nl.contains(&q_lower) {
                        2
                    } else {
                        3
                    }
                };
                rank(a)
                    .cmp(&rank(b))
                    .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
            });
        }

        let total_count = filtered.len();
        let offset = query.offset.unwrap_or(0);
        let limit = query.limit.unwrap_or(200).min(5_000);
        let items = filtered.into_iter().skip(offset).take(limit).collect();

        return Ok(PackageSearchResult { total_count, items });
    }

    // Repository search mode across requested (or all available) managers.
    let installed_map: HashMap<String, SystemPackage> = installed
        .into_iter()
        .map(|p| (p.name.clone(), p))
        .collect();
    let wants = |src: SoftwareSource| query.sources.is_empty() || query.sources.contains(&src);
    let mut results = Vec::new();

    if wants(SoftwareSource::Pacman) && find_binary("pacman").is_some() {
        if let Ok(spec) = SafeCommandSpec::new(
            "pacman",
            vec!["-Ss".into(), "--".into(), q_trimmed.to_string()],
            false,
        ) {
            if let Ok(out) = run_safe_command(&spec) {
                results.extend(parse_pacman_search_output(&out.stdout, &installed_map));
            }
        }
    }

    if wants(SoftwareSource::Apt) && find_binary("apt-cache").is_some() {
        if let Ok(spec) = SafeCommandSpec::new(
            "apt-cache",
            vec!["search".into(), "--".into(), q_trimmed.to_string()],
            false,
        ) {
            if let Ok(out) = run_safe_command(&spec) {
                for line in out.stdout.lines().take(250) {
                    if let Some((name, desc)) = line.split_once(" - ") {
                        let name = name.trim();
                        if let Some(inst) = installed_map.get(name) {
                            results.push(inst.clone());
                        } else {
                            results.push(SystemPackage {
                                is_essential: is_essential_package(name),
                                name: name.to_string(),
                                version: String::new(),
                                available_version: None,
                                source: SoftwareSource::Apt,
                                repository: Some("apt".into()),
                                description: desc.trim().to_string(),
                                architecture: None,
                                installed_size_bytes: 0,
                                download_size_bytes: None,
                                install_date_epoch: None,
                                reason: InstallReason::Unknown,
                                is_orphan: false,
                                is_pinned: false,
                                groups: Vec::new(),
                                licenses: Vec::new(),
                                depends_on: Vec::new(),
                                required_by: Vec::new(),
                            });
                        }
                    }
                }
            }
        }
    }

    if wants(SoftwareSource::Dnf) && find_binary("dnf").is_some() {
        if let Ok(spec) = SafeCommandSpec::new(
            "dnf",
            vec!["search".into(), "-q".into(), "--".into(), q_trimmed.to_string()],
            false,
        ) {
            if let Ok(out) = run_safe_command(&spec) {
                for line in out.stdout.lines().take(250) {
                    if line.starts_with('=') || !line.contains(" : ") {
                        continue;
                    }
                    if let Some((lhs, desc)) = line.split_once(" : ") {
                        let name = lhs.split('.').next().unwrap_or(lhs).trim();
                        if name.is_empty() {
                            continue;
                        }
                        results.push(SystemPackage {
                            is_essential: is_essential_package(name),
                            name: name.to_string(),
                            version: String::new(),
                            available_version: None,
                            source: SoftwareSource::Dnf,
                            repository: Some("dnf".into()),
                            description: desc.trim().to_string(),
                            architecture: None,
                            installed_size_bytes: 0,
                            download_size_bytes: None,
                            install_date_epoch: None,
                            reason: InstallReason::Unknown,
                            is_orphan: false,
                            is_pinned: false,
                            groups: Vec::new(),
                            licenses: Vec::new(),
                            depends_on: Vec::new(),
                            required_by: Vec::new(),
                        });
                    }
                }
            }
        }
    }

    if wants(SoftwareSource::Flatpak) && find_binary("flatpak").is_some() {
        if let Ok(spec) = SafeCommandSpec::new(
            "flatpak",
            vec![
                "search".into(),
                "--columns=application,name,description,version,remotes".into(),
                "--".into(),
                q_trimmed.to_string(),
            ],
            false,
        ) {
            if let Ok(out) = run_safe_command(&spec) {
                for line in out.stdout.lines().take(150) {
                    let cols: Vec<&str> = line.split('\t').collect();
                    if cols.len() < 4 || cols[0].trim().is_empty() {
                        continue;
                    }
                    let app_id = cols[0].trim().to_string();
                    results.push(SystemPackage {
                        name: app_id,
                        version: cols[3].trim().to_string(),
                        available_version: None,
                        source: SoftwareSource::Flatpak,
                        repository: cols.get(4).map(|s| s.trim().to_string()),
                        description: format!("{}: {}", cols[1].trim(), cols[2].trim()),
                        architecture: None,
                        installed_size_bytes: 0,
                        download_size_bytes: None,
                        install_date_epoch: None,
                        reason: InstallReason::Unknown,
                        is_orphan: false,
                        is_essential: false,
                        is_pinned: false,
                        groups: vec!["flatpak".into()],
                        licenses: Vec::new(),
                        depends_on: Vec::new(),
                        required_by: Vec::new(),
                    });
                }
            }
        }
    }

    if wants(SoftwareSource::Snap) && find_binary("snap").is_some() {
        if let Ok(spec) = SafeCommandSpec::new(
            "snap",
            vec!["find".into(), "--".into(), q_trimmed.to_string()],
            false,
        ) {
            if let Ok(out) = run_safe_command(&spec) {
                for (idx, line) in out.stdout.lines().enumerate() {
                    if idx == 0 || line.trim().is_empty() {
                        continue;
                    }
                    let cols: Vec<&str> = line.split_whitespace().collect();
                    if cols.len() < 5 {
                        continue;
                    }
                    results.push(SystemPackage {
                        name: cols[0].to_string(),
                        version: cols[1].to_string(),
                        available_version: None,
                        source: SoftwareSource::Snap,
                        repository: Some("snapcraft".into()),
                        description: cols[4..].join(" "),
                        architecture: None,
                        installed_size_bytes: 0,
                        download_size_bytes: None,
                        install_date_epoch: None,
                        reason: InstallReason::Unknown,
                        is_orphan: false,
                        is_essential: false,
                        is_pinned: false,
                        groups: vec!["snap".into()],
                        licenses: Vec::new(),
                        depends_on: Vec::new(),
                        required_by: Vec::new(),
                    });
                }
            }
        }
    }

    let total_count = results.len();
    let offset = query.offset.unwrap_or(0);
    let limit = query.limit.unwrap_or(150).min(1_000);
    let items = results.into_iter().skip(offset).take(limit).collect();

    Ok(PackageSearchResult { total_count, items })
}

// ============================================================================
// Command 11: check_package_updates (non-destructive)
// ============================================================================

/// Parse `checkupdates` or `pacman -Qu` lines: `"pkg old_ver -> new_ver"`.
pub fn parse_pacman_updates_output(output: &str) -> Vec<PackageUpdateItem> {
    let mut items = Vec::new();
    for line in output.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 4 && parts[2] == "->" {
            items.push(PackageUpdateItem {
                name: parts[0].to_string(),
                source: SoftwareSource::Pacman,
                repository: None,
                current_version: parts[1].to_string(),
                new_version: parts[3].to_string(),
                download_size_bytes: None,
                delta_size_bytes: None,
                is_security: false,
                summary: None,
            });
        }
    }
    items
}

pub fn check_package_updates(force_sync: Option<bool>) -> NexusResult<UpdateSummary> {
    let mut items = Vec::new();
    let want_sync = force_sync.unwrap_or(false);

    // 1. Pacman (`checkupdates` safely syncs to a temp DB if requested/available, else `pacman -Qu`)
    if find_binary("pacman").is_some() {
        let mut parsed = Vec::new();
        let mut ran_checkupdates = false;
        if want_sync && find_binary("checkupdates").is_some() {
            if let Ok(mut spec) = SafeCommandSpec::new("checkupdates", vec![], false) {
                spec.timeout_secs = Some(45);
                if let Ok(out) = run_safe_command(&spec) {
                    // checkupdates returns 0 (updates), 2 (no updates), 1 (error/offline)
                    if matches!(out.exit_code, Some(0) | Some(2)) {
                        parsed = parse_pacman_updates_output(&out.stdout);
                        ran_checkupdates = true;
                    }
                }
            }
        }
        if !ran_checkupdates {
            if let Ok(spec) = SafeCommandSpec::new("pacman", vec!["-Qu".into()], false) {
                if let Ok(out) = run_safe_command(&spec) {
                    // pacman -Qu returns 0 when updates exist, 1 when up-to-date
                    parsed = parse_pacman_updates_output(&out.stdout);
                }
            }
        }
        items.extend(parsed);
    }

    // 2. APT (non-destructive simulation via `apt-get -s upgrade`)
    if find_binary("apt-get").is_some() {
        if let Ok(spec) = SafeCommandSpec::new(
            "apt-get",
            vec!["-s".into(), "upgrade".into()],
            false,
        ) {
            if let Ok(out) = run_safe_command(&spec) {
                for line in out.stdout.lines() {
                    // Format: Inst pkg [old] (new repo [arch])
                    if let Some(rest) = line.strip_prefix("Inst ") {
                        let parts: Vec<&str> = rest.split_whitespace().collect();
                        if parts.len() >= 3 {
                            let name = parts[0].to_string();
                            let current = parts[1]
                                .trim_matches(|c| c == '[' || c == ']')
                                .to_string();
                            let new_ver = parts[2].trim_start_matches('(').to_string();
                            let is_security = rest.to_ascii_lowercase().contains("security");
                            items.push(PackageUpdateItem {
                                name,
                                source: SoftwareSource::Apt,
                                repository: Some("apt".into()),
                                current_version: current,
                                new_version: new_ver,
                                download_size_bytes: None,
                                delta_size_bytes: None,
                                is_security,
                                summary: None,
                            });
                        }
                    }
                }
            }
        }
    }

    // 3. DNF (`dnf check-update -q`, exit 100 means updates exist)
    if find_binary("dnf").is_some() {
        if let Ok(spec) =
            SafeCommandSpec::new("dnf", vec!["check-update".into(), "-q".into()], false)
        {
            if let Ok(out) = run_safe_command(&spec) {
                if out.exit_code == Some(100) {
                    for line in out.stdout.lines() {
                        let parts: Vec<&str> = line.split_whitespace().collect();
                        if parts.len() >= 3 && !parts[0].starts_with("Obsoleting") {
                            let name = parts[0]
                                .rsplit_once('.')
                                .map(|(n, _)| n)
                                .unwrap_or(parts[0])
                                .to_string();
                            items.push(PackageUpdateItem {
                                name,
                                source: SoftwareSource::Dnf,
                                repository: Some(parts[2].to_string()),
                                current_version: String::new(),
                                new_version: parts[1].to_string(),
                                download_size_bytes: None,
                                delta_size_bytes: None,
                                is_security: false,
                                summary: None,
                            });
                        }
                    }
                }
            }
        }
    }

    // 4. Flatpak (`flatpak remote-ls --updates`, gracefully skips if offline)
    if find_binary("flatpak").is_some() {
        let installed_fp: HashMap<String, String> = list_flatpak_apps()
            .into_iter()
            .map(|a| (a.app_id, a.version))
            .collect();
        if let Ok(mut spec) = SafeCommandSpec::new(
            "flatpak",
            vec![
                "remote-ls".into(),
                "--updates".into(),
                "--columns=application,version,origin,download-size".into(),
            ],
            false,
        ) {
            spec.timeout_secs = Some(25);
            if let Ok(out) = run_safe_command(&spec) {
                if out.exit_code == Some(0) {
                    for line in out.stdout.lines() {
                        let cols: Vec<&str> = line.split('\t').collect();
                        if cols.len() >= 3 && !cols[0].trim().is_empty() {
                            let app_id = cols[0].trim().to_string();
                            let current_version = installed_fp
                                .get(&app_id)
                                .cloned()
                                .unwrap_or_default();
                            items.push(PackageUpdateItem {
                                name: app_id,
                                source: SoftwareSource::Flatpak,
                                repository: Some(cols[2].trim().to_string()),
                                current_version,
                                new_version: cols[1].trim().to_string(),
                                download_size_bytes: cols.get(3).and_then(|s| parse_human_size(s)),
                                delta_size_bytes: None,
                                is_security: false,
                                summary: None,
                            });
                        }
                    }
                }
            }
        }
    }

    // 5. Snap (`snap refresh --list`)
    if find_binary("snap").is_some() {
        if let Ok(spec) =
            SafeCommandSpec::new("snap", vec!["refresh".into(), "--list".into()], false)
        {
            if let Ok(out) = run_safe_command(&spec) {
                for (idx, line) in out.stdout.lines().enumerate() {
                    if idx == 0 || line.trim().is_empty() {
                        continue;
                    }
                    let cols: Vec<&str> = line.split_whitespace().collect();
                    if cols.len() >= 2 {
                        items.push(PackageUpdateItem {
                            name: cols[0].to_string(),
                            source: SoftwareSource::Snap,
                            repository: Some("snapcraft".into()),
                            current_version: String::new(),
                            new_version: cols[1].to_string(),
                            download_size_bytes: None,
                            delta_size_bytes: None,
                            is_security: false,
                            summary: None,
                        });
                    }
                }
            }
        }
    }

    let total_updates = items.len();
    let security_updates = items.iter().filter(|i| i.is_security).count();
    let total_download_bytes = items.iter().filter_map(|i| i.download_size_bytes).sum();

    let checked_at_ms = now_ms();
    // Cache before fetching manager statuses so manager counts reflect this scan.
    let draft_summary = UpdateSummary {
        checked_at_ms,
        total_updates,
        security_updates,
        total_download_bytes,
        items: items.clone(),
        manager_statuses: Vec::new(),
    };
    if let Ok(mut cache) = runtime_cache().write() {
        cache.updates = Some((checked_at_ms, draft_summary));
    }

    let manager_statuses = get_package_managers()?;
    let summary = UpdateSummary {
        checked_at_ms,
        total_updates,
        security_updates,
        total_download_bytes,
        items,
        manager_statuses,
    };
    if let Ok(mut cache) = runtime_cache().write() {
        cache.updates = Some((checked_at_ms, summary.clone()));
    }

    Ok(summary)
}

// ============================================================================
// Commands 12 & 13: plan_package_operation & execute_package_operation
// ============================================================================

fn build_package_command_spec(
    kind: PackageOperationKind,
    source: SoftwareSource,
    packages: &[String],
    remove_unused_deps: bool,
) -> NexusResult<SafeCommandSpec> {
    match source {
        SoftwareSource::Pacman => match kind {
            PackageOperationKind::Install | PackageOperationKind::Upgrade => {
                let mut args = vec!["-S".into(), "--noconfirm".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("pacman", args, true)
            }
            PackageOperationKind::Remove => {
                let flag = if remove_unused_deps { "-Rns" } else { "-R" };
                let mut args = vec![flag.into(), "--noconfirm".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("pacman", args, true)
            }
            PackageOperationKind::UpgradeAll => {
                SafeCommandSpec::new("pacman", vec!["-Syu".into(), "--noconfirm".into()], true)
            }
            PackageOperationKind::SyncMetadata => {
                SafeCommandSpec::new("pacman", vec!["-Sy".into()], true)
            }
            PackageOperationKind::RemoveOrphans => {
                let mut args = vec!["-Rns".into(), "--noconfirm".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("pacman", args, true)
            }
            PackageOperationKind::CleanCache => {
                if find_binary("paccache").is_some() {
                    SafeCommandSpec::new("paccache", vec!["-rk2".into()], true)
                } else {
                    SafeCommandSpec::new("pacman", vec!["-Sc".into(), "--noconfirm".into()], true)
                }
            }
        },
        SoftwareSource::Aur => {
            let helper = if find_binary("paru").is_some() {
                "paru"
            } else if find_binary("yay").is_some() {
                "yay"
            } else {
                return Err(NexusError::not_found(
                    "No AUR helper (paru or yay) is installed on this host",
                ));
            };
            // AUR helpers must run as unprivileged user (they handle privilege escalation internally).
            match kind {
                PackageOperationKind::Install | PackageOperationKind::Upgrade => {
                    let mut args = vec!["-S".into(), "--noconfirm".into(), "--".into()];
                    args.extend(packages.iter().cloned());
                    SafeCommandSpec::new(helper, args, false)
                }
                PackageOperationKind::Remove => {
                    let flag = if remove_unused_deps { "-Rns" } else { "-R" };
                    let mut args = vec![flag.into(), "--noconfirm".into(), "--".into()];
                    args.extend(packages.iter().cloned());
                    SafeCommandSpec::new("pacman", args, true)
                }
                PackageOperationKind::UpgradeAll => {
                    SafeCommandSpec::new(helper, vec!["-Syu".into(), "--noconfirm".into()], false)
                }
                PackageOperationKind::SyncMetadata => {
                    SafeCommandSpec::new(helper, vec!["-Sy".into()], false)
                }
                PackageOperationKind::RemoveOrphans => {
                    let mut args = vec!["-Rns".into(), "--noconfirm".into(), "--".into()];
                    args.extend(packages.iter().cloned());
                    SafeCommandSpec::new("pacman", args, true)
                }
                PackageOperationKind::CleanCache => {
                    SafeCommandSpec::new(helper, vec!["-Sc".into(), "--noconfirm".into()], false)
                }
            }
        }
        SoftwareSource::Apt => match kind {
            PackageOperationKind::Install | PackageOperationKind::Upgrade => {
                let mut args = vec!["install".into(), "-y".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("apt-get", args, true)
            }
            PackageOperationKind::Remove => {
                let mut args = vec!["remove".into(), "-y".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("apt-get", args, true)
            }
            PackageOperationKind::UpgradeAll => {
                SafeCommandSpec::new("apt-get", vec!["upgrade".into(), "-y".into()], true)
            }
            PackageOperationKind::SyncMetadata => {
                SafeCommandSpec::new("apt-get", vec!["update".into()], true)
            }
            PackageOperationKind::RemoveOrphans => {
                SafeCommandSpec::new("apt-get", vec!["autoremove".into(), "-y".into()], true)
            }
            PackageOperationKind::CleanCache => {
                SafeCommandSpec::new("apt-get", vec!["clean".into()], true)
            }
        },
        SoftwareSource::Dnf => match kind {
            PackageOperationKind::Install => {
                let mut args = vec!["install".into(), "-y".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("dnf", args, true)
            }
            PackageOperationKind::Upgrade => {
                let mut args = vec!["upgrade".into(), "-y".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("dnf", args, true)
            }
            PackageOperationKind::Remove => {
                let mut args = vec!["remove".into(), "-y".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("dnf", args, true)
            }
            PackageOperationKind::UpgradeAll => {
                SafeCommandSpec::new("dnf", vec!["upgrade".into(), "-y".into()], true)
            }
            PackageOperationKind::SyncMetadata => {
                SafeCommandSpec::new("dnf", vec!["makecache".into()], true)
            }
            PackageOperationKind::RemoveOrphans => {
                SafeCommandSpec::new("dnf", vec!["autoremove".into(), "-y".into()], true)
            }
            PackageOperationKind::CleanCache => {
                SafeCommandSpec::new("dnf", vec!["clean".into(), "packages".into()], true)
            }
        },
        SoftwareSource::Zypper => match kind {
            PackageOperationKind::Install => {
                let mut args = vec!["--non-interactive".into(), "install".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("zypper", args, true)
            }
            PackageOperationKind::Upgrade => {
                let mut args = vec!["--non-interactive".into(), "update".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("zypper", args, true)
            }
            PackageOperationKind::Remove => {
                let mut args = vec!["--non-interactive".into(), "remove".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("zypper", args, true)
            }
            PackageOperationKind::UpgradeAll => SafeCommandSpec::new(
                "zypper",
                vec!["--non-interactive".into(), "update".into()],
                true,
            ),
            PackageOperationKind::SyncMetadata => {
                SafeCommandSpec::new("zypper", vec!["refresh".into()], true)
            }
            PackageOperationKind::RemoveOrphans => {
                if packages.is_empty() {
                    return Err(NexusError::validation(
                        "Specify at least one unneeded Zypper package to remove",
                    ));
                }
                let mut args = vec!["--non-interactive".into(), "remove".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("zypper", args, true)
            }
            PackageOperationKind::CleanCache => {
                SafeCommandSpec::new("zypper", vec!["clean".into()], true)
            }
        },
        SoftwareSource::Flatpak => match kind {
            PackageOperationKind::Install => {
                let mut args = vec!["install".into(), "-y".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("flatpak", args, false)
            }
            PackageOperationKind::Remove => {
                let mut args = vec!["uninstall".into(), "-y".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("flatpak", args, false)
            }
            PackageOperationKind::Upgrade => {
                let mut args = vec!["update".into(), "-y".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("flatpak", args, false)
            }
            PackageOperationKind::UpgradeAll => {
                SafeCommandSpec::new("flatpak", vec!["update".into(), "-y".into()], false)
            }
            PackageOperationKind::SyncMetadata => {
                SafeCommandSpec::new("flatpak", vec!["update".into(), "--appstream".into()], false)
            }
            PackageOperationKind::RemoveOrphans | PackageOperationKind::CleanCache => {
                SafeCommandSpec::new(
                    "flatpak",
                    vec!["uninstall".into(), "--unused".into(), "-y".into()],
                    false,
                )
            }
        },
        SoftwareSource::Snap => match kind {
            PackageOperationKind::Install => {
                let mut args = vec!["install".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("snap", args, true)
            }
            PackageOperationKind::Remove => {
                let mut args = vec!["remove".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("snap", args, true)
            }
            PackageOperationKind::Upgrade => {
                let mut args = vec!["refresh".into(), "--".into()];
                args.extend(packages.iter().cloned());
                SafeCommandSpec::new("snap", args, true)
            }
            PackageOperationKind::UpgradeAll => {
                SafeCommandSpec::new("snap", vec!["refresh".into()], true)
            }
            _ => Err(NexusError::validation(
                "This package operation is not supported for Snap",
            )),
        },
        other => Err(NexusError::validation(format!(
            "Package operations are not supported for source '{other:?}'"
        ))),
    }
}

pub fn compute_package_op_plan_hash(
    kind: PackageOperationKind,
    source: SoftwareSource,
    packages: &[String],
    effective_packages: &[String],
    remove_unused_deps: bool,
    command_preview: &[String],
) -> String {
    let mut parts = vec![
        "pkg_op".to_string(),
        format!("{kind:?}"),
        format!("{source:?}"),
        format!("remove_unused_deps={remove_unused_deps}"),
    ];
    let mut sorted = packages.to_vec();
    sorted.sort();
    parts.push("req:".to_string());
    parts.extend(sorted);
    let mut sorted_eff = effective_packages.to_vec();
    sorted_eff.sort();
    parts.push("eff:".to_string());
    parts.extend(sorted_eff);
    parts.push("cmd:".to_string());
    parts.extend(command_preview.iter().cloned());
    compute_plan_hash(&parts)
}

pub fn plan_package_operation(
    state: &AppState,
    kind: PackageOperationKind,
    source: SoftwareSource,
    packages: Vec<String>,
) -> NexusResult<PackageOperationPlan> {
    let requires_pkg_list = matches!(
        kind,
        PackageOperationKind::Install
            | PackageOperationKind::Remove
            | PackageOperationKind::Upgrade
    );

    if requires_pkg_list && packages.is_empty() {
        return Err(NexusError::validation(
            "At least one package name must be specified for this operation",
        ));
    }

    for pkg in &packages {
        validate_package_name(pkg)?;
    }

    let mut effective_packages = packages.clone();
    let mut warnings = Vec::new();
    let mut is_blocked = false;
    let mut block_reason = None;

    // Resolve orphans dynamically if RemoveOrphans on Pacman/Aur.
    if kind == PackageOperationKind::RemoveOrphans
        && matches!(source, SoftwareSource::Pacman | SoftwareSource::Aur)
        && effective_packages.is_empty()
    {
        let native = load_native_package_index();
        effective_packages = native
            .packages
            .values()
            .filter(|p| p.is_orphan && !p.is_essential)
            .map(|p| p.name.clone())
            .collect();
        effective_packages.sort();
        if effective_packages.is_empty() {
            warnings.push("No orphan packages were detected on this system.".into());
        }
    }

    // Essential package guard for removals!
    if matches!(
        kind,
        PackageOperationKind::Remove | PackageOperationKind::RemoveOrphans
    ) {
        let blocked_pkgs: Vec<&String> = effective_packages
            .iter()
            .filter(|p| is_essential_package(p))
            .collect();
        if !blocked_pkgs.is_empty() {
            is_blocked = true;
            let joined = blocked_pkgs
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let msg = format!(
                "Essential operating system package(s) cannot be removed: {joined}"
            );
            warnings.push(msg.clone());
            block_reason = Some(msg);
        }
    }

    let native_index = load_native_package_index();
    let mut estimated_disk_delta_bytes: Option<i64> = None;

    if kind == PackageOperationKind::Remove {
        let mut total_removed: u64 = 0;
        for pkg_name in &effective_packages {
            if let Some(pkg) = native_index.packages.get(pkg_name) {
                total_removed = total_removed.saturating_add(pkg.installed_size_bytes);
                if !pkg.required_by.is_empty() {
                    warnings.push(format!(
                        "'{}' is required by {} package(s): {}",
                        pkg_name,
                        pkg.required_by.len(),
                        pkg.required_by
                            .iter()
                            .take(6)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
            }
        }
        if total_removed > 0 {
            estimated_disk_delta_bytes = Some(-(total_removed as i64));
        }
    }

    if kind == PackageOperationKind::UpgradeAll {
        warnings.push(
            "System-wide upgrade modifies installed packages; review pending updates carefully before confirming."
                .into(),
        );
    }

    let spec = build_package_command_spec(kind, source, &effective_packages, false)?;
    let command_preview = spec.preview_argv();
    let requires_elevation = spec.elevated;

    let risk_level = if is_blocked {
        RiskLevel::Blocked
    } else if matches!(
        kind,
        PackageOperationKind::Remove | PackageOperationKind::UpgradeAll
    ) && !warnings.is_empty()
    {
        RiskLevel::Danger
    } else if requires_elevation {
        RiskLevel::Caution
    } else {
        RiskLevel::Safe
    };

    let operation_id = uuid::Uuid::new_v4().to_string();
    let plan_hash = compute_package_op_plan_hash(
        kind,
        source,
        &packages,
        &effective_packages,
        false,
        &command_preview,
    );

    if !is_blocked {
        store_plan(
            state,
            &plan_hash,
            "package_op",
            format!("{kind:?} ({source:?}): {}", effective_packages.join(", ")),
            PlanPayload::PackageOp {
                operation_id: operation_id.clone(),
                kind,
                source,
                packages: packages.clone(),
                affected_packages: effective_packages.clone(),
                remove_unused_deps: false,
                command_preview: command_preview.clone(),
            },
        )?;
    }

    Ok(PackageOperationPlan {
        plan_hash,
        operation_id,
        kind,
        source,
        packages,
        command_preview,
        requires_elevation,
        affected_packages: effective_packages,
        warnings,
        risk_level,
        is_blocked,
        block_reason,
        estimated_download_bytes: None,
        estimated_disk_delta_bytes,
    })
}

pub async fn execute_package_operation(
    state: &AppState,
    request: PackageOperationRequest,
    on_progress: Option<ProgressCallback>,
) -> NexusResult<PackageOperationResult> {
    let _op_guard = state.package_op_lock.lock().await;

    for pkg in &request.packages {
        validate_package_name(pkg)?;
        if matches!(
            request.kind,
            PackageOperationKind::Remove | PackageOperationKind::RemoveOrphans
        ) && is_essential_package(pkg)
        {
            record_audit_best_effort(
                state,
                "package_remove",
                pkg,
                true,
                "denied",
                "Essential package removal blocked",
            );
            return Err(NexusError::policy_blocked(
                format!("Cannot remove essential system package '{pkg}'"),
                "Essential OS packages are protected by NEXUS safety policy.",
            ));
        }
    }

    let (_cached, payload_opt) = verify_and_consume_plan(state, &request.plan_hash, "package_op")?;
    let (operation_id, affected_packages, planned_remove_unused_deps, planned_preview) =
        match payload_opt {
            Some(PlanPayload::PackageOp {
                operation_id,
                kind: planned_kind,
                source: planned_source,
                packages: planned_pkgs,
                affected_packages,
                remove_unused_deps,
                command_preview,
            }) => {
                if planned_kind != request.kind
                    || planned_source != request.source
                    || planned_pkgs != request.packages
                {
                    return Err(NexusError::validation(
                        "Package operation request does not match the verified plan",
                    ));
                }
                if request.remove_unused_deps != remove_unused_deps {
                    return Err(NexusError::validation(
                        "Package removal flags do not match the verified plan; generate a fresh preview",
                    ));
                }
                let expected_hash = compute_package_op_plan_hash(
                    planned_kind,
                    planned_source,
                    &planned_pkgs,
                    &affected_packages,
                    remove_unused_deps,
                    &command_preview,
                );
                crate::security::verify_plan_hash(&request.plan_hash, &expected_hash)?;
                (operation_id, affected_packages, remove_unused_deps, command_preview)
            }
            _ => {
                return Err(NexusError::validation(
                    "Package operation plan payload missing; generate a fresh preview before executing",
                ));
            }
        };

    // Double-check every affected package against essential guard.
    if matches!(
        request.kind,
        PackageOperationKind::Remove | PackageOperationKind::RemoveOrphans
    ) {
        for pkg in &affected_packages {
            if is_essential_package(pkg) {
                return Err(NexusError::policy_blocked(
                    format!("Essential package '{pkg}' blocked from removal"),
                    "Essential OS packages are protected.",
                ));
            }
        }
    }

    let mut spec = build_package_command_spec(
        request.kind,
        request.source,
        &affected_packages,
        planned_remove_unused_deps,
    )?;
    if spec.preview_argv() != planned_preview {
        return Err(NexusError::validation(
            "Resolved package command no longer matches the verified plan preview",
        ));
    }
    spec.timeout_secs = Some(600);

    emit_progress(
        on_progress.as_ref(),
        &operation_id,
        "starting",
        Some(0.0),
        format!("Executing: {}", spec.preview_argv().join(" ")),
        false,
        false,
        None,
        None,
    );

    let started = Instant::now();
    let op_id_clone = operation_id.clone();
    let progress_clone = on_progress.clone();
    let spec_clone = spec.clone();

    let output = tokio::task::spawn_blocking(move || {
        run_safe_command_streaming(&spec_clone, &op_id_clone, progress_clone.as_ref())
    })
    .await
    .map_err(|e| NexusError::internal(format!("Package runner task panicked: {e}")))??;

    let success = output.exit_code == Some(0);
    let duration_ms = started.elapsed().as_millis() as u64;

    if success {
        invalidate_software_caches();
    }

    let outcome = if success { "success" } else { "failed" };
    record_audit_best_effort(
        state,
        &format!("package_{:?}", request.kind).to_ascii_lowercase(),
        &affected_packages.join(","),
        spec.elevated,
        outcome,
        &summarize_output(&output.stderr, 512),
    );

    emit_progress(
        on_progress.as_ref(),
        &operation_id,
        if success { "completed" } else { "failed" },
        Some(100.0),
        if success {
            "Package operation completed successfully".to_string()
        } else {
            format!("Package operation exited with code {:?}", output.exit_code)
        },
        !success,
        true,
        Some(success),
        (!success).then(|| summarize_output(&output.stderr, 400)),
    );

    Ok(PackageOperationResult {
        operation_id,
        success,
        exit_code: output.exit_code,
        duration_ms,
        stdout_summary: summarize_output(&output.stdout, 4096),
        stderr_summary: summarize_output(&output.stderr, 2048),
        affected_packages,
    })
}

// ============================================================================
// Unit & Non-Destructive Live Host Smoke Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_PACMAN_DESC_APP: &str = r#"%NAME%
firefox

%VERSION%
133.0.3-1

%BASE%
firefox

%DESC%
Fast, Private & Safe Web Browser

%URL%
https://www.mozilla.org/firefox/

%ARCH%
x86_64

%INSTALLDATE%
1734000000

%PACKAGER%
Arch Linux <arch@archlinux.org>

%SIZE%
268435456

%LICENSE%
MPL-2.0

%DEPENDS%
gtk3>=3.24
libxt
nss
"#;

    const SAMPLE_PACMAN_DESC_ORPHAN: &str = r#"%NAME%
unused-lib

%VERSION%
1.2.3-1

%DESC%
Unused library dependency

%SIZE%
4194304

%REASON%
1

%DEPENDS%
glibc
"#;

    const SAMPLE_DPKG_STATUS: &str = r#"Package: systemd
Status: install ok installed
Priority: important
Section: admin
Installed-Size: 18432
Maintainer: Debian systemd Maintainers
Architecture: amd64
Version: 255.4-1ubuntu8
Depends: libc6 (>= 2.38), libsystemd-shared (= 255.4-1ubuntu8)
Description: system and service manager
 systemd is a system and service manager for Linux.

Package: vlc
Status: install ok installed
Priority: optional
Section: video
Installed-Size: 51200
Architecture: amd64
Version: 3.0.20-3build6
Depends: vlc-bin (= 3.0.20-3build6), libc6 (>= 2.34) | libc6.1
Description: multimedia player and streamer
 VLC is the VideoLAN project's media player.

Package: removed-pkg
Status: deinstall ok config-files
Version: 1.0
Description: Should be ignored
"#;

    #[test]
    fn parses_pacman_desc_and_computes_orphans_and_rdeps() {
        let app = parse_pacman_desc(SAMPLE_PACMAN_DESC_APP).expect("parse firefox");
        assert_eq!(app.name, "firefox");
        assert_eq!(app.reason, InstallReason::Explicit);
        assert_eq!(app.size_bytes, 268_435_456);
        assert_eq!(app.depends, vec!["gtk3", "libxt", "nss"]);

        let orphan = parse_pacman_desc(SAMPLE_PACMAN_DESC_ORPHAN).expect("parse orphan");
        assert_eq!(orphan.reason, InstallReason::Dependency);

        let dep_used = PacmanLocalPkg {
            name: "nss".into(),
            version: "3.100-1".into(),
            base: None,
            description: "NSS".into(),
            url: None,
            arch: Some("x86_64".into()),
            install_date: None,
            packager: None,
            size_bytes: 2_000_000,
            reason: InstallReason::Dependency,
            licenses: vec![],
            groups: vec![],
            depends: vec![],
            optdepends: vec![],
            provides: vec![],
        };

        let mut foreign = HashSet::new();
        foreign.insert("unused-lib".to_string());

        let pkgs = build_pacman_packages(vec![app, orphan, dep_used], &foreign);
        let nss = pkgs.iter().find(|p| p.name == "nss").unwrap();
        assert!(!nss.is_orphan, "nss is required by firefox");
        assert_eq!(nss.required_by, vec!["firefox"]);

        let unused = pkgs.iter().find(|p| p.name == "unused-lib").unwrap();
        assert!(unused.is_orphan, "unused-lib has reason=1 and 0 dependents");
        assert_eq!(unused.source, SoftwareSource::Aur);
    }

    #[test]
    fn parses_dpkg_status_fixture_accurately() {
        let pkgs = parse_dpkg_status(SAMPLE_DPKG_STATUS);
        assert_eq!(pkgs.len(), 2, "deinstalled package must be skipped");

        let systemd = pkgs.iter().find(|p| p.name == "systemd").unwrap();
        assert!(systemd.is_essential);
        assert_eq!(systemd.installed_size_bytes, 18_432 * 1024);
        assert_eq!(systemd.depends_on, vec!["libc6", "libsystemd-shared"]);

        let vlc = pkgs.iter().find(|p| p.name == "vlc").unwrap();
        assert!(!vlc.is_essential);
        assert_eq!(vlc.installed_size_bytes, 51_200 * 1024);
        assert_eq!(vlc.depends_on, vec!["vlc-bin", "libc6"]);
    }

    #[test]
    fn rejects_essential_package_removal_and_flag_injection() {
        let state = AppState::new();
        let plan = plan_package_operation(
            &state,
            PackageOperationKind::Remove,
            SoftwareSource::Pacman,
            vec!["systemd".into()],
        )
        .expect("plan builds blocked response");
        assert!(plan.is_blocked);
        assert_eq!(plan.risk_level, RiskLevel::Blocked);
        assert!(plan.block_reason.is_some());

        // Flag injection in package name rejected
        assert!(plan_package_operation(
            &state,
            PackageOperationKind::Install,
            SoftwareSource::Pacman,
            vec!["--overwrite=*".into()],
        )
        .is_err());

        // Flag injection in search query rejected
        assert!(validate_search_query("-rf").is_err());
        assert!(validate_search_query("firefox\nwhoami").is_err());
        assert!(validate_search_query("firefox").is_ok());
    }

    #[test]
    fn live_readonly_host_package_managers_and_db_smoke() {
        let managers = get_package_managers().expect("detect host managers");
        assert!(!managers.is_empty());
        let pacman = managers.iter().find(|m| m.kind == PackageManagerKind::Pacman);
        if let Some(p) = pacman {
            if p.available {
                assert!(p.installed_count.unwrap_or(0) > 100);
            }
        }

        let search = search_packages(PackageSearchQuery {
            query: "pacman".into(),
            sources: vec![],
            installed_only: true,
            updates_only: false,
            orphans_only: false,
            limit: Some(20),
            offset: Some(0),
        })
        .expect("installed search works");
        assert!(search.total_count >= 1);

        let avail: Vec<String> = managers
            .iter()
            .filter(|m| m.available)
            .map(|m| {
                format!(
                    "{:?}(pkgs={:?},cache={:?}B)",
                    m.kind, m.installed_count, m.cache_size_bytes
                )
            })
            .collect();
        eprintln!("[HOST SMOKE] Detected managers: {}", avail.join(", "));
    }

    #[test]
    fn parses_rpm_flatpak_search_and_updates_fixtures() {
        let rpm_out = "firefox\t133.0-1.fc41\tx86_64\t245000000\t1734000000\tMPLv2.0\tApplications/Internet\tMozilla Firefox Web browser\n";
        let rpm_pkgs = parse_rpm_qa_output(rpm_out, SoftwareSource::Dnf);
        assert_eq!(rpm_pkgs.len(), 1);
        assert_eq!(rpm_pkgs[0].name, "firefox");
        assert_eq!(rpm_pkgs[0].installed_size_bytes, 245_000_000);

        let fp_app_out = "com.brave.Browser\tBrave\t1.100.58\tstable\tsystem\t539,3\u{202f}MB\tflathub\torg.freedesktop.Platform/x86_64/25.08\tx86_64\n";
        let fp_apps = parse_flatpak_apps_output(fp_app_out);
        assert_eq!(fp_apps.len(), 1);
        assert_eq!(fp_apps[0].size_bytes, 539_300_000);

        let fp_rt_out = "\
org.freedesktop.Platform\tFreedesktop\t25.08\t25.08\tx86_64\tsystem\t670.9\u{00a0}MB\tflathub\torg.freedesktop.Platform/x86_64/25.08
org.gnome.Platform\tGNOME\t45\t45\tx86_64\tsystem\t900.0 MB\tflathub\torg.gnome.Platform/x86_64/45
";
        let fp_rts = parse_flatpak_runtimes_output(fp_rt_out);
        let unused = find_unused_flatpak_runtimes(&fp_apps, &fp_rts);
        assert_eq!(unused.len(), 1);
        assert_eq!(unused[0].app_id, "org.gnome.Platform");

        let upd = parse_pacman_updates_output("firefox 133.0-1 -> 134.0-1\nmesa 24.2-1 -> 24.3-1\n");
        assert_eq!(upd.len(), 2);
        assert_eq!(upd[0].new_version, "134.0-1");

        let search_out = "extra/ripgrep 14.1.1-1\n    A search tool that combines the usability of ag with the raw speed of grep\n";
        let searched = parse_pacman_search_output(search_out, &HashMap::new());
        assert_eq!(searched.len(), 1);
        assert_eq!(searched[0].name, "ripgrep");
        assert_eq!(searched[0].repository.as_deref(), Some("extra"));
    }
}
