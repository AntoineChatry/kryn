import { expect, it } from "vitest";
import { pastedPaths } from "./pasted-paths";

const of = (text: string) => pastedPaths(text)?.paths ?? null;

it("knows whole paths of files", () => {
  expect(of(String.raw`\\NAME\share\my file.txt`)).toEqual([String.raw`\\NAME\share\my file.txt`]);
  expect(of("//NAME/share/a/b.txt")).toEqual([String.raw`\\NAME\share\a\b.txt`]);
  expect(of(String.raw`\\192.168.1.5\photos\é (1).png`)).toEqual([String.raw`\\192.168.1.5\photos\é (1).png`]);
  expect(of("C:\\a.txt")).toEqual(["C:\\a.txt"]);
  expect(of("d:/x/y")).toEqual(["d:\\x\\y"]);
});

it("reads what “Copy as path” gives, for several files too", () => {
  expect(pastedPaths('"\\\\N\\s\\a.txt"\r\n"C:\\b c.txt"\r\n')).toEqual({
    written: '"\\\\N\\s\\a.txt"\n"C:\\b c.txt"',
    paths: ["\\\\N\\s\\a.txt", "C:\\b c.txt"],
  });
});

it("leaves the rest alone", () => {
  for (const text of ["", " ", "hello", "src/a.ts", "/etc/hosts", "// a/b/c", "//NAME/file", "\\\\NAME\\share", "\\\\NAME\\share\\", "C:\\", "C:\\folder\\", "C:a.txt", "see C:\\a.txt", "C:\\a.txt\nand this", "https://a.b/c/d", "\\\\?\\C:\\a.txt", "\\\\.\\pipe\\a", "C:\\a.txt:12", 'C:\\a.txt" x'])
    expect(of(text), text).toBeNull();
});
