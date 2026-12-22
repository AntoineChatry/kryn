//! Files of a project shown to the user (Files screen). Nothing read here is given to a model,
//! and nothing is written.

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;

use serde::Serialize;

use crate::error::{CoreError, Result};
use crate::git::worktree;
use crate::paths::{self, ProjectPath};
use crate::sensitive::is_sensitive;
use crate::tools::walker;

const MAX_ENTRIES: usize = 5_000;
/// Longest beginning of a file shown.
const MAX_SHOWN: u64 = 2 * 1024 * 1024;

#[derive(Debug, PartialEq, Serialize)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
    /// By Git, or an installed package: neither searched nor proposed.
    pub ignored: bool,
    /// Its name is that of a file which usually holds secrets.
    pub secret: bool,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Folder {
    /// Folders first.
    pub entries: Vec<Entry>,
    /// There are more.
    pub cut: bool,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FileText {
    Text {
        text: String,
        size: u64,
        /// Only the beginning.
        cut: bool,
        /// False: some characters could not be read.
        utf8: bool,
    },
    Binary { size: u64 },
    /// Only read if the user asks for it.
    Secret,
}

fn resolve(root: &Path, path: &str) -> Result<ProjectPath> {
    paths::resolve_existing(root, path)
        .map_err(|_| CoreError::NotFound(format!("“{path}” is no longer there, or leads outside the project.")))
}

fn unreadable(path: &str, e: std::io::Error) -> CoreError {
    CoreError::InvalidInput(format!("“{path}” cannot be read: {e}"))
}

/// What a folder of the project holds, except `.git`. `path`: from the root, "." for the root.
pub fn folder(root: &Path, path: &str) -> Result<Folder> {
    let dir = resolve(root, path)?;
    let root = resolve(root, ".")?.abs;
    let depth = dir.rel.components().count() + 1;
    let kept: HashSet<_> = walker(&root, dir.abs.clone()).max_depth(Some(depth)).build().flatten().map(|e| e.into_path()).collect();
    let mut entries = vec![];
    let mut cut = false;
    for e in std::fs::read_dir(&dir.abs).map_err(|e| unreadable(path, e))? {
        let e = e.map_err(|e| unreadable(path, e))?;
        let name = e.file_name().to_string_lossy().into_owned();
        if name == ".git" {
            continue;
        }
        if entries.len() == MAX_ENTRIES {
            cut = true;
            break;
        }
        let folder = e.file_type().is_ok_and(|t| if t.is_symlink() { e.path().is_dir() } else { t.is_dir() });
        entries.push(Entry {
            folder,
            // Git ignores what the folder of the copies holds, not the folder.
            ignored: !kept.contains(&e.path()) || name == worktree::FOLDER,
            secret: !folder && is_sensitive(&dir.rel.join(&name)),
            name,
        });
    }
    entries.sort_by_cached_key(|e| (!e.folder, e.name.to_lowercase(), e.name.clone()));
    Ok(Folder { entries, cut })
}

/// The text of a file of the project. `reveal`: even if it may hold secrets.
pub fn read(root: &Path, path: &str, reveal: bool) -> Result<FileText> {
    let file = resolve(root, path)?;
    if !reveal && is_sensitive(&file.rel) {
        return Ok(FileText::Secret);
    }
    let f = std::fs::File::open(&file.abs).map_err(|e| unreadable(path, e))?;
    let size = f.metadata()?.len();
    let mut bytes = vec![];
    f.take(MAX_SHOWN).read_to_end(&mut bytes).map_err(|e| unreadable(path, e))?;
    if bytes.contains(&0) {
        return Ok(FileText::Binary { size });
    }
    let cut = size > MAX_SHOWN;
    if cut {
        // Not in the middle of a line, nor of a character.
        let end = bytes.iter().rposition(|b| *b == b'\n').or_else(|| bytes.iter().rposition(|b| b & 0xC0 != 0x80));
        bytes.truncate(end.unwrap_or(0));
    }
    let text = String::from_utf8_lossy(&bytes);
    let utf8 = matches!(text, std::borrow::Cow::Borrowed(_));
    Ok(FileText::Text { text: text.trim_start_matches('\u{feff}').to_owned(), size, cut, utf8 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_and_files_of_a_project() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("proj");
        let w = |p: &str, c: &[u8]| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, c).unwrap();
        };
        w("src/b.rs", "\u{feff}// é\r\n".as_bytes());
        w("src/A.rs", b"a");
        w("src/deep/c.rs", b"c");
        w("Zed.txt", b"caf\xe9");
        w(".env", b"KEY=1");
        w(".gitignore", b"dist/\n*.log\n");
        w("src/x.log", b"log");
        w("dist/out.js", b"out");
        w("node_modules/m/index.js", b"m");
        w(".git/HEAD", b"ref");
        w(".kryn-wt/.gitignore", b"*");
        w("image.bin", b"a\0b");
        std::fs::write(tmp.path().join("outside.txt"), "no").unwrap();

        let of = |p: &str| -> Vec<String> {
            let f = folder(&root, p).unwrap();
            assert!(!f.cut);
            let marks = |e: &Entry| [(e.folder, "/"), (e.ignored, " ignored"), (e.secret, " secret")].iter().filter(|m| m.0).map(|m| m.1).collect::<String>();
            f.entries.iter().map(|e| e.name.clone() + &marks(e)).collect()
        };
        assert_eq!(of("."), [".kryn-wt/ ignored", "dist/ ignored", "node_modules/ ignored", "src/", ".env secret", ".gitignore", "image.bin", "Zed.txt"]);
        assert_eq!(of("src"), ["deep/", "A.rs", "b.rs", "x.log ignored"]);
        assert_eq!(of("dist"), ["out.js ignored"]);

        let text = |p: &str| match read(&root, p, false).unwrap() {
            FileText::Text { text, size, cut, utf8 } => (text, size, cut, utf8),
            other => panic!("{other:?}"),
        };
        assert_eq!(text("src/b.rs"), ("// é\r\n".into(), 10, false, true));
        assert_eq!(text("Zed.txt"), ("caf\u{fffd}".into(), 4, false, false));
        assert_eq!(read(&root, "image.bin", false).unwrap(), FileText::Binary { size: 3 });
        assert_eq!(read(&root, ".env", false).unwrap(), FileText::Secret);
        assert!(matches!(read(&root, ".env", true).unwrap(), FileText::Text { text, .. } if text == "KEY=1"));

        // Only the beginning of a large file, up to a whole line, or a whole character.
        let line = "é".repeat(500) + "\n";
        w("large.txt", line.repeat(3_000).as_bytes());
        let (shown, _, cut, utf8) = text("large.txt");
        assert!(cut && utf8 && shown.len() < MAX_SHOWN as usize && shown.lines().all(|l| l.chars().count() == 500));
        w("line.txt", ("a".to_owned() + &"é".repeat(MAX_SHOWN as usize)).as_bytes());
        let (shown, _, cut, utf8) = text("line.txt");
        assert!(cut && utf8 && shown.len() > MAX_SHOWN as usize - 3);

        for p in ["..", "../outside.txt", "absent.txt"] {
            assert!(read(&root, p, true).is_err() && folder(&root, p).is_err(), "{p}");
        }
        assert!(read(&root, "src", false).is_err());
    }
}
