import "@testing-library/jest-dom/vitest";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { AppSettings } from "@/types";
import { ACCENT_PRESETS } from "@/lib/navigation";

const updateSettingsMock = vi.fn(async (s: AppSettings) => s);

vi.mock("@/lib/tauri", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/tauri")>();
  return {
    ...actual,
    isTauriRuntime: () => true,
    coreApi: {
      ...actual.coreApi,
      getAppBootstrap: vi.fn().mockRejectedValue(new Error("skip")),
      updateSettings: (settings: AppSettings) => updateSettingsMock(settings),
      setMonitoringMode: vi.fn().mockResolvedValue(null),
      getMonitoringState: vi.fn().mockResolvedValue(null),
      getAuditLog: vi.fn().mockResolvedValue([]),
    },
    systemApi: {
      ...actual.systemApi,
      getHostInfo: vi.fn().mockResolvedValue(null),
      getSystemMetrics: vi.fn().mockResolvedValue(null),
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
import { SettingsView } from "./SettingsView";

describe("SettingsView theme, 6 accent swatches, and persistence", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    document.documentElement.dataset.theme = "dark";
    document.documentElement.dataset.accent = "cobalt";
  });

  it("switches dark/light themes and all 6 accent presets live on <html> and persists settings", async () => {
    render(
      <ToastProvider>
        <AppProvider>
          <SettingsView />
        </AppProvider>
      </ToastProvider>,
    );

    // Switch to Light theme
    fireEvent.click(screen.getByRole("tab", { name: "Light" }));
    await waitFor(() => {
      expect(document.documentElement.dataset.theme).toBe("light");
    });

    // Switch through all 6 accent colors
    for (const preset of ACCENT_PRESETS) {
      fireEvent.click(screen.getByTestId(`accent-swatch-${preset.id}`));
      await waitFor(() => {
        expect(document.documentElement.dataset.accent).toBe(preset.id);
      });
    }

    expect(updateSettingsMock).toHaveBeenCalled();

    // Navigate to Software & Safety and add a scan directory
    fireEvent.click(screen.getByRole("button", { name: "Software & Safety" }));
    const dirInput = screen.getByPlaceholderText(/Add folder path/i);
    fireEvent.change(dirInput, { target: { value: "~/Applications" } });
    fireEvent.click(screen.getByRole("button", { name: "Add Folder" }));

    expect(screen.getByText("~/Applications")).toBeInTheDocument();

    // Explicit save button appears and persists updated installerScanDirs
    fireEvent.click(screen.getByRole("button", { name: "Save Changes" }));
    await waitFor(() => {
      const lastCall = updateSettingsMock.mock.calls.at(-1)?.[0];
      expect(lastCall?.security.installerScanDirs).toContain("~/Applications");
    });
  });
});
