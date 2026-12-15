import { describe, expect, it } from "vitest";
import { batch } from "./batch";

describe("batch", () => {
  it("sends one call at a time, in order, joining what waits", async () => {
    const sent: string[] = [];
    const ends: (() => void)[] = [];
    const add = batch<string>(
      (a, b) => a + b,
      (v) => {
        sent.push(v);
        return new Promise<void>((r) => ends.push(r));
      },
    );
    add("a");
    add("b");
    add("c");
    expect(sent).toEqual(["a"]);
    ends[0]();
    await new Promise((r) => setTimeout(r));
    expect(sent).toEqual(["a", "bc"]);
    ends[1]();
    await new Promise((r) => setTimeout(r));
    add("d");
    expect(sent).toEqual(["a", "bc", "d"]);
  });

  it("goes on after a failure", async () => {
    const sent: number[] = [];
    const add = batch<number>(
      (a, b) => a + b,
      async (v) => {
        sent.push(v);
        throw new Error("closed");
      },
    );
    add(1);
    add(2);
    await new Promise((r) => setTimeout(r));
    expect(sent).toEqual([1, 2]);
  });
});
