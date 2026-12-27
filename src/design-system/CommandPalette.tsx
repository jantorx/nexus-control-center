import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowRight,
  CornerDownLeft,
  Moon,
  Palette,
  RefreshCw,
  Search,
  Sidebar as SidebarIcon,
  Sun,
} from "lucide-react";
import type { AccentColor } from "@/types";
import { cn } from "@/lib/cn";
import {
  ACCENT_PRESETS,
  NAV_ITEMS,
  type ModuleId,
} from "@/lib/navigation";

export interface PaletteEntityItem {
  id: string;
  group: "Installed Applications" | "Services" | "Processes";
  label: string;
  subtitle?: string;
  keywords?: string[];
  onSelect: () => void;
}

export interface CommandPaletteProps {
  open: boolean;
  onClose: () => void;
  onNavigate: (moduleId: ModuleId) => void;
  onSetTheme: (theme: "dark" | "light") => void;
  onSetAccent: (accent: AccentColor) => void;
  onToggleSidebar: () => void;
  onRefreshView: () => void;
  dynamicItems?: PaletteEntityItem[];
}

interface PaletteEntry {
  id: string;
  group: string;
  label: string;
  subtitle?: string;
  shortcut?: string;
  searchText: string;
  icon: React.ReactNode;
  onSelect: () => void;
}

export function CommandPalette({
  open,
  onClose,
  onNavigate,
  onSetTheme,
  onSetAccent,
  onToggleSidebar,
  onRefreshView,
  dynamicItems = [],
}: CommandPaletteProps) {
  const [query, setQuery] = useState("");
  const [activeIndex, setActiveIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (open) {
      setQuery("");
      setActiveIndex(0);
      setTimeout(() => inputRef.current?.focus(), 0);
    }
  }, [open]);

  const entries = useMemo<PaletteEntry[]>(() => {
    const navEntries: PaletteEntry[] = NAV_ITEMS.map((item) => ({
      id: `nav-${item.id}`,
      group: "Navigation",
      label: item.label,
      subtitle: item.description,
      shortcut: item.shortcut,
      searchText: `${item.label} ${item.shortLabel} ${item.description} ${item.aliases.join(" ")}`.toLowerCase(),
      icon: <ArrowRight className="h-3.5 w-3.5 text-ink-tertiary" />,
      onSelect: () => onNavigate(item.id),
    }));

    const actionEntries: PaletteEntry[] = [
      {
        id: "action-theme-dark",
        group: "Appearance & Actions",
        label: "Switch to Dark Theme",
        subtitle: "Apply NEXUS Dark studio palette",
        searchText: "dark theme night mode appearance",
        icon: <Moon className="h-3.5 w-3.5 text-ink-tertiary" />,
        onSelect: () => onSetTheme("dark"),
      },
      {
        id: "action-theme-light",
        group: "Appearance & Actions",
        label: "Switch to Light Theme",
        subtitle: "Apply NEXUS Light studio palette",
        searchText: "light theme day mode appearance",
        icon: <Sun className="h-3.5 w-3.5 text-ink-tertiary" />,
        onSelect: () => onSetTheme("light"),
      },
      ...ACCENT_PRESETS.map((preset) => ({
        id: `action-accent-${preset.id}`,
        group: "Appearance & Actions",
        label: `Accent Color: ${preset.label}`,
        subtitle: `Set interface accent to ${preset.label}`,
        searchText: `accent color theme ${preset.label} ${preset.id}`.toLowerCase(),
        icon: <Palette className="h-3.5 w-3.5 text-ink-tertiary" />,
        onSelect: () => onSetAccent(preset.id),
      })),
      {
        id: "action-toggle-sidebar",
        group: "Appearance & Actions",
        label: "Toggle Sidebar",
        shortcut: "Ctrl+B",
        searchText: "toggle collapse expand sidebar navigation",
        icon: <SidebarIcon className="h-3.5 w-3.5 text-ink-tertiary" />,
        onSelect: onToggleSidebar,
      },
      {
        id: "action-refresh",
        group: "Appearance & Actions",
        label: "Refresh Current View",
        shortcut: "Ctrl+R",
        searchText: "refresh reload current view rescan",
        icon: <RefreshCw className="h-3.5 w-3.5 text-ink-tertiary" />,
        onSelect: onRefreshView,
      },
    ];

    const entityEntries: PaletteEntry[] = dynamicItems.map((item) => ({
      id: item.id,
      group: item.group,
      label: item.label,
      subtitle: item.subtitle,
      searchText: `${item.label} ${item.subtitle ?? ""} ${(item.keywords ?? []).join(" ")}`.toLowerCase(),
      icon: <ArrowRight className="h-3.5 w-3.5 text-accent-text" />,
      onSelect: item.onSelect,
    }));

    return [...navEntries, ...entityEntries, ...actionEntries];
  }, [
    dynamicItems,
    onNavigate,
    onSetTheme,
    onSetAccent,
    onToggleSidebar,
    onRefreshView,
  ]);

  const filtered = useMemo(() => {
    const tokens = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
    if (tokens.length === 0) return entries.slice(0, 20);
    return entries
      .filter((entry) => tokens.every((t) => entry.searchText.includes(t)))
      .slice(0, 30);
  }, [entries, query]);

  useEffect(() => {
    setActiveIndex(0);
  }, [query]);

  if (!open) return null;

  const grouped = new Map<string, Array<{ entry: PaletteEntry; flatIdx: number }>>();
  filtered.forEach((entry, flatIdx) => {
    const list = grouped.get(entry.group) ?? [];
    list.push({ entry, flatIdx });
    grouped.set(entry.group, list);
  });

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onClose();
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      setActiveIndex((prev) =>
        filtered.length === 0 ? 0 : (prev + 1) % filtered.length,
      );
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActiveIndex((prev) =>
        filtered.length === 0
          ? 0
          : (prev - 1 + filtered.length) % filtered.length,
      );
    } else if (e.key === "Enter") {
      e.preventDefault();
      const target = filtered[activeIndex];
      if (target) {
        target.onSelect();
        onClose();
      }
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center pt-[14vh] px-4"
      role="dialog"
      aria-modal="true"
      aria-label="Command Palette"
      onKeyDown={handleKeyDown}
    >
      <div className="fixed inset-0 bg-scrim" onClick={onClose} aria-hidden="true" />

      <div className="nexus-animate-modal relative z-10 w-[560px] max-w-[calc(100vw-32px)] overflow-hidden rounded-panel border border-border-strong bg-popover shadow-modal">
        {/* Search Header */}
        <div className="flex h-11 items-center gap-2.5 border-b border-border-subtle px-3.5">
          <Search className="h-4 w-4 shrink-0 text-ink-tertiary" aria-hidden="true" />
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Jump to view, switch theme/accent, or search loaded apps…"
            aria-label="Command Palette Search"
            className="h-full flex-1 bg-transparent text-[13px] text-ink-primary placeholder:text-ink-tertiary focus:outline-none"
          />
          <kbd className="rounded-control border border-border-subtle bg-elevated px-1.5 py-0.5 font-mono text-[10px] text-ink-tertiary">
            Esc
          </kbd>
        </div>

        {/* Results */}
        <div
          role="listbox"
          aria-label="Command results"
          className="max-h-[360px] overflow-y-auto p-1.5"
        >
          {filtered.length === 0 ? (
            <div className="px-3 py-8 text-center text-[12px] text-ink-tertiary">
              No matching views, actions, or entities for &ldquo;{query}&rdquo;
            </div>
          ) : (
            Array.from(grouped.entries()).map(([groupName, groupItems]) => (
              <div key={groupName} className="mb-1.5 last:mb-0">
                <p className="px-2.5 py-1 text-[10px] font-semibold uppercase tracking-[0.05em] text-ink-tertiary">
                  {groupName}
                </p>
                {groupItems.map(({ entry, flatIdx }) => {
                  const isActive = flatIdx === activeIndex;
                  return (
                    <button
                      key={entry.id}
                      type="button"
                      role="option"
                      aria-selected={isActive}
                      onMouseEnter={() => setActiveIndex(flatIdx)}
                      onClick={() => {
                        entry.onSelect();
                        onClose();
                      }}
                      className={cn(
                        "flex w-full items-center justify-between gap-3 rounded-control px-2.5 py-2 text-left transition-colors duration-fast",
                        isActive
                          ? "bg-accent-muted text-ink-primary"
                          : "text-ink-secondary hover:bg-elevated hover:text-ink-primary",
                      )}
                    >
                      <div className="flex min-w-0 items-center gap-2.5">
                        <span className="shrink-0">{entry.icon}</span>
                        <div className="min-w-0">
                          <span className="block truncate text-[13px] font-medium text-ink-primary">
                            {entry.label}
                          </span>
                          {entry.subtitle && (
                            <span className="block truncate text-[11px] text-ink-tertiary">
                              {entry.subtitle}
                            </span>
                          )}
                        </div>
                      </div>
                      {entry.shortcut ? (
                        <kbd className="shrink-0 rounded-control border border-border-subtle bg-elevated px-1.5 py-0.5 font-mono text-[10px] text-ink-tertiary">
                          {entry.shortcut}
                        </kbd>
                      ) : isActive ? (
                        <CornerDownLeft className="h-3.5 w-3.5 shrink-0 text-ink-tertiary" />
                      ) : null}
                    </button>
                  );
                })}
              </div>
            ))
          )}
        </div>

        {/* Footer Hints */}
        <div className="flex items-center justify-between border-t border-border-subtle bg-elevated/40 px-3.5 py-1.5 text-[11px] text-ink-tertiary">
          <div className="flex items-center gap-3">
            <span>↑↓ navigate</span>
            <span>↵ select</span>
            <span>esc close</span>
          </div>
          <span className="font-mono tabular">{filtered.length} results</span>
        </div>
      </div>
    </div>
  );
}
