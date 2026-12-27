---
name: Bug Report
about: Report a reproducible bug, crash, or unexpected behavior in Project NEXUS
title: "[Bug]: "
labels: ["bug", "triage"]
assignees: ""
---

## Summary

A concise description of the bug and what went wrong.

## Affected Module

Check all that apply:
- [ ] Overview / System Monitor (CPU, RAM, GPU, Temps)
- [ ] Software Library / Application Launcher
- [ ] Downloaded Installers
- [ ] System Packages / Package Center
- [ ] Storage Accounting & Cleanup
- [ ] Process Manager
- [ ] Service Manager (`systemd`)
- [ ] Network Center
- [ ] Integrated Terminal (PTY)
- [ ] Automation Center
- [ ] Optional AI Assistant
- [ ] Settings / Theme / Windowing
- [ ] Packaging / Installation

## Steps to Reproduce

1. Open NEXUS and navigate to `...`
2. Click / run `...`
3. Observe `...`

## Expected Behavior

Describe what you expected to happen.

## Actual Behavior

Describe what actually happened. Include any exact error messages shown in the UI.

## Linux Environment

Please fill in as accurately as possible (most values can be copied from `uname -a`, `/etc/os-release`, and `echo $XDG_SESSION_TYPE`):

| Field | Value |
| --- | --- |
| **NEXUS Version** | e.g., `0.1.0` / commit SHA |
| **Install Method** | `.deb` / `.rpm` / `AppImage` / `PKGBUILD` / Source build |
| **Distribution & Version** | e.g., Ubuntu 24.04 LTS / Fedora 41 / Arch / CachyOS |
| **Kernel** | `uname -r` output |
| **Desktop Environment / WM** | e.g., GNOME 47 / KDE Plasma 6 / Hyprland / Sway / XFCE |
| **Display Server** | Wayland / X11 (`$XDG_SESSION_TYPE`) |
| **GPU & Driver** | e.g., AMD Radeon RX 7800 XT (amdgpu/Mesa) / NVIDIA 565 |
| **Package Managers Present** | e.g., `apt`, `dnf`, `pacman`, `yay`/`paru`, `flatpak`, `snap`, `AppImage` |

## Logs & Diagnostics

If reproducible from a terminal, launch NEXUS with debug logging enabled and paste the relevant output below (please redact personal usernames, hostnames, tokens, or paths if sensitive):

```bash
RUST_LOG=nexus=debug nexus
```

```text
Paste relevant terminal or journal logs here
```

## Screenshots / Screen Recording

If this is a visual, layout, or theme issue (Dark/Light mode, scaling, DPI), attach screenshots if possible.

## Additional Context

Any extra details, workarounds, or related hardware/system configuration (e.g., HiDPI fractional scaling, multiple monitors, rootless containers, custom Polkit rules).
