import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AiChatMessage,
  AiChatRequest,
  AiChatResponse,
  AiStatus,
  AppBootstrapInfo,
  AppSettings,
  AuditLogEntry,
  AutomationRunRecord,
  AutomationTask,
  CleanupExecutionResult,
  CleanupPlan,
  CleanupScanResult,
  CreateAutomationTaskRequest,
  HostInfo,
  InstallerActionKind,
  InstallerActionPlan,
  InstallerScanResult,
  MetricsHistoryPoint,
  MetricsHistoryQuery,
  MonitoringState,
  NetworkDiagnosticKind,
  NetworkDiagnosticResult,
  NetworkOverview,
  NexusErrorCode,
  NexusErrorPayload,
  PackageManagerStatus,
  PackageOperationKind,
  PackageOperationPlan,
  PackageOperationProgressEvent,
  PackageOperationRequest,
  PackageOperationResult,
  PackageSearchQuery,
  PackageSearchResult,
  PollingMode,
  ProcessActionRequest,
  ProcessDetail,
  ProcessListResponse,
  ProcessPriorityRequest,
  ServiceAction,
  ServiceLogsRequest,
  ServiceLogsResponse,
  ServiceScope,
  ServiceUnitDetail,
  ServiceUnitInfo,
  SocketConnection,
  SoftwareAppDetail,
  SoftwareLaunchResult,
  SoftwareLibrarySnapshot,
  SoftwareSource,
  StorageOverview,
  SystemAlert,
  SystemMetricsSnapshot,
  TerminalExitEvent,
  TerminalOutputEvent,
  TerminalResizeRequest,
  TerminalSessionInfo,
  TerminalSpawnRequest,
  TerminalWriteRequest,
  UninstallPlan,
  UninstallRequest,
  UninstallResult,
  UpdateAutomationTaskRequest,
  UpdateSummary,
} from "@/types";

export const NEXUS_EVENTS = {
  METRICS_TICK: "nexus://metrics-tick",
  TERMINAL_OUTPUT: "nexus://terminal-output",
  TERMINAL_EXIT: "nexus://terminal-exit",
  PKG_PROGRESS: "nexus://pkg-progress",
  AUTOMATION_EVENT: "nexus://automation-event",
  ALERT: "nexus://alert",
} as const;

export class NexusClientError extends Error {
  public readonly code: NexusErrorCode;
  public readonly details: string | null;
  public readonly recoverable: boolean;

  constructor(payload: NexusErrorPayload) {
    super(payload.message);
    this.name = "NexusClientError";
    this.code = payload.code;
    this.details = payload.details;
    this.recoverable = payload.recoverable;
  }
}

export function isTauriRuntime(): boolean {
  return (
    typeof window !== "undefined" &&
    ("__TAURI_INTERNALS__" in window || "__TAURI__" in window)
  );
}

const VALID_ERROR_CODES = new Set<NexusErrorCode>([
  "NOT_IMPLEMENTED",
  "VALIDATION_FAILED",
  "PERMISSION_DENIED",
  "POLICY_BLOCKED",
  "NOT_FOUND",
  "CONFLICT",
  "COMMAND_FAILED",
  "IO_ERROR",
  "DATABASE_ERROR",
  "NETWORK_ERROR",
  "PARSE_ERROR",
  "TIMEOUT",
  "CANCELLED",
  "INTERNAL",
]);

export function normalizeNexusError(error: unknown): NexusClientError {
  if (error instanceof NexusClientError) {
    return error;
  }

  if (typeof error === "object" && error !== null) {
    const candidate = error as Partial<NexusErrorPayload>;
    if (
      typeof candidate.code === "string" &&
      VALID_ERROR_CODES.has(candidate.code as NexusErrorCode) &&
      typeof candidate.message === "string"
    ) {
      return new NexusClientError({
        code: candidate.code as NexusErrorCode,
        message: candidate.message,
        details: typeof candidate.details === "string" ? candidate.details : null,
        recoverable:
          typeof candidate.recoverable === "boolean"
            ? candidate.recoverable
            : true,
      });
    }
  }

  if (error instanceof Error) {
    return new NexusClientError({
      code: "INTERNAL",
      message: error.message,
      details: null,
      recoverable: true,
    });
  }

  if (typeof error === "string") {
    try {
      const parsed: unknown = JSON.parse(error);
      if (typeof parsed === "object" && parsed !== null) {
        return normalizeNexusError(parsed);
      }
    } catch {
      // Plain string error from runtime
    }
    return new NexusClientError({
      code: "INTERNAL",
      message: error,
      details: null,
      recoverable: true,
    });
  }

  return new NexusClientError({
    code: "INTERNAL",
    message: "An unexpected IPC error occurred",
    details: null,
    recoverable: true,
  });
}

async function invokeCommand<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  if (!isTauriRuntime()) {
    throw new NexusClientError({
      code: "PERMISSION_DENIED",
      message: `Cannot invoke "${command}" outside the NEXUS desktop runtime`,
      details: "Start NEXUS via Tauri (`npm run tauri dev` or installed desktop binary).",
      recoverable: false,
    });
  }

  try {
    return await invoke<T>(command, args);
  } catch (err) {
    throw normalizeNexusError(err);
  }
}

async function subscribeEvent<T>(
  eventName: string,
  handler: (payload: T) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<T>(eventName, (event) => handler(event.payload));
}

// ============================================================================
// Core, Settings, Telemetry Control, Terminal, Automation & AI Commands
// ============================================================================

export const coreApi = {
  getAppBootstrap: () => invokeCommand<AppBootstrapInfo>("get_app_bootstrap"),

  getSettings: () => invokeCommand<AppSettings>("get_settings"),

  updateSettings: (settings: AppSettings) =>
    invokeCommand<AppSettings>("update_settings", { settings }),

  getMonitoringState: () =>
    invokeCommand<MonitoringState>("get_monitoring_state"),

  setMonitoringMode: (mode: PollingMode, activeModule: string | null = null) =>
    invokeCommand<MonitoringState>("set_monitoring_mode", {
      mode,
      activeModule,
    }),

  getMetricsHistory: (query: MetricsHistoryQuery) =>
    invokeCommand<MetricsHistoryPoint[]>("get_metrics_history", { query }),

  getAuditLog: (limit: number | null = 100, module: string | null = null) =>
    invokeCommand<AuditLogEntry[]>("get_audit_log", { limit, module }),

  terminalSpawn: (request: TerminalSpawnRequest) =>
    invokeCommand<TerminalSessionInfo>("terminal_spawn", { request }),

  terminalWrite: (request: TerminalWriteRequest) =>
    invokeCommand<void>("terminal_write", { request }),

  terminalResize: (request: TerminalResizeRequest) =>
    invokeCommand<void>("terminal_resize", { request }),

  terminalClose: (sessionId: string) =>
    invokeCommand<void>("terminal_close", { sessionId }),

  terminalListSessions: () =>
    invokeCommand<TerminalSessionInfo[]>("terminal_list_sessions"),

  listAutomationTasks: () =>
    invokeCommand<AutomationTask[]>("list_automation_tasks"),

  createAutomationTask: (request: CreateAutomationTaskRequest) =>
    invokeCommand<AutomationTask>("create_automation_task", { request }),

  updateAutomationTask: (request: UpdateAutomationTaskRequest) =>
    invokeCommand<AutomationTask>("update_automation_task", { request }),

  deleteAutomationTask: (taskId: string) =>
    invokeCommand<void>("delete_automation_task", { taskId }),

  runAutomationTaskNow: (taskId: string) =>
    invokeCommand<AutomationRunRecord>("run_automation_task_now", { taskId }),

  listAutomationRuns: (
    taskId: string | null = null,
    limit: number | null = 50,
  ) =>
    invokeCommand<AutomationRunRecord[]>("list_automation_runs", {
      taskId,
      limit,
    }),

  getAiStatus: () => invokeCommand<AiStatus>("get_ai_status"),

  aiSendMessage: (request: AiChatRequest) =>
    invokeCommand<AiChatResponse>("ai_send_message", { request }),

  aiListMessages: (sessionId: string) =>
    invokeCommand<AiChatMessage[]>("ai_list_messages", { sessionId }),

  aiClearSession: (sessionId: string) =>
    invokeCommand<void>("ai_clear_session", { sessionId }),

  openPathSafely: (path: string) =>
    invokeCommand<void>("open_path_safely", { path }),
};

// ============================================================================
// System Telemetry, Processes, Services & Network Commands
// ============================================================================

export const systemApi = {
  getHostInfo: () => invokeCommand<HostInfo>("get_host_info"),

  getSystemMetrics: () =>
    invokeCommand<SystemMetricsSnapshot>("get_system_metrics"),

  listProcesses: (
    filter: string | null = null,
    sortBy: string | null = null,
  ) =>
    invokeCommand<ProcessListResponse>("list_processes", { filter, sortBy }),

  getProcessDetail: (pid: number) =>
    invokeCommand<ProcessDetail>("get_process_detail", { pid }),

  sendProcessSignal: (request: ProcessActionRequest) =>
    invokeCommand<void>("send_process_signal", { request }),

  setProcessPriority: (request: ProcessPriorityRequest) =>
    invokeCommand<void>("set_process_priority", { request }),

  listServices: (scope: ServiceScope) =>
    invokeCommand<ServiceUnitInfo[]>("list_services", { scope }),

  getServiceDetail: (name: string, scope: ServiceScope) =>
    invokeCommand<ServiceUnitDetail>("get_service_detail", { name, scope }),

  controlService: (
    name: string,
    scope: ServiceScope,
    action: ServiceAction,
  ) =>
    invokeCommand<ServiceUnitInfo>("control_service", { name, scope, action }),

  getServiceLogs: (request: ServiceLogsRequest) =>
    invokeCommand<ServiceLogsResponse>("get_service_logs", { request }),

  getNetworkOverview: () =>
    invokeCommand<NetworkOverview>("get_network_overview"),

  listNetworkConnections: (listeningOnly: boolean | null = null) =>
    invokeCommand<SocketConnection[]>("list_network_connections", {
      listeningOnly,
    }),

  runNetworkDiagnostic: (kind: NetworkDiagnosticKind, target: string) =>
    invokeCommand<NetworkDiagnosticResult>("run_network_diagnostic", {
      kind,
      target,
    }),
};

// ============================================================================
// Software Library, Installers, Packages & Storage Commands
// ============================================================================

export const softwareApi = {
  getSoftwareLibrary: (forceRefresh: boolean | null = false) =>
    invokeCommand<SoftwareLibrarySnapshot>("get_software_library", {
      forceRefresh,
    }),

  getSoftwareDetail: (canonicalId: string) =>
    invokeCommand<SoftwareAppDetail>("get_software_detail", { canonicalId }),

  launchSoftware: (
    canonicalId: string,
    source: SoftwareSource | null = null,
  ) =>
    invokeCommand<SoftwareLaunchResult>("launch_software", {
      canonicalId,
      source,
    }),

  planSoftwareUninstall: (
    canonicalId: string,
    source: SoftwareSource,
    packageId: string,
  ) =>
    invokeCommand<UninstallPlan>("plan_software_uninstall", {
      canonicalId,
      source,
      packageId,
    }),

  executeSoftwareUninstall: (request: UninstallRequest) =>
    invokeCommand<UninstallResult>("execute_software_uninstall", { request }),

  scanDownloadedInstallers: (extraDirs: string[] | null = null) =>
    invokeCommand<InstallerScanResult>("scan_downloaded_installers", {
      extraDirs,
    }),

  planInstallerAction: (installerId: string, action: InstallerActionKind) =>
    invokeCommand<InstallerActionPlan>("plan_installer_action", {
      installerId,
      action,
    }),

  executeInstallerAction: (
    installerId: string,
    action: InstallerActionKind,
    planHash: string,
  ) =>
    invokeCommand<PackageOperationResult>("execute_installer_action", {
      installerId,
      action,
      planHash,
    }),

  getPackageManagers: () =>
    invokeCommand<PackageManagerStatus[]>("get_package_managers"),

  searchPackages: (query: PackageSearchQuery) =>
    invokeCommand<PackageSearchResult>("search_packages", { query }),

  checkPackageUpdates: (forceSync: boolean | null = false) =>
    invokeCommand<UpdateSummary>("check_package_updates", { forceSync }),

  planPackageOperation: (
    kind: PackageOperationKind,
    source: SoftwareSource,
    packages: string[],
  ) =>
    invokeCommand<PackageOperationPlan>("plan_package_operation", {
      kind,
      source,
      packages,
    }),

  executePackageOperation: (request: PackageOperationRequest) =>
    invokeCommand<PackageOperationResult>("execute_package_operation", {
      request,
    }),

  getStorageOverview: (forceRefresh: boolean | null = false) =>
    invokeCommand<StorageOverview>("get_storage_overview", { forceRefresh }),

  scanCleanupCandidates: () =>
    invokeCommand<CleanupScanResult>("scan_cleanup_candidates"),

  planCleanup: (candidateIds: string[]) =>
    invokeCommand<CleanupPlan>("plan_cleanup", { candidateIds }),

  executeCleanup: (planHash: string, candidateIds: string[]) =>
    invokeCommand<CleanupExecutionResult>("execute_cleanup", {
      planHash,
      candidateIds,
    }),
};

// ============================================================================
// Typed Real-Time Push Event Subscriptions
// ============================================================================

export const nexusEvents = {
  onMetricsTick: (handler: (snapshot: SystemMetricsSnapshot) => void) =>
    subscribeEvent<SystemMetricsSnapshot>(NEXUS_EVENTS.METRICS_TICK, handler),

  onTerminalOutput: (handler: (event: TerminalOutputEvent) => void) =>
    subscribeEvent<TerminalOutputEvent>(NEXUS_EVENTS.TERMINAL_OUTPUT, handler),

  onTerminalExit: (handler: (event: TerminalExitEvent) => void) =>
    subscribeEvent<TerminalExitEvent>(NEXUS_EVENTS.TERMINAL_EXIT, handler),

  onPackageProgress: (
    handler: (event: PackageOperationProgressEvent) => void,
  ) =>
    subscribeEvent<PackageOperationProgressEvent>(
      NEXUS_EVENTS.PKG_PROGRESS,
      handler,
    ),

  onAutomationEvent: (handler: (record: AutomationRunRecord) => void) =>
    subscribeEvent<AutomationRunRecord>(NEXUS_EVENTS.AUTOMATION_EVENT, handler),

  onAlert: (handler: (alert: SystemAlert) => void) =>
    subscribeEvent<SystemAlert>(NEXUS_EVENTS.ALERT, handler),
};

export const nexusApi = {
  core: coreApi,
  system: systemApi,
  software: softwareApi,
  events: nexusEvents,
};
