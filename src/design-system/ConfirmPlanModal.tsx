import { useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  Check,
  Copy,
  Lock,
  ShieldAlert,
  Terminal,
  X,
} from "lucide-react";
import type { RiskLevel } from "@/types";
import { cn } from "@/lib/cn";
import { formatBytesSigned, formatCommandArgv } from "@/lib/format";
import { Button, IconButton } from "./Button";
import { Badge } from "./Badge";

export interface ConfirmCheckboxOption {
  id: string;
  label: string;
  detail?: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}

export interface ConfirmPlanModalProps {
  open: boolean;
  onClose: () => void;
  onConfirm: () => void;
  title: string;
  description?: string;
  riskLevel?: RiskLevel;
  isEssential?: boolean;
  isBlocked?: boolean;
  blockReason?: string | null;
  requiresElevation?: boolean;
  warnings?: string[];
  affectedItems?: string[];
  affectedLabel?: string;
  reverseDependencies?: string[];
  spaceDeltaBytes?: number | null;
  spaceDeltaLabel?: string;
  commands?: string[][];
  optionalCheckboxes?: ConfirmCheckboxOption[];
  confirmLabel: string;
  confirmVariant?: "primary" | "danger";
  requireTypedConfirmation?: string;
  busy?: boolean;
}

export function ConfirmPlanModal({
  open,
  onClose,
  onConfirm,
  title,
  description,
  riskLevel = "caution",
  isEssential = false,
  isBlocked = false,
  blockReason,
  requiresElevation = false,
  warnings = [],
  affectedItems = [],
  affectedLabel = "Affected targets",
  reverseDependencies = [],
  spaceDeltaBytes,
  spaceDeltaLabel,
  commands = [],
  optionalCheckboxes = [],
  confirmLabel,
  confirmVariant = "danger",
  requireTypedConfirmation,
  busy = false,
}: ConfirmPlanModalProps) {
  const cancelRef = useRef<HTMLButtonElement>(null);
  const [typedText, setTypedText] = useState("");
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (!open) {
      setTypedText("");
      setCopied(false);
      return;
    }
    // Focus Cancel by default on destructive modals for safety (DESIGN_SYSTEM.md 7.4)
    cancelRef.current?.focus();

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !busy) {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, busy, onClose]);

  if (!open) return null;

  const formattedCommands = commands
    .filter((cmd) => cmd.length > 0)
    .map((cmd) => formatCommandArgv(cmd));

  const typedMatches =
    !requireTypedConfirmation ||
    typedText.trim() === requireTypedConfirmation.trim();

  const confirmDisabled = isBlocked || busy || !typedMatches;

  const isHighRisk =
    isBlocked || isEssential || riskLevel === "danger" || riskLevel === "blocked";

  const handleCopyCommands = async () => {
    if (formattedCommands.length === 0) return;
    try {
      await navigator.clipboard.writeText(formattedCommands.join("\n"));
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      // Clipboard unavailable in test/headless mode
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-4"
      role="dialog"
      aria-modal="true"
      aria-labelledby="nexus-confirm-modal-title"
    >
      <div
        className="fixed inset-0 bg-scrim"
        onClick={() => {
          if (!busy) onClose();
        }}
        aria-hidden="true"
      />

      <div className="nexus-animate-modal relative z-10 flex max-h-[88vh] w-[480px] max-w-[calc(100vw-32px)] flex-col overflow-hidden rounded-panel border border-border-strong bg-popover shadow-modal">
        {/* Header */}
        <div className="flex items-start justify-between gap-3 border-b border-border-subtle px-5 py-4">
          <div className="flex items-start gap-2.5 min-w-0">
            <div
              className={cn(
                "mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-control border",
                isHighRisk
                  ? "border-status-danger-border bg-status-danger-bg text-status-danger"
                  : "border-status-warning-border bg-status-warning-bg text-status-warning",
              )}
            >
              {isHighRisk ? (
                <ShieldAlert className="h-4 w-4" aria-hidden="true" />
              ) : (
                <AlertTriangle className="h-4 w-4" aria-hidden="true" />
              )}
            </div>
            <div className="min-w-0">
              <h2
                id="nexus-confirm-modal-title"
                className="text-[15px] font-semibold leading-5 text-ink-primary"
              >
                {title}
              </h2>
              {description && (
                <p className="mt-1 text-[12px] leading-[17px] text-ink-secondary">
                  {description}
                </p>
              )}
            </div>
          </div>
          <IconButton
            label="Close confirmation dialog"
            size="sm"
            disabled={busy}
            onClick={onClose}
          >
            <X className="h-4 w-4" />
          </IconButton>
        </div>

        {/* Body */}
        <div className="flex-1 space-y-3.5 overflow-y-auto px-5 py-4">
          {/* Blocked / Essential / Elevation Banners */}
          {isBlocked && (
            <div
              role="alert"
              className="rounded-card border border-status-danger-border bg-status-danger-bg px-3 py-2.5 text-[12px]"
            >
              <p className="font-semibold text-status-danger">
                Operation Blocked by Safety Policy
              </p>
              <p className="mt-0.5 text-ink-primary">
                {blockReason ??
                  "This target is protected to prevent breaking your Linux system."}
              </p>
            </div>
          )}

          {isEssential && !isBlocked && (
            <div className="rounded-card border border-status-danger-border bg-status-danger-bg px-3 py-2.5 text-[12px]">
              <p className="font-semibold text-status-danger">
                Essential System Component
              </p>
              <p className="mt-0.5 text-ink-primary">
                Modifying or removing this item may destabilize core system functionality.
              </p>
            </div>
          )}

          {requiresElevation && (
            <div className="flex items-center gap-2 rounded-control border border-status-warning-border bg-status-warning-bg px-3 py-2 text-[12px] text-status-warning">
              <Lock className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
              <span>Authentication required via Polkit (pkexec)</span>
            </div>
          )}

          {warnings.length > 0 && (
            <ul className="space-y-1.5 rounded-card border border-status-warning-border bg-status-warning-bg px-3 py-2.5 text-[12px] text-ink-primary">
              {warnings.map((w, idx) => (
                <li key={idx} className="flex items-start gap-2">
                  <span className="mt-1.5 h-1.5 w-1.5 shrink-0 rounded-pill bg-status-warning" />
                  <span>{w}</span>
                </li>
              ))}
            </ul>
          )}

          {/* Impact Summary */}
          {(affectedItems.length > 0 ||
            reverseDependencies.length > 0 ||
            spaceDeltaBytes !== undefined) && (
            <div className="rounded-card border border-border-subtle bg-surface p-3 space-y-2">
              {spaceDeltaBytes !== undefined && spaceDeltaBytes !== null && (
                <div className="flex items-center justify-between text-[12px]">
                  <span className="text-ink-secondary">
                    {spaceDeltaLabel ?? "Estimated Disk Impact"}
                  </span>
                  <span className="font-mono font-medium text-ink-primary tabular">
                    {formatBytesSigned(spaceDeltaBytes)}
                  </span>
                </div>
              )}

              {affectedItems.length > 0 && (
                <div>
                  <div className="flex items-center justify-between text-[12px]">
                    <span className="text-ink-secondary">{affectedLabel}</span>
                    <Badge tone="neutral" mono>
                      {affectedItems.length}
                    </Badge>
                  </div>
                  <div className="mt-1.5 flex max-h-20 flex-wrap gap-1 overflow-y-auto">
                    {affectedItems.slice(0, 24).map((item) => (
                      <span
                        key={item}
                        className="rounded-control border border-border-subtle bg-elevated px-1.5 py-0.5 font-mono text-[11px] text-ink-secondary"
                      >
                        {item}
                      </span>
                    ))}
                    {affectedItems.length > 24 && (
                      <span className="px-1.5 py-0.5 font-mono text-[11px] text-ink-tertiary">
                        +{affectedItems.length - 24} more
                      </span>
                    )}
                  </div>
                </div>
              )}

              {reverseDependencies.length > 0 && (
                <div className="border-t border-border-subtle pt-2">
                  <p className="text-[11px] font-semibold uppercase tracking-[0.04em] text-status-danger">
                    Required by ({reverseDependencies.length})
                  </p>
                  <p className="mt-1 font-mono text-[11px] text-ink-secondary break-words">
                    {reverseDependencies.slice(0, 12).join(", ")}
                    {reverseDependencies.length > 12
                      ? ` (+${reverseDependencies.length - 12} more)`
                      : ""}
                  </p>
                </div>
              )}
            </div>
          )}

          {/* Optional Opt-In Checkboxes (Default Unchecked) */}
          {optionalCheckboxes.length > 0 && (
            <div className="space-y-2 rounded-card border border-border-subtle bg-surface p-3">
              {optionalCheckboxes.map((opt) => (
                <label
                  key={opt.id}
                  htmlFor={`confirm-opt-${opt.id}`}
                  className="flex cursor-pointer items-start gap-2.5 text-[12px]"
                >
                  <input
                    id={`confirm-opt-${opt.id}`}
                    type="checkbox"
                    checked={opt.checked}
                    onChange={(e) => opt.onChange(e.target.checked)}
                    className="mt-0.5 h-3.5 w-3.5 rounded border-border-strong bg-inset accent-[var(--accent-solid)]"
                  />
                  <span className="min-w-0">
                    <span className="block font-medium text-ink-primary">
                      {opt.label}
                    </span>
                    {opt.detail && (
                      <span className="block text-[11px] text-ink-tertiary font-mono break-all">
                        {opt.detail}
                      </span>
                    )}
                  </span>
                </label>
              ))}
            </div>
          )}

          {/* Exact Command Preview */}
          {formattedCommands.length > 0 && (
            <div>
              <div className="mb-1.5 flex items-center justify-between">
                <span className="inline-flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary">
                  <Terminal className="h-3 w-3" aria-hidden="true" />
                  Exact Command Preview
                </span>
                <button
                  type="button"
                  onClick={handleCopyCommands}
                  className="inline-flex items-center gap-1 text-[11px] text-ink-secondary hover:text-ink-primary"
                >
                  {copied ? (
                    <>
                      <Check className="h-3 w-3 text-status-success" />
                      Copied
                    </>
                  ) : (
                    <>
                      <Copy className="h-3 w-3" />
                      Copy
                    </>
                  )}
                </button>
              </div>
              <pre
                data-testid="confirm-command-preview"
                className="max-h-32 overflow-auto rounded-control border border-border-subtle bg-inset p-2.5 font-mono text-[11px] leading-[17px] text-ink-primary whitespace-pre-wrap break-all"
              >
                {formattedCommands.join("\n")}
              </pre>
            </div>
          )}

          {/* Optional Typed Confirmation Guard */}
          {requireTypedConfirmation && !isBlocked && (
            <div>
              <label
                htmlFor="confirm-typed-guard"
                className="block text-[12px] text-ink-secondary"
              >
                Type{" "}
                <code className="rounded bg-inset px-1 py-0.5 font-mono text-ink-primary">
                  {requireTypedConfirmation}
                </code>{" "}
                to confirm:
              </label>
              <input
                id="confirm-typed-guard"
                type="text"
                value={typedText}
                onChange={(e) => setTypedText(e.target.value)}
                placeholder={requireTypedConfirmation}
                className="mt-1.5 h-8 w-full rounded-control border border-border-default bg-inset px-2.5 font-mono text-[12px] text-ink-primary focus:border-accent-border focus:outline-none"
              />
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="flex items-center justify-end gap-2 border-t border-border-subtle bg-elevated/40 px-5 py-3">
          <Button
            ref={cancelRef}
            variant="secondary"
            disabled={busy}
            onClick={onClose}
          >
            Cancel
          </Button>
          <Button
            variant={confirmVariant}
            disabled={confirmDisabled}
            loading={busy}
            onClick={onConfirm}
          >
            {confirmLabel}
          </Button>
        </div>
      </div>
    </div>
  );
}
