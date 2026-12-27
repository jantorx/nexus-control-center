import React, { useMemo, useState } from "react";
import { cn } from "@/lib/cn";

export interface SparklineProps {
  data: number[];
  max?: number;
  width?: number;
  height?: number;
  strokeColor?: string;
  fillColor?: string;
  className?: string;
  ariaLabel?: string;
}

export const Sparkline = React.memo(function Sparkline({
  data,
  max,
  width = 88,
  height = 28,
  strokeColor = "var(--chart-primary)",
  fillColor = "var(--chart-primary-fill)",
  className,
  ariaLabel,
}: SparklineProps) {
  const { linePath, areaPath } = useMemo(() => {
    if (data.length < 2) return { linePath: "", areaPath: "" };
    const computedMax =
      max !== undefined && max > 0
        ? max
        : Math.max(...data, 1);
    const padY = 2;
    const usableH = height - padY * 2;
    const stepX = width / (data.length - 1);

    const points = data.map((val, i) => {
      const clamped = Math.max(0, Math.min(computedMax, val));
      const x = i * stepX;
      const y = padY + usableH - (clamped / computedMax) * usableH;
      return { x, y };
    });

    const line = points
      .map((p, idx) => `${idx === 0 ? "M" : "L"}${p.x.toFixed(1)},${p.y.toFixed(1)}`)
      .join(" ");
    const area = `${line} L${width.toFixed(1)},${height.toFixed(1)} L0,${height.toFixed(1)} Z`;
    return { linePath: line, areaPath: area };
  }, [data, max, width, height]);

  return (
    <svg
      width={width}
      height={height}
      viewBox={`0 0 ${width} ${height}`}
      className={cn("shrink-0 overflow-visible", className)}
      role="img"
      aria-label={ariaLabel ?? "Trend sparkline"}
    >
      {areaPath && <path d={areaPath} fill={fillColor} />}
      {linePath && (
        <path
          d={linePath}
          fill="none"
          stroke={strokeColor}
          strokeWidth={1.5}
          strokeLinejoin="round"
          strokeLinecap="round"
        />
      )}
    </svg>
  );
});

export interface ChartSeries {
  id: string;
  label: string;
  data: number[];
  color?: string;
  fillColor?: string;
  dashed?: boolean;
}

export interface MetricChartProps {
  series: ChartSeries[];
  height?: number;
  fixedMax?: number;
  formatValue?: (val: number) => string;
  emptyMessage?: string;
  className?: string;
  ariaLabel?: string;
}

export const MetricChart = React.memo(function MetricChart({
  series,
  height = 148,
  fixedMax,
  formatValue = (v) => `${v.toFixed(1)}`,
  emptyMessage = "Waiting for live telemetry samples…",
  className,
  ariaLabel = "Telemetry chart",
}: MetricChartProps) {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const viewW = 600;
  const viewH = height;
  const padTop = 8;
  const padBottom = 8;
  const usableH = viewH - padTop - padBottom;

  const sampleCount = useMemo(
    () => Math.max(0, ...series.map((s) => s.data.length)),
    [series],
  );

  const ceiling = useMemo(() => {
    if (fixedMax !== undefined && fixedMax > 0) return fixedMax;
    let peak = 0;
    for (const s of series) {
      for (const v of s.data) {
        if (Number.isFinite(v) && v > peak) peak = v;
      }
    }
    return peak > 0 ? peak * 1.15 : 1;
  }, [series, fixedMax]);

  const paths = useMemo(() => {
    if (sampleCount < 2) return [];
    const stepX = viewW / (sampleCount - 1);

    return series.map((s, sIdx) => {
      const len = s.data.length;
      const offset = sampleCount - len;
      const pts = s.data.map((val, i) => {
        const clamped = Math.max(0, Math.min(ceiling, Number.isFinite(val) ? val : 0));
        const x = (i + offset) * stepX;
        const y = padTop + usableH - (clamped / ceiling) * usableH;
        return { x, y };
      });
      const line = pts
        .map((p, idx) => `${idx === 0 ? "M" : "L"}${p.x.toFixed(1)},${p.y.toFixed(1)}`)
        .join(" ");
      const firstX = pts[0]?.x ?? 0;
      const lastX = pts[pts.length - 1]?.x ?? viewW;
      const area =
        sIdx === 0 && pts.length >= 2
          ? `${line} L${lastX.toFixed(1)},${(viewH - padBottom).toFixed(1)} L${firstX.toFixed(1)},${(viewH - padBottom).toFixed(1)} Z`
          : "";
      return { series: s, line, area, pts };
    });
  }, [series, sampleCount, ceiling, usableH, viewH]);

  const gridLines = [0, 0.5, 1];

  return (
    <div className={cn("space-y-2", className)}>
      {/* Legend & Honest Peak Scale Header */}
      <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
        <div className="flex flex-wrap items-center gap-3">
          {series.map((s, idx) => {
            const color =
              s.color ??
              (idx === 0 ? "var(--chart-primary)" : "var(--chart-secondary)");
            const val =
              hoverIdx !== null
                ? s.data[hoverIdx]
                : s.data[s.data.length - 1];
            return (
              <span
                key={s.id}
                className="inline-flex items-center gap-1.5 text-ink-secondary"
              >
                <span
                  className="inline-block h-2 w-2 rounded-[2px]"
                  style={{ backgroundColor: color }}
                />
                <span>{s.label}:</span>
                <span className="font-mono font-medium text-ink-primary tabular">
                  {val !== undefined ? formatValue(val) : "—"}
                </span>
              </span>
            );
          })}
        </div>
        <span className="font-mono text-ink-tertiary tabular">
          Max: {formatValue(ceiling)}
        </span>
      </div>

      {/* SVG Plot */}
      {sampleCount < 2 ? (
        <div
          style={{ height }}
          className="flex items-center justify-center rounded-control border border-border-subtle bg-inset/50 text-[12px] text-ink-tertiary"
        >
          {emptyMessage}
        </div>
      ) : (
        <div className="relative">
          <svg
            viewBox={`0 0 ${viewW} ${viewH}`}
            preserveAspectRatio="none"
            style={{ height }}
            className="w-full rounded-control border border-border-subtle bg-inset/40"
            role="img"
            aria-label={ariaLabel}
            onMouseMove={(e) => {
              const rect = e.currentTarget.getBoundingClientRect();
              if (rect.width <= 0) return;
              const ratio = (e.clientX - rect.left) / rect.width;
              const idx = Math.max(
                0,
                Math.min(sampleCount - 1, Math.round(ratio * (sampleCount - 1))),
              );
              setHoverIdx(idx);
            }}
            onMouseLeave={() => setHoverIdx(null)}
          >
            {/* Horizontal hairline gridlines */}
            {gridLines.map((fraction) => {
              const y = padTop + usableH * fraction;
              return (
                <line
                  key={fraction}
                  x1={0}
                  x2={viewW}
                  y1={y}
                  y2={y}
                  stroke="var(--chart-grid)"
                  strokeWidth={1}
                  vectorEffect="non-scaling-stroke"
                />
              );
            })}

            {/* Area fill for primary series only */}
            {paths.map(
              (p) =>
                p.area && (
                  <path
                    key={`${p.series.id}-area`}
                    d={p.area}
                    fill={p.series.fillColor ?? "var(--chart-primary-fill)"}
                  />
                ),
            )}

            {/* 1.5px vector series lines */}
            {paths.map((p, idx) => (
              <path
                key={p.series.id}
                d={p.line}
                fill="none"
                stroke={
                  p.series.color ??
                  (idx === 0 ? "var(--chart-primary)" : "var(--chart-secondary)")
                }
                strokeWidth={1.5}
                strokeDasharray={p.series.dashed ? "4 3" : undefined}
                strokeLinejoin="round"
                strokeLinecap="round"
                vectorEffect="non-scaling-stroke"
              />
            ))}

            {/* Hover crosshair */}
            {hoverIdx !== null && sampleCount > 1 && (
              <line
                x1={(hoverIdx / (sampleCount - 1)) * viewW}
                x2={(hoverIdx / (sampleCount - 1)) * viewW}
                y1={0}
                y2={viewH}
                stroke="var(--border-strong)"
                strokeWidth={1}
                vectorEffect="non-scaling-stroke"
              />
            )}
          </svg>
        </div>
      )}
    </div>
  );
});
