import type { EditorState, Text } from "@codemirror/state";
import { create } from "zustand";
import { ipc, type GitPlace } from "@/lib/ipc";

/** The text of a file being edited (Files screen). */
export interface Draft {
  place: GitPlace;
  path: string;
  /** Another one each time the text is taken from the disk. */
  id: number;
  /** Also holds the cursor, and what can be undone. */
  state: EditorState;
  /** The text as it was read or saved last. */
  saved: Text;
  /** Of the file on the disk then. */
  version: string;
}

export const fileKey = (place: GitPlace, path: string) => `${place.project} ${place.session ?? ""} ${path}`;

/** Whether the file `at` is `file`, or in this folder. Both are paths or keys. */
export const isWithin = (at: string, file: string) => at === file || at.startsWith(`${file}/`);

let lastId = 0;

/** Kept until Kryn closes, never stored. */
export const useDrafts = create<{
  byFile: Record<string, Draft>;
  /** Those whose text is not the one saved. */
  unsaved: ReadonlySet<string>;
  start(place: GitPlace, path: string, state: EditorState, version: string): void;
  change(file: string, state: EditorState): void;
  drop(file: string): void;
  /** `version`: that of the file to replace, `null` if there must be none. */
  save(file: string, version: string | null): Promise<void>;
  /** A file or a folder has another path, or was deleted (`null`). */
  moved(place: GitPlace, from: string, to: string | null): void;
  /** The session or the project was deleted: another one may take its number. */
  forget(gone: (place: GitPlace) => boolean): void;
}>((set, get) => {
  const put = (file: string, draft: Draft | null) =>
    set((s) => {
      const { [file]: _old, ...rest } = s.byFile;
      const dirty = draft !== null && !draft.state.doc.eq(draft.saved);
      let unsaved = s.unsaved;
      if (dirty !== unsaved.has(file)) unsaved = new Set(dirty ? [...unsaved, file] : [...unsaved].filter((f) => f !== file));
      return { byFile: draft ? { ...rest, [file]: draft } : rest, unsaved };
    });
  return {
    byFile: {},
    unsaved: new Set(),
    start: (place, path, state, version) => put(fileKey(place, path), { place, path, id: ++lastId, state, saved: state.doc, version }),
    change(file, state) {
      const draft = get().byFile[file];
      if (draft) put(file, { ...draft, state });
    },
    drop: (file) => put(file, null),
    async save(file, version) {
      const { place, path, id, state } = get().byFile[file];
      const written = await ipc.filesWrite(place, path, state.doc.toString(), version);
      // What was typed meanwhile is not saved, and the file may have another path.
      const now = Object.entries(get().byFile).find(([, d]) => d.id === id);
      if (now) put(now[0], { ...now[1], saved: state.doc, version: written });
    },
    moved(place, from, to) {
      for (const [file, draft] of Object.entries(get().byFile)) {
        if (!isWithin(file, fileKey(place, from))) continue;
        const path = to === null ? null : to + draft.path.slice(from.length);
        if (path !== null) put(fileKey(place, path), { ...draft, path });
        if (path !== draft.path) put(file, null);
      }
    },
    forget(gone) {
      for (const [file, draft] of Object.entries(get().byFile)) if (gone(draft.place)) put(file, null);
    },
  };
});

const any = () => useDrafts.getState().unsaved.size > 0;

// The window asks before it closes, and Kryn does not restart by itself.
useDrafts.subscribe((s, before) => {
  if (s.unsaved.size > 0 !== before.unsaved.size > 0) void ipc.filesUnsaved(s.unsaved.size > 0).catch(() => {});
});
if (typeof window !== "undefined") window.addEventListener("beforeunload", (e) => any() && e.preventDefault());
