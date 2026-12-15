import { describe, expect, it } from "vitest";
import { summarizeArgs, visibleText } from "./tool-calls";

describe("summarizeArgs", () => {
  it("shows the values of an object", () => {
    expect(summarizeArgs({ path: "src", depth: 2 })).toBe("src 2");
    expect(summarizeArgs({})).toBe("");
  });

  it("shows invalid arguments as the model wrote them", () => {
    expect(summarizeArgs('{"path": "sr')).toBe('{"path": "sr');
    expect(summarizeArgs([1, 2])).toBe("1 2");
    expect(summarizeArgs(null)).toBe("null");
  });
});

describe("visibleText", () => {
  it("shows invisible and reordering characters, and leaves the rest", () => {
    expect(visibleText("run\u202etxt.bat\u200b\ufeff\r")).toBe("run⟨U+202E⟩txt.bat⟨U+200B⟩⟨U+FEFF⟩⟨U+000D⟩");
    expect(visibleText("\tété = 'à'; // 日本 😀")).toBe("\tété = 'à'; // 日本 😀");
  });
});
