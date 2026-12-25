export interface PastedPaths {
  /** As they are in the message box. */
  written: string;
  paths: string[];
}

/** A drive or a share, then folders and the name of a file. `\\?\` and `\\.\` are not shares. */
const WHOLE = /^(?:[a-z]:[\\/]|[\\/]{2}[^\s\\/<>:"|?*.][^\\/<>:"|?*]*[\\/][^\s\\/<>:"|?*][^\\/<>:"|?*]*[\\/])[^<>:"|?*\t]*[^<>:"|?*\t\\/]$/i;

/** Whole paths of files, one per line, when nothing else was pasted. "Copy as path" puts quotes around. */
export function pastedPaths(text: string): PastedPaths | null {
  const written = text.replaceAll("\r\n", "\n").trim();
  const paths = written.split("\n").map((l) => l.trim().replace(/^"(.*)"$/, "$1"));
  if (!paths.every((p) => WHOLE.test(p))) return null;
  return { written, paths: paths.map((p) => p.replaceAll("/", "\\")) };
}
