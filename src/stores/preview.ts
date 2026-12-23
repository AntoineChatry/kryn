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
  /** The terminal is beside the page. */
  beside: boolean;
  /** Last address asked by the user in each project. */
  urls: Record<string, string>;
  /** Changes each time an address is asked, maybe the same one. */
  visits: number;
  load(): void;
  setOpen(open: boolean): void;
  setWidth(width: PreviewWidth): void;
  setRoom(pixels: number): void;
  /** Opens this address in the preview of a project. `kept`: what is stored of it, `null` to change nothing. */
  visit(project: number, url: string, kept?: string | null): void;
}

function stored(): Record<string, string> {
  const read = settings.get<unknown>(KEYS.previewUrls, null);
  const entries = typeof read === "object" && read !== null ? Object.entries(read) : [];
  return Object.fromEntries(entries.filter((e): e is [string, string] => typeof e[1] === "string"));
}

export const usePreview = create<PreviewStore>((set, get) => ({
  open: false,
  width: null,
  narrow: false,
  beside: false,
  urls: {},
  visits: 0,
  load: () => set({ urls: stored() }),
  setOpen: (open) => set({ open }),
  setWidth: (width) => set({ width }),
  setRoom: (pixels) => set({ narrow: pixels < SESSIONS_MIN }),
  visit(project, url, kept = url) {
    set({ urls: { ...get().urls, [project]: url }, visits: get().visits + 1, open: true });
    if (kept !== null) settings.set(KEYS.previewUrls, { ...stored(), [project]: kept });
  },
}));

/** No room for the details of a session, because of what is beside the page. */
export const useCrowded = () => usePreview((s) => s.narrow && (s.open || s.beside));
