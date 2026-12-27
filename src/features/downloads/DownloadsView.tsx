import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  CheckCircle2,
  Download,
  FolderCog,
  FolderOpen,
  PackagePlus,
  RefreshCw,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import type {
  DownloadedInstaller,
  InstallerActionKind,
  InstallerActionPlan,
  InstallerKind,
  InstallerScanResult,
} from "@/types";
import { coreApi, normalizeNexusError, softwareApi } from "@/lib/tauri";
import {
  formatBytes,
  formatEpochDate,
  formatInstallerKind,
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
  SearchInput,
  type SortDirection,
  type TableColumn,
  useToast,
  VirtualizedTable,
} from "@/design-system";

type SortKey = "fileName" | "sizeBytes" | "modifiedAtEpoch";

const KIND_FILTERS: Array<{ value: "all" | InstallerKind; label: string }> = [
  { value: "all", label: "All Types" },
  { value: "appimage", label: ".AppImage" },
  { value: "deb", label: ".deb" },
  { value: "rpm", label: ".rpm" },
  { value: "pkgTarZst", label: ".pkg.tar.zst" },
  { value: "flatpakbundle", label: ".flatpak" },
  { value: "flatpakref", label: ".flatpakref" },
];

export function DownloadsView() {
  const { isDesktopRuntime, settings, refreshCounter, navigate } = useApp();
  const { pushToast } = useToast();
  const searchRef = useRef<HTMLInputElement>(null);

  const [scanResult, setScanResult] = useState<InstallerScanResult | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [search, setSearch] = useState("");
  const [kindFilter, setKindFilter] = useState<"all" | InstallerKind>("all");
  const [sortKey, setSortKey] = useState<SortKey>("modifiedAtEpoch");
  const [sortDir, setSortDir] = useState<SortDirection>("desc");

  const [selected, setSelected] = useState<DownloadedInstaller | null>(null);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [pendingPlan, setPendingPlan] = useState<{
    installer: DownloadedInstaller;
    plan: InstallerActionPlan;
  } | null>(null);
  const [busy, setBusy] = useState(false);

  const runScan = useCallback(async () => {
    if (!isDesktopRuntime) return;
    setLoading(true);
    setError(null);
    try {
      const res = await softwareApi.scanDownloadedInstallers(
        settings.security.installerScanDirs,
      );
      setScanResult(res);
    } catch (err) {
      setError(normalizeNexusError(err).message);
    } finally {
      setLoading(false);
    }
  }, [isDesktopRuntime, settings.security.installerScanDirs]);

  useEffect(() => {
    void runScan();
  }, [runScan, refreshCounter]);

  useViewShortcuts({ searchRef, onRefresh: runScan });

  const filtered = useMemo(() => {
    const items = scanResult?.installers ?? [];
    const q = search.trim().toLowerCase();
    const list = items.filter((item) => {
      if (kindFilter !== "all" && item.kind !== kindFilter) return false;
      if (q) {
        const hay = `${item.fileName} ${item.filePath} ${item.detectedAppName ?? ""}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
    const mult = sortDir === "asc" ? 1 : -1;
    return [...list].sort((a, b) => {
      if (sortKey === "sizeBytes") return (a.sizeBytes - b.sizeBytes) * mult;
      if (sortKey === "modifiedAtEpoch") {
        return (a.modifiedAtEpoch - b.modifiedAtEpoch) * mult;
      }
      return a.fileName.localeCompare(b.fileName) * mult;
    });
  }, [scanResult, search, kindFilter, sortKey, sortDir]);

  const initiateAction = useCallback(
    async (installer: DownloadedInstaller, action: InstallerActionKind) => {
      if (action === "openFolder") {
        const parentDir = installer.filePath.replace(/\/[^/]+$/, "") || installer.scanDir;
        try {
          await coreApi.openPathSafely(parentDir);
        } catch (err) {
          pushToast({
            tone: "danger",
            title: "Cannot open folder",
            detail: normalizeNexusError(err).message,
          });
        }
        return;
      }

      setBusy(true);
      try {
        const plan = await softwareApi.planInstallerAction(installer.id, action);
        if (action === "verifyChecksum") {
          const result = await softwareApi.executeInstallerAction(
            installer.id,
            action,
            plan.planHash,
          );
          pushToast({
            tone: result.success ? "success" : "danger",
            title: result.success
              ? "SHA-256 Checksum Verified"
              : "Checksum verification failed",
            detail: result.stdoutSummary || result.stderrSummary,
          });
          await runScan();
          return;
        }
        setPendingPlan({ installer, plan });
      } catch (err) {
        pushToast({
          tone: "danger",
          title: "Cannot plan installer action",
          detail: normalizeNexusError(err).message,
        });
      } finally {
        setBusy(false);
      }
    },
    [pushToast, runScan],
  );

  const confirmAction = async () => {
    if (!pendingPlan) return;
    setBusy(true);
    try {
      const res = await softwareApi.executeInstallerAction(
        pendingPlan.installer.id,
        pendingPlan.plan.action,
        pendingPlan.plan.planHash,
      );
      pushToast({
        tone: res.success ? "success" : "danger",
        title: res.success
          ? `Completed ${pendingPlan.plan.action}`
          : `Failed ${pendingPlan.plan.action}`,
        detail: res.success ? res.stdoutSummary : res.stderrSummary,
      });
      setPendingPlan(null);
      if (pendingPlan.plan.action === "trashFile") {
        setDrawerOpen(false);
      }
      await runScan();
    } catch (err) {
      pushToast({
        tone: "danger",
        title: "Installer action failed",
        detail: normalizeNexusError(err).message,
      });
    } finally {
      setBusy(false);
    }
  };

  const columns: Array<TableColumn<DownloadedInstaller>> = useMemo(
    () => [
      {
        key: "fileName",
        header: "Installer File",
        width: "minmax(240px, 2.2fr)",
        sortable: true,
        render: (item) => (
          <div className="min-w-0">
            <p className="truncate font-medium text-ink-primary">
              {item.fileName}
            </p>
            <p className="truncate text-[11px] text-ink-tertiary font-mono">
              {item.detectedAppName
                ? `${item.detectedAppName}${item.detectedVersion ? ` ${item.detectedVersion}` : ""}`
                : item.scanDir}
            </p>
          </div>
        ),
      },
      {
        key: "kind",
        header: "Format",
        width: "120px",
        render: (item) => (
          <Badge tone="neutral" mono>
            {formatInstallerKind(item.kind)}
          </Badge>
        ),
      },
      {
        key: "status",
        header: "Status",
        width: "130px",
        render: (item) =>
          item.isIntegrated ? (
            <Badge tone="success" dot>
              Integrated
            </Badge>
          ) : item.matchesInstalledAppId ? (
            <Badge tone="info" dot>
              Installed
            </Badge>
          ) : (
            <Badge tone="neutral">Standalone</Badge>
          ),
      },
      {
        key: "sizeBytes",
        header: "Size",
        width: "100px",
        align: "right",
        sortable: true,
        render: (item) => (
          <span className="font-mono text-[12px] text-ink-primary tabular">
            {formatBytes(item.sizeBytes)}
          </span>
        ),
      },
      {
        key: "modifiedAtEpoch",
        header: "Modified",
        width: "110px",
        align: "right",
        sortable: true,
        render: (item) => (
          <span className="font-mono text-[12px] text-ink-secondary tabular">
            {formatEpochDate(item.modifiedAtEpoch)}
          </span>
        ),
      },
      {
        key: "actions",
        header: "",
        width: "160px",
        align: "right",
        render: (item) => (
          <div
            className="flex items-center justify-end gap-1"
            onClick={(e) => e.stopPropagation()}
          >
            <Button
              size="sm"
              variant="secondary"
              onClick={() =>
                void initiateAction(
                  item,
                  item.kind === "appimage"
                    ? "integrateAppImage"
                    : "installPackage",
                )
              }
            >
              {item.kind === "appimage" ? "Integrate" : "Install"}
            </Button>
            <Button
              size="sm"
              variant="danger-ghost"
              title="Move installer to Trash"
              onClick={() => void initiateAction(item, "trashFile")}
            >
              <Trash2 className="h-3.5 w-3.5" />
            </Button>
          </div>
        ),
      },
    ],
    [initiateAction],
  );

  return (
    <div className="space-y-4">
      {error && (
        <ErrorBanner
          title="Installer Scan Error"
          message={error}
          onRetry={runScan}
        />
      )}

      {/* Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-2">
          <SearchInput
            inputRef={searchRef}
            value={search}
            onChange={setSearch}
            placeholder="Filter installers by filename or path…"
            shortcutHint="Ctrl F"
            className="w-[260px]"
          />
          <div className="flex flex-wrap items-center gap-1">
            {KIND_FILTERS.map((f) => (
              <button
                key={f.value}
                type="button"
                onClick={() => setKindFilter(f.value)}
                className={`h-7 rounded-control border px-2 text-[11px] font-medium transition-colors ${
                  kindFilter === f.value
                    ? "border-accent-border bg-accent-muted text-accent-text"
                    : "border-border-subtle bg-surface text-ink-secondary hover:bg-elevated hover:text-ink-primary"
                }`}
              >
                {f.label}
              </button>
            ))}
          </div>
        </div>

        <div className="flex items-center gap-2">
          {scanResult && (
            <span className="text-[12px] text-ink-tertiary tabular">
              {scanResult.totalCount} files ·{" "}
              <span className="font-mono">
                {formatBytes(scanResult.totalSizeBytes)}
              </span>
            </span>
          )}
          <Button
            size="sm"
            variant="ghost"
            iconLeft={<FolderCog className="h-3.5 w-3.5" />}
            onClick={() => navigate("settings", { settingsTab: "software" })}
          >
            Scan Folders
          </Button>
          <Button
            size="sm"
            variant="secondary"
            loading={loading}
            iconLeft={<RefreshCw className="h-3.5 w-3.5" />}
            onClick={() => void runScan()}
          >
            Rescan
          </Button>
        </div>
      </div>

      {/* Scanned Dirs Info Strip */}
      <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-ink-tertiary">
        <span>Scanned folders:</span>
        {(scanResult?.scannedDirs ?? settings.security.installerScanDirs).map(
          (dir) => (
            <code
              key={dir}
              className="rounded-control border border-border-subtle bg-surface px-1.5 py-0.5 font-mono text-ink-secondary"
            >
              {dir}
            </code>
          ),
        )}
      </div>

      {/* Table */}
      <VirtualizedTable
        data={filtered}
        columns={columns}
        rowKey={(i) => i.id}
        rowHeight={46}
        maxHeight="calc(100vh - 255px)"
        sortKey={sortKey}
        sortDir={sortDir}
        onSortChange={(k) => {
          const next = k as SortKey;
          if (sortKey === next) setSortDir((d) => (d === "asc" ? "desc" : "asc"));
          else {
            setSortKey(next);
            setSortDir("desc");
          }
        }}
        selectedKey={selected?.id ?? null}
        onSelectRow={(i) => setSelected(i)}
        onRowActivate={(i) => {
          setSelected(i);
          setDrawerOpen(true);
        }}
        loading={loading}
        ariaLabel="Downloaded Installers"
        emptyState={
          <EmptyState
            icon={<Download className="h-8 w-8" />}
            title="No downloaded installers found"
            description={`Scanned ${(scanResult?.scannedDirs ?? settings.security.installerScanDirs).join(", ")} for .deb, .rpm, .AppImage, .flatpak, .flatpakref, and .pkg.tar.zst files.`}
            action={
              <Button
                size="sm"
                variant="secondary"
                onClick={() => navigate("settings", { settingsTab: "software" })}
              >
                Configure Scan Directories
              </Button>
            }
          />
        }
      />

      {/* Inspector Drawer */}
      <DetailDrawer
        open={drawerOpen && selected !== null}
        onClose={() => setDrawerOpen(false)}
        title={selected?.fileName ?? ""}
        subtitle={selected?.filePath}
        badges={
          selected && (
            <>
              <Badge tone="accent" mono>
                {formatInstallerKind(selected.kind)}
              </Badge>
              <Badge tone="neutral" mono>
                {formatBytes(selected.sizeBytes)}
              </Badge>
              {selected.isExecutable && <Badge tone="warning">Executable</Badge>}
              {selected.isIntegrated && (
                <Badge tone="success" dot>
                  Integrated
                </Badge>
              )}
            </>
          )
        }
        headerActions={
          selected && (
            <>
              <Button
                size="sm"
                variant="primary"
                loading={busy}
                iconLeft={<PackagePlus className="h-3.5 w-3.5" />}
                onClick={() =>
                  void initiateAction(
                    selected,
                    selected.kind === "appimage"
                      ? "integrateAppImage"
                      : "installPackage",
                  )
                }
              >
                {selected.kind === "appimage" ? "Integrate AppImage" : "Native Install"}
              </Button>
              <Button
                size="sm"
                variant="secondary"
                iconLeft={<FolderOpen className="h-3.5 w-3.5" />}
                onClick={() => void initiateAction(selected, "openFolder")}
              >
                Open Folder
              </Button>
              <Button
                size="sm"
                variant="secondary"
                loading={busy}
                iconLeft={<ShieldCheck className="h-3.5 w-3.5" />}
                onClick={() => void initiateAction(selected, "verifyChecksum")}
              >
                SHA-256
              </Button>
              <Button
                size="sm"
                variant="danger-ghost"
                loading={busy}
                iconLeft={<Trash2 className="h-3.5 w-3.5" />}
                onClick={() => void initiateAction(selected, "trashFile")}
              >
                Delete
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
                { label: "Detected App", value: selected.detectedAppName ?? "—" },
                {
                  label: "Detected Version",
                  value: selected.detectedVersion ?? "—",
                  mono: true,
                },
                {
                  label: "File Size",
                  value: formatBytes(selected.sizeBytes),
                  mono: true,
                },
                {
                  label: "Modified",
                  value: formatEpochDate(selected.modifiedAtEpoch),
                  mono: true,
                },
                {
                  label: "Matched Installed App",
                  value: selected.matchesInstalledAppId ?? "None",
                  mono: true,
                },
                {
                  label: "Scan Directory",
                  value: selected.scanDir,
                  mono: true,
                },
              ]}
            />

            <div className="border-t border-border-subtle pt-4 space-y-1.5">
              <p className="text-[11px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary">
                SHA-256 Digest
              </p>
              <div className="rounded-control border border-border-subtle bg-inset p-2.5 font-mono text-[11px] text-ink-secondary break-all">
                {selected.sha256 ?? "Not computed yet — click SHA-256 above to hash."}
              </div>
            </div>

            {selected.securityNotes.length > 0 && (
              <div className="border-t border-border-subtle pt-4 space-y-2">
                <p className="text-[11px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary">
                  Inspection Notes
                </p>
                <ul className="space-y-1.5 text-[12px] text-ink-secondary">
                  {selected.securityNotes.map((note, idx) => (
                    <li key={idx} className="flex items-start gap-2">
                      <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-ink-tertiary" />
                      <span>{note}</span>
                    </li>
                  ))}
                </ul>
              </div>
            )}
          </>
        )}
      </DetailDrawer>

      {/* Safe Confirmation Modal */}
      <ConfirmPlanModal
        open={pendingPlan !== null}
        onClose={() => setPendingPlan(null)}
        onConfirm={() => void confirmAction()}
        title={
          pendingPlan?.plan.action === "trashFile"
            ? `Delete ${pendingPlan.installer.fileName}?`
            : pendingPlan?.plan.action === "integrateAppImage"
              ? `Integrate ${pendingPlan.installer.fileName}?`
              : `Install ${pendingPlan?.installer.fileName ?? "Package"}?`
        }
        description={
          pendingPlan?.plan.destinationPath
            ? `Destination: ${pendingPlan.plan.destinationPath}`
            : pendingPlan?.installer.filePath
        }
        riskLevel={pendingPlan?.plan.riskLevel}
        isBlocked={pendingPlan?.plan.riskLevel === "blocked"}
        requiresElevation={pendingPlan?.plan.requiresElevation}
        warnings={pendingPlan?.plan.warnings}
        commands={pendingPlan ? [pendingPlan.plan.commandPreview] : []}
        confirmLabel={
          pendingPlan?.plan.action === "trashFile"
            ? "Move to Trash"
            : pendingPlan?.plan.requiresElevation
              ? "Authenticate & Run"
              : "Confirm Action"
        }
        confirmVariant={
          pendingPlan?.plan.action === "trashFile" ? "danger" : "primary"
        }
        busy={busy}
      />
    </div>
  );
}

export default DownloadsView;
