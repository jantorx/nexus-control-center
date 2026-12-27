import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowUpCircle,
  Boxes,
  ChevronDown,
  ChevronUp,
  Download,
  RefreshCw,
  Search,
  Shield,
  Terminal,
  Trash2,
} from "lucide-react";
import type {
  PackageManagerStatus,
  PackageOperationKind,
  PackageOperationPlan,
  PackageUpdateItem,
  SoftwareSource,
  SystemPackage,
  UpdateSummary,
} from "@/types";
import { normalizeNexusError, softwareApi } from "@/lib/tauri";
import {
  formatBytes,
  formatEpochDate,
  formatSourceLabel,
  formatTimeShort,
} from "@/lib/format";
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
  Panel,
  ProgressBar,
  SearchInput,
  SegmentedControl,
  Switch,
  type TableColumn,
  useToast,
  VirtualizedTable,
} from "@/design-system";

type PackageTab = "installed" | "search" | "updates";
type ViewComplexity = "simple" | "advanced";

export function PackagesView() {
  const {
    isDesktopRuntime,
    refreshCounter,
    activePkgOp,
    pkgConsoleLogs,
    clearPkgConsole,
  } = useApp();
  const { pushToast } = useToast();
  const searchRef = useRef<HTMLInputElement>(null);

  const [tab, setTab] = useState<PackageTab>("installed");
  const [complexity, setComplexity] = useState<ViewComplexity>("simple");
  const [managers, setManagers] = useState<PackageManagerStatus[]>([]);

  // Installed tab state
  const [installedPkgs, setInstalledPkgs] = useState<SystemPackage[]>([]);
  const [installedSearch, setInstalledSearch] = useState("");
  const [orphansOnly, setOrphansOnly] = useState(false);
  const [sourceFilter, setSourceFilter] = useState<string>("all");
  const [installedLoading, setInstalledLoading] = useState(false);

  // Repo search tab state
  const [repoQuery, setRepoQuery] = useState("");
  const [repoResults, setRepoResults] = useState<SystemPackage[]>([]);
  const [repoSearching, setRepoSearching] = useState(false);

  // Updates tab state
  const [updates, setUpdates] = useState<UpdateSummary | null>(null);
  const [updatesLoading, setUpdatesLoading] = useState(false);

  const [error, setError] = useState<string | null>(null);
  const [selectedPkg, setSelectedPkg] = useState<SystemPackage | null>(null);
  const [drawerOpen, setDrawerOpen] = useState(false);

  // Plan confirmation modal
  const [opPlan, setOpPlan] = useState<PackageOperationPlan | null>(null);
  const [removeUnusedDeps, setRemoveUnusedDeps] = useState(false);
  const [opBusy, setOpBusy] = useState(false);

  // Collapsible progress console
  const [consoleOpen, setConsoleOpen] = useState(false);

  useEffect(() => {
    if (activePkgOp && !activePkgOp.finished) {
      setConsoleOpen(true);
    }
  }, [activePkgOp]);

  const loadManagersAndInstalled = useCallback(async () => {
    if (!isDesktopRuntime) return;
    setInstalledLoading(true);
    setError(null);
    try {
      const [mgrs, pkgRes] = await Promise.all([
        softwareApi.getPackageManagers(),
        softwareApi.searchPackages({
          query: "",
          sources: [],
          installedOnly: true,
          updatesOnly: false,
          orphansOnly: false,
          limit: 2000,
          offset: 0,
        }),
      ]);
      setManagers(mgrs);
      setInstalledPkgs(pkgRes.items);
    } catch (err) {
      setError(normalizeNexusError(err).message);
    } finally {
      setInstalledLoading(false);
    }
  }, [isDesktopRuntime]);

  const loadUpdates = useCallback(
    async (forceSync = false) => {
      if (!isDesktopRuntime) return;
      setUpdatesLoading(true);
      setError(null);
      try {
        const res = await softwareApi.checkPackageUpdates(forceSync);
        setUpdates(res);
        if (res.managerStatuses.length > 0) {
          setManagers(res.managerStatuses);
        }
      } catch (err) {
        setError(normalizeNexusError(err).message);
      } finally {
        setUpdatesLoading(false);
      }
    },
    [isDesktopRuntime],
  );

  useEffect(() => {
    void loadManagersAndInstalled();
  }, [loadManagersAndInstalled, refreshCounter]);

  useEffect(() => {
    if (tab === "updates" && !updates && isDesktopRuntime) {
      void loadUpdates(false);
    }
  }, [tab, updates, isDesktopRuntime, loadUpdates]);

  const handleRefreshCurrent = useCallback(() => {
    if (tab === "updates") {
      void loadUpdates(true);
    } else {
      void loadManagersAndInstalled();
    }
  }, [tab, loadUpdates, loadManagersAndInstalled]);

  useViewShortcuts({ searchRef, onRefresh: handleRefreshCurrent });

  const handleRepoSearch = async () => {
    if (!isDesktopRuntime || !repoQuery.trim()) return;
    setRepoSearching(true);
    setError(null);
    try {
      const res = await softwareApi.searchPackages({
        query: repoQuery.trim(),
        sources:
          sourceFilter !== "all" ? [sourceFilter as SoftwareSource] : [],
        installedOnly: false,
        updatesOnly: false,
        orphansOnly: false,
        limit: 150,
        offset: 0,
      });
      setRepoResults(res.items);
    } catch (err) {
      setError(normalizeNexusError(err).message);
    } finally {
      setRepoSearching(false);
    }
  };

  const openOperationPlan = useCallback(
    async (
      kind: PackageOperationKind,
      source: SoftwareSource,
      packages: string[],
    ) => {
      setOpBusy(true);
      try {
        const plan = await softwareApi.planPackageOperation(
          kind,
          source,
          packages,
        );
        setRemoveUnusedDeps(false);
        setOpPlan(plan);
      } catch (err) {
        pushToast({
          tone: "danger",
          title: "Could not plan package operation",
          detail: normalizeNexusError(err).message,
        });
      } finally {
        setOpBusy(false);
      }
    },
    [pushToast],
  );

  const confirmOperation = async () => {
    if (!opPlan) return;
    setOpBusy(true);
    setConsoleOpen(true);
    try {
      const res = await softwareApi.executePackageOperation({
        kind: opPlan.kind,
        source: opPlan.source,
        packages: opPlan.packages,
        planHash: opPlan.planHash,
        removeUnusedDeps,
      });
      pushToast({
        tone: res.success ? "success" : "danger",
        title: res.success
          ? `Package ${opPlan.kind} completed`
          : `Package ${opPlan.kind} failed`,
        detail: res.success ? res.stdoutSummary : res.stderrSummary,
      });
      setOpPlan(null);
      setDrawerOpen(false);
      await loadManagersAndInstalled();
      if (tab === "updates") {
        await loadUpdates(false);
      }
    } catch (err) {
      pushToast({
        tone: "danger",
        title: "Package operation failed",
        detail: normalizeNexusError(err).message,
      });
    } finally {
      setOpBusy(false);
    }
  };

  const primaryManager = useMemo(
    () => managers.find((m) => m.isPrimary && m.available) ?? managers.find((m) => m.available),
    [managers],
  );

  const filteredInstalled = useMemo(() => {
    const q = installedSearch.trim().toLowerCase();
    return installedPkgs.filter((pkg) => {
      if (complexity === "simple") {
        // Simple Mode highlights explicit user-facing packages and hides low-level dependency noise
        if (pkg.reason === "dependency") return false;
      }
      if (orphansOnly && !pkg.isOrphan) return false;
      if (sourceFilter !== "all" && pkg.source !== sourceFilter) return false;
      if (q) {
        const hay = `${pkg.name} ${pkg.description} ${pkg.repository ?? ""}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [installedPkgs, complexity, orphansOnly, sourceFilter, installedSearch]);

  const orphanCount = useMemo(
    () => installedPkgs.filter((p) => p.isOrphan).length,
    [installedPkgs],
  );

  const installedColumns: Array<TableColumn<SystemPackage>> = useMemo(
    () => [
      {
        key: "name",
        header: "Package",
        width: "minmax(220px, 2fr)",
        render: (pkg) => (
          <div className="min-w-0">
            <div className="flex items-center gap-1.5">
              <span className="truncate font-mono text-[12px] font-medium text-ink-primary">
                {pkg.name}
              </span>
              {pkg.isEssential && (
                <Badge tone="danger" title="Essential system package">
                  <Shield className="h-2.5 w-2.5" />
                  Essential
                </Badge>
              )}
              {pkg.isOrphan && <Badge tone="warning">Orphan</Badge>}
            </div>
            <p className="truncate text-[11px] text-ink-tertiary">
              {pkg.description || "—"}
            </p>
          </div>
        ),
      },
      {
        key: "classification",
        header: "Role",
        width: "120px",
        render: (pkg) =>
          pkg.isEssential ? (
            <Badge tone="danger">System Core</Badge>
          ) : pkg.reason === "explicit" ? (
            <Badge tone="accent">Explicit</Badge>
          ) : pkg.reason === "dependency" ? (
            <Badge tone="neutral">Dependency</Badge>
          ) : (
            <Badge tone="neutral">Package</Badge>
          ),
      },
      {
        key: "source",
        header: "Source",
        width: "110px",
        render: (pkg) => (
          <Badge tone="neutral" mono>
            {formatSourceLabel(pkg.source)}
          </Badge>
        ),
      },
      {
        key: "version",
        header: "Version",
        width: "140px",
        render: (pkg) => (
          <span className="block truncate font-mono text-[12px] text-ink-secondary tabular">
            {pkg.version}
          </span>
        ),
      },
      {
        key: "size",
        header: "Size",
        width: "100px",
        align: "right",
        render: (pkg) => (
          <span className="font-mono text-[12px] text-ink-primary tabular">
            {formatBytes(pkg.installedSizeBytes)}
          </span>
        ),
      },
    ],
    [],
  );

  const repoColumns: Array<TableColumn<SystemPackage>> = useMemo(
    () => [
      {
        key: "name",
        header: "Package",
        width: "minmax(220px, 2.2fr)",
        render: (pkg) => (
          <div className="min-w-0">
            <span className="block truncate font-mono text-[12px] font-medium text-ink-primary">
              {pkg.name}
            </span>
            <p className="truncate text-[11px] text-ink-tertiary">
              {pkg.description || "—"}
            </p>
          </div>
        ),
      },
      {
        key: "source",
        header: "Repository",
        width: "140px",
        render: (pkg) => (
          <Badge tone="neutral" mono>
            {pkg.repository ?? formatSourceLabel(pkg.source)}
          </Badge>
        ),
      },
      {
        key: "version",
        header: "Version",
        width: "130px",
        render: (pkg) => (
          <span className="block truncate font-mono text-[12px] text-ink-secondary tabular">
            {pkg.availableVersion ?? pkg.version}
          </span>
        ),
      },
      {
        key: "action",
        header: "",
        width: "110px",
        align: "right",
        render: (pkg) => (
          <div onClick={(e) => e.stopPropagation()}>
            <Button
              size="sm"
              variant="primary"
              iconLeft={<Download className="h-3 w-3" />}
              onClick={() =>
                void openOperationPlan("install", pkg.source, [pkg.name])
              }
            >
              Install
            </Button>
          </div>
        ),
      },
    ],
    [openOperationPlan],
  );

  const updateColumns: Array<TableColumn<PackageUpdateItem>> = useMemo(
    () => [
      {
        key: "name",
        header: "Package",
        width: "minmax(200px, 2fr)",
        render: (u) => (
          <div className="min-w-0">
            <div className="flex items-center gap-1.5">
              <span className="truncate font-mono text-[12px] font-medium text-ink-primary">
                {u.name}
              </span>
              {u.isSecurity && <Badge tone="danger">Security</Badge>}
            </div>
            {u.summary && (
              <p className="truncate text-[11px] text-ink-tertiary">
                {u.summary}
              </p>
            )}
          </div>
        ),
      },
      {
        key: "source",
        header: "Source",
        width: "120px",
        render: (u) => (
          <Badge tone="neutral" mono>
            {u.repository ?? formatSourceLabel(u.source)}
          </Badge>
        ),
      },
      {
        key: "versions",
        header: "Version Change",
        width: "210px",
        render: (u) => (
          <span className="font-mono text-[12px] tabular">
            <span className="text-ink-tertiary">{u.currentVersion}</span>
            <span className="mx-1.5 text-ink-tertiary">→</span>
            <span className="text-status-success">{u.newVersion}</span>
          </span>
        ),
      },
      {
        key: "download",
        header: "Download",
        width: "100px",
        align: "right",
        render: (u) => (
          <span className="font-mono text-[12px] text-ink-secondary tabular">
            {formatBytes(u.downloadSizeBytes)}
          </span>
        ),
      },
      {
        key: "action",
        header: "",
        width: "100px",
        align: "right",
        render: (u) => (
          <Button
            size="sm"
            variant="secondary"
            onClick={() => void openOperationPlan("upgrade", u.source, [u.name])}
          >
            Update
          </Button>
        ),
      },
    ],
    [openOperationPlan],
  );

  return (
    <div className="space-y-4">
      {error && (
        <ErrorBanner
          title="Package Subsystem Error"
          message={error}
          onRetry={handleRefreshCurrent}
        />
      )}

      {/* Package Manager Status Strip */}
      {managers.length > 0 && (
        <div className="flex flex-wrap items-center gap-2">
          {managers.map((mgr) => (
            <div
              key={mgr.kind}
              className="inline-flex items-center gap-2 rounded-control border border-border-default bg-surface px-2.5 py-1.5 text-[12px]"
            >
              <span
                className={`h-1.5 w-1.5 rounded-pill ${
                  mgr.available ? "bg-status-success" : "bg-ink-disabled"
                }`}
              />
              <span className="font-medium text-ink-primary capitalize">
                {mgr.kind}
              </span>
              {mgr.available ? (
                <span className="font-mono text-[11px] text-ink-tertiary tabular">
                  {mgr.installedCount !== null ? `${mgr.installedCount} pkgs` : "ready"}
                  {mgr.pendingUpdatesCount ? ` · ${mgr.pendingUpdatesCount} upd` : ""}
                </span>
              ) : (
                <span className="text-[11px] text-ink-tertiary">unavailable</span>
              )}
            </div>
          ))}
        </div>
      )}

      {/* Main Segmented Tabs + Contextual Actions */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <SegmentedControl
          ariaLabel="Package Center Views"
          value={tab}
          onChange={setTab}
          options={[
            {
              value: "installed",
              label: "Installed Packages",
              count: installedPkgs.length || undefined,
            },
            { value: "search", label: "Search Repositories" },
            {
              value: "updates",
              label: "Available Updates",
              count: updates?.totalUpdates,
            },
          ]}
        />

        <div className="flex flex-wrap items-center gap-2">
          {tab === "installed" && (
            <SegmentedControl
              ariaLabel="Package Complexity Mode"
              size="sm"
              value={complexity}
              onChange={setComplexity}
              options={[
                { value: "simple", label: "Simple Mode" },
                { value: "advanced", label: "Advanced Mode" },
              ]}
            />
          )}

          {tab === "installed" &&
            complexity === "advanced" &&
            orphanCount > 0 &&
            primaryManager && (
              <Button
                size="sm"
                variant="secondary"
                iconLeft={<Trash2 className="h-3.5 w-3.5" />}
                onClick={() =>
                  void openOperationPlan(
                    "removeOrphans",
                    primaryManager.kind === "paru" || primaryManager.kind === "yay"
                      ? "pacman"
                      : (primaryManager.kind as SoftwareSource),
                    [],
                  )
                }
              >
                Remove Orphans ({orphanCount})
              </Button>
            )}

          {tab === "updates" && (
            <>
              <Button
                size="sm"
                variant="secondary"
                loading={updatesLoading}
                iconLeft={<RefreshCw className="h-3.5 w-3.5" />}
                onClick={() => void loadUpdates(true)}
              >
                Sync & Check
              </Button>
              {updates && updates.totalUpdates > 0 && primaryManager && (
                <Button
                  size="sm"
                  variant="primary"
                  iconLeft={<ArrowUpCircle className="h-3.5 w-3.5" />}
                  onClick={() =>
                    void openOperationPlan(
                      "upgradeAll",
                      primaryManager.kind === "paru" || primaryManager.kind === "yay"
                        ? "pacman"
                        : (primaryManager.kind as SoftwareSource),
                      updates.items.map((i) => i.name),
                    )
                  }
                >
                  Upgrade All ({updates.totalUpdates})
                </Button>
              )}
            </>
          )}
        </div>
      </div>

      {/* TAB 1: Installed Packages */}
      {tab === "installed" && (
        <div className="space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2.5">
            <div className="flex flex-wrap items-center gap-2.5">
              <SearchInput
                inputRef={searchRef}
                value={installedSearch}
                onChange={setInstalledSearch}
                placeholder="Filter installed packages…"
                shortcutHint="Ctrl F"
                className="w-[260px]"
              />
              {complexity === "advanced" && (
                <Switch
                  checked={orphansOnly}
                  onChange={setOrphansOnly}
                  label={`Orphans only (${orphanCount})`}
                />
              )}
            </div>
            <span className="text-[12px] text-ink-tertiary tabular">
              Showing {filteredInstalled.length} packages
              {complexity === "simple"
                ? " (explicitly installed — switch to Advanced for dependencies)"
                : " (all packages & libraries)"}
            </span>
          </div>

          <VirtualizedTable
            data={filteredInstalled}
            columns={installedColumns}
            rowKey={(p) => `${p.source}:${p.name}`}
            rowHeight={44}
            maxHeight="calc(100vh - 340px)"
            selectedKey={selectedPkg ? `${selectedPkg.source}:${selectedPkg.name}` : null}
            onSelectRow={(p) => setSelectedPkg(p)}
            onRowActivate={(p) => {
              setSelectedPkg(p);
              setDrawerOpen(true);
            }}
            loading={installedLoading}
            ariaLabel="Installed System Packages"
            emptyState={
              <EmptyState
                icon={<Boxes className="h-8 w-8" />}
                title="No installed packages to display"
                description={
                  !isDesktopRuntime
                    ? "Connect to the NEXUS desktop runtime to query native Linux package databases."
                    : "Try switching to Advanced Mode or clearing your search query."
                }
              />
            }
          />
        </div>
      )}

      {/* TAB 2: Search Repositories */}
      {tab === "search" && (
        <div className="space-y-3">
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void handleRepoSearch();
            }}
            className="flex flex-wrap items-center gap-2"
          >
            <SearchInput
              inputRef={searchRef}
              value={repoQuery}
              onChange={setRepoQuery}
              placeholder="Search repositories (e.g. ripgrep, vlc, htop, neovim)…"
              className="w-[320px]"
            />
            <Button
              type="submit"
              variant="primary"
              loading={repoSearching}
              iconLeft={<Search className="h-3.5 w-3.5" />}
              disabled={!isDesktopRuntime || !repoQuery.trim()}
            >
              Search
            </Button>
            {managers.filter((m) => m.available && m.supportsSearch).length > 1 && (
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => setSourceFilter("all")}
                  className={`h-7 rounded-control border px-2 text-[11px] font-medium ${
                    sourceFilter === "all"
                      ? "border-accent-border bg-accent-muted text-accent-text"
                      : "border-border-subtle bg-surface text-ink-secondary"
                  }`}
                >
                  All Managers
                </button>
                {managers
                  .filter((m) => m.available && m.supportsSearch)
                  .map((m) => (
                    <button
                      key={m.kind}
                      type="button"
                      onClick={() => setSourceFilter(m.kind)}
                      className={`h-7 rounded-control border px-2 text-[11px] font-medium capitalize ${
                        sourceFilter === m.kind
                          ? "border-accent-border bg-accent-muted text-accent-text"
                          : "border-border-subtle bg-surface text-ink-secondary"
                      }`}
                    >
                      {m.kind}
                    </button>
                  ))}
              </div>
            )}
          </form>

          <VirtualizedTable
            data={repoResults}
            columns={repoColumns}
            rowKey={(p) => `${p.source}:${p.repository ?? ""}:${p.name}`}
            rowHeight={44}
            maxHeight="calc(100vh - 340px)"
            loading={repoSearching}
            ariaLabel="Repository Search Results"
            emptyState={
              <EmptyState
                icon={<Search className="h-8 w-8" />}
                title="Search Native & Flatpak Repositories"
                description="Enter a package name above and press Enter. Every installation previews the exact command and affected dependencies before executing."
              />
            }
          />
        </div>
      )}

      {/* TAB 3: Available Updates */}
      {tab === "updates" && (
        <div className="space-y-3">
          {updates && (
            <div className="flex flex-wrap items-center gap-4 text-[12px] text-ink-secondary tabular">
              <span>
                Pending:{" "}
                <strong className="font-mono text-ink-primary">
                  {updates.totalUpdates}
                </strong>
              </span>
              {updates.securityUpdates > 0 && (
                <Badge tone="danger">
                  {updates.securityUpdates} security updates
                </Badge>
              )}
              <span>
                Download:{" "}
                <strong className="font-mono text-ink-primary">
                  {formatBytes(updates.totalDownloadBytes)}
                </strong>
              </span>
            </div>
          )}

          <VirtualizedTable
            data={updates?.items ?? []}
            columns={updateColumns}
            rowKey={(u) => `${u.source}:${u.name}`}
            rowHeight={44}
            maxHeight="calc(100vh - 340px)"
            loading={updatesLoading}
            ariaLabel="Available Package Updates"
            emptyState={
              <EmptyState
                icon={<ArrowUpCircle className="h-8 w-8" />}
                title={
                  updates
                    ? "Your system packages are up to date"
                    : "No update check run yet"
                }
                description="NEXUS never installs updates silently in the background. Click Sync & Check to inspect pending package updates."
                action={
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => void loadUpdates(true)}
                    disabled={!isDesktopRuntime}
                  >
                    Check for Updates
                  </Button>
                }
              />
            }
          />
        </div>
      )}

      {/* Collapsible Live Package Operation Output Console */}
      {(pkgConsoleLogs.length > 0 || activePkgOp) && (
        <Panel padded={false} className="overflow-hidden">
          <div className="flex items-center justify-between border-b border-border-subtle bg-elevated px-3.5 py-2">
            <button
              type="button"
              onClick={() => setConsoleOpen((o) => !o)}
              className="flex items-center gap-2 text-[12px] font-medium text-ink-primary"
            >
              <Terminal className="h-3.5 w-3.5 text-accent-text" />
              <span>Package Operation Console</span>
              {activePkgOp && (
                <Badge
                  tone={
                    activePkgOp.finished
                      ? activePkgOp.success
                        ? "success"
                        : "danger"
                      : "accent"
                  }
                >
                  {activePkgOp.stage}
                </Badge>
              )}
              {consoleOpen ? (
                <ChevronDown className="h-3.5 w-3.5 text-ink-tertiary" />
              ) : (
                <ChevronUp className="h-3.5 w-3.5 text-ink-tertiary" />
              )}
            </button>

            <div className="flex items-center gap-2">
              {activePkgOp?.percent !== null &&
                activePkgOp?.percent !== undefined && (
                  <div className="w-28">
                    <ProgressBar percent={activePkgOp.percent} />
                  </div>
                )}
              <Button size="sm" variant="ghost" onClick={clearPkgConsole}>
                Clear
              </Button>
            </div>
          </div>

          {consoleOpen && (
            <div className="max-h-48 overflow-y-auto bg-inset p-3 font-mono text-[11px] leading-[17px]">
              {pkgConsoleLogs.map((entry) => (
                <div
                  key={entry.id}
                  className={
                    entry.isStderr ? "text-status-danger" : "text-ink-secondary"
                  }
                >
                  <span className="mr-2 text-ink-tertiary tabular">
                    [{formatTimeShort(entry.timestampMs)}]
                  </span>
                  <span>{entry.line}</span>
                </div>
              ))}
            </div>
          )}
        </Panel>
      )}

      {/* Package Detail Drawer */}
      <DetailDrawer
        open={drawerOpen && selectedPkg !== null}
        onClose={() => setDrawerOpen(false)}
        title={selectedPkg?.name ?? ""}
        subtitle={
          selectedPkg
            ? `${formatSourceLabel(selectedPkg.source)} · ${selectedPkg.version}`
            : undefined
        }
        badges={
          selectedPkg && (
            <>
              <Badge tone="neutral" mono>
                {selectedPkg.repository ?? formatSourceLabel(selectedPkg.source)}
              </Badge>
              <Badge tone="neutral">{selectedPkg.reason}</Badge>
              {selectedPkg.isEssential && (
                <Badge tone="danger">Essential Protected</Badge>
              )}
              {selectedPkg.isOrphan && <Badge tone="warning">Orphan</Badge>}
            </>
          )
        }
        headerActions={
          selectedPkg && (
            <Button
              size="sm"
              variant="danger-ghost"
              disabled={selectedPkg.isEssential}
              iconLeft={<Trash2 className="h-3.5 w-3.5" />}
              onClick={() =>
                void openOperationPlan("remove", selectedPkg.source, [
                  selectedPkg.name,
                ])
              }
            >
              Remove Package
            </Button>
          )
        }
      >
        {selectedPkg && (
          <>
            <p className="text-[12px] leading-5 text-ink-secondary">
              {selectedPkg.description || "No package description available."}
            </p>
            <KeyValueGrid
              columns={2}
              items={[
                { label: "Version", value: selectedPkg.version, mono: true },
                {
                  label: "Installed Size",
                  value: formatBytes(selectedPkg.installedSizeBytes),
                  mono: true,
                },
                {
                  label: "Architecture",
                  value: selectedPkg.architecture ?? "—",
                  mono: true,
                },
                {
                  label: "Install Date",
                  value: formatEpochDate(selectedPkg.installDateEpoch),
                  mono: true,
                },
                {
                  label: "Licenses",
                  value: selectedPkg.licenses.join(", ") || "—",
                },
                {
                  label: "Groups",
                  value: selectedPkg.groups.join(", ") || "—",
                },
              ]}
            />
            {selectedPkg.dependsOn.length > 0 && (
              <div className="border-t border-border-subtle pt-3">
                <p className="mb-1.5 text-[11px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary">
                  Depends On ({selectedPkg.dependsOn.length})
                </p>
                <div className="flex flex-wrap gap-1">
                  {selectedPkg.dependsOn.slice(0, 30).map((d) => (
                    <Badge key={d} tone="neutral" mono>
                      {d}
                    </Badge>
                  ))}
                </div>
              </div>
            )}
            {selectedPkg.requiredBy.length > 0 && (
              <div className="border-t border-border-subtle pt-3">
                <p className="mb-1.5 text-[11px] font-semibold uppercase tracking-[0.04em] text-status-warning">
                  Required By ({selectedPkg.requiredBy.length})
                </p>
                <div className="flex flex-wrap gap-1">
                  {selectedPkg.requiredBy.slice(0, 30).map((d) => (
                    <Badge key={d} tone="warning" mono>
                      {d}
                    </Badge>
                  ))}
                </div>
              </div>
            )}
          </>
        )}
      </DetailDrawer>

      {/* Safe Package Operation Plan Modal */}
      <ConfirmPlanModal
        open={opPlan !== null}
        onClose={() => setOpPlan(null)}
        onConfirm={() => void confirmOperation()}
        title={
          opPlan
            ? `Confirm Package ${opPlan.kind.replace(/([A-Z])/g, " $1")}`
            : "Confirm Package Operation"
        }
        description={
          opPlan
            ? `Backend: ${formatSourceLabel(opPlan.source)} · ${opPlan.packages.length} target(s)`
            : undefined
        }
        riskLevel={opPlan?.riskLevel}
        isBlocked={opPlan?.isBlocked}
        blockReason={opPlan?.blockReason}
        requiresElevation={opPlan?.requiresElevation}
        warnings={opPlan?.warnings}
        affectedItems={opPlan?.affectedPackages}
        spaceDeltaBytes={opPlan?.estimatedDiskDeltaBytes}
        commands={opPlan ? [opPlan.commandPreview] : []}
        optionalCheckboxes={
          opPlan && opPlan.kind === "remove"
            ? [
                {
                  id: "unused-deps",
                  label: "Also remove unused dependencies",
                  detail:
                    "Only removes dependencies not required by any other installed package.",
                  checked: removeUnusedDeps,
                  onChange: setRemoveUnusedDeps,
                },
              ]
            : []
        }
        confirmLabel={
          opPlan?.requiresElevation ? "Authenticate & Execute" : "Execute Plan"
        }
        confirmVariant={
          opPlan?.kind === "remove" || opPlan?.kind === "removeOrphans"
            ? "danger"
            : "primary"
        }
        busy={opBusy}
      />
    </div>
  );
}

export default PackagesView;
