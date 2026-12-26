# Contributing to Project NEXUS

Thank you for your interest in contributing to **Project NEXUS** — a lightweight, studio-grade Linux Control Center built with Rust, Tauri 2, React, TypeScript, and Tailwind CSS.

By participating in this project, you agree to abide by our [Code of Conduct](CODE_OF_CONDUCT.md).

---

## Core Engineering Principles

Before opening a pull request, keep these non-negotiable project principles in mind:

1. **Honest Telemetry & Graceful Degradation**: Never fabricate metrics, mock unavailable hardware sensors, or hide errors behind fake data. When a sensor, GPU counter, or package manager is unavailable on a user's system, report an honest unsupported/unavailable state.
2. **Linux-Native Respect & Least Privilege**: NEXUS interacts with system packages, `systemd`, `/proc`, `/sys`, and local storage. All privileged actions must go through explicit, auditable `pkexec` / Polkit boundaries with zero shell interpolation.
3. **Lightweight by Design**: Background monitoring must stay lean in CPU and memory usage. Prefer native Rust readers (`/proc`, `/sys`, direct SQLite, structured CLI parsing only when needed) over heavy polling loops.
4. **Restrained, Accessible UI**: Follow `DESIGN_SYSTEM.md` for consistent Dark and Light themes, configurable accents, 4px spacing discipline, keyboard accessibility, and `tabular-nums` on every numeric telemetry readout.

---

## Ways to Contribute

- **Bug Reports**: Report reproducible issues with your distribution, kernel, desktop environment, display server (Wayland/X11), and package manager setup using the bug report template.
- **Distribution & Hardware Verification**: Test NEXUS on Ubuntu, Debian, Fedora, Arch, openSUSE, NixOS, Wayland compositors, and diverse AMD/Intel/NVIDIA GPUs.
- **Backend (Rust / Tauri)**: Improve `/proc` & `/sys` collectors, package manager adapters (`pacman`, `apt`, `dnf`, `flatpak`, `snap`, `AppImage`), storage accounting, PTY terminal, and security hardening.
- **Frontend (React / TypeScript)**: Build accessible views, virtualized tables, responsive layouts, keyboard workflows, and charts.
- **Documentation & Packaging**: Improve docs, desktop integration, `.deb`, `.rpm`, `AppImage`, and `PKGBUILD` recipes.

---

## Development Setup

### Common Prerequisites

- **Git**
- **Rust (stable)** via [rustup](https://rustup.rs/) (`rustc`, `cargo`, `rustfmt`, `clippy`)
- **Node.js 20+ LTS** and **npm**
- **pkg-config** and a C compiler (`gcc` or `clang`)

### Linux System Dependencies (Tauri 2 / WebKitGTK 4.1)

Install the native GTK3 and WebKitGTK 4.1 development libraries for your distribution:

#### Ubuntu / Debian

```bash
sudo apt update
sudo apt install -y \
  build-essential \
  curl \
  wget \
  file \
  pkg-config \
  libssl-dev \
  libgtk-3-dev \
  libwebkit2gtk-4.1-dev \
  libsoup-3.0-dev \
  libjavascriptcoregtk-4.1-dev \
  librsvg2-dev \
  libxdo-dev \
  patchelf
```

#### Fedora (and RHEL-family with EPEL/CRB)

```bash
sudo dnf group install "C Development Tools and Libraries"
sudo dnf install -y \
  curl \
  wget \
  file \
  pkg-config \
  openssl-devel \
  gtk3-devel \
  webkit2gtk4.1-devel \
  libsoup3-devel \
  javascriptcoregtk4.1-devel \
  librsvg2-devel \
  patchelf
```

#### Arch Linux / CachyOS / EndeavourOS / Manjaro

```bash
sudo pacman -S --needed \
  base-devel \
  curl \
  wget \
  file \
  pkgconf \
  openssl \
  gtk3 \
  webkit2gtk-4.1 \
  libsoup3 \
  librsvg \
  patchelf
```

### Clone, Install, and Run

```bash
git clone https://github.com/nexuslinux/nexus.git
cd nexus

# Install frontend dependencies
npm install

# Run frontend typecheck and production bundle check
npm run build

# Check and test the Rust backend
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml

# Launch the full desktop app in development mode
npm run tauri dev
```

*(Refer to `package.json` and `ARCHITECTURE.md` for the authoritative list of scripts and workspace module boundaries.)*

---

## Coding Standards

### Rust (`src-tauri/`)

- Format all Rust code with `cargo fmt`.
- Keep `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` clean.
- Use strongly typed error variants (`NexusError` via `thiserror`) serialized cleanly across Tauri IPC. Avoid `.unwrap()` and `.expect()` in production paths.
- Keep Serde DTOs annotated with `#[serde(rename_all = "camelCase")]` and strictly synchronized with TypeScript types in `src/types/`.
- Never block the async Tokio runtime with heavy filesystem walks or subprocess execution; offload blocking work via `tokio::task::spawn_blocking`.
- Keep crate dependencies lean and well-maintained. Justify any new crate in your PR description.

### TypeScript & React (`src/`)

- Strict TypeScript mode with zero `any` leaks on IPC payloads or domain models.
- Route all Tauri invocations and event subscriptions through the typed wrapper layer (`src/lib/tauri.ts`).
- Apply `font-variant-numeric: tabular-nums` (`tabular-nums`) to all live counters, percentages, byte sizes, PIDs, and timestamps to prevent layout jitter.
- Support both **Dark** and **Light** themes and all configurable accent tokens defined in `DESIGN_SYSTEM.md`.
- Maintain keyboard operability (focus states, `Escape` to close drawers/modals, `Ctrl+K` command palette) and respect `prefers-reduced-motion`.

---

## Security & Privilege Rules

Because NEXUS can inspect system state and invoke privileged maintenance commands, every contribution is reviewed against strict security invariants:

1. **No Shell Interpolation**: Never construct shell strings (`sh -c`, `bash -c`) with user input, filenames, package names, or systemd unit names. Always pass explicit argument slices directly to `std::process::Command`.
2. **Strict Input Validation**: Validate package identifiers, systemd unit names, PIDs, filesystem paths, and URLs against explicit allowlists before execution. Reject path traversal (`..`), control characters, NUL bytes, and unexpected leading option flags (`-`).
3. **Explicit Confirmation for Destructive Actions**: Package removal, cache/storage cleanup, process termination, and service stop/disable actions must preview exact scope/impact and require explicit user confirmation. Protect essential/core system packages from accidental removal.
4. **Local-First Privacy**: NEXUS must not phone home, collect analytics, or send system context to external servers unless the user explicitly configures and invokes an optional integration (such as an opt-in AI provider).
5. **Reporting Security Vulnerabilities**: **Do not open public GitHub issues for security bugs** (especially privilege escalation, Polkit bypass, or command injection). Report them privately via GitHub Security Advisories / Private Vulnerability Reporting so maintainers can coordinate a fix before disclosure.

---

## Testing Expectations

Every meaningful code change should include proportional automated verification:

- **Rust Backend**: Unit tests for parsers (`/proc`, `/sys`, package manager output, `.desktop` files, storage accounting) using realistic fixture inputs, plus negative security tests for invalid/malicious inputs.
- **Frontend**: Vitest / React Testing Library tests for formatting utilities, state logic, and critical UI workflows (especially confirmation dialogs, empty/error states, and deduplication views).
- **Manual Verification**: For UI, Wayland/X11, or package manager changes, document which Linux distribution, desktop environment, and display server you tested on in the PR.

---

## Commit & Pull Request Workflow

1. Create a focused branch from `main` (e.g., `feat/storage-cache-scanner` or `fix/wayland-window-resize`).
2. Keep commits clean and descriptive. We follow [Conventional Commits](https://www.conventionalcommits.org/):
   - `feat(scope): ...`
   - `fix(scope): ...`
   - `security(scope): ...`
   - `perf(scope): ...`
   - `refactor(scope): ...`
   - `test(scope): ...`
   - `docs(scope): ...`
   - `chore(scope): ...`
3. Fill out the Pull Request template completely, including verification commands and before/after screenshots for UI updates.

### PR Pre-Flight Checklist

- [ ] Code builds cleanly (`npm run build` and `cargo check --manifest-path src-tauri/Cargo.toml`)
- [ ] All automated tests pass (`cargo test` and frontend test suite)
- [ ] Formatting and linting pass (`cargo fmt --check`, `cargo clippy`)
- [ ] Security boundaries respected (no shell interpolation, validated inputs, explicit destructive confirmation)
- [ ] Both Dark and Light themes verified for UI changes
- [ ] Relevant documentation (`ARCHITECTURE.md`, `CHANGELOG.md`, etc.) updated if contracts or behavior changed
