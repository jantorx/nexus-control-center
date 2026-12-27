import React from "react";
import { cn } from "@/lib/cn";

export interface PanelProps extends React.HTMLAttributes<HTMLDivElement> {
  padded?: boolean;
}

export function Panel({
  padded = true,
  className,
  children,
  ...rest
}: PanelProps) {
  return (
    <div
      className={cn(
        "rounded-card border border-border-default bg-surface",
        padded && "p-4",
        className,
      )}
      {...rest}
    >
      {children}
    </div>
  );
}

export interface PanelHeaderProps {
  title: string;
  subtitle?: string;
  actions?: React.ReactNode;
  className?: string;
}

export function PanelHeader({
  title,
  subtitle,
  actions,
  className,
}: PanelHeaderProps) {
  return (
    <div
      className={cn(
        "flex items-center justify-between gap-3 border-b border-border-subtle pb-3 mb-3",
        className,
      )}
    >
      <div className="min-w-0">
        <h2 className="truncate text-[14px] font-semibold leading-5 tracking-[-0.01em] text-ink-primary">
          {title}
        </h2>
        {subtitle && (
          <p className="mt-0.5 truncate text-[12px] text-ink-secondary">
            {subtitle}
          </p>
        )}
      </div>
      {actions && (
        <div className="flex shrink-0 items-center gap-2">{actions}</div>
      )}
    </div>
  );
}

export interface SectionHeaderProps {
  title: string;
  description?: string;
  meta?: React.ReactNode;
  actions?: React.ReactNode;
  className?: string;
}

export function SectionHeader({
  title,
  description,
  meta,
  actions,
  className,
}: SectionHeaderProps) {
  return (
    <div
      className={cn(
        "flex flex-wrap items-center justify-between gap-3",
        className,
      )}
    >
      <div className="min-w-0">
        <div className="flex items-center gap-2.5">
          <h2 className="text-[14px] font-semibold leading-5 tracking-[-0.01em] text-ink-primary">
            {title}
          </h2>
          {meta}
        </div>
        {description && (
          <p className="mt-0.5 text-[12px] text-ink-secondary">{description}</p>
        )}
      </div>
      {actions && (
        <div className="flex shrink-0 items-center gap-2">{actions}</div>
      )}
    </div>
  );
}

export interface MetricTileProps {
  label: string;
  value: string;
  sublabel?: string;
  rightSlot?: React.ReactNode;
  footer?: React.ReactNode;
  className?: string;
}

export function MetricTile({
  label,
  value,
  sublabel,
  rightSlot,
  footer,
  className,
}: MetricTileProps) {
  return (
    <div
      className={cn(
        "flex flex-col justify-between rounded-card border border-border-default bg-surface p-3",
        className,
      )}
    >
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <p className="text-[11px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary">
            {label}
          </p>
          <p className="mt-1 font-mono text-[22px] font-semibold leading-[26px] tracking-[-0.02em] text-ink-primary tabular">
            {value}
          </p>
          {sublabel && (
            <p className="mt-1 truncate text-[12px] text-ink-secondary tabular">
              {sublabel}
            </p>
          )}
        </div>
        {rightSlot && <div className="shrink-0">{rightSlot}</div>}
      </div>
      {footer && (
        <div className="mt-2.5 border-t border-border-subtle pt-2">
          {footer}
        </div>
      )}
    </div>
  );
}

export interface KeyValueItem {
  label: string;
  value: React.ReactNode;
  mono?: boolean;
}

export function KeyValueGrid({
  items,
  columns = 2,
  className,
}: {
  items: KeyValueItem[];
  columns?: 1 | 2;
  className?: string;
}) {
  return (
    <dl
      className={cn(
        "grid gap-x-4 gap-y-2.5",
        columns === 2 ? "grid-cols-1 sm:grid-cols-2" : "grid-cols-1",
        className,
      )}
    >
      {items.map((item) => (
        <div key={item.label} className="min-w-0">
          <dt className="text-[11px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary">
            {item.label}
          </dt>
          <dd
            className={cn(
              "mt-0.5 break-words text-[13px] text-ink-primary",
              item.mono && "font-mono text-[12px] tabular",
            )}
          >
            {item.value}
          </dd>
        </div>
      ))}
    </dl>
  );
}

export interface ProgressBarProps {
  percent: number;
  tone?: "accent" | "success" | "warning" | "danger";
  height?: "sm" | "md";
  className?: string;
  ariaLabel?: string;
}

export function ProgressBar({
  percent,
  tone = "accent",
  height = "sm",
  className,
  ariaLabel,
}: ProgressBarProps) {
  const clamped = Math.max(0, Math.min(100, Number.isFinite(percent) ? percent : 0));
  const fillClass =
    tone === "danger"
      ? "bg-status-danger"
      : tone === "warning"
        ? "bg-status-warning"
        : tone === "success"
          ? "bg-status-success"
          : "bg-accent";

  return (
    <div
      role="progressbar"
      aria-label={ariaLabel}
      aria-valuenow={Math.round(clamped)}
      aria-valuemin={0}
      aria-valuemax={100}
      className={cn(
        "w-full overflow-hidden rounded-pill bg-elevated",
        height === "sm" ? "h-1.5" : "h-2",
        className,
      )}
    >
      <div
        className={cn(
          "h-full rounded-pill transition-[width] duration-base ease-studio",
          fillClass,
        )}
        style={{ width: `${clamped}%` }}
      />
    </div>
  );
}

export interface StackedBarSegment {
  id: string;
  label: string;
  value: number;
  color: string;
}

export function StackedBar({
  segments,
  total,
  className,
}: {
  segments: StackedBarSegment[];
  total: number;
  className?: string;
}) {
  const safeTotal =
    total > 0 ? total : segments.reduce((sum, s) => sum + Math.max(0, s.value), 0);

  return (
    <div
      className={cn(
        "flex h-2 w-full overflow-hidden rounded-pill bg-elevated",
        className,
      )}
    >
      {safeTotal > 0 &&
        segments.map((seg) => {
          const pct = (Math.max(0, seg.value) / safeTotal) * 100;
          if (pct <= 0.1) return null;
          return (
            <div
              key={seg.id}
              title={seg.label}
              style={{ width: `${pct}%`, backgroundColor: seg.color }}
              className="h-full first:rounded-l-pill last:rounded-r-pill"
            />
          );
        })}
    </div>
  );
}
