import { describe, expect, it } from "vitest";
import { distance } from "./show-in";

describe("distance", () => {
  it("takes the shortest way to a box out of view", () => {
    expect(distance(10, 90, 100, "nearest")).toBe(0);
    expect(distance(-30, 20, 100, "nearest")).toBe(-30);
    expect(distance(80, 130, 100, "nearest")).toBe(30);
  });

  it("stops at the first edge of a box higher than the view", () => {
    expect(distance(-10, 150, 100, "nearest")).toBe(0);
    expect(distance(50, 250, 100, "nearest")).toBe(50);
    expect(distance(-250, -50, 100, "nearest")).toBe(-150);
  });

  it("puts the end at the bottom", () => {
    expect(distance(10, 90, 100, "end")).toBe(-10);
    expect(distance(50, 250, 100, "end")).toBe(150);
  });
});
