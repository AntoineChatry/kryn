import { ipc, type GitPlace } from "@/lib/ipc";
import { fileKey, useDrafts } from "@/stores/drafts";
import { useProjects } from "@/stores/projects";
import { useUi } from "@/stores/ui";

export interface Kept {
  open: ReadonlySet<string>;
  file: string | null;
}
const kept = new Map<string, Kept>();
const keyOf = (place: GitPlace) => `${place.project} ${place.session}`;

/** The folders open and the file shown in each place, while another screen is shown. */
export const shownIn = (place: GitPlace): Kept => kept.get(keyOf(place)) ?? { open: new Set(), file: null };
export const keepShown = (place: GitPlace, now: Kept) => void kept.set(keyOf(place), now);

/** The folders that lead to `path`. */
export function foldersOf(path: string): string[] {
  const all = [];
  for (let at = path.indexOf("/"); at !== -1; at = path.indexOf("/", at + 1)) all.push(path.slice(0, at));
  return all;
}

/** Shows this file of the project on screen in the Files screen, ready to be typed in. A text being edited stays as it is. */
export async function editFile(place: GitPlace, path: string) {
  const edited = () => fileKey(place, path) in useDrafts.getState().byFile;
  if (!edited()) {
    const disk = await ipc.filesRead(place, path, false);
    // One that cannot be edited is only shown, with the reason.
    if (disk.kind === "text" && disk.version !== null) {
      const { stateOf } = await import("./Editor");
      const state = await stateOf(path, disk.text, 0);
      if (!edited()) useDrafts.getState().start(place, path, state, disk.version);
    }
  }
  // Another project was opened meanwhile: the screen would show that one.
  if (useProjects.getState().currentId !== place.project) return;
  keepShown(place, { open: new Set([...shownIn(place).open, ...foldersOf(path)]), file: path });
  useUi.getState().setGitSession(place.session);
  useUi.getState().setView("files");
}
