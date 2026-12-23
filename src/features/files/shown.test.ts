import { EditorState } from "@codemirror/state";
import { beforeEach, expect, test, vi } from "vitest";
import type { ProjectFile } from "@/lib/ipc";

const { read } = vi.hoisted(() => ({ read: vi.fn() }));
vi.mock("@/lib/ipc", () => ({ ipc: { filesRead: read, filesUnsaved: async () => undefined } }));
const projects = vi.hoisted(() => ({ currentId: 1 }));
vi.mock("@/stores/projects", () => ({ useProjects: { getState: () => projects } }));
vi.mock("./Editor", () => ({ stateOf: async (_: string, doc: string) => EditorState.create({ doc }) }));

const { fileKey, useDrafts } = await import("@/stores/drafts");
const { useUi } = await import("@/stores/ui");
const { editFile, keepShown, shownIn } = await import("./shown");

const place = { project: 1, session: null };
const path = ".kryn/INSTRUCTIONS.md";
const text = (version: string | null): ProjectFile => ({ kind: "text", text: "# Rules", size: 7, cut: false, utf8: true, version });
const draft = () => useDrafts.getState().byFile[fileKey(place, path)];

beforeEach(() => {
  read.mockReset();
  projects.currentId = 1;
  useDrafts.getState().forget(() => true);
  // The copy of a session was shown last.
  useUi.setState({ view: "sessions", gitSession: 7 });
  keepShown(place, { open: new Set(["src"]), file: "src/a.rs" });
});

test("a file opens in the Files screen, ready to be typed in", async () => {
  read.mockResolvedValue(text("v1"));
  await editFile(place, path);
  expect(read).toHaveBeenCalledWith(place, path, false);
  expect(draft()).toMatchObject({ path, version: "v1" });
  expect(draft().state.doc.toString()).toBe("# Rules");
  expect(useDrafts.getState().unsaved.size).toBe(0);
  expect(shownIn(place)).toEqual({ open: new Set(["src", ".kryn"]), file: path });
  expect(useUi.getState()).toMatchObject({ view: "files", gitSession: null });
});

test("a project opened meanwhile stays on screen", async () => {
  read.mockImplementation(async () => {
    projects.currentId = 2;
    return text("v1");
  });
  await editFile(place, path);
  expect(useUi.getState()).toMatchObject({ view: "sessions", gitSession: 7 });
  expect(shownIn(place).file).toBe("src/a.rs");
});

test("a text not saved is not replaced, nor that of another file", async () => {
  const typed = (at: string) => {
    const { start, change } = useDrafts.getState();
    const state = EditorState.create({ doc: "disk" });
    start(place, at, state, "v0");
    change(fileKey(place, at), state.update({ changes: { from: 0, insert: "mine " } }).state);
  };
  typed("src/a.rs");
  read.mockResolvedValue(text("v1"));
  await editFile(place, path);
  expect([...useDrafts.getState().unsaved]).toEqual([fileKey(place, "src/a.rs")]);
  typed(path);
  await editFile(place, path);
  expect(draft().state.doc.toString()).toBe("mine disk");
  expect(useDrafts.getState().unsaved.size).toBe(2);
});

test("a file that cannot be edited is only shown, one that cannot be read is not", async () => {
  read.mockResolvedValue(text(null));
  await editFile(place, path);
  expect(draft()).toBeUndefined();
  expect(shownIn(place).file).toBe(path);
  useUi.setState({ view: "sessions" });
  read.mockRejectedValue("outside");
  await expect(editFile(place, path)).rejects.toBe("outside");
  expect(useUi.getState().view).toBe("sessions");
});
