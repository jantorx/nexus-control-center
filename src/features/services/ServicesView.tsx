import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Play,
  Power,
  RefreshCw,
  RotateCw,
  ScrollText,
  ServerCog,
  Shield,
  Square,
} from "lucide-react";
import type {
  ServiceAction,
  ServiceLogsResponse,
  ServiceScope,
  ServiceUnitDetail,
  ServiceUnitInfo,
} from "@/types";
import { normalizeNexusError, systemApi } from "@/lib/tauri";
import { formatBytes } from "@/lib/format";
import { useApp } from "@/context/AppContext";
import { useViewShortcuts } from "@/hooks/useViewShortcuts";
import {
  Badge,
  Button,
  ConfirmPlanModal,
  DetailDrawer,
  EmptyState,
  ErrorBanner,
  KeyValueGrid,
  SearchInput,
  SegmentedControl,
  Select,
  type TableColumn,
  useToast,
  VirtualizedTable,
} from "@/design-system";

function activeTone(
  state: string,
): "success" | "danger" | "warning" | "neutral" {
  if (state === "active") return "success";
  if (state === "failed") return "danger";
  if (state === "activating" || state === "reloading" || state === "deactivating")
    return "warning";
  return "neutral";
}

function buildSystemctlCommand(
  name: string,
  scope: ServiceScope,
  action: ServiceAction,
): string[] {
  if (scope === "user") {
    return ["systemctl", "--user", action, name];
  }
  return ["pkexec", "systemctl", action, name];
}

export function ServicesView() {
  const { isDesktopRuntime, refreshCounter, registerSearchItems, navigate } =
    useApp();
  const { pushToast } = useToast();
  const searchRef = useRef<HTMLInputElement>(null);

  const [scope, setScope] = useState<ServiceScope>("system");
  const [services, setServices] = useState<ServiceUnitInfo[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [systemdUnavailable, setSystemdUnavailable] = useState(false);

  const [search, setSearch] = useState("");
  const [activeFilter, setActiveFilter] = useState("all");
  const [startupFilter, setStartupFilter] = useState("all");

  const [selected, setSelected] = useState<ServiceUnitInfo | null>(null);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [detail, setDetail] = useState<ServiceUnitDetail | null>(null);

  // Journal logs state
  const [logs, setLogs] = useState<ServiceLogsResponse | null>(null);
  const [logsLoading, setLogsLoading] = useState(false);
  const [logLines, setLogLines] = useState("100");
  const [logPriority, setLogPriority] = useState("all");

  // Confirmation modal state
  const [pendingControl, setPendingControl] = useState<{
    unit: ServiceUnitInfo;
    action: ServiceAction;
  } | null>(null);
  const [busy, setBusy] = useState(false);

  const loadServices = useCallback(async () => {
    if (!isDesktopRuntime) return;
    setLoading(true);
    setError(null);
    setSystemdUnavailable(false);
    try {
      const list = await systemApi.listServices(scope);
      setServices(list);
    } catch (err) {
      const norm = normalizeNexusError(err);
      if (
        norm.code === "NOT_FOUND" ||
        norm.message.toLowerCase().includes("systemd")
      ) {
        setSystemdUnavailable(true);
      } else {
        setError(norm.message);
      }
      setServices([]);
    } finally {
      setLoading(false);
    }
  }, [isDesktopRuntime, scope]);

  useEffect(() => {
    void loadServices();
  }, [loadServices, refreshCounter]);

  useViewShortcuts({ searchRef, onRefresh: loadServices });

  useEffect(() => {
    if (services.length === 0) return;
    registerSearchItems(
      "Services",
      services.slice(0, 100).map((svc) => ({
        id: `svc-${svc.scope}-${svc.name}`,
        group: "Services" as const,
        label: svc.name,
        subtitle: `${svc.activeState} (${svc.subState}) · ${svc.description}`,
        keywords: [svc.scope, svc.activeState, svc.unitFileState],
        onSelect: () => {
          navigate("services");
          setScope(svc.scope);
          setSelected(svc);
          setDrawerOpen(true);
        },
      })),
    );
  }, [services, registerSearchItems, navigate]);

  const loadLogs = useCallback(
    async (unit: ServiceUnitInfo, linesStr = logLines, prioStr = logPriority) => {
      if (!isDesktopRuntime) return;
      setLogsLoading(true);
      try {
        const res = await systemApi.getServiceLogs({
          name: unit.name,
          scope: unit.scope,
          lines: Number(linesStr) || 100,
          since: null,
          priorityMax: prioStr === "all" ? null : Number(prioStr),
        });
        setLogs(res);
      } catch {
        setLogs(null);
      } finally {
        setLogsLoading(false);
      }
    },
    [isDesktopRuntime, logLines, logPriority],
  );

  useEffect(() => {
    if (!drawerOpen || !selected || !isDesktopRuntime) {
      setDetail(null);
      setLogs(null);
      return;
    }
    let cancelled = false;
    systemApi
      .getServiceDetail(selected.name, selected.scope)
      .then((d) => {
        if (!cancelled) setDetail(d);
      })
      .catch(() => {
        if (!cancelled) setDetail(null);
      });
    void loadLogs(selected);
    return () => {
      cancelled = true;
    };
  }, [drawerOpen, selected, isDesktopRuntime, loadLogs]);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return services.filter((s) => {
      if (activeFilter !== "all" && s.activeState !== activeFilter) return false;
      if (startupFilter === "enabled" && !s.enabled) return false;
      if (startupFilter === "disabled" && s.enabled) return false;
      if (q) {
        const hay = `${s.name} ${s.description} ${s.subState}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [services, search, activeFilter, startupFilter]);

  const runServiceAction = async (
    unit: ServiceUnitInfo,
    action: ServiceAction,
  ) => {
    setBusy(true);
    try {
      const updated = await systemApi.controlService(unit.name, unit.scope, action);
      setSelected(updated);
      pushToast({
        tone: "success",
        title: `Service ${action} succeeded`,
        detail: `${updated.name} is now ${updated.activeState} (${updated.subState})`,
      });
      setPendingControl(null);
      await loadServices();
      if (drawerOpen) {
        void loadLogs(updated);
      }
    } catch (err) {
      pushToast({
        tone: "danger",
        title: `Failed to ${action} ${unit.name}`,
        detail: normalizeNexusError(err).message,
      });
    } finally {
      setBusy(false);
    }
  };

  const requestAction = (unit: ServiceUnitInfo, action: ServiceAction) => {
    const isDisruptive =
      action === "stop" ||
      action === "restart" ||
      action === "disable" ||
      action === "mask" ||
      unit.scope === "system" ||
      unit.isEssential;
    if (isDisruptive) {
      setPendingControl({ unit, action });
    } else {
      void runServiceAction(unit, action);
    }
  };

  const columns: Array<TableColumn<ServiceUnitInfo>> = useMemo(
    () => [
      {
        key: "name",
        header: "Unit",
        width: "minmax(220px, 1.8fr)",
        render: (s) => (
          <div className="flex items-center gap-1.5 min-w-0">
            <span className="truncate font-mono text-[12px] font-medium text-ink-primary">
              {s.name}
            </span>
            {s.isEssential && (
              <Shield
                className="h-3.5 w-3.5 shrink-0 text-status-warning"
                aria-label="Essential system service"
              />
            )}
          </div>
        ),
      },
      {
        key: "description",
        header: "Description",
        width: "minmax(200px, 2fr)",
        render: (s) => (
          <span className="block truncate text-[12px] text-ink-secondary">
            {s.description || "—"}
          </span>
        ),
      },
      {
        key: "activeState",
        header: "Status",
        width: "145px",
        render: (s) => (
          <Badge tone={activeTone(s.activeState)} dot>
            {s.activeState} ({s.subState})
          </Badge>
        ),
      },
      {
        key: "unitFileState",
        header: "Startup",
        width: "105px",
        render: (s) => (
          <Badge tone={s.enabled ? "info" : "neutral"}>
            {s.unitFileState || (s.enabled ? "enabled" : "disabled")}
          </Badge>
        ),
      },
      {
        key: "mainPid",
        header: "PID",
        width: "75px",
        align: "right",
        render: (s) => (
          <span className="font-mono text-[12px] text-ink-secondary tabular">
            {s.mainPid ?? "—"}
          </span>
        ),
      },
      {
        key: "memoryBytes",
        header: "Memory",
        width: "90px",
        align: "right",
        render: (s) => (
          <span className="font-mono text-[12px] text-ink-secondary tabular">
            {formatBytes(s.memoryBytes)}
          </span>
        ),
      },
    ],
    [],
  );

  const activeCount = services.filter((s) => s.activeState === "active").length;
  const failedCount = services.filter((s) => s.activeState === "failed").length;

  return (
    <div className="space-y-4">
      {error && (
        <ErrorBanner
          title="Service Manager Error"
          message={error}
          onRetry={loadServices}
        />
      )}

      {/* Top Controls */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-2">
          <SegmentedControl
            ariaLabel="Systemd Service Scope"
            value={scope}
            onChange={(next) => {
              setScope(next);
              setSelected(null);
              setDrawerOpen(false);
            }}
            options={[
              { value: "system", label: "System Services" },
              { value: "user", label: "User Services" },
            ]}
          />

          <SearchInput
            inputRef={searchRef}
            value={search}
            onChange={setSearch}
            placeholder="Filter units by name or description…"
            shortcutHint="Ctrl F"
            className="w-[240px]"
          />

          <Select
            aria-label="Filter by status"
            value={activeFilter}
            onChange={setActiveFilter}
            options={[
              { value: "all", label: "All Statuses" },
              { value: "active", label: "Active" },
              { value: "inactive", label: "Inactive" },
              { value: "failed", label: "Failed" },
            ]}
          />

          <Select
            aria-label="Filter by startup state"
            value={startupFilter}
            onChange={setStartupFilter}
            options={[
              { value: "all", label: "All Startup" },
              { value: "enabled", label: "Enabled" },
              { value: "disabled", label: "Disabled" },
            ]}
          />
        </div>

        <div className="flex items-center gap-2">
          {services.length > 0 && (
            <div className="hidden sm:flex items-center gap-1.5 text-[12px] tabular">
              <Badge tone="success" mono>
                {activeCount} active
              </Badge>
              {failedCount > 0 && (
                <Badge tone="danger" mono>
                  {failedCount} failed
                </Badge>
              )}
            </div>
          )}
          <Button
            size="sm"
            variant="secondary"
            loading={loading}
            iconLeft={<RefreshCw className="h-3.5 w-3.5" />}
            onClick={() => void loadServices()}
          >
            Refresh
          </Button>
        </div>
      </div>

      {/* Table or Honest Systemd Fallback */}
      {systemdUnavailable ? (
        <EmptyState
          icon={<ServerCog className="h-8 w-8" />}
          title="systemd Is Not Available on This Host"
          description="NEXUS did not detect an active systemd init daemon (`systemctl`). Service inspection requires a systemd-based Linux distribution."
        />
      ) : (
        <VirtualizedTable
          data={filtered}
          columns={columns}
          rowKey={(s) => `${s.scope}:${s.name}`}
          rowHeight={42}
          maxHeight="calc(100vh - 235px)"
          selectedKey={selected ? `${selected.scope}:${selected.name}` : null}
          onSelectRow={(s) => setSelected(s)}
          onRowActivate={(s) => {
            setSelected(s);
            setDrawerOpen(true);
          }}
          loading={loading}
          ariaLabel="Systemd Services"
          emptyState={
            <EmptyState
              icon={<ServerCog className="h-8 w-8" />}
              title={
                !isDesktopRuntime
                  ? "Service Control Requires Desktop Runtime"
                  : "No matching systemd units"
              }
              description={
                !isDesktopRuntime
                  ? "Launch NEXUS via Tauri to inspect systemd units and live journalctl logs."
                  : "Try clearing your status or startup filters."
              }
            />
          }
        />
      )}

      {/* Service Detail & Live Journalctl Log Drawer */}
      <DetailDrawer
        open={drawerOpen && selected !== null}
        onClose={() => setDrawerOpen(false)}
        title={selected?.name ?? ""}
        subtitle={selected?.description}
        widthClassName="w-full max-w-[480px]"
        badges={
          selected && (
            <>
              <Badge tone={activeTone(selected.activeState)} dot>
                {selected.activeState} ({selected.subState})
              </Badge>
              <Badge tone="neutral">{selected.scope}</Badge>
              <Badge tone={selected.enabled ? "info" : "neutral"}>
                {selected.unitFileState}
              </Badge>
              {selected.isEssential && (
                <Badge tone="danger">Essential Unit</Badge>
              )}
            </>
          )
        }
        headerActions={
          selected && (
            <>
              {selected.activeState !== "active" ? (
                <Button
                  size="sm"
                  variant="primary"
                  iconLeft={<Play className="h-3.5 w-3.5" />}
                  onClick={() => requestAction(selected, "start")}
                >
                  Start
                </Button>
              ) : (
                <Button
                  size="sm"
                  variant="danger-ghost"
                  iconLeft={<Square className="h-3.5 w-3.5" />}
                  onClick={() => requestAction(selected, "stop")}
                >
                  Stop
                </Button>
              )}
              <Button
                size="sm"
                variant="secondary"
                iconLeft={<RotateCw className="h-3.5 w-3.5" />}
                onClick={() => requestAction(selected, "restart")}
              >
                Restart
              </Button>
              <Button
                size="sm"
                variant="secondary"
                iconLeft={<Power className="h-3.5 w-3.5" />}
                onClick={() =>
                  requestAction(
                    selected,
                    selected.enabled ? "disable" : "enable",
                  )
                }
              >
                {selected.enabled ? "Disable" : "Enable"}
              </Button>
            </>
          )
        }
      >
        {selected && (
          <>
            <KeyValueGrid
              columns={2}
              items={[
                {
                  label: "Main PID",
                  value: selected.mainPid ? String(selected.mainPid) : "—",
                  mono: true,
                },
                {
                  label: "Memory",
                  value: formatBytes(selected.memoryBytes),
                  mono: true,
                },
                {
                  label: "Active Since",
                  value: selected.activeEnterTimestamp ?? "—",
                  mono: true,
                },
                {
                  label: "Restart Policy",
                  value: detail?.restartPolicy ?? "—",
                  mono: true,
                },
                {
                  label: "Unit File",
                  value: selected.fragmentPath ?? "—",
                  mono: true,
                },
                {
                  label: "Run User",
                  value: detail?.user ?? "—",
                  mono: true,
                },
              ]}
            />

            {detail?.execStart && (
              <div className="space-y-1">
                <p className="text-[11px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary">
                  ExecStart
                </p>
                <pre className="rounded-control border border-border-subtle bg-inset p-2 font-mono text-[11px] text-ink-secondary whitespace-pre-wrap break-all">
                  {detail.execStart}
                </pre>
              </div>
            )}

            {/* Embedded Live journalctl Log Viewer */}
            <div className="border-t border-border-subtle pt-4 space-y-2.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="inline-flex items-center gap-1.5 text-[12px] font-semibold text-ink-primary">
                  <ScrollText className="h-3.5 w-3.5 text-accent-text" />
                  Journal Logs (journalctl)
                </span>
                <div className="flex items-center gap-1.5">
                  <Select
                    aria-label="Log line limit"
                    value={logLines}
                    onChange={(v) => {
                      setLogLines(v);
                      void loadLogs(selected, v, logPriority);
                    }}
                    className="h-7 text-[11px]"
                    options={[
                      { value: "50", label: "50 lines" },
                      { value: "100", label: "100 lines" },
                      { value: "250", label: "250 lines" },
                    ]}
                  />
                  <Select
                    aria-label="Log priority filter"
                    value={logPriority}
                    onChange={(v) => {
                      setLogPriority(v);
                      void loadLogs(selected, logLines, v);
                    }}
                    className="h-7 text-[11px]"
                    options={[
                      { value: "all", label: "All levels" },
                      { value: "4", label: "Warn+" },
                      { value: "3", label: "Errors" },
                    ]}
                  />
                  <Button
                    size="sm"
                    variant="ghost"
                    loading={logsLoading}
                    onClick={() => void loadLogs(selected)}
                  >
                    <RefreshCw className="h-3 w-3" />
                  </Button>
                </div>
              </div>

              <div className="max-h-72 overflow-y-auto rounded-control border border-border-subtle bg-inset p-2.5 font-mono text-[11px] leading-[16px]">
                {logs && logs.entries.length > 0 ? (
                  logs.entries.map((entry, idx) => (
                    <div key={idx} className="py-0.5 break-words">
                      <span className="mr-2 text-ink-tertiary tabular">
                        {entry.timestamp}
                      </span>
                      <span
                        className={
                          entry.priority === "err" ||
                          entry.priority === "crit" ||
                          entry.priority === "3"
                            ? "text-status-danger"
                            : entry.priority === "warning" ||
                                entry.priority === "4"
                              ? "text-status-warning"
                              : "text-ink-primary"
                        }
                      >
                        {entry.message}
                      </span>
                    </div>
                  ))
                ) : (
                  <p className="text-ink-tertiary">
                    {logsLoading
                      ? "Loading journal entries…"
                      : "No journalctl log entries available for this unit."}
                  </p>
                )}
              </div>
            </div>
          </>
        )}
      </DetailDrawer>

      {/* Service Control Safe Confirmation Modal */}
      <ConfirmPlanModal
        open={pendingControl !== null}
        onClose={() => setPendingControl(null)}
        onConfirm={() => {
          if (pendingControl) {
            void runServiceAction(pendingControl.unit, pendingControl.action);
          }
        }}
        title={
          pendingControl
            ? `${pendingControl.action.toUpperCase()} ${pendingControl.unit.name}?`
            : "Confirm Service Control"
        }
        description={pendingControl?.unit.description}
        isEssential={pendingControl?.unit.isEssential}
        riskLevel={
          pendingControl?.unit.isEssential
            ? "danger"
            : pendingControl?.action === "stop" ||
                pendingControl?.action === "disable"
              ? "caution"
              : "safe"
        }
        requiresElevation={pendingControl?.unit.scope === "system"}
        commands={
          pendingControl
            ? [
                buildSystemctlCommand(
                  pendingControl.unit.name,
                  pendingControl.unit.scope,
                  pendingControl.action,
                ),
              ]
            : []
        }
        confirmLabel={
          pendingControl?.unit.scope === "system"
            ? `Authenticate & ${pendingControl.action}`
            : `Confirm ${pendingControl?.action ?? ""}`
        }
        confirmVariant={
          pendingControl?.action === "stop" ||
          pendingControl?.action === "disable" ||
          pendingControl?.action === "mask"
            ? "danger"
            : "primary"
        }
        busy={busy}
      />
    </div>
  );
}

export default ServicesView;
