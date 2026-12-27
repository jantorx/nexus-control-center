use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionType {
    Wayland,
    X11,
    Tty,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostInfo {
    pub hostname: String,
    pub distro_name: String,
    pub distro_id: String,
    pub distro_version: String,
    pub kernel_version: String,
    pub architecture: String,
    pub desktop_environment: String,
    pub session_type: SessionType,
    pub init_system: String,
    pub uptime_secs: u64,
    pub boot_time_epoch: i64,
    pub cpu_model: String,
    pub cpu_cores_physical: u32,
    pub cpu_cores_logical: u32,
    pub total_memory_bytes: u64,
    pub total_swap_bytes: u64,
    pub package_managers_detected: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuMetrics {
    pub total_usage_percent: f64,
    pub per_core_usage: Vec<f64>,
    pub frequency_mhz: Option<f64>,
    pub min_freq_mhz: Option<f64>,
    pub max_freq_mhz: Option<f64>,
    pub user_percent: f64,
    pub system_percent: f64,
    pub iowait_percent: f64,
    pub idle_percent: f64,
    pub temperature_c: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryMetrics {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub free_bytes: u64,
    pub cached_bytes: u64,
    pub buffers_bytes: u64,
    pub shared_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub swap_free_bytes: u64,
    pub usage_percent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuMetrics {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub driver: Option<String>,
    pub pci_slot: Option<String>,
    pub utilization_percent: Option<f64>,
    pub memory_total_bytes: Option<u64>,
    pub memory_used_bytes: Option<u64>,
    pub temperature_c: Option<f64>,
    pub power_watts: Option<f64>,
    pub clock_mhz: Option<u32>,
    pub fan_percent: Option<f64>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskIoMetrics {
    pub device: String,
    pub read_bytes_per_sec: u64,
    pub write_bytes_per_sec: u64,
    pub read_ops_per_sec: f64,
    pub write_ops_per_sec: f64,
    pub busy_percent: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskUsageInfo {
    pub device: String,
    pub mount_point: String,
    pub filesystem: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub usage_percent: f64,
    pub is_removable: bool,
    pub is_read_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkInterfaceMetrics {
    pub name: String,
    pub rx_bytes_per_sec: u64,
    pub tx_bytes_per_sec: u64,
    pub rx_total_bytes: u64,
    pub tx_total_bytes: u64,
    pub rx_packets_per_sec: f64,
    pub tx_packets_per_sec: f64,
    pub rx_errors: u64,
    pub tx_errors: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemperatureSensor {
    pub id: String,
    pub label: String,
    pub chip: String,
    pub current_c: f64,
    pub high_c: Option<f64>,
    pub critical_c: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BatteryStatus {
    Charging,
    Discharging,
    Full,
    NotCharging,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatteryInfo {
    pub present: bool,
    pub percentage: f64,
    pub status: BatteryStatus,
    pub power_watts: Option<f64>,
    pub time_to_empty_secs: Option<u64>,
    pub time_to_full_secs: Option<u64>,
    pub health_percent: Option<f64>,
    pub cycle_count: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemMetricsSnapshot {
    pub timestamp_ms: i64,
    pub cpu: CpuMetrics,
    pub memory: MemoryMetrics,
    pub gpus: Vec<GpuMetrics>,
    pub disks: Vec<DiskIoMetrics>,
    pub mounts: Vec<DiskUsageInfo>,
    pub networks: Vec<NetworkInterfaceMetrics>,
    pub temperatures: Vec<TemperatureSensor>,
    pub battery: Option<BatteryInfo>,
    pub load_average: [f64; 3],
    pub process_count: u32,
    pub thread_count: u32,
    pub uptime_secs: u64,
}

// --- Process Manager (Module 7) ---

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessInfo {
    pub pid: i32,
    pub ppid: i32,
    pub name: String,
    pub exe_path: Option<String>,
    pub cmdline: String,
    pub user: String,
    pub uid: u32,
    pub state: String,
    pub cpu_percent: f64,
    pub memory_rss_bytes: u64,
    pub memory_vms_bytes: u64,
    pub memory_shared_bytes: u64,
    pub disk_read_bytes: u64,
    pub disk_write_bytes: u64,
    pub threads: u32,
    pub nice: i32,
    pub start_time_epoch: i64,
    pub cgroup: Option<String>,
    pub is_kernel_thread: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessDetail {
    pub info: ProcessInfo,
    pub parent_name: Option<String>,
    pub children_pids: Vec<i32>,
    pub open_files_count: Option<u32>,
    pub cwd: Option<String>,
    pub voluntary_ctxt_switches: Option<u64>,
    pub nonvoluntary_ctxt_switches: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessListResponse {
    pub timestamp_ms: i64,
    pub total_count: u32,
    pub running_count: u32,
    pub sleeping_count: u32,
    pub zombie_count: u32,
    pub processes: Vec<ProcessInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProcessSignal {
    Term,
    Kill,
    Int,
    Hup,
    Stop,
    Cont,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessActionRequest {
    pub pid: i32,
    pub signal: ProcessSignal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessPriorityRequest {
    pub pid: i32,
    pub nice: i32,
}

// --- Service Manager (Module 8) ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ServiceScope {
    System,
    User,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ServiceAction {
    Start,
    Stop,
    Restart,
    Reload,
    Enable,
    Disable,
    Mask,
    Unmask,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceUnitInfo {
    pub name: String,
    pub description: String,
    pub scope: ServiceScope,
    pub load_state: String,
    pub active_state: String,
    pub sub_state: String,
    pub unit_file_state: String,
    pub enabled: bool,
    pub main_pid: Option<i32>,
    pub memory_bytes: Option<u64>,
    pub cpu_usage_nsec: Option<u64>,
    pub active_enter_timestamp: Option<String>,
    pub fragment_path: Option<String>,
    pub is_essential: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceUnitDetail {
    pub unit: ServiceUnitInfo,
    pub requires: Vec<String>,
    pub wants: Vec<String>,
    pub wanted_by: Vec<String>,
    pub after: Vec<String>,
    pub before: Vec<String>,
    pub exec_start: Option<String>,
    pub restart_policy: Option<String>,
    pub user: Option<String>,
    pub working_directory: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceLogsRequest {
    pub name: String,
    pub scope: ServiceScope,
    pub lines: Option<u32>,
    pub since: Option<String>,
    pub priority_max: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceLogEntry {
    pub timestamp: String,
    pub priority: String,
    pub unit: String,
    pub pid: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceLogsResponse {
    pub name: String,
    pub scope: ServiceScope,
    pub entries: Vec<ServiceLogEntry>,
    pub truncated: bool,
}

// --- Network Center (Module 9) ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NetworkInterfaceKind {
    Ethernet,
    Wifi,
    Loopback,
    Bridge,
    Vpn,
    Virtual,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkInterfaceDetail {
    pub name: String,
    pub kind: NetworkInterfaceKind,
    pub mac_address: Option<String>,
    pub oper_state: String,
    pub is_up: bool,
    pub mtu: Option<u32>,
    pub speed_mbps: Option<u32>,
    pub ipv4_addresses: Vec<String>,
    pub ipv6_addresses: Vec<String>,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_bytes_per_sec: u64,
    pub tx_bytes_per_sec: u64,
    pub driver: Option<String>,
    pub wireless_ssid: Option<String>,
    pub signal_percent: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkOverview {
    pub hostname: String,
    pub primary_interface: Option<String>,
    pub connectivity_state: String,
    pub dns_servers: Vec<String>,
    pub default_gateway: Option<String>,
    pub interfaces: Vec<NetworkInterfaceDetail>,
    pub active_connections_count: u32,
    pub listening_ports_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SocketProtocol {
    Tcp,
    Tcp6,
    Udp,
    Udp6,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SocketConnection {
    pub protocol: SocketProtocol,
    pub local_address: String,
    pub local_port: u16,
    pub remote_address: String,
    pub remote_port: u16,
    pub state: String,
    pub pid: Option<i32>,
    pub process_name: Option<String>,
    pub inode: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NetworkDiagnosticKind {
    Ping,
    Dns,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkDiagnosticResult {
    pub kind: NetworkDiagnosticKind,
    pub target: String,
    pub success: bool,
    pub latency_ms: Option<f64>,
    pub resolved_ips: Vec<String>,
    pub output_lines: Vec<String>,
    pub error_message: Option<String>,
}
