// Exact 1:1 TypeScript mirrors of src-tauri/src/models/system.rs

export type SessionType = "wayland" | "x11" | "tty" | "unknown";

export interface HostInfo {
  hostname: string;
  distroName: string;
  distroId: string;
  distroVersion: string;
  kernelVersion: string;
  architecture: string;
  desktopEnvironment: string;
  sessionType: SessionType;
  initSystem: string;
  uptimeSecs: number;
  bootTimeEpoch: number;
  cpuModel: string;
  cpuCoresPhysical: number;
  cpuCoresLogical: number;
  totalMemoryBytes: number;
  totalSwapBytes: number;
  packageManagersDetected: string[];
}

export interface CpuMetrics {
  totalUsagePercent: number;
  perCoreUsage: number[];
  frequencyMhz: number | null;
  minFreqMhz: number | null;
  maxFreqMhz: number | null;
  userPercent: number;
  systemPercent: number;
  iowaitPercent: number;
  idlePercent: number;
  temperatureC: number | null;
}

export interface MemoryMetrics {
  totalBytes: number;
  usedBytes: number;
  availableBytes: number;
  freeBytes: number;
  cachedBytes: number;
  buffersBytes: number;
  sharedBytes: number;
  swapTotalBytes: number;
  swapUsedBytes: number;
  swapFreeBytes: number;
  usagePercent: number;
}

export interface GpuMetrics {
  id: string;
  name: string;
  vendor: string;
  driver: string | null;
  pciSlot: string | null;
  utilizationPercent: number | null;
  memoryTotalBytes: number | null;
  memoryUsedBytes: number | null;
  temperatureC: number | null;
  powerWatts: number | null;
  clockMhz: number | null;
  fanPercent: number | null;
  source: string;
}

export interface DiskIoMetrics {
  device: string;
  readBytesPerSec: number;
  writeBytesPerSec: number;
  readOpsPerSec: number;
  writeOpsPerSec: number;
  busyPercent: number | null;
}

export interface DiskUsageInfo {
  device: string;
  mountPoint: string;
  filesystem: string;
  totalBytes: number;
  usedBytes: number;
  availableBytes: number;
  usagePercent: number;
  isRemovable: boolean;
  isReadOnly: boolean;
}

export interface NetworkInterfaceMetrics {
  name: string;
  rxBytesPerSec: number;
  txBytesPerSec: number;
  rxTotalBytes: number;
  txTotalBytes: number;
  rxPacketsPerSec: number;
  txPacketsPerSec: number;
  rxErrors: number;
  txErrors: number;
}

export interface TemperatureSensor {
  id: string;
  label: string;
  chip: string;
  currentC: number;
  highC: number | null;
  criticalC: number | null;
}

export type BatteryStatus =
  | "charging"
  | "discharging"
  | "full"
  | "notCharging"
  | "unknown";

export interface BatteryInfo {
  present: boolean;
  percentage: number;
  status: BatteryStatus;
  powerWatts: number | null;
  timeToEmptySecs: number | null;
  timeToFullSecs: number | null;
  healthPercent: number | null;
  cycleCount: number | null;
}

export interface SystemMetricsSnapshot {
  timestampMs: number;
  cpu: CpuMetrics;
  memory: MemoryMetrics;
  gpus: GpuMetrics[];
  disks: DiskIoMetrics[];
  mounts: DiskUsageInfo[];
  networks: NetworkInterfaceMetrics[];
  temperatures: TemperatureSensor[];
  battery: BatteryInfo | null;
  loadAverage: [number, number, number];
  processCount: number;
  threadCount: number;
  uptimeSecs: number;
}

// --- Process Manager (Module 7) ---

export interface ProcessInfo {
  pid: number;
  ppid: number;
  name: string;
  exePath: string | null;
  cmdline: string;
  user: string;
  uid: number;
  state: string;
  cpuPercent: number;
  memoryRssBytes: number;
  memoryVmsBytes: number;
  memorySharedBytes: number;
  diskReadBytes: number;
  diskWriteBytes: number;
  threads: number;
  nice: number;
  startTimeEpoch: number;
  cgroup: string | null;
  isKernelThread: boolean;
}

export interface ProcessDetail {
  info: ProcessInfo;
  parentName: string | null;
  childrenPids: number[];
  openFilesCount: number | null;
  cwd: string | null;
  voluntaryCtxtSwitches: number | null;
  nonvoluntaryCtxtSwitches: number | null;
}

export interface ProcessListResponse {
  timestampMs: number;
  totalCount: number;
  runningCount: number;
  sleepingCount: number;
  zombieCount: number;
  processes: ProcessInfo[];
}

export type ProcessSignal = "term" | "kill" | "int" | "hup" | "stop" | "cont";

export interface ProcessActionRequest {
  pid: number;
  signal: ProcessSignal;
}

export interface ProcessPriorityRequest {
  pid: number;
  nice: number;
}

// --- Service Manager (Module 8) ---

export type ServiceScope = "system" | "user";

export type ServiceAction =
  | "start"
  | "stop"
  | "restart"
  | "reload"
  | "enable"
  | "disable"
  | "mask"
  | "unmask";

export interface ServiceUnitInfo {
  name: string;
  description: string;
  scope: ServiceScope;
  loadState: string;
  activeState: string;
  subState: string;
  unitFileState: string;
  enabled: boolean;
  mainPid: number | null;
  memoryBytes: number | null;
  cpuUsageNsec: number | null;
  activeEnterTimestamp: string | null;
  fragmentPath: string | null;
  isEssential: boolean;
}

export interface ServiceUnitDetail {
  unit: ServiceUnitInfo;
  requires: string[];
  wants: string[];
  wantedBy: string[];
  after: string[];
  before: string[];
  execStart: string | null;
  restartPolicy: string | null;
  user: string | null;
  workingDirectory: string | null;
}

export interface ServiceLogsRequest {
  name: string;
  scope: ServiceScope;
  lines: number | null;
  since: string | null;
  priorityMax: number | null;
}

export interface ServiceLogEntry {
  timestamp: string;
  priority: string;
  unit: string;
  pid: string | null;
  message: string;
}

export interface ServiceLogsResponse {
  name: string;
  scope: ServiceScope;
  entries: ServiceLogEntry[];
  truncated: boolean;
}

// --- Network Center (Module 9) ---

export type NetworkInterfaceKind =
  | "ethernet"
  | "wifi"
  | "loopback"
  | "bridge"
  | "vpn"
  | "virtual"
  | "unknown";

export interface NetworkInterfaceDetail {
  name: string;
  kind: NetworkInterfaceKind;
  macAddress: string | null;
  operState: string;
  isUp: boolean;
  mtu: number | null;
  speedMbps: number | null;
  ipv4Addresses: string[];
  ipv6Addresses: string[];
  rxBytes: number;
  txBytes: number;
  rxBytesPerSec: number;
  txBytesPerSec: number;
  driver: string | null;
  wirelessSsid: string | null;
  signalPercent: number | null;
}

export interface NetworkOverview {
  hostname: string;
  primaryInterface: string | null;
  connectivityState: string;
  dnsServers: string[];
  defaultGateway: string | null;
  interfaces: NetworkInterfaceDetail[];
  activeConnectionsCount: number;
  listeningPortsCount: number;
}

export type SocketProtocol = "tcp" | "tcp6" | "udp" | "udp6";

export interface SocketConnection {
  protocol: SocketProtocol;
  localAddress: string;
  localPort: number;
  remoteAddress: string;
  remotePort: number;
  state: string;
  pid: number | null;
  processName: string | null;
  inode: number;
}

export type NetworkDiagnosticKind = "ping" | "dns";

export interface NetworkDiagnosticResult {
  kind: NetworkDiagnosticKind;
  target: string;
  success: boolean;
  latencyMs: number | null;
  resolvedIps: string[];
  outputLines: string[];
  errorMessage: string | null;
}
