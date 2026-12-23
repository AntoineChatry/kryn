import { create } from "zustand";
import type { Language } from "@/i18n";
import type { AppStatus, AutoBackup } from "@/lib/ipc";
import type { ThemeChoice } from "@/lib/theme";

/** Screens that actually exist. Add an entry only when its page is implemented. */
export type View = "dashboard" | "projects" | "sessions" | "plans" | "schedules" | "files" | "git" | "agents" | "providers" | "mcp" | "skills" | "monitoring" | "logs" | "settings";
export type Density = "compact" | "comfortable";

interface UiState {
  status: AppStatus | null;
  view: View;
  /** The first steps are shown instead of the Dashboard. */
  welcome: boolean;
  /** Git and Files screens: session whose copy is shown, `null` for the project folder. */
  gitSession: number | null;
  density: Density;
  /** `null` until the settings are read: the window keeps the night one meanwhile. */
  theme: ThemeChoice | null;
  /** `null`: the one of the system. */
  language: Language | null;
  sidebarCollapsed: boolean;
  /** Last failure to persist a setting; shown in the top bar. */
  persistError: string | null;
  /** Why the messages not sent yet were not read at startup. */
  unsentError: string | null;
  /** `null` until it is read. */
  autoBackup: AutoBackup | null;
  /** Bumped to remount the panel layout after a reset. */
  layoutEpoch: number;

  setStatus(s: AppStatus): void;
  setView(v: View): void;
  setWelcome(w: boolean): void;
  setGitSession(id: number | null): void;
  setDensity(d: Density): void;
  setTheme(t: ThemeChoice): void;
  setLanguage(l: Language | null): void;
  setSidebarCollapsed(c: boolean): void;
  setPersistError(e: string | null): void;
  setUnsentError(e: string | null): void;
  setAutoBackup(b: AutoBackup): void;
  bumpLayout(): void;
}

export const useUi = create<UiState>((set) => ({
  status: null,
  view: "dashboard",
  welcome: false,
  gitSession: null,
  density: "compact",
  theme: null,
  language: null,
  sidebarCollapsed: false,
  persistError: null,
  unsentError: null,
  autoBackup: null,
  layoutEpoch: 0,

  setStatus: (status) => set({ status }),
  setView: (view) => set({ view }),
  setWelcome: (welcome) => set({ welcome }),
  setGitSession: (gitSession) => set({ gitSession }),
  setDensity: (density) => set({ density }),
  setTheme: (theme) => set({ theme }),
  setLanguage: (language) => set({ language }),
  setSidebarCollapsed: (sidebarCollapsed) => set({ sidebarCollapsed }),
  setPersistError: (persistError) => set({ persistError }),
  setUnsentError: (unsentError) => set({ unsentError }),
  setAutoBackup: (autoBackup) => set({ autoBackup }),
  bumpLayout: () => set((s) => ({ layoutEpoch: s.layoutEpoch + 1 })),
}));
