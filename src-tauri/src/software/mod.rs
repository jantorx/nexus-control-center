//! Unified software library, installers, packages & storage accounting domain
//! (owned by `pkg-engine` in Wave 2).
//!
//! Planned submodules:
//! - `library`: Multi-source `.desktop`/native/Flatpak/Snap/AppImage discovery & deduplication
//! - `uninstall`: Two-phase safe uninstall planner & executor with user-data awareness
//! - `installers`: Downloaded `.AppImage`/`.deb`/`.rpm`/`.pkg.tar.zst`/`.flatpakref` scanner
//! - `packages`: Multi-distro adapters (`pacman`/`paru`/`yay`, `flatpak`, `snap`, `apt`, `dnf`)
//! - `storage`: Multi-layer disk accounting (binaries, shared runtimes, caches, configs, logs, trash)
//! - `cleanup`: Two-phase safe cleanup scanner, planner & executor
