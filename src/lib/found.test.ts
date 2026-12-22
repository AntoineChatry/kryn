import { expect, it } from "vitest";
import { places } from "@/features/sessions/found";

it("finds the words without case or accents, where they are written", () => {
  expect(places("L’Été, ETE", ["ete", "l'"])).toEqual([[2, 5], [7, 10], [0, 2]]);
  expect(places("aaa b\u00a0c 😀 é", ["aa", "b c", "e"])).toEqual([[0, 2], [4, 7], [11, 12]]);
  // The places would be wrong.
  expect(places("cafe\u0301", ["cafe"])).toEqual([]);
  expect(places("x", [])).toEqual([]);
});
