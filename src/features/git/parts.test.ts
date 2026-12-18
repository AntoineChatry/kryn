import { describe, expect, it } from "vitest";
import { partsOf } from "./files";

describe("files and blocks of a commit", () => {
  it("keeps whole files, the blocks kept, and leaves out a file without block", () => {
    const blocks = {
      "a.txt": { all: ["1", "2", "3"], out: ["2"] },
      "b.txt": { all: ["4"], out: [] },
      "c.txt": { all: ["5", "6"], out: ["5", "6"] },
    };
    expect(partsOf(["a.txt", "b.txt", "c.txt", "d.txt"], blocks)).toEqual({
      whole: ["b.txt", "d.txt"],
      partial: [{ path: "a.txt", hunks: ["1", "3"] }],
    });
  });
});
