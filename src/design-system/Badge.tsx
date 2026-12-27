import React from "react";
import { cn } from "@/lib/cn";

export type BadgeTone =
  | "neutral"
  | "accent"
  | "success"
  | "warning"
  | "danger"
  | "info";

export interface BadgeProps extends React.HTMLAttributes<HTMLSpanElement> {
  tone?: BadgeTone;
  dot?: boolean;
  mono?: boolean;
}

const TONE_CLASSES: Record<BadgeTone, string> = {
  neutral:
    "bg-elevated text-ink-secondary border-border-subtle",
  accent:
    "bg-accent-muted text-accent-text border-accent-border",
  success:
    "bg-status-success-bg text-status-success border-status-success-border",
  warning:
    "bg-status-warning-bg text-status-warning border-status-warning-border",
  danger:
    "bg-status-danger-bg text-status-danger border-status-danger-border",
  info:
    "bg-status-info-bg text-status-info border-status-info-border",
};

const DOT_CLASSES: Record<BadgeTone, string> = {
  neutral: "bg-ink-tertiary",
  accent: "bg-accent-solid",
  success: "bg-status-success",
  warning: "bg-status-warning",
  danger: "bg-status-danger",
  info: "bg-status-info",
};

export function Badge({
  tone = "neutral",
  dot = false,
  mono = false,
  className,
  children,
  ...rest
}: BadgeProps) {
  return (
    <span
      className={cn(
        "inline-flex h-5 items-center gap-1.5 rounded-control border px-1.5 text-[11px] font-medium leading-[14px] tracking-[0.01em] whitespace-nowrap",
        TONE_CLASSES[tone],
        mono && "font-mono tabular",
        className,
      )}
      {...rest}
    >
      {dot && (
        <span
          className={cn("h-1.5 w-1.5 rounded-pill shrink-0", DOT_CLASSES[tone])}
          aria-hidden="true"
        />
      )}
      {children}
    </span>
  );
}
