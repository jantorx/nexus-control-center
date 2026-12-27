import React, { useEffect, useRef } from "react";
import { X } from "lucide-react";
import { cn } from "@/lib/cn";
import { IconButton } from "./Button";

export interface DetailDrawerProps {
  open: boolean;
  onClose: () => void;
  title: string;
  subtitle?: string;
  icon?: React.ReactNode;
  badges?: React.ReactNode;
  headerActions?: React.ReactNode;
  footer?: React.ReactNode;
  widthClassName?: string;
  children: React.ReactNode;
}

export function DetailDrawer({
  open,
  onClose,
  title,
  subtitle,
  icon,
  badges,
  headerActions,
  footer,
  widthClassName = "w-full max-w-[440px]",
  children,
}: DetailDrawerProps) {
  const closeBtnRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) return;
    const prevFocused = document.activeElement as HTMLElement | null;
    closeBtnRef.current?.focus();

    const handleKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", handleKey);
    return () => {
      window.removeEventListener("keydown", handleKey);
      prevFocused?.focus?.();
    };
  }, [open, onClose]);

  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-40 flex justify-end"
      role="dialog"
      aria-modal="true"
      aria-label={title}
    >
      {/* Subtle Scrim */}
      <div
        className="fixed inset-0 bg-scrim/60 transition-opacity duration-panel"
        onClick={onClose}
        aria-hidden="true"
      />

      {/* Slide-over Drawer Panel */}
      <aside
        className={cn(
          "nexus-animate-drawer relative z-10 flex h-full flex-col border-l border-border-default bg-surface shadow-popover",
          widthClassName,
        )}
      >
        {/* Header */}
        <div className="shrink-0 border-b border-border-subtle px-5 py-4">
          <div className="flex items-start justify-between gap-3">
            <div className="flex min-w-0 items-start gap-3">
              {icon && <div className="shrink-0">{icon}</div>}
              <div className="min-w-0">
                <h2 className="truncate text-[15px] font-semibold leading-5 text-ink-primary">
                  {title}
                </h2>
                {subtitle && (
                  <p className="mt-0.5 truncate font-mono text-[11px] text-ink-tertiary">
                    {subtitle}
                  </p>
                )}
                {badges && (
                  <div className="mt-2 flex flex-wrap items-center gap-1.5">
                    {badges}
                  </div>
                )}
              </div>
            </div>
            <IconButton
              ref={closeBtnRef}
              label="Close detail inspector"
              size="sm"
              onClick={onClose}
            >
              <X className="h-4 w-4" />
            </IconButton>
          </div>
          {headerActions && (
            <div className="mt-3 flex flex-wrap items-center gap-2">
              {headerActions}
            </div>
          )}
        </div>

        {/* Scrollable Body */}
        <div className="flex-1 overflow-y-auto px-5 py-4 space-y-5">
          {children}
        </div>

        {/* Optional Footer */}
        {footer && (
          <div className="shrink-0 border-t border-border-subtle bg-elevated/40 px-5 py-3">
            {footer}
          </div>
        )}
      </aside>
    </div>
  );
}
