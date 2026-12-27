## Summary

Provide a clear, concise summary of what this pull request changes and why.

Closes #

## Type of Change

- [ ] Bug fix (non-breaking change fixing an issue)
- [ ] New feature (non-breaking change adding functionality)
- [ ] Security hardening / privilege boundary improvement
- [ ] Performance or memory optimization
- [ ] Refactor / internal cleanup
- [ ] Documentation, branding, or packaging

## Affected Areas

- [ ] Rust backend (`src-tauri/`)
- [ ] TypeScript / React frontend (`src/`)
- [ ] Shared IPC / Serde contracts (`src-tauri/src/models/`, `src/types/`)
- [ ] Build / Packaging / CI / Governance

## Verification & Testing

List the exact commands and environments used to verify this change:

- [ ] `npm run build`
- [ ] Frontend test suite (`npm test`)
- [ ] `cargo check --manifest-path src-tauri/Cargo.toml`
- [ ] `cargo test --manifest-path src-tauri/Cargo.toml`
- [ ] `cargo fmt --manifest-path src-tauri/Cargo.toml --check`
- [ ] `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`

**Manual Linux Test Environment (if applicable):**
- Distro / Kernel:
- Desktop Environment & Wayland/X11:
- Scenarios tested:

## Security & Quality Checks

- [ ] No shell string interpolation (`sh -c` / `bash -c`) with untrusted or user-derived input
- [ ] All external command arguments, paths, package names, and unit names validated strictly
- [ ] Destructive operations show explicit impact and require user confirmation
- [ ] No fabricated, placeholder, or mock telemetry exposed in production UI
- [ ] Dark and Light themes checked (for UI changes)
- [ ] `tabular-nums` applied to numeric readouts (for UI changes)

## Screenshots / Recordings (UI Changes)

Attach before/after screenshots for both Dark and Light themes where applicable.
