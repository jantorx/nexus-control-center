// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

const APPMENU_GTK_MODULE: &str = "appmenu-gtk-module";
const APPMENU_GTK_MODULE_SO: &str = "libappmenu-gtk-module.so";

const STANDARD_GTK_MODULE_DIRS: &[&str] = &[
    "/usr/lib/gtk-3.0/modules",
    "/usr/lib64/gtk-3.0/modules",
    "/usr/lib/x86_64-linux-gnu/gtk-3.0/modules",
    "/usr/lib/aarch64-linux-gnu/gtk-3.0/modules",
    "/usr/lib/gtk-2.0/modules",
];

fn appmenu_module_exists_in_dirs(dirs: &[PathBuf]) -> bool {
    dirs.iter()
        .any(|dir| dir.join(APPMENU_GTK_MODULE_SO).exists())
}

fn gtk_module_search_dirs(gtk_path_env: Option<&str>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = STANDARD_GTK_MODULE_DIRS.iter().map(PathBuf::from).collect();
    if let Some(gtk_path) = gtk_path_env {
        for base in std::env::split_paths(gtk_path) {
            if base.as_os_str().is_empty() {
                continue;
            }
            for sub in [
                "modules",
                "gtk-3.0/modules",
                "3.0.0/modules",
                "gtk-2.0/modules",
                "2.10.0/modules",
            ] {
                dirs.push(base.join(sub));
            }
            dirs.push(base);
        }
    }
    dirs
}

/// Filter `GTK_MODULES` when `appmenu-gtk-module` is listed but its `.so` is absent.
///
/// Returns:
/// - `None` when `GTK_MODULES` should be left unchanged.
/// - `Some(None)` when `GTK_MODULES` should be unset (no modules remain).
/// - `Some(Some(updated))` when `GTK_MODULES` should be replaced with `updated`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn filter_missing_gtk_modules(
    gtk_modules: &str,
    appmenu_module_exists: bool,
) -> Option<Option<String>> {
    if appmenu_module_exists {
        return None;
    }
    let has_appmenu = gtk_modules
        .split(':')
        .any(|m| m.trim() == APPMENU_GTK_MODULE);
    if !has_appmenu {
        return None;
    }
    let remaining: Vec<&str> = gtk_modules
        .split(':')
        .map(str::trim)
        .filter(|m| !m.is_empty() && *m != APPMENU_GTK_MODULE)
        .collect();
    if remaining.is_empty() {
        Some(None)
    } else {
        Some(Some(remaining.join(":")))
    }
}

#[cfg(target_os = "linux")]
fn sanitize_gtk_modules() {
    let Ok(gtk_modules) = std::env::var("GTK_MODULES") else {
        return;
    };
    let gtk_path = std::env::var("GTK_PATH").ok();
    let search_dirs = gtk_module_search_dirs(gtk_path.as_deref());
    let exists = appmenu_module_exists_in_dirs(&search_dirs);
    if let Some(replacement) = filter_missing_gtk_modules(&gtk_modules, exists) {
        match replacement {
            Some(updated) => std::env::set_var("GTK_MODULES", updated),
            None => std::env::remove_var("GTK_MODULES"),
        }
    }
}

fn main() {
    // Strip missing appmenu-gtk-module before GTK/Tauri initializes (single-threaded).
    #[cfg(target_os = "linux")]
    sanitize_gtk_modules();

    nexus_lib::run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn filters_missing_appmenu_gtk_module_cleanly() {
        assert_eq!(filter_missing_gtk_modules("", false), None);
        assert_eq!(filter_missing_gtk_modules("gail:atk-bridge", false), None);
        assert_eq!(
            filter_missing_gtk_modules("my-appmenu-gtk-module", false),
            None
        );
        assert_eq!(
            filter_missing_gtk_modules("appmenu-gtk-module:gail", true),
            None
        );
        assert_eq!(
            filter_missing_gtk_modules("appmenu-gtk-module", false),
            Some(None)
        );
        assert_eq!(
            filter_missing_gtk_modules("appmenu-gtk-module:appmenu-gtk-module", false),
            Some(None)
        );
        assert_eq!(
            filter_missing_gtk_modules("gail:appmenu-gtk-module:atk-bridge", false),
            Some(Some("gail:atk-bridge".to_string()))
        );
        assert_eq!(
            filter_missing_gtk_modules("canberra-gtk-module:appmenu-gtk-module:", false),
            Some(Some("canberra-gtk-module".to_string()))
        );
    }

    #[test]
    fn detects_appmenu_module_in_gtk_path_subdirs() {
        let dir = std::env::temp_dir().join(format!("nexus_gtk_path_{}", std::process::id()));
        let mod_dir = dir.join("gtk-3.0/modules");
        fs::create_dir_all(&mod_dir).expect("create gtk-3.0/modules");
        let so_path = mod_dir.join(APPMENU_GTK_MODULE_SO);
        fs::write(&so_path, b"").expect("write dummy module");

        let search_dirs = gtk_module_search_dirs(Some(dir.to_str().expect("utf8 path")));
        assert!(appmenu_module_exists_in_dirs(&search_dirs));
        assert!(!appmenu_module_exists_in_dirs(&[dir.join("missing")]));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn standard_gtk_module_paths_are_checked() {
        let dirs = gtk_module_search_dirs(None);
        for expected in STANDARD_GTK_MODULE_DIRS {
            assert!(dirs.contains(&PathBuf::from(expected)));
        }
    }
}
