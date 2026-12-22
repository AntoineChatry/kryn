import { expect, it } from "vitest";
import { listTokens } from "./skills";

it("counts what the agents are told about the active skills", () => {
  const skill = { name: "pdf", description: "x".repeat(392), manual: false };
  expect(listTokens([skill, skill])).toBe(430);
  expect(listTokens([skill, { ...skill, manual: true }])).toBe(330);
});
