// Themes of the interface: palettes in globals.css (`html[data-theme]`), chosen in Settings.
import { ipc } from "@/lib/ipc";

export const THEMES = ["system", "night", "graphite", "light"] as const;
/** `system`: night or light, as Windows. */
export type ThemeChoice = (typeof THEMES)[number];
export type Theme = Exclude<ThemeChoice, "system">;

export const isThemeChoice = (x: unknown): x is ThemeChoice => THEMES.includes(x as ThemeChoice);

/** Background of each theme (`--background` in globals.css), for the window before it is drawn. */
const BACKGROUND: Record<Theme, string> = { night: "#08111d", graphite: "#161718", light: "#f6f8fb" };

export const isDark = (theme: Theme) => theme !== "light";

const systemDark = () => window.matchMedia("(prefers-color-scheme: dark)");

export function resolveTheme(choice: ThemeChoice): Theme {
  if (choice !== "system") return choice;
  return systemDark().matches ? "night" : "light";
}

let current: Theme = "night";
const listeners = new Set<(theme: Theme) => void>();

/** The theme shown now. */
export const currentTheme = () => current;

/** Called at each change of theme; returns the function that stops it. */
export function onTheme(f: (theme: Theme) => void): () => void {
  listeners.add(f);
  return () => listeners.delete(f);
}

function paint(theme: Theme) {
  const html = document.documentElement;
  html.dataset.theme = theme;
  html.classList.toggle("dark", isDark(theme));
  if (theme === current) return;
  current = theme;
  for (const f of listeners) f(theme);
}

let stopFollowing: (() => void) | null = null;
/** Counts the choices: the answer of the window for an older one is ignored. */
let choices = 0;

/** Copy of the choice, read before the settings at startup (`bootTheme`). */
const CACHE = "kryn.theme";

/** Before the first drawing: the theme chosen last time, without waiting for the settings. */
export function bootTheme() {
  let saved: unknown = null;
  try {
    saved = localStorage.getItem(CACHE);
  } catch {
    // No storage: the night theme until the settings are read.
  }
  if (isThemeChoice(saved)) paint(resolveTheme(saved));
}

/** Shows the chosen theme; "system" follows the changes of Windows. */
export function applyTheme(choice: ThemeChoice) {
  try {
    localStorage.setItem(CACHE, choice);
  } catch {
    // Only the start is slower to show the theme.
  }
  stopFollowing?.();
  stopFollowing = null;
  const mine = ++choices;
  const follows = choice === "system";
  const theme = resolveTheme(choice);
  paint(theme);
  /** Under "system", the theme of Windows changed: background of the window too. */
  const changed = () => {
    const now = resolveTheme("system");
    if (now === current) return;
    paint(now);
    void ipc.windowSetTheme(null, BACKGROUND[now]).catch(() => {});
  };
  // The title bar of Windows. It decides `prefers-color-scheme`: "system" gives it back to
  // Windows, and reads the theme again once done, as the previous choice may still have forced it.
  void ipc
    .windowSetTheme(follows ? null : isDark(theme), BACKGROUND[theme])
    .catch(() => {})
    .then(() => {
      if (follows && mine === choices) changed();
    });
  if (!follows) return;
  const media = systemDark();
  media.addEventListener("change", changed);
  stopFollowing = () => media.removeEventListener("change", changed);
}
