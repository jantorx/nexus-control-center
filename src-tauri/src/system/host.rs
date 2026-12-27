//! Static and semi-static Linux host facts: distro release, kernel, architecture,
//! desktop environment, display server, init system, DMI hardware info, CPU/RAM specs,
//! and installed package managers.

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::Path;

use crate::error::NexusResult;
use crate::models::{HostInfo, SessionType};

use super::metrics::parse_meminfo_raw;
use super::{now_epoch_secs, read_boot_time_epoch, read_hostname, read_uptime_secs, which_in_path};

/// Parsed `/etc/os-release` identity fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsReleaseInfo {
    pub distro_name: String,
    pub distro_id: String,
    pub distro_id_like: Option<String>,
    pub distro_version: String,
}

/// Parsed `/proc/cpuinfo` topology & model facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CpuSpecInfo {
    pub model: String,
    pub physical_cores: u32,
    pub logical_cores: u32,
}

/// Optional DMI hardware identity read from `/sys/devices/virtual/dmi/id/*`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DmiHardwareInfo {
    pub sys_vendor: Option<String>,
    pub product_name: Option<String>,
    pub board_name: Option<String>,
}

/// Collect honest, real host facts directly from Linux `/etc`, `/proc`, `/sys`, and `PATH`.
pub fn get_host_info() -> NexusResult<HostInfo> {
    let hostname = read_hostname();

    let os_release_raw = fs::read_to_string("/etc/os-release")
        .or_else(|_| fs::read_to_string("/usr/lib/os-release"))
        .unwrap_or_default();
    let os_release = parse_os_release(&os_release_raw);

    let kernel_version = fs::read_to_string("/proc/sys/kernel/osrelease")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());

    let architecture = env::consts::ARCH.to_string();

    let desktop_environment = detect_desktop_environment(
        env::var("XDG_CURRENT_DESKTOP").ok().as_deref(),
        env::var("DESKTOP_SESSION").ok().as_deref(),
        env::var("XDG_SESSION_DESKTOP").ok().as_deref(),
    );

    let session_type = detect_session_type(
        env::var("XDG_SESSION_TYPE").ok().as_deref(),
        env::var("WAYLAND_DISPLAY").ok().as_deref(),
        env::var("DISPLAY").ok().as_deref(),
    );

    let init_system = detect_init_system();

    let uptime_secs = read_uptime_secs().map(|u| u.max(0.0) as u64).unwrap_or(0);
    let boot_time_epoch =
        read_boot_time_epoch().unwrap_or_else(|| now_epoch_secs().saturating_sub(uptime_secs as i64));

    let cpuinfo_raw = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let cpu_spec = parse_cpuinfo(&cpuinfo_raw);

    let meminfo_raw = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mem_parsed = parse_meminfo_raw(&meminfo_raw);

    let package_managers_detected = detect_package_managers();

    Ok(HostInfo {
        hostname,
        distro_name: os_release.distro_name,
        distro_id: os_release.distro_id,
        distro_version: os_release.distro_version,
        kernel_version,
        architecture,
        desktop_environment,
        session_type,
        init_system,
        uptime_secs,
        boot_time_epoch,
        cpu_model: cpu_spec.model,
        cpu_cores_physical: cpu_spec.physical_cores,
        cpu_cores_logical: cpu_spec.logical_cores,
        total_memory_bytes: mem_parsed.total_bytes,
        total_swap_bytes: mem_parsed.swap_total_bytes,
        package_managers_detected,
    })
}

/// Read DMI hardware vendor/model/board info gracefully (`None` in VMs/containers or restricted sysfs).
pub fn read_dmi_hardware_info() -> DmiHardwareInfo {
    let read_clean = |name: &str| -> Option<String> {
        let path = format!("/sys/devices/virtual/dmi/id/{name}");
        let raw = fs::read_to_string(path).ok()?;
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("To Be Filled By O.E.M.")
            || trimmed.eq_ignore_ascii_case("Default string")
            || trimmed.eq_ignore_ascii_case("System Product Name")
            || trimmed.eq_ignore_ascii_case("System manufacturer")
            || trimmed.eq_ignore_ascii_case("Not Specified")
            || trimmed.eq_ignore_ascii_case("None")
        {
            None
        } else {
            Some(trimmed.to_string())
        }
    };

    DmiHardwareInfo {
        sys_vendor: read_clean("sys_vendor"),
        product_name: read_clean("product_name"),
        board_name: read_clean("board_name"),
    }
}

/// Parse `/etc/os-release` key=value text into structured distribution facts.
pub fn parse_os_release(content: &str) -> OsReleaseInfo {
    let mut map: HashMap<String, String> = HashMap::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let cleaned = unquote_os_release_value(val.trim());
        map.insert(key.trim().to_string(), cleaned);
    }

    let distro_name = map
        .get("PRETTY_NAME")
        .or_else(|| map.get("NAME"))
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| "Linux".to_string());

    let distro_id = map
        .get("ID")
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| "linux".to_string());

    let distro_id_like = map.get("ID_LIKE").filter(|s| !s.is_empty()).cloned();

    let distro_version = map
        .get("VERSION")
        .or_else(|| map.get("VERSION_ID"))
        .or_else(|| map.get("BUILD_ID"))
        .filter(|s| !s.is_empty())
        .cloned()
        .unwrap_or_else(|| {
            if matches!(
                distro_id.as_str(),
                "arch"
                    | "cachyos"
                    | "endeavouros"
                    | "manjaro"
                    | "opensuse-tumbleweed"
                    | "void"
                    | "gentoo"
            ) {
                "rolling".to_string()
            } else {
                "unknown".to_string()
            }
        });

    OsReleaseInfo {
        distro_name,
        distro_id,
        distro_id_like,
        distro_version,
    }
}

fn unquote_os_release_value(val: &str) -> String {
    let inner = if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
        || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
    {
        &val[1..val.len() - 1]
    } else {
        val
    };

    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Parse `/proc/cpuinfo` into CPU model name, physical core count, and logical thread count.
pub fn parse_cpuinfo(content: &str) -> CpuSpecInfo {
    let mut model: Option<String> = None;
    let mut logical_cores: u32 = 0;

    let mut current_phys_id: Option<u32> = None;
    let mut current_core_id: Option<u32> = None;
    let mut current_cpu_cores: Option<u32> = None;

    let mut phys_core_pairs: HashSet<(u32, u32)> = HashSet::new();
    let mut phys_socket_cores: HashMap<u32, u32> = HashMap::new();

    let flush_stanza = |phys_id: &mut Option<u32>,
                        core_id: &mut Option<u32>,
                        cpu_cores: &mut Option<u32>,
                        pairs: &mut HashSet<(u32, u32)>,
                        sockets: &mut HashMap<u32, u32>| {
        if let (Some(p), Some(c)) = (*phys_id, *core_id) {
            pairs.insert((p, c));
        }
        if let Some(cores) = *cpu_cores {
            sockets.entry(phys_id.unwrap_or(0)).or_insert(cores);
        }
        *phys_id = None;
        *core_id = None;
        *cpu_cores = None;
    };

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush_stanza(
                &mut current_phys_id,
                &mut current_core_id,
                &mut current_cpu_cores,
                &mut phys_core_pairs,
                &mut phys_socket_cores,
            );
            continue;
        }
        let Some((raw_key, raw_val)) = trimmed.split_once(':') else {
            continue;
        };
        let key = raw_key.trim();
        let val = raw_val.trim();

        match key {
            "processor" => {
                logical_cores += 1;
            }
            "model name" | "Model Name" => {
                if model.is_none() && !val.is_empty() {
                    model = Some(val.to_string());
                }
            }
            "Hardware" | "Processor" | "cpu model" => {
                if model.is_none() && !val.is_empty() {
                    model = Some(val.to_string());
                }
            }
            "physical id" => {
                current_phys_id = val.parse::<u32>().ok();
            }
            "core id" => {
                current_core_id = val.parse::<u32>().ok();
            }
            "cpu cores" => {
                current_cpu_cores = val.parse::<u32>().ok();
            }
            _ => {}
        }
    }

    flush_stanza(
        &mut current_phys_id,
        &mut current_core_id,
        &mut current_cpu_cores,
        &mut phys_core_pairs,
        &mut phys_socket_cores,
    );

    if logical_cores == 0 {
        logical_cores = std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(1);
    }

    let physical_cores = if !phys_core_pairs.is_empty() {
        phys_core_pairs.len() as u32
    } else if !phys_socket_cores.is_empty() {
        phys_socket_cores.values().sum::<u32>().max(1)
    } else {
        logical_cores
    };

    CpuSpecInfo {
        model: model.unwrap_or_else(|| format!("{} CPU", env::consts::ARCH)),
        physical_cores,
        logical_cores,
    }
}

/// Detect desktop environment from standard XDG environment variables.
pub fn detect_desktop_environment(
    xdg_current_desktop: Option<&str>,
    desktop_session: Option<&str>,
    xdg_session_desktop: Option<&str>,
) -> String {
    for candidate in [xdg_current_desktop, desktop_session, xdg_session_desktop]
        .into_iter()
        .flatten()
    {
        let trimmed = candidate.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    "Unknown / Headless".to_string()
}

/// Detect display server / session type from environment variables.
pub fn detect_session_type(
    xdg_session_type: Option<&str>,
    wayland_display: Option<&str>,
    x11_display: Option<&str>,
) -> SessionType {
    if let Some(session) = xdg_session_type {
        match session.trim().to_ascii_lowercase().as_str() {
            "wayland" => return SessionType::Wayland,
            "x11" => return SessionType::X11,
            "tty" => return SessionType::Tty,
            _ => {}
        }
    }

    if wayland_display.is_some_and(|v| !v.trim().is_empty()) {
        return SessionType::Wayland;
    }
    if x11_display.is_some_and(|v| !v.trim().is_empty()) {
        return SessionType::X11;
    }
    SessionType::Unknown
}

fn detect_init_system() -> String {
    if Path::new("/run/systemd/system").is_dir() {
        return "systemd".to_string();
    }
    if Path::new("/run/openrc").is_dir() {
        return "openrc".to_string();
    }
    if let Ok(comm) = fs::read_to_string("/proc/1/comm") {
        let trimmed = comm.trim();
        if !trimmed.is_empty() {
            return match trimmed {
                "systemd" => "systemd".to_string(),
                "openrc-init" => "openrc".to_string(),
                "runit" => "runit".to_string(),
                "s6-svscan" => "s6".to_string(),
                "init" => "sysvinit".to_string(),
                other => other.to_string(),
            };
        }
    }
    "unknown".to_string()
}

fn detect_package_managers() -> Vec<String> {
    const CANDIDATES: &[&str] = &[
        "pacman",
        "paru",
        "yay",
        "apt",
        "dnf",
        "zypper",
        "flatpak",
        "snap",
        "nix",
        "apk",
        "xbps-install",
        "emerge",
    ];

    let mut found = Vec::new();
    for &tool in CANDIDATES {
        if which_in_path(tool).is_some() {
            found.push(tool.to_string());
        } else if tool == "apt" && which_in_path("apt-get").is_some() {
            found.push("apt-get".to_string());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cachyos_and_ubuntu_os_release() {
        let cachy = r#"
NAME="CachyOS Linux"
PRETTY_NAME="CachyOS"
ID=cachyos
ID_LIKE=arch
BUILD_ID=rolling
"#;
        let info = parse_os_release(cachy);
        assert_eq!(info.distro_name, "CachyOS");
        assert_eq!(info.distro_id, "cachyos");
        assert_eq!(info.distro_id_like.as_deref(), Some("arch"));
        assert_eq!(info.distro_version, "rolling");

        let ubuntu = r#"
PRETTY_NAME="Ubuntu 24.04.1 LTS"
NAME="Ubuntu"
VERSION_ID="24.04"
VERSION="24.04.1 LTS (Noble Numbat)"
ID=ubuntu
ID_LIKE=debian
"#;
        let info = parse_os_release(ubuntu);
        assert_eq!(info.distro_name, "Ubuntu 24.04.1 LTS");
        assert_eq!(info.distro_id, "ubuntu");
        assert_eq!(info.distro_version, "24.04.1 LTS (Noble Numbat)");
    }

    #[test]
    fn parses_multi_core_smt_cpuinfo() {
        let fixture = "\
processor\t: 0
model name\t: AMD Ryzen 5 7500F 6-Core Processor
physical id\t: 0
core id\t\t: 0
cpu cores\t: 2

processor\t: 1
model name\t: AMD Ryzen 5 7500F 6-Core Processor
physical id\t: 0
core id\t\t: 0
cpu cores\t: 2

processor\t: 2
model name\t: AMD Ryzen 5 7500F 6-Core Processor
physical id\t: 0
core id\t\t: 1
cpu cores\t: 2

processor\t: 3
model name\t: AMD Ryzen 5 7500F 6-Core Processor
physical id\t: 0
core id\t\t: 1
cpu cores\t: 2
";
        let spec = parse_cpuinfo(fixture);
        assert_eq!(spec.model, "AMD Ryzen 5 7500F 6-Core Processor");
        assert_eq!(spec.physical_cores, 2);
        assert_eq!(spec.logical_cores, 4);
    }

    #[test]
    fn detects_wayland_x11_and_desktop() {
        assert_eq!(
            detect_session_type(Some("wayland"), None, Some(":0")),
            SessionType::Wayland
        );
        assert_eq!(
            detect_session_type(None, Some("wayland-0"), Some(":0")),
            SessionType::Wayland
        );
        assert_eq!(
            detect_session_type(None, None, Some(":0")),
            SessionType::X11
        );
        assert_eq!(detect_session_type(None, None, None), SessionType::Unknown);
        assert_eq!(
            detect_desktop_environment(Some("KDE"), Some("plasma"), None),
            "KDE"
        );
    }

    #[test]
    fn live_host_info_smoke_test() {
        let host = get_host_info().expect("get_host_info must succeed on Linux");
        assert!(!host.hostname.is_empty());
        assert!(!host.distro_name.is_empty());
        assert!(!host.kernel_version.is_empty());
        assert!(host.cpu_cores_logical >= 1);
        assert!(host.cpu_cores_physical >= 1);
        assert!(host.cpu_cores_logical >= host.cpu_cores_physical);
        assert!(host.total_memory_bytes > 0);
        // DMI may be None in restricted containers; calling it must never panic.
        let dmi = read_dmi_hardware_info();
        println!(
            "[LIVE HOST] hostname={} distro={} ({} / {}) kernel={} arch={} de={} session={:?} init={} cpu='{}' ({}P/{}L) ram={} MiB pkg_mgrs={:?} dmi={:?}",
            host.hostname,
            host.distro_name,
            host.distro_id,
            host.distro_version,
            host.kernel_version,
            host.architecture,
            host.desktop_environment,
            host.session_type,
            host.init_system,
            host.cpu_model,
            host.cpu_cores_physical,
            host.cpu_cores_logical,
            host.total_memory_bytes / (1024 * 1024),
            host.package_managers_detected,
            dmi,
        );
    }
}
