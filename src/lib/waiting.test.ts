import { describe, expect, it } from "vitest";
import { taken } from "./waiting";

describe("messages written while the agent works", () => {
  it("are no longer waiting once the turn stored them", () => {
    expect(taken(["a"], "a")).toEqual([]);
    // Taken together, joined; one written after stays.
    expect(taken(["a", "b\n\nc", "d"], "a\n\nb\n\nc")).toEqual(["d"]);
  });

  it("are not confused with another message", () => {
    expect(taken([], "x")).toBeNull();
    expect(taken(["a"], "the first message")).toBeNull();
    expect(taken(["ab"], "a")).toBeNull();
    expect(taken(["a"], "a and more")).toBeNull();
  });
});
