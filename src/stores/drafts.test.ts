import { EditorState } from "@codemirror/state";
import { beforeEach, expect, it, vi } from "vitest";

const told: boolean[] = [];
const written: { path: string; text: string; version: string | null; end(version: string): void; fail(e: unknown): void }[] = [];
vi.mock("@/lib/ipc", () => ({
  ipc: {
    filesUnsaved: async (unsaved: boolean) => void told.push(unsaved),
    filesWrite: (_: unknown, path: string, text: string, version: string | null) =>
      new Promise<string>((end, fail) => written.push({ path, text, version, end, fail })),
  },
}));
const { fileKey, useDrafts } = await import("./drafts");

const place = { project: 1, session: null };
const file = fileKey(place, "a.rs");
const drafts = () => useDrafts.getState();
const type = (insert: string, at = file) => drafts().change(at, drafts().byFile[at].state.update({ changes: { from: 0, insert } }).state);

beforeEach(() => {
  drafts().forget(() => true);
  told.length = written.length = 0;
  drafts().start(place, "a.rs", EditorState.create({ doc: "one\r\ntwo" }), "v1");
});

it("knows what is not saved, and says it once", () => {
  expect([...drafts().unsaved]).toEqual([]);
  type("x");
  type("y");
  expect([...drafts().unsaved]).toEqual([file]);
  // Typed, then deleted: nothing to save.
  drafts().change(file, drafts().byFile[file].state.update({ changes: { from: 0, to: 2 } }).state);
  expect([...drafts().unsaved]).toEqual([]);
  type("z");
  drafts().drop(file);
  expect(drafts().byFile).toEqual({});
  expect(told).toEqual([true, false, true, false]);
});

it("follows a file or its folder to another path, and forgets it once deleted", async () => {
  type("x");
  const saving = drafts().save(file, "v1");
  drafts().moved(place, "a.rs", "src/b.rs");
  const moved = fileKey(place, "src/b.rs");
  expect(drafts().byFile).toMatchObject({ [moved]: { path: "src/b.rs", version: "v1" } });
  expect([...drafts().unsaved]).toEqual([moved]);
  // The window kept asking before it closes.
  expect(told).toEqual([true]);
  written[0].end("v2");
  await saving;
  expect(drafts().byFile[moved].version).toBe("v2");

  type("y", moved);
  drafts().start({ project: 2, session: null }, "src/b.rs", EditorState.create({ doc: "" }), "v1");
  drafts().start(place, "src2/c.rs", EditorState.create({ doc: "" }), "v1");
  drafts().moved(place, "src", "lib/new");
  drafts().moved(place, "lib/new", "lib/new");
  const paths = () => Object.values(drafts().byFile).map((d) => `${d.place.project} ${d.path}`);
  expect(paths().sort()).toEqual(["1 lib/new/b.rs", "1 src2/c.rs", "2 src/b.rs"]);
  drafts().moved(place, "lib", null);
  expect(paths().sort()).toEqual(["1 src2/c.rs", "2 src/b.rs"]);
  expect(drafts().unsaved.size).toBe(0);
});

it("keeps what is typed while it saves", async () => {
  type("x");
  const saved = drafts().save(file, "v1");
  expect(written[0]).toMatchObject({ path: "a.rs", text: "xone\ntwo", version: "v1" });
  type("y");
  written[0].end("v2");
  await saved;
  expect(drafts().byFile[file].version).toBe("v2");
  expect(drafts().unsaved.has(file)).toBe(true);
  void drafts().save(file, "v2");
  written[1].end("v3");
  await vi.waitFor(() => expect(drafts().unsaved.size).toBe(0));
});

it("stays not saved when it fails", async () => {
  type("x");
  const saved = drafts().save(file, "v1");
  written[0].fail("no");
  await expect(saved).rejects.toBe("no");
  expect(drafts().unsaved.has(file)).toBe(true);
  expect(drafts().byFile[file].version).toBe("v1");
});

it("forgets the texts of what was deleted", () => {
  const copy = { project: 1, session: 7 };
  drafts().start(copy, "a.rs", EditorState.create({ doc: "" }), "v1");
  type("x", fileKey(copy, "a.rs"));
  type("x");
  drafts().forget((p) => p.session === 7);
  expect([...drafts().unsaved]).toEqual([file]);
  expect(Object.keys(drafts().byFile)).toEqual([file]);
});
