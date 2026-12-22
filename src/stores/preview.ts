import { create } from "zustand";
import { KEYS, settings } from "@/lib/settings";

/** Width given to the page, in pixels; `null`: all the room. */
export const PREVIEW_WIDTHS = [null, 768, 390] as const;
export type PreviewWidth = (typeof PREVIEW_WIDTHS)[number];

/** Smallest widths of the columns of `SessionsPage`, with their separators. */
const SESSIONS_MIN = 170 + 380 + 220 + 2;

interface PreviewStore {
  open: boolean;
  width: PreviewWidth;
  /** What is left beside the page is not wide enough for the three columns of the sessions. */
  narrow: boolean;
  /** Last address asked by the user in each project. */
  urls: Record<string, string>;
  load(): void;
  setOpen(open: boolean): void;
  setWidth(width: PreviewWidth): void;
  setRoom(pixels: number): void;
  setUrl(project: number, url: string): void;
}

export const usePreview = create<PreviewStore>((set, get) => ({
  open: false,
  width: null,
  narrow: false,
  urls: {},
  load() {
    const read = settings.get<unknown>(KEYS.previewUrls, null);
    const entries = typeof read === "object" && read !== null ? Object.entries(read) : [];
    set({ urls: Object.fromEntries(entries.filter((e): e is [string, string] => typeof e[1] === "string")) });
  },
  setOpen: (open) => set({ open }),
  setWidth: (width) => set({ width }),
  setRoom: (pixels) => set({ narrow: pixels < SESSIONS_MIN }),
  setUrl(project, url) {
    const urls = { ...get().urls, [project]: url };
    set({ urls });
    settings.set(KEYS.previewUrls, urls);
  },
}));
