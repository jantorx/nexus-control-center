import React from "react";
import { Loader2 } from "lucide-react";
import { cn } from "@/lib/cn";

export type ButtonVariant =
  | "primary"
  | "secondary"
  | "ghost"
  | "danger"
  | "danger-ghost";
export type ButtonSize = "sm" | "md";

export interface ButtonProps
  extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  loading?: boolean;
  iconLeft?: React.ReactNode;
  iconRight?: React.ReactNode;
}

const VARIANT_CLASSES: Record<ButtonVariant, string> = {
  primary:
    "bg-accent text-accent-fg border border-transparent hover:bg-accent-hover disabled:opacity-45",
  secondary:
    "bg-elevated text-ink-primary border border-border-default hover:border-border-strong hover:bg-popover disabled:opacity-45",
  ghost:
    "bg-transparent text-ink-secondary border border-transparent hover:bg-elevated hover:text-ink-primary disabled:opacity-45",
  danger:
    "bg-danger-solid text-danger-fg border border-transparent hover:bg-danger-hover disabled:opacity-45",
  "danger-ghost":
    "bg-transparent text-status-danger border border-transparent hover:bg-status-danger-bg hover:border-status-danger-border disabled:opacity-45",
};

const SIZE_CLASSES: Record<ButtonSize, string> = {
  sm: "h-7 px-2.5 text-[12px] gap-1.5",
  md: "h-8 px-3 text-[13px] gap-2",
};

export const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  function Button(
    {
      variant = "secondary",
      size = "md",
      loading = false,
      iconLeft,
      iconRight,
      disabled,
      className,
      children,
      type = "button",
      ...rest
    },
    ref,
  ) {
    return (
      <button
        ref={ref}
        type={type}
        disabled={disabled || loading}
        className={cn(
          "inline-flex shrink-0 items-center justify-center rounded-control font-medium transition-colors duration-fast ease-studio",
          "disabled:cursor-not-allowed whitespace-nowrap",
          VARIANT_CLASSES[variant],
          SIZE_CLASSES[size],
          className,
        )}
        {...rest}
      >
        {loading ? (
          <Loader2 className="h-3.5 w-3.5 animate-spin shrink-0" aria-hidden="true" />
        ) : (
          iconLeft && <span className="shrink-0">{iconLeft}</span>
        )}
        {children}
        {!loading && iconRight && <span className="shrink-0">{iconRight}</span>}
      </button>
    );
  },
);

export interface IconButtonProps
  extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  label: string;
  variant?: "ghost" | "secondary" | "danger-ghost";
  size?: ButtonSize;
  active?: boolean;
}

export const IconButton = React.forwardRef<HTMLButtonElement, IconButtonProps>(
  function IconButton(
    {
      label,
      variant = "ghost",
      size = "md",
      active = false,
      className,
      children,
      type = "button",
      ...rest
    },
    ref,
  ) {
    const dims = size === "sm" ? "h-7 w-7" : "h-8 w-8";
    const variantClass =
      variant === "secondary"
        ? "bg-elevated text-ink-secondary border border-border-default hover:text-ink-primary hover:border-border-strong"
        : variant === "danger-ghost"
          ? "bg-transparent text-ink-secondary hover:bg-status-danger-bg hover:text-status-danger"
          : "bg-transparent text-ink-secondary hover:bg-elevated hover:text-ink-primary";

    return (
      <button
        ref={ref}
        type={type}
        aria-label={label}
        title={rest.title ?? label}
        className={cn(
          "inline-flex shrink-0 items-center justify-center rounded-control transition-colors duration-fast ease-studio",
          "disabled:cursor-not-allowed disabled:opacity-45",
          dims,
          variantClass,
          active && "bg-accent-muted text-accent-text",
          className,
        )}
        {...rest}
      >
        {children}
      </button>
    );
  },
);
