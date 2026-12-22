/** Languages of the files whose extension is not already a name that the highlighter knows. */
const EXTENSIONS: Record<string, string> = {
  htm: "html",
  svg: "xml",
  xaml: "xml",
  csproj: "xml",
  props: "xml",
  targets: "xml",
  pyi: "python",
  h: "c",
  cc: "cpp",
  cxx: "cpp",
  hh: "cpp",
  hpp: "cpp",
  psm1: "powershell",
  psd1: "powershell",
  ex: "elixir",
  exs: "elixir",
  ml: "ocaml",
  pl: "perl",
  pm: "perl",
  cfg: "ini",
  conf: "ini",
  patch: "diff",
  gradle: "groovy",
  sol: "solidity",
};
const NAMES: Record<string, string> = {
  dockerfile: "docker",
  makefile: "make",
  "cmakelists.txt": "cmake",
  "cargo.lock": "toml",
  "poetry.lock": "toml",
};

/** The language of a file by its name; it may be unknown to the highlighter. */
export function languageOf(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1).toLowerCase();
  if (name.startsWith(".env")) return "dotenv";
  const extension = name.includes(".") ? name.slice(name.lastIndexOf(".") + 1) : "";
  return NAMES[name] ?? EXTENSIONS[extension] ?? extension;
}
