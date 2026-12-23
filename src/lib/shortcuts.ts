import { useEffect } from "react";
import { create } from "zustand";
import { t } from "@/i18n";
import { KEYS, settings } from "@/lib/settings";
import type { View } from "@/stores/ui";

export type ShortcutAction = { type: "toggleSidebar" } | { type: "toggleTerminal" } | { type: "togglePreview" } | { type: "toggleInspector" } | { type: "search" } | { type: "go"; view: View };

/** Keys of a shortcut, as pressed. */
export interface Binding {
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  /** `KeyboardEvent.key` in lower case: what the keyboard writes ("&" for 1 on a French one). */
  key: string;
  /** `KeyboardEvent.code`: the place of the key. */
  code: string;
  /** Shown instead of the key. */
  label?: string;
}

export interface ShortcutDef {
  /** Saved in `ui.shortcuts`. */
  id: string;
  action: ShortcutAction;
  /** `null`: none until the user gives one. */
  default: Binding | null;
}

const ctrl = (key: string, code: string, label?: string): Binding => ({ ctrl: true, alt: false, shift: false, key, code, label });
const go = (view: View, digit: string): ShortcutDef => ({
  id: `go.${view}`,
  action: { type: "go", view },
  default: ctrl(digit, `Digit${digit}`),
});

/** Single source of truth: used by the handler and listed in Settings. */
export const SHORTCUTS: ShortcutDef[] = [
  // The key left of "1", whatever the keyboard writes with it ("²" on a French one).
  { id: "toggleTerminal", action: { type: "toggleTerminal" }, default: ctrl("`", "Backquote", "` (²)") },
  { id: "toggleSidebar", action: { type: "toggleSidebar" }, default: ctrl("b", "KeyB") },
  { id: "search", action: { type: "search" }, default: ctrl("k", "KeyK") },
  go("dashboard", "1"),
  go("projects", "2"),
  go("sessions", "3"),
  go("git", "4"),
  go("agents", "5"),
  go("providers", "6"),
  go("plans", "7"),
  go("mcp", "8"),
  go("monitoring", "9"),
  go("logs", "0"),
  // The digits are taken.
  { id: "go.schedules", action: { type: "go", view: "schedules" }, default: null },
  { id: "go.files", action: { type: "go", view: "files" }, default: null },
  { id: "togglePreview", action: { type: "togglePreview" }, default: null },
  { id: "toggleInspector", action: { type: "toggleInspector" }, default: null },
  { id: "go.skills", action: { type: "go", view: "skills" }, default: null },
  { id: "go.settings", action: { type: "go", view: "settings" }, default: ctrl(",", "Comma") },
];

/** Changes of the user: a binding, or `null` for none. Absent: the default. */
export type Overrides = Record<string, Binding | null>;

const letter = (key: string) => /^[a-z]$/.test(key);

/**
 * A letter is found by what the keyboard writes (Ctrl+B is Ctrl+B on any layout); another key
 * also by its place, so the digits work on a French keyboard, and the keypad too.
 */
export function matches(b: Binding, e: KeyboardEvent): boolean {
  if (e.ctrlKey !== b.ctrl || e.altKey !== b.alt || e.shiftKey !== b.shift || e.metaKey) return false;
  if (e.key.toLowerCase() === b.key) return true;
  if (letter(b.key)) return false;
  return e.code === b.code || (b.code.startsWith("Digit") && e.code === `Numpad${b.code.slice(5)}`);
}

export const sameKeys = (a: Binding, b: Binding) =>
  a.ctrl === b.ctrl && a.alt === b.alt && a.shift === b.shift && (a.key === b.key || (!letter(a.key) && a.code === b.code));

export function bindingLabel(b: Binding): string {
  const key = b.label ?? (b.code.startsWith("Digit") ? b.code.slice(5) : b.key.length === 1 ? b.key.toUpperCase() : b.key);
  return [b.ctrl && "Ctrl", b.alt && "Alt", b.shift && "Shift", key].filter(Boolean).join("+");
}

export const bindingOf = (def: ShortcutDef, o: Overrides): Binding | null => (def.id in o ? o[def.id] : def.default);

export function findShortcut(e: KeyboardEvent, o: Overrides): ShortcutDef | undefined {
  return SHORTCUTS.find((s) => {
    const b = bindingOf(s, o);
    return b !== null && matches(b, e);
  });
}

const MODIFIERS = new Set(["Control", "Shift", "Alt", "Meta", "AltGraph", "OS"]);
/** Kept for editing text. */
const EDITING = new Set(["c", "v", "x", "a", "z", "y", "s"]);
/** Kept for the search in the terminal that has the keyboard. */
export const TERMINAL_SEARCH: Binding = { ctrl: true, alt: false, shift: true, key: "f", code: "KeyF" };

export type Recorded =
  | { kind: "wait" }
  | { kind: "cancel" }
  | { kind: "ok"; binding: Binding }
  | { kind: "error"; error: string };

/** What a key pressed while recording the shortcut `id` gives. */
export function record(e: KeyboardEvent, id: string, o: Overrides): Recorded {
  if (MODIFIERS.has(e.key)) return { kind: "wait" };
  if (e.key === "Escape" && !e.ctrlKey && !e.altKey && !e.shiftKey) return { kind: "cancel" };
  const binding: Binding = { ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey, key: e.key.toLowerCase(), code: e.code };
  if (!binding.ctrl && !binding.alt && !/^F\d{1,2}$/.test(e.code)) return { kind: "error", error: t("shortcuts.needsModifier") };
  if (binding.ctrl && !binding.alt && EDITING.has(binding.key))
    return { kind: "error", error: t("shortcuts.reserved", { keys: bindingLabel(binding) }) };
  if (sameKeys(binding, TERMINAL_SEARCH)) return { kind: "error", error: t("shortcuts.taken", { action: t("terminals.search") }) };
  const taken = SHORTCUTS.find((s) => {
    const b = bindingOf(s, o);
    return s.id !== id && b !== null && sameKeys(b, binding);
  });
  if (taken) return { kind: "error", error: t("shortcuts.taken", { action: describeShortcut(taken.action) }) };
  return { kind: "ok", binding };
}

/** `null` when it is not one. */
function readBinding(v: unknown): Binding | null {
  if (typeof v !== "object" || v === null) return null;
  const o = v as Record<string, unknown>;
  const flags = ["ctrl", "alt", "shift"].every((k) => typeof o[k] === "boolean");
  if (!flags || typeof o.key !== "string" || !o.key || typeof o.code !== "string") return null;
  return { ctrl: o.ctrl as boolean, alt: o.alt as boolean, shift: o.shift as boolean, key: o.key, code: o.code };
}

export function readOverrides(v: unknown): Overrides {
  if (typeof v !== "object" || v === null) return {};
  const out: Overrides = {};
  for (const s of SHORTCUTS) {
    const x = (v as Record<string, unknown>)[s.id];
    if (x === null) out[s.id] = null;
    else if (x !== undefined) {
      const b = readBinding(x);
      if (b) out[s.id] = b;
    }
  }
  return out;
}

export const useShortcutKeys = create<{
  overrides: Overrides;
  load(): void;
  /** `undefined`: back to the default. */
  change(id: string, b: Binding | null | undefined): void;
  reset(): void;
}>((set, get) => {
  const save = (overrides: Overrides) => {
    set({ overrides });
    if (Object.keys(overrides).length === 0) void settings.remove(KEYS.shortcuts);
    else settings.set(KEYS.shortcuts, overrides);
  };
  return {
    overrides: {},
    load: () => set({ overrides: readOverrides(settings.get<unknown>(KEYS.shortcuts, null)) }),
    change(id, b) {
      const { [id]: _old, ...rest } = get().overrides;
      save(b === undefined ? rest : { ...rest, [id]: b });
    },
    reset: () => save({}),
  };
});

const terminalDef = SHORTCUTS[0];

/** The shortcut that shows or hides the terminals, also caught inside one. */
export const isToggleTerminal = (e: KeyboardEvent) => {
  const b = bindingOf(terminalDef, useShortcutKeys.getState().overrides);
  return b !== null && matches(b, e);
};

/** Also caught inside a terminal, after `isToggleTerminal`, which may have had these keys before. */
export const isTerminalSearch = (e: KeyboardEvent) => matches(TERMINAL_SEARCH, e);

/** " (Ctrl+…)" for a title, or nothing when the action has no shortcut. */
export function useShortcutHint(id: string): string {
  const def = SHORTCUTS.find((s) => s.id === id);
  const b = useShortcutKeys((s) => (def ? bindingOf(def, s.overrides) : null));
  return b ? ` (${bindingLabel(b)})` : "";
}

export const describeShortcut = (a: ShortcutAction) =>
  a.type === "go" ? t(`nav.${a.view}`) : a.type === "toggleTerminal" ? t("terminals.toggle") : a.type === "togglePreview" ? t("preview.toggle") : a.type === "toggleInspector" ? t("inspector.toggle") : a.type === "search" ? t("search.title") : t("sidebar.toggle");

export function useShortcuts(run: (a: ShortcutAction) => void) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const s = findShortcut(e, useShortcutKeys.getState().overrides);
      if (!s) return;
      // In a terminal the other keys are for the shell (Ctrl+B, Ctrl+1…).
      const typing = e.target instanceof Element && e.target.closest(".xterm") !== null;
      if (typing && s !== terminalDef) return;
      e.preventDefault();
      run(s.action);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [run]);
}
