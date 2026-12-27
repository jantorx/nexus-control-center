import "@testing-library/jest-dom/vitest";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type {
  SoftwareAppDetail,
  SoftwareLibrarySnapshot,
  UninstallPlan,
} from "@/types";

const mocks = vi.hoisted(() => {
  const snapshot: SoftwareLibrarySnapshot = {
    generatedAtMs: Date.now(),
    totalApps: 2,
    totalInstances: 3,
    duplicatesMerged: 1,
    totalFootprintBytes: 850 * 1024 * 1024,
    bySourceCounts: { pacman: 1, flatpak: 2 },
    apps: [
      {
        canonicalId: "org.mozilla.firefox",
        name: "Firefox",
        genericName: "Web Browser",
        summary: "Fast, private web browser",
        description: "Mozilla Firefox browser.",
        developer: "Mozilla",
        homepage: "https://firefox.com",
        license: "MPL-2.0",
        iconName: "firefox",
        iconPath: null,
        categories: ["internet"],
        primarySource: "pacman",
        sources: ["pacman", "flatpak"],
        instances: [
          {
            source: "pacman",
            packageId: "firefox",
            version: "134.0-1",
            arch: "x86_64",
            installPath: "/usr/lib/firefox",
            desktopFilePath: "/usr/share/applications/firefox.desktop",
            binaryPath: "/usr/bin/firefox",
            installSizeBytes: 250 * 1024 * 1024,
            userDataBytes: 120 * 1024 * 1024,
            cacheBytes: 80 * 1024 * 1024,
            installedAtEpoch: 1730000000,
            originRepo: "extra",
            isPrimary: true,
            canLaunch: true,
            canUninstall: true,
          },
        ],
        version: "134.0-1",
        totalFootprintBytes: 450 * 1024 * 1024,
        installSizeBytes: 250 * 1024 * 1024,
        userDataBytes: 120 * 1024 * 1024,
        cacheBytes: 80 * 1024 * 1024,
        desktopFilePath: "/usr/share/applications/firefox.desktop",
        execCommand: "firefox",
        lastLaunchedEpoch: 1735000000,
        launchCount: 12,
        isEssential: false,
        isSystemComponent: false,
        updateAvailable: true,
        availableVersion: "134.0.1-1",
        deduplicationReason: "Matched desktop ID org.mozilla.firefox",
      },
      {
        canonicalId: "org.videolan.VLC",
        name: "VLC Media Player",
        genericName: "Media Player",
        summary: "Cross-platform multimedia player",
        description: "Play local media and network streams.",
        developer: "VideoLAN",
        homepage: "https://videolan.org",
        license: "GPL-2.0",
        iconName: "vlc",
        iconPath: null,
        categories: ["media"],
        primarySource: "flatpak",
        sources: ["flatpak"],
        instances: [
          {
            source: "flatpak",
            packageId: "org.videolan.VLC",
            version: "3.0.21",
            arch: "x86_64",
            installPath: "/var/lib/flatpak/app/org.videolan.VLC",
            desktopFilePath: null,
            binaryPath: null,
            installSizeBytes: 300 * 1024 * 1024,
            userDataBytes: 50 * 1024 * 1024,
            cacheBytes: 50 * 1024 * 1024,
            installedAtEpoch: 1732000000,
            originRepo: "flathub",
            isPrimary: true,
            canLaunch: true,
            canUninstall: true,
          },
        ],
        version: "3.0.21",
        totalFootprintBytes: 400 * 1024 * 1024,
        installSizeBytes: 300 * 1024 * 1024,
        userDataBytes: 50 * 1024 * 1024,
        cacheBytes: 50 * 1024 * 1024,
        desktopFilePath: null,
        execCommand: "flatpak run org.videolan.VLC",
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

  const detail: SoftwareAppDetail = {
    app: snapshot.apps[1]!,
    storageBreakdown: {
      canonicalId: "org.videolan.VLC",
      installBytes: 300 * 1024 * 1024,
      configBytes: 10 * 1024 * 1024,
      dataBytes: 40 * 1024 * 1024,
      cacheBytes: 50 * 1024 * 1024,
      logBytes: 0,
      sharedRuntimeBytes: 620 * 1024 * 1024,
      paths: [],
    },
    relatedPackages: ["org.kde.Platform"],
    reverseDependencies: [],
    desktopEntries: [],
    permissions: ["network", "pulseaudio"],
  };

  const uninstallPlan: UninstallPlan = {
    planHash: "sha256-plan-vlc",
    canonicalId: "org.videolan.VLC",
    targetSource: "flatpak",
    packageId: "org.videolan.VLC",
    commandPreview: ["flatpak", "uninstall", "-y", "org.videolan.VLC"],
    requiresElevation: false,
    affectedPackages: ["org.videolan.VLC"],
    reverseDependencies: [],
    estimatedReclaimBytes: 300 * 1024 * 1024,
    optionalUserDataPaths: [
      {
        path: "~/.var/app/org.videolan.VLC",
        kind: "data",
        sizeBytes: 50 * 1024 * 1024,
        exists: true,
        isWritable: true,
        isSafeToClean: true,
        description: "Flatpak user data directory",
      },
    ],
    isEssential: false,
    riskLevel: "safe",
    warnings: [],
  };

  return { snapshot, detail, uninstallPlan };
});

vi.mock("@/lib/tauri", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/tauri")>();
  return {
    ...actual,
    isTauriRuntime: () => true,
    coreApi: {
      ...actual.coreApi,
      getAppBootstrap: vi.fn().mockRejectedValue(new Error("skip")),
      setMonitoringMode: vi.fn().mockResolvedValue({
        mode: "active",
        activeModule: "software",
        currentIntervalMs: 1000,
        isRunning: true,
        samplesRecorded: 0,
      }),
      getMonitoringState: vi.fn().mockResolvedValue(null),
      openPathSafely: vi.fn().mockResolvedValue(undefined),
    },
    systemApi: {
      ...actual.systemApi,
      getHostInfo: vi.fn().mockResolvedValue(null),
      getSystemMetrics: vi.fn().mockResolvedValue(null),
    },
    softwareApi: {
      ...actual.softwareApi,
      getSoftwareLibrary: vi.fn().mockResolvedValue(mocks.snapshot),
      getSoftwareDetail: vi.fn().mockResolvedValue(mocks.detail),
      planSoftwareUninstall: vi.fn().mockResolvedValue(mocks.uninstallPlan),
      executeSoftwareUninstall: vi.fn().mockResolvedValue({
        success: true,
        canonicalId: "org.videolan.VLC",
        source: "flatpak",
        packageId: "org.videolan.VLC",
        reclaimedBytes: 300 * 1024 * 1024,
        removedDataPaths: [],
        outputSummary: "Removed org.videolan.VLC",
        durationMs: 420,
      }),
    },
    nexusEvents: {
      onMetricsTick: vi.fn().mockResolvedValue(() => {}),
      onTerminalOutput: vi.fn().mockResolvedValue(() => {}),
      onTerminalExit: vi.fn().mockResolvedValue(() => {}),
      onPackageProgress: vi.fn().mockResolvedValue(() => {}),
      onAutomationEvent: vi.fn().mockResolvedValue(() => {}),
      onAlert: vi.fn().mockResolvedValue(() => {}),
    },
  };
});

import { ToastProvider } from "@/design-system";
import { AppProvider } from "@/context/AppContext";
import { SoftwareLibraryView } from "./SoftwareLibraryView";

describe("SoftwareLibraryView filtering, detail drawer, and safe uninstall", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("filters apps by source & search, opens DetailDrawer with shared runtime note, and triggers safe uninstall modal", async () => {
    render(
      <ToastProvider>
        <AppProvider>
          <SoftwareLibraryView />
        </AppProvider>
      </ToastProvider>,
    );

    await waitFor(() => {
      expect(screen.getByText("Firefox")).toBeInTheDocument();
      expect(screen.getByText("VLC Media Player")).toBeInTheDocument();
    });

    // Source pill filter (Pacman shows only Firefox)
    fireEvent.click(screen.getByRole("button", { name: /Pacman/i }));
    expect(screen.getByText("Firefox")).toBeInTheDocument();
    expect(screen.queryByText("VLC Media Player")).not.toBeInTheDocument();

    // Reset to All Sources
    fireEvent.click(screen.getByRole("button", { name: /All Sources/i }));
    expect(screen.getByText("VLC Media Player")).toBeInTheDocument();

    // Search filter
    const filterInput = screen.getByPlaceholderText(
      /Filter applications by name/i,
    );
    fireEvent.change(filterInput, { target: { value: "vlc" } });

    expect(screen.queryByText("Firefox")).not.toBeInTheDocument();
    expect(screen.getByText("VLC Media Player")).toBeInTheDocument();

    // Open Detail Drawer via Inspect button
    fireEvent.click(screen.getByRole("button", { name: "Inspect" }));

    await waitFor(() => {
      expect(screen.getByText("Honest Storage Breakdown")).toBeInTheDocument();
      expect(screen.getByText("Shared Runtime")).toBeInTheDocument();
    });

    // Trigger Safe Uninstall workflow
    fireEvent.click(screen.getByRole("button", { name: "Uninstall" }));

    await waitFor(() => {
      expect(
        screen.getByText("Uninstall VLC Media Player?"),
      ).toBeInTheDocument();
      expect(screen.getByTestId("confirm-command-preview")).toHaveTextContent(
        "flatpak uninstall -y org.videolan.VLC",
      );
    });

    // Optional user-data removal checkbox must default to UNCHECKED
    const userDataCheckbox = screen.getByRole("checkbox", {
      name: /Also remove user config & data/i,
    });
    expect(userDataCheckbox).not.toBeChecked();
  });
});
