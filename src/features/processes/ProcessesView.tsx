import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Cpu,
  Gauge,
  OctagonX,
  RefreshCw,
  Shield,
  Skull,
} from "lucide-react";
import type {
  ProcessDetail,
  ProcessInfo,
  ProcessListResponse,
  ProcessSignal,
} from "@/types";
import { normalizeNexusError, systemApi } from "@/lib/tauri";
import { formatBytes, formatPercent } from "@/lib/format";
import { useApp } from "@/context/AppContext";
import { useViewShortcuts } from "@/hooks/useViewShortcuts";
import {
  Badge,
  Button,
  ConfirmPlanModal,
  ContextMenu,
  type ContextMenuItem,
  DetailDrawer,
  EmptyState,
  ErrorBanner,
  KeyValueGrid,
  SearchInput,
  SegmentedControl,
  Select,
  type SortDirection,
  Switch,
  type TableColumn,
  useToast,
  VirtualizedTable,
} from "@/design-system";

type ViewMode = "flat" | "tree";
type ProcessRow = ProcessInfo & { depth: number; hasChildren: boolean };

function stateBadgeTone(
  state: string,
): "success" | "neutral" | "warning" | "danger" {
  const s = state.toLowerCase();
  if (s.startsWith("r")) return "success";
  if (s.startsWith("z")) return "danger";
  if (s.startsWith("t") || s.startsWith("d")) return "warning";
  return "neutral";
}

function buildProcessTree(processes: ProcessInfo[]): ProcessRow[] {
  const byPid = new Map<number, ProcessInfo>();
  const childrenMap = new Map<number, ProcessInfo[]>();

  for (const p of processes) {
    byPid.set(p.pid, p);
  }
  for (const p of processes) {
    const parentId = byPid.has(p.ppid) && p.ppid !== p.pid ? p.ppid : 0;
    const list = childrenMap.get(parentId) ?? [];
    list.push(p);
    childrenMap.set(parentId, list);
  }

  for (const list of childrenMap.values()) {
    list.sort((a, b) => a.pid - b.pid);
  }

  const ordered: ProcessRow[] = [];
  const visited = new Set<number>();

  const walk = (pid: number, depth: number) => {
    const kids = childrenMap.get(pid) ?? [];
    for (const child of kids) {
      if (visited.has(child.pid)) continue;
      visited.add(child.pid);
      const grandkids = childrenMap.get(child.pid) ?? [];
      ordered.push({
        ...child,
        depth,
        hasChildren: grandkids.length > 0,
      });
      walk(child.pid, depth + 1);
    }
  };

  walk(0, 0);
  // Append any cyclic/orphan leftovers
  for (const p of processes) {
    if (!visited.has(p.pid)) {
      ordered.push({ ...p, depth: 0, hasChildren: false });
    }
  }
  return ordered;
}

export function ProcessesView() {
  const {
    isDesktopRuntime,
    isPageVisible,
    settings,
    updateSettings,
    refreshCounter,
    registerSearchItems,
    navigate,
  } = useApp();
  const { pushToast } = useToast();
  const searchRef = useRef<HTMLInputElement>(null);

  const [response, setResponse] = useState<ProcessListResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [search, setSearch] = useState("");
  const [userFilter, setUserFilter] = useState("all");
  const [stateFilter, setStateFilter] = useState("all");
  const [viewMode, setViewMode] = useState<ViewMode>("flat");
  const [sortKey, setSortKey] = useState<string>("cpuPercent");
  const [sortDir, setSortDir] = useState<SortDirection>("desc");

  const [selectedPid, setSelectedPid] = useState<number | null>(null);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [detail, setDetail] = useState<ProcessDetail | null>(null);
  const [niceDraft, setNiceDraft] = useState<number>(0);

  const [ctxMenu, setCtxMenu] = useState<{
    open: boolean;
    x: number;
    y: number;
    proc: ProcessInfo | null;
  }>({ open: false, x: 0, y: 0, proc: null });

  const [pendingAction, setPendingAction] = useState<
    | { kind: "signal"; proc: ProcessInfo; signal: ProcessSignal }
    | { kind: "renice"; proc: ProcessInfo; nice: number }
    | null
  >(null);
  const [busy, setBusy] = useState(false);

  const fetchProcesses = useCallback(async () => {
    if (!isDesktopRuntime) return;
    setError(null);
    try {
      const res = await systemApi.listProcesses(null, null);
      setResponse(res);
    } catch (err) {
      setError(normalizeNexusError(err).message);
    } finally {
      setLoading(false);
    }
  }, [isDesktopRuntime]);

  useEffect(() => {
    if (!isDesktopRuntime) return;
    setLoading(true);
    void fetchProcesses();
  }, [fetchProcesses, refreshCounter, isDesktopRuntime]);

  // Live visibility-aware polling
  useEffect(() => {
    if (!isDesktopRuntime || !isPageVisible) return;
    const interval = Math.max(1000, settings.polling.processIntervalMs);
    const id = setInterval(() => {
      void fetchProcesses();
    }, interval);
    return () => clearInterval(id);
  }, [
    isDesktopRuntime,
    isPageVisible,
    settings.polling.processIntervalMs,
    fetchProcesses,
  ]);

  useViewShortcuts({ searchRef, onRefresh: fetchProcesses });

  // Register top CPU processes for Command Palette quick search
  useEffect(() => {
    if (!response) return;
    const top = [...response.processes]
      .sort((a, b) => b.cpuPercent - a.cpuPercent)
      .slice(0, 40);
    registerSearchItems(
      "Processes",
      top.map((p) => ({
        id: `proc-${p.pid}`,
        group: "Processes" as const,
        label: `${p.name} (PID ${p.pid})`,
        subtitle: `${formatPercent(p.cpuPercent)} CPU · ${formatBytes(p.memoryRssBytes)} · ${p.user}`,
        keywords: [String(p.pid), p.user, p.cmdline],
        onSelect: () => {
          navigate("processes");
          setSelectedPid(p.pid);
          setDrawerOpen(true);
        },
      })),
    );
  }, [response, registerSearchItems, navigate]);

  const selectedProcess = useMemo(
    () => response?.processes.find((p) => p.pid === selectedPid) ?? null,
    [response, selectedPid],
  );

  useEffect(() => {
    if (!drawerOpen || selectedPid === null || !isDesktopRuntime) {
      setDetail(null);
      return;
    }
    let cancelled = false;
    systemApi
      .getProcessDetail(selectedPid)
      .then((d) => {
        if (!cancelled) {
          setDetail(d);
          setNiceDraft(d.info.nice);
        }
      })
      .catch(() => {
        if (!cancelled) setDetail(null);
      });
    return () => {
      cancelled = true;
    };
  }, [drawerOpen, selectedPid, isDesktopRuntime]);

  const uniqueUsers = useMemo(() => {
    const set = new Set<string>();
    for (const p of response?.processes ?? []) {
      if (p.user) set.add(p.user);
    }
    return Array.from(set).sort();
  }, [response]);

  const rows = useMemo<ProcessRow[]>(() => {
    const all = response?.processes ?? [];
    const q = search.trim().toLowerCase();

    const filtered = all.filter((p) => {
      if (settings.monitor.hideKernelThreads && p.isKernelThread) return false;
      if (userFilter !== "all" && p.user !== userFilter) return false;
      if (stateFilter !== "all") {
        const st = p.state.toLowerCase();
        if (stateFilter === "running" && !st.startsWith("r")) return false;
        if (stateFilter === "sleeping" && !st.startsWith("s") && !st.startsWith("i"))
          return false;
        if (stateFilter === "zombie" && !st.startsWith("z")) return false;
        if (stateFilter === "stopped" && !st.startsWith("t")) return false;
      }
      if (q) {
        const hay = `${p.name} ${p.pid} ${p.user} ${p.cmdline}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    if (viewMode === "tree") {
      return buildProcessTree(filtered);
    }

    const mult = sortDir === "asc" ? 1 : -1;
    return [...filtered]
      .sort((a, b) => {
        switch (sortKey) {
          case "name":
            return a.name.localeCompare(b.name) * mult;
          case "pid":
            return (a.pid - b.pid) * mult;
          case "ppid":
            return (a.ppid - b.ppid) * mult;
          case "memoryRssBytes":
            return (a.memoryRssBytes - b.memoryRssBytes) * mult;
          case "user":
            return a.user.localeCompare(b.user) * mult;
          case "nice":
            return (a.nice - b.nice) * mult;
          default:
            return (a.cpuPercent - b.cpuPercent) * mult;
        }
      })
      .map((p) => ({ ...p, depth: 0, hasChildren: false }));
  }, [
    response,
    search,
    userFilter,
    stateFilter,
    settings.monitor.hideKernelThreads,
    viewMode,
    sortKey,
    sortDir,
  ]);

  const executePendingAction = async () => {
    if (!pendingAction) return;
    setBusy(true);
    try {
      if (pendingAction.kind === "signal") {
        await systemApi.sendProcessSignal({
          pid: pendingAction.proc.pid,
          signal: pendingAction.signal,
        });
        pushToast({
          tone: "success",
          title: `Sent SIG${pendingAction.signal.toUpperCase()} to ${pendingAction.proc.name}`,
          detail: `PID ${pendingAction.proc.pid}`,
        });
      } else {
        await systemApi.setProcessPriority({
          pid: pendingAction.proc.pid,
          nice: pendingAction.nice,
        });
        pushToast({
          tone: "success",
          title: `Updated priority for ${pendingAction.proc.name}`,
          detail: `PID ${pendingAction.proc.pid} → nice ${pendingAction.nice}`,
        });
      }
      setPendingAction(null);
      await fetchProcesses();
    } catch (err) {
      pushToast({
        tone: "danger",
        title: "Process control failed",
        detail: normalizeNexusError(err).message,
      });
    } finally {
      setBusy(false);
    }
  };

  const columns: Array<TableColumn<ProcessRow>> = useMemo(
    () => [
      {
        key: "name",
        header: "Process",
        width: "minmax(220px, 2.3fr)",
        sortable: viewMode === "flat",
        render: (p) => (
          <div
            className="flex items-center gap-1.5 min-w-0"
            style={
              viewMode === "tree" && p.depth > 0
                ? { paddingLeft: `${Math.min(p.depth, 8) * 14}px` }
                : undefined
            }
          >
            {viewMode === "tree" && p.depth > 0 && (
              <span className="font-mono text-[11px] text-ink-tertiary select-none">
                └
              </span>
            )}
            <span className="truncate font-medium text-ink-primary">
              {p.name}
            </span>
            {p.pid <= 2 && (
              <Shield
                className="h-3 w-3 shrink-0 text-status-warning"
                aria-label="Protected system process"
              />
            )}
          </div>
        ),
      },
      {
        key: "pid",
        header: "PID",
        width: "80px",
        align: "right",
        sortable: viewMode === "flat",
        render: (p) => (
          <span className="font-mono text-[12px] text-ink-secondary tabular">
            {p.pid}
          </span>
        ),
      },
      {
        key: "cpuPercent",
        header: "CPU %",
        width: "85px",
        align: "right",
        sortable: viewMode === "flat",
        render: (p) => (
          <span
            className={`font-mono text-[12px] tabular ${
              p.cpuPercent >= 50
                ? "font-semibold text-status-warning"
                : "text-ink-primary"
            }`}
          >
            {formatPercent(p.cpuPercent)}
          </span>
        ),
      },
      {
        key: "memoryRssBytes",
        header: "Memory",
        width: "100px",
        align: "right",
        sortable: viewMode === "flat",
        render: (p) => (
          <span className="font-mono text-[12px] text-ink-primary tabular">
            {formatBytes(p.memoryRssBytes)}
          </span>
        ),
      },
      {
        key: "user",
        header: "User",
        width: "110px",
        sortable: viewMode === "flat",
        render: (p) => (
          <span className="block truncate text-[12px] text-ink-secondary">
            {p.user}
          </span>
        ),
      },
      {
        key: "state",
        header: "State",
        width: "95px",
        render: (p) => <Badge tone={stateBadgeTone(p.state)}>{p.state}</Badge>,
      },
      {
        key: "ppid",
        header: "PPID",
        width: "75px",
        align: "right",
        sortable: viewMode === "flat",
        render: (p) => (
          <span className="font-mono text-[12px] text-ink-tertiary tabular">
            {p.ppid}
          </span>
        ),
      },
      {
        key: "nice",
        header: "Nice",
        width: "60px",
        align: "right",
        sortable: viewMode === "flat",
        render: (p) => (
          <span className="font-mono text-[12px] text-ink-tertiary tabular">
            {p.nice}
          </span>
        ),
      },
    ],
    [viewMode],
  );

  const contextItems: ContextMenuItem[] = useMemo(() => {
    const proc = ctxMenu.proc;
    if (!proc) return [];
    const protectedPid = proc.pid <= 2;
    return [
      {
        id: "inspect",
        label: "Inspect Process",
        icon: <Cpu className="h-3.5 w-3.5" />,
        onSelect: () => {
          setSelectedPid(proc.pid);
          setDrawerOpen(true);
        },
      },
      {
        id: "term",
        label: "Terminate (SIGTERM)",
        icon: <OctagonX className="h-3.5 w-3.5" />,
        danger: true,
        separatorBefore: true,
        disabled: protectedPid,
        onSelect: () =>
          setPendingAction({ kind: "signal", proc, signal: "term" }),
      },
      {
        id: "kill",
        label: "Force Kill (SIGKILL)",
        icon: <Skull className="h-3.5 w-3.5" />,
        danger: true,
        disabled: protectedPid,
        onSelect: () =>
          setPendingAction({ kind: "signal", proc, signal: "kill" }),
      },
    ];
  }, [ctxMenu.proc]);

  const pendingProtected =
    pendingAction !== null &&
    pendingAction.kind === "signal" &&
    pendingAction.proc.pid <= 2;

  return (
    <div className="space-y-4">
      {error && (
        <ErrorBanner
          title="Process Snapshot Error"
          message={error}
          onRetry={fetchProcesses}
        />
      )}

      {/* Summary Bar */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-2">
          <SearchInput
            inputRef={searchRef}
            value={search}
            onChange={setSearch}
            placeholder="Filter by process name, PID, user, or cmdline…"
            shortcutHint="Ctrl F"
            className="w-[260px]"
          />
          <Select
            aria-label="Filter by user"
            value={userFilter}
            onChange={setUserFilter}
            options={[
              { value: "all", label: "All Users" },
              ...uniqueUsers.map((u) => ({ value: u, label: u })),
            ]}
          />
          <Select
            aria-label="Filter by process state"
            value={stateFilter}
            onChange={setStateFilter}
            options={[
              { value: "all", label: "All States" },
              { value: "running", label: "Running" },
              { value: "sleeping", label: "Sleeping" },
              { value: "stopped", label: "Stopped" },
              { value: "zombie", label: "Zombie" },
            ]}
          />
          <Switch
            checked={settings.monitor.hideKernelThreads}
            onChange={(checked) =>
              void updateSettings({
                ...settings,
                monitor: { ...settings.monitor, hideKernelThreads: checked },
              })
            }
            label="Hide kernel threads"
          />
        </div>

        <div className="flex items-center gap-2">
          <SegmentedControl
            ariaLabel="Process View Mode"
            size="sm"
            value={viewMode}
            onChange={setViewMode}
            options={[
              { value: "flat", label: "Flat" },
              { value: "tree", label: "Process Tree" },
            ]}
          />
          <Button
            size="sm"
            variant="secondary"
            iconLeft={<RefreshCw className="h-3.5 w-3.5" />}
            onClick={() => void fetchProcesses()}
          >
            Refresh
          </Button>
        </div>
      </div>

      {/* Live Counters */}
      {response && (
        <div className="flex flex-wrap items-center gap-3 text-[12px] text-ink-secondary tabular">
          <span>
            Showing <strong className="text-ink-primary">{rows.length}</strong>{" "}
            of {response.totalCount} processes
          </span>
          <Badge tone="success" mono>
            {response.runningCount} running
          </Badge>
          <Badge tone="neutral" mono>
            {response.sleepingCount} sleeping
          </Badge>
          {response.zombieCount > 0 && (
            <Badge tone="danger" mono>
              {response.zombieCount} zombie
            </Badge>
          )}
        </div>
      )}

      {/* Virtualized Process Table */}
      <VirtualizedTable
        data={rows}
        columns={columns}
        rowKey={(p) => String(p.pid)}
        rowHeight={40}
        maxHeight="calc(100vh - 255px)"
        sortKey={sortKey}
        sortDir={sortDir}
        onSortChange={(k) => {
          if (sortKey === k) setSortDir((d) => (d === "asc" ? "desc" : "asc"));
          else {
            setSortKey(k);
            setSortDir(k === "name" || k === "user" ? "asc" : "desc");
          }
        }}
        selectedKey={selectedPid !== null ? String(selectedPid) : null}
        onSelectRow={(p) => setSelectedPid(p.pid)}
        onRowActivate={(p) => {
          setSelectedPid(p.pid);
          setDrawerOpen(true);
        }}
        onRowContextMenu={(p, e) =>
          setCtxMenu({ open: true, x: e.clientX, y: e.clientY, proc: p })
        }
        loading={loading}
        ariaLabel="Running Processes"
        emptyState={
          <EmptyState
            icon={<Cpu className="h-8 w-8" />}
            title={
              !isDesktopRuntime
                ? "Process Telemetry Requires Desktop Runtime"
                : "No processes match your filters"
            }
            description={
              !isDesktopRuntime
                ? "Launch NEXUS via Tauri to inspect live Linux /proc processes, threads, and memory footprints."
                : "Adjust your search query or user/state filters."
            }
          />
        }
      />

      <ContextMenu
        open={ctxMenu.open}
        x={ctxMenu.x}
        y={ctxMenu.y}
        items={contextItems}
        onClose={() => setCtxMenu((prev) => ({ ...prev, open: false }))}
      />

      {/* Process Detail Drawer */}
      <DetailDrawer
        open={drawerOpen && selectedProcess !== null}
        onClose={() => setDrawerOpen(false)}
        title={selectedProcess?.name ?? ""}
        subtitle={
          selectedProcess
            ? `PID ${selectedProcess.pid} · PPID ${selectedProcess.ppid} · ${selectedProcess.user}`
            : undefined
        }
        badges={
          selectedProcess && (
            <>
              <Badge tone={stateBadgeTone(selectedProcess.state)}>
                {selectedProcess.state}
              </Badge>
              <Badge tone="neutral" mono>
                CPU {formatPercent(selectedProcess.cpuPercent)}
              </Badge>
              <Badge tone="neutral" mono>
                RSS {formatBytes(selectedProcess.memoryRssBytes)}
              </Badge>
              {selectedProcess.pid <= 2 && (
                <Badge tone="danger">Protected PID</Badge>
              )}
            </>
          )
        }
        headerActions={
          selectedProcess && (
            <>
              <Button
                size="sm"
                variant="danger-ghost"
                disabled={selectedProcess.pid <= 2}
                iconLeft={<OctagonX className="h-3.5 w-3.5" />}
                onClick={() =>
                  setPendingAction({
                    kind: "signal",
                    proc: selectedProcess,
                    signal: "term",
                  })
                }
              >
                Terminate (SIGTERM)
              </Button>
              <Button
                size="sm"
                variant="danger"
                disabled={selectedProcess.pid <= 2}
                iconLeft={<Skull className="h-3.5 w-3.5" />}
                onClick={() =>
                  setPendingAction({
                    kind: "signal",
                    proc: selectedProcess,
                    signal: "kill",
                  })
                }
              >
                Force Kill
              </Button>
            </>
          )
        }
      >
        {selectedProcess && (
          <>
            <div className="space-y-1.5">
              <p className="text-[11px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary">
                Command Line
              </p>
              <pre className="max-h-28 overflow-auto rounded-control border border-border-subtle bg-inset p-2.5 font-mono text-[11px] text-ink-primary whitespace-pre-wrap break-all">
                {selectedProcess.cmdline || selectedProcess.exePath || selectedProcess.name}
              </pre>
            </div>

            <KeyValueGrid
              columns={2}
              items={[
                { label: "PID", value: String(selectedProcess.pid), mono: true },
                {
                  label: "Parent",
                  value: detail?.parentName
                    ? `${detail.parentName} (${selectedProcess.ppid})`
                    : String(selectedProcess.ppid),
                  mono: true,
                },
                {
                  label: "Threads",
                  value: String(selectedProcess.threads),
                  mono: true,
                },
                {
                  label: "Nice Priority",
                  value: String(selectedProcess.nice),
                  mono: true,
                },
                {
                  label: "RSS Memory",
                  value: formatBytes(selectedProcess.memoryRssBytes),
                  mono: true,
                },
                {
                  label: "Virtual Memory",
                  value: formatBytes(selectedProcess.memoryVmsBytes),
                  mono: true,
                },
                {
                  label: "Disk Read / Write",
                  value: `${formatBytes(selectedProcess.diskReadBytes)} / ${formatBytes(selectedProcess.diskWriteBytes)}`,
                  mono: true,
                },
                {
                  label: "Open Files",
                  value:
                    detail?.openFilesCount !== null &&
                    detail?.openFilesCount !== undefined
                      ? String(detail.openFilesCount)
                      : "—",
                  mono: true,
                },
                {
                  label: "Executable",
                  value: selectedProcess.exePath ?? "—",
                  mono: true,
                },
                {
                  label: "Working Dir",
                  value: detail?.cwd ?? "—",
                  mono: true,
                },
              ]}
            />

            {/* Priority (renice) Controls */}
            <div className="border-t border-border-subtle pt-4 space-y-2.5">
              <div className="flex items-center justify-between">
                <span className="inline-flex items-center gap-1.5 text-[12px] font-medium text-ink-primary">
                  <Gauge className="h-3.5 w-3.5 text-ink-tertiary" />
                  Scheduling Priority (Nice)
                </span>
                <span className="font-mono text-[12px] text-ink-secondary tabular">
                  {niceDraft}
                </span>
              </div>
              <div className="flex items-center gap-3">
                <input
                  type="range"
                  min={-20}
                  max={19}
                  value={niceDraft}
                  onChange={(e) => setNiceDraft(Number(e.target.value))}
                  aria-label="Nice priority value"
                  className="flex-1 accent-[var(--accent-solid)]"
                />
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={niceDraft === selectedProcess.nice}
                  onClick={() =>
                    setPendingAction({
                      kind: "renice",
                      proc: selectedProcess,
                      nice: niceDraft,
                    })
                  }
                >
                  Apply Nice
                </Button>
              </div>
              <p className="text-[11px] text-ink-tertiary">
                Lower values (-20) give higher CPU priority (requires root); higher values (+19) lower priority.
              </p>
            </div>
          </>
        )}
      </DetailDrawer>

      {/* Process Signal / Priority Safe Confirmation Modal */}
      <ConfirmPlanModal
        open={pendingAction !== null}
        onClose={() => setPendingAction(null)}
        onConfirm={() => void executePendingAction()}
        title={
          pendingAction?.kind === "signal"
            ? pendingAction.signal === "kill"
              ? `Force Kill ${pendingAction.proc.name} (PID ${pendingAction.proc.pid})?`
              : `Terminate ${pendingAction.proc.name} (PID ${pendingAction.proc.pid})?`
            : `Set Nice Priority for ${pendingAction?.proc.name ?? "Process"}?`
        }
        description={
          pendingAction?.kind === "signal"
            ? pendingAction.signal === "kill"
              ? "SIGKILL terminates immediately without allowing the process to save open files."
              : "SIGTERM requests a graceful shutdown so the application can flush state."
            : `Changes scheduling priority from ${pendingAction?.proc.nice ?? 0} to ${pendingAction?.nice ?? 0}.`
        }
        riskLevel={
          pendingProtected
            ? "blocked"
            : pendingAction?.kind === "signal" && pendingAction.signal === "kill"
              ? "danger"
              : "caution"
        }
        isBlocked={pendingProtected}
        blockReason={
          pendingProtected
            ? "PID 1/2 are critical Linux init/kernel processes and cannot be signaled."
            : null
        }
        requiresElevation={
          pendingAction?.kind === "renice" && pendingAction.nice < 0
        }
        commands={
          pendingAction
            ? pendingAction.kind === "signal"
              ? [
                  [
                    "kill",
                    `-SIG${pendingAction.signal.toUpperCase()}`,
                    String(pendingAction.proc.pid),
                  ],
                ]
              : [
                  [
                    "renice",
                    "-n",
                    String(pendingAction.nice),
                    "-p",
                    String(pendingAction.proc.pid),
                  ],
                ]
            : []
        }
        confirmLabel={
          pendingAction?.kind === "signal"
            ? pendingAction.signal === "kill"
              ? "Send SIGKILL"
              : "Send SIGTERM"
            : "Apply Priority"
        }
        confirmVariant={
          pendingAction?.kind === "signal" ? "danger" : "primary"
        }
        busy={busy}
      />
    </div>
  );
}

export default ProcessesView;
