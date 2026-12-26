//! Linux systems telemetry, process, service & network domain
//! (owned by `linux-sys` in Wave 2).
//!
//! Planned submodules:
//! - `host`: Distro, kernel, DE/Wayland/X11, CPU/RAM specs & package manager probe
//! - `metrics`: Native `/proc` & `/sys` CPU, RAM, GPU, disk I/O, mounts, hwmon, battery
//! - `processes`: `/proc/[pid]` enumeration, inspection, safe signal & renice
//! - `services`: `systemd` system/user unit inspection, Polkit control & `journalctl` logs
//! - `network`: `/sys/class/net` + `/proc/net` interfaces, routing/DNS, sockets & diagnostics
