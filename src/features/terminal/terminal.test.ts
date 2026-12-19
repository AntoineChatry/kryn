import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { Terminal } from "./terminal";

const fake = vi.hoisted(() => ({
  type: (_text: string) => {},
  opened: (_terminal: { id: number; windowsBuild: number }) => {},
  written: [] as [number, string][],
}));

vi.hoisted(() => vi.stubGlobal("window", { addEventListener() {} }));
vi.mock("@xterm/xterm/css/xterm.css", () => ({}));
vi.mock("@xterm/addon-fit", () => ({ FitAddon: class { fit() {} } }));
vi.mock("@xterm/xterm", () => ({
  // Like the real one, what is typed before `onData` is lost.
  Terminal: class {
    options = {};
    cols = 80;
    rows = 24;
    loadAddon() {}
    attachCustomKeyEventHandler() {}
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
  vi.stubGlobal("document", { createElement: () => ({}), fonts: { load: async () => [] } });
});
afterEach(() => {
  vi.unstubAllGlobals();
});

it("keeps what is typed while the shell starts, and sends it first", async () => {
  const terminal = new Terminal(null, () => {});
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
