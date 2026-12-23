import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { useShortcutKeys } from "@/lib/shortcuts";
import { Terminal } from "./terminal";

const fake = vi.hoisted(() => ({
  type: (_text: string) => {},
  opened: (_terminal: { id: number; windowsBuild: number }) => {},
  refused: (_why: string) => {},
  asked: [] as unknown[],
  written: [] as [number, string][],
  key: (_e: KeyboardEvent) => true as boolean,
  /** The user presses the mouse in the terminal. */
  press: () => {},
  move: (_e: MouseEvent) => {},
  paste: (_e: ClipboardEvent) => {},
  pasted: [] as string[],
  render: () => {},
  selected: "",
  /** Of the addresses hidden behind a text, and of those displayed. */
  links: [] as { activate: OnLink; hover: OnLink; leave: () => void }[],
  openedLinks: [] as string[],
}));
type OnLink = (e: MouseEvent, url: string) => void;

vi.hoisted(() => vi.stubGlobal("window", { addEventListener() {} }));
vi.mock("@xterm/xterm/css/xterm.css", () => ({}));
vi.mock("@xterm/addon-fit", () => ({ FitAddon: class { fit() {} } }));
vi.mock("@xterm/addon-web-links", () => ({
  WebLinksAddon: class {
    constructor(activate: OnLink, on: { hover: OnLink; leave: () => void }) {
      fake.links.push({ activate, ...on });
    }
  },
}));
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
    options = {
      set linkHandler(handler: (typeof fake.links)[number]) {
        fake.links = [handler];
      },
    };
    cols = 80;
    rows = 24;
    onRender(listener: () => void) {
      fake.render = listener;
    }
    loadAddon() {}
    attachCustomKeyEventHandler(handler: typeof fake.key) {
      fake.key = handler;
    }
    hasSelection = () => fake.selected !== "";
    getSelection = () => fake.selected;
    clearSelection = () => (fake.selected = "");
    onWriteParsed() {}
    paste = (text: string) => fake.pasted.push(text);
    open() {}
    focus() {}
    write() {}
    onResize() {}
    onData(listener: (text: string) => void) {
      fake.type = listener;
    }
  },
}));
vi.mock("@/lib/ipc", () => ({
  errorMessage: String,
  ipc: {
    terminalOpen: (...args: unknown[]) => {
      fake.asked = args;
      return new Promise((resolve, reject) => {
        fake.opened = resolve;
        fake.refused = reject;
      });
    },
    terminalWrite: async (id: number, text: string) => fake.written.push([id, text]),
    openExternal: async (url: string) => fake.openedLinks.push(url),
  },
}));

const element = {
  title: "",
  addEventListener(type: string, listener: () => void) {
    if (type === "pointerdown") fake.press = listener;
    if (type === "mousemove") fake.move = listener;
    if (type === "paste") fake.paste = listener;
  },
  removeAttribute: () => (element.title = ""),
};
const settled = () => new Promise((r) => setTimeout(r));

beforeEach(() => {
  vi.stubGlobal("document", {
    createElement: () => element,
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

it("starts a command of the project, tells its address, and its end when it could not start", async () => {
  const [exits, addresses] = [vi.fn(), vi.fn()];
  const launched = { session: 4, command: "npm run dev", onAddress: addresses };
  void new Terminal(2, null, exits, null, launched).attach({ append() {} } as unknown as HTMLElement);
  await settled();
  expect(fake.asked.slice(0, 4)).toEqual([2, 4, null, "npm run dev"]);
  const say = fake.asked[5] as (m: ArrayBuffer) => void;
  say(new TextEncoder().encode("Local: http://localhost:5173/ \r\n").buffer as ArrayBuffer);
  expect(addresses.mock.calls).toEqual([["http://localhost:5173/"]]);
  fake.refused("not found");
  await settled();
  expect(exits.mock.calls).toEqual([[null]]);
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

it("asks before several lines are pasted", () => {
  const terminal = new Terminal(null, null, () => {});
  /** Whether xterm.js gets the event. */
  const paste = (text: string) => {
    fake.pasted = [];
    const stop = vi.fn();
    fake.paste({ clipboardData: { getData: () => text }, preventDefault() {}, stopPropagation: stop } as unknown as ClipboardEvent);
    return stop.mock.calls.length === 0;
  };
  expect([paste("dir"), terminal.pasting.getState()]).toEqual([true, null]);
  // One line with its end: not run.
  expect([paste("dir\r\n"), fake.pasted, terminal.pasting.getState()]).toEqual([false, ["dir"], null]);

  for (const text of ["cd a\ndir", "cd a\rdir\r", "\r\ndir"]) {
    expect([paste(text), fake.pasted, terminal.pasting.getState()]).toEqual([false, [], text]);
    terminal.answerPaste(false);
    expect([fake.pasted, terminal.pasting.getState()]).toEqual([[], null]);
    paste(text);
    terminal.answerPaste(true);
    expect([fake.pasted, terminal.pasting.getState()]).toEqual([[text], null]);
  }
});

it("opens an address with Ctrl+click only, and says where it leads", () => {
  new Terminal(null, null, () => {});
  expect(fake.links.length).toBe(2);
  for (const { activate, hover, leave } of fake.links) {
    fake.openedLinks = [];
    const click = (ctrlKey: boolean, button = 0) => activate({ ctrlKey, button } as MouseEvent, "http://localhost:5173/");
    // A selection that ends on the address, then the other buttons.
    click(false);
    click(true, 1);
    click(true, 2);
    expect(fake.openedLinks).toEqual([]);
    click(true);
    expect(fake.openedLinks).toEqual(["http://localhost:5173/"]);

    hover({} as MouseEvent, "https://a.b/\u202Ec");
    expect(element.title.split("\n")[0]).toBe("https://a.b/⟨U+202E⟩c");
    leave();
    expect(element.title).toBe("");
  }
});

it("has the links of a line read again once another text is displayed", () => {
  vi.stubGlobal("MouseEvent", class { constructor(_type: string, init: object) { Object.assign(this, init); } });
  new Terminal(null, null, () => {});
  const lines: number[] = [];
  // 24 lines of 10 pixels, from 100.
  const screen = {
    getBoundingClientRect: () => ({ top: 100, height: 240 }),
    dispatchEvent: (e: MouseEvent) => lines.push(Math.floor((e.clientY - 100) / 10)),
  };
  const move = (clientY: number, isTrusted = true) => {
    fake.move({ clientX: 5, clientY, isTrusted, target: { closest: () => screen } } as unknown as MouseEvent);
    return lines.splice(0);
  };
  expect(move(155)).toEqual([]);
  fake.render();
  // Its own events.
  expect(move(155, false)).toEqual([]);
  expect(move(155)).toEqual([4, 5]);
  expect(move(155)).toEqual([]);
  fake.render();
  expect(move(103)).toEqual([1, 0]);
});
