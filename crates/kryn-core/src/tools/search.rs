//! Text search in the project files.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ignore::WalkBuilder;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::ToolSpec;
use crate::error::{CoreError, Result};
use crate::paths::{display_rel, resolve_existing, ProjectPath, Reach};
use crate::permissions::Risk;
use crate::sensitive::is_sensitive;

const MAX_MATCHES: usize = 100;
/// Longest part of a matching line returned, in characters.
const MAX_LINE: usize = 200;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_TIME: Duration = Duration::from_secs(20);
/// Only the beginning of longer lines (minified files) is searched: a slow regular
/// expression on a line of 2 MB takes a minute and cannot be stopped.
const MAX_SEARCHED_LINE: usize = 20_000;
/// Installed packages: searched only when the path asked is inside.
const PACKAGES: &[&str] = &["node_modules", ".venv", "__pycache__"];

pub const SEARCH_CODE: ToolSpec = ToolSpec {
    name: "search_code",
    description: "Search text in the project files. Returns matching lines as \"path:line: text\". \
                  Case is ignored unless the pattern contains an uppercase letter. \
                  Files ignored by .gitignore, installed packages, binary files and files holding secrets are skipped.",
    risk: Risk::Read,
    parameters: || {
        json!({
            "type": "object",
            "properties": {
                "pattern": { "type": "string", "description": "Text to find, on one line." },
                "path": {
                    "type": "string",
                    "description": "Folder or file to search, relative to the project root. Default: the whole project."
                },
                "regex": { "type": "boolean", "description": "True if the pattern is a regular expression. Default: false." }
            },
            "required": ["pattern"],
            "additionalProperties": false
        })
    },
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchArgs {
    pattern: String,
    path: Option<String>,
    regex: Option<bool>,
}

#[derive(Debug)]
pub struct SearchCode {
    root: PathBuf,
    pub start: ProjectPath,
    pattern: Regex,
}

impl SearchCode {
    pub fn prepare(args: SearchArgs, reach: &Reach) -> Result<Self> {
        if args.pattern.trim().is_empty() {
            return Err(CoreError::InvalidInput("The text to find is empty.".into()));
        }
        let source =
            if args.regex.unwrap_or(false) { args.pattern.clone() } else { regex::escape(&args.pattern) };
        let pattern = RegexBuilder::new(&source)
            .case_insensitive(!has_uppercase(&args.pattern, args.regex.unwrap_or(false)))
            .build()
            .map_err(|e| CoreError::InvalidInput(format!("Invalid regular expression: {e}")))?;
        let start = reach.resolve_existing(args.path.as_deref().unwrap_or("."))?;
        // Outside the project, only the .gitignore files from the requested folder on apply.
        let root = if start.rel.is_absolute() { start.abs.clone() } else { resolve_existing(&reach.root, ".")?.abs };
        Ok(Self { root, start, pattern })
    }

    pub fn execute(&self, stop: &CancellationToken) -> Result<String> {
        // Always walk from the root, down to the requested path, so that the .gitignore
        // of the project applies. Those above the project do not.
        let walk = walk(&self.root, self.start.abs.clone());

        let began = Instant::now();
        let mut matches = Vec::new();
        let mut notes = Vec::new();
        let (mut secrets, mut large, mut cut) = (0, 0, 0);
        let over = || stop.is_cancelled() || began.elapsed() > MAX_TIME;
        let too_long = format!("search stopped after {} s, results are incomplete: give a path", MAX_TIME.as_secs());
        'files: for entry in walk {
            if over() {
                notes.push(too_long);
                break;
            }
            // Unreadable folders are skipped, like unreadable files below.
            let Ok(entry) = entry else { continue };
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                continue;
            }
            let below = entry.path().strip_prefix(&self.root).unwrap_or(entry.path());
            let whole = self.start.rel.is_absolute().then(|| match below.as_os_str().is_empty() {
                true => self.start.rel.clone(),
                false => self.start.rel.join(below),
            });
            let rel = whole.as_deref().unwrap_or(below);
            if is_sensitive(rel) {
                secrets += 1;
                continue;
            }
            if entry.metadata().is_ok_and(|m| m.len() > MAX_FILE_BYTES) {
                large += 1;
                continue;
            }
            let Ok(bytes) = std::fs::read(entry.path()) else { continue };
            if bytes.contains(&0) {
                continue;
            }
            let name = display_rel(rel);
            for (i, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
                if i % 64 == 0 && over() {
                    notes.push(too_long);
                    break 'files;
                }
                let line = line.trim_end();
                if line.len() > MAX_SEARCHED_LINE {
                    cut += 1;
                }
                let line = &line[..line.floor_char_boundary(MAX_SEARCHED_LINE)];
                let Some(m) = self.pattern.find(line) else { continue };
                if matches.len() == MAX_MATCHES {
                    notes.push(format!("more than {MAX_MATCHES} matches, only the first ones are shown"));
                    break 'files;
                }
                matches.push(format!("{name}:{}: {}", i + 1, excerpt(line, m.start())));
            }
        }
        if secrets > 0 {
            notes.push(format!("{secrets} file(s) that may hold secrets not searched"));
        }
        if large > 0 {
            notes.push(format!("{large} file(s) larger than {} MB not searched", MAX_FILE_BYTES / 1024 / 1024));
        }
        if cut > 0 {
            notes.push(format!("{cut} very long line(s): only the first {} KB searched", MAX_SEARCHED_LINE / 1000));
        }
        if matches.is_empty() {
            matches.push("No match.".into());
        }
        matches.extend(notes.into_iter().map(|n| format!("({n})")));
        Ok(matches.join("\n"))
    }
}

/// Uppercase letters of a regular expression do not count in escapes such as `\W`.
fn has_uppercase(pattern: &str, regex: bool) -> bool {
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        if regex && c == '\\' {
            chars.next();
        } else if c.is_uppercase() {
            return true;
        }
    }
    false
}

/// The line, or the part around the match if it is too long.
fn excerpt(line: &str, match_start: usize) -> String {
    if line.chars().count() <= MAX_LINE {
        return line.trim_start().to_owned();
    }
    let skip = line[..match_start].chars().count().saturating_sub(MAX_LINE / 4);
    let part: String = line.chars().skip(skip).take(MAX_LINE).collect();
    format!("…{part}…")
}

const MAX_LISTED: usize = 50_000;

/// The files of a folder that a message can name.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct ProjectFiles {
    pub folder: String,
    /// From this folder, with `/`.
    pub files: Vec<String>,
    /// There are more.
    pub cut: bool,
}

/// Lists what `search_code` would read, whatever the size and the content of the files: not
/// those that Git ignores, the packages, nor the files that may hold secrets.
pub fn list_files(root: &Path) -> ProjectFiles {
    let mut out = ProjectFiles { folder: root.display().to_string(), ..Default::default() };
    let began = Instant::now();
    for entry in walk(root, root.to_owned()).flatten() {
        if out.files.len() == MAX_LISTED || began.elapsed() > MAX_TIME {
            out.cut = true;
            break;
        }
        let rel = entry.path().strip_prefix(root).unwrap_or(entry.path());
        if entry.file_type().is_some_and(|t| t.is_file()) && !is_sensitive(rel) {
            out.files.push(display_rel(rel));
        }
    }
    out
}

/// Files of the project under `start`, without those that Git ignores nor the packages.
pub(super) fn walk(root: &Path, start: PathBuf) -> ignore::Walk {
    walker(root, start).build()
}

pub(crate) fn walker(root: &Path, start: PathBuf) -> WalkBuilder {
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(false)
        .parents(false)
        .require_git(false)
        .follow_links(false)
        .sort_by_file_name(|a, b| a.cmp(b))
        .filter_entry(move |e| {
            // Down to the requested path, then everything below.
            start.starts_with(e.path())
                || (e.path().starts_with(&start)
                    && e.file_name() != ".git"
                    && !PACKAGES.iter().any(|p| e.file_name() == *p))
        });
    builder
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use serde_json::{json, Value};
    use tokio_util::sync::CancellationToken;

    use crate::tools::prepare;

    fn run(root: &std::path::Path, args: Value) -> String {
        prepare("search_code", &args, root, &Default::default()).unwrap().action.execute(false, &CancellationToken::new(), &|_| {}).unwrap()
    }

    #[test]
    fn searches_the_project_only() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("proj");
        let w = |p: &str, c: &[u8]| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, c).unwrap();
        };
        w("src/a.rs", b"fn one() {}\n    let Needle = 1;\n");
        w("src/b.rs", b"// needle (x)\r\n");
        w("node_modules/lib.js", b"needle");
        w(".gitignore", b"dist/\n");
        w("dist/out.js", b"needle");
        w(".github/ci.yml", b"needle: 1");
        w(".git/HEAD", b"needle");
        w(".env", b"KEY=needle");
        w("image.bin", b"needle\0");
        w("big.txt", &[b"needle".as_slice(), &vec![b'x'; 2 * 1024 * 1024]].concat());
        std::fs::write(tmp.path().join(".gitignore"), "src/\n").unwrap(); // above the project
        std::fs::write(tmp.path().join("outside.txt"), "needle").unwrap();

        assert_eq!(
            run(&root, json!({"pattern": "needle"})),
            ".github/ci.yml:1: needle: 1\nsrc/a.rs:2: let Needle = 1;\nsrc/b.rs:1: // needle (x)\n\
             (1 file(s) that may hold secrets not searched)\n(1 file(s) larger than 2 MB not searched)"
        );
        assert_eq!(super::list_files(&root), super::ProjectFiles {
            folder: root.display().to_string(),
            files: [".github/ci.yml", ".gitignore", "big.txt", "image.bin", "src/a.rs", "src/b.rs"].map(String::from).into(),
            cut: false,
        });
        assert_eq!(super::list_files(&tmp.path().join("absent")).files.len(), 0);
        // Uppercase: exact case. Special characters are literal unless regex is asked.
        assert_eq!(run(&root, json!({"pattern": "Needle", "path": "src"})), "src/a.rs:2: let Needle = 1;");
        assert_eq!(run(&root, json!({"pattern": "(x)", "path": "src/b.rs"})), "src/b.rs:1: // needle (x)");
        assert_eq!(run(&root, json!({"pattern": r"fn \w+\(", "path": "src", "regex": true})), "src/a.rs:1: fn one() {}");
        assert_eq!(run(&root, json!({"pattern": "absent", "path": "src"})), "No match.");
        assert_eq!(run(&root, json!({"pattern": r"\W NEEDLE|needle\W", "path": "src/b.rs"})), "No match.");
        assert_eq!(run(&root, json!({"pattern": r"\Wneedle\W", "path": "src", "regex": true})).lines().count(), 2);
        // The project .gitignore applies even when asking for the ignored folder; packages
        // are searched only when asked.
        assert_eq!(run(&root, json!({"pattern": "needle", "path": "dist"})), "No match.");
        assert_eq!(run(&root, json!({"pattern": "needle", "path": "node_modules"})), "node_modules/lib.js:1: needle");

        let err = |a: Value| prepare("search_code", &a, &root, &Default::default()).unwrap_err().to_string();
        assert!(err(json!({"pattern": " "})).contains("empty"));
        assert!(err(json!({"pattern": "(", "regex": true})).contains("Invalid regular"));
        assert!(err(json!({"pattern": "x", "path": ".."})).contains("outside"));
    }

    #[cfg(windows)]
    #[test]
    fn links_are_not_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("proj");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(tmp.path().join("other")).unwrap();
        std::fs::write(tmp.path().join("other/x.txt"), "needle").unwrap();
        let out = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(root.join("link"))
            .arg(tmp.path().join("other"))
            .output()
            .unwrap();
        assert!(out.status.success());
        assert!(root.join("link/x.txt").exists());
        assert_eq!(run(&root, json!({"pattern": "needle"})), "No match.");
    }

    #[test]
    fn results_are_bounded() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("a.txt"), "é needle\n".repeat(150)).unwrap();
        std::fs::write(tmp.path().join("min.js"), format!("{}needle{}", "é".repeat(5000), "x".repeat(5000))).unwrap();
        let out = run(tmp.path(), json!({"pattern": "needle", "path": "a.txt"}));
        assert_eq!(out.lines().count(), 101);
        assert!(out.ends_with("(more than 100 matches, only the first ones are shown)"));
        let out = run(tmp.path(), json!({"pattern": "needle", "path": "min.js"}));
        assert!(out.contains("needle") && out.chars().count() < 220, "{out}");
    }

    /// A panic here would close the application (release builds abort).
    #[test]
    fn matches_at_the_end_of_long_lines() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("a.txt"), format!("{}   \n{}é   ", "x".repeat(300), "é".repeat(15_000))).unwrap();
        for p in ["$", r"\s$", " $", "x$", "TODO|$", "é$", "^"] {
            let out = run(tmp.path(), json!({"pattern": p, "regex": true}));
            assert!(out.starts_with("No match.") || out.starts_with("a.txt:"), "{p}: {out}");
        }
    }

    #[test]
    fn slow_searches_end() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("min.js"), "abcdefghij".repeat(200_000)).unwrap();
        let slow = json!({"pattern": r"(?:\w{1,20}){1,10}!", "regex": true});
        let began = Instant::now();
        assert_eq!(run(tmp.path(), slow), "No match.\n(1 very long line(s): only the first 20 KB searched)");
        assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());

        let stop = CancellationToken::new();
        stop.cancel();
        let call = prepare("search_code", &json!({"pattern": "a"}), tmp.path(), &Default::default()).unwrap();
        assert!(call.action.execute(false, &stop, &|_| {}).unwrap().contains("incomplete"));
    }
}
