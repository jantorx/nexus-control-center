import React, {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
} from "react";
import type {
  AccentColor,
  AppBootstrapInfo,
  AppSettings,
  HostInfo,
  MonitoringState,
  PackageOperationProgressEvent,
  SystemAlert,
  SystemMetricsSnapshot,
  ThemeMode,
} from "@/types";
import {
  coreApi,
  isTauriRuntime,
  nexusEvents,
  normalizeNexusError,
  systemApi,
} from "@/lib/tauri";
import { isModuleId, NAV_ITEMS, type ModuleId } from "@/lib/navigation";
import { isTypingTarget } from "@/lib/shortcuts";
import { useVisibilityMonitoring } from "@/hooks/useVisibilityMonitoring";
import { useTauriEvent } from "@/hooks/useTauriEvents";
import { useToast, type PaletteEntityItem } from "@/design-system";

export type SettingsTabId =
  | "appearance"
  | "monitoring"
  | "software"
  | "ai"
  | "shortcuts"
  | "audit"
  | "about";

export const DEFAULT_SETTINGS: AppSettings = {
  theme: "dark",
  accent: "cobalt",
  density: "comfortable",
  sidebarCollapsed: false,
  startModule: "overview",
  polling: {
    activeIntervalMs: 1000,
    backgroundIntervalMs: 5000,
    processIntervalMs: 2500,
    pauseWhenHidden: false,
    historyRetentionHours: 24,
    persistHistoryIntervalSecs: 15,
  },
  monitor: {
    showPerCoreCpu: true,
    temperatureUnit: "celsius",
    defaultProcessSort: "cpu",
    hideKernelThreads: true,
  },
  security: {
    confirmProcessKill: true,
    confirmServiceStop: true,
    confirmPackageActions: true,
    allowCustomAutomationCommands: false,
    installerScanDirs: ["~/Downloads"],
  },
  ai: {
    enabled: false,
    provider: "disabled",
    endpointUrl: "http://127.0.0.1:11434",
    model: "llama3.1:8b",
    apiKeyConfigured: false,
    apiKeyInput: null,
    includeSystemSummary: false,
    maxContextTokens: 4096,
  },
};

export interface PackageConsoleEntry {
  id: string;
  operationId: string;
  stage: string;
  line: string;
  isStderr: boolean;
  timestampMs: number;
}

export interface ActivePackageOperation {
  operationId: string;
  stage: string;
  percent: number | null;
  finished: boolean;
  success: boolean | null;
  errorMessage: string | null;
}

interface AppContextValue {
  isDesktopRuntime: boolean;
  bootstrap: AppBootstrapInfo | null;
  bootstrapError: string | null;
  hostInfo: HostInfo | null;
  settings: AppSettings;
  resolvedTheme: "dark" | "light";
  updateSettings: (next: AppSettings, persist?: boolean) => Promise<void>;
  setTheme: (theme: ThemeMode) => void;
  setAccent: (accent: AccentColor) => void;
  activeModule: ModuleId;
  navigate: (moduleId: ModuleId, options?: { settingsTab?: SettingsTabId }) => void;
  settingsTab: SettingsTabId;
  setSettingsTab: (tab: SettingsTabId) => void;
  sidebarCollapsed: boolean;
  toggleSidebar: () => void;
  commandPaletteOpen: boolean;
  setCommandPaletteOpen: React.Dispatch<React.SetStateAction<boolean>>;
  monitoringState: MonitoringState | null;
  isPageVisible: boolean;
  latestMetrics: SystemMetricsSnapshot | null;
  metricsRing: SystemMetricsSnapshot[];
  refreshCounter: number;
  triggerViewRefresh: () => void;
  activePkgOp: ActivePackageOperation | null;
  pkgConsoleLogs: PackageConsoleEntry[];
  clearPkgConsole: () => void;
  registerSearchItems: (
    group: PaletteEntityItem["group"],
    items: PaletteEntityItem[],
  ) => void;
  dynamicSearchItems: PaletteEntityItem[];
  recentAlerts: SystemAlert[];
}

const AppContext = createContext<AppContextValue | null>(null);

const METRICS_RING_MAX = 90;
const PKG_CONSOLE_MAX = 400;

function resolveSystemTheme(): "dark" | "light" {
  if (typeof window === "undefined" || !window.matchMedia) return "dark";
  return window.matchMedia("(prefers-color-scheme: light)").matches
    ? "light"
    : "dark";
}

export function AppProvider({ children }: { children: React.ReactNode }) {
  const isDesktopRuntime = isTauriRuntime();
  const { pushToast } = useToast();

  const [bootstrap, setBootstrap] = useState<AppBootstrapInfo | null>(null);
  const [bootstrapError, setBootstrapError] = useState<string | null>(null);
  const [hostInfo, setHostInfo] = useState<HostInfo | null>(null);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [systemPrefTheme, setSystemPrefTheme] = useState<"dark" | "light">(
    resolveSystemTheme,
  );
  const [activeModule, setActiveModule] = useState<ModuleId>("overview");
  const [settingsTab, setSettingsTab] = useState<SettingsTabId>("appearance");
  const [sidebarCollapsed, setSidebarCollapsed] = useState<boolean>(() =>
    typeof window !== "undefined" ? window.innerWidth < 1120 : false,
  );
  const [commandPaletteOpen, setCommandPaletteOpen] = useState(false);
  const [monitoringState, setMonitoringState] = useState<MonitoringState | null>(
    null,
  );
  const [latestMetrics, setLatestMetrics] =
    useState<SystemMetricsSnapshot | null>(null);
  const [metricsRing, setMetricsRing] = useState<SystemMetricsSnapshot[]>([]);
  const [refreshCounter, setRefreshCounter] = useState(0);
  const [activePkgOp, setActivePkgOp] = useState<ActivePackageOperation | null>(
    null,
  );
  const [pkgConsoleLogs, setPkgConsoleLogs] = useState<PackageConsoleEntry[]>(
    [],
  );
  const [recentAlerts, setRecentAlerts] = useState<SystemAlert[]>([]);
  const [searchGroups, setSearchGroups] = useState<
    Record<string, PaletteEntityItem[]>
  >({});

  // Track OS color scheme when theme === "system"
  useEffect(() => {
    if (typeof window === "undefined" || !window.matchMedia) return;
    const mq = window.matchMedia("(prefers-color-scheme: light)");
    const listener = (e: MediaQueryListEvent) =>
      setSystemPrefTheme(e.matches ? "light" : "dark");
    mq.addEventListener?.("change", listener);
    return () => mq.removeEventListener?.("change", listener);
  }, []);

  const resolvedTheme: "dark" | "light" =
    settings.theme === "system" ? systemPrefTheme : settings.theme;

  // Apply data-theme & data-accent directly on <html>
  useEffect(() => {
    const root = document.documentElement;
    root.dataset.theme = resolvedTheme;
    root.dataset.accent = settings.accent;
  }, [resolvedTheme, settings.accent]);

  // Responsive sidebar collapse when resizing under 1120px
  useEffect(() => {
    const onResize = () => {
      if (window.innerWidth < 1120) {
        setSidebarCollapsed(true);
      }
    };
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  // Bootstrap desktop runtime
  useEffect(() => {
    if (!isDesktopRuntime) return;
    let cancelled = false;

    Promise.all([
      coreApi.getAppBootstrap(),
      systemApi.getHostInfo().catch(() => null),
      coreApi.getMonitoringState().catch(() => null),
      systemApi.getSystemMetrics().catch(() => null),
    ])
      .then(([boot, host, monState, initialSnapshot]) => {
        if (cancelled) return;
        setBootstrap(boot);
        setSettings(boot.settings);
        setSidebarCollapsed(
          boot.settings.sidebarCollapsed || window.innerWidth < 1120,
        );
        if (isModuleId(boot.settings.startModule)) {
          setActiveModule(boot.settings.startModule);
        }
        if (host) setHostInfo(host);
        if (monState) setMonitoringState(monState);
        if (initialSnapshot) {
          setLatestMetrics(initialSnapshot);
          setMetricsRing([initialSnapshot]);
        }
      })
      .catch((err: unknown) => {
        if (cancelled) return;
        const normalized = normalizeNexusError(err);
        setBootstrapError(`${normalized.code}: ${normalized.message}`);
      });

    return () => {
      cancelled = true;
    };
  }, [isDesktopRuntime]);

  // Visibility-aware monitoring lifecycle
  const { isPageVisible } = useVisibilityMonitoring({
    activeModule,
    pauseWhenHidden: settings.polling.pauseWhenHidden,
    onStateUpdate: setMonitoringState,
  });

  // Subscribe to real-time backend push events
  useTauriEvent(
    nexusEvents.onMetricsTick,
    useCallback((snapshot: SystemMetricsSnapshot) => {
      setLatestMetrics(snapshot);
      setMetricsRing((prev) => {
        const next = [...prev, snapshot];
        return next.length > METRICS_RING_MAX
          ? next.slice(next.length - METRICS_RING_MAX)
          : next;
      });
    }, []),
  );

  useTauriEvent(
    nexusEvents.onPackageProgress,
    useCallback((event: PackageOperationProgressEvent) => {
      setActivePkgOp({
        operationId: event.operationId,
        stage: event.stage,
        percent: event.percent,
        finished: event.finished,
        success: event.success,
        errorMessage: event.errorMessage,
      });
      if (event.line) {
        setPkgConsoleLogs((prev) => {
          const next: PackageConsoleEntry[] = [
            ...prev,
            {
              id: `${event.operationId}-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
              operationId: event.operationId,
              stage: event.stage,
              line: event.line,
              isStderr: event.isStderr,
              timestampMs: Date.now(),
            },
          ];
          return next.length > PKG_CONSOLE_MAX
            ? next.slice(next.length - PKG_CONSOLE_MAX)
            : next;
        });
      }
    }, []),
  );

  useTauriEvent(
    nexusEvents.onAlert,
    useCallback(
      (alert: SystemAlert) => {
        setRecentAlerts((prev) => [alert, ...prev].slice(0, 20));
        pushToast({
          tone:
            alert.severity === "critical"
              ? "danger"
              : alert.severity === "warning"
                ? "warning"
                : "info",
          title: alert.title,
          detail: alert.message,
        });
      },
      [pushToast],
    ),
  );

  const updateSettings = useCallback(
    async (next: AppSettings, persist = true) => {
      setSettings(next);
      if (persist && isDesktopRuntime) {
        try {
          const saved = await coreApi.updateSettings(next);
          setSettings(saved);
        } catch (err) {
          const normalized = normalizeNexusError(err);
          pushToast({
            tone: "danger",
            title: "Failed to save settings",
            detail: normalized.message,
          });
          throw normalized;
        }
      }
    },
    [isDesktopRuntime, pushToast],
  );

  const setTheme = useCallback(
    (theme: ThemeMode) => {
      void updateSettings({ ...settings, theme }, isDesktopRuntime);
    },
    [settings, updateSettings, isDesktopRuntime],
  );

  const setAccent = useCallback(
    (accent: AccentColor) => {
      void updateSettings({ ...settings, accent }, isDesktopRuntime);
    },
    [settings, updateSettings, isDesktopRuntime],
  );

  const toggleSidebar = useCallback(() => {
    setSidebarCollapsed((prev) => {
      const next = !prev;
      if (isDesktopRuntime) {
        void coreApi
          .updateSettings({ ...settings, sidebarCollapsed: next })
          .catch(() => {});
      }
      return next;
    });
  }, [isDesktopRuntime, settings]);

  const navigate = useCallback(
    (moduleId: ModuleId, options?: { settingsTab?: SettingsTabId }) => {
      setActiveModule(moduleId);
      if (options?.settingsTab) {
        setSettingsTab(options.settingsTab);
      }
    },
    [],
  );

  const triggerViewRefresh = useCallback(() => {
    setRefreshCounter((c) => c + 1);
  }, []);

  const clearPkgConsole = useCallback(() => {
    setPkgConsoleLogs([]);
    setActivePkgOp((curr) => (curr?.finished ? null : curr));
  }, []);

  const registerSearchItems = useCallback(
    (group: PaletteEntityItem["group"], items: PaletteEntityItem[]) => {
      setSearchGroups((prev) => ({ ...prev, [group]: items }));
    },
    [],
  );

  const dynamicSearchItems = useMemo(
    () => Object.values(searchGroups).flat(),
    [searchGroups],
  );

  // Global keyboard shortcuts (DESIGN_SYSTEM.md 7.6)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      const key = e.key.toLowerCase();

      if (mod && key === "k") {
        e.preventDefault();
        setCommandPaletteOpen((open) => !open);
        return;
      }

      if (mod && key === "b" && !isTypingTarget(e.target)) {
        e.preventDefault();
        toggleSidebar();
        return;
      }

      if (mod && e.key === ",") {
        e.preventDefault();
        navigate("settings");
        return;
      }

      if (mod && e.key === "`") {
        e.preventDefault();
        navigate("terminal");
        return;
      }

      if (e.altKey && !mod && !e.shiftKey && /^[1-9]$/.test(e.key)) {
        const num = Number(e.key);
        const target = NAV_ITEMS.find((item) => item.altNumber === num);
        if (target) {
          e.preventDefault();
          navigate(target.id);
        }
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [toggleSidebar, navigate]);

  const value = useMemo<AppContextValue>(
    () => ({
      isDesktopRuntime,
      bootstrap,
      bootstrapError,
      hostInfo,
      settings,
      resolvedTheme,
      updateSettings,
      setTheme,
      setAccent,
      activeModule,
      navigate,
      settingsTab,
      setSettingsTab,
      sidebarCollapsed,
      toggleSidebar,
      commandPaletteOpen,
      setCommandPaletteOpen,
      monitoringState,
      isPageVisible,
      latestMetrics,
      metricsRing,
      refreshCounter,
      triggerViewRefresh,
      activePkgOp,
      pkgConsoleLogs,
      clearPkgConsole,
      registerSearchItems,
      dynamicSearchItems,
      recentAlerts,
    }),
    [
      isDesktopRuntime,
      bootstrap,
      bootstrapError,
      hostInfo,
      settings,
      resolvedTheme,
      updateSettings,
      setTheme,
      setAccent,
      activeModule,
      navigate,
      settingsTab,
      sidebarCollapsed,
      toggleSidebar,
      commandPaletteOpen,
      monitoringState,
      isPageVisible,
      latestMetrics,
      metricsRing,
      refreshCounter,
      triggerViewRefresh,
      activePkgOp,
      pkgConsoleLogs,
      clearPkgConsole,
      registerSearchItems,
      dynamicSearchItems,
      recentAlerts,
    ],
  );

  return <AppContext.Provider value={value}>{children}</AppContext.Provider>;
}

export function useApp(): AppContextValue {
  const ctx = useContext(AppContext);
  if (!ctx) {
    throw new Error("useApp must be used inside AppProvider");
  }
  return ctx;
}
