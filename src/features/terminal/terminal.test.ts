import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { useShortcutKeys } from "@/lib/shortcuts";
import { Terminal } from "./terminal";

const fake = vi.hoisted(() => ({
  type: (_text: string) => {},
  opened: (_terminal: { id: number; windowsBuild: number }) => {},
  written: [] as [number, string][],
  key: (_e: KeyboardEvent) => true as boolean,
  /** The user presses the mouse in the terminal. */
  press: () => {},
  selected: "",
}));

vi.hoisted(() => vi.stubGlobal("window", { addEventListener() {} }));
vi.mock("@xterm/xterm/css/xterm.css", () => ({}));
vi.mock("@xterm/addon-fit", () => ({ FitAddon: class { fit() {} } }));
vi.mock("@xterm/addon-search", () => ({
  // Finds everything.
  SearchAddon: class {
    private tell = (_found: { resultIndex: number; resultCount: number }) => {};
    onDidChangeResults(listener: typeof this.tell) {
      this.tell = listener;
    }
    clearDecorations() {}
    findPrevious(text: string) {
      fake.selected = text;
      this.tell({ resultIndex: 0, resultCount: 1 });
      return true;
    }
  },
}));
vi.mock("@xterm/xterm", () => ({
  // Like the real one, what is typed before `onData` is lost.
  Terminal: class {
    options = {};
    cols = 80;
    rows = 24;
    loadAddon() {}
    attachCustomKeyEventHandler(handler: typeof fake.key) {
      fake.key = handler;
    }
    hasSelection = () => fake.selected !== "";
    getSelection = () => fake.selected;
    clearSelection = () => (fake.selected = "");
    onWriteParsed() {}
    open() {}
    focus() {}
    onResize() {}
    onData(listener: (text: string) => void) {
      fake.type = listener;
    }
  },
}));
vi.mock("@/lib/ipc", () => ({
  errorMessage: String,
  ipc: {
    terminalOpen: () => new Promise((resolve) => (fake.opened = resolve)),
    terminalWrite: async (id: number, text: string) => fake.written.push([id, text]),
  },
}));

const settled = () => new Promise((r) => setTimeout(r));

beforeEach(() => {
  vi.stubGlobal("document", {
    createElement: () => ({ addEventListener: (_type: string, press: () => void) => (fake.press = press) }),
    fonts: { load: async () => [] },
  });
  fake.selected = "";
});
afterEach(() => {
  vi.unstubAllGlobals();
});

it("keeps what is typed while the shell starts, and sends it first", async () => {
  const terminal = new Terminal(null, null, () => {});
  void terminal.attach({ append() {} } as unknown as HTMLElement);
  await settled();
  fake.type("di");
  fake.type("r");
  await settled();
  expect(fake.written).toEqual([]);

  fake.opened({ id: 7, windowsBuild: 19045 });
  await settled();
  fake.type("\r");
  await settled();
  expect(fake.written).toEqual([
    [7, "dir"],
    [7, "\r"],
  ]);
});

const press = (key: string, shiftKey = false) => {
  const e = { type: "keydown", key, code: `Key${key.toUpperCase()}`, ctrlKey: true, altKey: false, shiftKey, metaKey: false };
  const prevented = vi.fn();
  const forShell = fake.key({ ...e, preventDefault: prevented } as unknown as KeyboardEvent);
  return { forShell, prevented: prevented.mock.calls.length > 0 };
};

it("opens the search with Ctrl+Shift+F, unless the user gave these keys to the terminals before", () => {
  const { search } = new Terminal(null, null, () => {});
  expect(press("F", true)).toEqual({ forShell: false, prevented: true });
  expect(search.state.getState().open).toBe(true);
  // Ctrl+F is for the shell.
  expect(press("f").forShell).toBe(true);

  search.close();
  useShortcutKeys.setState({ overrides: { toggleTerminal: { ctrl: true, alt: false, shift: true, key: "f", code: "KeyF" } } });
  expect(press("F", true).forShell).toBe(false);
  expect(search.state.getState().open).toBe(false);
  useShortcutKeys.setState({ overrides: {} });
});

it("copies with Ctrl+C what the user selected, not the match that a search selected", () => {
  const { search } = new Terminal(null, null, () => {});
  fake.selected = "chosen";
  expect(press("c").forShell).toBe(false);
  search.find("error");
  expect(press("c").forShell).toBe(true);
  // Selected again by the user, even at the same place.
  fake.press();
  expect(press("c").forShell).toBe(false);
});
