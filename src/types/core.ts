// Exact 1:1 TypeScript mirrors of src-tauri/src/models/core.rs & src-tauri/src/error.rs

export type NexusErrorCode =
  | "NOT_IMPLEMENTED"
  | "VALIDATION_FAILED"
  | "PERMISSION_DENIED"
  | "POLICY_BLOCKED"
  | "NOT_FOUND"
  | "CONFLICT"
  | "COMMAND_FAILED"
  | "IO_ERROR"
  | "DATABASE_ERROR"
  | "NETWORK_ERROR"
  | "PARSE_ERROR"
  | "TIMEOUT"
  | "CANCELLED"
  | "INTERNAL";

export interface NexusErrorPayload {
  code: NexusErrorCode;
  message: string;
  details: string | null;
  recoverable: boolean;
}

export type ThemeMode = "dark" | "light" | "system";

export type AccentColor =
  | "cobalt"
  | "emerald"
  | "amber"
  | "violet"
  | "rose"
  | "slate";

export type DensityMode = "comfortable" | "compact";

export type PollingMode = "active" | "background" | "paused";

export type TemperatureUnit = "celsius" | "fahrenheit";

export interface PollingConfig {
  activeIntervalMs: number;
  backgroundIntervalMs: number;
  processIntervalMs: number;
  pauseWhenHidden: boolean;
  historyRetentionHours: number;
  persistHistoryIntervalSecs: number;
}

export interface MonitorPreferences {
  showPerCoreCpu: boolean;
  temperatureUnit: TemperatureUnit;
  defaultProcessSort: string;
  hideKernelThreads: boolean;
}

export interface SecurityPreferences {
  confirmProcessKill: boolean;
  confirmServiceStop: boolean;
  confirmPackageActions: boolean;
  allowCustomAutomationCommands: boolean;
  installerScanDirs: string[];
}

export type AiProvider = "disabled" | "ollama" | "openaiCompatible";

export interface AiConfig {
  enabled: boolean;
  provider: AiProvider;
  endpointUrl: string;
  model: string;
  apiKeyConfigured: boolean;
  apiKeyInput: string | null;
  includeSystemSummary: boolean;
  maxContextTokens: number;
}

export interface AppSettings {
  theme: ThemeMode;
  accent: AccentColor;
  density: DensityMode;
  sidebarCollapsed: boolean;
  startModule: string;
  polling: PollingConfig;
  monitor: MonitorPreferences;
  security: SecurityPreferences;
  ai: AiConfig;
}

export interface AppBootstrapInfo {
  appName: string;
  version: string;
  identifier: string;
  dataDir: string;
  dbPath: string;
  dbReady: boolean;
  settings: AppSettings;
  capabilities: string[];
}

export interface MonitoringState {
  mode: PollingMode;
  activeModule: string | null;
  currentIntervalMs: number;
  isRunning: boolean;
  samplesRecorded: number;
}

export interface MetricsHistoryQuery {
  fromMs: number | null;
  toMs: number | null;
  maxPoints: number | null;
}

export interface MetricsHistoryPoint {
  timestampMs: number;
  cpuPercent: number;
  memUsedBytes: number;
  memTotalBytes: number;
  swapUsedBytes: number;
  gpuPercent: number | null;
  diskReadBps: number;
  diskWriteBps: number;
  netRxBps: number;
  netTxBps: number;
  maxTempC: number | null;
}

export type AlertSeverity = "info" | "warning" | "critical";

export interface SystemAlert {
  id: string;
  timestampMs: number;
  severity: AlertSeverity;
  module: string;
  title: string;
  message: string;
}

export type AuditOutcome = "success" | "denied" | "failed";

export interface AuditLogEntry {
  id: number;
  timestampMs: number;
  module: string;
  action: string;
  target: string;
  elevated: boolean;
  outcome: AuditOutcome;
  detail: string;
}

// --- Integrated Terminal (Module 10) ---

export interface TerminalSessionInfo {
  sessionId: string;
  title: string;
  shell: string;
  cwd: string;
  cols: number;
  rows: number;
  createdAtMs: number;
  alive: boolean;
}

export interface TerminalSpawnRequest {
  title: string | null;
  cwd: string | null;
  shell: string | null;
  cols: number;
  rows: number;
}

export interface TerminalWriteRequest {
  sessionId: string;
  data: string;
}

export interface TerminalResizeRequest {
  sessionId: string;
  cols: number;
  rows: number;
}

export interface TerminalOutputEvent {
  sessionId: string;
  data: string;
}

export interface TerminalExitEvent {
  sessionId: string;
  exitCode: number | null;
}

// --- Automation Center (Module 11) ---

export type AutomationTrigger =
  | { type: "manual" }
  | { type: "interval"; everyMinutes: number }
  | { type: "schedule"; cronExpr: string }
  | {
      type: "threshold";
      metric: string;
      operator: string;
      value: number;
      durationSecs: number;
    }
  | { type: "startup" };

export type AutomationAction =
  | { type: "refreshPackages" }
  | { type: "cleanupSafeCaches" }
  | { type: "runHealthCheck" }
  | { type: "restartService"; serviceName: string; scope: string }
  | { type: "runApprovedCommand"; program: string; args: string[] };

export type AutomationRunStatus =
  | "running"
  | "succeeded"
  | "failed"
  | "cancelled";

export interface AutomationTask {
  id: string;
  name: string;
  description: string;
  enabled: boolean;
  trigger: AutomationTrigger;
  action: AutomationAction;
  requiresElevation: boolean;
  createdAtMs: number;
  updatedAtMs: number;
  lastRunAtMs: number | null;
  lastStatus: AutomationRunStatus | null;
}

export interface CreateAutomationTaskRequest {
  name: string;
  description: string;
  enabled: boolean;
  trigger: AutomationTrigger;
  action: AutomationAction;
}

export interface UpdateAutomationTaskRequest {
  id: string;
  name: string | null;
  description: string | null;
  enabled: boolean | null;
  trigger: AutomationTrigger | null;
  action: AutomationAction | null;
}

export interface AutomationRunRecord {
  id: string;
  taskId: string;
  taskName: string;
  startedAtMs: number;
  finishedAtMs: number | null;
  status: AutomationRunStatus;
  summary: string;
  outputLog: string;
}

// --- Optional AI Assistant (Module 12) ---

export type AiContextScope =
  | "none"
  | "hostSummary"
  | "metricsSnapshot"
  | "storageSummary"
  | "serviceIssues";

export interface AiStatus {
  enabled: boolean;
  provider: AiProvider;
  model: string;
  endpointUrl: string;
  reachable: boolean;
  statusMessage: string;
}

export type AiRole = "user" | "assistant" | "system";

export interface AiActionSuggestion {
  label: string;
  module: string;
  description: string;
  commandPreview: string | null;
}

export interface AiChatMessage {
  id: string;
  sessionId: string;
  role: AiRole;
  content: string;
  contextScope: AiContextScope | null;
  suggestions: AiActionSuggestion[];
  createdAtMs: number;
}

export interface AiChatRequest {
  sessionId: string;
  prompt: string;
  contextScope: AiContextScope;
}

export interface AiChatResponse {
  userMessage: AiChatMessage;
  assistantMessage: AiChatMessage;
}
