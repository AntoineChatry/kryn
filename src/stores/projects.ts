import { create } from "zustand";
import { errorMessage, ipc, type GitStatus, type Project } from "@/lib/ipc";
import { KEYS, settings } from "@/lib/settings";
import { useDrafts } from "./drafts";

type GitEntry = { loading: true } | { loading: false; status: GitStatus } | { loading: false; error: string };

interface ProjectsState {
  projects: Project[];
  currentId: number | null;
  git: Record<number, GitEntry>;
  /** Last action error, shown on the Projects page. */
  error: string | null;

  load(): Promise<void>;
  /** Reads the list again. */
  reload(): Promise<void>;
  pickAndAdd(): Promise<Project | null>;
  remove(id: number): Promise<void>;
  /** `null`: closes the project, for the conversations without one. */
  open(id: number | null): Promise<void>;
  openFolder(id: number): Promise<void>;
  refreshGit(id: number): Promise<void>;
  clearError(): void;
}

export const useProjects = create<ProjectsState>((set, get) => {
  const fail = (e: unknown) => set({ error: errorMessage(e) });
  const reload = async () => set({ projects: await ipc.projectsList() });

  return {
    projects: [],
    currentId: null,
    git: {},
    error: null,

    async load() {
      const projects = await ipc.projectsList();
      const saved = settings.get<number | null>(KEYS.currentProject, null);
      const currentId = projects.some((p) => p.id === saved) ? saved : null;
      set({ projects, currentId });
      if (currentId !== null) void get().refreshGit(currentId);
    },

    reload,

    async pickAndAdd() {
      try {
        const path = await ipc.projectsPickFolder();
        if (path === null) return null; // cancelled
        const project = await ipc.projectsAdd(path);
        await reload();
        set({ error: null });
        void get().refreshGit(project.id);
        return project;
      } catch (e) {
        fail(e);
        return null;
      }
    },

    async remove(id) {
      try {
        await ipc.projectsRemove(id);
        useDrafts.getState().forget((place) => place.project === id);
        if (get().currentId === id) {
          set({ currentId: null });
          await settings.remove(KEYS.currentProject);
        }
        await reload();
        set({ error: null });
      } catch (e) {
        fail(e);
      }
    },

    async open(id) {
      try {
        if (id === null) {
          set({ currentId: null, error: null });
          await settings.remove(KEYS.currentProject);
          return;
        }
        await ipc.projectsMarkOpened(id);
        set({ currentId: id, error: null });
        settings.set(KEYS.currentProject, id);
        await reload();
        void get().refreshGit(id);
      } catch (e) {
        fail(e);
      }
    },

    async openFolder(id) {
      try {
        await ipc.projectsOpenFolder(id);
      } catch (e) {
        fail(e);
      }
    },

    async refreshGit(id) {
      set((s) => ({ git: { ...s.git, [id]: { loading: true } } }));
      try {
        const status = await ipc.projectsGitStatus(id);
        set((s) => ({ git: { ...s.git, [id]: { loading: false, status } } }));
      } catch (e) {
        set((s) => ({ git: { ...s.git, [id]: { loading: false, error: errorMessage(e) } } }));
      }
    },

    clearError: () => set({ error: null }),
  };
});

export function useCurrentProject(): Project | null {
  return useProjects((s) => s.projects.find((p) => p.id === s.currentId) ?? null);
}
