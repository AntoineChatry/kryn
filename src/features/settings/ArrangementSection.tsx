import { GripVertical, LayoutTemplate } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { t } from "@/i18n";
import { BUTTONS, FOOTER, isDefault, moved, useArrangement, type Block, type Footer, type MenuView, type Side, type TopButton } from "@/lib/arrangement";
import { cn } from "@/lib/utils";

const BLOCK_LABEL: Record<Block, () => string> = {
  sessions: () => t("dashboard.activeSessions"),
  plans: () => t("dashboard.plans"),
  projects: () => t("dashboard.recentProjects"),
  servers: () => t("dashboard.localRuntime"),
  activity: () => t("dashboard.recentActivity"),
};
const BUTTON_LABEL: Record<TopButton, () => string> = {
  run: () => t("run.title"),
  search: () => t("search.title"),
  sidebar: () => t("sidebar.toggle"),
  terminal: () => t("terminals.toggle"),
  preview: () => t("preview.toggle"),
  inspector: () => t("inspector.toggle"),
  settings: () => t("topbar.settings"),
};
const FOOTER_LABEL: Record<Footer, () => string> = {
  servers: () => t("sidebar.runtime"),
  project: () => t("sidebar.currentProject"),
};

/** Items with a switch each; with `onMove`, also moved with the mouse or the arrows. */
function Items<T extends string>({ items, hidden, label, onHidden, onMove }: {
  items: readonly T[];
  hidden: T[];
  label(item: T): string;
  onHidden(hidden: T[]): void;
  onMove?(items: T[]): void;
}) {
  const list = useRef<HTMLUListElement>(null);
  const [dragged, setDragged] = useState<T | null>(null);
  /** Moved: the browser takes the focus away from a row that changes place. */
  const focus = useRef<T | null>(null);
  const move = useRef<(y: number) => void>(() => {});
  move.current = (y) => {
    if (dragged === null || !list.current) return;
    const others = [...list.current.children].filter((_, i) => items[i] !== dragged);
    const to = others.filter((row) => row.getBoundingClientRect().top + row.getBoundingClientRect().height / 2 < y).length;
    if (items.indexOf(dragged) === to) return;
    focus.current = dragged;
    onMove?.(moved([...items], dragged, to));
  };

  // Not the drag and drop of the browser: the window keeps it for the files.
  useEffect(() => {
    if (dragged === null) return;
    const stop = () => setDragged(null);
    const onPointer = (e: PointerEvent) => (e.buttons === 0 ? stop() : move.current(e.clientY));
    window.addEventListener("pointermove", onPointer);
    window.addEventListener("pointerup", stop);
    window.addEventListener("pointercancel", stop);
    window.addEventListener("blur", stop);
    return () => {
      window.removeEventListener("pointermove", onPointer);
      window.removeEventListener("pointerup", stop);
      window.removeEventListener("pointercancel", stop);
      window.removeEventListener("blur", stop);
    };
  }, [dragged]);

  useEffect(() => {
    if (focus.current === null) return;
    list.current?.children[items.indexOf(focus.current)]?.querySelector("button")?.focus();
    focus.current = null;
  }, [items]);

  return (
    <ul ref={list} className="flex flex-col">
      {items.map((x) => {
        const off = hidden.includes(x);
        return (
          <li key={x} className={cn("flex h-7 items-center gap-2 rounded-md px-1", dragged === x && "bg-accent")}>
            {onMove && (
              <button
                type="button"
                title={t("arrangement.move")}
                aria-label={`${label(x)} : ${t("arrangement.move")}`}
                onPointerDown={(e) => {
                  if (e.button !== 0) return;
                  // No selection of the texts meanwhile.
                  e.preventDefault();
                  e.currentTarget.focus();
                  setDragged(x);
                }}
                onKeyDown={(e) => {
                  const step = e.key === "ArrowUp" ? -1 : e.key === "ArrowDown" ? 1 : 0;
                  const to = items.indexOf(x) + step;
                  if (step === 0) return;
                  e.preventDefault();
                  if (to < 0 || to >= items.length) return;
                  focus.current = x;
                  onMove(moved([...items], x, to));
                }}
                className="cursor-grab touch-none rounded p-0.5 text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring active:cursor-grabbing"
              >
                <GripVertical className="size-3.5" />
              </button>
            )}
            <span className={cn("min-w-0 flex-1 truncate", off && "text-muted-foreground")}>{label(x)}</span>
            <Switch checked={!off} label={label(x)} onChange={(on) => onHidden(on ? hidden.filter((h) => h !== x) : [...hidden, x])} />
          </li>
        );
      })}
    </ul>
  );
}

function Part({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1">
      <h3 className="text-xs font-medium text-muted-foreground">{title}</h3>
      {children}
      {hint && <p className="text-xs text-muted-foreground">{hint}</p>}
    </div>
  );
}

const placeName = (p: Side | "bottom" | "hidden") => t(`arrangement.place.${p}`);

/** Where a panel goes. */
function Place<T extends Side | "bottom" | "hidden">({ label, value, places, onChange }: { label: string; value: T; places: readonly T[]; onChange(place: T): void }) {
  return (
    <div className="flex items-center gap-4">
      <span className="w-[12.5rem] shrink-0">{label}</span>
      <div role="group" aria-label={label} className="inline-flex rounded-md border border-border p-0.5">
        {places.map((p) => (
          <button
            key={p}
            type="button"
            aria-pressed={p === value}
            onClick={() => onChange(p)}
            className={cn("rounded-sm px-3 py-1 text-xs", p === value ? "bg-accent text-foreground" : "text-muted-foreground hover:text-foreground")}
          >
            {placeName(p)}
          </button>
        ))}
      </div>
    </div>
  );
}

const SIDES = ["left", "right"] as const;

/** Where the panels are, what is shown of the menu, the top bar and the Dashboard, and in which order. */
export function ArrangementSection() {
  const a = useArrangement();
  const { change } = a;
  const screen = (v: MenuView) => t(`nav.${v}`);
  const { load: _l, change: _c, reset: _r, ...values } = a;
  return (
    <SectionCard icon={LayoutTemplate} title={t("arrangement.title")}>
      <div className="flex flex-col gap-4 px-3 py-3">
        <p className="text-xs text-muted-foreground">{t("arrangement.intro")}</p>
        <div className="flex items-center gap-4">
          <span className="w-[12.5rem] shrink-0 text-muted-foreground">{t("arrangement.start")}</span>
          <select
            name="start"
            value={a.start}
            onChange={(e) => change({ start: e.target.value as MenuView })}
            className="h-7 rounded-md border border-input bg-input/30 px-2 text-xs outline-none focus-visible:border-ring"
          >
            {a.menu.map((v) => (
              <option key={v} value={v}>
                {screen(v)}
              </option>
            ))}
          </select>
        </div>
        <Part title={t("arrangement.panels")} hint={t("arrangement.panelsHint")}>
          <div className="flex flex-col gap-1.5 py-1">
            <Place label={t("arrangement.menu")} value={a.menuSide} places={SIDES} onChange={(menuSide) => change({ menuSide })} />
            <Place label={t("arrangement.terminal")} value={a.terminalSide} places={["bottom", "right"] as const} onChange={(terminalSide) => change({ terminalSide })} />
            <Place label={t("preview.title")} value={a.previewSide} places={SIDES} onChange={(previewSide) => change({ previewSide })} />
            <Place label={t("arrangement.list")} value={a.listSide} places={SIDES} onChange={(listSide) => change({ listSide })} />
            <Place
              label={t("arrangement.inspector")}
              value={a.inspector ? a.inspectorSide : "hidden"}
              places={["left", "right", "hidden"] as const}
              onChange={(p) => change(p === "hidden" ? { inspector: false } : { inspector: true, inspectorSide: p })}
            />
          </div>
        </Part>
        <div className="grid grid-cols-2 gap-x-8">
          <Part title={t("arrangement.menu")} hint={t("arrangement.menuHint")}>
            <Items items={a.menu} hidden={a.menuHidden} label={screen} onMove={(menu) => change({ menu })} onHidden={(menuHidden) => change({ menuHidden })} />
          </Part>
          <div className="flex flex-col gap-4">
            <Part title={t("nav.dashboard")} hint={t("arrangement.blocksHint")}>
              <Items items={a.blocks} hidden={a.blocksHidden} label={(b) => BLOCK_LABEL[b]()} onMove={(blocks) => change({ blocks })} onHidden={(blocksHidden) => change({ blocksHidden })} />
            </Part>
            <Part title={t("arrangement.buttons")}>
              <Items items={BUTTONS} hidden={a.buttonsHidden} label={(b) => BUTTON_LABEL[b]()} onHidden={(buttonsHidden) => change({ buttonsHidden })} />
            </Part>
            <Part title={t("arrangement.footer")}>
              <Items items={FOOTER} hidden={a.footerHidden} label={(f) => FOOTER_LABEL[f]()} onHidden={(footerHidden) => change({ footerHidden })} />
            </Part>
          </div>
        </div>
        <div>
          <Button variant="outline" size="sm" disabled={isDefault(values)} onClick={a.reset}>
            {t("arrangement.reset")}
          </Button>
        </div>
      </div>
    </SectionCard>
  );
}
