import { useCallback, useEffect, useState } from "react";
import {
  Check,
  Copy,
  Send,
  Settings,
  ShieldCheck,
  Sparkles,
  Trash2,
} from "lucide-react";
import type {
  AiActionSuggestion,
  AiChatMessage,
  AiContextScope,
  AiStatus,
} from "@/types";
import { coreApi, normalizeNexusError } from "@/lib/tauri";
import { formatTimeShort } from "@/lib/format";
import { useApp } from "@/context/AppContext";
import {
  Badge,
  Button,
  EmptyState,
  ErrorBanner,
  Input,
  Panel,
  Select,
  useToast,
} from "@/design-system";

const SESSION_ID = "default";

const QUICK_PROMPTS: Array<{
  label: string;
  prompt: string;
  scope: AiContextScope;
}> = [
  {
    label: "Explain CPU & Memory usage",
    prompt: "Review my current CPU and memory utilization and highlight anything unusual.",
    scope: "metricsSnapshot",
  },
  {
    label: "Analyze failing services",
    prompt: "Check for any degraded or failing systemd services and suggest diagnostic commands.",
    scope: "serviceIssues",
  },
  {
    label: "Storage & cleanup guidance",
    prompt: "Summarize my storage breakdown and explain which caches are safest to clean.",
    scope: "storageSummary",
  },
  {
    label: "Host environment summary",
    prompt: "Summarize this Linux system configuration and detected package managers.",
    scope: "hostSummary",
  },
];

function SuggestionCard({ suggestion }: { suggestion: AiActionSuggestion }) {
  const [copied, setCopied] = useState(false);

  const handleCopy = async () => {
    if (!suggestion.commandPreview) return;
    try {
      await navigator.clipboard.writeText(suggestion.commandPreview);
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      // Clipboard unavailable
    }
  };

  return (
    <div className="rounded-control border border-border-default bg-surface p-3 space-y-2">
      <div className="flex items-center justify-between gap-2">
        <span className="text-[12px] font-semibold text-ink-primary">
          {suggestion.label}
        </span>
        <Badge tone="neutral">{suggestion.module}</Badge>
      </div>
      <p className="text-[12px] text-ink-secondary">{suggestion.description}</p>
      {suggestion.commandPreview && (
        <div className="space-y-1.5">
          <div className="flex items-center justify-between text-[10px] text-ink-tertiary">
            <span className="uppercase tracking-[0.04em] font-semibold">
              Inspectable Command (Copy-only — Never Auto-Executed)
            </span>
            <button
              type="button"
              onClick={() => void handleCopy()}
              className="inline-flex items-center gap-1 text-ink-secondary hover:text-ink-primary"
            >
              {copied ? (
                <>
                  <Check className="h-3 w-3 text-status-success" />
                  Copied
                </>
              ) : (
                <>
                  <Copy className="h-3 w-3" />
                  Copy Command
                </>
              )}
            </button>
          </div>
          <pre className="overflow-x-auto rounded-control border border-border-subtle bg-inset p-2 font-mono text-[11px] text-ink-primary">
            {suggestion.commandPreview}
          </pre>
        </div>
      )}
    </div>
  );
}

export function AssistantView() {
  const { isDesktopRuntime, settings, navigate } = useApp();
  const { pushToast } = useToast();

  const [status, setStatus] = useState<AiStatus | null>(null);
  const [messages, setMessages] = useState<AiChatMessage[]>([]);
  const [prompt, setPrompt] = useState("");
  const [contextScope, setContextScope] = useState<AiContextScope>("none");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const isConfigured = settings.ai.enabled && settings.ai.provider !== "disabled";

  const loadAi = useCallback(async () => {
    if (!isDesktopRuntime) return;
    try {
      const [st, msgs] = await Promise.all([
        coreApi.getAiStatus(),
        coreApi.aiListMessages(SESSION_ID).catch(() => [] as AiChatMessage[]),
      ]);
      setStatus(st);
      setMessages(msgs);
    } catch (err) {
      setError(normalizeNexusError(err).message);
    }
  }, [isDesktopRuntime]);

  useEffect(() => {
    void loadAi();
  }, [loadAi, settings.ai.enabled, settings.ai.provider, settings.ai.model]);

  const sendPrompt = async (text: string, scope: AiContextScope) => {
    if (!text.trim() || !isDesktopRuntime) return;
    setSending(true);
    setError(null);
    try {
      const res = await coreApi.aiSendMessage({
        sessionId: SESSION_ID,
        prompt: text.trim(),
        contextScope: scope,
      });
      setMessages((prev) => [...prev, res.userMessage, res.assistantMessage]);
      setPrompt("");
    } catch (err) {
      setError(normalizeNexusError(err).message);
    } finally {
      setSending(false);
    }
  };

  const handleClear = async () => {
    if (!isDesktopRuntime) return;
    try {
      await coreApi.aiClearSession(SESSION_ID);
      setMessages([]);
      pushToast({ tone: "info", title: "Cleared conversation history" });
    } catch (err) {
      pushToast({
        tone: "danger",
        title: "Failed to clear chat",
        detail: normalizeNexusError(err).message,
      });
    }
  };

  if (!isConfigured) {
    return (
      <div className="mx-auto max-w-2xl py-6">
        <EmptyState
          icon={<Sparkles className="h-8 w-8" />}
          title="Optional Local-First AI Assistant Is Disabled"
          description="NEXUS is engineered to work 100% locally and offline without any AI service. If you want conversational diagnostics, configure a local Ollama instance or an OpenAI-compatible API endpoint in Settings. Suggested commands are always copy-only and never auto-executed."
          action={
            <div className="flex flex-wrap items-center justify-center gap-2">
              <Button
                variant="primary"
                iconLeft={<Settings className="h-3.5 w-3.5" />}
                onClick={() => navigate("settings", { settingsTab: "ai" })}
              >
                Configure AI Provider
              </Button>
            </div>
          }
        />

        <div className="mt-4 grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Panel className="p-3.5 space-y-1">
            <p className="text-[13px] font-semibold text-ink-primary">
              Local-First (Ollama)
            </p>
            <p className="text-[12px] text-ink-secondary">
              Connects to localhost (e.g. http://127.0.0.1:11434) with zero cloud traffic.
            </p>
          </Panel>
          <Panel className="p-3.5 space-y-1">
            <p className="text-[13px] font-semibold text-ink-primary">
              Zero Auto-Execution Guarantee
            </p>
            <p className="text-[12px] text-ink-secondary">
              Any suggested shell command renders in an inspectable copy-only block.
            </p>
          </Panel>
        </div>
      </div>
    );
  }

  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-4">
      {error && <ErrorBanner title="AI Provider Error" message={error} />}

      {/* Provider Status Header */}
      <Panel className="flex flex-wrap items-center justify-between gap-3 py-3 px-4">
        <div className="flex flex-wrap items-center gap-2.5">
          <Badge tone={status?.reachable ? "success" : "warning"} dot>
            {status?.reachable ? "Provider Reachable" : "Provider Unchecked / Offline"}
          </Badge>
          <span className="font-mono text-[12px] text-ink-primary">
            {settings.ai.provider === "ollama" ? "Ollama" : "OpenAI-Compatible"} ·{" "}
            {settings.ai.model}
          </span>
          <Badge tone="info">
            <ShieldCheck className="h-3 w-3" />
            Commands Never Auto-Execute
          </Badge>
        </div>
        <div className="flex items-center gap-2">
          <Button
            size="sm"
            variant="ghost"
            iconLeft={<Settings className="h-3.5 w-3.5" />}
            onClick={() => navigate("settings", { settingsTab: "ai" })}
          >
            Configure
          </Button>
          <Button
            size="sm"
            variant="ghost"
            iconLeft={<Trash2 className="h-3.5 w-3.5" />}
            onClick={() => void handleClear()}
            disabled={messages.length === 0}
          >
            Clear
          </Button>
        </div>
      </Panel>

      {/* Quick Context Helpers */}
      <div className="flex flex-wrap items-center gap-2">
        {QUICK_PROMPTS.map((q) => (
          <button
            key={q.label}
            type="button"
            disabled={sending || !isDesktopRuntime}
            onClick={() => {
              setContextScope(q.scope);
              void sendPrompt(q.prompt, q.scope);
            }}
            className="rounded-control border border-border-default bg-surface px-2.5 py-1.5 text-[12px] text-ink-secondary transition-colors hover:border-border-strong hover:bg-elevated hover:text-ink-primary disabled:opacity-50"
          >
            {q.label}
          </button>
        ))}
      </div>

      {/* Chat Thread */}
      <Panel className="min-h-[340px] max-h-[55vh] overflow-y-auto space-y-4">
        {messages.length === 0 ? (
          <div className="flex h-[260px] flex-col items-center justify-center text-center">
            <Sparkles className="mb-2 h-6 w-6 text-ink-tertiary" />
            <p className="text-[13px] font-medium text-ink-primary">
              Ask a Linux diagnostic question
            </p>
            <p className="mt-1 max-w-md text-[12px] text-ink-secondary">
              Choose an optional telemetry scope below to attach structured local context to your prompt.
            </p>
          </div>
        ) : (
          messages.map((msg) => (
            <div
              key={msg.id}
              className={`space-y-2 ${
                msg.role === "user"
                  ? "ml-auto max-w-[85%] rounded-card border border-accent-border bg-accent-muted p-3"
                  : "max-w-[92%] rounded-card border border-border-subtle bg-elevated/60 p-3.5"
              }`}
            >
              <div className="flex items-center justify-between gap-2 text-[11px] text-ink-tertiary">
                <span className="font-semibold uppercase tracking-[0.04em]">
                  {msg.role === "user" ? "You" : "Assistant"}
                </span>
                <span className="font-mono tabular">
                  {formatTimeShort(msg.createdAtMs)}
                </span>
              </div>
              <p className="whitespace-pre-wrap text-[13px] leading-5 text-ink-primary">
                {msg.content}
              </p>
              {msg.suggestions.length > 0 && (
                <div className="space-y-2 pt-1">
                  {msg.suggestions.map((s, idx) => (
                    <SuggestionCard key={idx} suggestion={s} />
                  ))}
                </div>
              )}
            </div>
          ))
        )}
      </Panel>

      {/* Composer */}
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void sendPrompt(prompt, contextScope);
        }}
        className="flex flex-wrap items-center gap-2"
      >
        <Select
          aria-label="Diagnostic context scope"
          value={contextScope}
          onChange={(v) => setContextScope(v as AiContextScope)}
          options={[
            { value: "none", label: "Context: None" },
            { value: "hostSummary", label: "Context: Host Summary" },
            { value: "metricsSnapshot", label: "Context: Live Metrics" },
            { value: "storageSummary", label: "Context: Storage Summary" },
            { value: "serviceIssues", label: "Context: Service Issues" },
          ]}
        />
        <Input
          value={prompt}
          onChange={(e) => setPrompt(e.target.value)}
          placeholder="Ask about CPU spikes, failing systemd units, package conflicts…"
          className="flex-1 min-w-[220px]"
          disabled={sending}
        />
        <Button
          type="submit"
          variant="primary"
          loading={sending}
          disabled={!prompt.trim() || !isDesktopRuntime}
          iconLeft={<Send className="h-3.5 w-3.5" />}
        >
          Send
        </Button>
      </form>
    </div>
  );
}

export default AssistantView;
