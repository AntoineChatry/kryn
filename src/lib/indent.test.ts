import { expect, it } from "vitest";
import { indentOf } from "./indent";

it("finds the indentation of a text", () => {
  expect(indentOf("fn a() {\n    b();\n    if c {\n        d();\n    }\n}\n")).toBe("    ");
  expect(indentOf("a:\n  b:\n    c: 1\n  d: 2\n")).toBe("  ");
  expect(indentOf("func a() {\n\tb()\n\tc()\n}\n")).toBe("\t");
  // The alignment of a comment is not a level.
  expect(indentOf("/**\n * a\n * b\n */\nx {\n    y\n}\n")).toBe("    ");
  expect(indentOf("a\n\n\nb\r\n")).toBe("  ");
  expect(indentOf("")).toBe("  ");
});
