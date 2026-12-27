//! Unified, deduplicated Software Library across `.desktop` entries, native packages
//! (Pacman/AUR/APT/DNF/Zypper), Flatpak, Snap, and AppImages.
//!
//! Performance design:
//! - Bulk-loads native package DB + desktop/binary file ownership maps ONCE (~25ms).
//! - Indexes Freedesktop icon directories ONCE into an O(1) lookup table (~10ms).
//! - Zero per-desktop-file subprocess invocations.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::{NexusError, NexusResult};
use crate::models::{
    AppStorageBreakdown, SoftwareApp, SoftwareAppDetail, SoftwareCategory,
    SoftwareInstallInstance, SoftwareLaunchResult, SoftwareLibrarySnapshot, SoftwareSource,
    StoragePathItem, StoragePathKind,
};
use crate::security::{is_protected_path, SafeCommandSpec};
use crate::software::packages::{
    list_flatpak_apps, list_flatpak_runtimes, list_snap_packages, load_native_package_index,
    FlatpakAppEntry, FlatpakRuntimeEntry, NativeFileIndex, SnapEntry,
};
use crate::software::{
    dir_size_bounded, find_binary, is_executable_file, now_epoch, now_ms, record_audit_best_effort,
    run_safe_command, runtime_cache, SNAPSHOT_TTL_MS,
};
use crate::state::AppState;

/// Internal cached metadata retained alongside `SoftwareLibrarySnapshot` for fast detail/launch lookups.
#[derive(Debug, Default, Clone)]
pub(crate) struct LibraryIndex {
    pub native_index: NativeFileIndex,
    pub flatpak_apps: HashMap<String, FlatpakAppEntry>,
    pub flatpak_runtimes: HashMap<String, FlatpakRuntimeEntry>,
    pub app_desktop_files: HashMap<String, Vec<String>>,
    pub app_execs: HashMap<(String, SoftwareSource), String>,
    pub app_user_paths: HashMap<String, Vec<StoragePathItem>>,
    pub app_shared_runtime: HashMap<String, u64>,
}

/// Parsed `[Desktop Entry]` metadata.
#[derive(Debug, Clone)]
pub struct ParsedDesktopEntry {
    pub path: PathBuf,
    pub desktop_id: String,
    pub name: String,
    pub generic_name: Option<String>,
    pub comment: Option<String>,
    pub exec: Option<String>,
    pub try_exec: Option<String>,
    pub icon: Option<String>,
    pub categories: Vec<String>,
    pub startup_wm_class: Option<String>,
    pub flatpak_id: Option<String>,
    pub snap_instance: Option<String>,
    pub appimage_version: Option<String>,
    pub working_dir: Option<String>,
    pub terminal: bool,
    pub no_display: bool,
    pub hidden: bool,
    pub is_user_override: bool,
}

/// Raw discovered app installation before deduplication.
#[derive(Debug, Clone)]
pub struct DiscoveredAppEntry {
    pub name: String,
    pub generic_name: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub developer: Option<String>,
    pub homepage: Option<String>,
    pub license: Option<String>,
    pub icon_name: Option<String>,
    pub icon_path: Option<String>,
    pub categories: Vec<SoftwareCategory>,
    pub desktop_id: Option<String>,
    pub exec_raw: Option<String>,
    pub is_essential: bool,
    pub is_system_component: bool,
    pub is_user_override: bool,
    pub shared_runtime_bytes: u64,
    pub instance: SoftwareInstallInstance,
}

// ============================================================================
// Pure Parsers & Helpers (unit-testable)
// ============================================================================

/// Parse a Freedesktop `.desktop` file's `[Desktop Entry]` group cleanly.
pub fn parse_desktop_entry(
    content: &str,
    path: &Path,
    is_user_override: bool,
) -> Option<ParsedDesktopEntry> {
    let mut in_main_group = false;
    let mut entry_type: Option<String> = None;
    let mut name: Option<String> = None;
    let mut generic_name: Option<String> = None;
    let mut comment: Option<String> = None;
    let mut exec: Option<String> = None;
    let mut try_exec: Option<String> = None;
    let mut icon: Option<String> = None;
    let mut categories: Vec<String> = Vec::new();
    let mut startup_wm_class: Option<String> = None;
    let mut flatpak_id: Option<String> = None;
    let mut snap_instance: Option<String> = None;
    let mut appimage_version: Option<String> = None;
    let mut working_dir: Option<String> = None;
    let mut terminal = false;
    let mut no_display = false;
    let mut hidden = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if line == "[Desktop Entry]" {
                in_main_group = true;
                continue;
            } else if in_main_group {
                // Reached `[Desktop Action ...]` or another section; stop parsing main group.
                break;
            }
            continue;
        }
        if !in_main_group {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "Type" => entry_type = Some(val.to_string()),
            "Name" => name = Some(val.to_string()),
            "GenericName" => generic_name = Some(val.to_string()),
            "Comment" => comment = Some(val.to_string()),
            "Exec" => exec = Some(val.to_string()),
            "TryExec" => try_exec = Some(val.to_string()),
            "Icon" => icon = Some(val.to_string()),
            "Categories" => {
                categories = val
                    .split(';')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            "StartupWMClass" => startup_wm_class = Some(val.to_string()),
            "X-Flatpak" => flatpak_id = Some(val.to_string()),
            "X-SnapInstanceName" => snap_instance = Some(val.to_string()),
            "X-AppImage-Version" => appimage_version = Some(val.to_string()),
            "Path" => working_dir = Some(val.to_string()),
            "Terminal" => terminal = val.eq_ignore_ascii_case("true"),
            "NoDisplay" => no_display = val.eq_ignore_ascii_case("true"),
            "Hidden" => hidden = val.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }

    if entry_type.as_deref() != Some("Application") {
        return None;
    }
    if no_display || hidden {
        return None;
    }
    let name = name.filter(|s| !s.is_empty())?;
    let desktop_id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string();

    Some(ParsedDesktopEntry {
        path: path.to_path_buf(),
        desktop_id,
        name,
        generic_name,
        comment,
        exec,
        try_exec,
        icon,
        categories,
        startup_wm_class,
        flatpak_id,
        snap_instance,
        appimage_version,
        working_dir,
        terminal,
        no_display,
        hidden,
        is_user_override,
    })
}

/// Parsed Freedesktop `Exec=` command: `(env_vars, program, args)`.
pub type ParsedExecCommand = (Vec<(String, String)>, String, Vec<String>);

/// Parse a Freedesktop `Exec=` line into `(env_vars, program, args)` stripping field codes
/// (`%f`, `%F`, `%u`, `%U`, `%d`, `%D`, `%n`, `%N`, `%i`, `%c`, `%k`, `%v`, `%m`) with ZERO shell.
pub fn parse_desktop_exec(exec_line: &str) -> Option<ParsedExecCommand> {
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;

    for ch in exec_line.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && !in_single {
            escaped = true;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            continue;
        }
        if ch.is_whitespace() && !in_double && !in_single {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            continue;
        }
        current.push(ch);
    }
    if !current.is_empty() {
        tokens.push(current);
    }

    // Strip Freedesktop field codes cleanly.
    let mut cleaned_tokens = Vec::with_capacity(tokens.len());
    for tok in tokens {
        if tok.len() == 2 && tok.starts_with('%') {
            let code = tok.as_bytes()[1] as char;
            if matches!(
                code,
                'f' | 'F' | 'u' | 'U' | 'd' | 'D' | 'n' | 'N' | 'i' | 'c' | 'k' | 'v' | 'm'
            ) {
                continue;
            }
        }
        let mut rebuilt = String::with_capacity(tok.len());
        let mut chars = tok.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '%' {
                if let Some(&next) = chars.peek() {
                    if next == '%' {
                        chars.next();
                        rebuilt.push('%');
                        continue;
                    }
                    if matches!(
                        next,
                        'f' | 'F' | 'u' | 'U' | 'd' | 'D' | 'n' | 'N' | 'i' | 'c' | 'k' | 'v' | 'm'
                    ) {
                        chars.next();
                        continue;
                    }
                }
            }
            rebuilt.push(c);
        }
        if !rebuilt.is_empty() {
            cleaned_tokens.push(rebuilt);
        }
    }

    if cleaned_tokens.is_empty() {
        return None;
    }

    // Peel off leading `env KEY=VAL ...` wrapper cleanly into env_vars.
    let mut idx = 0;
    let mut env_vars = Vec::new();
    if matches!(
        Path::new(&cleaned_tokens[0]).file_name().and_then(|s| s.to_str()),
        Some("env")
    ) {
        idx = 1;
        while idx < cleaned_tokens.len() {
            let tok = &cleaned_tokens[idx];
            if tok == "-u" && idx + 1 < cleaned_tokens.len() {
                idx += 2;
                continue;
            }
            if let Some((k, v)) = tok.split_once('=') {
                if !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    env_vars.push((k.to_string(), v.to_string()));
                    idx += 1;
                    continue;
                }
            }
            break;
        }
    }

    if idx >= cleaned_tokens.len() {
        return None;
    }

    let program = cleaned_tokens[idx].clone();
    let args = cleaned_tokens[idx + 1..].to_vec();
    Some((env_vars, program, args))
}

/// Parsed subset of a Steam `appmanifest_<APPID>.acf` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamAppManifest {
    pub size_on_disk: Option<u64>,
    pub install_dir: Option<String>,
}

/// Extract a numeric Steam AppID from a `.desktop` `Exec=` line containing
/// `steam://rungameid/<APPID>` or `steam://run/<APPID>`.
pub fn extract_steam_app_id(exec_line: &str) -> Option<String> {
    let (_, program, args) = parse_desktop_exec(exec_line)?;
    extract_steam_app_id_from_tokens(std::iter::once(program.as_str()).chain(args.iter().map(|s| s.as_str())))
}

fn extract_steam_app_id_from_tokens<'a>(tokens: impl IntoIterator<Item = &'a str>) -> Option<String> {
    const PREFIXES: [&str; 2] = ["steam://rungameid/", "steam://run/"];
    for token in tokens {
        let lower = token.to_ascii_lowercase();
        for prefix in PREFIXES {
            if let Some(pos) = lower.find(prefix) {
                // Only match when the URI starts the token (or follows an assignment like `uri=steam://...`).
                if pos > 0 && token.as_bytes()[pos - 1] != b'=' {
                    continue;
                }
                let rest = &token[pos + prefix.len()..];
                let digit_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
                if digit_len == 0 {
                    continue;
                }
                let tail = rest.as_bytes().get(digit_len).copied();
                if matches!(tail, None | Some(b'/') | Some(b'?') | Some(b'#')) {
                    return Some(rest[..digit_len].to_string());
                }
            }
        }
    }
    None
}

/// Parse Valve VDF/ACF quoted `"key" "value"` pairs on each line, ignoring `//` comments outside quotes.
fn parse_vdf_key_values(content: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for line in content.lines() {
        let mut chars = line.chars().peekable();
        let mut tokens: Vec<String> = Vec::new();

        while let Some(&ch) = chars.peek() {
            if ch.is_whitespace() {
                chars.next();
                continue;
            }
            if ch == '/' {
                chars.next();
                if chars.peek() == Some(&'/') {
                    break;
                }
                continue;
            }
            if ch == '"' {
                chars.next();
                let mut val = String::new();
                while let Some(c) = chars.next() {
                    if c == '\\' {
                        if let Some(next) = chars.next() {
                            val.push(next);
                        }
                        continue;
                    }
                    if c == '"' {
                        break;
                    }
                    val.push(c);
                }
                tokens.push(val);
                if tokens.len() == 2 {
                    break;
                }
                continue;
            }
            // Non-quoted brace/token; stop scanning this line if it doesn't start a quoted pair.
            break;
        }

        if tokens.len() == 2 {
            pairs.push((tokens[0].clone(), tokens[1].clone()));
        }
    }
    pairs
}

/// Parse Steam library root paths (`"path" "<dir>"`) from `libraryfolders.vdf`.
pub fn parse_steam_library_folders(vdf_content: &str) -> Vec<PathBuf> {
    let mut libs = Vec::new();
    for (key, value) in parse_vdf_key_values(vdf_content) {
        if key.eq_ignore_ascii_case("path") && !value.trim().is_empty() {
            libs.push(PathBuf::from(value.trim()));
        }
    }
    libs
}

/// Parse `"SizeOnDisk"` (case-insensitive) and `"installdir"` from a Steam `appmanifest_<APPID>.acf`.
pub fn parse_steam_app_manifest(acf_content: &str) -> SteamAppManifest {
    let mut size_on_disk = None;
    let mut install_dir = None;
    for (key, value) in parse_vdf_key_values(acf_content) {
        if key.eq_ignore_ascii_case("SizeOnDisk") {
            size_on_disk = value.trim().parse::<u64>().ok();
        } else if key.eq_ignore_ascii_case("installdir") {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                install_dir = Some(trimmed.to_string());
            }
        }
    }
    SteamAppManifest {
        size_on_disk,
        install_dir,
    }
}

/// Candidate Steam root directories under a user's home directory.
pub fn find_steam_roots(home: &Path) -> Vec<PathBuf> {
    [
        ".local/share/Steam",
        ".steam/steam",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    ]
    .into_iter()
    .map(|rel| home.join(rel))
    .filter(|p| p.is_dir())
    .collect()
}

/// Expand Steam roots into a deduplicated list of Steam library directories using `libraryfolders.vdf`.
pub fn collect_steam_library_paths(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut push_unique = |path: PathBuf| {
        if !path.is_dir() {
            return;
        }
        let key = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if seen.insert(key) {
            out.push(path);
        }
    };

    for root in roots {
        push_unique(root.clone());
        for rel in ["steamapps/libraryfolders.vdf", "config/libraryfolders.vdf"] {
            let vdf_path = root.join(rel);
            if let Ok(content) = fs::read_to_string(&vdf_path) {
                for lib in parse_steam_library_folders(&content) {
                    push_unique(lib);
                }
            }
        }
    }
    out
}

/// Resolve a Steam game's manifest and install path from already-discovered Steam library directories.
pub fn resolve_steam_app_manifest(
    libraries: &[PathBuf],
    app_id: &str,
) -> Option<(SteamAppManifest, PathBuf)> {
    if app_id.is_empty() || !app_id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let manifest_name = format!("appmanifest_{app_id}.acf");
    for lib in libraries {
        let steamapps = lib.join("steamapps");
        let manifest_path = steamapps.join(&manifest_name);
        let Ok(content) = fs::read_to_string(&manifest_path) else {
            continue;
        };
        let manifest = parse_steam_app_manifest(&content);
        let install_path = match manifest.install_dir {
            Some(ref dir) => steamapps.join("common").join(dir),
            None => steamapps,
        };
        return Some((manifest, install_path));
    }
    None
}

/// Resolve `(install_path, install_size_bytes)` for a Steam game; returns `(None, 0)` when manifest is missing.
pub fn resolve_steam_game_metadata(
    libraries: &[PathBuf],
    app_id: &str,
) -> (Option<String>, u64) {
    match resolve_steam_app_manifest(libraries, app_id) {
        Some((manifest, install_path)) => (
            Some(install_path.to_string_lossy().into_owned()),
            manifest.size_on_disk.unwrap_or(0),
        ),
        None => (None, 0),
    }
}

/// Map Freedesktop `Categories=` list to typed `SoftwareCategory` values.
pub fn map_desktop_categories(raw_cats: &[String]) -> Vec<SoftwareCategory> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for raw in raw_cats {
        let lower = raw.to_ascii_lowercase();
        let cat = match lower.as_str() {
            "development" | "ide" | "programming" | "debugger" | "revisioncontrol"
            | "webdevelopment" => Some(SoftwareCategory::Development),
            "network" | "webbrowser" | "filetransfer" | "p2p" | "remoteaccess" => {
                Some(SoftwareCategory::Internet)
            }
            "audiovideo" | "audio" | "video" | "music" | "player" | "recorder"
            | "audiovideoediting" => Some(SoftwareCategory::Media),
            "graphics" | "2dgraphics" | "3dgraphics" | "photography" | "rastergraphics"
            | "vectorgraphics" => Some(SoftwareCategory::Graphics),
            "office" | "wordprocessor" | "spreadsheet" | "presentation" | "publishing"
            | "calendar" | "viewer" => Some(SoftwareCategory::Office),
            "game" | "games" | "actiongame" | "adventuregame" | "arcadegame" | "emulator"
            | "simulation" | "strategygame" | "roleplaying" => Some(SoftwareCategory::Gaming),
            "system" | "settings" | "monitor" | "packagemanager" | "terminalemulator"
            | "hardwaresettings" | "filesystem" => Some(SoftwareCategory::System),
            "utility" | "accessories" | "archiving" | "calculator" | "texteditor"
            | "clock" | "compression" => Some(SoftwareCategory::Utilities),
            "science" | "education" | "math" | "engineering" | "physics" | "chemistry" => {
                Some(SoftwareCategory::Science)
            }
            "instantmessaging" | "chat" | "email" | "ircclient" | "telephony"
            | "videoconference" => Some(SoftwareCategory::Communication),
            "security" => Some(SoftwareCategory::Security),
            _ => None,
        };
        if let Some(c) = cat {
            if seen.insert(c) {
                out.push(c);
            }
        }
    }

    if out.is_empty() {
        out.push(SoftwareCategory::Other);
    }
    out
}

/// Build a canonical slug for deduplication (alphanumeric lowercase).
fn normalize_slug(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Extract a deterministic canonical application identity key from reverse-DNS IDs,
/// standard desktop stems, or display names.
fn extract_canonical_identity_key(entry: &DiscoveredAppEntry) -> String {
    // Generic reverse-DNS tail words that should pair with their vendor segment
    // (e.g. `com.brave.Browser` -> `brave`, `com.visualstudio.code` -> `code`).
    const GENERIC_TAILS: &[&str] = &[
        "browser", "app", "application", "desktop", "client", "gui", "editor", "player", "viewer",
        "linux", "stable", "beta", "nightly", "main", "launcher",
    ];

    if let Some(ref desktop_id) = entry.desktop_id {
        let lower = desktop_id.to_ascii_lowercase();
        let parts: Vec<&str> = lower.split('.').collect();
        if parts.len() >= 3 {
            let last = parts[parts.len() - 1];
            let prev = parts[parts.len() - 2];
            if GENERIC_TAILS.contains(&last) && prev.len() >= 2 {
                let slug = normalize_slug(prev);
                if !slug.is_empty() {
                    return slug;
                }
            }
            let slug = normalize_slug(last);
            if slug.len() >= 3 {
                return slug;
            }
        } else if !lower.is_empty() {
            // Strip common distro packaging suffixes (`brave-browser` -> `brave`, `firefox-esr` -> `firefox`)
            let stripped = lower
                .strip_suffix("-browser")
                .or_else(|| lower.strip_suffix("-desktop"))
                .or_else(|| lower.strip_suffix("-bin"))
                .unwrap_or(&lower);
            let slug = normalize_slug(stripped);
            if slug.len() >= 3 {
                return slug;
            }
        }
    }

    let name_slug = normalize_slug(&entry.name);
    if name_slug.len() >= 3 {
        return name_slug;
    }

    normalize_slug(&entry.instance.package_id)
}

fn source_priority(source: SoftwareSource) -> u8 {
    match source {
        SoftwareSource::Pacman
        | SoftwareSource::Apt
        | SoftwareSource::Dnf
        | SoftwareSource::Zypper => 0,
        SoftwareSource::Aur => 1,
        SoftwareSource::Flatpak => 2,
        SoftwareSource::Steam => 3,
        SoftwareSource::Snap => 4,
        SoftwareSource::Appimage => 5,
        SoftwareSource::Nix => 6,
        SoftwareSource::Desktop | SoftwareSource::LocalBinary | SoftwareSource::Custom => 7,
    }
}

/// Clean, deterministic deduplication preserving all rich display metadata (name, icon, description, developer, etc.).
///
/// Rules:
/// 1. User `.desktop` overrides (`~/.local/share/applications/X.desktop`) shadow `/usr/share/applications/X.desktop`
///    and merge cleanly onto the authoritative native package metadata.
/// 2. Multi-app packages (e.g., `libreoffice-fresh` shipping Writer, Calc, Impress) remain distinct apps because
///    they have different `desktop_id`s and different display names.
/// 3. Cross-source installations of the same application (e.g., Pacman `gimp` + Flatpak `org.gimp.GIMP`,
///    or Pacman `brave-browser` + Flatpak `com.brave.Browser`) merge deterministically into ONE `SoftwareApp`
///    with all sources/instances recorded.
///
/// Result tuple from [`build_deduplicated_apps`].
pub type DeduplicatedAppsResult = (
    Vec<SoftwareApp>,
    usize,
    usize,
    HashMap<String, Vec<String>>,
    HashMap<(String, SoftwareSource), String>,
    HashMap<String, u64>,
);

pub fn build_deduplicated_apps(entries: Vec<DiscoveredAppEntry>) -> DeduplicatedAppsResult {
    // Phase 1: Collapse user `.desktop` overrides shadowing the same desktop_id.
    let mut by_desktop_stem: HashMap<String, Vec<DiscoveredAppEntry>> = HashMap::new();
    let mut without_desktop_id: Vec<DiscoveredAppEntry> = Vec::new();

    for entry in entries {
        if let Some(ref did) = entry.desktop_id {
            by_desktop_stem
                .entry(did.to_ascii_lowercase())
                .or_default()
                .push(entry);
        } else {
            without_desktop_id.push(entry);
        }
    }

    let mut collapsed: Vec<DiscoveredAppEntry> = Vec::new();
    for (_stem, mut group) in by_desktop_stem {
        if group.len() == 1 {
            collapsed.push(group.pop().unwrap());
            continue;
        }
        let has_user_override = group.iter().any(|e| e.is_user_override);
        let has_system = group.iter().any(|e| !e.is_user_override);
        if has_user_override && has_system {
            let mut user_entry = group.iter().find(|e| e.is_user_override).cloned().unwrap();
            let sys_entry = group.iter().find(|e| !e.is_user_override).cloned().unwrap();
            if user_entry.instance.source == SoftwareSource::Desktop
                && sys_entry.instance.source != SoftwareSource::Desktop
            {
                user_entry.instance.source = sys_entry.instance.source;
                user_entry.instance.package_id = sys_entry.instance.package_id;
                user_entry.instance.version = sys_entry.instance.version;
                user_entry.instance.arch = sys_entry.instance.arch;
                user_entry.instance.install_size_bytes = sys_entry.instance.install_size_bytes;
                user_entry.instance.installed_at_epoch = sys_entry.instance.installed_at_epoch;
                user_entry.instance.origin_repo = sys_entry.instance.origin_repo;
                user_entry.developer = user_entry.developer.or(sys_entry.developer);
                user_entry.homepage = user_entry.homepage.or(sys_entry.homepage);
                user_entry.license = user_entry.license.or(sys_entry.license);
                user_entry.description = user_entry.description.or(sys_entry.description);
                user_entry.is_essential = sys_entry.is_essential;
            }
            let merged_src = user_entry.instance.source;
            collapsed.push(user_entry);
            for extra in group {
                if !extra.is_user_override && extra.instance.source != merged_src {
                    collapsed.push(extra);
                }
            }
        } else {
            collapsed.extend(group);
        }
    }
    collapsed.extend(without_desktop_id);

    // Sort deterministically BEFORE Phase 2 so canonical IDs never depend on HashMap iteration order!
    collapsed.sort_by(|a, b| {
        source_priority(a.instance.source)
            .cmp(&source_priority(b.instance.source))
            .then_with(|| a.desktop_id.cmp(&b.desktop_id))
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });

    // Phase 2: Group cross-source registrations representing the same app
    // (never merging distinct apps that merely share a parent multi-app package like `libreoffice-fresh`).
    let mut name_to_key: HashMap<String, String> = HashMap::new();
    let mut groups: HashMap<String, Vec<DiscoveredAppEntry>> = HashMap::new();

    for entry in collapsed {
        let base_key = extract_canonical_identity_key(&entry);
        let name_norm = normalize_slug(&entry.name);

        let group_key = if groups.contains_key(&base_key) {
            base_key.clone()
        } else if name_norm.len() >= 4 && name_to_key.contains_key(&name_norm) {
            name_to_key[&name_norm].clone()
        } else {
            base_key.clone()
        };

        if name_norm.len() >= 4 {
            name_to_key
                .entry(name_norm)
                .or_insert_with(|| group_key.clone());
        }

        groups.entry(group_key).or_default().push(entry);
    }

    let mut apps = Vec::with_capacity(groups.len());
    let mut total_instances = 0usize;
    let mut desktop_files_by_canonical: HashMap<String, Vec<String>> = HashMap::new();
    let mut exec_by_canonical_source: HashMap<(String, SoftwareSource), String> = HashMap::new();
    let mut shared_runtime_by_canonical: HashMap<String, u64> = HashMap::new();

    for (canonical_id, mut group) in groups {
        group.sort_by(|a, b| {
            source_priority(a.instance.source)
                .cmp(&source_priority(b.instance.source))
                .then_with(|| b.instance.install_size_bytes.cmp(&a.instance.install_size_bytes))
        });

        let mut seen_source_pkg: HashSet<(SoftwareSource, String)> = HashSet::new();
        let mut unique_entries = Vec::new();
        let mut all_desktop_paths = Vec::new();

        for item in group {
            if let Some(ref df) = item.instance.desktop_file_path {
                if !all_desktop_paths.contains(df) {
                    all_desktop_paths.push(df.clone());
                }
            }
            if let Some(ref ex) = item.exec_raw {
                exec_by_canonical_source
                    .entry((canonical_id.clone(), item.instance.source))
                    .or_insert_with(|| ex.clone());
            }
            let sp_key = (item.instance.source, item.instance.package_id.clone());
            if seen_source_pkg.insert(sp_key) {
                unique_entries.push(item);
            }
        }

        if unique_entries.is_empty() {
            continue;
        }

        let instance_count = unique_entries.len();
        total_instances += instance_count;

        let display_name = unique_entries[0].name.clone();
        let generic_name = unique_entries.iter().find_map(|e| e.generic_name.clone());
        let summary = unique_entries.iter().find_map(|e| e.summary.clone());
        let description = unique_entries.iter().find_map(|e| e.description.clone());
        let developer = unique_entries.iter().find_map(|e| e.developer.clone());
        let homepage = unique_entries.iter().find_map(|e| e.homepage.clone());
        let license = unique_entries.iter().find_map(|e| e.license.clone());
        let icon_name = unique_entries.iter().find_map(|e| e.icon_name.clone());
        let icon_path = unique_entries.iter().find_map(|e| e.icon_path.clone());

        let primary_source = unique_entries[0].instance.source;
        let version = unique_entries
            .iter()
            .find(|e| !e.instance.version.is_empty())
            .map(|e| e.instance.version.clone())
            .unwrap_or_else(|| "unknown".to_string());

        let mut sources = Vec::new();
        let mut categories = Vec::new();
        let mut cat_seen = HashSet::new();
        let mut install_size_bytes: u64 = 0;
        let mut user_data_bytes: u64 = 0;
        let mut cache_bytes: u64 = 0;
        let mut shared_runtime_bytes: u64 = 0;
        let mut is_essential = false;
        let mut is_system_component = false;

        let mut instances = Vec::with_capacity(unique_entries.len());
        for (idx, mut entry) in unique_entries.into_iter().enumerate() {
            if !sources.contains(&entry.instance.source) {
                sources.push(entry.instance.source);
            }
            for c in entry.categories {
                if cat_seen.insert(c) {
                    categories.push(c);
                }
            }
            install_size_bytes = install_size_bytes.saturating_add(entry.instance.install_size_bytes);
            if idx == 0 {
                user_data_bytes = entry.instance.user_data_bytes;
                cache_bytes = entry.instance.cache_bytes;
            }
            shared_runtime_bytes = shared_runtime_bytes.max(entry.shared_runtime_bytes);
            is_essential |= entry.is_essential;
            is_system_component |= entry.is_system_component;
            entry.instance.is_primary = idx == 0;
            instances.push(entry.instance);
        }

        if categories.is_empty() {
            categories.push(SoftwareCategory::Other);
        }

        let deduplication_reason = if instance_count > 1 {
            let src_names: Vec<String> = sources.iter().map(|s| format!("{s:?}")).collect();
            Some(format!(
                "Merged {instance_count} installations across {}",
                src_names.join(" + ")
            ))
        } else if all_desktop_paths.len() > 1 {
            Some(format!(
                "Consolidated {} desktop launchers for this application",
                all_desktop_paths.len()
            ))
        } else {
            None
        };

        let desktop_file_path = instances
            .iter()
            .find_map(|i| i.desktop_file_path.clone());
        let exec_command = exec_by_canonical_source
            .get(&(canonical_id.clone(), primary_source))
            .cloned();

        desktop_files_by_canonical.insert(canonical_id.clone(), all_desktop_paths);
        if shared_runtime_bytes > 0 {
            shared_runtime_by_canonical.insert(canonical_id.clone(), shared_runtime_bytes);
        }

        apps.push(SoftwareApp {
            canonical_id,
            name: display_name,
            generic_name,
            summary,
            description,
            developer,
            homepage,
            license,
            icon_name,
            icon_path,
            categories,
            primary_source,
            sources,
            instances,
            version,
            total_footprint_bytes: install_size_bytes
                .saturating_add(user_data_bytes)
                .saturating_add(cache_bytes),
            install_size_bytes,
            user_data_bytes,
            cache_bytes,
            desktop_file_path,
            exec_command,
            last_launched_epoch: None,
            launch_count: 0,
            is_essential,
            is_system_component,
            update_available: false,
            available_version: None,
            deduplication_reason,
        });
    }

    apps.sort_by_key(|a| a.name.to_ascii_lowercase());
    let duplicates_merged = total_instances.saturating_sub(apps.len());
    (
        apps,
        total_instances,
        duplicates_merged,
        desktop_files_by_canonical,
        exec_by_canonical_source,
        shared_runtime_by_canonical,
    )
}

// ============================================================================
// Icon Indexer & User Data Matcher
// ============================================================================

/// Build an O(1) icon-name -> absolute path map ONCE across standard Freedesktop icon themes.
fn build_icon_index() -> HashMap<String, String> {
    let mut index: HashMap<String, String> = HashMap::new();
    let mut search_dirs: Vec<PathBuf> = Vec::new();

    if let Some(home) = dirs::home_dir() {
        for sub in [
            ".local/share/icons/hicolor/scalable/apps",
            ".local/share/icons/hicolor/128x128/apps",
            ".local/share/icons/hicolor/64x64/apps",
            ".local/share/flatpak/exports/share/icons/hicolor/scalable/apps",
            ".local/share/flatpak/exports/share/icons/hicolor/128x128/apps",
        ] {
            search_dirs.push(home.join(sub));
        }
    }

    for sys_dir in [
        "/var/lib/flatpak/exports/share/icons/hicolor/scalable/apps",
        "/var/lib/flatpak/exports/share/icons/hicolor/128x128/apps",
        "/var/lib/flatpak/exports/share/icons/hicolor/64x64/apps",
        "/usr/share/icons/hicolor/scalable/apps",
        "/usr/share/icons/hicolor/256x256/apps",
        "/usr/share/icons/hicolor/128x128/apps",
        "/usr/share/icons/hicolor/64x64/apps",
        "/usr/share/icons/hicolor/48x48/apps",
        "/usr/share/icons/breeze/apps/48",
        "/usr/share/icons/Adwaita/scalable/apps",
        "/usr/share/pixmaps",
    ] {
        search_dirs.push(PathBuf::from(sys_dir));
    }

    for dir in search_dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            if !matches!(ext, "svg" | "png" | "xpm" | "webp" | "ico") {
                continue;
            }
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                index
                    .entry(stem.to_string())
                    .or_insert_with(|| path.to_string_lossy().into_owned());
            }
        }
    }

    index
}

fn resolve_icon(icon_name: Option<&str>, icon_index: &HashMap<String, String>) -> Option<String> {
    let raw = icon_name?.trim();
    if raw.is_empty() {
        return None;
    }
    let as_path = Path::new(raw);
    if as_path.is_absolute() && as_path.is_file() {
        return Some(raw.to_string());
    }
    if let Some(found) = icon_index.get(raw) {
        return Some(found.clone());
    }
    // Strip extension if desktop file wrote `foo.png`
    if let Some(stem) = Path::new(raw).file_stem().and_then(|s| s.to_str()) {
        if let Some(found) = icon_index.get(stem) {
            return Some(found.clone());
        }
    }
    None
}

/// Honestly discover user config/data/cache directories matching clean exact app slugs.
pub fn discover_app_user_paths(
    canonical_id: &str,
    package_ids: &[String],
    flatpak_ids: &[String],
) -> Vec<StoragePathItem> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let mut items = Vec::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();

    let mut slugs: Vec<String> = Vec::new();
    if canonical_id.len() >= 3 {
        slugs.push(canonical_id.to_string());
    }
    for pid in package_ids {
        let lower = pid.to_ascii_lowercase();
        if lower.len() >= 3 && !slugs.contains(&lower) {
            slugs.push(lower);
        }
    }

    let check_dir = |candidate: PathBuf,
                     kind: StoragePathKind,
                     safe_to_clean: bool,
                     desc: &str,
                     seen: &mut HashSet<PathBuf>,
                     out: &mut Vec<StoragePathItem>| {
        if !candidate.exists() || is_protected_path(&candidate) || !seen.insert(candidate.clone()) {
            return;
        }
        let (size_bytes, _) = dir_size_bounded(&candidate, 4, 8_000);
        let is_writable = fs::metadata(&candidate)
            .map(|m| !m.permissions().readonly())
            .unwrap_or(false);
        out.push(StoragePathItem {
            path: candidate.to_string_lossy().into_owned(),
            kind,
            size_bytes,
            exists: true,
            is_writable,
            is_safe_to_clean: safe_to_clean,
            description: desc.to_string(),
        });
    };

    // Flatpak sandboxed per-app directories (`~/.var/app/<app_id>/{config,data,cache}`)
    for fp_id in flatpak_ids {
        let base = home.join(".var/app").join(fp_id);
        if base.is_dir() {
            check_dir(
                base.join("config"),
                StoragePathKind::Config,
                false,
                "Flatpak application configuration (user-owned, opt-in only)",
                &mut seen_paths,
                &mut items,
            );
            check_dir(
                base.join("data"),
                StoragePathKind::Data,
                false,
                "Flatpak application user data (user-owned, opt-in only)",
                &mut seen_paths,
                &mut items,
            );
            check_dir(
                base.join("cache"),
                StoragePathKind::Cache,
                true,
                "Flatpak application cache (regenerated on launch)",
                &mut seen_paths,
                &mut items,
            );
        }
    }

    // Standard XDG user directories (`~/.config/<slug>`, `~/.local/share/<slug>`, `~/.cache/<slug>`)
    let config_root = dirs::config_dir().unwrap_or_else(|| home.join(".config"));
    let data_root = dirs::data_local_dir().unwrap_or_else(|| home.join(".local/share"));
    let cache_root = dirs::cache_dir().unwrap_or_else(|| home.join(".cache"));

    for slug in &slugs {
        // Avoid generic names that could match system directories.
        if matches!(
            slug.as_str(),
            "app" | "bin" | "lib" | "sys" | "etc" | "var" | "home" | "user" | "kde" | "gtk"
                | "xdg" | "dbus" | "systemd" | "pulse" | "pipewire" | "fontconfig" | "nexus"
        ) {
            continue;
        }
        check_dir(
            config_root.join(slug),
            StoragePathKind::Config,
            false,
            "User configuration directory (measured, bounded scan; opt-in only)",
            &mut seen_paths,
            &mut items,
        );
        check_dir(
            data_root.join(slug),
            StoragePathKind::Data,
            false,
            "User application data directory (measured, bounded scan; opt-in only)",
            &mut seen_paths,
            &mut items,
        );
        check_dir(
            cache_root.join(slug),
            StoragePathKind::Cache,
            true,
            "Application cache directory (measured, bounded scan)",
            &mut seen_paths,
            &mut items,
        );
    }

    items
}

// ============================================================================
// Live Multi-Source Scanner
// ============================================================================

fn scan_desktop_dirs(app_state: &AppState) -> (SoftwareLibrarySnapshot, LibraryIndex) {
    let native_index = load_native_package_index();
    let flatpak_apps_list = list_flatpak_apps();
    let flatpak_runtimes_list = list_flatpak_runtimes();
    let snap_list = list_snap_packages();
    let icon_index = build_icon_index();
    let steam_libraries = dirs::home_dir()
        .map(|home| collect_steam_library_paths(&find_steam_roots(&home)))
        .unwrap_or_default();

    let flatpak_map: HashMap<String, FlatpakAppEntry> = flatpak_apps_list
        .into_iter()
        .map(|a| (a.app_id.clone(), a))
        .collect();
    let runtime_map: HashMap<String, FlatpakRuntimeEntry> = flatpak_runtimes_list
        .into_iter()
        .map(|r| (r.ref_id.clone(), r))
        .collect();
    let snap_map: HashMap<String, SnapEntry> = snap_list
        .into_iter()
        .map(|s| (s.name.clone(), s))
        .collect();

    let mut desktop_search_dirs: Vec<(PathBuf, bool, Option<SoftwareSource>)> = Vec::new();
    if let Some(home) = dirs::home_dir() {
        desktop_search_dirs.push((home.join(".local/share/applications"), true, None));
        desktop_search_dirs.push((
            home.join(".local/share/flatpak/exports/share/applications"),
            false,
            Some(SoftwareSource::Flatpak),
        ));
    }
    desktop_search_dirs.push((PathBuf::from("/usr/share/applications"), false, None));
    desktop_search_dirs.push((PathBuf::from("/usr/local/share/applications"), false, None));
    desktop_search_dirs.push((
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        false,
        Some(SoftwareSource::Flatpak),
    ));
    desktop_search_dirs.push((
        PathBuf::from("/var/lib/snapd/desktop/applications"),
        false,
        Some(SoftwareSource::Snap),
    ));

    let mut discovered: Vec<DiscoveredAppEntry> = Vec::new();
    let mut seen_flatpak_ids: HashSet<String> = HashSet::new();
    let mut seen_appimage_paths: HashSet<PathBuf> = HashSet::new();

    for (dir, is_user_override, forced_source) in desktop_search_dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let Some(parsed) = parse_desktop_entry(&content, &path, is_user_override) else {
                continue;
            };

            let parsed_exec = parsed.exec.as_deref().and_then(parse_desktop_exec);
            let exec_prog = parsed_exec.as_ref().map(|(_, prog, _)| prog.clone());
            let exec_basename = exec_prog
                .as_deref()
                .and_then(|p| Path::new(p).file_name())
                .and_then(|s| s.to_str())
                .map(|s| s.to_string());
            let steam_app_id = parsed_exec.as_ref().and_then(|(_, prog, args)| {
                extract_steam_app_id_from_tokens(
                    std::iter::once(prog.as_str()).chain(args.iter().map(|s| s.as_str())),
                )
            });

            let abs_desktop_str = path.to_string_lossy().into_owned();
            let file_mtime = fs::metadata(&path).map(|m| m.mtime()).ok();

            // Determine authoritative source and package metadata.
            // Check Steam game URIs BEFORE Flatpak/native lookup so launchers like
            // `flatpak run com.valvesoftware.Steam steam://rungameid/730` or
            // `steam steam://rungameid/730` never inherit the wrapper package's source or size.
            let is_flatpak = steam_app_id.is_none()
                && (forced_source == Some(SoftwareSource::Flatpak)
                    || parsed.flatpak_id.is_some()
                    || exec_basename.as_deref() == Some("flatpak"));
            let is_snap = steam_app_id.is_none()
                && (forced_source == Some(SoftwareSource::Snap)
                    || parsed.snap_instance.is_some()
                    || exec_prog
                        .as_deref()
                        .map(|p| p.starts_with("/snap/"))
                        .unwrap_or(false));
            let is_appimage = steam_app_id.is_none()
                && exec_prog
                    .as_deref()
                    .map(|p| p.to_ascii_lowercase().ends_with(".appimage"))
                    .unwrap_or(false);

            let (
                source,
                package_id,
                version,
                arch,
                install_path,
                install_size_bytes,
                installed_at_epoch,
                origin_repo,
                description,
                developer,
                homepage,
                license,
                is_essential,
                shared_runtime_bytes,
            ) = if let Some(app_id) = steam_app_id {
                let (install_path, size_bytes) =
                    resolve_steam_game_metadata(&steam_libraries, &app_id);
                (
                    SoftwareSource::Steam,
                    app_id,
                    String::new(),
                    None,
                    install_path,
                    size_bytes,
                    file_mtime,
                    Some("steam".into()),
                    parsed.comment.clone(),
                    None,
                    None,
                    None,
                    false,
                    0,
                )
            } else if is_flatpak {
                let fp_id = parsed
                    .flatpak_id
                    .clone()
                    .unwrap_or_else(|| parsed.desktop_id.clone());
                seen_flatpak_ids.insert(fp_id.clone());
                if let Some(fp) = flatpak_map.get(&fp_id) {
                    let rt_size = fp
                        .runtime
                        .as_deref()
                        .and_then(|r| runtime_map.get(r))
                        .map(|r| r.size_bytes)
                        .unwrap_or(0);
                    let install_dir = if fp.installation == "user" {
                        dirs::data_local_dir()
                            .map(|d| d.join("flatpak/app").join(&fp.app_id))
                    } else {
                        Some(PathBuf::from("/var/lib/flatpak/app").join(&fp.app_id))
                    };
                    (
                        SoftwareSource::Flatpak,
                        fp.app_id.clone(),
                        fp.version.clone(),
                        fp.arch.clone(),
                        install_dir.map(|p| p.to_string_lossy().into_owned()),
                        fp.size_bytes,
                        file_mtime,
                        Some(fp.origin.clone()),
                        parsed.comment.clone(),
                        None,
                        None,
                        None,
                        false,
                        rt_size,
                    )
                } else {
                    (
                        SoftwareSource::Flatpak,
                        fp_id,
                        String::new(),
                        None,
                        None,
                        0,
                        file_mtime,
                        Some("flatpak".into()),
                        parsed.comment.clone(),
                        None,
                        None,
                        None,
                        false,
                        0,
                    )
                }
            } else if is_snap {
                let snap_name = parsed
                    .snap_instance
                    .clone()
                    .unwrap_or_else(|| {
                        parsed
                            .desktop_id
                            .split('_')
                            .next()
                            .unwrap_or(&parsed.desktop_id)
                            .to_string()
                    });
                if let Some(sn) = snap_map.get(&snap_name) {
                    (
                        SoftwareSource::Snap,
                        sn.name.clone(),
                        sn.version.clone(),
                        None,
                        Some(format!("/snap/{}", sn.name)),
                        0,
                        file_mtime,
                        Some(sn.tracking.clone()),
                        parsed.comment.clone(),
                        Some(sn.publisher.clone()),
                        None,
                        None,
                        false,
                        0,
                    )
                } else {
                    (
                        SoftwareSource::Snap,
                        snap_name,
                        String::new(),
                        None,
                        None,
                        0,
                        file_mtime,
                        Some("snap".into()),
                        parsed.comment.clone(),
                        None,
                        None,
                        None,
                        false,
                        0,
                    )
                }
            } else if is_appimage {
                let prog_path = exec_prog.clone().unwrap_or_default();
                let pb = PathBuf::from(&prog_path);
                let size = fs::metadata(&pb).map(|m| m.len()).unwrap_or(0);
                let mtime = fs::metadata(&pb).map(|m| m.mtime()).ok().or(file_mtime);
                if let Ok(canon) = fs::canonicalize(&pb) {
                    seen_appimage_paths.insert(canon);
                }
                (
                    SoftwareSource::Appimage,
                    prog_path.clone(),
                    parsed.appimage_version.clone().unwrap_or_default(),
                    None,
                    Some(prog_path),
                    size,
                    mtime,
                    Some("appimage".into()),
                    parsed.comment.clone(),
                    None,
                    None,
                    None,
                    false,
                    0,
                )
            } else {
                // Lookup owning native package in O(1) using bulk desktop/binary indices!
                let pkg_name_opt = native_index
                    .desktop_to_pkg
                    .get(&abs_desktop_str)
                    .cloned()
                    .or_else(|| {
                        exec_prog
                            .as_deref()
                            .and_then(|p| native_index.bin_to_pkg.get(p).cloned())
                    })
                    .or_else(|| {
                        exec_basename
                            .as_deref()
                            .and_then(|b| native_index.bin_to_pkg.get(b).cloned())
                    })
                    .or_else(|| {
                        parsed
                            .try_exec
                            .as_deref()
                            .and_then(|t| {
                                native_index.bin_to_pkg.get(t).cloned().or_else(|| {
                                    Path::new(t)
                                        .file_name()
                                        .and_then(|s| s.to_str())
                                        .and_then(|b| native_index.bin_to_pkg.get(b).cloned())
                                })
                            })
                    });

                if let Some(pkg_name) = pkg_name_opt {
                    if let Some(pkg) = native_index.packages.get(&pkg_name) {
                        let binary_loc = exec_prog
                            .as_deref()
                            .and_then(resolve_desktop_executable)
                            .map(|p| p.to_string_lossy().into_owned())
                            .or_else(|| exec_prog.clone());
                        (
                            pkg.source,
                            pkg.name.clone(),
                            pkg.version.clone(),
                            pkg.architecture.clone(),
                            binary_loc,
                            pkg.installed_size_bytes,
                            pkg.install_date_epoch.or(file_mtime),
                            pkg.repository.clone(),
                            Some(pkg.description.clone()).filter(|s| !s.is_empty()),
                            native_index.pkg_packagers.get(&pkg.name).cloned(),
                            native_index.pkg_urls.get(&pkg.name).cloned(),
                            pkg.licenses.first().cloned(),
                            pkg.is_essential,
                            0,
                        )
                    } else {
                        (
                            native_index
                                .primary_native_source
                                .unwrap_or(SoftwareSource::Desktop),
                            pkg_name,
                            String::new(),
                            None,
                            exec_prog.clone(),
                            0,
                            file_mtime,
                            None,
                            parsed.comment.clone(),
                            None,
                            None,
                            None,
                            false,
                            0,
                        )
                    }
                } else {
                    // Manual `.desktop` application
                    (
                        SoftwareSource::Desktop,
                        parsed.desktop_id.clone(),
                        String::new(),
                        None,
                        exec_prog.clone(),
                        0,
                        file_mtime,
                        Some("manual".into()),
                        parsed.comment.clone(),
                        None,
                        None,
                        None,
                        false,
                        0,
                    )
                }
            };

            let categories = map_desktop_categories(&parsed.categories);
            let is_system_component = categories.contains(&SoftwareCategory::System) || is_essential;
            let icon_path = resolve_icon(parsed.icon.as_deref(), &icon_index);
            let can_launch = parsed.exec.is_some();
            let can_uninstall = !is_essential
                && match source {
                    SoftwareSource::Desktop => is_user_override,
                    SoftwareSource::Steam => false,
                    _ => true,
                };

            discovered.push(DiscoveredAppEntry {
                name: parsed.name,
                generic_name: parsed.generic_name,
                summary: parsed.comment,
                description,
                developer,
                homepage,
                license,
                icon_name: parsed.icon,
                icon_path,
                categories,
                desktop_id: Some(parsed.desktop_id),
                exec_raw: parsed.exec,
                is_essential,
                is_system_component,
                is_user_override,
                shared_runtime_bytes,
                instance: SoftwareInstallInstance {
                    source,
                    package_id,
                    version,
                    arch,
                    install_path,
                    desktop_file_path: Some(abs_desktop_str),
                    binary_path: exec_prog,
                    install_size_bytes,
                    user_data_bytes: 0,
                    cache_bytes: 0,
                    installed_at_epoch,
                    origin_repo,
                    is_primary: true,
                    can_launch,
                    can_uninstall,
                },
            });
        }
    }

    // Add any Flatpak apps that didn't have an exported `.desktop` file.
    for (app_id, fp) in &flatpak_map {
        if seen_flatpak_ids.contains(app_id) {
            continue;
        }
        let rt_size = fp
            .runtime
            .as_deref()
            .and_then(|r| runtime_map.get(r))
            .map(|r| r.size_bytes)
            .unwrap_or(0);
        discovered.push(DiscoveredAppEntry {
            name: if fp.name.is_empty() {
                fp.app_id.clone()
            } else {
                fp.name.clone()
            },
            generic_name: None,
            summary: Some(format!("Flatpak application ({})", fp.origin)),
            description: None,
            developer: None,
            homepage: None,
            license: None,
            icon_name: Some(fp.app_id.clone()),
            icon_path: resolve_icon(Some(&fp.app_id), &icon_index),
            categories: vec![SoftwareCategory::Other],
            desktop_id: Some(fp.app_id.clone()),
            exec_raw: Some(format!("flatpak run {}", fp.app_id)),
            is_essential: false,
            is_system_component: false,
            is_user_override: false,
            shared_runtime_bytes: rt_size,
            instance: SoftwareInstallInstance {
                source: SoftwareSource::Flatpak,
                package_id: fp.app_id.clone(),
                version: fp.version.clone(),
                arch: fp.arch.clone(),
                install_path: Some(format!("/var/lib/flatpak/app/{}", fp.app_id)),
                desktop_file_path: None,
                binary_path: find_binary("flatpak").map(|p| p.to_string_lossy().into_owned()),
                install_size_bytes: fp.size_bytes,
                user_data_bytes: 0,
                cache_bytes: 0,
                installed_at_epoch: None,
                origin_repo: Some(fp.origin.clone()),
                is_primary: true,
                can_launch: true,
                can_uninstall: true,
            },
        });
    }

    // Scan standalone AppImages in ~/Applications, ~/.local/bin, and configured dirs (depth 1).
    let mut appimage_dirs: Vec<PathBuf> = Vec::new();
    if let Some(home) = dirs::home_dir() {
        appimage_dirs.push(home.join("Applications"));
        appimage_dirs.push(home.join(".local/bin"));
    }
    for dir_str in &app_state.current_settings().security.installer_scan_dirs {
        let p = PathBuf::from(dir_str);
        if p.is_dir() && !appimage_dirs.contains(&p) {
            appimage_dirs.push(p);
        }
    }

    for dir in appimage_dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !fname.to_ascii_lowercase().ends_with(".appimage") {
                continue;
            }
            if let Ok(canon) = fs::canonicalize(&path) {
                if !seen_appimage_paths.insert(canon) {
                    continue;
                }
            }
            let meta = fs::metadata(&path).ok();
            let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let mtime = meta.as_ref().map(|m| m.mtime());
            let executable = is_executable_file(&path);
            let (app_name, ver) = crate::software::installers::parse_appimage_filename(fname);
            let full_path = path.to_string_lossy().into_owned();
            discovered.push(DiscoveredAppEntry {
                name: app_name.clone(),
                generic_name: Some("AppImage Application".into()),
                summary: Some(format!("Portable AppImage in {}", dir.display())),
                description: None,
                developer: None,
                homepage: None,
                license: None,
                icon_name: None,
                icon_path: None,
                categories: vec![SoftwareCategory::Utilities],
                desktop_id: None,
                exec_raw: Some(full_path.clone()),
                is_essential: false,
                is_system_component: false,
                is_user_override: true,
                shared_runtime_bytes: 0,
                instance: SoftwareInstallInstance {
                    source: SoftwareSource::Appimage,
                    package_id: full_path.clone(),
                    version: ver.unwrap_or_default(),
                    arch: None,
                    install_path: Some(full_path.clone()),
                    desktop_file_path: None,
                    binary_path: Some(full_path),
                    install_size_bytes: size,
                    user_data_bytes: 0,
                    cache_bytes: 0,
                    installed_at_epoch: mtime,
                    origin_repo: Some("appimage".into()),
                    is_primary: true,
                    can_launch: executable,
                    can_uninstall: true,
                },
            });
        }
    }

    let (
        mut apps,
        total_instances,
        duplicates_merged,
        app_desktop_files,
        app_execs,
        app_shared_runtime,
    ) = build_deduplicated_apps(discovered);

    // Enrich apps with honest user config/data/cache footprint, cached updates, and SQLite launch stats.
    let mut app_user_paths: HashMap<String, Vec<StoragePathItem>> = HashMap::new();
    let cached_updates: HashMap<(SoftwareSource, String), String> = runtime_cache()
        .read()
        .ok()
        .and_then(|c| {
            c.updates.as_ref().map(|(_, s)| {
                s.items
                    .iter()
                    .map(|u| ((u.source, u.name.clone()), u.new_version.clone()))
                    .collect()
            })
        })
        .unwrap_or_default();

    let usage_stats = load_usage_stats_best_effort(app_state);

    let mut by_source_counts: HashMap<String, usize> = HashMap::new();
    let mut total_footprint_bytes: u64 = 0;

    for app in &mut apps {
        let pkg_ids: Vec<String> = app
            .instances
            .iter()
            .filter(|i| !matches!(i.source, SoftwareSource::Appimage | SoftwareSource::Steam))
            .map(|i| i.package_id.clone())
            .collect();
        let fp_ids: Vec<String> = app
            .instances
            .iter()
            .filter(|i| i.source == SoftwareSource::Flatpak)
            .map(|i| i.package_id.clone())
            .collect();

        let paths = discover_app_user_paths(&app.canonical_id, &pkg_ids, &fp_ids);
        let user_data: u64 = paths
            .iter()
            .filter(|p| matches!(p.kind, StoragePathKind::Config | StoragePathKind::Data))
            .map(|p| p.size_bytes)
            .sum();
        let cache: u64 = paths
            .iter()
            .filter(|p| matches!(p.kind, StoragePathKind::Cache | StoragePathKind::Log))
            .map(|p| p.size_bytes)
            .sum();

        app.user_data_bytes = user_data;
        app.cache_bytes = cache;
        if let Some(first) = app.instances.first_mut() {
            first.user_data_bytes = user_data;
            first.cache_bytes = cache;
        }
        app.total_footprint_bytes = app
            .install_size_bytes
            .saturating_add(user_data)
            .saturating_add(cache);
        total_footprint_bytes = total_footprint_bytes.saturating_add(app.total_footprint_bytes);
        app_user_paths.insert(app.canonical_id.clone(), paths);

        // Update availability
        for inst in &app.instances {
            if let Some(new_ver) = cached_updates.get(&(inst.source, inst.package_id.clone())) {
                app.update_available = true;
                app.available_version = Some(new_ver.clone());
                break;
            }
        }

        // Launch counts from SQLite
        if let Some((count, last_epoch)) = usage_stats.get(&app.canonical_id) {
            app.launch_count = *count;
            app.last_launched_epoch = *last_epoch;
        }

        for src in &app.sources {
            let key = serde_json::to_value(src)
                .ok()
                .and_then(|v| v.as_str().map(|s| s.to_string()))
                .unwrap_or_else(|| format!("{src:?}").to_ascii_lowercase());
            *by_source_counts.entry(key).or_insert(0) += 1;
        }
    }

    let snapshot = SoftwareLibrarySnapshot {
        generated_at_ms: now_ms(),
        total_apps: apps.len(),
        total_instances,
        duplicates_merged,
        total_footprint_bytes,
        by_source_counts,
        apps,
    };

    let index = LibraryIndex {
        native_index,
        flatpak_apps: flatpak_map,
        flatpak_runtimes: runtime_map,
        app_desktop_files,
        app_execs,
        app_user_paths,
        app_shared_runtime,
    };

    (snapshot, index)
}

fn load_usage_stats_best_effort(state: &AppState) -> HashMap<String, (u64, Option<i64>)> {
    let mut map = HashMap::new();
    let Ok(guard) = state.db.lock() else { return map };
    let Some(conn) = guard.as_ref() else { return map };
    let Ok(mut stmt) = conn.prepare(
        "SELECT canonical_id, launch_count, last_launched_epoch FROM software_usage",
    ) else {
        return map;
    };
    let Ok(rows) = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?.max(0) as u64,
            row.get::<_, Option<i64>>(2)?,
        ))
    }) else {
        return map;
    };
    for r in rows.flatten() {
        map.insert(r.0, (r.1, r.2));
    }
    map
}

fn record_launch_usage_best_effort(state: &AppState, canonical_id: &str) {
    let Ok(guard) = state.db.lock() else { return };
    let Some(conn) = guard.as_ref() else { return };
    let _ = conn.execute(
        "INSERT INTO software_usage (canonical_id, launch_count, last_launched_epoch)
         VALUES (?1, 1, ?2)
         ON CONFLICT(canonical_id) DO UPDATE SET
           launch_count = launch_count + 1,
           last_launched_epoch = excluded.last_launched_epoch",
        rusqlite::params![canonical_id, now_epoch()],
    );
}

// ============================================================================
// Commands 1, 2, 3: get_software_library, get_software_detail, launch_software
// ============================================================================

pub fn get_software_library(
    state: &AppState,
    force_refresh: Option<bool>,
) -> NexusResult<SoftwareLibrarySnapshot> {
    let force = force_refresh.unwrap_or(false);
    if !force {
        if let Ok(cache) = runtime_cache().read() {
            if let Some((ts, ref snap, _)) = cache.library {
                if now_ms() - ts <= SNAPSHOT_TTL_MS {
                    return Ok(snap.clone());
                }
            }
        }
    }

    let (snapshot, index) = scan_desktop_dirs(state);
    if let Ok(mut cache) = runtime_cache().write() {
        cache.library = Some((snapshot.generated_at_ms, snapshot.clone(), index));
    }
    Ok(snapshot)
}

pub(crate) fn ensure_library_cached(
    state: &AppState,
) -> NexusResult<(SoftwareLibrarySnapshot, LibraryIndex)> {
    if let Ok(cache) = runtime_cache().read() {
        if let Some((ts, ref snap, ref idx)) = cache.library {
            if now_ms() - ts <= SNAPSHOT_TTL_MS * 5 {
                return Ok((snap.clone(), idx.clone()));
            }
        }
    }
    let (snapshot, index) = scan_desktop_dirs(state);
    if let Ok(mut cache) = runtime_cache().write() {
        cache.library = Some((snapshot.generated_at_ms, snapshot.clone(), index.clone()));
    }
    Ok((snapshot, index))
}

pub fn get_software_detail(
    state: &AppState,
    canonical_id: &str,
) -> NexusResult<SoftwareAppDetail> {
    if canonical_id.trim().is_empty() {
        return Err(NexusError::validation("canonicalId must not be empty"));
    }

    let (snapshot, index) = ensure_library_cached(state)?;
    let app = snapshot
        .apps
        .into_iter()
        .find(|a| a.canonical_id == canonical_id)
        .ok_or_else(|| {
            NexusError::not_found(format!("Application '{canonical_id}' not found in library"))
        })?;

    let mut related_packages = Vec::new();
    let mut reverse_dependencies = Vec::new();
    let mut permissions = Vec::new();
    let mut paths: Vec<StoragePathItem> = Vec::new();

    for inst in &app.instances {
        if let Some(ref ip) = inst.install_path {
            paths.push(StoragePathItem {
                path: ip.clone(),
                kind: StoragePathKind::Install,
                size_bytes: inst.install_size_bytes,
                exists: Path::new(ip).exists(),
                is_writable: false,
                is_safe_to_clean: false,
                description: format!(
                    "{:?} package installation ({})",
                    inst.source, inst.package_id
                ),
            });
        }

        if let Some(pkg) = index.native_index.packages.get(&inst.package_id) {
            for dep in &pkg.depends_on {
                if !related_packages.contains(dep) {
                    related_packages.push(dep.clone());
                }
            }
            for rdep in &pkg.required_by {
                if !reverse_dependencies.contains(rdep) {
                    reverse_dependencies.push(rdep.clone());
                }
            }
        }

        if inst.source == SoftwareSource::Flatpak {
            if let Some(fp) = index.flatpak_apps.get(&inst.package_id) {
                if let Some(ref rt) = fp.runtime {
                    related_packages.push(rt.clone());
                    if let Some(rt_entry) = index.flatpak_runtimes.get(rt) {
                        paths.push(StoragePathItem {
                            path: format!("/var/lib/flatpak/runtime/{}", rt_entry.ref_id),
                            kind: StoragePathKind::Runtime,
                            size_bytes: rt_entry.size_bytes,
                            exists: true,
                            is_writable: false,
                            is_safe_to_clean: false,
                            description: format!(
                                "Shared Flatpak runtime '{}' (shared across apps, not counted per-app)",
                                rt_entry.name
                            ),
                        });
                    }
                }
            }
            // Fetch sandbox permissions cleanly via `flatpak info --show-permissions`.
            if let Ok(spec) = SafeCommandSpec::new(
                "flatpak",
                vec![
                    "info".into(),
                    "--show-permissions".into(),
                    "--".into(),
                    inst.package_id.clone(),
                ],
                false,
            ) {
                if let Ok(out) = run_safe_command(&spec) {
                    for line in out.stdout.lines() {
                        let trimmed = line.trim();
                        if !trimmed.is_empty() && !trimmed.starts_with('[') {
                            permissions.push(trimmed.to_string());
                        }
                    }
                }
            }
        }
    }

    let user_paths = index
        .app_user_paths
        .get(canonical_id)
        .cloned()
        .unwrap_or_default();
    let config_bytes: u64 = user_paths
        .iter()
        .filter(|p| p.kind == StoragePathKind::Config)
        .map(|p| p.size_bytes)
        .sum();
    let data_bytes: u64 = user_paths
        .iter()
        .filter(|p| p.kind == StoragePathKind::Data)
        .map(|p| p.size_bytes)
        .sum();
    let cache_bytes: u64 = user_paths
        .iter()
        .filter(|p| p.kind == StoragePathKind::Cache)
        .map(|p| p.size_bytes)
        .sum();
    let log_bytes: u64 = user_paths
        .iter()
        .filter(|p| p.kind == StoragePathKind::Log)
        .map(|p| p.size_bytes)
        .sum();
    paths.extend(user_paths);

    let shared_runtime_bytes = index
        .app_shared_runtime
        .get(canonical_id)
        .copied()
        .unwrap_or(0);

    let desktop_entries = index
        .app_desktop_files
        .get(canonical_id)
        .cloned()
        .unwrap_or_default();

    if permissions.is_empty() {
        permissions.push("Standard user-session desktop permissions (unsandboxed)".to_string());
    }

    let storage_breakdown = AppStorageBreakdown {
        canonical_id: canonical_id.to_string(),
        install_bytes: app.install_size_bytes,
        config_bytes,
        data_bytes,
        cache_bytes,
        log_bytes,
        shared_runtime_bytes,
        paths,
    };

    Ok(SoftwareAppDetail {
        app,
        storage_breakdown,
        related_packages,
        reverse_dependencies,
        desktop_entries,
        permissions,
    })
}

fn resolve_desktop_executable(name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('\0') {
        return None;
    }
    let path_obj = Path::new(name);
    if path_obj.is_absolute() {
        return is_executable_file(path_obj).then(|| path_obj.to_path_buf());
    }
    for dir in crate::security::TRUSTED_BIN_DIRS {
        let candidate = Path::new(dir).join(name);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let candidate = dir.join(name);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn launch_software(
    state: &AppState,
    canonical_id: &str,
    source: Option<SoftwareSource>,
) -> NexusResult<SoftwareLaunchResult> {
    if canonical_id.trim().is_empty() {
        return Err(NexusError::validation("canonicalId must not be empty"));
    }

    let (snapshot, index) = ensure_library_cached(state)?;
    let app = snapshot
        .apps
        .iter()
        .find(|a| a.canonical_id == canonical_id)
        .ok_or_else(|| {
            NexusError::not_found(format!("Application '{canonical_id}' not found"))
        })?;

    let instance = match source {
        Some(wanted) => app
            .instances
            .iter()
            .find(|i| i.source == wanted)
            .ok_or_else(|| {
                NexusError::not_found(format!(
                    "Application '{canonical_id}' has no installation from source '{wanted:?}'"
                ))
            })?,
        None => app
            .instances
            .iter()
            .find(|i| i.is_primary)
            .or_else(|| app.instances.first())
            .ok_or_else(|| NexusError::not_found("Application has no launchable instance"))?,
    };

    let launched_source = instance.source;

    // Resolve clean `(env_vars, program, args)` with ZERO shell interpolation!
    let (env_vars, program, args) = if let Some(exec_raw) = index
        .app_execs
        .get(&(canonical_id.to_string(), launched_source))
    {
        parse_desktop_exec(exec_raw).ok_or_else(|| {
            NexusError::parse("Failed to parse desktop Exec entry", Some(exec_raw.clone()))
        })?
    } else if launched_source == SoftwareSource::Flatpak {
        let flatpak_bin = find_binary("flatpak")
            .ok_or_else(|| NexusError::not_found("Flatpak binary not found"))?;
        (
            Vec::new(),
            flatpak_bin.to_string_lossy().into_owned(),
            vec!["run".into(), instance.package_id.clone()],
        )
    } else if let Some(ref bin) = instance.binary_path {
        (Vec::new(), bin.clone(), Vec::new())
    } else {
        return Err(NexusError::validation(format!(
            "No launch command found for '{}'",
            app.name
        )));
    };

    if program.contains('\0') || args.iter().any(|a| a.contains('\0')) {
        return Err(NexusError::validation(
            "Launch command contains invalid null bytes",
        ));
    }

    // Refuse shell wrappers explicitly (`sh -c`, `bash -c`).
    let prog_basename = Path::new(&program)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&program);
    if matches!(prog_basename, "sh" | "bash" | "zsh" | "dash")
        && args.iter().any(|a| a == "-c")
    {
        return Err(NexusError::policy_blocked(
            "Refusing to launch desktop entry invoking an inline shell command",
            program,
        ));
    }

    if launched_source == SoftwareSource::Appimage {
        let p = Path::new(&program);
        if !is_executable_file(p) {
            return Err(NexusError::permission_denied(format!(
                "AppImage '{}' is not marked executable",
                p.display()
            )));
        }
    }

    let resolved_exe = resolve_desktop_executable(&program).unwrap_or_else(|| PathBuf::from(&program));
    let mut cmd = Command::new(&resolved_exe);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (k, v) in env_vars {
        let is_dangerous = crate::security::DANGEROUS_ENV_VARS
            .iter()
            .any(|bad| bad.eq_ignore_ascii_case(&k));
        if !is_dangerous {
            cmd.env(k, v);
        }
    }

    let child = cmd.spawn().map_err(|err| {
        NexusError::command_failed(
            format!("Failed to launch '{}': {}", app.name, err),
            Some(resolved_exe.display().to_string()),
        )
    })?;

    let mut command_used = Vec::with_capacity(args.len() + 1);
    command_used.push(resolved_exe.to_string_lossy().into_owned());
    command_used.extend(args);

    record_launch_usage_best_effort(state, canonical_id);
    record_audit_best_effort(
        state,
        "launch_software",
        canonical_id,
        false,
        "success",
        &command_used.join(" "),
    );

    Ok(SoftwareLaunchResult {
        canonical_id: canonical_id.to_string(),
        launched_source,
        pid: Some(child.id()),
        command_used,
    })
}


// ============================================================================
// Unit & Non-Destructive Live Host Smoke Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_DESKTOP_FIREFOX: &str = r#"[Desktop Entry]
Version=1.0
Type=Application
Name=Firefox
GenericName=Web Browser
Comment=Browse the World Wide Web
Exec=/usr/lib/firefox/firefox %u
Icon=firefox
Categories=Network;WebBrowser;
StartupWMClass=firefox

[Desktop Action new-window]
Name=Open a New Window
Exec=/usr/lib/firefox/firefox --new-window
"#;

    const SAMPLE_DESKTOP_NODISPLAY: &str = r#"[Desktop Entry]
Type=Application
Name=Hidden Helper
Exec=/usr/bin/helper
NoDisplay=true
"#;

    #[test]
    fn parses_desktop_entry_and_strips_exec_field_codes() {
        let parsed = parse_desktop_entry(
            SAMPLE_DESKTOP_FIREFOX,
            Path::new("/usr/share/applications/firefox.desktop"),
            false,
        )
        .expect("parse firefox desktop");
        assert_eq!(parsed.name, "Firefox");
        assert_eq!(parsed.generic_name.as_deref(), Some("Web Browser"));
        // Must NOT be overwritten by `[Desktop Action new-window]`
        assert_eq!(parsed.exec.as_deref(), Some("/usr/lib/firefox/firefox %u"));
        assert_eq!(
            map_desktop_categories(&parsed.categories),
            vec![SoftwareCategory::Internet]
        );

        let (env_vars, prog, args) =
            parse_desktop_exec("env MOZ_ENABLE_WAYLAND=1 \"/usr/lib/firefox/firefox\" --new-tab %U")
                .expect("parse exec");
        assert_eq!(
            env_vars,
            vec![("MOZ_ENABLE_WAYLAND".to_string(), "1".to_string())]
        );
        assert_eq!(prog, "/usr/lib/firefox/firefox");
        assert_eq!(args, vec!["--new-tab"]);

        // NoDisplay=true skipped cleanly
        assert!(parse_desktop_entry(
            SAMPLE_DESKTOP_NODISPLAY,
            Path::new("/usr/share/applications/helper.desktop"),
            false
        )
        .is_none());
    }

    #[test]
    fn deduplicates_overlapping_pacman_flatpak_and_user_override_entries() {
        let mk_inst = |source: SoftwareSource, pkg: &str, desktop: &str, size: u64| {
            SoftwareInstallInstance {
                source,
                package_id: pkg.into(),
                version: "3.0.0".into(),
                arch: Some("x86_64".into()),
                install_path: Some(format!("/usr/bin/{pkg}")),
                desktop_file_path: Some(desktop.into()),
                binary_path: Some(format!("/usr/bin/{pkg}")),
                install_size_bytes: size,
                user_data_bytes: 100,
                cache_bytes: 50,
                installed_at_epoch: Some(1_700_000_000),
                origin_repo: None,
                is_primary: true,
                can_launch: true,
                can_uninstall: true,
            }
        };

        let entries = vec![
            // System Pacman GIMP
            DiscoveredAppEntry {
                name: "GNU Image Manipulation Program".into(),
                generic_name: Some("Image Editor".into()),
                summary: Some("Create images".into()),
                description: Some("GIMP native".into()),
                developer: Some("GIMP Team".into()),
                homepage: Some("https://www.gimp.org".into()),
                license: Some("GPL3".into()),
                icon_name: Some("gimp".into()),
                icon_path: None,
                categories: vec![SoftwareCategory::Graphics],
                desktop_id: Some("gimp".into()),
                exec_raw: Some("gimp %U".into()),
                is_essential: false,
                is_system_component: false,
                is_user_override: false,
                shared_runtime_bytes: 0,
                instance: mk_inst(
                    SoftwareSource::Pacman,
                    "gimp",
                    "/usr/share/applications/gimp.desktop",
                    120_000_000,
                ),
            },
            // User override `.desktop` shadowing `/usr/share/applications/gimp.desktop`
            DiscoveredAppEntry {
                name: "GNU Image Manipulation Program".into(),
                generic_name: Some("Image Editor".into()),
                summary: Some("Custom user launcher".into()),
                description: None,
                developer: None,
                homepage: None,
                license: None,
                icon_name: Some("gimp".into()),
                icon_path: None,
                categories: vec![SoftwareCategory::Graphics],
                desktop_id: Some("gimp".into()),
                exec_raw: Some("gimp --no-splash %U".into()),
                is_essential: false,
                is_system_component: false,
                is_user_override: true,
                shared_runtime_bytes: 0,
                instance: mk_inst(
                    SoftwareSource::Desktop,
                    "gimp",
                    "/home/user/.local/share/applications/gimp.desktop",
                    0,
                ),
            },
            // Flatpak GIMP
            DiscoveredAppEntry {
                name: "GNU Image Manipulation Program".into(),
                generic_name: Some("Image Editor".into()),
                summary: Some("Flatpak GIMP".into()),
                description: None,
                developer: None,
                homepage: None,
                license: None,
                icon_name: Some("org.gimp.GIMP".into()),
                icon_path: None,
                categories: vec![SoftwareCategory::Graphics],
                desktop_id: Some("org.gimp.GIMP".into()),
                exec_raw: Some("flatpak run org.gimp.GIMP".into()),
                is_essential: false,
                is_system_component: false,
                is_user_override: false,
                shared_runtime_bytes: 900_000_000,
                instance: mk_inst(
                    SoftwareSource::Flatpak,
                    "org.gimp.GIMP",
                    "/var/lib/flatpak/exports/share/applications/org.gimp.GIMP.desktop",
                    268_000_000,
                ),
            },
            // Distinct app: Brave Browser (Flatpak)
            DiscoveredAppEntry {
                name: "Brave".into(),
                generic_name: Some("Web Browser".into()),
                summary: None,
                description: None,
                developer: None,
                homepage: None,
                license: None,
                icon_name: Some("com.brave.Browser".into()),
                icon_path: None,
                categories: vec![SoftwareCategory::Internet],
                desktop_id: Some("com.brave.Browser".into()),
                exec_raw: Some("flatpak run com.brave.Browser".into()),
                is_essential: false,
                is_system_component: false,
                is_user_override: false,
                shared_runtime_bytes: 670_000_000,
                instance: mk_inst(
                    SoftwareSource::Flatpak,
                    "com.brave.Browser",
                    "/var/lib/flatpak/exports/share/applications/com.brave.Browser.desktop",
                    539_000_000,
                ),
            },
        ];

        let (apps, total_instances, duplicates_merged, _, _, _) = build_deduplicated_apps(entries);
        assert_eq!(apps.len(), 2, "GIMP entries merge into 1, Brave stays separate");
        assert_eq!(total_instances, 3, "Pacman+override collapsed + Flatpak GIMP + Brave");
        assert_eq!(duplicates_merged, 1);

        let gimp = apps.iter().find(|a| a.canonical_id == "gimp").expect("gimp app");
        assert_eq!(gimp.primary_source, SoftwareSource::Pacman);
        assert_eq!(gimp.sources, vec![SoftwareSource::Pacman, SoftwareSource::Flatpak]);
        assert_eq!(gimp.instances.len(), 2);
        assert!(gimp.instances[0].is_primary);
        assert!(!gimp.instances[1].is_primary);
        assert!(gimp.deduplication_reason.is_some());
        assert_eq!(gimp.name, "GNU Image Manipulation Program");
        assert_eq!(gimp.developer.as_deref(), Some("GIMP Team"));
    }

    #[test]
    fn preserves_distinct_apps_from_multi_app_packages() {
        let mk = |name: &str, desktop_id: &str| DiscoveredAppEntry {
            name: name.into(),
            generic_name: None,
            summary: None,
            description: None,
            developer: None,
            homepage: None,
            license: None,
            icon_name: Some(desktop_id.into()),
            icon_path: None,
            categories: vec![SoftwareCategory::Office],
            desktop_id: Some(desktop_id.into()),
            exec_raw: Some(format!("libreoffice --{desktop_id}")),
            is_essential: false,
            is_system_component: false,
            is_user_override: false,
            shared_runtime_bytes: 0,
            instance: SoftwareInstallInstance {
                source: SoftwareSource::Pacman,
                package_id: "libreoffice-fresh".into(),
                version: "24.8.0-1".into(),
                arch: Some("x86_64".into()),
                install_path: Some("/usr/bin/libreoffice".into()),
                desktop_file_path: Some(format!("/usr/share/applications/{desktop_id}.desktop")),
                binary_path: Some("/usr/bin/libreoffice".into()),
                install_size_bytes: 400_000_000,
                user_data_bytes: 0,
                cache_bytes: 0,
                installed_at_epoch: None,
                origin_repo: Some("extra".into()),
                is_primary: true,
                can_launch: true,
                can_uninstall: true,
            },
        };

        let (apps, _, duplicates_merged, _, _, _) = build_deduplicated_apps(vec![
            mk("LibreOffice Writer", "libreoffice-writer"),
            mk("LibreOffice Calc", "libreoffice-calc"),
        ]);
        assert_eq!(apps.len(), 2, "distinct apps in same package must NOT collapse");
        assert_eq!(duplicates_merged, 0);
    }

    #[test]
    fn extracts_steam_app_id_from_desktop_exec_variants() {
        assert_eq!(
            extract_steam_app_id("steam steam://rungameid/730").as_deref(),
            Some("730")
        );
        assert_eq!(
            extract_steam_app_id("/usr/bin/steam steam://run/440 %U").as_deref(),
            Some("440")
        );
        assert_eq!(
            extract_steam_app_id("env PROTON_LOG=1 steam \"steam://rungameid/1091500\"").as_deref(),
            Some("1091500")
        );
        assert_eq!(
            extract_steam_app_id("flatpak run com.valvesoftware.Steam steam://rungameid/730")
                .as_deref(),
            Some("730")
        );
        // Non-game Steam URIs and malformed IDs must NOT match.
        assert_eq!(extract_steam_app_id("/usr/bin/steam %U"), None);
        assert_eq!(extract_steam_app_id("/usr/bin/steam steam://store"), None);
        assert_eq!(extract_steam_app_id("/usr/bin/steam steam://open/games"), None);
        assert_eq!(extract_steam_app_id("steam steam://rungameid/"), None);
        assert_eq!(extract_steam_app_id("steam steam://rungameid/730abc"), None);
    }

    #[test]
    fn parses_steam_libraryfolders_and_appmanifest_from_fixture() {
        let base = std::env::temp_dir().join(format!(
            "nexus_steam_fixture_{}_{}",
            std::process::id(),
            now_ms()
        ));
        let primary_root = base.join("primary_steam");
        let primary_apps = primary_root.join("steamapps");
        let secondary_root = base.join("secondary_library");
        let secondary_apps = secondary_root.join("steamapps");
        fs::create_dir_all(&primary_apps).expect("create primary steamapps");
        fs::create_dir_all(&secondary_apps).expect("create secondary steamapps");

        let vdf = format!(
            r#""libraryfolders"
{{
    "0"
    {{
        "path"		"{}"
        "label"		""
    }}
    "1"
    {{
        "path"		"{}"
        "label"		"Games SSD"
    }}
}}
"#,
            primary_root.display(),
            secondary_root.display()
        );
        fs::write(primary_apps.join("libraryfolders.vdf"), &vdf).expect("write vdf");

        let manifest_730 = r#""AppState"
{
    "appid"		"730"
    "name"		"Counter-Strike 2"
    "installdir"		"Counter-Strike Global Offensive"
    "sizeondisk"		"41234567890"
}
"#;
        fs::write(secondary_apps.join("appmanifest_730.acf"), manifest_730)
            .expect("write manifest");

        // Manifest without SizeOnDisk should yield None / 0 rather than a guessed value.
        let manifest_999 = r#""AppState"
{
    "appid"		"999"
    "installdir"		"Incomplete Game"
}
"#;
        fs::write(primary_apps.join("appmanifest_999.acf"), manifest_999)
            .expect("write incomplete manifest");

        let libraries = collect_steam_library_paths(&[primary_root.clone()]);
        assert_eq!(libraries.len(), 2, "must include primary and custom secondary library");

        let (resolved, install_path) =
            resolve_steam_app_manifest(&libraries, "730").expect("resolve secondary manifest");
        assert_eq!(resolved.size_on_disk, Some(41_234_567_890));
        assert_eq!(
            resolved.install_dir.as_deref(),
            Some("Counter-Strike Global Offensive")
        );
        assert_eq!(
            install_path,
            secondary_apps.join("common/Counter-Strike Global Offensive")
        );

        let (incomplete_path, incomplete_size) = resolve_steam_game_metadata(&libraries, "999");
        assert!(incomplete_path.is_some());
        assert_eq!(incomplete_size, 0);

        // Missing manifest returns None / (None, 0) — never falls back to wrapper package size.
        assert_eq!(resolve_steam_app_manifest(&libraries, "570"), None);
        assert_eq!(resolve_steam_game_metadata(&libraries, "570"), (None, 0));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn steam_game_missing_manifest_keeps_steam_source_and_unknown_size() {
        let base = std::env::temp_dir().join(format!(
            "nexus_steam_missing_{}_{}",
            std::process::id(),
            now_ms()
        ));
        let steam_root = base.join("empty_steam");
        fs::create_dir_all(steam_root.join("steamapps")).expect("create empty steamapps");

        let desktop_content = r#"[Desktop Entry]
Name=Counter-Strike 2
Comment=Play this game on Steam
Exec=steam steam://rungameid/730
Icon=steam_icon_730
Terminal=false
Type=Application
Categories=Game;
"#;
        let parsed = parse_desktop_entry(
            desktop_content,
            Path::new("/home/user/.local/share/applications/Counter-Strike 2.desktop"),
            true,
        )
        .expect("parse steam desktop");
        let app_id = extract_steam_app_id(parsed.exec.as_deref().unwrap()).expect("steam app id");
        assert_eq!(app_id, "730");

        let libraries = collect_steam_library_paths(&[steam_root]);
        let (install_path, size_bytes) = resolve_steam_game_metadata(&libraries, &app_id);
        assert_eq!(install_path, None);
        assert_eq!(size_bytes, 0);

        let (apps, _, _, _, _, _) = build_deduplicated_apps(vec![DiscoveredAppEntry {
            name: parsed.name,
            generic_name: None,
            summary: parsed.comment,
            description: None,
            developer: None,
            homepage: None,
            license: None,
            icon_name: parsed.icon,
            icon_path: None,
            categories: map_desktop_categories(&parsed.categories),
            desktop_id: Some(parsed.desktop_id),
            exec_raw: parsed.exec,
            is_essential: false,
            is_system_component: false,
            is_user_override: true,
            shared_runtime_bytes: 0,
            instance: SoftwareInstallInstance {
                source: SoftwareSource::Steam,
                package_id: app_id,
                version: String::new(),
                arch: None,
                install_path,
                desktop_file_path: Some(parsed.path.to_string_lossy().into_owned()),
                binary_path: Some("steam".into()),
                install_size_bytes: size_bytes,
                user_data_bytes: 0,
                cache_bytes: 0,
                installed_at_epoch: None,
                origin_repo: Some("steam".into()),
                is_primary: true,
                can_launch: true,
                can_uninstall: false,
            },
        }]);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].primary_source, SoftwareSource::Steam);
        assert_eq!(apps[0].sources, vec![SoftwareSource::Steam]);
        assert_eq!(apps[0].install_size_bytes, 0);
        assert_eq!(apps[0].total_footprint_bytes, 0);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn live_readonly_host_software_library_smoke() {
        let state = AppState::new();
        let snap = get_software_library(&state, Some(true)).expect("scan host library");
        assert!(snap.total_apps > 5, "host should have desktop apps");
        assert!(snap.total_instances >= snap.total_apps);

        if let Some(first) = snap.apps.first() {
            let detail =
                get_software_detail(&state, &first.canonical_id).expect("detail for first app");
            assert_eq!(detail.app.canonical_id, first.canonical_id);
        }
        eprintln!(
            "[HOST SMOKE] Library: apps={}, instances={}, duplicates_merged={}, footprint={}B, sources={:?}",
            snap.total_apps,
            snap.total_instances,
            snap.duplicates_merged,
            snap.total_footprint_bytes,
            snap.by_source_counts
        );
    }
}
