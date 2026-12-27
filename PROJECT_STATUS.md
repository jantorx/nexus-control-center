# NEXUS — Project Status

> **Current Version:** `0.1.0-dev`  
> **Active Phase:** Phase 1 & Phase 2 (Architecture, Governance & Compiling Foundation)  
> **Target OS:** Linux Desktop (Arch/CachyOS, Ubuntu/Debian, Fedora, openSUSE — Wayland & X11)

---

## Phase Progress Summary

| Phase | Name | Status | Notes |
|---|---|---|---|
| 1 | Architecture, Competitive Research & Design System | **Complete (Wave 1)** | Architect, Researcher, and DevOps Wave 1 deliverables complete |
| 2 | Compiling Foundation & Shared IPC Contracts | **Complete (Wave 1)** | Tauri 2 + React + TS + Rust 1:1 contracts verified (`npm run build`, `npm test`, `cargo check`, `cargo test` all 0 errors / 0 warnings) |
| 3 | Core Infrastructure, Security Gate & Native Linux Telemetry | **Pending (Wave 2)** | Ready for `security-eng`, `rust-core`, `linux-sys` |
| 4 | Unified Software Library & Downloaded Installers | **Pending (Wave 2)** | Ready for `pkg-engine` |
| 5 | Multi-Distro Package Center & Storage Accounting | **Pending (Wave 2)** | Ready for `pkg-engine` |
| 6 | Network, PTY Terminal, Automation & Optional AI | **Pending (Wave 2)** | Ready for `linux-sys` & `rust-core` |
| 7 | Studio-Grade Desktop Frontend (12 Modules) | **Pending (Wave 2)** | Ready for `ui-studio` once Wave 1 foundation lands |
| 8 | Security Hardening & Performance Tuning | **Pending (Wave 3)** | Post-integration verification |
| 9 | Comprehensive QA & Live Linux Verification | **Pending (Wave 3)** | Automated suites + live desktop run |
| 10 | Packaging & Release Readiness | **Pending (Wave 4)** | Arch PKGBUILD, `.deb`, `.rpm`, AppImage, final `README.md` |

---

## Verified Host Environment

| Component | Verified Value |
|---|---|
| Host Distribution | CachyOS Linux (Arch-based rolling) |
| Kernel | Linux 7.4 |
| Desktop Session | KDE Plasma on Wayland |
| Rust / Cargo | `rustc 1.100.1` / `cargo 1.100.1` |
| Node / npm | `node v26.15.1` / `npm 12.2.3` |
| Native WebKit / GTK | `webkit2gtk-4.1` (2.54.6), `gtk+-3.0` (3.24.52), `libsoup-3.0` (3.8.2), `openssl` (4.1.1) |
| Local Tools | `pacman`, `flatpak`, `pkexec`, `systemctl`, `xdg-open`, `makepkg`, `desktop-file-validate` |
| Known Host Constraint | `ayatana-appindicator3-0.1` is **not installed**; Tauri `tray-icon` feature is intentionally kept disabled |

---

## Module Implementation Matrix

| Module | Contracts (Rust ↔ TS) | Backend Implementation | Frontend View | Tests |
|---|---|---|---|---|
| 1. Overview & System Monitor | Wave 1 (Ready) | Wave 2 (`linux-sys` / `rust-core`) | Wave 2 (`ui-studio`) | Wave 2–3 |
| 2. Unified Software Library | Wave 1 (Ready) | Wave 2 (`pkg-engine`) | Wave 2 (`ui-studio`) | Wave 2–3 |
| 3. Downloaded Installers | Wave 1 (Ready) | Wave 2 (`pkg-engine`) | Wave 2 (`ui-studio`) | Wave 2–3 |
| 4. System Packages | Wave 1 (Ready) | Wave 2 (`pkg-engine`) | Wave 2 (`ui-studio`) | Wave 2–3 |
| 5. Package Center | Wave 1 (Ready) | Wave 2 (`pkg-engine`) | Wave 2 (`ui-studio`) | Wave 2–3 |
| 6. Storage Accounting & Cleanup | Wave 1 (Ready) | Wave 2 (`pkg-engine`) | Wave 2 (`ui-studio`) | Wave 2–3 |
| 7. Process Manager | Wave 1 (Ready) | Wave 2 (`linux-sys`) | Wave 2 (`ui-studio`) | Wave 2–3 |
| 8. Service Manager (`systemd`) | Wave 1 (Ready) | Wave 2 (`linux-sys`) | Wave 2 (`ui-studio`) | Wave 2–3 |
| 9. Network Center | Wave 1 (Ready) | Wave 2 (`linux-sys`) | Wave 2 (`ui-studio`) | Wave 2–3 |
| 10. Integrated Terminal (PTY) | Wave 1 (Ready) | Wave 2 (`rust-core`) | Wave 2 (`ui-studio`) | Wave 2–3 |
| 11. Automation Center | Wave 1 (Ready) | Wave 2 (`rust-core`) | Wave 2 (`ui-studio`) | Wave 2–3 |
| 12. Optional AI Assistant & Settings | Wave 1 (Ready) | Wave 2 (`rust-core`) | Wave 2 (`ui-studio`) | Wave 2–3 |

---

## Wave 2 Handoff Notes

- All Tauri commands are pre-registered in `src-tauri/src/lib.rs` and return `NexusError::not_implemented(...)` until implemented by their respective domain module.
- Wave 2 workers should avoid modifying `src-tauri/src/models/*` or `src/types/*` unless a genuine contract gap is coordinated via the swarm board; exact `camelCase` serialization parity is enforced between Rust and TypeScript.
- Do not add `tray-icon` to `src-tauri/Cargo.toml` without guarding it behind an optional Cargo feature, as `libayatana-appindicator` is absent on many KDE/Arch/Wayland desktops.
