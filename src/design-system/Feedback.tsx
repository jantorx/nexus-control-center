import React from "react";
import { AlertCircle, Info, MonitorOff, RefreshCw } from "lucide-react";
import { cn } from "@/lib/cn";
import { Button } from "./Button";

export interface EmptyStateProps {
  icon?: React.ReactNode;
  title: string;
  description: string;
  action?: React.ReactNode;
  className?: string;
}

export function EmptyState({
  icon,
  title,
  description,
  action,
  className,
}: EmptyStateProps) {
  return (
    <div
      className={cn(
        "flex flex-col items-center justify-center rounded-card border border-border-default bg-surface px-6 py-12 text-center",
        className,
      )}
    >
      {icon && (
        <div className="mb-3 text-ink-tertiary" aria-hidden="true">
          {icon}
        </div>
      )}
      <h3 className="text-[14px] font-semibold text-ink-primary">{title}</h3>
      <p className="mt-1 max-w-md text-[12px] leading-5 text-ink-secondary">
        {description}
      </p>
      {action && <div className="mt-4">{action}</div>}
    </div>
  );
}

export interface ErrorBannerProps {
  title?: string;
  message: string;
  details?: string | null;
  onRetry?: () => void;
  className?: string;
}

export function ErrorBanner({
  title = "Operation Error",
  message,
  details,
  onRetry,
  className,
}: ErrorBannerProps) {
  return (
    <div
      role="alert"
      className={cn(
        "flex items-start justify-between gap-3 rounded-card border border-status-danger-border bg-status-danger-bg px-3.5 py-2.5",
        className,
      )}
    >
      <div className="flex min-w-0 items-start gap-2.5">
        <AlertCircle
          className="mt-0.5 h-4 w-4 shrink-0 text-status-danger"
          aria-hidden="true"
        />
        <div className="min-w-0">
          <p className="text-[13px] font-medium text-status-danger">{title}</p>
          <p className="mt-0.5 text-[12px] text-ink-primary">{message}</p>
          {details && (
            <p className="mt-1 font-mono text-[11px] text-ink-secondary break-all">
              {details}
            </p>
          )}
        </div>
      </div>
      {onRetry && (
        <Button
          size="sm"
          variant="secondary"
          iconLeft={<RefreshCw className="h-3.5 w-3.5" />}
          onClick={onRetry}
        >
          Retry
        </Button>
      )}
    </div>
  );
}

export interface NoticeBannerProps {
  tone?: "info" | "warning" | "neutral";
  title?: string;
  message: string;
  action?: React.ReactNode;
  className?: string;
}

export function NoticeBanner({
  tone = "neutral",
  title,
  message,
  action,
  className,
}: NoticeBannerProps) {
  const styles =
    tone === "warning"
      ? "border-status-warning-border bg-status-warning-bg text-status-warning"
      : tone === "info"
        ? "border-status-info-border bg-status-info-bg text-status-info"
        : "border-border-default bg-surface text-ink-secondary";

  return (
    <div
      className={cn(
        "flex flex-wrap items-center justify-between gap-3 rounded-card border px-3.5 py-2.5",
        styles,
        className,
      )}
    >
      <div className="flex min-w-0 items-start gap-2.5">
        <Info className="mt-0.5 h-4 w-4 shrink-0" aria-hidden="true" />
        <div className="min-w-0">
          {title && (
            <p className="text-[13px] font-medium text-ink-primary">{title}</p>
          )}
          <p className="text-[12px] text-ink-secondary">{message}</p>
        </div>
      </div>
      {action && <div className="shrink-0">{action}</div>}
    </div>
  );
}

export function RuntimeBanner({ className }: { className?: string }) {
  return (
    <div
      role="status"
      data-testid="runtime-unavailable-banner"
      className={cn(
        "flex items-center justify-between gap-3 border-b border-status-warning-border bg-status-warning-bg px-4 py-2 text-[12px]",
        className,
      )}
    >
      <div className="flex items-center gap-2 text-status-warning">
        <MonitorOff className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
        <span className="font-medium">
          Desktop runtime required (Tauri IPC unavailable in standalone browser)
        </span>
        <span className="hidden text-ink-secondary md:inline">
          — Live Linux telemetry, package queries, and system actions are disabled instead of showing synthetic data.
        </span>
      </div>
      <span className="shrink-0 font-mono text-[11px] text-ink-tertiary">
        npm run tauri dev
      </span>
    </div>
  );
}

export function LoadingSkeleton({ className }: { className?: string }) {
  return <div className={cn("nexus-skeleton rounded-control", className)} />;
}

export function TableSkeleton({ rows = 8 }: { rows?: number }) {
  return (
    <div className="overflow-hidden rounded-card border border-border-default bg-surface">
      <div className="flex h-[34px] items-center gap-4 border-b border-border-default bg-elevated px-3">
        <LoadingSkeleton className="h-3 w-32" />
        <LoadingSkeleton className="h-3 w-20" />
        <LoadingSkeleton className="ml-auto h-3 w-16" />
        <LoadingSkeleton className="h-3 w-16" />
      </div>
      <div className="divide-y divide-border-subtle">
        {Array.from({ length: rows }).map((_, i) => (
          <div key={i} className="flex h-10 items-center gap-4 px-3">
            <LoadingSkeleton className="h-3.5 w-44" />
            <LoadingSkeleton className="h-3.5 w-24" />
            <LoadingSkeleton className="ml-auto h-3.5 w-14" />
            <LoadingSkeleton className="h-3.5 w-16" />
          </div>
        ))}
      </div>
    </div>
  );
}

export function ViewSkeleton() {
  return (
    <div className="space-y-4">
      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        {Array.from({ length: 4 }).map((_, i) => (
          <div
            key={i}
            className="h-24 rounded-card border border-border-default bg-surface p-3"
          >
            <LoadingSkeleton className="h-3 w-20" />
            <LoadingSkeleton className="mt-3 h-6 w-24" />
            <LoadingSkeleton className="mt-2 h-3 w-32" />
          </div>
        ))}
      </div>
      <TableSkeleton rows={6} />
    </div>
  );
}
