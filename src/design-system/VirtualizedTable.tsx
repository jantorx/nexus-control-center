import React, { useCallback, useRef } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { ArrowDown, ArrowUp, ArrowUpDown } from "lucide-react";
import { cn } from "@/lib/cn";
import { TableSkeleton } from "./Feedback";

export type SortDirection = "asc" | "desc";

export interface TableColumn<T> {
  key: string;
  header: string;
  width?: string;
  minWidth?: string;
  align?: "left" | "right";
  sortable?: boolean;
  headerClassName?: string;
  cellClassName?: string;
  render: (row: T) => React.ReactNode;
}

export interface VirtualizedTableProps<T> {
  data: T[];
  columns: Array<TableColumn<T>>;
  rowKey: (row: T) => string;
  rowHeight?: number;
  maxHeight?: number | string;
  sortKey?: string;
  sortDir?: SortDirection;
  onSortChange?: (key: string) => void;
  selectedKey?: string | null;
  onSelectRow?: (row: T) => void;
  onRowActivate?: (row: T) => void;
  onRowContextMenu?: (row: T, event: React.MouseEvent) => void;
  loading?: boolean;
  emptyState?: React.ReactNode;
  ariaLabel?: string;
  className?: string;
}

export function VirtualizedTable<T>({
  data,
  columns,
  rowKey,
  rowHeight = 40,
  maxHeight = 560,
  sortKey,
  sortDir = "asc",
  onSortChange,
  selectedKey,
  onSelectRow,
  onRowActivate,
  onRowContextMenu,
  loading = false,
  emptyState,
  ariaLabel = "Data table",
  className,
}: VirtualizedTableProps<T>) {
  const scrollRef = useRef<HTMLDivElement>(null);

  const rowVirtualizer = useVirtualizer({
    count: data.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => rowHeight,
    overscan: 8,
    initialRect: { width: 960, height: 480 },
  });

  const handleKeyDown = useCallback(
    (e: React.KeyboardEvent<HTMLDivElement>) => {
      if (data.length === 0) return;
      const currentIdx = selectedKey
        ? data.findIndex((item) => rowKey(item) === selectedKey)
        : -1;

      if (e.key === "ArrowDown") {
        e.preventDefault();
        const nextIdx = Math.min(data.length - 1, currentIdx + 1);
        const nextRow = data[nextIdx];
        if (nextRow) {
          onSelectRow?.(nextRow);
          rowVirtualizer.scrollToIndex(nextIdx, { align: "auto" });
        }
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        const prevIdx = Math.max(0, currentIdx <= 0 ? 0 : currentIdx - 1);
        const prevRow = data[prevIdx];
        if (prevRow) {
          onSelectRow?.(prevRow);
          rowVirtualizer.scrollToIndex(prevIdx, { align: "auto" });
        }
      } else if (e.key === "Enter" && currentIdx >= 0) {
        const currentRow = data[currentIdx];
        if (currentRow) {
          e.preventDefault();
          onRowActivate?.(currentRow);
        }
      }
    },
    [data, selectedKey, rowKey, onSelectRow, onRowActivate, rowVirtualizer],
  );

  if (loading && data.length === 0) {
    return <TableSkeleton rows={8} />;
  }

  if (!loading && data.length === 0 && emptyState) {
    return <>{emptyState}</>;
  }

  const gridTemplateColumns = columns
    .map((col) => col.width ?? `minmax(${col.minWidth ?? "100px"}, 1fr)`)
    .join(" ");

  const rawVirtualItems = rowVirtualizer.getVirtualItems();
  const virtualItems =
    rawVirtualItems.length > 0
      ? rawVirtualItems
      : data.slice(0, 40).map((_, index) => ({
          index,
          start: index * rowHeight,
          size: rowHeight,
        }));

  return (
    <div
      className={cn(
        "overflow-hidden rounded-card border border-border-default bg-surface",
        className,
      )}
    >
      <div
        ref={scrollRef}
        role="grid"
        aria-label={ariaLabel}
        tabIndex={0}
        onKeyDown={handleKeyDown}
        style={{ maxHeight }}
        className="overflow-auto focus:outline-none focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-accent-focus"
      >
        <div className="min-w-[640px]">
          {/* Sticky Header */}
          <div
            role="row"
            style={{ gridTemplateColumns }}
            className="sticky top-0 z-10 grid h-[34px] items-center border-b border-border-default bg-elevated px-3"
          >
            {columns.map((col) => {
              const isSorted = sortKey === col.key;
              const alignRight = col.align === "right";
              return (
                <div
                  key={col.key}
                  role="columnheader"
                  aria-sort={
                    isSorted
                      ? sortDir === "asc"
                        ? "ascending"
                        : "descending"
                      : "none"
                  }
                  className={cn(
                    "flex items-center px-1.5 text-[11px] font-semibold uppercase tracking-[0.04em] text-ink-tertiary select-none",
                    alignRight && "justify-end text-right",
                    col.headerClassName,
                  )}
                >
                  {col.sortable && onSortChange ? (
                    <button
                      type="button"
                      onClick={() => onSortChange(col.key)}
                      className={cn(
                        "inline-flex items-center gap-1 transition-colors duration-fast hover:text-ink-primary",
                        isSorted && "text-ink-primary",
                      )}
                    >
                      <span>{col.header}</span>
                      {isSorted ? (
                        sortDir === "asc" ? (
                          <ArrowUp className="h-3 w-3 shrink-0" />
                        ) : (
                          <ArrowDown className="h-3 w-3 shrink-0" />
                        )
                      ) : (
                        <ArrowUpDown className="h-3 w-3 shrink-0 opacity-45" />
                      )}
                    </button>
                  ) : (
                    <span>{col.header}</span>
                  )}
                </div>
              );
            })}
          </div>

          {/* Virtualized Rows */}
          <div
            style={{
              height: `${rowVirtualizer.getTotalSize()}px`,
              position: "relative",
            }}
          >
            {virtualItems.map((vRow) => {
              const row = data[vRow.index];
              if (!row) return null;
              const key = rowKey(row);
              const isSelected = selectedKey === key;

              return (
                <div
                  key={key}
                  role="row"
                  aria-selected={isSelected}
                  data-index={vRow.index}
                  onClick={() => {
                    onSelectRow?.(row);
                  }}
                  onDoubleClick={() => onRowActivate?.(row)}
                  onContextMenu={(e) => {
                    if (onRowContextMenu) {
                      e.preventDefault();
                      onSelectRow?.(row);
                      onRowContextMenu(row, e);
                    }
                  }}
                  style={{
                    position: "absolute",
                    top: 0,
                    left: 0,
                    width: "100%",
                    height: `${vRow.size}px`,
                    transform: `translateY(${vRow.start}px)`,
                    gridTemplateColumns,
                    boxShadow: isSelected
                      ? "inset 2px 0 0 var(--accent-solid)"
                      : undefined,
                  }}
                  className={cn(
                    "grid cursor-pointer items-center border-b border-border-subtle px-3 transition-colors duration-fast ease-studio",
                    isSelected
                      ? "bg-accent-muted"
                      : "hover:bg-elevated",
                  )}
                >
                  {columns.map((col) => (
                    <div
                      key={col.key}
                      role="gridcell"
                      className={cn(
                        "min-w-0 px-1.5",
                        col.align === "right" && "text-right tabular",
                        col.cellClassName,
                      )}
                    >
                      {col.render(row)}
                    </div>
                  ))}
                </div>
              );
            })}
          </div>
        </div>
      </div>
    </div>
  );
}
