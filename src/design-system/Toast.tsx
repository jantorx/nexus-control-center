import React, { createContext, useCallback, useContext, useEffect, useRef, useState } from "react";
import { AlertCircle, AlertTriangle, CheckCircle2, Info, X } from "lucide-react";
import { cn } from "@/lib/cn";

export type ToastTone = "success" | "info" | "warning" | "danger";

export interface ToastInput {
  tone: ToastTone;
  title: string;
  detail?: string;
  actionLabel?: string;
  onAction?: () => void;
  durationMs?: number;
}

interface ToastItem extends ToastInput {
  id: string;
}

interface ToastContextValue {
  pushToast: (toast: ToastInput) => string;
  dismissToast: (id: string) => void;
}

const ToastContext = createContext<ToastContextValue | null>(null);

export function ToastProvider({ children }: { children: React.ReactNode }) {
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const timersRef = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());

  const dismissToast = useCallback((id: string) => {
    const existing = timersRef.current.get(id);
    if (existing) {
      clearTimeout(existing);
      timersRef.current.delete(id);
    }
    setToasts((prev) => prev.filter((item) => item.id !== id));
  }, []);

  const scheduleDismiss = useCallback(
    (id: string, ms: number) => {
      const existing = timersRef.current.get(id);
      if (existing) clearTimeout(existing);
      const timer = setTimeout(() => {
        timersRef.current.delete(id);
        setToasts((prev) => prev.filter((item) => item.id !== id));
      }, ms);
      timersRef.current.set(id, timer);
    },
    [],
  );

  const pushToast = useCallback(
    (input: ToastInput) => {
      const id = `toast-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
      const item: ToastItem = { ...input, id };
      setToasts((prev) => [...prev.slice(-2), item]);

      // Errors persist until manually dismissed per DESIGN_SYSTEM.md
      if (input.tone !== "danger") {
        scheduleDismiss(id, input.durationMs ?? 4000);
      }
      return id;
    },
    [scheduleDismiss],
  );

  useEffect(() => {
    const timers = timersRef.current;
    return () => {
      timers.forEach((timer) => clearTimeout(timer));
      timers.clear();
    };
  }, []);

  return (
    <ToastContext.Provider value={{ pushToast, dismissToast }}>
      {children}
      <div
        aria-live="polite"
        aria-label="Notifications"
        className="pointer-events-none fixed bottom-4 right-4 z-50 flex w-[340px] max-w-[calc(100vw-32px)] flex-col gap-2"
      >
        {toasts.map((toast) => (
          <ToastCard
            key={toast.id}
            toast={toast}
            onDismiss={() => dismissToast(toast.id)}
            onPause={() => {
              const t = timersRef.current.get(toast.id);
              if (t) {
                clearTimeout(t);
                timersRef.current.delete(toast.id);
              }
            }}
            onResume={() => {
              if (toast.tone !== "danger") {
                scheduleDismiss(toast.id, 2500);
              }
            }}
          />
        ))}
      </div>
    </ToastContext.Provider>
  );
}

function ToastCard({
  toast,
  onDismiss,
  onPause,
  onResume,
}: {
  toast: ToastItem;
  onDismiss: () => void;
  onPause: () => void;
  onResume: () => void;
}) {
  const Icon =
    toast.tone === "success"
      ? CheckCircle2
      : toast.tone === "warning"
        ? AlertTriangle
        : toast.tone === "danger"
          ? AlertCircle
          : Info;

  const iconColor =
    toast.tone === "success"
      ? "text-status-success"
      : toast.tone === "warning"
        ? "text-status-warning"
        : toast.tone === "danger"
          ? "text-status-danger"
          : "text-status-info";

  return (
    <div
      role={toast.tone === "danger" ? "alert" : "status"}
      onMouseEnter={onPause}
      onMouseLeave={onResume}
      className={cn(
        "nexus-animate-modal pointer-events-auto flex items-start gap-2.5 rounded-card border border-border-default bg-popover p-3 shadow-popover",
      )}
    >
      <Icon className={cn("mt-0.5 h-4 w-4 shrink-0", iconColor)} aria-hidden="true" />
      <div className="min-w-0 flex-1">
        <p className="text-[13px] font-medium text-ink-primary">{toast.title}</p>
        {toast.detail && (
          <p className="mt-0.5 line-clamp-2 text-[12px] text-ink-secondary">
            {toast.detail}
          </p>
        )}
        {toast.actionLabel && toast.onAction && (
          <button
            type="button"
            onClick={() => {
              toast.onAction?.();
              onDismiss();
            }}
            className="mt-1.5 text-[12px] font-medium text-accent-text hover:underline"
          >
            {toast.actionLabel}
          </button>
        )}
      </div>
      <button
        type="button"
        onClick={onDismiss}
        aria-label="Dismiss notification"
        className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-control text-ink-tertiary hover:bg-elevated hover:text-ink-primary"
      >
        <X className="h-3.5 w-3.5" />
      </button>
    </div>
  );
}

export function useToast(): ToastContextValue {
  const ctx = useContext(ToastContext);
  if (!ctx) {
    return {
      pushToast: () => "",
      dismissToast: () => {},
    };
  }
  return ctx;
}
