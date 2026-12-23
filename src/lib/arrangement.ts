// What the user shows of the interface, and in which order (Settings › Customization).
import { create } from "zustand";
import { KEYS, settings } from "@/lib/settings";
import type { View } from "@/stores/ui";

/** Screens of the menu in their usual order. Settings is not one of them: it cannot be hidden. */
export const MENU = ["dashboard", "projects", "sessions", "plans", "schedules", "files", "git", "agents", "providers", "mcp", "skills", "monitoring", "logs"] as const satisfies View[];
/** Blocks of the Dashboard. */
export const BLOCKS = ["sessions", "plans", "projects", "servers", "activity"] as const;
/** Buttons of the top bar. */
export const BUTTONS = ["run", "search", "sidebar", "terminal", "preview", "inspector", "settings"] as const;
/** Bottom of the menu. */
export const FOOTER = ["servers", "project"] as const;

export type Side = "left" | "right";
export type MenuView = (typeof MENU)[number];
export type Block = (typeof BLOCKS)[number];
export type TopButton = (typeof BUTTONS)[number];
export type Footer = (typeof FOOTER)[number];

export interface Arrangement {
  menu: MenuView[];
  menuHidden: MenuView[];
  blocks: Block[];
  blocksHidden: Block[];
  buttonsHidden: TopButton[];
  footerHidden: Footer[];
  /** Screen shown when Kryn starts. */
  start: MenuView;
  menuSide: Side;
  /** `right`: beside the page, if there is room (`TERMINAL_ROOM`). */
  terminalSide: "bottom" | "right";
  previewSide: Side;
  /** Sessions screen: the list, and the details of the session. */
  listSide: Side;
  inspectorSide: Side;
  inspector: boolean;
}

export const DEFAULTS: Arrangement = {
  menu: [...MENU],
  menuHidden: [],
  blocks: [...BLOCKS],
  blocksHidden: [],
  buttonsHidden: [],
  footerHidden: [],
  start: "dashboard",
  menuSide: "left",
  terminalSide: "bottom",
  previewSide: "right",
  listSide: "left",
  inspectorSide: "right",
  inspector: true,
};

const known = <T extends string>(all: readonly T[], saved: unknown): T[] =>
  Array.isArray(saved) ? all.filter((x) => saved.includes(x)) : [];

/** The order saved, with what a newer Kryn added after what precedes it usually. */
export function inOrder<T extends string>(all: readonly T[], saved: unknown): T[] {
  const out = Array.isArray(saved) ? [...new Set(saved)].filter((x): x is T => all.includes(x as T)) : [];
  all.forEach((x, i) => {
    if (!out.includes(x)) out.splice(i === 0 ? 0 : out.indexOf(all[i - 1]) + 1, 0, x);
  });
  return out;
}

export function readArrangement(v: unknown): Arrangement {
  const o = (typeof v === "object" && v !== null ? v : {}) as Record<string, unknown>;
  return {
    menu: inOrder(MENU, o.menu),
    menuHidden: known(MENU, o.menuHidden),
    blocks: inOrder(BLOCKS, o.blocks),
    blocksHidden: known(BLOCKS, o.blocksHidden),
    buttonsHidden: known(BUTTONS, o.buttonsHidden),
    footerHidden: known(FOOTER, o.footerHidden),
    start: MENU.find((x) => x === o.start) ?? DEFAULTS.start,
    menuSide: o.menuSide === "right" ? "right" : "left",
    terminalSide: o.terminalSide === "right" ? "right" : "bottom",
    previewSide: o.previewSide === "left" ? "left" : "right",
    listSide: o.listSide === "right" ? "right" : "left",
    inspectorSide: o.inspectorSide === "left" ? "left" : "right",
    inspector: o.inspector !== false,
  };
}

/** `list` with `item` at the place `to`. */
export function moved<T>(list: T[], item: T, to: number): T[] {
  const rest = list.filter((x) => x !== item);
  rest.splice(Math.max(0, to), 0, item);
  return rest;
}

/** Two blocks of half a width share a line only when they follow each other. */
export function isHalf(block: Block, shown: Block[]): boolean {
  const half = (b: Block | undefined) => b === "projects" || b === "servers";
  const i = shown.indexOf(block);
  return half(block) && (half(shown[i - 1]) || half(shown[i + 1]));
}

/** Smallest widths, in pixels: the terminal, the web preview, and a page beside them. */
export const TERMINAL_MIN = 320;
export const PREVIEW_MIN = 320;
const PAGE_MIN = 550;

/** The terminal goes beside the page only if everything fits in `width`; under it otherwise. */
export const terminalFits = (width: number, preview: boolean) => width >= PAGE_MIN + TERMINAL_MIN + (preview ? PREVIEW_MIN : 0) + 2;

export const isDefault = (a: Arrangement) => JSON.stringify(a) === JSON.stringify(DEFAULTS);

export const useArrangement = create<
  Arrangement & {
    load(): void;
    change(part: Partial<Arrangement>): void;
    reset(): void;
  }
>((set, get) => ({
  ...DEFAULTS,
  load: () => set(readArrangement(settings.get<unknown>(KEYS.arrangement, null))),
  change(part) {
    const next = readArrangement({ ...get(), ...part });
    set(next);
    if (isDefault(next)) void settings.remove(KEYS.arrangement);
    else settings.set(KEYS.arrangement, next);
  },
  reset: () => get().change(DEFAULTS),
}));
