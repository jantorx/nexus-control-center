//! Linux Network Center: `/sys/class/net`, `/proc/net/dev`, `ip` JSON/plain address & route
//! inspection, `/etc/resolv.conf` DNS parsing, `ss` / `/proc/net/*` socket inspection, and
//! safe bounded `ping` / DNS diagnostics.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::net::{Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::path::Path;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::error::{NexusError, NexusResult};
use crate::models::{
    NetworkDiagnosticKind, NetworkDiagnosticResult, NetworkInterfaceDetail, NetworkInterfaceKind,
    NetworkOverview, SocketConnection, SocketProtocol,
};
use crate::security::validate_host_target;

use super::metrics::collect_network_metrics;
use super::{read_hostname, run_command_bounded, which_in_path, DEFAULT_MAX_OUTPUT_BYTES};

// ============================================================================
// Network Overview (`/sys/class/net`, `ip`, `/etc/resolv.conf`, `nmcli`)
// ============================================================================

/// Collect comprehensive Linux network interface, route, DNS, and socket summary.
pub fn get_network_overview() -> NexusResult<NetworkOverview> {
    let hostname = read_hostname();
    let dns_servers = read_dns_servers();
    let (default_gateway, primary_interface) = read_default_route();
    let ip_addrs = read_interface_addresses();
    let wifi_info = read_active_wifi_info();

    let net_rates: HashMap<String, _> = collect_network_metrics(true)
        .into_iter()
        .map(|m| (m.name.clone(), m))
        .collect();

    let mut iface_names: BTreeSet<String> = BTreeSet::new();
    if let Ok(entries) = fs::read_dir("/sys/class/net") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.is_empty() {
                iface_names.insert(name);
            }
        }
    }
    for name in ip_addrs.keys() {
        iface_names.insert(name.clone());
    }

    let mut interfaces = Vec::with_capacity(iface_names.len());
    for name in iface_names {
        let sys_dir = Path::new("/sys/class/net").join(&name);
        let oper_state = read_trimmed(&sys_dir.join("operstate"))
            .unwrap_or_else(|| "unknown".to_string());

        let (ipv4_addresses, ipv6_addresses) = ip_addrs
            .get(&name)
            .cloned()
            .unwrap_or_else(|| (Vec::new(), Vec::new()));

        let is_up = oper_state.eq_ignore_ascii_case("up")
            || (name == "lo" && (!ipv4_addresses.is_empty() || !ipv6_addresses.is_empty()));

        let mac_address = read_trimmed(&sys_dir.join("address"))
            .filter(|m| m != "00:00:00:00:00:00");
        let mtu = read_trimmed(&sys_dir.join("mtu")).and_then(|s| s.parse::<u32>().ok());
        let speed_mbps = read_trimmed(&sys_dir.join("speed"))
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|&sp| sp > 0)
            .map(|sp| sp as u32);
        let driver = fs::read_link(sys_dir.join("device/driver"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));

        let kind = classify_interface(&name, &sys_dir);

        let (rx_bytes, tx_bytes, rx_bytes_per_sec, tx_bytes_per_sec) =
            if let Some(m) = net_rates.get(&name) {
                (
                    m.rx_total_bytes,
                    m.tx_total_bytes,
                    m.rx_bytes_per_sec,
                    m.tx_bytes_per_sec,
                )
            } else {
                let rx = read_trimmed(&sys_dir.join("statistics/rx_bytes"))
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
                let tx = read_trimmed(&sys_dir.join("statistics/tx_bytes"))
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
                (rx, tx, 0, 0)
            };

        let (wireless_ssid, signal_percent) = if kind == NetworkInterfaceKind::Wifi {
            wifi_info.get(&name).cloned().unwrap_or((None, None))
        } else {
            (None, None)
        };

        interfaces.push(NetworkInterfaceDetail {
            name,
            kind,
            mac_address,
            oper_state,
            is_up,
            mtu,
            speed_mbps,
            ipv4_addresses,
            ipv6_addresses,
            rx_bytes,
            tx_bytes,
            rx_bytes_per_sec,
            tx_bytes_per_sec,
            driver,
            wireless_ssid,
            signal_percent,
        });
    }

    // Sort: primary interface first, then non-loopback up interfaces, then rest alphabetically.
    interfaces.sort_by(|a, b| {
        let a_primary = primary_interface.as_deref() == Some(a.name.as_str());
        let b_primary = primary_interface.as_deref() == Some(b.name.as_str());
        b_primary
            .cmp(&a_primary)
            .then_with(|| (a.kind == NetworkInterfaceKind::Loopback).cmp(&(b.kind == NetworkInterfaceKind::Loopback)))
            .then_with(|| b.is_up.cmp(&a.is_up))
            .then_with(|| a.name.cmp(&b.name))
    });

    let connectivity_state = if default_gateway.is_some()
        && primary_interface
            .as_deref()
            .and_then(|p| interfaces.iter().find(|i| i.name == p))
            .is_some_and(|i| i.is_up)
    {
        "connected".to_string()
    } else if interfaces.iter().any(|i| {
        i.kind != NetworkInterfaceKind::Loopback
            && i.is_up
            && (!i.ipv4_addresses.is_empty() || !i.ipv6_addresses.is_empty())
    }) {
        "local".to_string()
    } else {
        "disconnected".to_string()
    };

    let connections = list_network_connections(None).unwrap_or_default();
    let listening_ports_count = connections
        .iter()
        .filter(|c| is_listening_socket(c))
        .count() as u32;
    let active_connections_count = connections
        .iter()
        .filter(|c| c.state == "ESTAB" || c.state == "ESTABLISHED")
        .count() as u32;

    Ok(NetworkOverview {
        hostname,
        primary_interface,
        connectivity_state,
        dns_servers,
        default_gateway,
        interfaces,
        active_connections_count,
        listening_ports_count,
    })
}

fn classify_interface(name: &str, sys_dir: &Path) -> NetworkInterfaceKind {
    let iface_type = read_trimmed(&sys_dir.join("type")).and_then(|s| s.parse::<u32>().ok());
    if name == "lo" || iface_type == Some(772) {
        return NetworkInterfaceKind::Loopback;
    }
    if sys_dir.join("wireless").exists()
        || sys_dir.join("phy80211").exists()
        || name.starts_with("wl")
    {
        return NetworkInterfaceKind::Wifi;
    }
    if sys_dir.join("bridge").exists()
        || name.starts_with("br-")
        || name.starts_with("virbr")
        || name.starts_with("docker")
        || name.starts_with("podman")
    {
        return NetworkInterfaceKind::Bridge;
    }
    if name.starts_with("tun")
        || name.starts_with("tap")
        || name.starts_with("wg")
        || name.starts_with("tailscale")
        || name.starts_with("zt")
        || name.starts_with("ppp")
        || name.starts_with("proton")
        || name.starts_with("mullvad")
    {
        return NetworkInterfaceKind::Vpn;
    }
    if name.starts_with("veth")
        || name.starts_with("vnet")
        || name.starts_with("dummy")
        || name.starts_with("sit")
        || name.starts_with("gre")
    {
        return NetworkInterfaceKind::Virtual;
    }
    if sys_dir.join("device").exists() && iface_type == Some(1) {
        return NetworkInterfaceKind::Ethernet;
    }
    if fs::read_link(sys_dir)
        .ok()
        .is_some_and(|p| p.to_string_lossy().contains("/virtual/"))
    {
        return NetworkInterfaceKind::Virtual;
    }
    if iface_type == Some(1) {
        NetworkInterfaceKind::Ethernet
    } else {
        NetworkInterfaceKind::Unknown
    }
}

/// Parse `/etc/resolv.conf` `nameserver` entries cleanly.
pub fn parse_resolv_conf(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        if parts.next() == Some("nameserver") {
            if let Some(ip) = parts.next() {
                if seen.insert(ip.to_string()) {
                    out.push(ip.to_string());
                }
            }
        }
    }
    out
}

fn read_dns_servers() -> Vec<String> {
    fs::read_to_string("/etc/resolv.conf")
        .map(|s| parse_resolv_conf(&s))
        .unwrap_or_default()
}

#[derive(Debug, Deserialize)]
struct IpJsonLink {
    ifname: String,
    #[serde(default)]
    addr_info: Vec<IpJsonAddr>,
}

#[derive(Debug, Deserialize)]
struct IpJsonAddr {
    family: String,
    local: String,
    prefixlen: Option<u32>,
}

fn read_interface_addresses() -> HashMap<String, (Vec<String>, Vec<String>)> {
    if which_in_path("ip").is_some() {
        if let Ok(out) = run_command_bounded(
            "ip",
            &["-j", "addr", "show"],
            Duration::from_secs(5),
            DEFAULT_MAX_OUTPUT_BYTES,
        ) {
            if out.exit_code == Some(0) {
                if let Ok(links) = serde_json::from_str::<Vec<IpJsonLink>>(&out.stdout) {
                    let mut map = HashMap::new();
                    for link in links {
                        let mut v4 = Vec::new();
                        let mut v6 = Vec::new();
                        for a in link.addr_info {
                            let formatted = match a.prefixlen {
                                Some(p) => format!("{}/{p}", a.local),
                                None => a.local,
                            };
                            match a.family.as_str() {
                                "inet" => v4.push(formatted),
                                "inet6" => v6.push(formatted),
                                _ => {}
                            }
                        }
                        map.insert(link.ifname, (v4, v6));
                    }
                    return map;
                }
            }
        }

        // Plain-text fallback when `ip -j` is unavailable.
        if let Ok(out) = run_command_bounded(
            "ip",
            &["addr", "show"],
            Duration::from_secs(5),
            DEFAULT_MAX_OUTPUT_BYTES,
        ) {
            if out.exit_code == Some(0) {
                return parse_ip_addr_plain(&out.stdout);
            }
        }
    }
    HashMap::new()
}

fn parse_ip_addr_plain(stdout: &str) -> HashMap<String, (Vec<String>, Vec<String>)> {
    let mut map: HashMap<String, (Vec<String>, Vec<String>)> = HashMap::new();
    let mut current_iface: Option<String> = None;

    for line in stdout.lines() {
        if !line.starts_with(' ') && !line.starts_with('\t') {
            // `2: enp8s0: <BROADCAST,...>`
            let mut parts = line.split(':');
            let _idx = parts.next();
            if let Some(name) = parts.next() {
                let clean = name.trim().split('@').next().unwrap_or("").to_string();
                if !clean.is_empty() {
                    map.entry(clean.clone()).or_default();
                    current_iface = Some(clean);
                }
            }
        } else if let Some(ref iface) = current_iface {
            let trimmed = line.trim();
            let mut parts = trimmed.split_whitespace();
            match (parts.next(), parts.next()) {
                (Some("inet"), Some(addr)) => {
                    map.entry(iface.clone()).or_default().0.push(addr.to_string());
                }
                (Some("inet6"), Some(addr)) => {
                    map.entry(iface.clone()).or_default().1.push(addr.to_string());
                }
                _ => {}
            }
        }
    }
    map
}

#[derive(Debug, Deserialize)]
struct IpJsonRoute {
    dst: Option<String>,
    gateway: Option<String>,
    dev: Option<String>,
}

fn read_default_route() -> (Option<String>, Option<String>) {
    if which_in_path("ip").is_some() {
        if let Ok(out) = run_command_bounded(
            "ip",
            &["-j", "route", "show", "default"],
            Duration::from_secs(5),
            DEFAULT_MAX_OUTPUT_BYTES,
        ) {
            if out.exit_code == Some(0) {
                if let Ok(routes) = serde_json::from_str::<Vec<IpJsonRoute>>(&out.stdout) {
                    if let Some(r) = routes
                        .into_iter()
                        .find(|r| r.dst.as_deref().unwrap_or("default") == "default")
                    {
                        return (r.gateway, r.dev);
                    }
                }
            }
        }

        if let Ok(out) = run_command_bounded(
            "ip",
            &["route", "show", "default"],
            Duration::from_secs(5),
            DEFAULT_MAX_OUTPUT_BYTES,
        ) {
            if out.exit_code == Some(0) {
                if let Some(line) = out.stdout.lines().next() {
                    let tokens: Vec<&str> = line.split_whitespace().collect();
                    let gw = tokens
                        .windows(2)
                        .find(|w| w[0] == "via")
                        .map(|w| w[1].to_string());
                    let dev = tokens
                        .windows(2)
                        .find(|w| w[0] == "dev")
                        .map(|w| w[1].to_string());
                    if gw.is_some() || dev.is_some() {
                        return (gw, dev);
                    }
                }
            }
        }
    }

    // Fallback to `/proc/net/route`.
    if let Ok(content) = fs::read_to_string("/proc/net/route") {
        for line in content.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 3 && cols[1] == "00000000" {
                if let Ok(hex_gw) = u32::from_str_radix(cols[2], 16) {
                    let gw_ip = Ipv4Addr::from(hex_gw.to_ne_bytes());
                    return (Some(gw_ip.to_string()), Some(cols[0].to_string()));
                }
            }
        }
    }

    (None, None)
}

/// Query ONLY active SSID and signal % via read-only `nmcli` (NEVER touches secrets/PSKs),
/// with `/proc/net/wireless` fallback for link quality when `nmcli` is absent.
fn read_active_wifi_info() -> HashMap<String, (Option<String>, Option<u8>)> {
    let mut map: HashMap<String, (Option<String>, Option<u8>)> = HashMap::new();

    if let Ok(wireless_raw) = fs::read_to_string("/proc/net/wireless") {
        for (iface, sig) in parse_proc_net_wireless(&wireless_raw) {
            map.insert(iface, (None, Some(sig)));
        }
    }

    if which_in_path("nmcli").is_none() {
        return map;
    }

    let Ok(out) = run_command_bounded(
        "nmcli",
        &["-t", "-f", "ACTIVE,DEVICE,SSID,SIGNAL", "dev", "wifi"],
        Duration::from_secs(4),
        DEFAULT_MAX_OUTPUT_BYTES,
    ) else {
        return map;
    };
    if out.exit_code != Some(0) {
        return map;
    }

    for line in out.stdout.lines() {
        // `yes:wlan0:MyNetwork:78` (escaped `:` as `\:` in SSID)
        if !line.starts_with("yes:") {
            continue;
        }
        let rest = &line["yes:".len()..];
        let Some((device, after_dev)) = rest.split_once(':') else {
            continue;
        };
        let Some((raw_ssid, sig_str)) = after_dev.rsplit_once(':') else {
            continue;
        };
        let ssid = raw_ssid.replace("\\:", ":");
        let signal = sig_str.trim().parse::<u8>().ok().map(|s| s.min(100));
        let entry = map.entry(device.to_string()).or_insert((None, None));
        if !ssid.is_empty() {
            entry.0 = Some(ssid);
        }
        if signal.is_some() {
            entry.1 = signal;
        }
    }

    map
}

fn parse_proc_net_wireless(content: &str) -> HashMap<String, u8> {
    let mut map = HashMap::new();
    for line in content.lines().skip(2) {
        let Some((raw_iface, rest)) = line.split_once(':') else {
            continue;
        };
        let iface = raw_iface.trim();
        let cols: Vec<&str> = rest.split_whitespace().collect();
        if iface.is_empty() || cols.len() < 2 {
            continue;
        }
        if let Ok(link) = cols[1].trim_end_matches('.').parse::<f64>() {
            let pct = ((link / 70.0) * 100.0).round().clamp(0.0, 100.0) as u8;
            map.insert(iface.to_string(), pct);
        }
    }
    map
}

// ============================================================================
// Active Sockets (`ss -tunapH` with `/proc/net/*` Fallback)
// ============================================================================

/// List active TCP/UDP network sockets and owning processes (where readable).
pub fn list_network_connections(listening_only: Option<bool>) -> NexusResult<Vec<SocketConnection>> {
    let mut connections = if which_in_path("ss").is_some() {
        match run_command_bounded(
            "ss",
            &["-tunapH"],
            Duration::from_secs(6),
            DEFAULT_MAX_OUTPUT_BYTES,
        ) {
            Ok(out) if out.exit_code == Some(0) => parse_ss_output(&out.stdout),
            _ => read_proc_net_sockets(),
        }
    } else {
        read_proc_net_sockets()
    };

    if listening_only == Some(true) {
        connections.retain(is_listening_socket);
    }

    connections.sort_by(|a, b| {
        a.local_port
            .cmp(&b.local_port)
            .then_with(|| a.local_address.cmp(&b.local_address))
    });

    Ok(connections)
}

fn is_listening_socket(c: &SocketConnection) -> bool {
    c.state.eq_ignore_ascii_case("LISTEN")
        || (matches!(c.protocol, SocketProtocol::Udp | SocketProtocol::Udp6)
            && c.state.eq_ignore_ascii_case("UNCONN")
            && c.remote_port == 0)
}

/// Pure parser for `ss -tunapH` output.
pub fn parse_ss_output(stdout: &str) -> Vec<SocketConnection> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.len() < 6 {
            continue;
        }
        let netid = cols[0];
        let state = cols[1].to_string();
        let (local_address, local_port, is_v6_local) = split_ss_endpoint(cols[4]);
        let (remote_address, remote_port, is_v6_remote) = split_ss_endpoint(cols[5]);

        let is_v6 = is_v6_local || is_v6_remote;
        let protocol = match (netid, is_v6) {
            ("tcp", false) => SocketProtocol::Tcp,
            ("tcp", true) => SocketProtocol::Tcp6,
            ("udp", false) => SocketProtocol::Udp,
            ("udp", true) => SocketProtocol::Udp6,
            _ => continue,
        };

        let proc_col = if cols.len() > 6 {
            cols[6..].join(" ")
        } else {
            String::new()
        };
        let (process_name, pid) = parse_ss_users_field(&proc_col);

        out.push(SocketConnection {
            protocol,
            local_address,
            local_port,
            remote_address,
            remote_port,
            state,
            pid,
            process_name,
            inode: 0,
        });
    }
    out
}

fn split_ss_endpoint(endpoint: &str) -> (String, u16, bool) {
    // Handle `[::1]:8080`, `[fe80::1%eth0]:5353`, `*:22`, `127.0.0.1:53`, `0.0.0.0%enp8s0:68`
    if let Some(bracket_end) = endpoint.rfind("]:") {
        let raw_addr = &endpoint[1..bracket_end];
        let addr = raw_addr.split('%').next().unwrap_or(raw_addr).to_string();
        let port = endpoint[bracket_end + 2..].parse::<u16>().unwrap_or(0);
        return (addr, port, true);
    }

    if let Some(colon) = endpoint.rfind(':') {
        let raw_addr = &endpoint[..colon];
        let addr = raw_addr.split('%').next().unwrap_or(raw_addr).to_string();
        let port_str = &endpoint[colon + 1..];
        let port = if port_str == "*" {
            0
        } else {
            port_str.parse::<u16>().unwrap_or(0)
        };
        let is_v6 = addr.contains(':');
        return (addr, port, is_v6);
    }

    (endpoint.to_string(), 0, endpoint.contains(':'))
}

fn parse_ss_users_field(field: &str) -> (Option<String>, Option<i32>) {
    // Format: `users:(("sshd",pid=1234,fd=3))`
    let Some(start) = field.find("users:((") else {
        return (None, None);
    };
    let rest = &field[start + "users:((".len()..];
    let name = if let Some(after_q) = rest.strip_prefix('"') {
        after_q.split('"').next().map(ToString::to_string)
    } else {
        None
    };

    let pid = rest.find("pid=").and_then(|idx| {
        let after = &rest[idx + 4..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse::<i32>().ok()
    });

    (name, pid)
}

fn read_proc_net_sockets() -> Vec<SocketConnection> {
    let inode_map = build_socket_inode_pid_map();
    let mut out = Vec::new();

    for (path, proto, is_v6) in [
        ("/proc/net/tcp", SocketProtocol::Tcp, false),
        ("/proc/net/tcp6", SocketProtocol::Tcp6, true),
        ("/proc/net/udp", SocketProtocol::Udp, false),
        ("/proc/net/udp6", SocketProtocol::Udp6, true),
    ] {
        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        for line in content.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 10 {
                continue;
            }
            let (local_address, local_port) = decode_proc_net_addr(cols[1], is_v6);
            let (remote_address, remote_port) = decode_proc_net_addr(cols[2], is_v6);
            let state = decode_proc_socket_state(cols[3], proto);
            let inode = cols[9].parse::<u64>().unwrap_or(0);
            let (pid, process_name) = inode_map
                .get(&inode)
                .cloned()
                .map(|(p, n)| (Some(p), Some(n)))
                .unwrap_or((None, None));

            out.push(SocketConnection {
                protocol: proto,
                local_address,
                local_port,
                remote_address,
                remote_port,
                state,
                pid,
                process_name,
                inode,
            });
        }
    }

    out
}

fn decode_proc_net_addr(hex_pair: &str, is_v6: bool) -> (String, u16) {
    let Some((ip_hex, port_hex)) = hex_pair.split_once(':') else {
        return ("0.0.0.0".to_string(), 0);
    };
    let port = u16::from_str_radix(port_hex, 16).unwrap_or(0);
    if !is_v6 {
        let raw = u32::from_str_radix(ip_hex, 16).unwrap_or(0);
        let ip = Ipv4Addr::from(raw.to_ne_bytes());
        (ip.to_string(), port)
    } else if ip_hex.len() == 32 {
        let mut bytes = [0u8; 16];
        for i in 0..4 {
            let chunk = &ip_hex[i * 8..(i + 1) * 8];
            let word = u32::from_str_radix(chunk, 16).unwrap_or(0);
            bytes[i * 4..(i + 1) * 4].copy_from_slice(&word.to_ne_bytes());
        }
        (Ipv6Addr::from(bytes).to_string(), port)
    } else {
        ("::".to_string(), port)
    }
}

fn decode_proc_socket_state(hex_state: &str, proto: SocketProtocol) -> String {
    match hex_state {
        "01" => "ESTAB".to_string(),
        "02" => "SYN-SENT".to_string(),
        "03" => "SYN-RECV".to_string(),
        "04" => "FIN-WAIT-1".to_string(),
        "05" => "FIN-WAIT-2".to_string(),
        "06" => "TIME-WAIT".to_string(),
        "07" => match proto {
            SocketProtocol::Udp | SocketProtocol::Udp6 => "UNCONN".to_string(),
            _ => "CLOSE".to_string(),
        },
        "08" => "CLOSE-WAIT".to_string(),
        "09" => "LAST-ACK".to_string(),
        "0A" => "LISTEN".to_string(),
        "0B" => "CLOSING".to_string(),
        other => other.to_string(),
    }
}

fn build_socket_inode_pid_map() -> HashMap<u64, (i32, String)> {
    let mut map = HashMap::new();
    let Ok(entries) = fs::read_dir("/proc") else {
        return map;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else { continue };
        let Ok(pid) = s.parse::<i32>() else { continue };
        let Ok(fds) = fs::read_dir(entry.path().join("fd")) else {
            continue;
        };
        let mut comm: Option<String> = None;
        for fd in fds.flatten() {
            if let Ok(link) = fs::read_link(fd.path()) {
                let target = link.to_string_lossy();
                if let Some(inode_str) = target
                    .strip_prefix("socket:[")
                    .and_then(|t| t.strip_suffix(']'))
                {
                    if let Ok(inode) = inode_str.parse::<u64>() {
                        let proc_name = comm.get_or_insert_with(|| {
                            fs::read_to_string(entry.path().join("comm"))
                                .map(|c| c.trim().to_string())
                                .unwrap_or_default()
                        });
                        map.entry(inode).or_insert_with(|| (pid, proc_name.clone()));
                    }
                }
            }
        }
    }
    map
}

// ============================================================================
// Safe Bounded Network Diagnostics (`ping` / DNS)
// ============================================================================

/// Run a strictly validated, bounded network diagnostic (`Ping` or `Dns`).
pub fn run_network_diagnostic(
    kind: NetworkDiagnosticKind,
    target: String,
) -> NexusResult<NetworkDiagnosticResult> {
    let clean_target = target.trim().to_string();
    validate_host_target(&clean_target)?;

    match kind {
        NetworkDiagnosticKind::Ping => run_ping_diagnostic(&clean_target),
        NetworkDiagnosticKind::Dns => run_dns_diagnostic(&clean_target),
    }
}

fn run_ping_diagnostic(target: &str) -> NexusResult<NetworkDiagnosticResult> {
    if which_in_path("ping").is_none() {
        return Err(NexusError::not_found(
            "`ping` binary is not installed on this host",
        ));
    }

    let out = run_command_bounded(
        "ping",
        &["-c", "4", "-W", "2", "--", target],
        Duration::from_secs(15),
        DEFAULT_MAX_OUTPUT_BYTES,
    )?;

    let mut output_lines: Vec<String> = out
        .stdout
        .lines()
        .chain(out.stderr.lines())
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .map(ToString::to_string)
        .collect();
    if output_lines.len() > 64 {
        output_lines.truncate(64);
    }

    let (resolved_ips, latency_ms) = parse_ping_summary(&out.stdout);
    let success = out.exit_code == Some(0);
    let error_message = if success {
        None
    } else {
        let stderr = out.stderr.trim();
        if !stderr.is_empty() {
            Some(stderr.to_string())
        } else {
            Some(format!("Ping to '{target}' failed (100% packet loss or host unreachable)"))
        }
    };

    Ok(NetworkDiagnosticResult {
        kind: NetworkDiagnosticKind::Ping,
        target: target.to_string(),
        success,
        latency_ms,
        resolved_ips,
        output_lines,
        error_message,
    })
}

/// Pure parser extracting resolved IP and average RTT (ms) from standard `iputils` ping output.
pub fn parse_ping_summary(stdout: &str) -> (Vec<String>, Option<f64>) {
    let mut resolved_ips = Vec::new();
    let mut avg_rtt: Option<f64> = None;
    let mut sample_times = Vec::new();

    for line in stdout.lines() {
        if line.starts_with("PING ") {
            if let (Some(open), Some(close)) = (line.find('('), line.find(')')) {
                if close > open {
                    let ip = line[open + 1..close].trim();
                    if !ip.is_empty() && !resolved_ips.iter().any(|x| x == ip) {
                        resolved_ips.push(ip.to_string());
                    }
                }
            }
        }
        if let Some(idx) = line.find("time=") {
            let after = &line[idx + 5..];
            if let Some(num) = after.split_whitespace().next() {
                if let Ok(ms) = num.parse::<f64>() {
                    sample_times.push(ms);
                }
            }
        }
        // `rtt min/avg/max/mdev = 11.234/12.500/14.100/1.050 ms`
        if line.contains("min/avg/max") {
            if let Some((_, rhs)) = line.split_once('=') {
                let stats = rhs.split_whitespace().next().unwrap_or("");
                let parts: Vec<&str> = stats.split('/').collect();
                if parts.len() >= 2 {
                    if let Ok(avg) = parts[1].parse::<f64>() {
                        avg_rtt = Some((avg * 100.0).round() / 100.0);
                    }
                }
            }
        }
    }

    if avg_rtt.is_none() && !sample_times.is_empty() {
        let avg = sample_times.iter().sum::<f64>() / sample_times.len() as f64;
        avg_rtt = Some((avg * 100.0).round() / 100.0);
    }

    (resolved_ips, avg_rtt)
}

fn run_dns_diagnostic(target: &str) -> NexusResult<NetworkDiagnosticResult> {
    let start = Instant::now();

    if which_in_path("getent").is_some() {
        let out = run_command_bounded(
            "getent",
            &["ahosts", "--", target],
            Duration::from_secs(8),
            DEFAULT_MAX_OUTPUT_BYTES,
        )?;
        let elapsed_ms = (start.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;

        let mut resolved_ips = Vec::new();
        let mut seen = HashSet::new();
        let mut output_lines = Vec::new();
        for line in out.stdout.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            output_lines.push(trimmed.to_string());
            if let Some(ip) = trimmed.split_whitespace().next() {
                if seen.insert(ip.to_string()) {
                    resolved_ips.push(ip.to_string());
                }
            }
        }

        let success = out.exit_code == Some(0) && !resolved_ips.is_empty();
        let error_message = if success {
            None
        } else {
            let stderr = out.stderr.trim();
            Some(if stderr.is_empty() {
                format!("Could not resolve host '{target}'")
            } else {
                stderr.to_string()
            })
        };

        return Ok(NetworkDiagnosticResult {
            kind: NetworkDiagnosticKind::Dns,
            target: target.to_string(),
            success,
            latency_ms: Some(elapsed_ms),
            resolved_ips,
            output_lines,
            error_message,
        });
    }

    // Pure-Rust fallback if `getent` is not installed.
    match (target, 0u16).to_socket_addrs() {
        Ok(addrs) => {
            let elapsed_ms = (start.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
            let mut resolved_ips = Vec::new();
            let mut seen = HashSet::new();
            for addr in addrs {
                let ip = addr.ip().to_string();
                if seen.insert(ip.clone()) {
                    resolved_ips.push(ip);
                }
            }
            let output_lines = resolved_ips
                .iter()
                .map(|ip| format!("{target} -> {ip}"))
                .collect();
            Ok(NetworkDiagnosticResult {
                kind: NetworkDiagnosticKind::Dns,
                target: target.to_string(),
                success: !resolved_ips.is_empty(),
                latency_ms: Some(elapsed_ms),
                resolved_ips,
                output_lines,
                error_message: None,
            })
        }
        Err(err) => {
            let elapsed_ms = (start.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
            Ok(NetworkDiagnosticResult {
                kind: NetworkDiagnosticKind::Dns,
                target: target.to_string(),
                success: false,
                latency_ms: Some(elapsed_ms),
                resolved_ips: Vec::new(),
                output_lines: Vec::new(),
                error_message: Some(err.to_string()),
            })
        }
    }
}

fn read_trimmed(path: &Path) -> Option<String> {
    let s = fs::read_to_string(path).ok()?;
    let trimmed = s.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ss_output_v4_v6_and_process_info() {
        let fixture = "\
tcp   LISTEN 0      4096   127.0.0.1:5432      0.0.0.0:*          users:((\"postgres\",pid=910,fd=6))
tcp   ESTAB  0      0      [2001:db8::2]:44312 [2001:db8::9]:443  users:((\"firefox\",pid=3210,fd=88))
udp   UNCONN 0      0      0.0.0.0%enp8s0:68   0.0.0.0:*
udp   UNCONN 0      0      [::]:5353           [::]:*             users:((\"avahi-daemon\",pid=512,fd=13))
";
        let conns = parse_ss_output(fixture);
        assert_eq!(conns.len(), 4);

        assert_eq!(conns[0].protocol, SocketProtocol::Tcp);
        assert_eq!(conns[0].state, "LISTEN");
        assert_eq!(conns[0].local_address, "127.0.0.1");
        assert_eq!(conns[0].local_port, 5432);
        assert_eq!(conns[0].pid, Some(910));
        assert_eq!(conns[0].process_name.as_deref(), Some("postgres"));

        assert_eq!(conns[1].protocol, SocketProtocol::Tcp6);
        assert_eq!(conns[1].local_address, "2001:db8::2");
        assert_eq!(conns[1].remote_port, 443);
        assert_eq!(conns[1].process_name.as_deref(), Some("firefox"));

        assert_eq!(conns[2].protocol, SocketProtocol::Udp);
        assert_eq!(conns[2].local_address, "0.0.0.0");
        assert_eq!(conns[2].local_port, 68);
        assert_eq!(conns[2].pid, None);

        assert_eq!(conns[3].protocol, SocketProtocol::Udp6);
        assert_eq!(conns[3].local_port, 5353);
    }

    #[test]
    fn parses_resolv_conf_and_ping_summary() {
        let resolv = "\
# Generated by NetworkManager
search home.arpa
nameserver 1.1.1.1
nameserver 9.9.9.9
nameserver 1.1.1.1
";
        assert_eq!(parse_resolv_conf(resolv), vec!["1.1.1.1", "9.9.9.9"]);

        let ping_out = "\
PING archlinux.org (95.217.163.246) 56(84) bytes of data.
64 bytes from archlinux.org (95.217.163.246): icmp_seq=1 ttl=56 time=22.4 ms
64 bytes from archlinux.org (95.217.163.246): icmp_seq=2 ttl=56 time=23.6 ms
--- archlinux.org ping statistics ---
2 packets transmitted, 2 received, 0% packet loss, time 1001ms
rtt min/avg/max/mdev = 22.400/23.000/23.600/0.600 ms
";
        let (ips, avg) = parse_ping_summary(ping_out);
        assert_eq!(ips, vec!["95.217.163.246"]);
        assert_eq!(avg, Some(23.0));
    }

    #[test]
    fn rejects_flag_and_shell_injection_in_diagnostic_target() {
        assert!(run_network_diagnostic(NetworkDiagnosticKind::Ping, "-f 127.0.0.1".into()).is_err());
        assert!(
            run_network_diagnostic(NetworkDiagnosticKind::Dns, "localhost; cat /etc/passwd".into())
                .is_err()
        );
        assert!(run_network_diagnostic(NetworkDiagnosticKind::Ping, "$(id)".into()).is_err());
    }

    #[test]
    fn parses_plain_ip_addr_and_proc_net_hex_addrs() {
        let plain = "\
1: lo: <LOOPBACK,UP,LOWER_UP> mtu 65536
    inet 127.0.0.1/8 scope host lo
    inet6 ::1/128 scope host
2: enp8s0: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500
    inet 192.168.1.42/24 brd 192.168.1.255 scope global enp8s0
    inet6 fe80::1/64 scope link
";
        let map = parse_ip_addr_plain(plain);
        assert_eq!(map["lo"].0, vec!["127.0.0.1/8"]);
        assert_eq!(map["enp8s0"].0, vec!["192.168.1.42/24"]);
        assert_eq!(map["enp8s0"].1, vec!["fe80::1/64"]);

        let (ip4, port4) = decode_proc_net_addr("0100007F:1538", false);
        assert_eq!(ip4, "127.0.0.1");
        assert_eq!(port4, 5432);
        assert_eq!(decode_proc_socket_state("0A", SocketProtocol::Tcp), "LISTEN");
        assert_eq!(decode_proc_socket_state("01", SocketProtocol::Tcp), "ESTAB");

        let wireless = "\
Inter-| sta-|   Quality        |   Discarded packets               | Missed | WE
 face | tus | link level noise |  nwid  crypt   frag  retry   misc | beacon | 22
 wlan0: 0000   56.  -54.  -256        0      0      0      0      0        0
";
        let wmap = parse_proc_net_wireless(wireless);
        assert_eq!(wmap.get("wlan0"), Some(&80));
    }

    #[test]
    fn live_network_overview_and_localhost_dns_smoke_test() {
        let overview = get_network_overview().expect("get_network_overview");
        assert!(!overview.hostname.is_empty());
        assert!(!overview.interfaces.is_empty());

        let dns = run_network_diagnostic(NetworkDiagnosticKind::Dns, "localhost".to_string())
            .expect("dns localhost");
        assert!(dns.success);
        assert!(!dns.resolved_ips.is_empty());
        println!(
            "[LIVE NET] hostname={} state={} primary={:?} gw={:?} dns={:?} ifaces={} ({:?}) conns={} listening={}",
            overview.hostname,
            overview.connectivity_state,
            overview.primary_interface,
            overview.default_gateway,
            overview.dns_servers,
            overview.interfaces.len(),
            overview.interfaces.iter().map(|i| format!("{}:{:?}", i.name, i.kind)).collect::<Vec<_>>(),
            overview.active_connections_count,
            overview.listening_ports_count,
        );
    }
}
