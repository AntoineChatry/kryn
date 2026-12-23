import { Terminal as Xterm } from "@xterm/xterm";
import { beforeEach, expect, it, vi } from "vitest";
import { setLanguage } from "@/i18n";
import { describeFound, TerminalSearch } from "./search";

/** The real xterm.js and the real add-on. Without a page there is no selection: this one keeps what is selected. */
function terminal(cols = 40) {
  const xterm = new Xterm({ cols, rows: 5, scrollback: 5000, allowProposedApi: true });
  let selected: { start: { x: number; y: number }; end: { x: number; y: number } } | undefined;
  let own = "";
  const at = (x: number, y: number) => ({ x: x % cols, y: y + Math.floor(x / cols) });
  xterm.select = (x, y, length) => void (selected = { start: { x, y }, end: at(x + length, y) });
  xterm.clearSelection = () => void ([selected, own] = [undefined, ""]);
  xterm.getSelectionPosition = () => selected;
  xterm.hasSelection = () => own !== "" || selected !== undefined;
  xterm.getSelection = () =>
    own || (selected ? xterm.buffer.active.getLine(selected.start.y)!.translateToString(true, selected.start.x, selected.end.x) : "");
  const search = new TerminalSearch(xterm, () => ({ match: "#112233", current: "#ffffff" }));
  return {
    search,
    write: (text: string) => new Promise<void>((done) => xterm.write(text, done)),
    row: () => selected?.start.y,
    /** The user selects with the mouse. */
    select(text: string) {
      search.leaveSelection();
      own = text;
    },
    found: () => describeFound(search.state.getState().found),
  };
}

beforeEach(() => setLanguage("en"));

it("goes up from the last match, whatever the case, and starts again from the other end", async () => {
  const { search, write, row, found } = terminal();
  await write("one error\r\nan Error\r\nnothing\r\nERROR");
  search.open();
  search.find("error");
  expect([row(), found()]).toEqual([3, "3 / 3"]);
  const seen = ["up", "up", "up", "down", "down"].map((d) => {
    search.step(d as "up" | "down");
    return [row(), found()];
  });
  expect(seen).toEqual([[1, "2 / 3"], [0, "1 / 3"], [3, "3 / 3"], [0, "1 / 3"], [1, "2 / 3"]]);
  search.find("errors");
  expect([row(), found()]).toEqual([undefined, "no result"]);
});

it("stays on the only match when it is on the last line", async () => {
  const { search, write, row, found } = terminal();
  await write("a\r\nb\r\nc\r\nd\r\nonly here");
  search.find("only");
  for (const d of ["up", "up", "down"] as const) {
    search.step(d);
    expect([row(), found()]).toEqual([4, "1 / 1"]);
  }
});

it("counts a match cut by the end of a line once", async () => {
  const { search, write, found } = terminal(10);
  await write("12345678error901error");
  search.find("error");
  expect(found()).toBe("2 / 2");
});

it("never gives a wrong number: beyond the limit, and during an output", async () => {
  const { search, write, found } = terminal();
  await write("x\r\n".repeat(1000));
  search.find("x");
  expect(found()).toBe("1000 / 1000");
  await write("x\r\n".repeat(1000));
  search.step("up");
  expect(found()).toBe("999 / 1000+");
  search.find("");
  search.find("x");
  expect(found()).toBe("1000+");
  search.step("down");
  expect(found()).toBe("1 / 1000+");

  vi.useFakeTimers();
  try {
    search.find("rare");
    await Promise.all([write("rare\r\n"), vi.advanceTimersByTimeAsync(100)]);
    // Shorter than the pause the add-on waits for: it does not count again.
    for (let i = 0; i < 5; i++) await Promise.all([write("rare\r\n"), vi.advanceTimersByTimeAsync(100)]);
    expect(found()).toBe("…");
    search.step("up");
    expect(found()).toBe("5 / 6");
    await Promise.all([write("rare\r\n"), vi.advanceTimersByTimeAsync(300)]);
    expect(found()).toBe("5 / 7");
  } finally {
    vi.useRealTimers();
  }
});

it("takes the text selected by the user on one line, not the match it selected itself", async () => {
  const { search, write, select, found } = terminal();
  await write("Warning\r\na warning");
  select("two\r\nlines");
  search.open();
  expect(search.state.getState()).toMatchObject({ open: true, asked: 1, text: "" });
  select("warn");
  search.open();
  expect(search.state.getState()).toMatchObject({ asked: 2, text: "warn" });
  search.find("WARN");
  expect(search.hasMatchSelected()).toBe(true);
  search.open();
  expect(search.state.getState()).toMatchObject({ asked: 3, text: "WARN" });
  expect(found()).toBe("2 / 2");
});

it("forgets everything once closed, also when the add-on was about to count again", async () => {
  const { search, write, row } = terminal();
  await write("text");
  search.open();
  search.find("text");
  await write(" text");
  search.close();
  await new Promise((r) => setTimeout(r, 450));
  expect(search.state.getState()).toEqual({ open: false, asked: 1, text: "", found: null });
  expect([row(), search.hasMatchSelected()]).toEqual([undefined, false]);
});
