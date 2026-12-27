import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AppWindow,
  ArrowUpCircle,
  ExternalLink,
  FolderOpen,
  Play,
  RefreshCw,
  Shield,
  Trash2,
} from "lucide-react";
import type {
  PackageOperationPlan,
  SoftwareApp,
  SoftwareAppDetail,
  SoftwareCategory,
  SoftwareInstallInstance,
  SoftwareLibrarySnapshot,
  SoftwareSource,
  UninstallPlan,
} from "@/types";
import { coreApi, normalizeNexusError, softwareApi } from "@/lib/tauri";
import {
  formatBytes,
  formatCategoryLabel,
  formatEpochDate,
  formatSourceLabel,
  getMonogram,
} from "@/lib/format";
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
  LoadingSkeleton,
  SearchInput,
  Select,
  StackedBar,
  type SortDirection,
  type TableColumn,
  useToast,
  VirtualizedTable,
} from "@/design-system";

type SortKey = "name" | "size" | "updates" | "recent";

const SOURCE_FILTER_ORDER: SoftwareSource[] = [
  "pacman",
  "apt",
  "dnf",
  "zypper",
  "flatpak",
  "snap",
  "steam",
  "appimage",
  "aur",
  "localBinary",
];

function AppIcon({
  name,
  iconPath,
  size = "sm",
}: {
  name: string;
  iconPath: string | null;
  size?: "sm" | "lg";
}) {
  const [imgFailed, setImgFailed] = useState(false);
  const dims = size === "lg" ? "h-10 w-10 text-[13px]" : "h-7 w-7 text-[11px]";

  if (iconPath && !imgFailed && (iconPath.startsWith("http") || iconPath.startsWith("asset:") || iconPath.startsWith("data:"))) {
    return (
      <img
        src={iconPath}
        alt=""
        onError={() => setImgFailed(true)}
        className={`${dims} shrink-0 rounded-control border border-border-subtle bg-elevated object-contain p-0.5`}
      />
    );
  }

  return (
    <span
      aria-hidden="true"
      className={`${dims} inline-flex shrink-0 items-center justify-center rounded-control border border-border-subtle bg-elevated font-semibold text-ink-secondary`}
    >
      {getMonogram(name)}
    </span>
  );
}

export function SoftwareLibraryView() {
  const { isDesktopRuntime, refreshCounter, registerSearchItems, navigate } =
    useApp();
  const { pushToast } = useToast();
  const searchRef = useRef<HTMLInputElement>(null);

  const [snapshot, setSnapshot] = useState<SoftwareLibrarySnapshot | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [search, setSearch] = useState("");
  const [sourceFilter, setSourceFilter] = useState<string>("all");
  const [categoryFilter, setCategoryFilter] = useState<string>("all");
  const [sortKey, setSortKey] = useState<SortKey>("name");
  const [sortDir, setSortDir] = useState<SortDirection>("asc");

  const [selectedApp, setSelectedApp] = useState<SoftwareApp | null>(null);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [detail, setDetail] = useState<SoftwareAppDetail | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [selectedInstanceIdx, setSelectedInstanceIdx] = useState(0);

  // Context menu state
  const [ctxMenu, setCtxMenu] = useState<{
    open: boolean;
    x: number;
    y: number;
    app: SoftwareApp | null;
  }>({ open: false, x: 0, y: 0, app: null });

  // Safe Uninstall Plan modal state
  const [uninstallPlan, setUninstallPlan] = useState<UninstallPlan | null>(null);
  const [uninstallTargetName, setUninstallTargetName] = useState("");
  const [removeUserData, setRemoveUserData] = useState(false);
  const [removeOrphans, setRemoveOrphans] = useState(false);
  const [actionBusy, setActionBusy] = useState(false);

  // Update Plan modal state
  const [updatePlan, setUpdatePlan] = useState<PackageOperationPlan | null>(null);

  const loadLibrary = useCallback(
    async (forceRefresh = false) => {
      if (!isDesktopRuntime) return;
      setLoading(true);
      setError(null);
      try {
        const result = await softwareApi.getSoftwareLibrary(forceRefresh);
        setSnapshot(result);
      } catch (err) {
        setError(normalizeNexusError(err).message);
      } finally {
        setLoading(false);
      }
    },
    [isDesktopRuntime],
  );

  useEffect(() => {
    void loadLibrary(refreshCounter > 0);
  }, [loadLibrary, refreshCounter]);

  useViewShortcuts({
    searchRef,
    onRefresh: () => void loadLibrary(true),
  });

  // Register apps in Command Palette search
  useEffect(() => {
    if (!snapshot) return;
    registerSearchItems(
      "Installed Applications",
      snapshot.apps.slice(0, 150).map((app) => ({
        id: `app-${app.canonicalId}`,
        group: "Installed Applications" as const,
        label: app.name,
        subtitle: `${formatSourceLabel(app.primarySource)} · ${app.version}`,
        keywords: [app.canonicalId, ...app.sources, ...app.categories],
        onSelect: () => {
          navigate("software");
          setSelectedApp(app);
          setDrawerOpen(true);
        },
      })),
    );
  }, [snapshot, registerSearchItems, navigate]);

  // Fetch detailed breakdown whenever drawer opens for an app
  useEffect(() => {
    if (!drawerOpen || !selectedApp) {
      setDetail(null);
      return;
    }
    setSelectedInstanceIdx(0);
    if (!isDesktopRuntime) return;
    let cancelled = false;
    setDetailLoading(true);

    softwareApi
      .getSoftwareDetail(selectedApp.canonicalId)
      .then((res) => {
        if (!cancelled) setDetail(res);
      })
      .catch((err) => {
        if (!cancelled) {
          pushToast({
            tone: "danger",
            title: "Failed to load application details",
            detail: normalizeNexusError(err).message,
          });
        }
      })
      .finally(() => {
        if (!cancelled) setDetailLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [drawerOpen, selectedApp, isDesktopRuntime, pushToast]);

  const availableSources = useMemo(() => {
    if (!snapshot) return [];
    const present = new Set<SoftwareSource>();
    for (const app of snapshot.apps) {
      for (const s of app.sources) present.add(s);
    }
    return SOURCE_FILTER_ORDER.filter((s) => present.has(s)).concat(
      Array.from(present).filter((s) => !SOURCE_FILTER_ORDER.includes(s)),
    );
  }, [snapshot]);

  const availableCategories = useMemo(() => {
    if (!snapshot) return [] as SoftwareCategory[];
    const set = new Set<SoftwareCategory>();
    for (const app of snapshot.apps) {
      for (const c of app.categories) set.add(c);
    }
    return Array.from(set).sort();
  }, [snapshot]);

  const filteredApps = useMemo(() => {
    const apps = snapshot?.apps ?? [];
    const q = search.trim().toLowerCase();

    const list = apps.filter((app) => {
      if (sourceFilter !== "all" && !app.sources.includes(sourceFilter as SoftwareSource)) {
        return false;
      }
      if (
        categoryFilter !== "all" &&
        !app.categories.includes(categoryFilter as SoftwareCategory)
      ) {
        return false;
      }
      if (q) {
        const hay = `${app.name} ${app.canonicalId} ${app.summary ?? ""} ${app.developer ?? ""}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    const mult = sortDir === "asc" ? 1 : -1;
    return [...list].sort((a, b) => {
      if (sortKey === "size") {
        return (a.totalFootprintBytes - b.totalFootprintBytes) * mult;
      }
      if (sortKey === "updates") {
        const diff = Number(b.updateAvailable) - Number(a.updateAvailable);
        return diff !== 0 ? diff * mult : a.name.localeCompare(b.name);
      }
      if (sortKey === "recent") {
        const aEpoch = a.lastLaunchedEpoch ?? a.instances[0]?.installedAtEpoch ?? 0;
        const bEpoch = b.lastLaunchedEpoch ?? b.instances[0]?.installedAtEpoch ?? 0;
        return (aEpoch - bEpoch) * mult;
      }
      return a.name.localeCompare(b.name) * mult;
    });
  }, [snapshot, search, sourceFilter, categoryFilter, sortKey, sortDir]);

  const handleLaunch = useCallback(
    async (app: SoftwareApp, source?: SoftwareSource) => {
      try {
        const res = await softwareApi.launchSoftware(
          app.canonicalId,
          source ?? null,
        );
        pushToast({
          tone: "success",
          title: `Launched ${app.name}`,
          detail: res.pid ? `PID ${res.pid}` : formatSourceLabel(res.launchedSource),
        });
      } catch (err) {
        pushToast({
          tone: "danger",
          title: `Could not launch ${app.name}`,
          detail: normalizeNexusError(err).message,
        });
      }
    },
    [pushToast],
  );

  const handleOpenUninstallPlan = useCallback(
    async (app: SoftwareApp, instance?: SoftwareInstallInstance) => {
      const target = instance ?? app.instances[0];
      if (!target) {
        pushToast({
          tone: "warning",
          title: "Uninstall unavailable",
          detail: "No removable package instance metadata found for this app.",
        });
        return;
      }
      setActionBusy(true);
      try {
        const plan = await softwareApi.planSoftwareUninstall(
          app.canonicalId,
          target.source,
          target.packageId,
        );
        setUninstallTargetName(app.name);
        setRemoveUserData(false); // Strictly unchecked by default!
        setRemoveOrphans(false);
        setUninstallPlan(plan);
      } catch (err) {
        pushToast({
          tone: "danger",
          title: "Failed to build uninstall plan",
          detail: normalizeNexusError(err).message,
        });
      } finally {
        setActionBusy(false);
      }
    },
    [pushToast],
  );

  const handleConfirmUninstall = async () => {
    if (!uninstallPlan) return;
    setActionBusy(true);
    try {
      const res = await softwareApi.executeSoftwareUninstall({
        canonicalId: uninstallPlan.canonicalId,
        source: uninstallPlan.targetSource,
        packageId: uninstallPlan.packageId,
        removeUserData,
        removeOrphans,
        planHash: uninstallPlan.planHash,
      });
      pushToast({
        tone: res.success ? "success" : "danger",
        title: res.success
          ? `Uninstalled ${uninstallTargetName}`
          : `Uninstall failed for ${uninstallTargetName}`,
        detail: res.success
          ? `Reclaimed ${formatBytes(res.reclaimedBytes)}`
          : res.outputSummary,
      });
      setUninstallPlan(null);
      setDrawerOpen(false);
      await loadLibrary(true);
    } catch (err) {
      pushToast({
        tone: "danger",
        title: "Uninstall failed",
        detail: normalizeNexusError(err).message,
      });
    } finally {
      setActionBusy(false);
    }
  };

  const handlePlanUpdate = async (app: SoftwareApp, instance: SoftwareInstallInstance) => {
    setActionBusy(true);
    try {
      const plan = await softwareApi.planPackageOperation(
        "upgrade",
        instance.source,
        [instance.packageId],
      );
      setUpdatePlan(plan);
    } catch (err) {
      pushToast({
        tone: "danger",
        title: `Cannot plan update for ${app.name}`,
        detail: normalizeNexusError(err).message,
      });
    } finally {
      setActionBusy(false);
    }
  };

  const handleConfirmUpdate = async () => {
    if (!updatePlan) return;
    setActionBusy(true);
    try {
      const res = await softwareApi.executePackageOperation({
        kind: updatePlan.kind,
        source: updatePlan.source,
        packages: updatePlan.packages,
        planHash: updatePlan.planHash,
        removeUnusedDeps: false,
      });
      pushToast({
        tone: res.success ? "success" : "danger",
        title: res.success ? "Package updated" : "Update failed",
        detail: res.success ? res.stdoutSummary : res.stderrSummary,
      });
      setUpdatePlan(null);
      await loadLibrary(true);
    } catch (err) {
      pushToast({
        tone: "danger",
        title: "Update failed",
        detail: normalizeNexusError(err).message,
      });
    } finally {
      setActionBusy(false);
    }
  };

  const handleSortToggle = (key: string) => {
    const typedKey = key as SortKey;
    if (sortKey === typedKey) {
      setSortDir((d) => (d === "asc" ? "desc" : "asc"));
    } else {
      setSortKey(typedKey);
      setSortDir(typedKey === "size" || typedKey === "recent" ? "desc" : "asc");
    }
  };

  const columns: Array<TableColumn<SoftwareApp>> = useMemo(
    () => [
      {
        key: "name",
        header: "Application",
        width: "minmax(240px, 2.2fr)",
        sortable: true,
        render: (app) => (
          <div className="flex items-center gap-2.5 min-w-0">
            <AppIcon name={app.name} iconPath={app.iconPath} />
            <div className="min-w-0">
              <div className="flex items-center gap-1.5">
                <span className="truncate font-medium text-ink-primary">
                  {app.name}
                </span>
                {app.isEssential && (
                  <Shield
                    className="h-3.5 w-3.5 shrink-0 text-status-warning"
                    aria-label="Essential system component"
                  />
                )}
              </div>
              <p className="truncate text-[11px] text-ink-tertiary">
                {app.summary ?? app.canonicalId}
              </p>
            </div>
          </div>
        ),
      },
      {
        key: "source",
        header: "Source",
        width: "140px",
        render: (app) => (
          <div className="flex items-center gap-1">
            <Badge tone="neutral">{formatSourceLabel(app.primarySource)}</Badge>
            {app.sources.length > 1 && (
              <Badge tone="info" mono>
                +{app.sources.length - 1}
              </Badge>
            )}
          </div>
        ),
      },
      {
        key: "category",
        header: "Category",
        width: "120px",
        render: (app) => (
          <span className="truncate text-[12px] text-ink-secondary">
            {app.categories[0] ? formatCategoryLabel(app.categories[0]) : "Other"}
          </span>
        ),
      },
      {
        key: "updates",
        header: "Version",
        width: "140px",
        sortable: true,
        render: (app) => (
          <div className="flex items-center gap-1.5 min-w-0">
            <span className="truncate font-mono text-[12px] text-ink-secondary tabular">
              {app.version}
            </span>
            {app.updateAvailable && (
              <Badge tone="warning" title={`Update available: ${app.availableVersion ?? "new"}`}>
                Update
              </Badge>
            )}
          </div>
        ),
      },
      {
        key: "size",
        header: "Footprint",
        width: "110px",
        align: "right",
        sortable: true,
        render: (app) => (
          <span className="font-mono text-[12px] text-ink-primary tabular">
            {app.primarySource === "steam" && app.installSizeBytes === 0
              ? "Unknown"
              : formatBytes(app.totalFootprintBytes)}
          </span>
        ),
      },
      {
        key: "actions",
        header: "",
        width: "110px",
        align: "right",
        render: (app) => {
          const canLaunch = app.instances.some((i) => i.canLaunch) || Boolean(app.execCommand);
          return (
            <div
              className="flex items-center justify-end gap-1"
              onClick={(e) => e.stopPropagation()}
            >
              {canLaunch && (
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => void handleLaunch(app)}
                  title={`Launch ${app.name}`}
                >
                  <Play className="h-3 w-3" />
                </Button>
              )}
              <Button
                size="sm"
                variant="secondary"
                onClick={() => {
                  setSelectedApp(app);
                  setDrawerOpen(true);
                }}
              >
                Inspect
              </Button>
            </div>
          );
        },
      },
    ],
    [handleLaunch],
  );

  const activeInstance: SoftwareInstallInstance | undefined =
    (detail?.app ?? selectedApp)?.instances[selectedInstanceIdx] ??
    (detail?.app ?? selectedApp)?.instances[0];

  const contextMenuItems: ContextMenuItem[] = useMemo(() => {
    const app = ctxMenu.app;
    if (!app) return [];
    const inst = app.instances[0];
    return [
      {
        id: "launch",
        label: "Launch Application",
        icon: <Play className="h-3.5 w-3.5" />,
        disabled: !app.instances.some((i) => i.canLaunch) && !app.execCommand,
        onSelect: () => void handleLaunch(app),
      },
      {
        id: "inspect",
        label: "Open Detail Inspector",
        icon: <AppWindow className="h-3.5 w-3.5" />,
        onSelect: () => {
          setSelectedApp(app);
          setDrawerOpen(true);
        },
      },
      {
        id: "open-folder",
        label: "Open Install Location",
        icon: <FolderOpen className="h-3.5 w-3.5" />,
        disabled: !inst?.installPath,
        onSelect: () => {
          if (inst?.installPath) void coreApi.openPathSafely(inst.installPath);
        },
      },
      {
        id: "uninstall",
        label: "Safe Uninstall…",
        icon: <Trash2 className="h-3.5 w-3.5" />,
        danger: true,
        separatorBefore: true,
        disabled: !inst?.canUninstall,
        onSelect: () => void handleOpenUninstallPlan(app, inst),
      },
    ];
  }, [ctxMenu.app, handleLaunch, handleOpenUninstallPlan]);

  const optionalUserDataBytes = useMemo(() => {
    if (!uninstallPlan) return 0;
    return uninstallPlan.optionalUserDataPaths.reduce(
      (sum, p) => sum + p.sizeBytes,
      0,
    );
  }, [uninstallPlan]);

  return (
    <div className="space-y-4">
      {error && (
        <ErrorBanner
          title="Software Discovery Error"
          message={error}
          onRetry={() => void loadLibrary(true)}
        />
      )}

      {/* Summary & Controls Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-2">
          <SearchInput
            inputRef={searchRef}
            value={search}
            onChange={setSearch}
            placeholder="Filter applications by name, ID, or developer…"
            shortcutHint="Ctrl F"
            className="w-[260px]"
          />

          <Select
            aria-label="Filter by category"
            value={categoryFilter}
            onChange={setCategoryFilter}
            options={[
              { value: "all", label: "All Categories" },
              ...availableCategories.map((c) => ({
                value: c,
                label: formatCategoryLabel(c),
              })),
            ]}
          />

          <Select
            aria-label="Sort applications"
            value={sortKey}
            onChange={(val) => {
              const next = val as SortKey;
              setSortKey(next);
              setSortDir(next === "size" || next === "recent" ? "desc" : "asc");
            }}
            options={[
              { value: "name", label: "Sort: Name" },
              { value: "size", label: "Sort: Footprint Size" },
              { value: "updates", label: "Sort: Updates First" },
              { value: "recent", label: "Sort: Recent / Install Date" },
            ]}
          />
        </div>

        <div className="flex items-center gap-2.5">
          {snapshot && (
            <span className="text-[12px] text-ink-tertiary tabular">
              Showing{" "}
              <strong className="font-medium text-ink-primary">
                {filteredApps.length}
              </strong>{" "}
              of {snapshot.totalApps} apps ·{" "}
              <span className="font-mono">
                {formatBytes(snapshot.totalFootprintBytes)}
              </span>
              {snapshot.duplicatesMerged > 0
                ? ` · ${snapshot.duplicatesMerged} merged`
                : ""}
            </span>
          )}
          <Button
            size="sm"
            variant="secondary"
            loading={loading}
            iconLeft={<RefreshCw className="h-3.5 w-3.5" />}
            onClick={() => void loadLibrary(true)}
          >
            Rescan
          </Button>
        </div>
      </div>

      {/* Source Filter Pills */}
      {availableSources.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            onClick={() => setSourceFilter("all")}
            className={`inline-flex h-7 items-center gap-1.5 rounded-control border px-2.5 text-[12px] font-medium transition-colors duration-fast ${
              sourceFilter === "all"
                ? "border-accent-border bg-accent-muted text-accent-text"
                : "border-border-subtle bg-surface text-ink-secondary hover:bg-elevated hover:text-ink-primary"
            }`}
          >
            <span>All Sources</span>
            <span className="font-mono text-[11px] tabular">
              {snapshot?.totalApps ?? 0}
            </span>
          </button>
          {availableSources.map((src) => {
            const count = snapshot?.bySourceCounts[src] ??
              snapshot?.apps.filter((a) => a.sources.includes(src)).length ?? 0;
            const active = sourceFilter === src;
            return (
              <button
                key={src}
                type="button"
                onClick={() => setSourceFilter(src)}
                className={`inline-flex h-7 items-center gap-1.5 rounded-control border px-2.5 text-[12px] font-medium transition-colors duration-fast ${
                  active
                    ? "border-accent-border bg-accent-muted text-accent-text"
                    : "border-border-subtle bg-surface text-ink-secondary hover:bg-elevated hover:text-ink-primary"
                }`}
              >
                <span>{formatSourceLabel(src)}</span>
                <span className="font-mono text-[11px] tabular">{count}</span>
              </button>
            );
          })}
        </div>
      )}

      {/* Virtualized Application Table */}
      <VirtualizedTable
        data={filteredApps}
        columns={columns}
        rowKey={(app) => app.canonicalId}
        rowHeight={48}
        maxHeight="calc(100vh - 245px)"
        sortKey={sortKey}
        sortDir={sortDir}
        onSortChange={handleSortToggle}
        selectedKey={selectedApp?.canonicalId ?? null}
        onSelectRow={(app) => setSelectedApp(app)}
        onRowActivate={(app) => {
          setSelectedApp(app);
          setDrawerOpen(true);
        }}
        onRowContextMenu={(app, e) =>
          setCtxMenu({ open: true, x: e.clientX, y: e.clientY, app })
        }
        loading={loading}
        ariaLabel="Unified Software Library"
        emptyState={
          <EmptyState
            icon={<AppWindow className="h-8 w-8" />}
            title={
              !isDesktopRuntime
                ? "Software Discovery Requires Desktop Runtime"
                : search || sourceFilter !== "all" || categoryFilter !== "all"
                  ? "No applications match your current filters"
                  : "No installed applications discovered"
            }
            description={
              !isDesktopRuntime
                ? "Launch NEXUS via Tauri to index installed desktop apps across Pacman, APT, DNF, Flatpak, Snap, and AppImage."
                : "Try clearing your search or selecting another package source."
            }
            action={
              (search || sourceFilter !== "all" || categoryFilter !== "all") && (
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => {
                    setSearch("");
                    setSourceFilter("all");
                    setCategoryFilter("all");
                  }}
                >
                  Clear Filters
                </Button>
              )
            }
          />
        }
      />

      {/* Right-click Context Menu */}
      <ContextMenu
        open={ctxMenu.open}
        x={ctxMenu.x}
        y={ctxMenu.y}
        items={contextMenuItems}
        onClose={() => setCtxMenu((prev) => ({ ...prev, open: false }))}
      />

      {/* 440px Slide-Over Application Detail Drawer */}
      <DetailDrawer
        open={drawerOpen && selectedApp !== null}
        onClose={() => setDrawerOpen(false)}
        title={selectedApp?.name ?? ""}
        subtitle={selectedApp?.canonicalId}
        icon={
          selectedApp ? (
            <AppIcon
              name={selectedApp.name}
              iconPath={selectedApp.iconPath}
              size="lg"
            />
          ) : undefined
        }
        badges={
          selectedApp && (
            <>
              {selectedApp.sources.map((src) => (
                <Badge key={src} tone="accent">
                  {formatSourceLabel(src)}
                </Badge>
              ))}
              <Badge tone="neutral" mono>
                v{selectedApp.version}
              </Badge>
              {selectedApp.isEssential && (
                <Badge tone="danger">Essential</Badge>
              )}
              {selectedApp.updateAvailable && (
                <Badge tone="warning">
                  Update → {selectedApp.availableVersion ?? "available"}
                </Badge>
              )}
            </>
          )
        }
        headerActions={
          selectedApp &&
          activeInstance && (
            <>
              {(activeInstance.canLaunch || selectedApp.execCommand) && (
                <Button
                  size="sm"
                  variant="primary"
                  iconLeft={<Play className="h-3.5 w-3.5" />}
                  onClick={() =>
                    void handleLaunch(selectedApp, activeInstance.source)
                  }
                >
                  Launch
                </Button>
              )}
              {activeInstance.installPath && (
                <Button
                  size="sm"
                  variant="secondary"
                  iconLeft={<FolderOpen className="h-3.5 w-3.5" />}
                  onClick={() => {
                    if (activeInstance.installPath) {
                      void coreApi.openPathSafely(activeInstance.installPath);
                    }
                  }}
                >
                  Open Folder
                </Button>
              )}
              {selectedApp.updateAvailable && (
                <Button
                  size="sm"
                  variant="secondary"
                  loading={actionBusy}
                  iconLeft={<ArrowUpCircle className="h-3.5 w-3.5" />}
                  onClick={() => void handlePlanUpdate(selectedApp, activeInstance)}
                >
                  Update
                </Button>
              )}
              {activeInstance.canUninstall && (
                <Button
                  size="sm"
                  variant="danger-ghost"
                  loading={actionBusy}
                  iconLeft={<Trash2 className="h-3.5 w-3.5" />}
                  onClick={() =>
                    void handleOpenUninstallPlan(selectedApp, activeInstance)
                  }
                >
                  Uninstall
                </Button>
              )}
            </>
          )
        }
      >
        {selectedApp && (
          <>
            {selectedApp.description && (
              <p className="text-[12px] leading-5 text-ink-secondary">
                {selectedApp.description}
              </p>
            )}

            {/* Multi-Source Instance Switcher */}
            {selectedApp.instances.length > 1 && (
              <div className="space-y-1.5">
                <p className="text-[11px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary">
                  Installed Sources ({selectedApp.instances.length})
                </p>
                <div className="flex flex-wrap gap-1.5">
                  {selectedApp.instances.map((inst, idx) => (
                    <button
                      key={`${inst.source}-${inst.packageId}`}
                      type="button"
                      onClick={() => setSelectedInstanceIdx(idx)}
                      className={`rounded-control border px-2.5 py-1 text-[12px] font-medium transition-colors ${
                        selectedInstanceIdx === idx
                          ? "border-accent-border bg-accent-muted text-accent-text"
                          : "border-border-default bg-elevated text-ink-secondary hover:text-ink-primary"
                      }`}
                    >
                      {formatSourceLabel(inst.source)} · {inst.version}
                    </button>
                  ))}
                </div>
                {selectedApp.deduplicationReason && (
                  <p className="text-[11px] text-ink-tertiary">
                    Merged: {selectedApp.deduplicationReason}
                  </p>
                )}
              </div>
            )}

            {/* Honest Storage Breakdown */}
            <div className="space-y-2.5 border-t border-border-subtle pt-4">
              <div className="flex items-center justify-between">
                <h3 className="text-[12px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary">
                  Honest Storage Breakdown
                </h3>
                <span className="font-mono text-[12px] font-medium text-ink-primary tabular">
                  {selectedApp.primarySource === "steam" &&
                  (detail?.storageBreakdown?.installBytes ??
                    selectedApp.installSizeBytes) === 0
                    ? "Unknown"
                    : formatBytes(selectedApp.totalFootprintBytes)}
                </span>
              </div>

              {detailLoading ? (
                <div className="space-y-2">
                  <LoadingSkeleton className="h-2 w-full" />
                  <LoadingSkeleton className="h-4 w-3/4" />
                  <LoadingSkeleton className="h-4 w-2/3" />
                </div>
              ) : (
                <>
                  {(() => {
                    const bd = detail?.storageBreakdown;
                    const installBytes = bd?.installBytes ?? selectedApp.installSizeBytes;
                    const isUnknownSteamSize =
                      selectedApp.primarySource === "steam" && installBytes === 0;
                    const configBytes = bd?.configBytes ?? 0;
                    const dataBytes = bd?.dataBytes ?? selectedApp.userDataBytes;
                    const cacheBytes = bd?.cacheBytes ?? selectedApp.cacheBytes;
                    const sharedBytes = bd?.sharedRuntimeBytes ?? 0;
                    const total = installBytes + configBytes + dataBytes + cacheBytes;

                    return (
                      <>
                        <StackedBar
                          total={total}
                          segments={[
                            {
                              id: "bin",
                              label: `Binaries: ${isUnknownSteamSize ? "Unknown" : formatBytes(installBytes)}`,
                              value: installBytes,
                              color: "var(--chart-primary)",
                            },
                            {
                              id: "data",
                              label: `Config & Data: ${formatBytes(configBytes + dataBytes)}`,
                              value: configBytes + dataBytes,
                              color: "var(--chart-secondary)",
                            },
                            {
                              id: "cache",
                              label: `Cache: ${formatBytes(cacheBytes)}`,
                              value: cacheBytes,
                              color: "var(--chart-series-4)",
                            },
                          ]}
                        />
                        <div className="divide-y divide-border-subtle text-[12px]">
                          <div className="flex justify-between py-1.5">
                            <span className="text-ink-secondary">Application Binaries</span>
                            <span className="font-mono text-ink-primary tabular">
                              {isUnknownSteamSize ? "Unknown" : formatBytes(installBytes)}
                            </span>
                          </div>
                          <div className="flex justify-between py-1.5">
                            <span className="text-ink-secondary">User Config & Data</span>
                            <span className="font-mono text-ink-primary tabular">
                              {formatBytes(configBytes + dataBytes)}
                            </span>
                          </div>
                          <div className="flex justify-between py-1.5">
                            <span className="text-ink-secondary">Reclaimable Cache</span>
                            <span className="font-mono text-ink-primary tabular">
                              {formatBytes(cacheBytes)}
                            </span>
                          </div>
                          {sharedBytes > 0 && (
                            <div className="py-1.5">
                              <div className="flex justify-between">
                                <span className="text-ink-secondary">Shared Runtime</span>
                                <span className="font-mono text-ink-secondary tabular">
                                  {formatBytes(sharedBytes)}
                                </span>
                              </div>
                              <p className="mt-0.5 text-[11px] text-ink-tertiary">
                                Shared across multiple apps — not double-counted or freed unless last dependent is removed.
                              </p>
                            </div>
                          )}
                        </div>
                      </>
                    );
                  })()}
                </>
              )}
            </div>

            {/* Structured Metadata */}
            <div className="border-t border-border-subtle pt-4">
              <KeyValueGrid
                columns={2}
                items={[
                  {
                    label: "Package ID",
                    value: activeInstance?.packageId ?? selectedApp.canonicalId,
                    mono: true,
                  },
                  {
                    label: "Source Backend",
                    value: formatSourceLabel(
                      activeInstance?.source ?? selectedApp.primarySource,
                    ),
                  },
                  {
                    label: "Installed Date",
                    value: formatEpochDate(activeInstance?.installedAtEpoch),
                    mono: true,
                  },
                  {
                    label: "Repository",
                    value: activeInstance?.originRepo ?? "—",
                    mono: true,
                  },
                  {
                    label: "Developer",
                    value: selectedApp.developer ?? "—",
                  },
                  {
                    label: "License",
                    value: selectedApp.license ?? "—",
                  },
                  {
                    label: "Install Path",
                    value: activeInstance?.installPath ?? "—",
                    mono: true,
                  },
                  {
                    label: "Desktop Entry",
                    value:
                      activeInstance?.desktopFilePath ??
                      selectedApp.desktopFilePath ??
                      "—",
                    mono: true,
                  },
                ]}
              />
              {selectedApp.homepage && (
                <div className="mt-3">
                  {/^https?:\/\//i.test(selectedApp.homepage.trim()) ? (
                    <a
                      href={selectedApp.homepage.trim()}
                      target="_blank"
                      rel="noreferrer"
                      className="inline-flex items-center gap-1 text-[12px] text-accent-text hover:underline"
                    >
                      <span>{selectedApp.homepage}</span>
                      <ExternalLink className="h-3 w-3" />
                    </a>
                  ) : (
                    <span className="text-[12px] text-ink-secondary">
                      {selectedApp.homepage}
                    </span>
                  )}
                </div>
              )}
            </div>

            {/* Dependencies / Reverse Dependencies */}
            {detail &&
              (detail.relatedPackages.length > 0 ||
                detail.reverseDependencies.length > 0) && (
                <div className="space-y-3 border-t border-border-subtle pt-4">
                  {detail.relatedPackages.length > 0 && (
                    <div>
                      <p className="mb-1.5 text-[11px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary">
                        Related Packages ({detail.relatedPackages.length})
                      </p>
                      <div className="flex flex-wrap gap-1">
                        {detail.relatedPackages.slice(0, 20).map((pkg) => (
                          <Badge key={pkg} tone="neutral" mono>
                            {pkg}
                          </Badge>
                        ))}
                      </div>
                    </div>
                  )}
                  {detail.reverseDependencies.length > 0 && (
                    <div>
                      <p className="mb-1.5 text-[11px] font-semibold uppercase tracking-[0.04em] text-status-warning">
                        Required By ({detail.reverseDependencies.length})
                      </p>
                      <div className="flex flex-wrap gap-1">
                        {detail.reverseDependencies.slice(0, 20).map((dep) => (
                          <Badge key={dep} tone="warning" mono>
                            {dep}
                          </Badge>
                        ))}
                      </div>
                    </div>
                  )}
                </div>
              )}
          </>
        )}
      </DetailDrawer>

      {/* Safe Uninstall Confirmation Modal */}
      <ConfirmPlanModal
        open={uninstallPlan !== null}
        onClose={() => setUninstallPlan(null)}
        onConfirm={() => void handleConfirmUninstall()}
        title={`Uninstall ${uninstallTargetName}?`}
        description={
          uninstallPlan
            ? `Removes ${uninstallPlan.packageId} via ${formatSourceLabel(uninstallPlan.targetSource)}.`
            : undefined
        }
        riskLevel={uninstallPlan?.riskLevel}
        isEssential={uninstallPlan?.isEssential}
        isBlocked={uninstallPlan?.riskLevel === "blocked"}
        requiresElevation={uninstallPlan?.requiresElevation}
        warnings={uninstallPlan?.warnings}
        affectedItems={uninstallPlan?.affectedPackages}
        affectedLabel="Packages to remove"
        reverseDependencies={uninstallPlan?.reverseDependencies}
        spaceDeltaBytes={uninstallPlan?.estimatedReclaimBytes}
        spaceDeltaLabel="Estimated Space Reclaimed"
        commands={uninstallPlan ? [uninstallPlan.commandPreview] : []}
        optionalCheckboxes={
          uninstallPlan
            ? [
                ...(uninstallPlan.optionalUserDataPaths.length > 0
                  ? [
                      {
                        id: "user-data",
                        label: `Also remove user config & data (${formatBytes(optionalUserDataBytes)})`,
                        detail: uninstallPlan.optionalUserDataPaths
                          .map((p) => p.path)
                          .join(", "),
                        checked: removeUserData,
                        onChange: setRemoveUserData,
                      },
                    ]
                  : []),
                {
                  id: "orphans",
                  label: "Also remove unused orphan dependencies",
                  detail:
                    "Leaves shared packages intact if required by other installed software.",
                  checked: removeOrphans,
                  onChange: setRemoveOrphans,
                },
              ]
            : []
        }
        confirmLabel={
          uninstallPlan?.requiresElevation
            ? "Authenticate & Uninstall"
            : "Uninstall Application"
        }
        confirmVariant="danger"
        busy={actionBusy}
      />

      {/* Safe Package Update Confirmation Modal */}
      <ConfirmPlanModal
        open={updatePlan !== null}
        onClose={() => setUpdatePlan(null)}
        onConfirm={() => void handleConfirmUpdate()}
        title={`Update ${updatePlan?.packages.join(", ") ?? "Application"}?`}
        riskLevel={updatePlan?.riskLevel ?? "safe"}
        isBlocked={updatePlan?.isBlocked}
        blockReason={updatePlan?.blockReason}
        requiresElevation={updatePlan?.requiresElevation}
        warnings={updatePlan?.warnings}
        affectedItems={updatePlan?.affectedPackages}
        spaceDeltaBytes={updatePlan?.estimatedDiskDeltaBytes}
        commands={updatePlan ? [updatePlan.commandPreview] : []}
        confirmLabel={
          updatePlan?.requiresElevation ? "Authenticate & Update" : "Update Now"
        }
        confirmVariant="primary"
        busy={actionBusy}
      />
    </div>
  );
}

export default SoftwareLibraryView;
