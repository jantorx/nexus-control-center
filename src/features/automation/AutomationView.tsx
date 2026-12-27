import { useCallback, useEffect, useState } from "react";
import {
  Clock,
  Edit3,
  Lock,
  Play,
  Plus,
  RefreshCw,
  ScrollText,
  Trash2,
  Workflow,
  X,
} from "lucide-react";
import type {
  AutomationAction,
  AutomationRunRecord,
  AutomationRunStatus,
  AutomationTask,
  AutomationTrigger,
} from "@/types";
import { coreApi, nexusEvents, normalizeNexusError } from "@/lib/tauri";
import {
  formatDurationMs,
  formatTimestamp,
} from "@/lib/format";
import { useApp } from "@/context/AppContext";
import { useTauriEvent } from "@/hooks/useTauriEvents";
import { useViewShortcuts } from "@/hooks/useViewShortcuts";
import {
  Badge,
  Button,
  ConfirmPlanModal,
  DetailDrawer,
  EmptyState,
  ErrorBanner,
  IconButton,
  Input,
  KeyValueGrid,
  Panel,
  SegmentedControl,
  Select,
  Switch,
  useToast,
} from "@/design-system";

type AutomationTab = "tasks" | "history";

function statusTone(
  status: AutomationRunStatus | null,
): "success" | "danger" | "accent" | "neutral" {
  if (status === "succeeded") return "success";
  if (status === "failed") return "danger";
  if (status === "running") return "accent";
  return "neutral";
}

function formatTrigger(trigger: AutomationTrigger): string {
  switch (trigger.type) {
    case "manual":
      return "Manual";
    case "interval":
      return `Every ${trigger.everyMinutes}m`;
    case "schedule":
      return `Cron: ${trigger.cronExpr}`;
    case "threshold":
      return `${trigger.metric} ${trigger.operator} ${trigger.value}`;
    case "startup":
      return "On Startup";
  }
}

function formatAction(action: AutomationAction): string {
  switch (action.type) {
    case "refreshPackages":
      return "Refresh package metadata";
    case "cleanupSafeCaches":
      return "Clean safe caches";
    case "runHealthCheck":
      return "System health check";
    case "restartService":
      return `Restart ${action.serviceName} (${action.scope})`;
    case "runApprovedCommand":
      return `${action.program} ${action.args.join(" ")}`.trim();
  }
}

export function AutomationView() {
  const { isDesktopRuntime, settings, refreshCounter } = useApp();
  const { pushToast } = useToast();

  const [tab, setTab] = useState<AutomationTab>("tasks");
  const [tasks, setTasks] = useState<AutomationTask[]>([]);
  const [runs, setRuns] = useState<AutomationRunRecord[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Run log drawer
  const [selectedRun, setSelectedRun] = useState<AutomationRunRecord | null>(null);
  const [runDrawerOpen, setRunDrawerOpen] = useState(false);

  // Editor modal
  const [editorOpen, setEditorOpen] = useState(false);
  const [editingTask, setEditingTask] = useState<AutomationTask | null>(null);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [enabled, setEnabled] = useState(true);
  const [triggerType, setTriggerType] = useState<AutomationTrigger["type"]>("manual");
  const [intervalMins, setIntervalMins] = useState("60");
  const [cronExpr, setCronExpr] = useState("0 4 * * *");
  const [actionType, setActionType] = useState<AutomationAction["type"]>("runHealthCheck");
  const [serviceName, setServiceName] = useState("");
  const [serviceScope, setServiceScope] = useState("system");
  const [cmdProgram, setCmdProgram] = useState("");
  const [cmdArgs, setCmdArgs] = useState("");

  // Confirm delete / run elevated
  const [confirmDelete, setConfirmDelete] = useState<AutomationTask | null>(null);
  const [confirmRun, setConfirmRun] = useState<AutomationTask | null>(null);
  const [busy, setBusy] = useState(false);

  const loadData = useCallback(async () => {
    if (!isDesktopRuntime) return;
    setLoading(true);
    setError(null);
    try {
      const [taskList, runList] = await Promise.all([
        coreApi.listAutomationTasks(),
        coreApi.listAutomationRuns(null, 50),
      ]);
      setTasks(taskList);
      setRuns(runList);
    } catch (err) {
      setError(normalizeNexusError(err).message);
    } finally {
      setLoading(false);
    }
  }, [isDesktopRuntime]);

  useEffect(() => {
    void loadData();
  }, [loadData, refreshCounter]);

  useViewShortcuts({ onRefresh: loadData });

  useTauriEvent<AutomationRunRecord>(
    nexusEvents.onAutomationEvent,
    useCallback((record) => {
      setRuns((prev) => [
        record,
        ...prev.filter((r) => r.id !== record.id),
      ].slice(0, 50));
      setSelectedRun((curr) => (curr?.id === record.id ? record : curr));
    }, []),
  );

  const openCreateModal = () => {
    setEditingTask(null);
    setName("");
    setDescription("");
    setEnabled(true);
    setTriggerType("manual");
    setIntervalMins("60");
    setCronExpr("0 4 * * *");
    setActionType("runHealthCheck");
    setServiceName("");
    setServiceScope("system");
    setCmdProgram("");
    setCmdArgs("");
    setEditorOpen(true);
  };

  const openEditModal = (task: AutomationTask) => {
    setEditingTask(task);
    setName(task.name);
    setDescription(task.description);
    setEnabled(task.enabled);
    setTriggerType(task.trigger.type);
    if (task.trigger.type === "interval") {
      setIntervalMins(String(task.trigger.everyMinutes));
    } else if (task.trigger.type === "schedule") {
      setCronExpr(task.trigger.cronExpr);
    }
    setActionType(task.action.type);
    if (task.action.type === "restartService") {
      setServiceName(task.action.serviceName);
      setServiceScope(task.action.scope);
    } else if (task.action.type === "runApprovedCommand") {
      setCmdProgram(task.action.program);
      setCmdArgs(task.action.args.join(" "));
    }
    setEditorOpen(true);
  };

  const handleSaveTask = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim()) return;

    const trigger: AutomationTrigger =
      triggerType === "interval"
        ? { type: "interval", everyMinutes: Math.max(1, Number(intervalMins) || 60) }
        : triggerType === "schedule"
          ? { type: "schedule", cronExpr: cronExpr.trim() || "0 4 * * *" }
          : triggerType === "startup"
            ? { type: "startup" }
            : { type: "manual" };

    const action: AutomationAction =
      actionType === "refreshPackages"
        ? { type: "refreshPackages" }
        : actionType === "cleanupSafeCaches"
          ? { type: "cleanupSafeCaches" }
          : actionType === "restartService"
            ? {
                type: "restartService",
                serviceName: serviceName.trim(),
                scope: serviceScope,
              }
            : actionType === "runApprovedCommand"
              ? {
                  type: "runApprovedCommand",
                  program: cmdProgram.trim(),
                  args: cmdArgs
                    .trim()
                    .split(/\s+/)
                    .filter(Boolean),
                }
              : { type: "runHealthCheck" };

    setBusy(true);
    try {
      if (editingTask) {
        await coreApi.updateAutomationTask({
          id: editingTask.id,
          name: name.trim(),
          description: description.trim(),
          enabled,
          trigger,
          action,
        });
        pushToast({ tone: "success", title: `Updated task "${name.trim()}"` });
      } else {
        await coreApi.createAutomationTask({
          name: name.trim(),
          description: description.trim(),
          enabled,
          trigger,
          action,
        });
        pushToast({ tone: "success", title: `Created task "${name.trim()}"` });
      }
      setEditorOpen(false);
      await loadData();
    } catch (err) {
      pushToast({
        tone: "danger",
        title: "Failed to save automation task",
        detail: normalizeNexusError(err).message,
      });
    } finally {
      setBusy(false);
    }
  };

  const handleToggleEnabled = async (task: AutomationTask, next: boolean) => {
    try {
      await coreApi.updateAutomationTask({
        id: task.id,
        name: null,
        description: null,
        enabled: next,
        trigger: null,
        action: null,
      });
      await loadData();
    } catch (err) {
      pushToast({
        tone: "danger",
        title: "Failed to toggle task",
        detail: normalizeNexusError(err).message,
      });
    }
  };

  const executeRunNow = async (task: AutomationTask) => {
    setBusy(true);
    try {
      const record = await coreApi.runAutomationTaskNow(task.id);
      setSelectedRun(record);
      setRunDrawerOpen(true);
      setConfirmRun(null);
      pushToast({
        tone: record.status === "succeeded" ? "success" : "warning",
        title: `Executed "${task.name}"`,
        detail: record.summary,
      });
      await loadData();
    } catch (err) {
      pushToast({
        tone: "danger",
        title: `Failed to run "${task.name}"`,
        detail: normalizeNexusError(err).message,
      });
    } finally {
      setBusy(false);
    }
  };

  const executeDelete = async () => {
    if (!confirmDelete) return;
    setBusy(true);
    try {
      await coreApi.deleteAutomationTask(confirmDelete.id);
      pushToast({
        tone: "success",
        title: `Deleted task "${confirmDelete.name}"`,
      });
      setConfirmDelete(null);
      await loadData();
    } catch (err) {
      pushToast({
        tone: "danger",
        title: "Failed to delete task",
        detail: normalizeNexusError(err).message,
      });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-4">
      {error && (
        <ErrorBanner
          title="Automation Error"
          message={error}
          onRetry={loadData}
        />
      )}

      {/* Header Controls */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <SegmentedControl
          ariaLabel="Automation Views"
          value={tab}
          onChange={setTab}
          options={[
            { value: "tasks", label: "Tasks & Scripts", count: tasks.length },
            { value: "history", label: "Run History", count: runs.length },
          ]}
        />

        <div className="flex items-center gap-2">
          <Button
            size="sm"
            variant="secondary"
            loading={loading}
            iconLeft={<RefreshCw className="h-3.5 w-3.5" />}
            onClick={() => void loadData()}
          >
            Refresh
          </Button>
          <Button
            size="sm"
            variant="primary"
            disabled={!isDesktopRuntime}
            iconLeft={<Plus className="h-3.5 w-3.5" />}
            onClick={openCreateModal}
          >
            New Task
          </Button>
        </div>
      </div>

      {/* Tasks List */}
      {tab === "tasks" && (
        <>
          {tasks.length === 0 ? (
            <EmptyState
              icon={<Workflow className="h-8 w-8" />}
              title={
                !isDesktopRuntime
                  ? "Automation Center Requires Desktop Runtime"
                  : "No automation tasks configured yet"
              }
              description="Create explicit, inspectable maintenance tasks for health checks, safe cache cleanup, service restarts, or approved commands."
              action={
                isDesktopRuntime && (
                  <Button
                    size="sm"
                    variant="primary"
                    iconLeft={<Plus className="h-3.5 w-3.5" />}
                    onClick={openCreateModal}
                  >
                    Create First Task
                  </Button>
                )
              }
            />
          ) : (
            <div className="space-y-2.5">
              {tasks.map((task) => (
                <Panel
                  key={task.id}
                  className="flex flex-wrap items-center justify-between gap-4 p-4"
                >
                  <div className="min-w-0 flex-1 space-y-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-semibold text-ink-primary">
                        {task.name}
                      </span>
                      <Badge tone="neutral">
                        <Clock className="h-3 w-3" />
                        {formatTrigger(task.trigger)}
                      </Badge>
                      {task.requiresElevation && (
                        <Badge tone="warning">
                          <Lock className="h-2.5 w-2.5" />
                          Elevated
                        </Badge>
                      )}
                      {task.lastStatus && (
                        <Badge tone={statusTone(task.lastStatus)} dot>
                          {task.lastStatus}
                        </Badge>
                      )}
                    </div>
                    {task.description && (
                      <p className="text-[12px] text-ink-secondary">
                        {task.description}
                      </p>
                    )}
                    <p className="font-mono text-[11px] text-ink-tertiary">
                      Action: {formatAction(task.action)}
                      {task.lastRunAtMs
                        ? ` · Last run ${formatTimestamp(task.lastRunAtMs)}`
                        : ""}
                    </p>
                  </div>

                  <div className="flex shrink-0 items-center gap-2">
                    <Switch
                      checked={task.enabled}
                      onChange={(next) => void handleToggleEnabled(task, next)}
                      aria-label={`Toggle ${task.name}`}
                    />
                    <Button
                      size="sm"
                      variant="secondary"
                      loading={busy}
                      iconLeft={<Play className="h-3.5 w-3.5" />}
                      onClick={() => {
                        if (task.requiresElevation) setConfirmRun(task);
                        else void executeRunNow(task);
                      }}
                    >
                      Run Now
                    </Button>
                    <IconButton
                      label={`Edit ${task.name}`}
                      size="sm"
                      onClick={() => openEditModal(task)}
                    >
                      <Edit3 className="h-3.5 w-3.5" />
                    </IconButton>
                    <IconButton
                      label={`Delete ${task.name}`}
                      size="sm"
                      variant="danger-ghost"
                      onClick={() => setConfirmDelete(task)}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </IconButton>
                  </div>
                </Panel>
              ))}
            </div>
          )}
        </>
      )}

      {/* Run History Table */}
      {tab === "history" && (
        <>
          {runs.length === 0 ? (
            <EmptyState
              icon={<ScrollText className="h-8 w-8" />}
              title="No automation runs recorded"
              description="Execution logs, exit status, and durations will appear here whenever a task runs."
            />
          ) : (
            <Panel padded={false} className="overflow-hidden">
              <div className="divide-y divide-border-subtle">
                {runs.map((run) => {
                  const dur =
                    run.finishedAtMs !== null
                      ? run.finishedAtMs - run.startedAtMs
                      : null;
                  return (
                    <button
                      key={run.id}
                      type="button"
                      onClick={() => {
                        setSelectedRun(run);
                        setRunDrawerOpen(true);
                      }}
                      className="flex w-full items-center justify-between gap-4 px-4 py-3 text-left transition-colors hover:bg-elevated"
                    >
                      <div className="min-w-0">
                        <div className="flex items-center gap-2">
                          <span className="font-medium text-ink-primary">
                            {run.taskName}
                          </span>
                          <Badge tone={statusTone(run.status)} dot>
                            {run.status}
                          </Badge>
                        </div>
                        <p className="mt-0.5 truncate text-[12px] text-ink-secondary">
                          {run.summary}
                        </p>
                      </div>
                      <div className="shrink-0 text-right font-mono text-[11px] text-ink-tertiary tabular">
                        <p>{formatTimestamp(run.startedAtMs)}</p>
                        <p>{formatDurationMs(dur)}</p>
                      </div>
                    </button>
                  );
                })}
              </div>
            </Panel>
          )}
        </>
      )}

      {/* Create / Edit Task Modal */}
      {editorOpen && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center p-4"
          role="dialog"
          aria-modal="true"
          aria-label={editingTask ? "Edit Automation Task" : "New Automation Task"}
        >
          <div
            className="fixed inset-0 bg-scrim"
            onClick={() => setEditorOpen(false)}
          />
          <form
            onSubmit={(e) => void handleSaveTask(e)}
            className="nexus-animate-modal relative z-10 w-[500px] max-w-[calc(100vw-32px)] overflow-hidden rounded-panel border border-border-strong bg-popover shadow-modal"
          >
            <div className="flex items-center justify-between border-b border-border-subtle px-5 py-3.5">
              <h2 className="text-[15px] font-semibold text-ink-primary">
                {editingTask ? "Edit Task" : "Create Automation Task"}
              </h2>
              <IconButton
                label="Close editor"
                size="sm"
                onClick={() => setEditorOpen(false)}
              >
                <X className="h-4 w-4" />
              </IconButton>
            </div>

            <div className="space-y-3.5 px-5 py-4">
              <div>
                <label className="mb-1 block text-[12px] font-medium text-ink-secondary">
                  Task Name
                </label>
                <Input
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  placeholder="e.g. Weekly Safe Cache Cleanup"
                  required
                />
              </div>

              <div>
                <label className="mb-1 block text-[12px] font-medium text-ink-secondary">
                  Description
                </label>
                <Input
                  value={description}
                  onChange={(e) => setDescription(e.target.value)}
                  placeholder="Short description of what this task performs"
                />
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="mb-1 block text-[12px] font-medium text-ink-secondary">
                    Trigger
                  </label>
                  <Select
                    value={triggerType}
                    onChange={(v) =>
                      setTriggerType(v as AutomationTrigger["type"])
                    }
                    className="w-full"
                    options={[
                      { value: "manual", label: "Manual Only" },
                      { value: "interval", label: "Interval (Minutes)" },
                      { value: "schedule", label: "Cron Schedule" },
                      { value: "startup", label: "On Startup" },
                    ]}
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[12px] font-medium text-ink-secondary">
                    Action
                  </label>
                  <Select
                    value={actionType}
                    onChange={(v) =>
                      setActionType(v as AutomationAction["type"])
                    }
                    className="w-full"
                    options={[
                      { value: "runHealthCheck", label: "System Health Check" },
                      { value: "refreshPackages", label: "Refresh Packages" },
                      { value: "cleanupSafeCaches", label: "Cleanup Safe Caches" },
                      { value: "restartService", label: "Restart Service" },
                      {
                        value: "runApprovedCommand",
                        label: "Approved Command",
                        disabled: !settings.security.allowCustomAutomationCommands,
                      },
                    ]}
                  />
                </div>
              </div>

              {triggerType === "interval" && (
                <div>
                  <label className="mb-1 block text-[12px] font-medium text-ink-secondary">
                    Every N Minutes
                  </label>
                  <Input
                    type="number"
                    min={1}
                    mono
                    value={intervalMins}
                    onChange={(e) => setIntervalMins(e.target.value)}
                  />
                </div>
              )}

              {triggerType === "schedule" && (
                <div>
                  <label className="mb-1 block text-[12px] font-medium text-ink-secondary">
                    Cron Expression
                  </label>
                  <Input
                    mono
                    value={cronExpr}
                    onChange={(e) => setCronExpr(e.target.value)}
                    placeholder="0 4 * * *"
                  />
                </div>
              )}

              {actionType === "restartService" && (
                <div className="grid grid-cols-3 gap-2">
                  <div className="col-span-2">
                    <label className="mb-1 block text-[12px] font-medium text-ink-secondary">
                      Service Unit Name
                    </label>
                    <Input
                      mono
                      value={serviceName}
                      onChange={(e) => setServiceName(e.target.value)}
                      placeholder="docker.service"
                      required
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-[12px] font-medium text-ink-secondary">
                      Scope
                    </label>
                    <Select
                      value={serviceScope}
                      onChange={setServiceScope}
                      className="w-full"
                      options={[
                        { value: "system", label: "System" },
                        { value: "user", label: "User" },
                      ]}
                    />
                  </div>
                </div>
              )}

              {actionType === "runApprovedCommand" && (
                <div className="space-y-2">
                  <div>
                    <label className="mb-1 block text-[12px] font-medium text-ink-secondary">
                      Program Binary
                    </label>
                    <Input
                      mono
                      value={cmdProgram}
                      onChange={(e) => setCmdProgram(e.target.value)}
                      placeholder="e.g. /usr/bin/rsync"
                      required
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-[12px] font-medium text-ink-secondary">
                      Arguments (space-separated)
                    </label>
                    <Input
                      mono
                      value={cmdArgs}
                      onChange={(e) => setCmdArgs(e.target.value)}
                      placeholder="--version"
                    />
                  </div>
                </div>
              )}

              <Switch
                checked={enabled}
                onChange={setEnabled}
                label="Task enabled"
              />
            </div>

            <div className="flex justify-end gap-2 border-t border-border-subtle bg-elevated/40 px-5 py-3">
              <Button variant="secondary" onClick={() => setEditorOpen(false)}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" loading={busy}>
                {editingTask ? "Save Changes" : "Create Task"}
              </Button>
            </div>
          </form>
        </div>
      )}

      {/* Execution Log Drawer */}
      <DetailDrawer
        open={runDrawerOpen && selectedRun !== null}
        onClose={() => setRunDrawerOpen(false)}
        title={selectedRun?.taskName ?? ""}
        subtitle={
          selectedRun ? formatTimestamp(selectedRun.startedAtMs) : undefined
        }
        badges={
          selectedRun && (
            <Badge tone={statusTone(selectedRun.status)} dot>
              {selectedRun.status}
            </Badge>
          )
        }
      >
        {selectedRun && (
          <>
            <KeyValueGrid
              columns={2}
              items={[
                {
                  label: "Started",
                  value: formatTimestamp(selectedRun.startedAtMs),
                  mono: true,
                },
                {
                  label: "Duration",
                  value:
                    selectedRun.finishedAtMs !== null
                      ? formatDurationMs(
                          selectedRun.finishedAtMs - selectedRun.startedAtMs,
                        )
                      : "Running…",
                  mono: true,
                },
              ]}
            />
            <div className="space-y-1.5">
              <p className="text-[11px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary">
                Summary
              </p>
              <p className="text-[13px] text-ink-primary">
                {selectedRun.summary}
              </p>
            </div>
            <div className="space-y-1.5">
              <p className="text-[11px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary">
                Execution Output Log
              </p>
              <pre className="max-h-96 overflow-auto rounded-control border border-border-subtle bg-inset p-3 font-mono text-[11px] leading-[17px] text-ink-secondary whitespace-pre-wrap break-words">
                {selectedRun.outputLog || "(no output produced)"}
              </pre>
            </div>
          </>
        )}
      </DetailDrawer>

      {/* Confirm Delete */}
      <ConfirmPlanModal
        open={confirmDelete !== null}
        onClose={() => setConfirmDelete(null)}
        onConfirm={() => void executeDelete()}
        title={`Delete task "${confirmDelete?.name ?? ""}"?`}
        description="Removes this automation task definition. Past run history records remain audited."
        riskLevel="caution"
        confirmLabel="Delete Task"
        confirmVariant="danger"
        busy={busy}
      />

      {/* Confirm Elevated Run */}
      <ConfirmPlanModal
        open={confirmRun !== null}
        onClose={() => setConfirmRun(null)}
        onConfirm={() => {
          if (confirmRun) void executeRunNow(confirmRun);
        }}
        title={`Run "${confirmRun?.name ?? ""}" Now?`}
        description={confirmRun ? formatAction(confirmRun.action) : undefined}
        riskLevel="caution"
        requiresElevation={confirmRun?.requiresElevation}
        confirmLabel="Authenticate & Run"
        confirmVariant="primary"
        busy={busy}
      />
    </div>
  );
}

export default AutomationView;
