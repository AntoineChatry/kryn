import { useState } from "react";
import { formatPercent, t } from "@/i18n";

export interface Point {
  at: number;
  /** Percent; `null`: not measured. */
  value: number | null;
}

/** Length of the curve, which ends at the last measure. */
export const SHOWN_MS = 120_000;
/** Beyond this between two measures, the line is cut: nothing was measured in between. */
export const GAP_MS = 6_000;

/** Parts of the line, in a box of 100 by 100. */
export function lines(points: Point[]): [number, number][][] {
  const end = points.at(-1)?.at ?? 0;
  const out: [number, number][][] = [];
  let previous: number | null = null;
  for (const p of points) {
    if (p.value === null) {
      previous = null;
      continue;
    }
    if (previous === null || p.at - previous > GAP_MS) out.push([]);
    out.at(-1)!.push([100 - ((end - p.at) / SHOWN_MS) * 100, 100 - Math.min(100, Math.max(0, p.value))]);
    previous = p.at;
  }
  return out;
}

/** Curve of the last two minutes, from 0 to 100%. The last value is written above it. */
export function History({ points, label }: { points: Point[]; label: string }) {
  const [x, setX] = useState<number | null>(null);
  const end = points.at(-1)?.at ?? 0;
  const left = (p: Point) => 100 - ((end - p.at) / SHOWN_MS) * 100;
  const measured = points.filter((p) => p.value !== null);
  const hovered =
    x === null || measured.length === 0 ? null : measured.reduce((a, b) => (Math.abs(left(b) - x) < Math.abs(left(a) - x) ? b : a));
  const ago = hovered ? Math.round((end - hovered.at) / 1000) : 0;

  return (
    <div
      className="relative mt-1 h-12"
      onPointerMove={(e) => {
        const box = e.currentTarget.getBoundingClientRect();
        setX(((e.clientX - box.left) / box.width) * 100);
      }}
      onPointerLeave={() => setX(null)}
    >
      <svg role="img" aria-label={label} viewBox="0 0 100 100" preserveAspectRatio="none" className="size-full overflow-visible">
        <line x1="0" x2="100" y1="100" y2="100" stroke="var(--border)" vectorEffect="non-scaling-stroke" />
        <line x1="0" x2="100" y1="0" y2="0" stroke="var(--border)" vectorEffect="non-scaling-stroke" />
        {lines(points).map((l) => (
          <g key={l[0][0]}>
            <path d={`M${l[0][0]},100 L${l.map((p) => p.join(",")).join(" L")} L${l.at(-1)![0]},100 Z`} fill="var(--primary)" fillOpacity="0.1" />
            <polyline
              points={l.map((p) => p.join(",")).join(" ")}
              fill="none"
              stroke="var(--primary)"
              strokeWidth="2"
              strokeLinejoin="round"
              strokeLinecap="round"
              vectorEffect="non-scaling-stroke"
            />
          </g>
        ))}
        {hovered && <line x1={left(hovered)} x2={left(hovered)} y1="0" y2="100" stroke="var(--muted-foreground)" vectorEffect="non-scaling-stroke" />}
      </svg>
      {hovered && (
        <div
          className="pointer-events-none absolute bottom-full mb-1 -translate-x-1/2 rounded-md border border-border bg-popover px-2 py-1 text-xs whitespace-nowrap"
          style={{ left: `clamp(3.5rem, ${left(hovered)}%, calc(100% - 3.5rem))` }}
        >
          <span className="font-medium">{formatPercent(hovered.value!)}</span>{" "}
          <span className="text-muted-foreground">{ago > 0 ? t("monitoring.ago", { n: ago }) : t("monitoring.now")}</span>
        </div>
      )}
    </div>
  );
}
