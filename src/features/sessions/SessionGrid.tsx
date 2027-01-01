import { memo, useEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent as ReactPointerEvent } from "react";
import { t } from "@/i18n";
import type { Session } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { canSplit, evenRow, movePanel, panelIds, resizePanel, resizeRows, type Grid, type Side } from "@/stores/session-panels";
import { useSessions } from "@/stores/sessions";
import { Conversation } from "./Conversation";

/** Width kept by each column beyond two: the rest is reached by scrolling. */
const COLUMN = 300;
/** Least size of a panel made smaller by the user. */
const MIN_WIDTH = 220;
/** Its header, its message box on several lines and a little of the conversation. Two rows that need more scroll. */
const MIN_HEIGHT = 260;
/** Where the second row starts, whatever the height of the window. */
const TOP = (top: number) => `clamp(${MIN_HEIGHT}px, ${percent(top)}, 100% - ${MIN_HEIGHT}px)`;
/** Pixels before a press on a header becomes a move: a click still renames or selects. */
const DRAG_START = 6;

const percent = (n: number) => `${n * 100}%`;

/** Not drawn again while the borders move, only its box changes. */
const Cell = memo(function Cell({ session, alone, onEnlarge, onDrag }: { session: Session; alone: boolean; onEnlarge(id: number): void; onDrag(id: number, e: ReactPointerEvent): void }) {
  const id = session.id;
  const panel = useMemo(
    () => ({ onEnlarge: () => onEnlarge(id), onClose: () => useSessions.getState().closePanel(id), onDrag: (e: ReactPointerEvent) => onDrag(id, e) }),
    [id, onEnlarge, onDrag],
  );
  return <Conversation session={session} panel={alone ? undefined : panel} />;
});

/** A border that the mouse, or the arrows of the keyboard, move. `onMove`: pixels since the start, `null` once over. */
function Border({ vertical, style, onMove, onEven }: { vertical: boolean; style: React.CSSProperties; onMove(px: number | null): void; onEven(): void }) {
  const from = useRef<number | null>(null);
  const at = (e: ReactPointerEvent) => (vertical ? e.clientX : e.clientY);
  const stop = () => {
    if (from.current === null) return;
    from.current = null;
    onMove(null);
  };
  return (
    <div
      role="separator"
      tabIndex={0}
      aria-orientation={vertical ? "vertical" : "horizontal"}
      aria-label={t("sessions.resizePanel")}
      title={t("sessions.resizePanel")}
      style={style}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        from.current = at(e);
      }}
      onPointerMove={(e) => from.current !== null && onMove(at(e) - from.current)}
      onPointerUp={stop}
      onLostPointerCapture={stop}
      onDoubleClick={onEven}
      onKeyDown={(e: KeyboardEvent) => {
        const step = e.key === (vertical ? "ArrowLeft" : "ArrowUp") ? -20 : e.key === (vertical ? "ArrowRight" : "ArrowDown") ? 20 : 0;
        if (step === 0) return;
        e.preventDefault();
        onMove(step);
        onMove(null);
      }}
      className={cn(
        "absolute z-10 touch-none outline-none transition-colors hover:bg-primary/60 focus-visible:bg-primary/60 active:bg-primary/60",
        vertical ? "w-[5px] -translate-x-[3px] cursor-col-resize" : "h-[5px] w-full -translate-y-[3px] cursor-row-resize",
      )}
    />
  );
}

interface Drop {
  target: number;
  side: Side;
}

/**
 * Sessions side by side. Their order on the screen only changes the place of their box: the conversations
 * are always in the same order in the page, so that a move neither starts them again nor scrolls them.
 */
export function SessionGrid({ grid: saved, sessions, onEnlarge }: { grid: Grid; sessions: Session[]; onEnlarge(id: number): void }) {
  const { arrange } = useSessions.getState();
  /** While a border moves: kept once it is released, unless a session came or went meanwhile. */
  const [sizing, setSizing] = useState<{ from: Grid; to: Grid } | null>(null);
  const live = useRef<typeof sizing>(null);
  const grid = sizing?.from === saved ? sizing.to : saved;
  const inner = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<{ id: number; x: number; y: number; state: "pressed" | "moving" | "given up" } | null>(null);
  const [drop, setDrop] = useState<Drop | null>(null);

  const size = (next: (from: Grid, width: number, height: number) => Grid) => (px: number | null) => {
    if (px === null) {
      if (live.current?.from === saved) arrange(live.current.to);
      live.current = null;
      return setSizing(null);
    }
    const box = inner.current?.getBoundingClientRect();
    if (!box) return;
    live.current = { from: saved, to: next(saved, box.width, box.height) };
    setSizing(live.current);
  };

  const [onDrag] = useState(() => (id: number, e: ReactPointerEvent) => {
    if (e.button === 0 && !(e.target as Element).closest("input")) setDrag({ id, x: e.clientX, y: e.clientY, state: "pressed" });
  });
  useEffect(() => {
    if (!drag) return;
    let { state } = drag;
    const find = (x: number, y: number): Drop | null => {
      for (const el of inner.current?.querySelectorAll<HTMLElement>(":scope > [data-cell]") ?? []) {
        const r = el.getBoundingClientRect();
        if (x < r.left || x >= r.right || y < r.top || y >= r.bottom) continue;
        const target = Number(el.dataset.cell);
        if (target === drag.id) return null;
        const [h, v] = [(x - r.left) / r.width, (y - r.top) / r.height];
        if (canSplit(saved, drag.id) && (v < 0.2 || v > 0.8)) return { target, side: v < 0.2 ? "above" : "below" };
        return { target, side: h < 0.25 ? "left" : h > 0.75 ? "right" : "swap" };
      }
      return null;
    };
    const onMove = (e: PointerEvent) => {
      if (state === "given up" || (state === "pressed" && Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < DRAG_START)) return;
      if (state === "pressed") setDrag({ ...drag, state: "moving" });
      state = "moving";
      // The sessions out of sight come closer.
      const view = inner.current?.parentElement;
      const box = view?.getBoundingClientRect();
      if (view && box) {
        view.scrollLeft += e.clientX < box.left + 30 ? -20 : e.clientX > box.right - 30 ? 20 : 0;
        view.scrollTop += e.clientY < box.top + 30 ? -20 : e.clientY > box.bottom - 30 ? 20 : 0;
      }
      const next = find(e.clientX, e.clientY);
      setDrop((old) => (old?.target === next?.target && old?.side === next?.side ? old : next));
    };
    const end = () => {
      setDrag(null);
      setDrop(null);
    };
    const onUp = (e: PointerEvent) => {
      if (state !== "pressed") {
        // The release is not a click on the header, nor on what is under it.
        const swallow = (c: MouseEvent) => (c.stopPropagation(), c.preventDefault());
        window.addEventListener("click", swallow, { capture: true, once: true });
        setTimeout(() => window.removeEventListener("click", swallow, { capture: true }));
        const to = state === "moving" ? find(e.clientX, e.clientY) : null;
        if (to) arrange(movePanel(saved, drag.id, to.target, to.side));
      }
      end();
    };
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape" || state !== "moving") return;
      // Only the move: elsewhere Escape may close or stop something.
      e.preventDefault();
      e.stopPropagation();
      // Until the release, which would otherwise be a click.
      state = "given up";
      setDrag({ ...drag, state });
      setDrop(null);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", end);
    window.addEventListener("blur", end);
    window.addEventListener("keydown", onKey, { capture: true });
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", end);
      window.removeEventListener("blur", end);
      window.removeEventListener("keydown", onKey, { capture: true });
    };
  }, [drag, saved, arrange]);

  const two = grid.rows.length === 2;
  const middle = TOP(grid.top);
  const boxes = grid.rows.flatMap((row, r) => {
    let left = 0;
    return row.map((p, i) => {
      const box = { id: p.id, row: r, at: i, left, width: p.size, top: r === 0 ? "0%" : middle, height: !two ? "100%" : r === 0 ? middle : `100% - ${middle}` };
      left += p.size;
      return box;
    });
  });
  const columns = Math.max(0, ...grid.rows.map((row) => row.length));
  const alone = panelIds(grid).length === 1;
  const over = drop && boxes.find((b) => b.id === drop.target);
  const place =
    over &&
    (drop.side === "above" || drop.side === "below"
      ? { left: 0, width: "100%", top: drop.side === "above" ? 0 : "50%", height: "50%" }
      : {
          left: percent(over.left + (drop.side === "right" ? over.width / 2 : 0)),
          width: percent(drop.side === "swap" ? over.width : over.width / 2),
          top: over.top,
          height: `calc(${over.height})`,
        });

  return (
    <div className="h-full overflow-auto">
      <div ref={inner} className={cn("relative h-full bg-border", drag?.state === "moving" && "cursor-grabbing select-none")} style={{ minWidth: columns > 2 ? columns * COLUMN : undefined, minHeight: grid.rows.length * MIN_HEIGHT }}>
        {sessions
          .filter((s) => boxes.some((b) => b.id === s.id))
          .sort((a, b) => a.id - b.id)
          .map((s) => {
            const b = boxes.find((x) => x.id === s.id)!;
            return (
              <div
                key={s.id}
                data-cell={s.id}
                // Its message box may still need more, in a narrow column: the panel then scrolls. Its lists follow its height (`cqh`).
                className={cn("absolute overflow-x-hidden overflow-y-auto [container-type:size]", drag?.state === "moving" && drag.id === s.id && "opacity-50")}
                // One pixel of the border shows before each panel but the first.
                style={{
                  left: `calc(${percent(b.left)} + ${b.at > 0 ? 1 : 0}px)`,
                  width: `calc(${percent(b.width)} - ${b.at > 0 ? 1 : 0}px)`,
                  top: `calc(${b.top} + ${b.row}px)`,
                  height: `calc(${b.height} - ${b.row}px)`,
                }}
              >
                <Cell session={s} alone={alone} onEnlarge={onEnlarge} onDrag={onDrag} />
              </div>
            );
          })}
        {boxes
          .filter((b) => b.at > 0)
          .map((b) => (
            <Border
              key={`${b.row}-${b.at}`}
              vertical
              style={{ left: percent(b.left), top: b.top, height: `calc(${b.height})` }}
              onMove={(px) => size((from, width) => resizePanel(from, b.row, b.at, (px ?? 0) / width, MIN_WIDTH / width))(px)}
              onEven={() => arrange(evenRow(saved, b.row))}
            />
          ))}
        {two && (
          <Border
            vertical={false}
            style={{ top: middle }}
            onMove={(px) =>
              size((from, _, height) => {
                const min = MIN_HEIGHT / height;
                // No room to move: what was chosen in a higher window stays.
                if (min >= 0.5) return from;
                // From where it is on the screen.
                return resizeRows({ ...from, top: Math.min(Math.max(from.top, min), 1 - min) }, (px ?? 0) / height, min);
              })(px)
            }
            onEven={() => arrange({ ...saved, top: 0.5 })}
          />
        )}
        {place && <div className="pointer-events-none absolute z-30 border-2 border-primary bg-primary/15" style={place} />}
      </div>
    </div>
  );
}
