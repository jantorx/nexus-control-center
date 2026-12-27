import React, { Suspense, lazy } from "react";
import { AppProvider, useApp } from "@/context/AppContext";
import { ToastProvider, ViewSkeleton } from "@/design-system";
import { AppShell } from "@/layout/AppShell";
import type { ModuleId } from "@/lib/navigation";

const OverviewView = lazy(() => import("@/features/overview/OverviewView"));
const ProcessesView = lazy(() => import("@/features/processes/ProcessesView"));
const NetworkView = lazy(() => import("@/features/network/NetworkView"));
const SoftwareLibraryView = lazy(
  () => import("@/features/software/SoftwareLibraryView"),
);
const DownloadsView = lazy(() => import("@/features/downloads/DownloadsView"));
const PackagesView = lazy(() => import("@/features/packages/PackagesView"));
const StorageView = lazy(() => import("@/features/storage/StorageView"));
const ServicesView = lazy(() => import("@/features/services/ServicesView"));
const AutomationView = lazy(
  () => import("@/features/automation/AutomationView"),
);
const TerminalView = lazy(() => import("@/features/terminal/TerminalView"));
const AssistantView = lazy(() => import("@/features/assistant/AssistantView"));
const SettingsView = lazy(() => import("@/features/settings/SettingsView"));

const VIEW_MAP: Record<ModuleId, React.LazyExoticComponent<React.ComponentType>> =
  {
    overview: OverviewView,
    processes: ProcessesView,
    network: NetworkView,
    software: SoftwareLibraryView,
    downloads: DownloadsView,
    packages: PackagesView,
    storage: StorageView,
    services: ServicesView,
    automation: AutomationView,
    terminal: TerminalView,
    assistant: AssistantView,
    settings: SettingsView,
  };

function ActiveModuleRouter() {
  const { activeModule } = useApp();
  const ActiveComponent = VIEW_MAP[activeModule];

  return (
    <Suspense fallback={<ViewSkeleton />}>
      <ActiveComponent />
    </Suspense>
  );
}

export function App() {
  return (
    <ToastProvider>
      <AppProvider>
        <AppShell>
          <ActiveModuleRouter />
        </AppShell>
      </AppProvider>
    </ToastProvider>
  );
}

export default App;
