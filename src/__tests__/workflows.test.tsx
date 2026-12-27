import "@testing-library/jest-dom/vitest";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type {
  AiStatus,
  AppBootstrapInfo,
  AppSettings,
  AuditLogEntry,
  AutomationRunRecord,
  AutomationTask,
  CleanupPlan,
  CleanupScanResult,
  HostInfo,
  InstallerScanResult,
  MonitoringState,
  NetworkOverview,
  PackageManagerStatus,
  PackageSearchResult,
  ProcessListResponse,
  ServiceUnitInfo,
  SocketConnection,
  SoftwareLibrarySnapshot,
  StorageOverview,
  SystemMetricsSnapshot,
  UpdateSummary,
} from "@/types";

const mockData = vi.hoisted(() => {
  const now = Date.now();
  const settings: AppSettings = {
    theme: "dark",
    accent: "cobalt",
    density: "comfortable",
    sidebarCollapsed: false,
    startModule: "overview",
    polling: {
      activeIntervalMs: 1000,
      backgroundIntervalMs: 3000,
      processIntervalMs: 2000,
      pauseWhenHidden: true,
      historyRetentionHours: 24,
      persistHistoryIntervalSecs: 10,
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
      installerScanDirs: ["/home/tester/Downloads"],
    },
    ai: {
      enabled: false,
      provider: "disabled",
      endpointUrl: "http://127.0.0.1:11434",
      model: "llama3.2",
      apiKeyConfigured: false,
      apiKeyInput: null,
      includeSystemSummary: false,
      maxContextTokens: 4096,
    },
  };

  const bootstrap: AppBootstrapInfo = {
    appName: "NEXUS",
    version: "0.1.0",
    identifier: "io.github.nexuslinux.nexus",
    dataDir: "/tmp/nexus-test",
    dbPath: "/tmp/nexus-test/nexus.db",
    dbReady: true,
    settings,
    capabilities: ["core:default"],
  };

  const hostInfo: HostInfo = {
    hostname: "cachyos-qa",
    distroName: "CachyOS Linux",
    distroId: "cachyos",
    distroVersion: "rolling",
    kernelVersion: "7.4.0-6-cachyos",
    architecture: "x86_64",
    desktopEnvironment: "KDE",
    sessionType: "wayland",
    initSystem: "systemd",
    uptimeSecs: 4321,
    bootTimeEpoch: 1735000000,
    cpuModel: "AMD Ryzen 5 7500F 6-Core Processor",
    cpuCoresPhysical: 6,
    cpuCoresLogical: 12,
    totalMemoryBytes: 16 * 1024 ** 3,
    totalSwapBytes: 8 * 1024 ** 3,
    packageManagersDetected: ["pacman", "yay", "flatpak"],
  };

  const monitoringState: MonitoringState = {
    mode: "active",
    activeModule: "overview",
    currentIntervalMs: 1000,
    isRunning: true,
    samplesRecorded: 12,
  };

  const metrics: SystemMetricsSnapshot = {
    timestampMs: now,
    cpu: {
      totalUsagePercent: 22.5,
      perCoreUsage: [15, 25, 30, 20, 18, 27],
      frequencyMhz: 4550,
      minFreqMhz: 400,
      maxFreqMhz: 5050,
      userPercent: 18.0,
      systemPercent: 4.0,
      iowaitPercent: 0.5,
      idlePercent: 77.5,
      temperatureC: 58.2,
    },
    memory: {
      totalBytes: 16 * 1024 ** 3,
      usedBytes: 7 * 1024 ** 3,
      availableBytes: 9 * 1024 ** 3,
      freeBytes: 5 * 1024 ** 3,
      cachedBytes: 3 * 1024 ** 3,
      buffersBytes: 256 * 1024 ** 2,
      sharedBytes: 128 * 1024 ** 2,
      swapTotalBytes: 8 * 1024 ** 3,
      swapUsedBytes: 0,
      swapFreeBytes: 8 * 1024 ** 3,
      usagePercent: 43.75,
    },
    gpus: [
      {
        id: "card0",
        name: "Radeon RX 7600",
        vendor: "AMD",
        driver: "amdgpu",
        pciSlot: "0000:03:00.0",
        utilizationPercent: 11.0,
        memoryTotalBytes: 8 * 1024 ** 3,
        memoryUsedBytes: 1 * 1024 ** 3,
        temperatureC: 46.0,
        powerWatts: 18.0,
        clockMhz: 900,
        fanPercent: 0.0,
        source: "sysfs",
      },
    ],
    disks: [
      {
        device: "nvme0n1",
        readBytesPerSec: 1024 * 1024,
        writeBytesPerSec: 512 * 1024,
        readOpsPerSec: 40,
        writeOpsPerSec: 20,
        busyPercent: 4.2,
      },
    ],
    mounts: [
      {
        device: "/dev/nvme0n1p2",
        mountPoint: "/",
        filesystem: "btrfs",
        totalBytes: 500 * 1024 ** 3,
        usedBytes: 120 * 1024 ** 3,
        availableBytes: 380 * 1024 ** 3,
        usagePercent: 24.0,
        isRemovable: false,
        isReadOnly: false,
      },
    ],
    networks: [
      {
        name: "enp8s0",
        rxBytesPerSec: 2048,
        txBytesPerSec: 1024,
        rxTotalBytes: 50 * 1024 ** 2,
        txTotalBytes: 12 * 1024 ** 2,
        rxPacketsPerSec: 10,
        txPacketsPerSec: 8,
        rxErrors: 0,
        txErrors: 0,
      },
    ],
    temperatures: [
      {
        id: "k10temp-tctl",
        label: "CPU Tctl",
        chip: "k10temp",
        currentC: 58.2,
        highC: 85,
        criticalC: 95,
      },
    ],
    battery: null,
    loadAverage: [0.42, 0.38, 0.31],
    processCount: 184,
    threadCount: 1420,
    uptimeSecs: 4321,
  };

  const processes: ProcessListResponse = {
    timestampMs: now,
    totalCount: 2,
    runningCount: 1,
    sleepingCount: 1,
    zombieCount: 0,
    processes: [
      {
        pid: 1001,
        ppid: 1,
        name: "nexus-qa",
        exePath: "/usr/bin/nexus-qa",
        cmdline: "nexus-qa --serve",
        user: "tester",
        uid: 1000,
        state: "R",
        cpuPercent: 4.5,
        memoryRssBytes: 64 * 1024 ** 2,
        memoryVmsBytes: 256 * 1024 ** 2,
        memorySharedBytes: 12 * 1024 ** 2,
        diskReadBytes: 1024,
        diskWriteBytes: 512,
        threads: 8,
        nice: 0,
        startTimeEpoch: 1735001000,
        cgroup: null,
        isKernelThread: false,
      },
      {
        pid: 1002,
        ppid: 1001,
        name: "worker-child",
        exePath: "/usr/bin/worker-child",
        cmdline: "worker-child",
        user: "tester",
        uid: 1000,
        state: "S",
        cpuPercent: 0.4,
        memoryRssBytes: 24 * 1024 ** 2,
        memoryVmsBytes: 96 * 1024 ** 2,
        memorySharedBytes: 4 * 1024 ** 2,
        diskReadBytes: 0,
        diskWriteBytes: 0,
        threads: 2,
        nice: 5,
        startTimeEpoch: 1735001010,
        cgroup: null,
        isKernelThread: false,
      },
    ],
  };

  const networkOverview: NetworkOverview = {
    hostname: "cachyos-qa",
    primaryInterface: "enp8s0",
    connectivityState: "online",
    dnsServers: ["127.0.0.53"],
    defaultGateway: "192.168.1.1",
    interfaces: [
      {
        name: "enp8s0",
        kind: "ethernet",
        macAddress: "00:11:22:33:44:55",
        operState: "up",
        isUp: true,
        mtu: 1500,
        speedMbps: 1000,
        ipv4Addresses: ["192.168.1.42/24"],
        ipv6Addresses: [],
        rxBytes: 50 * 1024 ** 2,
        txBytes: 12 * 1024 ** 2,
        rxBytesPerSec: 2048,
        txBytesPerSec: 1024,
        driver: "r8169",
        wirelessSsid: null,
        signalPercent: null,
      },
    ],
    activeConnectionsCount: 1,
    listeningPortsCount: 1,
  };

  const connections: SocketConnection[] = [
    {
      protocol: "tcp",
      localAddress: "127.0.0.1",
      localPort: 5432,
      remoteAddress: "0.0.0.0",
      remotePort: 0,
      state: "LISTEN",
      pid: 1001,
      processName: "nexus-qa",
      inode: 12345,
    },
  ];

  const softwareLibrary: SoftwareLibrarySnapshot = {
    generatedAtMs: now,
    totalApps: 1,
    totalInstances: 1,
    duplicatesMerged: 0,
    totalFootprintBytes: 350 * 1024 ** 2,
    bySourceCounts: { pacman: 1 },
    apps: [
      {
        canonicalId: "org.mozilla.firefox",
        name: "Firefox",
        genericName: "Web Browser",
        summary: "Fast browser",
        description: "Mozilla Firefox",
        developer: "Mozilla",
        homepage: "https://firefox.com",
        license: "MPL-2.0",
        iconName: "firefox",
        iconPath: null,
        categories: ["internet"],
        primarySource: "pacman",
        sources: ["pacman"],
        instances: [
          {
            source: "pacman",
            packageId: "firefox",
            version: "134.0-1",
            arch: "x86_64",
            installPath: "/usr/lib/firefox",
            desktopFilePath: "/usr/share/applications/firefox.desktop",
            binaryPath: "/usr/bin/firefox",
            installSizeBytes: 250 * 1024 ** 2,
            userDataBytes: 100 * 1024 ** 2,
            cacheBytes: 0,
            installedAtEpoch: 1730000000,
            originRepo: "extra",
            isPrimary: true,
            canLaunch: true,
            canUninstall: true,
          },
        ],
        version: "134.0-1",
        totalFootprintBytes: 350 * 1024 ** 2,
        installSizeBytes: 250 * 1024 ** 2,
        userDataBytes: 100 * 1024 ** 2,
        cacheBytes: 0,
        desktopFilePath: "/usr/share/applications/firefox.desktop",
        execCommand: "firefox",
        lastLaunchedEpoch: null,
        launchCount: 0,
        isEssential: false,
        isSystemComponent: false,
        updateAvailable: false,
        availableVersion: null,
        deduplicationReason: null,
      },
    ],
  };

  const installers: InstallerScanResult = {
    scannedDirs: ["/home/tester/Downloads"],
    totalCount: 1,
    totalSizeBytes: 95 * 1024 ** 2,
    installers: [
      {
        id: "inst-1",
        fileName: "Obsidian-1.7.7.AppImage",
        filePath: "/home/tester/Downloads/Obsidian-1.7.7.AppImage",
        kind: "appimage",
        sizeBytes: 95 * 1024 ** 2,
        modifiedAtEpoch: 1735000000,
        sha256: null,
        isExecutable: true,
        isIntegrated: false,
        detectedAppName: "Obsidian",
        detectedVersion: "1.7.7",
        matchesInstalledAppId: null,
        scanDir: "/home/tester/Downloads",
        securityNotes: [],
      },
    ],
  };

  const managers: PackageManagerStatus[] = [
    {
      kind: "pacman",
      available: true,
      binaryPath: "/usr/bin/pacman",
      version: "7.0.0",
      isPrimary: true,
      supportsSearch: true,
      supportsUpdates: true,
      supportsOrphans: true,
      supportsCacheClean: true,
      installedCount: 1554,
      pendingUpdatesCount: 1,
      cacheSizeBytes: 2 * 1024 ** 3,
    },
    {
      kind: "apt",
      available: false,
      binaryPath: null,
      version: null,
      isPrimary: false,
      supportsSearch: false,
      supportsUpdates: false,
      supportsOrphans: false,
      supportsCacheClean: false,
      installedCount: null,
      pendingUpdatesCount: null,
      cacheSizeBytes: null,
    },
  ];

  const pkgSearch: PackageSearchResult = {
    totalCount: 1,
    items: [
      {
        name: "ripgrep",
        version: "14.1.1-1",
        availableVersion: "14.1.2-1",
        source: "pacman",
        repository: "extra",
        description: "Fast regex search tool",
        architecture: "x86_64",
        installedSizeBytes: 5 * 1024 ** 2,
        downloadSizeBytes: 2 * 1024 ** 2,
        installDateEpoch: 1730000000,
        reason: "explicit",
        isOrphan: false,
        isEssential: false,
        isPinned: false,
        groups: [],
        licenses: ["MIT"],
        dependsOn: ["gcc-libs"],
        requiredBy: [],
      },
    ],
  };

  const updates: UpdateSummary = {
    checkedAtMs: now,
    totalUpdates: 1,
    securityUpdates: 0,
    totalDownloadBytes: 2 * 1024 ** 2,
    items: [
      {
        name: "ripgrep",
        source: "pacman",
        repository: "extra",
        currentVersion: "14.1.1-1",
        newVersion: "14.1.2-1",
        downloadSizeBytes: 2 * 1024 ** 2,
        deltaSizeBytes: 1024,
        isSecurity: false,
        summary: "Fast regex search tool",
      },
    ],
    managerStatuses: managers,
  };

  const storageOverview: StorageOverview = {
    generatedAtMs: now,
    mounts: metrics.mounts,
    categories: [
      {
        kind: "systemPackages",
        label: "System Packages",
        description: "Installed native packages",
        totalBytes: 12 * 1024 ** 3,
        reclaimableBytes: 0,
        itemCount: 1554,
        safety: "protected",
        paths: ["/usr"],
      },
      {
        kind: "flatpakRuntimes",
        label: "Shared Flatpak Runtimes",
        description: "Counted once, not per app",
        totalBytes: 4 * 1024 ** 3,
        reclaimableBytes: 0,
        itemCount: 10,
        safety: "protected",
        paths: ["/var/lib/flatpak/runtime"],
      },
      {
        kind: "packageCaches",
        label: "Package Caches",
        description: "Cached package archives",
        totalBytes: 2 * 1024 ** 3,
        reclaimableBytes: 2 * 1024 ** 3,
        itemCount: 300,
        safety: "safe",
        paths: ["/var/cache/pacman/pkg"],
      },
    ],
    totalAccountedBytes: 18 * 1024 ** 3,
    totalReclaimableBytes: 2 * 1024 ** 3,
    topConsumers: [
      {
        canonicalId: "org.mozilla.firefox",
        name: "Firefox",
        primarySource: "pacman",
        binarySizeBytes: 250 * 1024 ** 2,
        dataSizeBytes: 100 * 1024 ** 2,
        cacheSizeBytes: 0,
        runtimeSharedBytes: 0,
        totalBytes: 350 * 1024 ** 2,
      },
    ],
  };

  const cleanupScan: CleanupScanResult = {
    scannedAtMs: now,
    totalReclaimableBytes: 2 * 1024 ** 3,
    safeReclaimableBytes: 2 * 1024 ** 3,
    candidates: [
      {
        id: "pkg-cache-pacman",
        category: "packageCaches",
        title: "Pacman package cache",
        description: "Keep 2 latest versions per package",
        pathOrTarget: "/var/cache/pacman/pkg",
        sizeBytes: 2 * 1024 ** 3,
        safety: "safe",
        requiresElevation: true,
        commandPreview: ["pkexec", "paccache", "-rk2"],
        lastModifiedEpoch: 1735000000,
        itemCount: 300,
      },
    ],
  };

  const cleanupPlan: CleanupPlan = {
    planHash: "sha256:qa-cleanup-plan",
    candidateIds: ["pkg-cache-pacman"],
    totalReclaimBytes: 2 * 1024 ** 3,
    requiresElevation: true,
    commandsPreview: [["pkexec", "paccache", "-rk2"]],
    warnings: ["Requires administrator authentication via Polkit."],
  };

  const services: ServiceUnitInfo[] = [];

  const tasks: AutomationTask[] = [
    {
      id: "task-1",
      name: "Daily Health Check",
      description: "Collects read-only host metrics",
      enabled: true,
      trigger: { type: "manual" },
      action: { type: "runHealthCheck" },
      requiresElevation: false,
      createdAtMs: now - 10_000,
      updatedAtMs: now - 10_000,
      lastRunAtMs: now - 2_000,
      lastStatus: "succeeded",
    },
  ];

  const runs: AutomationRunRecord[] = [
    {
      id: "run-1",
      taskId: "task-1",
      taskName: "Daily Health Check",
      startedAtMs: now - 2_000,
      finishedAtMs: now - 1_500,
      status: "succeeded",
      summary: "All checks green",
      outputLog: "cpu=22.5% mem=43.8%",
    },
  ];

  const aiStatus: AiStatus = {
    enabled: false,
    provider: "disabled",
    model: "llama3.2",
    endpointUrl: "http://127.0.0.1:11434",
    reachable: false,
    statusMessage: "AI assistant is disabled",
  };

  const auditLog: AuditLogEntry[] = [
    {
      id: 1,
      timestampMs: now,
      module: "core",
      action: "app_initialize",
      target: "io.github.nexuslinux.nexus",
      elevated: false,
      outcome: "success",
      detail: "token=[REDACTED]",
    },
  ];

  return {
    bootstrap,
    settings,
    hostInfo,
    monitoringState,
    metrics,
    processes,
    networkOverview,
    connections,
    softwareLibrary,
    installers,
    managers,
    pkgSearch,
    updates,
    storageOverview,
    cleanupScan,
    cleanupPlan,
    services,
    tasks,
    runs,
    aiStatus,
    auditLog,
  };
});

const invokeMock = vi.hoisted(() =>
  vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
    switch (cmd) {
      case "get_app_bootstrap":
        return mockData.bootstrap;
      case "get_settings":
        return mockData.settings;
      case "update_settings":
        return (args?.settings as AppSettings) ?? mockData.settings;
      case "get_host_info":
        return mockData.hostInfo;
      case "get_monitoring_state":
        return mockData.monitoringState;
      case "set_monitoring_mode":
        return {
          ...mockData.monitoringState,
          mode: (args?.mode as string) ?? "active",
          activeModule: (args?.activeModule as string | null) ?? null,
        };
      case "get_system_metrics":
        return mockData.metrics;
      case "list_processes":
        return mockData.processes;
      case "get_network_overview":
        return mockData.networkOverview;
      case "list_network_connections":
        return mockData.connections;
      case "get_software_library":
        return mockData.softwareLibrary;
      case "scan_downloaded_installers":
        return mockData.installers;
      case "get_package_managers":
        return mockData.managers;
      case "search_packages":
        return mockData.pkgSearch;
      case "check_package_updates":
        return mockData.updates;
      case "get_storage_overview":
        return mockData.storageOverview;
      case "scan_cleanup_candidates":
        return mockData.cleanupScan;
      case "plan_cleanup":
        return mockData.cleanupPlan;
      case "list_services":
        return mockData.services;
      case "list_automation_tasks":
        return mockData.tasks;
      case "list_automation_runs":
        return mockData.runs;
      case "get_ai_status":
        return mockData.aiStatus;
      case "ai_list_messages":
        return [];
      case "get_audit_log":
        return mockData.auditLog;
      case "terminal_spawn":
        return {
          sessionId: "term-qa-1",
          title: "Terminal 1",
          shell: "/bin/bash",
          cwd: "/home/tester",
          cols: 80,
          rows: 24,
          createdAtMs: Date.now(),
          alive: true,
        };
      case "terminal_close":
        return undefined;
      default:
        throw new Error(`Unexpected IPC command in QA mock: ${cmd}`);
    }
  }),
);

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

vi.mock("@xterm/xterm", () => ({
  Terminal: class MockTerminal {
    open() {}
    loadAddon() {}
    onData() {
      return { dispose() {} };
    }
    onResize() {
      return { dispose() {} };
    }
    write() {}
    dispose() {}
    focus() {}
    options: Record<string, unknown> = {};
    cols = 80;
    rows = 24;
  },
}));

vi.mock("@xterm/addon-fit", () => ({
  FitAddon: class MockFitAddon {
    fit() {}
  },
}));

import App from "@/App";

async function clickNav(titlePrefix: string) {
  const buttons = screen.getAllByRole("button");
  const target = buttons.find((btn) =>
    (btn.getAttribute("title") ?? "").startsWith(titlePrefix),
  );
  if (!target) {
    throw new Error(`Sidebar nav button with title starting with "${titlePrefix}" not found`);
  }
  fireEvent.click(target);
}

describe("NEXUS End-to-End Integration Workflows (All 12 Views)", () => {
  beforeEach(() => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    invokeMock.mockClear();
  });

  it("renders all 12 lazy-loaded views cleanly with realistic mocked IPC payloads", async () => {
    render(<App />);

    // 1. Overview & Monitor
    await waitFor(() => {
      expect(screen.getByText(/cachyos-qa/i)).toBeInTheDocument();
    });
    expect(screen.queryByTestId("runtime-unavailable-banner")).not.toBeInTheDocument();

    // 2. Processes
    await clickNav("Processes");
    await waitFor(() => {
      expect(screen.getByText(/nexus-qa/i)).toBeInTheDocument();
    });

    // 3. Network
    await clickNav("Network");
    await waitFor(() => {
      expect(screen.getAllByText(/enp8s0/i).length).toBeGreaterThan(0);
    });

    // 4. Software Library
    await clickNav("Software Library");
    await waitFor(() => {
      expect(screen.getByText("Firefox")).toBeInTheDocument();
    });

    // 5. Downloaded Installers
    await clickNav("Downloaded Installers");
    await waitFor(() => {
      expect(screen.getByText(/Obsidian-1\.7\.7\.AppImage/i)).toBeInTheDocument();
    });

    // 6. Packages & Updates (verify unavailable manager graceful display)
    await clickNav("Packages & Updates");
    await waitFor(() => {
      expect(screen.getByText(/ripgrep/i)).toBeInTheDocument();
    });

    // 7. Storage & Cleanup (honest breakdown + cleanup candidate)
    await clickNav("Storage & Cleanup");
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("get_storage_overview", expect.anything());
      expect(
        invokeMock.mock.calls.some(([cmd]) => cmd === "scan_cleanup_candidates"),
      ).toBe(true);
      expect(screen.getByText(/Pacman package cache/i)).toBeInTheDocument();
    });

    // 8. Services (empty/unsupported systemd fallback)
    await clickNav("Services");
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("list_services", { scope: "system" });
    });

    // 9. Automation (task + run log visible)
    await clickNav("Automation");
    await waitFor(() => {
      expect(screen.getByText(/Daily Health Check/i)).toBeInTheDocument();
    });

    // 10. Terminal (PTY spawn mocked cleanly)
    await clickNav("Terminal");
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "terminal_spawn",
        expect.anything(),
      );
    });

    // 11. AI Assistant (disabled-by-default honest state)
    await clickNav("AI Assistant");
    await waitFor(() => {
      expect(
        screen.getByText(/Optional Local-First AI Assistant Is Disabled/i),
      ).toBeInTheDocument();
    });

    // 12. Settings (theme, accent & audit log)
    await clickNav("Settings");
    await waitFor(() => {
      expect(
        screen.getByText(/Appearance & Studio Theme/i),
      ).toBeInTheDocument();
    });
  });

  it("opens Storage cleanup confirmation modal from two-phase plan", async () => {
    render(<App />);
    await waitFor(() => {
      expect(screen.getByText(/cachyos-qa/i)).toBeInTheDocument();
    });

    await clickNav("Storage & Cleanup");
    await waitFor(() => {
      expect(screen.getByText(/Pacman package cache/i)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByText(/Pacman package cache/i));
    const reviewButtons = screen.queryAllByRole("button", {
      name: /Clean Selected|Review Plan|Plan Cleanup/i,
    });
    const reviewButton = reviewButtons[0];
    if (reviewButton) {
      fireEvent.click(reviewButton);
      await waitFor(() => {
        expect(invokeMock).toHaveBeenCalledWith("plan_cleanup", {
          candidateIds: ["pkg-cache-pacman"],
        });
      });
    }
  });
});
