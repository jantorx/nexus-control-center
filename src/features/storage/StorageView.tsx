import { useCallback, useEffect, useMemo, useState } from "react";
import {
  CheckSquare,
  HardDrive,
  Lock,
  RefreshCw,
  Sparkles,
  Trash2,
} from "lucide-react";
import type {
  CleanupCandidate,
  CleanupPlan,
  CleanupSafety,
  CleanupScanResult,
  StorageCategoryKind,
  StorageOverview,
} from "@/types";
import { normalizeNexusError, softwareApi } from "@/lib/tauri";
import {
  formatBytes,
  formatEpochDate,
  formatPercent,
  formatSourceLabel,
} from "@/lib/format";
import { useApp } from "@/context/AppContext";
import { useViewShortcuts } from "@/hooks/useViewShortcuts";
import {
  Badge,
  Button,
  ConfirmPlanModal,
  EmptyState,
  ErrorBanner,
  NoticeBanner,
  Panel,
  PanelHeader,
  ProgressBar,
  SectionHeader,
  SegmentedControl,
  useToast,
} from "@/design-system";

type SafetyFilter = "all" | CleanupSafety;

const TIER_DEFINITIONS: Array<{
  id: string;
  label: string;
  note: string;
  kinds: StorageCategoryKind[];
  estimated?: boolean;
}> = [
  {
    id: "installed",
    label: "1. Installed Packages & Apps",
    note: "Native packages, Flatpak apps, Snaps, and AppImages",
    kinds: ["systemPackages", "flatpakApps", "snapPackages", "appImages"],
  },
  {
    id: "userdata",
    label: "2. User App Config & Data",
    note: "~/.config, ~/.local/share, ~/.var/app, and user caches",
    kinds: ["appConfigData", "userCaches"],
  },
  {
    id: "installers",
    label: "3. Downloaded Installers",
    note: "Installer archives and bundles detected in scan folders",
    kinds: ["downloadedInstallers"],
  },
  {
    id: "shared",
    label: "4. Shared Runtimes & Orphans",
    note: "Counted once — shared runtimes are never double-counted per app",
    kinds: ["flatpakRuntimes", "orphanPackages"],
  },
  {
    id: "reclaimable",
    label: "5. Estimated Reclaimable Caches & Logs",
    note: "Estimated space across package caches, journal logs, temp files & trash",
    kinds: ["packageCaches", "systemLogs", "trash", "tempFiles"],
    estimated: true,
  },
];

function safetyTone(
  safety: CleanupSafety,
): "success" | "info" | "warning" | "danger" {
  if (safety === "safe") return "success";
  if (safety === "review") return "info";
  if (safety === "caution") return "warning";
  return "danger";
}

export function StorageView() {
  const { isDesktopRuntime, refreshCounter } = useApp();
  const { pushToast } = useToast();

  const [overview, setOverview] = useState<StorageOverview | null>(null);
  const [cleanupScan, setCleanupScan] = useState<CleanupScanResult | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [safetyFilter, setSafetyFilter] = useState<SafetyFilter>("all");
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [cleanupPlan, setCleanupPlan] = useState<CleanupPlan | null>(null);
  const [busy, setBusy] = useState(false);

  const loadStorage = useCallback(
    async (forceRefresh = false) => {
      if (!isDesktopRuntime) return;
      setLoading(true);
      setError(null);
      try {
        const [ov, scan] = await Promise.all([
          softwareApi.getStorageOverview(forceRefresh),
          softwareApi.scanCleanupCandidates(),
        ]);
        setOverview(ov);
        setCleanupScan(scan);
        setSelectedIds(new Set());
      } catch (err) {
        setError(normalizeNexusError(err).message);
      } finally {
        setLoading(false);
      }
    },
    [isDesktopRuntime],
  );

  useEffect(() => {
    void loadStorage(refreshCounter > 0);
  }, [loadStorage, refreshCounter]);

  useViewShortcuts({ onRefresh: () => void loadStorage(true) });

  const tierTotals = useMemo(() => {
    const cats = overview?.categories ?? [];
    return TIER_DEFINITIONS.map((tier) => {
      const matched = cats.filter((c) => tier.kinds.includes(c.kind));
      const totalBytes = matched.reduce((s, c) => s + c.totalBytes, 0);
      const reclaimableBytes = matched.reduce((s, c) => s + c.reclaimableBytes, 0);
      const itemCount = matched.reduce((s, c) => s + c.itemCount, 0);
      return { ...tier, totalBytes, reclaimableBytes, itemCount, matched };
    });
  }, [overview]);

  const filteredCandidates = useMemo(() => {
    const list = cleanupScan?.candidates ?? [];
    if (safetyFilter === "all") return list;
    return list.filter((c) => c.safety === safetyFilter);
  }, [cleanupScan, safetyFilter]);

  const selectedCandidates = useMemo(() => {
    const list = cleanupScan?.candidates ?? [];
    return list.filter((c) => selectedIds.has(c.id));
  }, [cleanupScan, selectedIds]);

  const selectedTotalBytes = useMemo(
    () => selectedCandidates.reduce((sum, c) => sum + c.sizeBytes, 0),
    [selectedCandidates],
  );

  const toggleCandidate = (candidate: CleanupCandidate) => {
    if (candidate.safety === "protected") return;
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(candidate.id)) next.delete(candidate.id);
      else next.add(candidate.id);
      return next;
    });
  };

  const selectSafeOnly = () => {
    const safeIds = (cleanupScan?.candidates ?? [])
      .filter((c) => c.safety === "safe" && c.sizeBytes > 0)
      .map((c) => c.id);
    setSelectedIds(new Set(safeIds));
  };

  const handleReviewPlan = async () => {
    if (selectedIds.size === 0) return;
    setBusy(true);
    try {
      const plan = await softwareApi.planCleanup(Array.from(selectedIds));
      setCleanupPlan(plan);
    } catch (err) {
      pushToast({
        tone: "danger",
        title: "Failed to build cleanup plan",
        detail: normalizeNexusError(err).message,
      });
    } finally {
      setBusy(false);
    }
  };

  const handleConfirmCleanup = async () => {
    if (!cleanupPlan) return;
    setBusy(true);
    try {
      const res = await softwareApi.executeCleanup(
        cleanupPlan.planHash,
        cleanupPlan.candidateIds,
      );
      pushToast({
        tone: res.success && res.failedItems.length === 0 ? "success" : "warning",
        title: res.success
          ? `Cleaned ${res.itemsCleaned} item(s)`
          : "Cleanup completed with issues",
        detail: `Reclaimed ${formatBytes(res.reclaimedBytes)}${
          res.failedItems.length > 0
            ? ` · ${res.failedItems.length} failed`
            : ""
        }`,
      });
      setCleanupPlan(null);
      await loadStorage(true);
    } catch (err) {
      pushToast({
        tone: "danger",
        title: "Cleanup execution failed",
        detail: normalizeNexusError(err).message,
      });
    } finally {
      setBusy(false);
    }
  };

  if (!isDesktopRuntime && !overview) {
    return (
      <EmptyState
        icon={<HardDrive className="h-8 w-8" />}
        title="Storage Accounting Requires Desktop Runtime"
        description="NEXUS inspects real Linux filesystems, package databases, Flatpak runtimes, journal logs, and cache directories without double-counting."
      />
    );
  }

  return (
    <div className="space-y-5">
      {error && (
        <ErrorBanner
          title="Storage Inspection Error"
          message={error}
          onRetry={() => void loadStorage(true)}
        />
      )}

      {/* Header Action Strip */}
      <SectionHeader
        title="Mounted Partitions"
        description="Live filesystem capacity and mount utilization"
        actions={
          <Button
            size="sm"
            variant="secondary"
            loading={loading}
            iconLeft={<RefreshCw className="h-3.5 w-3.5" />}
            onClick={() => void loadStorage(true)}
          >
            Rescan Storage
          </Button>
        }
      />

      {overview && overview.mounts.length > 0 ? (
        <div className="grid grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-3">
          {overview.mounts.map((mount) => (
            <Panel key={mount.mountPoint} className="p-3.5 space-y-2.5">
              <div className="flex items-start justify-between gap-2">
                <div className="min-w-0">
                  <p className="truncate font-mono text-[13px] font-semibold text-ink-primary">
                    {mount.mountPoint}
                  </p>
                  <p className="truncate font-mono text-[11px] text-ink-tertiary">
                    {mount.device}
                  </p>
                </div>
                <div className="flex items-center gap-1 shrink-0">
                  <Badge tone="neutral" mono>
                    {mount.filesystem}
                  </Badge>
                  {mount.isReadOnly && <Badge tone="warning">RO</Badge>}
                </div>
              </div>
              <ProgressBar
                percent={mount.usagePercent}
                height="md"
                tone={
                  mount.usagePercent >= 90
                    ? "danger"
                    : mount.usagePercent >= 80
                      ? "warning"
                      : "accent"
                }
              />
              <div className="flex items-center justify-between text-[11px] text-ink-secondary tabular">
                <span className="font-mono">
                  {formatBytes(mount.usedBytes)} used ({formatPercent(mount.usagePercent, 1)})
                </span>
                <span className="font-mono text-ink-tertiary">
                  {formatBytes(mount.availableBytes)} free / {formatBytes(mount.totalBytes)}
                </span>
              </div>
            </Panel>
          ))}
        </div>
      ) : (
        <NoticeBanner message="No mounted storage partitions reported yet." />
      )}

      {/* Honest 5-Tier Package & System Storage Breakdown */}
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-12">
        <Panel className="xl:col-span-7 space-y-3">
          <PanelHeader
            title="Honest 5-Tier Storage Breakdown"
            subtitle="Separates installed binaries, user data, installers, shared runtimes, and reclaimable space without double-counting"
            actions={
              overview && (
                <span className="font-mono text-[12px] font-medium text-ink-primary tabular">
                  {formatBytes(overview.totalAccountedBytes)} accounted
                </span>
              )
            }
          />

          <div className="divide-y divide-border-subtle">
            {tierTotals.map((tier) => {
              const totalAccounted = overview?.totalAccountedBytes || 1;
              const pct = Math.min(100, (tier.totalBytes / totalAccounted) * 100);
              return (
                <div key={tier.id} className="py-2.5 first:pt-0 last:pb-0 space-y-1.5">
                  <div className="flex items-center justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="text-[13px] font-medium text-ink-primary">
                          {tier.label}
                        </span>
                        {tier.estimated && (
                          <Badge tone="info">Estimated</Badge>
                        )}
                      </div>
                      <p className="text-[11px] text-ink-tertiary">
                        {tier.note}
                      </p>
                    </div>
                    <div className="text-right shrink-0">
                      <p className="font-mono text-[13px] font-medium text-ink-primary tabular">
                        {formatBytes(tier.totalBytes)}
                      </p>
                      {tier.reclaimableBytes > 0 && (
                        <p className="font-mono text-[11px] text-status-success tabular">
                          {formatBytes(tier.reclaimableBytes)} reclaimable
                        </p>
                      )}
                    </div>
                  </div>
                  <ProgressBar
                    percent={pct}
                    tone={tier.estimated ? "success" : "accent"}
                  />
                </div>
              );
            })}
          </div>
        </Panel>

        {/* Top Storage Consumers */}
        <Panel className="xl:col-span-5 space-y-3">
          <PanelHeader
            title="Largest Application Footprints"
            subtitle="Binaries + user data + cache (shared runtimes shown separately)"
          />
          {overview && overview.topConsumers.length > 0 ? (
            <div className="divide-y divide-border-subtle">
              {overview.topConsumers.slice(0, 8).map((app) => (
                <div
                  key={app.canonicalId}
                  className="flex items-center justify-between gap-3 py-2 first:pt-0 last:pb-0"
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5">
                      <span className="truncate font-medium text-ink-primary">
                        {app.name}
                      </span>
                      <Badge tone="neutral">
                        {formatSourceLabel(app.primarySource)}
                      </Badge>
                    </div>
                    <p className="font-mono text-[11px] text-ink-tertiary tabular">
                      Bin {formatBytes(app.binarySizeBytes)} · Data{" "}
                      {formatBytes(app.dataSizeBytes)} · Cache{" "}
                      {formatBytes(app.cacheSizeBytes)}
                    </p>
                  </div>
                  <span className="font-mono text-[12px] font-medium text-ink-primary tabular shrink-0">
                    {formatBytes(app.totalBytes)}
                  </span>
                </div>
              ))}
            </div>
          ) : (
            <p className="text-[12px] text-ink-tertiary">
              No per-application footprint records available yet.
            </p>
          )}
        </Panel>
      </div>

      {/* Interactive Package Caches & Cleanup Scanner */}
      <Panel padded={false} className="overflow-hidden">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border-subtle px-4 py-3">
          <div>
            <h2 className="text-[14px] font-semibold text-ink-primary">
              Package Caches & Safe Cleanup Scanner
            </h2>
            <p className="text-[12px] text-ink-secondary">
              Select targets explicitly — NEXUS previews every command before deleting anything.
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <SegmentedControl
              ariaLabel="Filter cleanup candidates by safety"
              size="sm"
              value={safetyFilter}
              onChange={setSafetyFilter}
              options={[
                { value: "all", label: "All" },
                { value: "safe", label: "Safe" },
                { value: "review", label: "Review" },
                { value: "caution", label: "Caution" },
              ]}
            />
            <Button
              size="sm"
              variant="secondary"
              iconLeft={<CheckSquare className="h-3.5 w-3.5" />}
              onClick={selectSafeOnly}
              disabled={!cleanupScan || cleanupScan.candidates.length === 0}
            >
              Select Safe Only
            </Button>
          </div>
        </div>

        {filteredCandidates.length === 0 ? (
          <div className="p-8 text-center text-[12px] text-ink-tertiary">
            No cleanup candidates found for this safety tier.
          </div>
        ) : (
          <div className="divide-y divide-border-subtle">
            {filteredCandidates.map((cand) => {
              const checked = selectedIds.has(cand.id);
              const isProtected = cand.safety === "protected";
              return (
                <label
                  key={cand.id}
                  className={`flex items-center justify-between gap-4 px-4 py-2.5 transition-colors ${
                    isProtected
                      ? "opacity-60 cursor-not-allowed"
                      : "cursor-pointer hover:bg-elevated"
                  }`}
                >
                  <div className="flex min-w-0 items-start gap-3">
                    <input
                      type="checkbox"
                      checked={checked}
                      disabled={isProtected}
                      onChange={() => toggleCandidate(cand)}
                      className="mt-1 h-3.5 w-3.5 rounded border-border-strong bg-inset accent-[var(--accent-solid)]"
                    />
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="font-medium text-ink-primary">
                          {cand.title}
                        </span>
                        <Badge tone={safetyTone(cand.safety)}>
                          {cand.safety}
                        </Badge>
                        {cand.requiresElevation && (
                          <Badge tone="warning">
                            <Lock className="h-2.5 w-2.5" />
                            Polkit
                          </Badge>
                        )}
                      </div>
                      <p className="text-[12px] text-ink-secondary">
                        {cand.description}
                      </p>
                      <p className="truncate font-mono text-[11px] text-ink-tertiary">
                        {cand.pathOrTarget}
                        {cand.lastModifiedEpoch
                          ? ` · Updated ${formatEpochDate(cand.lastModifiedEpoch)}`
                          : ""}
                      </p>
                    </div>
                  </div>
                  <div className="text-right shrink-0">
                    <span className="font-mono text-[13px] font-medium text-ink-primary tabular">
                      {formatBytes(cand.sizeBytes)}
                    </span>
                    {cand.itemCount !== null && (
                      <p className="font-mono text-[11px] text-ink-tertiary tabular">
                        {cand.itemCount} items
                      </p>
                    )}
                  </div>
                </label>
              );
            })}
          </div>
        )}

        {/* Action Footer */}
        <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border-default bg-elevated/60 px-4 py-3">
          <div className="flex items-center gap-2 text-[12px] text-ink-secondary tabular">
            <Sparkles className="h-3.5 w-3.5 text-accent-text" />
            <span>
              <strong className="text-ink-primary">{selectedIds.size}</strong>{" "}
              item(s) selected · Estimated recovery:{" "}
              <strong className="font-mono text-status-success">
                +{formatBytes(selectedTotalBytes)}
              </strong>
            </span>
          </div>
          <div className="flex items-center gap-2">
            {selectedIds.size > 0 && (
              <Button
                size="sm"
                variant="ghost"
                onClick={() => setSelectedIds(new Set())}
              >
                Clear Selection
              </Button>
            )}
            <Button
              size="sm"
              variant="danger"
              disabled={selectedIds.size === 0}
              loading={busy}
              iconLeft={<Trash2 className="h-3.5 w-3.5" />}
              onClick={() => void handleReviewPlan()}
            >
              Review Cleanup Plan
            </Button>
          </div>
        </div>
      </Panel>

      {/* Safe Cleanup Confirmation Modal */}
      <ConfirmPlanModal
        open={cleanupPlan !== null}
        onClose={() => setCleanupPlan(null)}
        onConfirm={() => void handleConfirmCleanup()}
        title="Confirm Storage Cleanup Plan?"
        description={`Removes ${cleanupPlan?.candidateIds.length ?? 0} selected cleanup target(s).`}
        riskLevel={cleanupPlan?.requiresElevation ? "caution" : "safe"}
        requiresElevation={cleanupPlan?.requiresElevation}
        warnings={cleanupPlan?.warnings}
        spaceDeltaBytes={cleanupPlan?.totalReclaimBytes}
        spaceDeltaLabel="Estimated Space Reclaimed"
        commands={cleanupPlan?.commandsPreview ?? []}
        confirmLabel={
          cleanupPlan?.requiresElevation
            ? "Authenticate & Clean"
            : "Run Cleanup"
        }
        confirmVariant="danger"
        busy={busy}
      />
    </div>
  );
}

export default StorageView;
