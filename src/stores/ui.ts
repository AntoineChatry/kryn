import { create } from "zustand";
import type { Language } from "@/i18n";
import type { AppStatus } from "@/lib/ipc";

/** Screens that actually exist. Add an entry only when its page is implemented. */
export type View = "dashboard" | "projects" | "sessions" | "plans" | "git" | "agents" | "providers" | "mcp" | "monitoring" | "logs" | "settings";
export type Density = "compact" | "comfortable";

interface UiState {
  status: AppStatus | null;
  view: View;
  /** Git screen: session whose copy is shown, `null` for the project folder. */
  gitSession: number | null;
  density: Density;
  /** `null`: the one of the system. */
  language: Language | null;
  sidebarCollapsed: boolean;
  /** Last failure to persist a setting; shown in the top bar. */
  persistError: string | null;
  /** Bumped to remount the panel layout after a reset. */
  layoutEpoch: number;

  setStatus(s: AppStatus): void;
  setView(v: View): void;
  setGitSession(id: number | null): void;
  setDensity(d: Density): void;
  setLanguage(l: Language | null): void;
  setSidebarCollapsed(c: boolean): void;
  setPersistError(e: string | null): void;
  bumpLayout(): void;
}

export const useUi = create<UiState>((set) => ({
  status: null,
  view: "dashboard",
  gitSession: null,
  density: "compact",
  language: null,
  sidebarCollapsed: false,
  persistError: null,
  layoutEpoch: 0,

  setStatus: (status) => set({ status }),
  setView: (view) => set({ view }),
  setGitSession: (gitSession) => set({ gitSession }),
  setDensity: (density) => set({ density }),
  setLanguage: (language) => set({ language }),
  setSidebarCollapsed: (sidebarCollapsed) => set({ sidebarCollapsed }),
  setPersistError: (persistError) => set({ persistError }),
  bumpLayout: () => set((s) => ({ layoutEpoch: s.layoutEpoch + 1 })),
}));
