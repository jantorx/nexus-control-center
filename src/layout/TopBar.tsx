import { Loader2, Moon, RefreshCw, Search, Sun } from "lucide-react";
import { NAV_BY_ID } from "@/lib/navigation";
import { useApp } from "@/context/AppContext";
import { IconButton } from "@/design-system";

export function TopBar() {
  const {
    activeModule,
    resolvedTheme,
    setTheme,
    setCommandPaletteOpen,
    triggerViewRefresh,
    activePkgOp,
    navigate,
  } = useApp();

  const currentNav = NAV_BY_ID[activeModule];

  return (
    <header className="flex h-12 shrink-0 items-center justify-between gap-3 border-b border-border-subtle bg-canvas px-4 lg:px-6">
      {/* Left: Active View Title */}
      <div className="flex min-w-0 items-center gap-2.5">
        <h1 className="truncate text-[15px] font-semibold tracking-[-0.015em] text-ink-primary">
          {currentNav.label}
        </h1>
        <span className="hidden truncate text-[12px] text-ink-tertiary xl:inline">
          · {currentNav.description}
        </span>
      </div>

      {/* Right: Command Palette Trigger, Background Ops Pill, Theme Toggle, Refresh */}
      <div className="flex shrink-0 items-center gap-2">
        {activePkgOp && !activePkgOp.finished && (
          <button
            type="button"
            onClick={() => navigate("packages")}
            className="inline-flex h-[30px] items-center gap-1.5 rounded-control border border-accent-border bg-accent-muted px-2.5 text-[12px] font-medium text-accent-text"
          >
            <Loader2 className="h-3.5 w-3.5 animate-spin shrink-0" />
            <span className="max-w-[160px] truncate">{activePkgOp.stage}</span>
            {activePkgOp.percent !== null && (
              <span className="font-mono text-[11px] tabular">
                {Math.round(activePkgOp.percent)}%
              </span>
            )}
          </button>
        )}

        <button
          type="button"
          onClick={() => setCommandPaletteOpen(true)}
          aria-label="Open Command Palette (Ctrl+K)"
          className="flex h-[30px] w-[200px] sm:w-[250px] items-center justify-between gap-2 rounded-control border border-border-default bg-inset px-2.5 text-[12px] text-ink-tertiary transition-colors duration-fast hover:border-border-strong hover:text-ink-secondary"
        >
          <span className="flex items-center gap-2 truncate">
            <Search className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
            <span className="truncate">Search apps, views, commands…</span>
          </span>
          <kbd className="shrink-0 rounded-control border border-border-subtle bg-elevated px-1.5 py-0.5 font-mono text-[10px] text-ink-tertiary">
            Ctrl K
          </kbd>
        </button>

        <IconButton
          label={
            resolvedTheme === "dark"
              ? "Switch to Light theme"
              : "Switch to Dark theme"
          }
          size="sm"
          onClick={() => setTheme(resolvedTheme === "dark" ? "light" : "dark")}
        >
          {resolvedTheme === "dark" ? (
            <Sun className="h-4 w-4" />
          ) : (
            <Moon className="h-4 w-4" />
          )}
        </IconButton>

        <IconButton
          label="Refresh current view (Ctrl+R)"
          size="sm"
          onClick={triggerViewRefresh}
        >
          <RefreshCw className="h-3.5 w-3.5" />
        </IconButton>
      </div>
    </header>
  );
}
