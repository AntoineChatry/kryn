// Prepares a release: builds the installer, signs it, and writes the `latest.json` that the
// installed copies of Kryn read. Publishes nothing: it tells what to upload.
//
//   node scripts/release.mjs [--notes notes.md] [--no-build]
//
// Private key: TAURI_SIGNING_PRIVATE_KEY_PATH, otherwise ~/.tauri/kryn.key. Its password is asked.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (file) => fs.readFileSync(path.join(root, file), "utf8");
const stop = (text) => {
  console.error(text);
  process.exit(1);
};

const args = process.argv.slice(2);
const conf = JSON.parse(read("src-tauri/tauri.conf.json"));
const { version } = conf;
const others = { "package.json": JSON.parse(read("package.json")).version, "Cargo.toml": /^version = "(.+)"/m.exec(read("Cargo.toml"))?.[1] };
for (const [file, v] of Object.entries(others)) if (v !== version) stop(`${file} says ${v}, tauri.conf.json says ${version}.`);

const key = process.env.TAURI_SIGNING_PRIVATE_KEY_PATH ?? path.join(os.homedir(), ".tauri", "kryn.key");
if (!fs.existsSync(key)) stop(`No private key in ${key}: see "Releases" in docs/ARCHITECTURE.md.`);
if (!conf.plugins.updater.pubkey) stop("No public key in src-tauri/tauri.conf.json (plugins.updater.pubkey).");

const notesFile = args.includes("--notes") ? args[args.indexOf("--notes") + 1] : null;
const notes = notesFile ? fs.readFileSync(notesFile, "utf8").trim() : "";

/** Not shown, and only given to the program that signs. */
function askPassword() {
  if (process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD !== undefined) return Promise.resolve(process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD);
  if (!process.stdin.isTTY) stop("The password of the key has to be typed: run this in a terminal.");
  process.stdout.write("Password of the private key: ");
  process.stdin.setRawMode(true);
  process.stdin.setEncoding("utf8");
  return new Promise((done) => {
    let text = "";
    process.stdin.on("data", (typed) => {
      for (const c of typed) {
        if (c === "\u0003") process.exit(1);
        if (c === "\r" || c === "\n") {
          process.stdin.setRawMode(false);
          process.stdin.pause();
          process.stdout.write("\n");
          return done(text);
        }
        text = c === "\b" || c === "\u007f" ? text.slice(0, -1) : text + c;
      }
    });
  });
}

function tauri(argv, env = {}) {
  const cli = path.join(root, "node_modules/@tauri-apps/cli/tauri.js");
  const { status } = spawnSync(process.execPath, [cli, ...argv], { cwd: root, stdio: "inherit", env: { ...process.env, ...env } });
  if (status !== 0) stop(`tauri ${argv[0]} failed.`);
}

const password = await askPassword();
if (!args.includes("--no-build")) tauri(["build"]);

const name = `Kryn_${version}_x64-setup.exe`;
const dir = path.join(root, "target/release/bundle/nsis");
const installer = path.join(dir, name);
if (!fs.existsSync(installer)) stop(`${installer} is missing.`);
tauri(["signer", "sign", "--private-key-path", key, "--app-version", version, installer], { TAURI_SIGNING_PRIVATE_KEY_PASSWORD: password });

const repository = conf.plugins.updater.endpoints[0].replace(/\/releases\/.*$/, "");
const manifest = {
  version,
  notes,
  pub_date: new Date().toISOString(),
  platforms: {
    "windows-x86_64": {
      signature: fs.readFileSync(`${installer}.sig`, "utf8"),
      url: `${repository}/releases/download/v${version}/${name}`,
    },
  },
};
fs.writeFileSync(path.join(dir, "latest.json"), `${JSON.stringify(manifest, null, 2)}\n`);

console.log(`
Ready in ${dir}
  ${name}
  latest.json

Publish both files in a release named v${version}: ${repository}/releases/new?tag=v${version}
It must not be a pre-release, or the installed copies will not see it.`);
