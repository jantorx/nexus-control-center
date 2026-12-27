import React from "react";
import {
  Activity,
  AppWindow,
  Boxes,
  Cpu,
  Download,
  HardDrive,
  Network,
  PanelLeftClose,
  PanelLeftOpen,
  ServerCog,
  Settings,
  Sparkles,
  Terminal,
  Workflow,
} from "lucide-react";
import { cn } from "@/lib/cn";
import {
  NAV_GROUPS,
  NAV_ITEMS,
  type ModuleId,
} from "@/lib/navigation";
import { useApp } from "@/context/AppContext";
import { Badge, IconButton } from "@/design-system";

const MODULE_ICONS: Record<ModuleId, React.ComponentType<{ className?: string }>> = {
  overview: Activity,
  processes: Cpu,
  network: Network,
  software: AppWindow,
  downloads: Download,
  packages: Boxes,
  storage: HardDrive,
  services: ServerCog,
  automation: Workflow,
  terminal: Terminal,
  assistant: Sparkles,
  settings: Settings,
};

export function Sidebar() {
  const {
    activeModule,
    navigate,
    sidebarCollapsed,
    toggleSidebar,
    hostInfo,
    monitoringState,
    isDesktopRuntime,
    settings,
  } = useApp();

  const settingsItem = NAV_ITEMS.find((i) => i.id === "settings");
  const SettingsIcon = MODULE_ICONS.settings;

  return (
    <aside
      aria-label="Primary Navigation"
      style={{
        width: sidebarCollapsed
          ? "var(--sidebar-collapsed)"
          : "var(--sidebar-width)",
      }}
      className="flex h-full shrink-0 flex-col border-r border-border-subtle bg-sidebar transition-[width] duration-base ease-studio select-none"
    >
      {/* Brand Header */}
      <div className="flex h-12 shrink-0 items-center justify-between border-b border-border-subtle px-3">
        {!sidebarCollapsed ? (
          <div className="flex items-center gap-2 min-w-0">
            <span
              className="flex h-6 w-6 shrink-0 items-center justify-center rounded-control bg-accent text-[11px] font-bold tracking-tight text-accent-fg"
              aria-hidden="true"
            >
              N
            </span>
            <div className="min-w-0 leading-none">
              <span className="block text-[13px] font-semibold tracking-[-0.01em] text-ink-primary">
                NEXUS
              </span>
              <span className="block mt-0.5 text-[10px] text-ink-tertiary">
                Control Center
              </span>
            </div>
          </div>
        ) : (
          <button
            type="button"
            onClick={() => navigate("overview")}
            aria-label="NEXUS Overview"
            title="NEXUS — Control Center"
            className="mx-auto flex h-6 w-6 items-center justify-center rounded-control bg-accent text-[11px] font-bold text-accent-fg"
          >
            N
          </button>
        )}

        {!sidebarCollapsed && (
          <IconButton
            label="Collapse sidebar (Ctrl+B)"
            size="sm"
            onClick={toggleSidebar}
          >
            <PanelLeftClose className="h-3.5 w-3.5" />
          </IconButton>
        )}
      </div>

      {/* Navigation Groups */}
      <nav className="flex-1 overflow-y-auto px-2 py-2.5 space-y-3">
        {NAV_GROUPS.map((group, groupIndex) => {
          const items = NAV_ITEMS.filter((item) => item.group === group.id);
          return (
            <div key={group.id}>
              {sidebarCollapsed ? (
                groupIndex > 0 && (
                  <div className="mx-1.5 mb-2 h-px bg-border-subtle" />
                )
              ) : (
                <p className="mb-1 px-2.5 text-[10px] font-semibold uppercase tracking-[0.05em] text-ink-tertiary">
                  {group.label}
                </p>
              )}

              <ul className="space-y-0.5">
                {items.map((item) => {
                  const Icon = MODULE_ICONS[item.id];
                  const isActive = activeModule === item.id;
                  const titleText = item.shortcut
                    ? `${item.label} (${item.shortcut})`
                    : item.label;

                  return (
                    <li key={item.id}>
                      <button
                        type="button"
                        onClick={() => navigate(item.id)}
                        aria-current={isActive ? "page" : undefined}
                        title={titleText}
                        className={cn(
                          "relative flex h-8 w-full items-center rounded-control transition-colors duration-fast ease-studio",
                          sidebarCollapsed
                            ? "justify-center px-0"
                            : "justify-between gap-2 px-2.5",
                          isActive
                            ? "bg-accent-muted text-ink-primary font-medium"
                            : "text-ink-secondary hover:bg-elevated hover:text-ink-primary",
                        )}
                      >
                        {isActive && (
                          <span
                            aria-hidden="true"
                            className="absolute left-0 top-1/2 h-4 w-[2px] -translate-y-1/2 rounded-r bg-accent-solid"
                          />
                        )}
                        <span className="flex min-w-0 items-center gap-2">
                          <Icon
                            className={cn(
                              "h-4 w-4 shrink-0 stroke-[1.75]",
                              isActive ? "text-accent-text" : "text-ink-secondary",
                            )}
                          />
                          {!sidebarCollapsed && (
                            <span className="truncate text-[13px]">
                              {item.shortLabel}
                            </span>
                          )}
                        </span>
                        {!sidebarCollapsed && item.optional && !settings.ai.enabled && (
                          <Badge tone="neutral" className="h-[18px] px-1 text-[10px]">
                            Optional
                          </Badge>
                        )}
                      </button>
                    </li>
                  );
                })}
              </ul>
            </div>
          );
        })}
      </nav>

      {/* Pinned Footer: Settings + Compact Host Status Pill */}
      <div className="shrink-0 border-t border-border-subtle p-2 space-y-1.5">
        {sidebarCollapsed && (
          <button
            type="button"
            onClick={toggleSidebar}
            title="Expand sidebar (Ctrl+B)"
            aria-label="Expand sidebar"
            className="flex h-8 w-full items-center justify-center rounded-control text-ink-secondary hover:bg-elevated hover:text-ink-primary"
          >
            <PanelLeftOpen className="h-4 w-4" />
          </button>
        )}

        {settingsItem && (
          <button
            type="button"
            onClick={() => navigate("settings")}
            aria-current={activeModule === "settings" ? "page" : undefined}
            title="Settings (Ctrl+,)"
            className={cn(
              "relative flex h-8 w-full items-center rounded-control transition-colors duration-fast ease-studio",
              sidebarCollapsed ? "justify-center px-0" : "gap-2 px-2.5",
              activeModule === "settings"
                ? "bg-accent-muted text-ink-primary font-medium"
                : "text-ink-secondary hover:bg-elevated hover:text-ink-primary",
            )}
          >
            {activeModule === "settings" && (
              <span
                aria-hidden="true"
                className="absolute left-0 top-1/2 h-4 w-[2px] -translate-y-1/2 rounded-r bg-accent-solid"
              />
            )}
            <SettingsIcon
              className={cn(
                "h-4 w-4 shrink-0 stroke-[1.75]",
                activeModule === "settings"
                  ? "text-accent-text"
                  : "text-ink-secondary",
              )}
            />
            {!sidebarCollapsed && (
              <span className="truncate text-[13px]">Settings</span>
            )}
          </button>
        )}

        {!sidebarCollapsed && (
          <div className="flex items-center justify-between gap-2 rounded-control border border-border-subtle bg-surface px-2.5 py-1.5">
            <div className="flex min-w-0 items-center gap-1.5">
              <span
                className={cn(
                  "h-1.5 w-1.5 shrink-0 rounded-pill",
                  !isDesktopRuntime
                    ? "bg-status-warning"
                    : monitoringState?.mode === "paused"
                      ? "bg-ink-tertiary"
                      : "bg-status-success",
                )}
              />
              <span className="truncate text-[11px] font-medium text-ink-secondary">
                {hostInfo
                  ? hostInfo.distroName
                  : isDesktopRuntime
                    ? "Linux Host"
                    : "Browser Preview"}
              </span>
            </div>
            <span className="shrink-0 font-mono text-[10px] text-ink-tertiary tabular">
              {isDesktopRuntime
                ? monitoringState?.mode ?? "active"
                : "offline"}
            </span>
          </div>
        )}
      </div>
    </aside>
  );
}
