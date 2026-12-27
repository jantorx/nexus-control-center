import React from "react";
import { Search, X } from "lucide-react";
import { cn } from "@/lib/cn";

export interface InputProps
  extends React.InputHTMLAttributes<HTMLInputElement> {
  mono?: boolean;
}

export const Input = React.forwardRef<HTMLInputElement, InputProps>(
  function Input({ mono = false, className, ...rest }, ref) {
    return (
      <input
        ref={ref}
        className={cn(
          "h-8 w-full rounded-control border border-border-default bg-inset px-2.5 text-[13px] text-ink-primary placeholder:text-ink-tertiary",
          "transition-colors duration-fast ease-studio hover:border-border-strong focus:border-accent-border focus:outline-none",
          "disabled:cursor-not-allowed disabled:opacity-50",
          mono && "font-mono text-[12px] tabular",
          className,
        )}
        {...rest}
      />
    );
  },
);

export interface SearchInputProps {
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  className?: string;
  inputRef?: React.RefObject<HTMLInputElement>;
  ariaLabel?: string;
  shortcutHint?: string;
}

export function SearchInput({
  value,
  onChange,
  placeholder = "Filter…",
  className,
  inputRef,
  ariaLabel,
  shortcutHint,
}: SearchInputProps) {
  return (
    <div className={cn("relative flex items-center", className)}>
      <Search
        className="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-ink-tertiary"
        aria-hidden="true"
      />
      <input
        ref={inputRef}
        type="search"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder}
        aria-label={ariaLabel ?? placeholder}
        className={cn(
          "h-8 w-full rounded-control border border-border-default bg-inset pl-8 pr-8 text-[13px] text-ink-primary placeholder:text-ink-tertiary",
          "transition-colors duration-fast ease-studio hover:border-border-strong focus:border-accent-border focus:outline-none",
        )}
      />
      {value ? (
        <button
          type="button"
          onClick={() => onChange("")}
          aria-label="Clear filter"
          className="absolute right-1.5 inline-flex h-5 w-5 items-center justify-center rounded-control text-ink-tertiary hover:bg-elevated hover:text-ink-primary"
        >
          <X className="h-3 w-3" />
        </button>
      ) : shortcutHint ? (
        <kbd className="pointer-events-none absolute right-2 rounded-control border border-border-subtle bg-elevated px-1 py-0.5 font-mono text-[10px] text-ink-tertiary">
          {shortcutHint}
        </kbd>
      ) : null}
    </div>
  );
}

export interface SelectOption {
  value: string;
  label: string;
  disabled?: boolean;
}

export interface SelectProps
  extends Omit<React.SelectHTMLAttributes<HTMLSelectElement>, "onChange"> {
  options: SelectOption[];
  value: string;
  onChange: (value: string) => void;
}

export function Select({
  options,
  value,
  onChange,
  className,
  ...rest
}: SelectProps) {
  return (
    <select
      value={value}
      onChange={(e) => onChange(e.target.value)}
      className={cn(
        "h-8 rounded-control border border-border-default bg-inset px-2.5 pr-7 text-[13px] text-ink-primary",
        "transition-colors duration-fast ease-studio hover:border-border-strong focus:border-accent-border focus:outline-none",
        "disabled:cursor-not-allowed disabled:opacity-50",
        className,
      )}
      {...rest}
    >
      {options.map((opt) => (
        <option
          key={opt.value}
          value={opt.value}
          disabled={opt.disabled}
          className="bg-popover text-ink-primary"
        >
          {opt.label}
        </option>
      ))}
    </select>
  );
}

export interface SwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  label?: string;
  description?: string;
  id?: string;
}

export function Switch({
  checked,
  onChange,
  disabled = false,
  label,
  description,
  id,
}: SwitchProps) {
  const autoId = React.useId();
  const controlId = id ?? autoId;

  return (
    <div className="inline-flex items-center gap-2.5">
      <button
        id={controlId}
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={label}
        disabled={disabled}
        onClick={() => onChange(!checked)}
        className={cn(
          "relative inline-flex h-[18px] w-8 shrink-0 items-center rounded-pill border transition-colors duration-fast ease-studio",
          "disabled:cursor-not-allowed disabled:opacity-45",
          checked
            ? "border-transparent bg-accent"
            : "border-border-strong bg-elevated",
        )}
      >
        <span
          className={cn(
            "pointer-events-none block h-3 w-3 rounded-pill transition-transform duration-fast ease-studio",
            checked
              ? "translate-x-[15px] bg-accent-fg"
              : "translate-x-[2px] bg-ink-secondary",
          )}
        />
      </button>
      {(label || description) && (
        <label
          htmlFor={controlId}
          className={cn(
            "select-none",
            disabled ? "cursor-not-allowed opacity-50" : "cursor-pointer",
          )}
        >
          {label && (
            <span className="block text-[13px] font-medium text-ink-primary">
              {label}
            </span>
          )}
          {description && (
            <span className="block text-[12px] text-ink-secondary">
              {description}
            </span>
          )}
        </label>
      )}
    </div>
  );
}

export interface SegmentedOption<T extends string> {
  value: T;
  label: string;
  count?: number;
  icon?: React.ReactNode;
}

export interface SegmentedControlProps<T extends string> {
  options: Array<SegmentedOption<T>>;
  value: T;
  onChange: (value: T) => void;
  ariaLabel?: string;
  size?: "sm" | "md";
  className?: string;
}

export function SegmentedControl<T extends string>({
  options,
  value,
  onChange,
  ariaLabel,
  size = "md",
  className,
}: SegmentedControlProps<T>) {
  return (
    <div
      role="tablist"
      aria-label={ariaLabel}
      className={cn(
        "inline-flex items-center gap-0.5 rounded-control border border-border-subtle bg-elevated p-0.5",
        className,
      )}
    >
      {options.map((option) => {
        const active = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            role="tab"
            aria-selected={active}
            onClick={() => onChange(option.value)}
            className={cn(
              "inline-flex items-center gap-1.5 rounded-[5px] font-medium transition-colors duration-fast ease-studio whitespace-nowrap",
              size === "sm" ? "h-6 px-2 text-[11px]" : "h-7 px-2.5 text-[12px]",
              active
                ? "bg-surface text-ink-primary shadow-subtle border border-border-default"
                : "border border-transparent text-ink-secondary hover:text-ink-primary",
            )}
          >
            {option.icon && <span className="shrink-0">{option.icon}</span>}
            <span>{option.label}</span>
            {option.count !== undefined && (
              <span
                className={cn(
                  "font-mono text-[11px] tabular",
                  active ? "text-ink-secondary" : "text-ink-tertiary",
                )}
              >
                {option.count}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}

export interface TooltipProps {
  content: string;
  children: React.ReactElement;
}

export function Tooltip({ content, children }: TooltipProps) {
  return React.cloneElement(children, {
    title: content,
  });
}
