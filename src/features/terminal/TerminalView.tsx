import { useCallback, useEffect, useRef, useState } from "react";
import { Terminal as XTerm, type ITheme } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { Copy, Eraser, Plus, Terminal as TerminalIcon, X } from "lucide-react";
import type {
  TerminalExitEvent,
  TerminalOutputEvent,
  TerminalSessionInfo,
} from "@/types";
import { coreApi, nexusEvents, normalizeNexusError } from "@/lib/tauri";
import { useApp } from "@/context/AppContext";
import { useTauriEvent } from "@/hooks/useTauriEvents";
import {
  Badge,
  Button,
  EmptyState,
  ErrorBanner,
  IconButton,
  useToast,
} from "@/design-system";

function buildXtermTheme(resolvedTheme: "dark" | "light"): ITheme {
  const styles =
    typeof window !== "undefined"
      ? getComputedStyle(document.documentElement)
      : null;
  const accentCursor =
    resolvedTheme === "dark"
      ? styles?.getPropertyValue("--accent-text").trim() || "#60A5FA"
      : styles?.getPropertyValue("--accent-solid").trim() || "#2563EB";

  if (resolvedTheme === "light") {
    return {
      background: "#FFFFFF",
      foreground: "#181A20",
      cursor: accentCursor,
      cursorAccent: "#FFFFFF",
      selectionBackground: "rgba(37, 99, 235, 0.18)",
      black: "#1E222A",
      brightBlack: "#616A78",
      red: "#B91C1C",
      brightRed: "#DC2626",
      green: "#047857",
      brightGreen: "#059669",
      yellow: "#B45309",
      brightYellow: "#D97706",
      blue: "#1D4ED8",
      brightBlue: "#2563EB",
      magenta: "#7E22CE",
      brightMagenta: "#9333EA",
      cyan: "#0369A1",
      brightCyan: "#0284C7",
      white: "#E5E7EB",
      brightWhite: "#111318",
    };
  }

  return {
    background: "#0A0B0E",
    foreground: "#E6E9EF",
    cursor: accentCursor,
    cursorAccent: "#0A0B0E",
    selectionBackground: "rgba(96, 165, 250, 0.25)",
    black: "#1D2026",
    brightBlack: "#646D7D",
    red: "#F87171",
    brightRed: "#FCA5A5",
    green: "#34D399",
    brightGreen: "#6EE7B7",
    yellow: "#FBBF24",
    brightYellow: "#FDE68A",
    blue: "#60A5FA",
    brightBlue: "#93C5FD",
    magenta: "#C084FC",
    brightMagenta: "#D8B4FE",
    cyan: "#38BDF8",
    brightCyan: "#7DD3FC",
    white: "#CBD5E1",
    brightWhite: "#F1F3F5",
  };
}

interface TabEntry {
  info: TerminalSessionInfo;
  exited: boolean;
  exitCode: number | null;
}

interface MountedTerminal {
  term: XTerm;
  fit: FitAddon;
  container: HTMLDivElement;
}

export function TerminalView() {
  const { isDesktopRuntime, resolvedTheme, settings } = useApp();
  const { pushToast } = useToast();

  const [tabs, setTabs] = useState<TabEntry[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [spawning, setSpawning] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const stageRef = useRef<HTMLDivElement>(null);
  const instancesRef = useRef<Map<string, MountedTerminal>>(new Map());
  const tabCounterRef = useRef(1);

  const fitSession = useCallback((sessionId: string) => {
    const entry = instancesRef.current.get(sessionId);
    if (!entry) return;
    try {
      entry.fit.fit();
      const { cols, rows } = entry.term;
      if (cols > 0 && rows > 0) {
        void coreApi
          .terminalResize({ sessionId, cols, rows })
          .catch(() => {});
      }
    } catch {
      // Container may not be visible yet
    }
  }, []);

  const mountTerminalDom = useCallback(
    (session: TerminalSessionInfo) => {
      if (!stageRef.current || instancesRef.current.has(session.sessionId)) {
        return;
      }

      const container = document.createElement("div");
      container.className = "h-full w-full";
      container.style.display = "none";
      stageRef.current.appendChild(container);

      const term = new XTerm({
        theme: buildXtermTheme(resolvedTheme),
        fontFamily:
          '"JetBrains Mono", "Fira Code", "Cascadia Mono", ui-monospace, monospace',
        fontSize: 13,
        lineHeight: 1.4,
        cursorBlink: true,
        allowProposedApi: false,
        scrollback: 5000,
      });
      const fit = new FitAddon();
      term.loadAddon(fit);
      term.open(container);

      term.onData((data) => {
        void coreApi
          .terminalWrite({ sessionId: session.sessionId, data })
          .catch(() => {});
      });

      instancesRef.current.set(session.sessionId, { term, fit, container });
    },
    [resolvedTheme],
  );

  const spawnTab = useCallback(async () => {
    if (!isDesktopRuntime) return;
    setSpawning(true);
    setError(null);
    try {
      const idx = tabCounterRef.current++;
      const info = await coreApi.terminalSpawn({
        title: `Shell ${idx}`,
        cwd: null,
        shell: null,
        cols: 100,
        rows: 28,
      });
      mountTerminalDom(info);
      setTabs((prev) => [
        ...prev,
        { info, exited: !info.alive, exitCode: null },
      ]);
      setActiveId(info.sessionId);
    } catch (err) {
      setError(normalizeNexusError(err).message);
    } finally {
      setSpawning(false);
    }
  }, [isDesktopRuntime, mountTerminalDom]);

  // Initial load: reconnect to existing sessions or spawn first shell
  useEffect(() => {
    if (!isDesktopRuntime) return;
    let cancelled = false;

    coreApi
      .terminalListSessions()
      .then((existing) => {
        if (cancelled) return;
        const alive = existing.filter((s) => s.alive);
        if (alive.length > 0) {
          alive.forEach((s) => mountTerminalDom(s));
          setTabs(
            alive.map((s) => ({ info: s, exited: false, exitCode: null })),
          );
          setActiveId(alive[0]?.sessionId ?? null);
          tabCounterRef.current = alive.length + 1;
        } else {
          void spawnTab();
        }
      })
      .catch(() => {
        if (!cancelled) void spawnTab();
      });

    return () => {
      cancelled = true;
    };
  }, [isDesktopRuntime, mountTerminalDom, spawnTab]);

  // Show only the active terminal container & focus/fit it
  useEffect(() => {
    for (const [sid, inst] of instancesRef.current.entries()) {
      const visible = sid === activeId;
      inst.container.style.display = visible ? "block" : "none";
      if (visible) {
        requestAnimationFrame(() => {
          fitSession(sid);
          inst.term.focus();
        });
      }
    }
  }, [activeId, fitSession]);

  // Synchronize xterm theme dynamically when Dark/Light or Accent changes
  useEffect(() => {
    const nextTheme = buildXtermTheme(resolvedTheme);
    for (const inst of instancesRef.current.values()) {
      inst.term.options.theme = nextTheme;
    }
  }, [resolvedTheme, settings.accent]);

  // ResizeObserver auto-fit
  useEffect(() => {
    const el = stageRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      if (activeId) fitSession(activeId);
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [activeId, fitSession]);

  // Stream PTY output & exit events
  useTauriEvent<TerminalOutputEvent>(
    nexusEvents.onTerminalOutput,
    useCallback((event) => {
      const inst = instancesRef.current.get(event.sessionId);
      if (inst) {
        inst.term.write(event.data);
      }
    }, []),
  );

  useTauriEvent<TerminalExitEvent>(
    nexusEvents.onTerminalExit,
    useCallback((event) => {
      const inst = instancesRef.current.get(event.sessionId);
      if (inst) {
        inst.term.writeln(
          `\r\n[Process exited with code ${event.exitCode ?? 0}]`,
        );
      }
      setTabs((prev) =>
        prev.map((t) =>
          t.info.sessionId === event.sessionId
            ? { ...t, exited: true, exitCode: event.exitCode }
            : t,
        ),
      );
    }, []),
  );

  // Dispose xterm instances cleanly on unmount
  useEffect(() => {
    const instances = instancesRef.current;
    return () => {
      for (const inst of instances.values()) {
        inst.term.dispose();
        inst.container.remove();
      }
      instances.clear();
    };
  }, []);

  const closeTab = async (sessionId: string) => {
    const inst = instancesRef.current.get(sessionId);
    if (inst) {
      inst.term.dispose();
      inst.container.remove();
      instancesRef.current.delete(sessionId);
    }
    void coreApi.terminalClose(sessionId).catch(() => {});
    setTabs((prev) => {
      const remaining = prev.filter((t) => t.info.sessionId !== sessionId);
      if (activeId === sessionId) {
        setActiveId(remaining[remaining.length - 1]?.info.sessionId ?? null);
      }
      return remaining;
    });
  };

  const handleClear = () => {
    if (!activeId) return;
    instancesRef.current.get(activeId)?.term.clear();
  };

  const handleCopySelection = async () => {
    if (!activeId) return;
    const text = instancesRef.current.get(activeId)?.term.getSelection();
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      pushToast({ tone: "info", title: "Copied selection to clipboard" });
    } catch {
      // Clipboard unavailable
    }
  };

  if (!isDesktopRuntime) {
    return (
      <div className="flex flex-1 items-center justify-center">
        <EmptyState
          icon={<TerminalIcon className="h-8 w-8" />}
          title="Integrated PTY Terminal Requires Desktop Runtime"
          description="NEXUS spawns real local login shells via Rust portable-pty. Launch NEXUS via Tauri to use interactive multi-tab terminal sessions."
        />
      </div>
    );
  }

  const activeTab = tabs.find((t) => t.info.sessionId === activeId) ?? null;

  return (
    <div className="flex h-full min-h-0 flex-col overflow-hidden rounded-card border border-border-default bg-surface">
      {error && (
        <div className="p-2">
          <ErrorBanner title="Terminal Error" message={error} />
        </div>
      )}

      {/* Multi-Tab Bar */}
      <div className="flex h-10 shrink-0 items-center justify-between gap-2 border-b border-border-subtle bg-elevated px-2">
        <div className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto">
          {tabs.map((tab) => {
            const isActive = tab.info.sessionId === activeId;
            return (
              <div
                key={tab.info.sessionId}
                role="tab"
                aria-selected={isActive}
                onClick={() => setActiveId(tab.info.sessionId)}
                className={`group flex h-7 max-w-[190px] cursor-pointer items-center gap-2 rounded-control border px-2.5 text-[12px] transition-colors ${
                  isActive
                    ? "border-border-default bg-surface text-ink-primary font-medium"
                    : "border-transparent text-ink-secondary hover:bg-surface/60 hover:text-ink-primary"
                }`}
              >
                <span
                  className={`h-1.5 w-1.5 shrink-0 rounded-pill ${
                    tab.exited ? "bg-ink-tertiary" : "bg-status-success"
                  }`}
                />
                <span className="truncate">{tab.info.title}</span>
                <button
                  type="button"
                  aria-label={`Close ${tab.info.title}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    void closeTab(tab.info.sessionId);
                  }}
                  className="ml-auto inline-flex h-4 w-4 shrink-0 items-center justify-center rounded text-ink-tertiary hover:bg-elevated hover:text-ink-primary"
                >
                  <X className="h-3 w-3" />
                </button>
              </div>
            );
          })}

          <IconButton
            label="New terminal tab"
            size="sm"
            disabled={spawning}
            onClick={() => void spawnTab()}
          >
            <Plus className="h-3.5 w-3.5" />
          </IconButton>
        </div>

        {/* Right Utility Controls */}
        <div className="flex shrink-0 items-center gap-1.5">
          {activeTab && (
            <Badge tone="neutral" mono className="hidden sm:inline-flex">
              {activeTab.info.shell.split("/").pop() ?? activeTab.info.shell}
            </Badge>
          )}
          <IconButton
            label="Copy terminal selection"
            size="sm"
            onClick={() => void handleCopySelection()}
            disabled={!activeId}
          >
            <Copy className="h-3.5 w-3.5" />
          </IconButton>
          <IconButton
            label="Clear terminal scrollback"
            size="sm"
            onClick={handleClear}
            disabled={!activeId}
          >
            <Eraser className="h-3.5 w-3.5" />
          </IconButton>
        </div>
      </div>

      {/* Terminal Stage */}
      <div
        className="relative min-h-0 flex-1 p-2"
        style={{
          backgroundColor: resolvedTheme === "light" ? "#FFFFFF" : "#0A0B0E",
        }}
      >
        <div ref={stageRef} className="h-full w-full" />
        {tabs.length === 0 && (
          <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 text-center">
            <p className="text-[13px] text-ink-secondary">
              No active terminal sessions.
            </p>
            <Button
              size="sm"
              variant="primary"
              loading={spawning}
              iconLeft={<Plus className="h-3.5 w-3.5" />}
              onClick={() => void spawnTab()}
            >
              Open New Shell
            </Button>
          </div>
        )}
      </div>
    </div>
  );
}

export default TerminalView;
