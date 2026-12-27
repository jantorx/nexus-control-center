import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Activity,
  BatteryCharging,
  Cpu,
  HardDrive,
  Monitor,
  Network,
  Server,
  Thermometer,
} from "lucide-react";
import type { MetricsHistoryPoint } from "@/types";
import { coreApi, normalizeNexusError, systemApi } from "@/lib/tauri";
import {
  formatBytes,
  formatFrequency,
  formatPercent,
  formatRate,
  formatTemperature,
  formatUptime,
} from "@/lib/format";
import { useApp } from "@/context/AppContext";
import { useViewShortcuts } from "@/hooks/useViewShortcuts";
import {
  Badge,
  EmptyState,
  ErrorBanner,
  KeyValueGrid,
  MetricChart,
  MetricTile,
  NoticeBanner,
  Panel,
  PanelHeader,
  ProgressBar,
  Sparkline,
  StackedBar,
  Switch,
} from "@/design-system";

export function OverviewView() {
  const {
    isDesktopRuntime,
    hostInfo,
    latestMetrics,
    metricsRing,
    settings,
    updateSettings,
    refreshCounter,
  } = useApp();

  const [historyPoints, setHistoryPoints] = useState<MetricsHistoryPoint[]>([]);
  const [localMetrics, setLocalMetrics] = useState(latestMetrics);
  const [error, setError] = useState<string | null>(null);

  const snapshot = latestMetrics ?? localMetrics;
  const tempUnit = settings.monitor.temperatureUnit;

  const fetchOverviewData = useCallback(async () => {
    if (!isDesktopRuntime) return;
    setError(null);
    const now = Date.now();
    try {
      const [snap, hist] = await Promise.all([
        systemApi.getSystemMetrics(),
        coreApi
          .getMetricsHistory({
            fromMs: now - 15 * 60_000,
            toMs: now,
            maxPoints: 90,
          })
          .catch(() => [] as MetricsHistoryPoint[]),
      ]);
      setLocalMetrics(snap);
      if (hist.length > 0) setHistoryPoints(hist);
    } catch (err) {
      setError(normalizeNexusError(err).message);
    }
  }, [isDesktopRuntime]);

  useEffect(() => {
    void fetchOverviewData();
  }, [fetchOverviewData, refreshCounter]);

  useViewShortcuts({ onRefresh: fetchOverviewData });

  // Combine history points with live ring samples for smooth continuity
  const seriesData = useMemo(() => {
    if (metricsRing.length >= 2) {
      return {
        cpu: metricsRing.map((m) => m.cpu.totalUsagePercent),
        memPct: metricsRing.map((m) => m.memory.usagePercent),
        diskRead: metricsRing.map((m) =>
          m.disks.reduce((sum, d) => sum + d.readBytesPerSec, 0),
        ),
        diskWrite: metricsRing.map((m) =>
          m.disks.reduce((sum, d) => sum + d.writeBytesPerSec, 0),
        ),
        netRx: metricsRing.map((m) =>
          m.networks.reduce((sum, n) => sum + n.rxBytesPerSec, 0),
        ),
        netTx: metricsRing.map((m) =>
          m.networks.reduce((sum, n) => sum + n.txBytesPerSec, 0),
        ),
      };
    }

    return {
      cpu: historyPoints.map((p) => p.cpuPercent),
      memPct: historyPoints.map((p) =>
        p.memTotalBytes > 0 ? (p.memUsedBytes / p.memTotalBytes) * 100 : 0,
      ),
      diskRead: historyPoints.map((p) => p.diskReadBps),
      diskWrite: historyPoints.map((p) => p.diskWriteBps),
      netRx: historyPoints.map((p) => p.netRxBps),
      netTx: historyPoints.map((p) => p.netTxBps),
    };
  }, [metricsRing, historyPoints]);

  if (!isDesktopRuntime && !snapshot) {
    return (
      <EmptyState
        icon={<Activity className="h-8 w-8" />}
        title="Live System Telemetry Requires Desktop Runtime"
        description="NEXUS reads real Linux /proc, /sys, hwmon, and DRM metrics directly through its Rust backend. Launch NEXUS via Tauri to view live CPU, memory, GPU, disk, and network charts."
      />
    );
  }

  const totalDiskRead = snapshot
    ? snapshot.disks.reduce((s, d) => s + d.readBytesPerSec, 0)
    : 0;
  const totalDiskWrite = snapshot
    ? snapshot.disks.reduce((s, d) => s + d.writeBytesPerSec, 0)
    : 0;
  const totalNetRx = snapshot
    ? snapshot.networks.reduce((s, n) => s + n.rxBytesPerSec, 0)
    : 0;
  const totalNetTx = snapshot
    ? snapshot.networks.reduce((s, n) => s + n.txBytesPerSec, 0)
    : 0;

  return (
    <div className="space-y-4">
      {error && (
        <ErrorBanner
          title="Telemetry Error"
          message={error}
          onRetry={fetchOverviewData}
        />
      )}

      {/* System Identity Strip */}
      <Panel className="py-3 px-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-x-5 gap-y-1.5 min-w-0">
            <div className="flex items-center gap-2">
              <Server className="h-4 w-4 text-accent-text shrink-0" />
              <span className="font-semibold text-ink-primary">
                {hostInfo?.hostname ?? "Linux Host"}
              </span>
              {hostInfo && (
                <Badge tone="neutral">
                  {hostInfo.distroName}
                  {hostInfo.distroVersion ? ` ${hostInfo.distroVersion}` : ""}
                </Badge>
              )}
            </div>
            {hostInfo && (
              <>
                <span className="text-[12px] text-ink-secondary font-mono tabular">
                  Kernel {hostInfo.kernelVersion} ({hostInfo.architecture})
                </span>
                <span className="text-[12px] text-ink-secondary">
                  {hostInfo.desktopEnvironment || "Desktop"} ·{" "}
                  <span className="uppercase font-mono text-[11px]">
                    {hostInfo.sessionType}
                  </span>
                </span>
                <span className="text-[12px] text-ink-secondary tabular">
                  Uptime:{" "}
                  <span className="font-mono text-ink-primary">
                    {formatUptime(snapshot?.uptimeSecs ?? hostInfo.uptimeSecs)}
                  </span>
                </span>
              </>
            )}
            {snapshot && (
              <span className="text-[12px] text-ink-secondary tabular">
                Load:{" "}
                <span className="font-mono text-ink-primary">
                  {snapshot.loadAverage.map((v) => v.toFixed(2)).join(" / ")}
                </span>
              </span>
            )}
          </div>

          {hostInfo && hostInfo.packageManagersDetected.length > 0 && (
            <div className="flex flex-wrap items-center gap-1.5">
              {hostInfo.packageManagersDetected.map((pm) => (
                <Badge key={pm} tone="info" mono>
                  {pm}
                </Badge>
              ))}
            </div>
          )}
        </div>
      </Panel>

      {/* Top KPI Telemetry Strip */}
      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <MetricTile
          label="CPU Usage"
          value={snapshot ? formatPercent(snapshot.cpu.totalUsagePercent) : "—"}
          sublabel={
            snapshot
              ? `${formatFrequency(snapshot.cpu.frequencyMhz)} · ${formatTemperature(snapshot.cpu.temperatureC, tempUnit)}`
              : "Sampling…"
          }
          rightSlot={
            <Sparkline
              data={seriesData.cpu}
              max={100}
              ariaLabel="CPU usage trend"
            />
          }
          footer={
            <div className="flex items-center justify-between text-[11px] text-ink-tertiary tabular">
              <span>
                {hostInfo
                  ? `${hostInfo.cpuCoresPhysical}C / ${hostInfo.cpuCoresLogical}T`
                  : "—"}
              </span>
              <span>
                {snapshot
                  ? `${snapshot.processCount} procs · ${snapshot.threadCount} threads`
                  : "—"}
              </span>
            </div>
          }
        />

        <MetricTile
          label="Memory"
          value={snapshot ? formatBytes(snapshot.memory.usedBytes) : "—"}
          sublabel={
            snapshot
              ? `of ${formatBytes(snapshot.memory.totalBytes)} (${formatPercent(snapshot.memory.usagePercent)})`
              : "Sampling…"
          }
          rightSlot={
            <Sparkline
              data={seriesData.memPct}
              max={100}
              strokeColor="var(--chart-secondary)"
              fillColor="transparent"
              ariaLabel="Memory usage trend"
            />
          }
          footer={
            <div className="flex items-center justify-between text-[11px] text-ink-tertiary tabular">
              <span>
                Avail:{" "}
                {snapshot ? formatBytes(snapshot.memory.availableBytes) : "—"}
              </span>
              <span>
                Swap:{" "}
                {snapshot && snapshot.memory.swapTotalBytes > 0
                  ? `${formatBytes(snapshot.memory.swapUsedBytes)} / ${formatBytes(snapshot.memory.swapTotalBytes)}`
                  : "Disabled"}
              </span>
            </div>
          }
        />

        <MetricTile
          label="Disk I/O"
          value={snapshot ? formatRate(totalDiskRead + totalDiskWrite) : "—"}
          sublabel={
            snapshot
              ? `R ${formatRate(totalDiskRead)} · W ${formatRate(totalDiskWrite)}`
              : "Sampling…"
          }
          rightSlot={
            <Sparkline
              data={seriesData.diskRead.map(
                (r, idx) => r + (seriesData.diskWrite[idx] ?? 0),
              )}
              ariaLabel="Disk I/O trend"
            />
          }
          footer={
            <div className="flex items-center justify-between text-[11px] text-ink-tertiary tabular">
              <span>{snapshot ? `${snapshot.disks.length} block devices` : "—"}</span>
              <span>{snapshot ? `${snapshot.mounts.length} mounts` : "—"}</span>
            </div>
          }
        />

        <MetricTile
          label="Network"
          value={snapshot ? formatRate(totalNetRx + totalNetTx) : "—"}
          sublabel={
            snapshot
              ? `↓ ${formatRate(totalNetRx)} · ↑ ${formatRate(totalNetTx)}`
              : "Sampling…"
          }
          rightSlot={
            <Sparkline
              data={seriesData.netRx.map(
                (rx, idx) => rx + (seriesData.netTx[idx] ?? 0),
              )}
              strokeColor="var(--chart-series-3)"
              fillColor="transparent"
              ariaLabel="Network throughput trend"
            />
          }
          footer={
            <div className="flex items-center justify-between text-[11px] text-ink-tertiary tabular">
              <span>
                {snapshot ? `${snapshot.networks.length} interfaces` : "—"}
              </span>
              <span>
                {snapshot?.battery?.present
                  ? `Battery ${Math.round(snapshot.battery.percentage)}%`
                  : "AC Power"}
              </span>
            </div>
          }
        />
      </div>

      {/* Primary Charts Row: CPU & Memory */}
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-12">
        {/* CPU Panel */}
        <Panel className="xl:col-span-7 space-y-4">
          <PanelHeader
            title="Processor"
            subtitle={hostInfo?.cpuModel || "CPU Telemetry"}
            actions={
              <Switch
                checked={settings.monitor.showPerCoreCpu}
                onChange={(checked) =>
                  void updateSettings({
                    ...settings,
                    monitor: { ...settings.monitor, showPerCoreCpu: checked },
                  })
                }
                label="Per-core"
              />
            }
          />

          <MetricChart
            series={[
              {
                id: "cpu-total",
                label: "Total CPU",
                data: seriesData.cpu,
              },
            ]}
            fixedMax={100}
            formatValue={(v) => formatPercent(v)}
            ariaLabel="CPU Utilization History"
          />

          {snapshot && (
            <div className="grid grid-cols-4 gap-2 border-t border-border-subtle pt-3 text-[12px] tabular">
              <div>
                <span className="text-ink-tertiary">User</span>
                <p className="font-mono font-medium text-ink-primary">
                  {formatPercent(snapshot.cpu.userPercent)}
                </p>
              </div>
              <div>
                <span className="text-ink-tertiary">System</span>
                <p className="font-mono font-medium text-ink-primary">
                  {formatPercent(snapshot.cpu.systemPercent)}
                </p>
              </div>
              <div>
                <span className="text-ink-tertiary">I/O Wait</span>
                <p className="font-mono font-medium text-ink-primary">
                  {formatPercent(snapshot.cpu.iowaitPercent)}
                </p>
              </div>
              <div>
                <span className="text-ink-tertiary">Idle</span>
                <p className="font-mono font-medium text-ink-primary">
                  {formatPercent(snapshot.cpu.idlePercent)}
                </p>
              </div>
            </div>
          )}

          {settings.monitor.showPerCoreCpu &&
            snapshot &&
            snapshot.cpu.perCoreUsage.length > 0 && (
              <div className="border-t border-border-subtle pt-3">
                <p className="mb-2 text-[11px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary">
                  Logical Cores ({snapshot.cpu.perCoreUsage.length})
                </p>
                <div className="grid grid-cols-2 gap-x-4 gap-y-2 sm:grid-cols-4">
                  {snapshot.cpu.perCoreUsage.map((usage, idx) => (
                    <div key={idx} className="space-y-1">
                      <div className="flex items-center justify-between text-[11px] tabular">
                        <span className="font-mono text-ink-tertiary">
                          C{idx}
                        </span>
                        <span className="font-mono text-ink-primary">
                          {formatPercent(usage, 0)}
                        </span>
                      </div>
                      <ProgressBar
                        percent={usage}
                        tone={
                          usage >= 90
                            ? "danger"
                            : usage >= 75
                              ? "warning"
                              : "accent"
                        }
                      />
                    </div>
                  ))}
                </div>
              </div>
            )}
        </Panel>

        {/* Memory & Swap Panel */}
        <Panel className="xl:col-span-5 flex flex-col justify-between space-y-4">
          <div className="space-y-4">
            <PanelHeader
              title="Memory & Swap"
              subtitle={
                snapshot
                  ? `${formatBytes(snapshot.memory.totalBytes)} installed RAM`
                  : "RAM & Swap distribution"
              }
            />

            {snapshot ? (
              <>
                <div className="space-y-2">
                  <div className="flex items-center justify-between text-[12px]">
                    <span className="font-medium text-ink-primary">
                      Physical Memory
                    </span>
                    <span className="font-mono text-ink-secondary tabular">
                      {formatBytes(snapshot.memory.usedBytes)} /{" "}
                      {formatBytes(snapshot.memory.totalBytes)} (
                      {formatPercent(snapshot.memory.usagePercent)})
                    </span>
                  </div>
                  <StackedBar
                    total={snapshot.memory.totalBytes}
                    segments={[
                      {
                        id: "used",
                        label: `Active Used: ${formatBytes(snapshot.memory.usedBytes)}`,
                        value: snapshot.memory.usedBytes,
                        color: "var(--chart-primary)",
                      },
                      {
                        id: "cached",
                        label: `Page Cache: ${formatBytes(snapshot.memory.cachedBytes)}`,
                        value: snapshot.memory.cachedBytes,
                        color: "var(--chart-secondary)",
                      },
                      {
                        id: "buffers",
                        label: `Buffers: ${formatBytes(snapshot.memory.buffersBytes)}`,
                        value: snapshot.memory.buffersBytes,
                        color: "var(--chart-series-3)",
                      },
                    ]}
                  />
                  <div className="flex flex-wrap gap-3 text-[11px] text-ink-secondary">
                    <span className="inline-flex items-center gap-1.5">
                      <span
                        className="h-2 w-2 rounded-[2px]"
                        style={{ backgroundColor: "var(--chart-primary)" }}
                      />
                      Used
                    </span>
                    <span className="inline-flex items-center gap-1.5">
                      <span
                        className="h-2 w-2 rounded-[2px]"
                        style={{ backgroundColor: "var(--chart-secondary)" }}
                      />
                      Cached
                    </span>
                    <span className="inline-flex items-center gap-1.5">
                      <span
                        className="h-2 w-2 rounded-[2px]"
                        style={{ backgroundColor: "var(--chart-series-3)" }}
                      />
                      Buffers
                    </span>
                  </div>
                </div>

                <KeyValueGrid
                  columns={2}
                  items={[
                    {
                      label: "Available",
                      value: formatBytes(snapshot.memory.availableBytes),
                      mono: true,
                    },
                    {
                      label: "Free",
                      value: formatBytes(snapshot.memory.freeBytes),
                      mono: true,
                    },
                    {
                      label: "Page Cache",
                      value: formatBytes(snapshot.memory.cachedBytes),
                      mono: true,
                    },
                    {
                      label: "Shared",
                      value: formatBytes(snapshot.memory.sharedBytes),
                      mono: true,
                    },
                  ]}
                />

                <div className="border-t border-border-subtle pt-3 space-y-1.5">
                  <div className="flex items-center justify-between text-[12px]">
                    <span className="font-medium text-ink-primary">Swap</span>
                    <span className="font-mono text-ink-secondary tabular">
                      {snapshot.memory.swapTotalBytes > 0
                        ? `${formatBytes(snapshot.memory.swapUsedBytes)} / ${formatBytes(snapshot.memory.swapTotalBytes)}`
                        : "Not configured"}
                    </span>
                  </div>
                  {snapshot.memory.swapTotalBytes > 0 && (
                    <ProgressBar
                      percent={
                        (snapshot.memory.swapUsedBytes /
                          snapshot.memory.swapTotalBytes) *
                        100
                      }
                      tone="warning"
                    />
                  )}
                </div>
              </>
            ) : (
              <p className="text-[12px] text-ink-tertiary">
                Waiting for memory snapshot…
              </p>
            )}
          </div>

          {/* Hardware Spec Footer */}
          {hostInfo && (
            <div className="border-t border-border-subtle pt-3 flex items-center justify-between text-[11px] text-ink-tertiary">
              <span className="inline-flex items-center gap-1.5">
                <Cpu className="h-3.5 w-3.5" />
                Init: {hostInfo.initSystem}
              </span>
              <span className="font-mono tabular">
                {hostInfo.architecture}
              </span>
            </div>
          )}
        </Panel>
      </div>

      {/* Disk I/O, Network Throughput & GPU Row */}
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
        {/* Disk I/O & Mounts */}
        <Panel className="space-y-4">
          <PanelHeader
            title="Storage & Disk I/O"
            subtitle="Live block throughput and mounted filesystems"
            actions={<HardDrive className="h-4 w-4 text-ink-tertiary" />}
          />

          <MetricChart
            series={[
              { id: "disk-read", label: "Read", data: seriesData.diskRead },
              {
                id: "disk-write",
                label: "Write",
                data: seriesData.diskWrite,
                dashed: true,
              },
            ]}
            height={120}
            formatValue={(v) => formatRate(v)}
            ariaLabel="Disk I/O throughput"
          />

          {snapshot && snapshot.mounts.length > 0 ? (
            <div className="divide-y divide-border-subtle border-t border-border-subtle pt-1">
              {snapshot.mounts.slice(0, 6).map((m) => (
                <div key={m.mountPoint} className="py-2 space-y-1">
                  <div className="flex items-center justify-between gap-2 text-[12px]">
                    <div className="flex items-center gap-2 min-w-0">
                      <span className="font-mono font-medium text-ink-primary truncate">
                        {m.mountPoint}
                      </span>
                      <Badge tone="neutral" mono>
                        {m.filesystem}
                      </Badge>
                    </div>
                    <span className="font-mono text-[11px] text-ink-secondary tabular shrink-0">
                      {formatBytes(m.usedBytes)} / {formatBytes(m.totalBytes)} (
                      {formatPercent(m.usagePercent, 0)})
                    </span>
                  </div>
                  <ProgressBar
                    percent={m.usagePercent}
                    tone={
                      m.usagePercent >= 90
                        ? "danger"
                        : m.usagePercent >= 80
                          ? "warning"
                          : "accent"
                    }
                  />
                </div>
              ))}
            </div>
          ) : (
            <p className="text-[12px] text-ink-tertiary">
              No mounted partitions reported.
            </p>
          )}
        </Panel>

        {/* Network & GPU */}
        <div className="space-y-4">
          <Panel className="space-y-3">
            <PanelHeader
              title="Network Throughput"
              subtitle="Aggregate live receive & transmit bandwidth"
              actions={<Network className="h-4 w-4 text-ink-tertiary" />}
            />
            <MetricChart
              series={[
                {
                  id: "net-rx",
                  label: "Download (RX)",
                  data: seriesData.netRx,
                },
                {
                  id: "net-tx",
                  label: "Upload (TX)",
                  data: seriesData.netTx,
                  dashed: true,
                },
              ]}
              height={120}
              formatValue={(v) => formatRate(v)}
              ariaLabel="Network throughput"
            />
          </Panel>

          {/* GPU Telemetry Panel */}
          <Panel className="space-y-3">
            <PanelHeader
              title="Graphics (GPU)"
              subtitle="Hardware utilization, VRAM, thermal & power telemetry"
              actions={<Monitor className="h-4 w-4 text-ink-tertiary" />}
            />
            {snapshot && snapshot.gpus.length > 0 ? (
              <div className="divide-y divide-border-subtle">
                {snapshot.gpus.map((gpu) => (
                  <div key={gpu.id} className="py-2.5 first:pt-0 last:pb-0 space-y-2">
                    <div className="flex items-center justify-between gap-2">
                      <div className="min-w-0">
                        <p className="truncate font-medium text-ink-primary">
                          {gpu.name}
                        </p>
                        <p className="text-[11px] text-ink-tertiary font-mono">
                          {gpu.vendor}
                          {gpu.driver ? ` · ${gpu.driver}` : ""}
                          {gpu.pciSlot ? ` · ${gpu.pciSlot}` : ""}
                        </p>
                      </div>
                      <Badge tone="neutral" mono>
                        {gpu.source}
                      </Badge>
                    </div>
                    <div className="grid grid-cols-2 gap-2 sm:grid-cols-4 text-[12px] tabular">
                      <div>
                        <span className="text-[11px] text-ink-tertiary">
                          Utilization
                        </span>
                        <p className="font-mono text-ink-primary">
                          {formatPercent(gpu.utilizationPercent, 0)}
                        </p>
                      </div>
                      <div>
                        <span className="text-[11px] text-ink-tertiary">
                          VRAM
                        </span>
                        <p className="font-mono text-ink-primary">
                          {gpu.memoryUsedBytes !== null &&
                          gpu.memoryTotalBytes !== null
                            ? `${formatBytes(gpu.memoryUsedBytes)} / ${formatBytes(gpu.memoryTotalBytes)}`
                            : "—"}
                        </p>
                      </div>
                      <div>
                        <span className="text-[11px] text-ink-tertiary">
                          Temp
                        </span>
                        <p className="font-mono text-ink-primary">
                          {formatTemperature(gpu.temperatureC, tempUnit)}
                        </p>
                      </div>
                      <div>
                        <span className="text-[11px] text-ink-tertiary">
                          Power / Clock
                        </span>
                        <p className="font-mono text-ink-primary">
                          {gpu.powerWatts !== null
                            ? `${gpu.powerWatts.toFixed(1)} W`
                            : "—"}
                          {gpu.clockMhz !== null
                            ? ` · ${Math.round(gpu.clockMhz)} MHz`
                            : ""}
                        </p>
                      </div>
                    </div>
                  </div>
                ))}
              </div>
            ) : (
              <NoticeBanner
                message="No GPU telemetry sensors exposed by the active Linux kernel DRM/driver interface."
              />
            )}
          </Panel>
        </div>
      </div>

      {/* Thermal Sensors & Battery Strip (Only rendered when sensors or battery exist) */}
      {snapshot &&
        (snapshot.temperatures.length > 0 || snapshot.battery?.present) && (
          <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
            {snapshot.temperatures.length > 0 && (
              <Panel>
                <PanelHeader
                  title="Thermal Sensors"
                  subtitle="Linux hwmon temperature readings"
                  actions={<Thermometer className="h-4 w-4 text-ink-tertiary" />}
                />
                <div className="grid grid-cols-2 gap-x-4 gap-y-2 sm:grid-cols-3">
                  {snapshot.temperatures.slice(0, 9).map((sensor) => {
                    const isHot =
                      sensor.highC !== null && sensor.currentC >= sensor.highC;
                    return (
                      <div
                        key={sensor.id}
                        className="flex items-center justify-between gap-2 border-b border-border-subtle py-1.5 text-[12px]"
                      >
                        <span className="truncate text-ink-secondary" title={`${sensor.chip}: ${sensor.label}`}>
                          {sensor.label}
                        </span>
                        <span
                          className={`font-mono tabular shrink-0 ${
                            isHot ? "text-status-warning font-semibold" : "text-ink-primary"
                          }`}
                        >
                          {formatTemperature(sensor.currentC, tempUnit)}
                        </span>
                      </div>
                    );
                  })}
                </div>
              </Panel>
            )}

            {snapshot.battery?.present && (
              <Panel>
                <PanelHeader
                  title="Battery & Power"
                  subtitle={`Status: ${snapshot.battery.status}`}
                  actions={
                    <BatteryCharging className="h-4 w-4 text-ink-tertiary" />
                  }
                />
                <div className="space-y-3">
                  <div className="flex items-center justify-between text-[13px] tabular">
                    <span className="font-mono text-[18px] font-semibold text-ink-primary">
                      {Math.round(snapshot.battery.percentage)}%
                    </span>
                    <span className="font-mono text-[12px] text-ink-secondary">
                      {snapshot.battery.powerWatts !== null
                        ? `${snapshot.battery.powerWatts.toFixed(1)} W`
                        : "—"}
                    </span>
                  </div>
                  <ProgressBar
                    percent={snapshot.battery.percentage}
                    tone={
                      snapshot.battery.percentage <= 15
                        ? "danger"
                        : snapshot.battery.percentage <= 30
                          ? "warning"
                          : "success"
                    }
                  />
                  <KeyValueGrid
                    columns={2}
                    items={[
                      {
                        label: "Health",
                        value: formatPercent(snapshot.battery.healthPercent, 0),
                        mono: true,
                      },
                      {
                        label: "Cycle Count",
                        value:
                          snapshot.battery.cycleCount !== null
                            ? String(snapshot.battery.cycleCount)
                            : "—",
                        mono: true,
                      },
                    ]}
                  />
                </div>
              </Panel>
            )}
          </div>
        )}
    </div>
  );
}

export default OverviewView;
