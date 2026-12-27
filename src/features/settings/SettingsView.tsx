import { useCallback, useEffect, useState } from "react";
import {
  Activity,
  Check,
  FolderPlus,
  Info,
  Keyboard,
  Palette,
  RefreshCw,
  Save,
  Shield,
  Sparkles,
  Trash2,
} from "lucide-react";
import type {
  AccentColor,
  AiProvider,
  AppSettings,
  AuditLogEntry,
  DensityMode,
  TemperatureUnit,
  ThemeMode,
} from "@/types";
import { coreApi, normalizeNexusError } from "@/lib/tauri";
import { formatTimestamp } from "@/lib/format";
import { ACCENT_PRESETS, NAV_ITEMS } from "@/lib/navigation";
import { KEYBOARD_SHORTCUTS } from "@/lib/shortcuts";
import { useApp, type SettingsTabId } from "@/context/AppContext";
import {
  Badge,
  Button,
  ErrorBanner,
  IconButton,
  Input,
  KeyValueGrid,
  Panel,
  PanelHeader,
  SegmentedControl,
  Select,
  Switch,
  useToast,
} from "@/design-system";

const SETTINGS_NAV: Array<{
  id: SettingsTabId;
  label: string;
  icon: React.ComponentType<{ className?: string }>;
}> = [
  { id: "appearance", label: "Appearance", icon: Palette },
  { id: "monitoring", label: "Monitoring", icon: Activity },
  { id: "software", label: "Software & Safety", icon: Shield },
  { id: "ai", label: "AI Assistant", icon: Sparkles },
  { id: "shortcuts", label: "Shortcuts", icon: Keyboard },
  { id: "audit", label: "Privacy & Audit", icon: Shield },
  { id: "about", label: "About NEXUS", icon: Info },
];

export function SettingsView() {
  const {
    isDesktopRuntime,
    bootstrap,
    settings,
    resolvedTheme,
    updateSettings,
    settingsTab,
    setSettingsTab,
  } = useApp();
  const { pushToast } = useToast();

  const [draft, setDraft] = useState<AppSettings>(settings);
  const [saving, setSaving] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [newScanDir, setNewScanDir] = useState("");

  // Audit log state
  const [auditEntries, setAuditEntries] = useState<AuditLogEntry[]>([]);
  const [auditModule, setAuditModule] = useState("all");
  const [auditLoading, setAuditLoading] = useState(false);
  const [auditError, setAuditError] = useState<string | null>(null);

  useEffect(() => {
    setDraft(settings);
    setDirty(false);
  }, [settings]);

  const loadAudit = useCallback(async () => {
    if (!isDesktopRuntime) return;
    setAuditLoading(true);
    setAuditError(null);
    try {
      const entries = await coreApi.getAuditLog(
        100,
        auditModule === "all" ? null : auditModule,
      );
      setAuditEntries(entries);
    } catch (err) {
      setAuditError(normalizeNexusError(err).message);
    } finally {
      setAuditLoading(false);
    }
  }, [isDesktopRuntime, auditModule]);

  useEffect(() => {
    if (settingsTab === "audit") {
      void loadAudit();
    }
  }, [settingsTab, loadAudit]);

  const patchDraft = (updater: (prev: AppSettings) => AppSettings) => {
    setDraft((prev) => updater(prev));
    setDirty(true);
  };

  // Apply theme & accent immediately for instant visual polish
  const applyAppearanceInstant = async (next: AppSettings) => {
    setDraft(next);
    setDirty(false);
    try {
      await updateSettings(next, true);
    } catch {
      // Toast handled inside updateSettings
    }
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      await updateSettings(draft, true);
      setDirty(false);
      pushToast({
        tone: "success",
        title: "Settings saved",
        detail: "Preferences persisted cleanly.",
      });
    } catch {
      // Handled in context
    } finally {
      setSaving(false);
    }
  };

  const handleAddScanDir = () => {
    const trimmed = newScanDir.trim();
    if (!trimmed) return;
    if (draft.security.installerScanDirs.includes(trimmed)) {
      setNewScanDir("");
      return;
    }
    patchDraft((prev) => ({
      ...prev,
      security: {
        ...prev.security,
        installerScanDirs: [...prev.security.installerScanDirs, trimmed],
      },
    }));
    setNewScanDir("");
  };

  const handleRemoveScanDir = (dir: string) => {
    patchDraft((prev) => ({
      ...prev,
      security: {
        ...prev.security,
        installerScanDirs: prev.security.installerScanDirs.filter(
          (d) => d !== dir,
        ),
      },
    }));
  };

  return (
    <div className="mx-auto flex max-w-[1120px] flex-col gap-5 lg:flex-row">
      {/* Left Settings Sub-Nav */}
      <nav
        aria-label="Settings Categories"
        className="flex shrink-0 flex-row gap-1 overflow-x-auto pb-1 lg:w-[196px] lg:flex-col lg:pb-0"
      >
        {SETTINGS_NAV.map((item) => {
          const Icon = item.icon;
          const active = settingsTab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => setSettingsTab(item.id)}
              aria-current={active ? "page" : undefined}
              className={`flex h-8 shrink-0 items-center gap-2 rounded-control px-2.5 text-[13px] transition-colors ${
                active
                  ? "bg-accent-muted font-medium text-ink-primary"
                  : "text-ink-secondary hover:bg-elevated hover:text-ink-primary"
              }`}
            >
              <Icon
                className={`h-3.5 w-3.5 shrink-0 ${
                  active ? "text-accent-text" : "text-ink-tertiary"
                }`}
              />
              <span>{item.label}</span>
            </button>
          );
        })}
      </nav>

      {/* Active Settings Pane */}
      <div className="min-w-0 flex-1 space-y-4">
        {/* Unsaved Changes Save Bar */}
        {dirty && (
          <div className="flex items-center justify-between gap-3 rounded-card border border-accent-border bg-accent-muted px-4 py-2.5">
            <span className="text-[12px] font-medium text-ink-primary">
              You have unsaved configuration changes.
            </span>
            <div className="flex items-center gap-2">
              <Button
                size="sm"
                variant="ghost"
                onClick={() => {
                  setDraft(settings);
                  setDirty(false);
                }}
              >
                Reset
              </Button>
              <Button
                size="sm"
                variant="primary"
                loading={saving}
                iconLeft={<Save className="h-3.5 w-3.5" />}
                onClick={() => void handleSave()}
              >
                Save Changes
              </Button>
            </div>
          </div>
        )}

        {/* 1. APPEARANCE */}
        {settingsTab === "appearance" && (
          <Panel className="space-y-5">
            <PanelHeader
              title="Appearance & Studio Theme"
              subtitle="Calibrated WCAG Dark & Light themes plus 6 configurable accent colors"
            />

            {/* Theme Mode */}
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <p className="text-[13px] font-medium text-ink-primary">
                  Color Theme
                </p>
                <p className="text-[12px] text-ink-secondary">
                  Dark mode is default; Light mode uses calibrated paper surfaces.
                </p>
              </div>
              <SegmentedControl
                ariaLabel="Theme Mode"
                value={draft.theme}
                onChange={(val) =>
                  void applyAppearanceInstant({
                    ...draft,
                    theme: val as ThemeMode,
                  })
                }
                options={[
                  { value: "dark", label: "Dark" },
                  { value: "light", label: "Light" },
                  { value: "system", label: "System" },
                ]}
              />
            </div>

            {/* 6 Accent Swatches */}
            <div className="border-t border-border-subtle pt-4 space-y-2.5">
              <div>
                <p className="text-[13px] font-medium text-ink-primary">
                  Accent Color
                </p>
                <p className="text-[12px] text-ink-secondary">
                  Updates primary actions, active navigation indicators, focus rings, and chart series live.
                </p>
              </div>
              <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
                {ACCENT_PRESETS.map((preset) => {
                  const selected = draft.accent === preset.id;
                  const swatch =
                    resolvedTheme === "light"
                      ? preset.swatchLight
                      : preset.swatchDark;
                  return (
                    <button
                      key={preset.id}
                      type="button"
                      aria-pressed={selected}
                      data-testid={`accent-swatch-${preset.id}`}
                      onClick={() =>
                        void applyAppearanceInstant({
                          ...draft,
                          accent: preset.id as AccentColor,
                        })
                      }
                      className={`flex items-center justify-between rounded-control border px-3 py-2 text-left transition-colors ${
                        selected
                          ? "border-accent-border bg-accent-muted text-ink-primary"
                          : "border-border-default bg-elevated/40 text-ink-secondary hover:border-border-strong hover:text-ink-primary"
                      }`}
                    >
                      <span className="flex items-center gap-2.5">
                        <span
                          className="h-4 w-4 rounded-pill border border-border-strong shrink-0"
                          style={{ backgroundColor: swatch }}
                        />
                        <span className="text-[13px] font-medium">
                          {preset.label}
                        </span>
                      </span>
                      {selected && (
                        <Check className="h-3.5 w-3.5 text-accent-text" />
                      )}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Density & Startup View */}
            <div className="grid grid-cols-1 gap-4 border-t border-border-subtle pt-4 sm:grid-cols-2">
              <div className="space-y-1.5">
                <label className="block text-[12px] font-medium text-ink-primary">
                  Layout Density
                </label>
                <SegmentedControl
                  ariaLabel="Density Mode"
                  value={draft.density}
                  onChange={(v) =>
                    patchDraft((prev) => ({
                      ...prev,
                      density: v as DensityMode,
                    }))
                  }
                  options={[
                    { value: "comfortable", label: "Comfortable" },
                    { value: "compact", label: "Compact" },
                  ]}
                />
              </div>

              <div className="space-y-1.5">
                <label
                  htmlFor="settings-start-module"
                  className="block text-[12px] font-medium text-ink-primary"
                >
                  Default Startup Screen
                </label>
                <Select
                  id="settings-start-module"
                  value={draft.startModule}
                  onChange={(val) =>
                    patchDraft((prev) => ({ ...prev, startModule: val }))
                  }
                  className="w-full"
                  options={NAV_ITEMS.filter((i) => i.id !== "settings").map(
                    (i) => ({ value: i.id, label: i.label }),
                  )}
                />
              </div>
            </div>
          </Panel>
        )}

        {/* 2. MONITORING */}
        {settingsTab === "monitoring" && (
          <Panel className="space-y-4">
            <PanelHeader
              title="Telemetry & Performance"
              subtitle="Tune polling cadence, background throttling, and telemetry display"
            />

            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
              <div className="space-y-1">
                <label className="block text-[12px] font-medium text-ink-primary">
                  Active Refresh Interval (ms)
                </label>
                <Input
                  type="number"
                  min={500}
                  max={10000}
                  step={250}
                  mono
                  value={draft.polling.activeIntervalMs}
                  onChange={(e) =>
                    patchDraft((prev) => ({
                      ...prev,
                      polling: {
                        ...prev.polling,
                        activeIntervalMs: Number(e.target.value) || 1000,
                      },
                    }))
                  }
                />
              </div>

              <div className="space-y-1">
                <label className="block text-[12px] font-medium text-ink-primary">
                  Background / Blurred Interval (ms)
                </label>
                <Input
                  type="number"
                  min={1000}
                  max={60000}
                  step={1000}
                  mono
                  value={draft.polling.backgroundIntervalMs}
                  onChange={(e) =>
                    patchDraft((prev) => ({
                      ...prev,
                      polling: {
                        ...prev.polling,
                        backgroundIntervalMs: Number(e.target.value) || 5000,
                      },
                    }))
                  }
                />
              </div>

              <div className="space-y-1">
                <label className="block text-[12px] font-medium text-ink-primary">
                  Process Table Interval (ms)
                </label>
                <Input
                  type="number"
                  min={1000}
                  max={15000}
                  step={500}
                  mono
                  value={draft.polling.processIntervalMs}
                  onChange={(e) =>
                    patchDraft((prev) => ({
                      ...prev,
                      polling: {
                        ...prev.polling,
                        processIntervalMs: Number(e.target.value) || 2500,
                      },
                    }))
                  }
                />
              </div>

              <div className="space-y-1">
                <label className="block text-[12px] font-medium text-ink-primary">
                  Metrics History Retention (hours)
                </label>
                <Input
                  type="number"
                  min={1}
                  max={168}
                  mono
                  value={draft.polling.historyRetentionHours}
                  onChange={(e) =>
                    patchDraft((prev) => ({
                      ...prev,
                      polling: {
                        ...prev.polling,
                        historyRetentionHours: Number(e.target.value) || 24,
                      },
                    }))
                  }
                />
              </div>
            </div>

            <div className="space-y-3 border-t border-border-subtle pt-4">
              <Switch
                checked={draft.polling.pauseWhenHidden}
                onChange={(checked) =>
                  patchDraft((prev) => ({
                    ...prev,
                    polling: { ...prev.polling, pauseWhenHidden: checked },
                  }))
                }
                label="Pause telemetry when window is hidden"
                description="Minimizes idle CPU & memory overhead while NEXUS is minimized."
              />

              <Switch
                checked={draft.monitor.showPerCoreCpu}
                onChange={(checked) =>
                  patchDraft((prev) => ({
                    ...prev,
                    monitor: { ...prev.monitor, showPerCoreCpu: checked },
                  }))
                }
                label="Show per-core CPU bars in Overview"
              />

              <Switch
                checked={draft.monitor.hideKernelThreads}
                onChange={(checked) =>
                  patchDraft((prev) => ({
                    ...prev,
                    monitor: { ...prev.monitor, hideKernelThreads: checked },
                  }))
                }
                label="Hide kernel threads by default in Process Manager"
              />

              <div className="flex items-center justify-between pt-1">
                <span className="text-[13px] font-medium text-ink-primary">
                  Temperature Unit
                </span>
                <SegmentedControl
                  ariaLabel="Temperature Unit"
                  size="sm"
                  value={draft.monitor.temperatureUnit}
                  onChange={(v) =>
                    patchDraft((prev) => ({
                      ...prev,
                      monitor: {
                        ...prev.monitor,
                        temperatureUnit: v as TemperatureUnit,
                      },
                    }))
                  }
                  options={[
                    { value: "celsius", label: "Celsius (°C)" },
                    { value: "fahrenheit", label: "Fahrenheit (°F)" },
                  ]}
                />
              </div>
            </div>
          </Panel>
        )}

        {/* 3. SOFTWARE & SAFETY */}
        {settingsTab === "software" && (
          <Panel className="space-y-5">
            <PanelHeader
              title="Software, Downloads & Safety Guardrails"
              subtitle="Configure installer scan directories and confirmation policies"
            />

            <div className="space-y-2.5">
              <p className="text-[13px] font-medium text-ink-primary">
                Downloaded Installer Scan Directories
              </p>
              <div className="flex gap-2">
                <Input
                  value={newScanDir}
                  onChange={(e) => setNewScanDir(e.target.value)}
                  placeholder="Add folder path (e.g. ~/Applications or /tmp/installers)"
                  mono
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      handleAddScanDir();
                    }
                  }}
                />
                <Button
                  variant="secondary"
                  iconLeft={<FolderPlus className="h-3.5 w-3.5" />}
                  onClick={handleAddScanDir}
                >
                  Add Folder
                </Button>
              </div>
              <div className="divide-y divide-border-subtle rounded-control border border-border-subtle bg-inset/50">
                {draft.security.installerScanDirs.map((dir) => (
                  <div
                    key={dir}
                    className="flex items-center justify-between px-3 py-2 text-[12px]"
                  >
                    <code className="font-mono text-ink-primary">{dir}</code>
                    <IconButton
                      label={`Remove ${dir}`}
                      size="sm"
                      variant="danger-ghost"
                      onClick={() => handleRemoveScanDir(dir)}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </IconButton>
                  </div>
                ))}
              </div>
            </div>

            <div className="space-y-3 border-t border-border-subtle pt-4">
              <p className="text-[13px] font-medium text-ink-primary">
                Safety Policies
              </p>
              <Switch
                checked={draft.security.confirmPackageActions}
                onChange={(checked) =>
                  patchDraft((prev) => ({
                    ...prev,
                    security: { ...prev.security, confirmPackageActions: checked },
                  }))
                }
                label="Always confirm package install, update, and uninstall plans"
              />
              <Switch
                checked={draft.security.confirmProcessKill}
                onChange={(checked) =>
                  patchDraft((prev) => ({
                    ...prev,
                    security: { ...prev.security, confirmProcessKill: checked },
                  }))
                }
                label="Require confirmation before signaling processes"
              />
              <Switch
                checked={draft.security.confirmServiceStop}
                onChange={(checked) =>
                  patchDraft((prev) => ({
                    ...prev,
                    security: { ...prev.security, confirmServiceStop: checked },
                  }))
                }
                label="Require confirmation before stopping or disabling systemd services"
              />
              <Switch
                checked={draft.security.allowCustomAutomationCommands}
                onChange={(checked) =>
                  patchDraft((prev) => ({
                    ...prev,
                    security: {
                      ...prev.security,
                      allowCustomAutomationCommands: checked,
                    },
                  }))
                }
                label="Allow approved custom binaries in Automation tasks"
                description="Disabled by default so only built-in NEXUS actions can be scheduled."
              />
            </div>
          </Panel>
        )}

        {/* 4. OPTIONAL AI ASSISTANT */}
        {settingsTab === "ai" && (
          <Panel className="space-y-4">
            <PanelHeader
              title="Optional AI Assistant Configuration"
              subtitle="NEXUS works 100% locally without AI. Opt in only if you want local Ollama or external OpenAI-compatible diagnostics."
            />

            <Switch
              checked={draft.ai.enabled}
              onChange={(checked) =>
                patchDraft((prev) => ({
                  ...prev,
                  ai: {
                    ...prev.ai,
                    enabled: checked,
                    provider:
                      checked && prev.ai.provider === "disabled"
                        ? "ollama"
                        : checked
                          ? prev.ai.provider
                          : "disabled",
                  },
                }))
              }
              label="Enable Optional AI Assistant"
              description="Suggested commands are always rendered copy-only and never auto-executed."
            />

            <div className="grid grid-cols-1 gap-4 border-t border-border-subtle pt-4 sm:grid-cols-2">
              <div className="space-y-1">
                <label className="block text-[12px] font-medium text-ink-primary">
                  Provider
                </label>
                <Select
                  value={draft.ai.provider}
                  onChange={(v) => {
                    const provider = v as AiProvider;
                    patchDraft((prev) => ({
                      ...prev,
                      ai: {
                        ...prev.ai,
                        provider,
                        enabled: provider !== "disabled",
                        endpointUrl:
                          provider === "ollama"
                            ? "http://127.0.0.1:11434"
                            : prev.ai.endpointUrl,
                      },
                    }));
                  }}
                  className="w-full"
                  options={[
                    { value: "disabled", label: "Disabled (Offline Only)" },
                    { value: "ollama", label: "Ollama (Local)" },
                    {
                      value: "openaiCompatible",
                      label: "OpenAI-Compatible Endpoint",
                    },
                  ]}
                />
              </div>

              <div className="space-y-1">
                <label className="block text-[12px] font-medium text-ink-primary">
                  Model Name
                </label>
                <Input
                  mono
                  value={draft.ai.model}
                  onChange={(e) =>
                    patchDraft((prev) => ({
                      ...prev,
                      ai: { ...prev.ai, model: e.target.value },
                    }))
                  }
                  placeholder="llama3.1:8b"
                />
              </div>

              <div className="space-y-1 sm:col-span-2">
                <label className="block text-[12px] font-medium text-ink-primary">
                  Endpoint URL
                </label>
                <Input
                  mono
                  value={draft.ai.endpointUrl}
                  onChange={(e) =>
                    patchDraft((prev) => ({
                      ...prev,
                      ai: { ...prev.ai, endpointUrl: e.target.value },
                    }))
                  }
                  placeholder="http://127.0.0.1:11434"
                />
              </div>

              {draft.ai.provider === "openaiCompatible" && (
                <div className="space-y-1 sm:col-span-2">
                  <div className="flex items-center justify-between">
                    <label className="block text-[12px] font-medium text-ink-primary">
                      API Key
                    </label>
                    {draft.ai.apiKeyConfigured && (
                      <Badge tone="success">Configured</Badge>
                    )}
                  </div>
                  <Input
                    type="password"
                    mono
                    value={draft.ai.apiKeyInput ?? ""}
                    onChange={(e) =>
                      patchDraft((prev) => ({
                        ...prev,
                        ai: {
                          ...prev.ai,
                          apiKeyInput: e.target.value || null,
                        },
                      }))
                    }
                    placeholder={
                      draft.ai.apiKeyConfigured
                        ? "•••••••••••••••• (leave blank to keep existing key)"
                        : "sk-..."
                    }
                  />
                </div>
              )}
            </div>

            <div className="border-t border-border-subtle pt-3">
              <Switch
                checked={draft.ai.includeSystemSummary}
                onChange={(checked) =>
                  patchDraft((prev) => ({
                    ...prev,
                    ai: { ...prev.ai, includeSystemSummary: checked },
                  }))
                }
                label="Allow attaching redacted host summary context when requested"
              />
            </div>
          </Panel>
        )}

        {/* 5. KEYBOARD SHORTCUTS */}
        {settingsTab === "shortcuts" && (
          <Panel>
            <PanelHeader
              title="Keyboard Shortcuts"
              subtitle="Keyboard-first navigation across NEXUS"
            />
            <div className="divide-y divide-border-subtle">
              {KEYBOARD_SHORTCUTS.map((sc) => (
                <div
                  key={sc.keys}
                  className="flex items-center justify-between gap-4 py-2.5 text-[13px]"
                >
                  <div className="flex items-center gap-2.5">
                    <span className="text-ink-primary">{sc.description}</span>
                    <Badge tone="neutral">{sc.scope}</Badge>
                  </div>
                  <kbd className="rounded-control border border-border-default bg-elevated px-2 py-0.5 font-mono text-[11px] text-ink-primary">
                    {sc.keys}
                  </kbd>
                </div>
              ))}
            </div>
          </Panel>
        )}

        {/* 6. PRIVACY & AUDIT LOG */}
        {settingsTab === "audit" && (
          <Panel className="space-y-3">
            <PanelHeader
              title="Privacy & Privileged Action Audit Log"
              subtitle="Every privileged or destructive operation executed by NEXUS is logged locally in SQLite"
              actions={
                <div className="flex items-center gap-2">
                  <Select
                    aria-label="Filter audit by module"
                    value={auditModule}
                    onChange={setAuditModule}
                    options={[
                      { value: "all", label: "All Modules" },
                      { value: "packages", label: "Packages" },
                      { value: "software", label: "Software" },
                      { value: "storage", label: "Storage" },
                      { value: "services", label: "Services" },
                      { value: "processes", label: "Processes" },
                      { value: "automation", label: "Automation" },
                    ]}
                  />
                  <Button
                    size="sm"
                    variant="secondary"
                    loading={auditLoading}
                    iconLeft={<RefreshCw className="h-3.5 w-3.5" />}
                    onClick={() => void loadAudit()}
                  >
                    Refresh
                  </Button>
                </div>
              }
            />

            {auditError && (
              <ErrorBanner title="Audit Log Error" message={auditError} />
            )}

            {auditEntries.length === 0 ? (
              <p className="py-6 text-center text-[12px] text-ink-tertiary">
                {!isDesktopRuntime
                  ? "Audit log entries require the NEXUS desktop runtime."
                  : "No audit records recorded for this filter yet."}
              </p>
            ) : (
              <div className="divide-y divide-border-subtle rounded-control border border-border-subtle">
                {auditEntries.map((entry) => (
                  <div
                    key={entry.id}
                    className="flex flex-wrap items-center justify-between gap-3 px-3 py-2 text-[12px]"
                  >
                    <div className="min-w-0 space-y-0.5">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <Badge
                          tone={
                            entry.outcome === "success"
                              ? "success"
                              : entry.outcome === "denied"
                                ? "warning"
                                : "danger"
                          }
                        >
                          {entry.outcome}
                        </Badge>
                        <Badge tone="neutral">{entry.module}</Badge>
                        {entry.elevated && <Badge tone="warning">Polkit</Badge>}
                        <span className="font-mono font-medium text-ink-primary">
                          {entry.action}
                        </span>
                        <span className="font-mono text-ink-secondary">
                          {entry.target}
                        </span>
                      </div>
                      {entry.detail && (
                        <p className="truncate text-[11px] text-ink-tertiary">
                          {entry.detail}
                        </p>
                      )}
                    </div>
                    <span className="shrink-0 font-mono text-[11px] text-ink-tertiary tabular">
                      {formatTimestamp(entry.timestampMs)}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </Panel>
        )}

        {/* 7. ABOUT NEXUS */}
        {settingsTab === "about" && (
          <Panel className="space-y-4">
            <PanelHeader
              title="About NEXUS"
              subtitle="Flagship Local-First Linux Desktop Control Center"
            />
            <KeyValueGrid
              columns={2}
              items={[
                {
                  label: "Application",
                  value: bootstrap?.appName ?? "NEXUS",
                },
                {
                  label: "Version",
                  value: bootstrap?.version ?? "0.1.0",
                  mono: true,
                },
                {
                  label: "Identifier",
                  value: bootstrap?.identifier ?? "io.github.nexuslinux.nexus",
                  mono: true,
                },
                {
                  label: "Local SQLite Database",
                  value: bootstrap
                    ? bootstrap.dbReady
                      ? "Ready"
                      : "Unavailable"
                    : "Desktop runtime required",
                },
                {
                  label: "Data Directory",
                  value: bootstrap?.dataDir ?? "—",
                  mono: true,
                },
                {
                  label: "Database Path",
                  value: bootstrap?.dbPath ?? "—",
                  mono: true,
                },
              ]}
            />
            {bootstrap && bootstrap.capabilities.length > 0 && (
              <div className="border-t border-border-subtle pt-3">
                <p className="mb-2 text-[11px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary">
                  Detected Backend Capabilities
                </p>
                <div className="flex flex-wrap gap-1.5">
                  {bootstrap.capabilities.map((cap) => (
                    <Badge key={cap} tone="info" mono>
                      {cap}
                    </Badge>
                  ))}
                </div>
              </div>
            )}
          </Panel>
        )}
      </div>
    </div>
  );
}

export default SettingsView;
