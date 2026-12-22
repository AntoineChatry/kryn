import { expect, it } from "vitest";
import type { Session } from "@/lib/ipc";
import { rows } from "./ActiveSessions";

const s = (id: number, rootId: number | null = null) => ({ id, rootId }) as Session;

it("puts the asked agents under the session they work for", () => {
  const r = rows([s(1), s(2)], [s(10, 2), s(11, 1), s(12, 9)]);
  expect(r.map((x) => [x.s.id, x.asked])).toEqual([
    [1, false],
    [11, true],
    [2, false],
    [10, true],
    [12, true],
  ]);
});
