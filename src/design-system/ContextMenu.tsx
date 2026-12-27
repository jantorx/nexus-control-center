import React, { useEffect, useRef } from "react";
import { cn } from "@/lib/cn";

export interface ContextMenuItem {
  id: string;
  label: string;
  icon?: React.ReactNode;
  shortcut?: string;
  danger?: boolean;
  disabled?: boolean;
  separatorBefore?: boolean;
  onSelect: () => void;
}

export interface ContextMenuProps {
  open: boolean;
  x: number;
  y: number;
  items: ContextMenuItem[];
  onClose: () => void;
}

export function ContextMenu({
  open,
  x,
  y,
  items,
  onClose,
}: ContextMenuProps) {
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const handleOutside = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    const handleKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("mousedown", handleOutside);
    window.addEventListener("keydown", handleKey);
    window.addEventListener("scroll", onClose, true);
    return () => {
      window.removeEventListener("mousedown", handleOutside);
      window.removeEventListener("keydown", handleKey);
      window.removeEventListener("scroll", onClose, true);
    };
  }, [open, onClose]);

  if (!open || items.length === 0) return null;

  const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
  const vh = typeof window !== "undefined" ? window.innerHeight : 720;
  const clampedLeft = Math.min(x, Math.max(8, vw - 220));
  const clampedTop = Math.min(y, Math.max(8, vh - items.length * 34 - 24));

  return (
    <div
      ref={menuRef}
      role="menu"
      style={{ top: clampedTop, left: clampedLeft }}
      className="nexus-animate-modal fixed z-50 min-w-[196px] rounded-panel border border-border-default bg-popover p-1 shadow-popover"
    >
      {items.map((item) => (
        <React.Fragment key={item.id}>
          {item.separatorBefore && (
            <div className="my-1 h-px bg-border-subtle" role="separator" />
          )}
          <button
            type="button"
            role="menuitem"
            disabled={item.disabled}
            onClick={() => {
              item.onSelect();
              onClose();
            }}
            className={cn(
              "flex h-[30px] w-full items-center justify-between gap-3 rounded-control px-2.5 text-[12px] font-medium transition-colors duration-fast",
              "disabled:cursor-not-allowed disabled:opacity-40",
              item.danger
                ? "text-status-danger hover:bg-status-danger-bg"
                : "text-ink-primary hover:bg-elevated",
            )}
          >
            <span className="flex items-center gap-2 truncate">
              {item.icon && <span className="shrink-0">{item.icon}</span>}
              <span className="truncate">{item.label}</span>
            </span>
            {item.shortcut && (
              <kbd className="font-mono text-[10px] text-ink-tertiary">
                {item.shortcut}
              </kbd>
            )}
          </button>
        </React.Fragment>
      ))}
    </div>
  );
}
