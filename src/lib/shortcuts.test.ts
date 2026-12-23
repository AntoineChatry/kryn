import { expect, it } from "vitest";
import { bindingLabel, findShortcut, readOverrides, record, SHORTCUTS, type Overrides } from "./shortcuts";

const key = (key: string, code: string, mods: Partial<Record<"ctrlKey" | "altKey" | "shiftKey", boolean>> = { ctrlKey: true }) =>
  ({ key, code, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...mods }) as KeyboardEvent;
const found = (e: KeyboardEvent, o: Overrides = {}) => findShortcut(e, o)?.id;

it("finds a letter by what the keyboard writes, a digit also by its place", () => {
  expect(found(key("b", "KeyB"))).toBe("toggleSidebar");
  // Dvorak: the place of B writes X, which stays Ctrl+X.
  expect(found(key("x", "KeyB"))).toBeUndefined();
  expect(found(key("&", "Digit1"))).toBe("go.dashboard");
  expect(found(key("²", "Backquote"))).toBe("toggleTerminal");
  expect(found(key("b", "KeyB", { ctrlKey: true, shiftKey: true }))).toBeUndefined();
});

it("uses the changes of the user", () => {
  const o: Overrides = { toggleSidebar: { ctrl: false, alt: true, shift: false, key: "s", code: "KeyS" }, "go.git": null };
  expect(found(key("b", "KeyB"), o)).toBeUndefined();
  expect(found(key("s", "KeyS", { altKey: true }), o)).toBe("toggleSidebar");
  expect(found(key("4", "Digit4"), o)).toBeUndefined();
  expect(bindingLabel(o.toggleSidebar!)).toBe("Alt+S");
  expect(bindingLabel(SHORTCUTS[0].default!)).toBe("Ctrl+` (²)");
});

it("records only shortcuts that do not get in the way", () => {
  expect(record(key("Control", "ControlLeft"), "go.git", {}).kind).toBe("wait");
  expect(record(key("Escape", "Escape", {}), "go.git", {}).kind).toBe("cancel");
  expect(record(key("g", "KeyG", {}), "go.git", {}).kind).toBe("error");
  expect(record(key("c", "KeyC"), "go.git", {}).kind).toBe("error");
  // Taken by another action, but not by itself.
  expect(record(key("b", "KeyB"), "go.git", {}).kind).toBe("error");
  expect(record(key("b", "KeyB"), "toggleSidebar", {}).kind).toBe("ok");
  expect(record(key("F", "KeyF", { ctrlKey: true, shiftKey: true }), "go.git", {}).kind).toBe("error");
  // Free again once removed from the other one.
  expect(record(key("b", "KeyB"), "go.git", { toggleSidebar: null }).kind).toBe("ok");
  expect(record(key("F2", "F2", {}), "go.git", {})).toEqual({
    kind: "ok",
    binding: { ctrl: false, alt: false, shift: false, key: "f2", code: "F2" },
  });
});

it("reads only what it saved", () => {
  const b = { ctrl: true, alt: false, shift: true, key: "g", code: "KeyG" };
  expect(readOverrides({ "go.git": b, "go.mcp": null, toggleSidebar: { key: 1 }, unknown: b })).toEqual({ "go.git": b, "go.mcp": null });
  expect(readOverrides("x")).toEqual({});
});
