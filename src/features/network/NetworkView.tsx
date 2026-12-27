import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Activity,
  Globe,
  Network,
  Radio,
  RefreshCw,
  Wifi,
} from "lucide-react";
import type {
  NetworkDiagnosticKind,
  NetworkDiagnosticResult,
  NetworkOverview,
  SocketConnection,
} from "@/types";
import { normalizeNexusError, systemApi } from "@/lib/tauri";
import { formatBytes, formatRate } from "@/lib/format";
import { useApp } from "@/context/AppContext";
import { useViewShortcuts } from "@/hooks/useViewShortcuts";
import {
  Badge,
  Button,
  EmptyState,
  ErrorBanner,
  Input,
  MetricChart,
  Panel,
  PanelHeader,
  SearchInput,
  SegmentedControl,
  Switch,
  type TableColumn,
  VirtualizedTable,
} from "@/design-system";

export function NetworkView() {
  const { isDesktopRuntime, metricsRing, refreshCounter } = useApp();
  const searchRef = useRef<HTMLInputElement>(null);

  const [overview, setOverview] = useState<NetworkOverview | null>(null);
  const [connections, setConnections] = useState<SocketConnection[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [selectedIface, setSelectedIface] = useState<string>("all");
  const [listeningOnly, setListeningOnly] = useState(false);
  const [protoFilter, setProtoFilter] = useState<"all" | "tcp" | "udp">("all");
  const [socketSearch, setSocketSearch] = useState("");

  // Diagnostics state
  const [diagKind, setDiagKind] = useState<NetworkDiagnosticKind>("ping");
  const [diagTarget, setDiagTarget] = useState("1.1.1.1");
  const [diagBusy, setDiagBusy] = useState(false);
  const [diagResult, setDiagResult] = useState<NetworkDiagnosticResult | null>(
    null,
  );
  const [diagError, setDiagError] = useState<string | null>(null);

  const fetchNetwork = useCallback(async () => {
    if (!isDesktopRuntime) return;
    setLoading(true);
    setError(null);
    try {
      const [ov, socks] = await Promise.all([
        systemApi.getNetworkOverview(),
        systemApi.listNetworkConnections(listeningOnly),
      ]);
      setOverview(ov);
      setConnections(socks);
    } catch (err) {
      setError(normalizeNexusError(err).message);
    } finally {
      setLoading(false);
    }
  }, [isDesktopRuntime, listeningOnly]);

  useEffect(() => {
    void fetchNetwork();
  }, [fetchNetwork, refreshCounter]);

  useViewShortcuts({ searchRef, onRefresh: fetchNetwork });

  const throughputSeries = useMemo(() => {
    const rx = metricsRing.map((snap) =>
      snap.networks
        .filter((n) => selectedIface === "all" || n.name === selectedIface)
        .reduce((s, n) => s + n.rxBytesPerSec, 0),
    );
    const tx = metricsRing.map((snap) =>
      snap.networks
        .filter((n) => selectedIface === "all" || n.name === selectedIface)
        .reduce((s, n) => s + n.txBytesPerSec, 0),
    );
    return { rx, tx };
  }, [metricsRing, selectedIface]);

  const filteredConnections = useMemo(() => {
    const q = socketSearch.trim().toLowerCase();
    return connections.filter((c) => {
      if (protoFilter === "tcp" && !c.protocol.startsWith("tcp")) return false;
      if (protoFilter === "udp" && !c.protocol.startsWith("udp")) return false;
      if (q) {
        const hay = `${c.protocol} ${c.localAddress}:${c.localPort} ${c.remoteAddress}:${c.remotePort} ${c.state} ${c.processName ?? ""} ${c.pid ?? ""}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [connections, protoFilter, socketSearch]);

  const handleRunDiagnostic = async () => {
    if (!isDesktopRuntime || !diagTarget.trim()) return;
    setDiagBusy(true);
    setDiagError(null);
    try {
      const res = await systemApi.runNetworkDiagnostic(
        diagKind,
        diagTarget.trim(),
      );
      setDiagResult(res);
    } catch (err) {
      setDiagError(normalizeNexusError(err).message);
    } finally {
      setDiagBusy(false);
    }
  };

  const socketColumns: Array<TableColumn<SocketConnection>> = useMemo(
    () => [
      {
        key: "protocol",
        header: "Proto",
        width: "75px",
        render: (c) => (
          <Badge tone="neutral" mono>
            {c.protocol.toUpperCase()}
          </Badge>
        ),
      },
      {
        key: "local",
        header: "Local Endpoint",
        width: "minmax(180px, 1.4fr)",
        render: (c) => (
          <span className="block truncate font-mono text-[12px] text-ink-primary tabular">
            {c.localAddress}:{c.localPort}
          </span>
        ),
      },
      {
        key: "remote",
        header: "Remote Endpoint",
        width: "minmax(180px, 1.4fr)",
        render: (c) => (
          <span className="block truncate font-mono text-[12px] text-ink-secondary tabular">
            {c.remoteAddress}:{c.remotePort}
          </span>
        ),
      },
      {
        key: "state",
        header: "State",
        width: "120px",
        render: (c) => (
          <Badge
            tone={
              c.state === "ESTABLISHED"
                ? "success"
                : c.state === "LISTEN"
                  ? "info"
                  : "neutral"
            }
          >
            {c.state}
          </Badge>
        ),
      },
      {
        key: "process",
        header: "Process",
        width: "160px",
        render: (c) => (
          <span className="block truncate text-[12px] text-ink-primary">
            {c.processName ?? "—"}
          </span>
        ),
      },
      {
        key: "pid",
        header: "PID",
        width: "75px",
        align: "right",
        render: (c) => (
          <span className="font-mono text-[12px] text-ink-tertiary tabular">
            {c.pid ?? "—"}
          </span>
        ),
      },
    ],
    [],
  );

  if (!isDesktopRuntime && !overview) {
    return (
      <EmptyState
        icon={<Network className="h-8 w-8" />}
        title="Network Inspection Requires Desktop Runtime"
        description="Launch NEXUS via Tauri to view Linux network interfaces, live throughput, active TCP/UDP sockets, and safe Ping/DNS diagnostics."
      />
    );
  }

  return (
    <div className="space-y-4">
      {error && (
        <ErrorBanner
          title="Network Telemetry Error"
          message={error}
          onRetry={fetchNetwork}
        />
      )}

      {/* Connectivity Summary Strip */}
      {overview && (
        <Panel className="py-3 px-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-x-5 gap-y-1.5 text-[12px]">
              <span className="inline-flex items-center gap-2">
                <Globe className="h-4 w-4 text-accent-text" />
                <Badge
                  tone={
                    overview.connectivityState.toLowerCase().includes("online") ||
                    overview.connectivityState.toLowerCase().includes("full") ||
                    overview.connectivityState.toLowerCase().includes("up")
                      ? "success"
                      : "neutral"
                  }
                  dot
                >
                  {overview.connectivityState}
                </Badge>
              </span>
              <span className="text-ink-secondary">
                Primary:{" "}
                <strong className="font-mono text-ink-primary">
                  {overview.primaryInterface ?? "—"}
                </strong>
              </span>
              <span className="text-ink-secondary">
                Gateway:{" "}
                <strong className="font-mono text-ink-primary tabular">
                  {overview.defaultGateway ?? "—"}
                </strong>
              </span>
              <span className="text-ink-secondary">
                DNS:{" "}
                <strong className="font-mono text-ink-primary tabular">
                  {overview.dnsServers.length > 0
                    ? overview.dnsServers.slice(0, 3).join(", ")
                    : "—"}
                </strong>
              </span>
            </div>
            <div className="flex items-center gap-2 text-[12px] tabular">
              <Badge tone="neutral" mono>
                {overview.activeConnectionsCount} active
              </Badge>
              <Badge tone="info" mono>
                {overview.listeningPortsCount} listening
              </Badge>
              <Button
                size="sm"
                variant="secondary"
                loading={loading}
                iconLeft={<RefreshCw className="h-3.5 w-3.5" />}
                onClick={() => void fetchNetwork()}
              >
                Refresh
              </Button>
            </div>
          </div>
        </Panel>
      )}

      {/* Live Throughput Chart + Diagnostics */}
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-12">
        <Panel className="xl:col-span-7 space-y-3">
          <PanelHeader
            title="Live Throughput"
            subtitle={
              selectedIface === "all"
                ? "Aggregate RX & TX across active interfaces"
                : `Interface: ${selectedIface}`
            }
            actions={
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => setSelectedIface("all")}
                  className={`h-6 rounded-control border px-2 text-[11px] font-medium ${
                    selectedIface === "all"
                      ? "border-accent-border bg-accent-muted text-accent-text"
                      : "border-border-subtle bg-elevated text-ink-secondary"
                  }`}
                >
                  All
                </button>
                {(overview?.interfaces ?? [])
                  .filter((i) => i.kind !== "loopback")
                  .slice(0, 4)
                  .map((i) => (
                    <button
                      key={i.name}
                      type="button"
                      onClick={() => setSelectedIface(i.name)}
                      className={`h-6 rounded-control border px-2 font-mono text-[11px] ${
                        selectedIface === i.name
                          ? "border-accent-border bg-accent-muted text-accent-text"
                          : "border-border-subtle bg-elevated text-ink-secondary"
                      }`}
                    >
                      {i.name}
                    </button>
                  ))}
              </div>
            }
          />
          <MetricChart
            series={[
              { id: "rx", label: "Receive (RX)", data: throughputSeries.rx },
              {
                id: "tx",
                label: "Transmit (TX)",
                data: throughputSeries.tx,
                dashed: true,
              },
            ]}
            height={145}
            formatValue={(v) => formatRate(v)}
            ariaLabel="Network interface throughput"
          />
        </Panel>

        {/* Safe Diagnostic Tool (Ping / DNS) */}
        <Panel className="xl:col-span-5 space-y-3">
          <PanelHeader
            title="Safe Network Diagnostics"
            subtitle="Read-only ICMP ping and DNS lookup with sanitized targets"
            actions={<Radio className="h-4 w-4 text-ink-tertiary" />}
          />

          <form
            onSubmit={(e) => {
              e.preventDefault();
              void handleRunDiagnostic();
            }}
            className="flex flex-wrap items-center gap-2"
          >
            <SegmentedControl
              ariaLabel="Diagnostic tool"
              size="sm"
              value={diagKind}
              onChange={setDiagKind}
              options={[
                { value: "ping", label: "Ping" },
                { value: "dns", label: "DNS Lookup" },
              ]}
            />
            <Input
              value={diagTarget}
              onChange={(e) => setDiagTarget(e.target.value)}
              placeholder="Hostname or IP (e.g. 1.1.1.1, archlinux.org)"
              mono
              className="flex-1 min-w-[150px]"
            />
            <Button
              type="submit"
              size="sm"
              variant="primary"
              loading={diagBusy}
              disabled={!diagTarget.trim()}
            >
              Run
            </Button>
          </form>

          {diagError && <ErrorBanner title="Diagnostic Failed" message={diagError} />}

          {diagResult ? (
            <div className="space-y-2">
              <div className="flex flex-wrap items-center gap-2 text-[12px]">
                <Badge tone={diagResult.success ? "success" : "danger"} dot>
                  {diagResult.success ? "Reachable" : "Failed"}
                </Badge>
                {diagResult.latencyMs !== null && (
                  <span className="font-mono text-ink-primary tabular">
                    {diagResult.latencyMs.toFixed(1)} ms
                  </span>
                )}
                {diagResult.resolvedIps.length > 0 && (
                  <span className="font-mono text-[11px] text-ink-secondary tabular">
                    → {diagResult.resolvedIps.join(", ")}
                  </span>
                )}
              </div>
              <pre className="max-h-28 overflow-auto rounded-control border border-border-subtle bg-inset p-2 font-mono text-[11px] leading-[16px] text-ink-secondary">
                {diagResult.errorMessage ??
                  (diagResult.outputLines.join("\n") || "Completed.")}
              </pre>
            </div>
          ) : (
            <p className="text-[12px] text-ink-tertiary">
              Enter a hostname or IP address to test reachability or name resolution safely.
            </p>
          )}
        </Panel>
      </div>

      {/* Interfaces Grid */}
      {overview && overview.interfaces.length > 0 && (
        <div className="grid grid-cols-1 gap-3 md:grid-cols-2 xl:grid-cols-3">
          {overview.interfaces.map((iface) => (
            <Panel key={iface.name} className="p-3.5 space-y-2.5">
              <div className="flex items-start justify-between gap-2">
                <div className="min-w-0">
                  <div className="flex items-center gap-1.5">
                    {iface.kind === "wifi" ? (
                      <Wifi className="h-3.5 w-3.5 text-accent-text" />
                    ) : (
                      <Activity className="h-3.5 w-3.5 text-ink-tertiary" />
                    )}
                    <span className="font-mono text-[13px] font-semibold text-ink-primary">
                      {iface.name}
                    </span>
                    <Badge tone="neutral">{iface.kind}</Badge>
                  </div>
                  <p className="mt-0.5 font-mono text-[11px] text-ink-tertiary tabular">
                    {iface.macAddress ?? "No MAC"}
                    {iface.speedMbps ? ` · ${iface.speedMbps} Mbps` : ""}
                    {iface.mtu ? ` · MTU ${iface.mtu}` : ""}
                  </p>
                </div>
                <Badge tone={iface.isUp ? "success" : "neutral"} dot>
                  {iface.operState || (iface.isUp ? "UP" : "DOWN")}
                </Badge>
              </div>

              {iface.wirelessSsid && (
                <p className="text-[12px] text-ink-secondary">
                  SSID:{" "}
                  <span className="font-medium text-ink-primary">
                    {iface.wirelessSsid}
                  </span>
                  {iface.signalPercent !== null
                    ? ` (${iface.signalPercent}%)`
                    : ""}
                </p>
              )}

              <div className="space-y-1 border-t border-border-subtle pt-2 font-mono text-[11px] tabular">
                <div className="flex justify-between gap-2">
                  <span className="text-ink-tertiary">IPv4</span>
                  <span className="truncate text-ink-primary">
                    {iface.ipv4Addresses.join(", ") || "—"}
                  </span>
                </div>
                <div className="flex justify-between gap-2">
                  <span className="text-ink-tertiary">Live Rate</span>
                  <span className="text-ink-primary">
                    ↓ {formatRate(iface.rxBytesPerSec)} · ↑{" "}
                    {formatRate(iface.txBytesPerSec)}
                  </span>
                </div>
                <div className="flex justify-between gap-2">
                  <span className="text-ink-tertiary">Total</span>
                  <span className="text-ink-secondary">
                    ↓ {formatBytes(iface.rxBytes)} · ↑ {formatBytes(iface.txBytes)}
                  </span>
                </div>
              </div>
            </Panel>
          ))}
        </div>
      )}

      {/* Active Sockets Table */}
      <div className="space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-2.5">
            <SearchInput
              inputRef={searchRef}
              value={socketSearch}
              onChange={setSocketSearch}
              placeholder="Filter sockets by IP, port, process, or PID…"
              shortcutHint="Ctrl F"
              className="w-[260px]"
            />
            <SegmentedControl
              ariaLabel="Socket Protocol Filter"
              size="sm"
              value={protoFilter}
              onChange={setProtoFilter}
              options={[
                { value: "all", label: "All" },
                { value: "tcp", label: "TCP" },
                { value: "udp", label: "UDP" },
              ]}
            />
            <Switch
              checked={listeningOnly}
              onChange={setListeningOnly}
              label="Listening ports only"
            />
          </div>
          <span className="text-[12px] text-ink-tertiary tabular">
            {filteredConnections.length} sockets
          </span>
        </div>

        <VirtualizedTable
          data={filteredConnections}
          columns={socketColumns}
          rowKey={(c) =>
            `${c.protocol}-${c.localAddress}:${c.localPort}-${c.remoteAddress}:${c.remotePort}-${c.inode}`
          }
          rowHeight={38}
          maxHeight={360}
          loading={loading}
          ariaLabel="Active Network Connections"
          emptyState={
            <EmptyState
              icon={<Network className="h-7 w-7" />}
              title="No matching network sockets"
              description="Try disabling 'Listening ports only' or clearing your filter."
            />
          }
        />
      </div>
    </div>
  );
}

export default NetworkView;
