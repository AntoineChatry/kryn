import { describe, expect, it } from "vitest";
import { describeEvent } from "@/lib/format";
import { leftBehindLines } from "@/lib/restart";

describe("starting again from a message", () => {
  it("lists only what the agent did on the disk afterwards", () => {
    expect(leftBehindLines({ messages: 3, changes: 0, undoable: 0, commands: 0, commits: 0 })).toEqual([]);
    expect(leftBehindLines({ messages: 5, changes: 2, undoable: 2, commands: 1, commits: 1 })).toEqual([
      "2 changes of files",
      "1 command run",
      "1 commit",
    ]);
  });

  it("is named in the logs", () => {
    expect(describeEvent({ kind: "session.restarted", payload: { id: 1, messages: 4 } })).toBe(
      "Conversation started again (4 messages left)",
    );
  });
});
