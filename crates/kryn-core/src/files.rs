//! Files of a project shown to the user, who can change their text, create, rename and delete them
//! (Files screen). Nothing read here is given to a model.

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};
use similar::{Algorithm, DiffOp};

use crate::error::{CoreError, Result};
use crate::git::worktree;
use crate::paths::{self, ProjectPath};
use crate::recycle::{recycle, Recycled};
use crate::sensitive::is_sensitive;
use crate::tools::relocate::rename_new;
use crate::tools::text_edit::{main_ending, with_ending};
use crate::tools::walker;
use crate::tools::write::{read_current, replace};

const MAX_ENTRIES: usize = 5_000;
/// Longest beginning of a file shown. A larger file cannot be changed.
const MAX_SHOWN: u64 = 2 * 1024 * 1024;

#[derive(Debug, PartialEq, Serialize)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
    /// By Git, or an installed package: neither searched nor proposed.
    pub ignored: bool,
    /// Its name is that of a file which usually holds secrets.
    pub secret: bool,
    /// To a file or a folder which is somewhere else.
    pub link: bool,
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
        /// What `write` asks for. `None`: it would not keep the rest of the file as it is.
        version: Option<String>,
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

fn version_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// The editor only knows lines, and would take a lone CR for the end of one.
fn has_lone_cr(text: &str) -> bool {
    text.matches('\r').count() > text.matches("\r\n").count()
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
        let link = e.file_type().is_ok_and(|t| t.is_symlink());
        let folder = if link { e.path().is_dir() } else { e.file_type().is_ok_and(|t| t.is_dir()) };
        entries.push(Entry {
            folder,
            // Git ignores what the folder of the copies holds, not the folder.
            ignored: !kept.contains(&e.path()) || name == worktree::FOLDER,
            secret: !folder && is_sensitive(&dir.rel.join(&name)),
            link,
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
    let version = (utf8 && !cut && !has_lone_cr(&text)).then(|| version_of(&bytes));
    Ok(FileText::Text { text: text.trim_start_matches('\u{feff}').to_owned(), size, cut, utf8, version })
}

/// Writes the text typed by the user, whatever its line endings, and returns its version.
/// Refused if the file is no longer that of `version`, the one they read; `None`: if there is
/// one. The byte order mark and the endings of the lines left alone stay as they are.
pub fn write(root: &Path, path: &str, text: &str, version: Option<&str>) -> Result<String> {
    if text.contains('\0') {
        return Err(CoreError::InvalidInput("The text holds a null character: the file would no longer be a text.".into()));
    }
    let file = paths::resolve_for_write(root, path)?;
    let unwritable = |e: std::io::Error| CoreError::InvalidInput(format!("“{path}” cannot be written: {e}"));
    let changed = || CoreError::InvalidInput(format!("“{path}” has changed on the disk since you opened it: nothing was written."));
    if file.abs.is_dir() {
        return Err(changed());
    }
    let before = match read_current(&file) {
        Err(CoreError::Io(e)) => return Err(unreadable(path, e)),
        r => r?,
    };
    if before.as_deref().map(version_of).as_deref() != version {
        return Err(changed());
    }
    let after = match &before {
        Some(b) => with_endings_of(std::str::from_utf8(b).map_err(|_| changed())?, text),
        None => {
            let ext = file.rel.extension().unwrap_or_default().to_ascii_lowercase();
            with_ending(text, if ext == "bat" || ext == "cmd" { "\r\n" } else { "\n" })
        }
    };
    if after.len() as u64 > MAX_SHOWN {
        return Err(CoreError::InvalidInput(format!("Text too large for this screen (maximum {} MB).", MAX_SHOWN / 1024 / 1024)));
    }
    match replace(&file, before.as_deref(), after.as_bytes()) {
        Err(CoreError::Io(e)) => Err(unwritable(e)),
        // Changed while it was being written.
        Err(CoreError::InvalidInput(_)) => Err(changed()),
        r => r.map(|()| version_of(after.as_bytes())),
    }
}

/// What Git and Kryn manage: the folder of Git, and the copies made for the sessions.
fn check_ours(at: &ProjectPath, path: &str) -> Result<()> {
    let names: Vec<_> = at.rel.components().map(|c| c.as_os_str()).collect();
    let copy = names.iter().position(|n| n.eq_ignore_ascii_case(worktree::FOLDER)).is_some_and(|i| i + 2 >= names.len());
    if copy || names.iter().any(|n| n.eq_ignore_ascii_case(".git")) {
        return Err(CoreError::InvalidInput(format!("“{path}” is managed by Git or by Kryn: it is not changed here.")));
    }
    Ok(())
}

/// The folder of `path`, which `resolve` reads, with its name added: a link is not followed.
fn at(path: &str, resolve: impl FnOnce(&str) -> Result<ProjectPath>) -> Result<Option<ProjectPath>> {
    let p = Path::new(path);
    let Some(name) = p.file_name() else { return Ok(None) };
    let folder = p.parent().map(Path::to_string_lossy).filter(|f| !f.is_empty()).unwrap_or(".".into());
    let ProjectPath { mut abs, mut rel } = resolve(&folder)?;
    abs.push(name);
    rel.push(name);
    Ok(Some(ProjectPath { abs, rel }))
}

/// Something that is there, itself if it is a link.
fn locate(root: &Path, path: &str) -> Result<ProjectPath> {
    let found = at(path, |folder| resolve(root, folder))?.filter(|f| std::fs::symlink_metadata(&f.abs).is_ok());
    found.ok_or_else(|| CoreError::NotFound(format!("“{path}” is no longer there, or leads outside the project.")))
}

/// Where something is, as the Shell reads it: it refuses `\\?\UNC\` and the long paths in `\\?\`.
/// Without it, it would drop a dot at the end of a name and take another file.
pub fn for_shell(root: &Path, path: &str) -> Result<PathBuf> {
    let at = locate(root, path)?;
    Ok(if paths::can_be_created(&at.rel) { crate::projects::strip_verbatim(at.abs) } else { at.abs })
}

/// The same as `locate`, if it can be changed here.
fn existing(root: &Path, path: &str) -> Result<ProjectPath> {
    let found = locate(root, path)?;
    check_ours(&found, path)?;
    Ok(found)
}

/// A path typed by the user, with the case they typed even if something has this name.
fn typed(root: &Path, path: &str) -> Result<ProjectPath> {
    let refused = || {
        CoreError::InvalidInput(format!("“{path}” cannot be used: it leads outside the project or into a file, or a name has a character that Windows refuses (< > : | ? * …), ends with a dot or a space, or is reserved (CON, NUL…)."))
    };
    let allowed = |p: &str| paths::resolve_for_write(root, p).map_err(|_| refused());
    allowed(path)?;
    let to = at(path, allowed)?.ok_or_else(refused)?;
    check_ours(&to, path)?;
    Ok(to)
}

fn already(path: &str) -> CoreError {
    CoreError::InvalidInput(format!("“{path}” already exists: nothing was changed."))
}

/// Creates an empty file or a folder, and the folders that lead to it. Returns its path.
pub fn create(root: &Path, path: &str, folder: bool) -> Result<String> {
    let to = typed(root, path)?;
    let failed = |e: std::io::Error| {
        // For a folder in the way of a file, Windows only says that access is denied.
        if std::fs::symlink_metadata(&to.abs).is_ok() {
            return already(path);
        }
        CoreError::InvalidInput(format!("“{path}” cannot be created: {e}"))
    };
    if let Some(parent) = to.abs.parent() {
        std::fs::create_dir_all(parent).map_err(failed)?;
    }
    if folder { std::fs::create_dir(&to.abs) } else { std::fs::File::create_new(&to.abs).map(drop) }.map_err(failed)?;
    Ok(to.display())
}

/// Renames or moves a file, a folder or a link, without replacing anything. Returns its path.
pub fn rename(root: &Path, from: &str, to: &str) -> Result<String> {
    let old = existing(root, from)?;
    let new = typed(root, to)?;
    if new.rel.components().count() > old.rel.components().count() && paths::starts_with_ignore_case(&new.rel, &old.rel) {
        return Err(CoreError::InvalidInput(format!("“{from}” cannot be moved into itself.")));
    }
    let failed = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::AlreadyExists => already(to),
        _ => CoreError::InvalidInput(format!("“{from}” cannot be renamed: {e}")),
    };
    if let Some(parent) = new.abs.parent() {
        std::fs::create_dir_all(parent).map_err(failed)?;
    }
    rename_new(&old.abs, &new.abs).map_err(failed)?;
    Ok(new.display())
}

/// Moves a file or a folder to the Recycle Bin. A link is removed, not what it leads to.
/// `owner`: see `recycle`.
pub fn delete(root: &Path, path: &str, owner: isize) -> Result<Recycled> {
    let old = existing(root, path)?;
    if std::fs::symlink_metadata(&old.abs).is_ok_and(|m| m.is_symlink()) {
        return std::fs::remove_dir(&old.abs)
            .or_else(|_| std::fs::remove_file(&old.abs))
            .map(|()| Recycled::Deleted)
            .map_err(|e| CoreError::InvalidInput(format!("“{path}” cannot be deleted: {e}")));
    }
    // The Shell drops a dot at the end of a name: it would take another file.
    if !paths::can_be_created(&old.rel) {
        return Err(CoreError::InvalidInput(format!("“{path}” has a name that Windows handles badly: rename it before you delete it.")));
    }
    match recycle(&crate::projects::strip_verbatim(old.abs), owner) {
        Ok(Recycled::NoBin) => Err(CoreError::InvalidInput(format!("There is no Recycle Bin for “{path}”: delete it in the Explorer."))),
        Ok(done) => Ok(done),
        Err(_) => Err(CoreError::InvalidInput(format!("“{path}” cannot be deleted: a program uses it, or Windows does not allow it."))),
    }
}

/// `new` with the byte order mark of `old`, and the ending each of its lines had there.
fn with_endings_of(old: &str, new: &str) -> String {
    let bom = if old.starts_with('\u{feff}') { "\u{feff}" } else { "" };
    let old = &old[bom.len()..];
    let main = main_ending(old);
    let crlf = old.matches("\r\n").count();
    if crlf == 0 || crlf == old.matches('\n').count() {
        return format!("{bom}{}", with_ending(new, main));
    }
    let new = with_ending(new, "\n");
    let bare = |l: &str| l.trim_end_matches('\n').trim_end_matches('\r').to_owned();
    let (was, is): (Vec<_>, Vec<_>) = (old.split_inclusive('\n').collect(), new.split_inclusive('\n').collect());
    let (a, b): (Vec<_>, Vec<_>) = (was.iter().map(|l| bare(l)).collect(), is.iter().map(|l| bare(l)).collect());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut out = bom.to_owned();
    for op in similar::capture_diff_slices_deadline(Algorithm::Myers, &a, &b, Some(deadline)) {
        // A line changed keeps the ending of the one it replaces.
        let from = if matches!(op, DiffOp::Insert { .. }) { 0..0 } else { op.old_range() };
        for (i, at) in op.new_range().enumerate() {
            out.push_str(&b[at]);
            if is[at].ends_with('\n') {
                let ending = was[from.clone()].get(i).filter(|l| l.ends_with('\n'));
                out.push_str(ending.map_or(main, |l| if l.ends_with("\r\n") { "\r\n" } else { "\n" }));
            }
        }
    }
    out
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
            FileText::Text { text, size, cut, utf8, version } => {
                assert_eq!(version.is_some(), utf8 && !cut, "{p}");
                (text, size, cut, utf8)
            }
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

    #[test]
    fn creates_renames_and_deletes_without_replacing() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("proj");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(root.join(".kryn-wt/s1/src")).unwrap();
        let text = |p: &str| std::fs::read_to_string(root.join(p)).unwrap();
        let names = |p: &str| {
            let mut all: Vec<_> = std::fs::read_dir(root.join(p)).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            all.sort();
            all
        };
        fn refused<T: std::fmt::Debug>(r: Result<T>, why: &str) {
            let e = r.unwrap_err().to_string();
            assert!(e.contains(why), "{e}");
        }

        assert_eq!(create(&root, "src\\lib/a.ts", false).unwrap(), "src/lib/a.ts");
        assert_eq!(create(&root, "docs/", true).unwrap(), "docs");
        std::fs::write(root.join("src/lib/a.ts"), "a").unwrap();
        refused(create(&root, "src/lib/A.ts", false), "already exists");
        refused(create(&root, "docs", true), "already exists");
        refused(create(&root, "docs", false), "already exists");
        assert_eq!(text("src/lib/a.ts"), "a");
        for p in ["../out.txt", "a?.txt", "nul.txt", "end.", "", "..", "src/lib/a.ts/b.ts", "in\u{200b}visible.ts"] {
            refused(create(&root, p, false), "cannot be used");
        }
        for p in [".git/hooks/x", ".GIT/x", ".kryn-wt", ".kryn-wt/s2"] {
            refused(create(&root, p, true), "managed by Git or by Kryn");
        }
        assert_eq!(names("."), [".git", ".kryn-wt", "docs", "src"]);

        // Only the case changes, then the folder.
        assert_eq!(rename(&root, "src/lib/a.ts", "src/lib/A.ts").unwrap(), "src/lib/A.ts");
        assert_eq!(names("src/lib"), ["A.ts"]);
        assert_eq!(rename(&root, "src/lib/A.ts", "new/deep/b.ts").unwrap(), "new/deep/b.ts");
        assert_eq!((names("src/lib").len(), text("new/deep/b.ts").as_str()), (0, "a"));
        assert_eq!(rename(&root, "new", "src/new").unwrap(), "src/new");
        assert_eq!(text("src/new/deep/b.ts"), "a");
        std::fs::write(root.join("docs/b.ts"), "other").unwrap();
        refused(rename(&root, "docs/b.ts", "src/new/deep/b.ts"), "already exists");
        refused(rename(&root, "docs", "src"), "already exists");
        refused(rename(&root, "src", "src/new/src"), "into itself");
        refused(rename(&root, "src", "SRC/x"), "into itself");
        refused(rename(&root, "missing", "x"), "no longer there");
        refused(rename(&root, ".kryn-wt/s1", "x"), "managed by");
        refused(rename(&root, ".git", "x"), "managed by");
        refused(rename(&root, "docs", "../docs"), "cannot be used");
        assert_eq!((text("src/new/deep/b.ts").as_str(), text("docs/b.ts").as_str()), ("a", "other"));
        assert_eq!((names("."), names("src")), (vec![".git".into(), ".kryn-wt".into(), "docs".into(), "src".into()], vec!["lib".to_owned(), "new".into()]));
        // Inside a copy, everything is allowed.
        assert_eq!(rename(&root, ".kryn-wt/s1/src", ".kryn-wt/s1/lib").unwrap(), ".kryn-wt/s1/lib");

        for p in ["", ".", "src/.."] {
            refused(delete(&root, p, 0), "no longer there");
        }
        refused(delete(&root, "../proj", 0), "no longer there");
        refused(delete(&root, ".git", 0), "managed by");
        refused(delete(&root, ".kryn-wt", 0), "managed by");
    }

    #[cfg(windows)]
    #[test]
    fn deletes_what_was_asked_and_nothing_else() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, out) = (tmp.path().join("proj"), tmp.path().join("out"));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir(&out).unwrap();
        std::fs::write(out.join("kept.txt"), "kept").unwrap();

        // A junction, which needs no right, to a folder outside the project.
        let link = root.join("link");
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&out).output().unwrap();
        assert!(made.status.success(), "{made:?}");
        assert!(folder(&root, ".").unwrap().entries.iter().any(|e| e.name == "link" && e.link && e.folder));
        let shown = for_shell(&root, "link").unwrap();
        assert!(shown.ends_with("proj/link") && !shown.to_string_lossy().starts_with(r"\\?\"), "{shown:?}");
        for outside in ["link/kept.txt", "../out", "gone", "."] {
            assert!(for_shell(&root, outside).is_err(), "{outside}");
        }
        assert_eq!(rename(&root, "link", "src/link").unwrap(), "src/link");
        assert!(delete(&root, "src/link/kept.txt", 0).unwrap_err().to_string().contains("no longer there"));
        assert_eq!(delete(&root, "src/link", 0).unwrap(), Recycled::Deleted);
        assert_eq!(std::fs::read_to_string(out.join("kept.txt")).unwrap(), "kept");
        assert_eq!(std::fs::read_dir(root.join("src")).unwrap().count(), 0);

        // For the Shell, "a." is "a".
        let dot = PathBuf::from(format!(r"\\?\{}", root.join("a").display()) + ".");
        std::fs::write(&dot, "dot").unwrap();
        std::fs::write(root.join("a"), "no dot").unwrap();
        assert!(for_shell(&root, "a.").unwrap().to_string_lossy().starts_with(r"\\?\"));
        assert!(delete(&root, "a.", 0).unwrap_err().to_string().contains("handles badly"));
        assert!(rename(&root, "a.", "b").is_ok());
        let Recycled::Moved(moved) = delete(&root, "b", 0).unwrap() else { panic!() };
        assert_eq!(std::fs::read_to_string(&moved).unwrap(), "dot");
        crate::recycle::empty(&moved);
        assert_eq!(std::fs::read_to_string(root.join("a")).unwrap(), "no dot");
    }

    #[test]
    fn writes_only_over_what_was_read() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("proj");
        std::fs::create_dir_all(root.join("src")).unwrap();
        let put = |p: &str, c: &[u8]| std::fs::write(root.join(p), c).unwrap();
        let on_disk = |p: &str| String::from_utf8(std::fs::read(root.join(p)).unwrap()).unwrap();
        let version = |p: &str| match read(&root, p, true).unwrap() {
            FileText::Text { version, .. } => version,
            other => panic!("{other:?}"),
        };
        let refused = |r: Result<String>, why: &str| {
            let e = r.unwrap_err().to_string();
            assert!(e.contains(why), "{e}");
        };

        put("src/a.rs", "\u{feff}one\r\ntwo\r\n".as_bytes());
        let first = version("src/a.rs").unwrap();
        let second = write(&root, "src/a.rs", "one\n2\né", Some(&first)).unwrap();
        assert_eq!(on_disk("src/a.rs"), "\u{feff}one\r\n2\r\né");
        assert_eq!(version("src/a.rs").unwrap(), second);
        // The version read first is that of a text which is no longer there.
        refused(write(&root, "src/a.rs", "mine", Some(&first)), "has changed on the disk");
        refused(write(&root, "src/a.rs", "mine", None), "has changed on the disk");
        put("src/a.rs", b"theirs");
        refused(write(&root, "src/a.rs", "mine", Some(&second)), "has changed on the disk");
        assert_eq!(on_disk("src/a.rs"), "theirs");

        // Deleted meanwhile: only put back if asked.
        let last = version("src/a.rs").unwrap();
        std::fs::remove_file(root.join("src/a.rs")).unwrap();
        refused(write(&root, "src/a.rs", "mine", Some(&last)), "has changed on the disk");
        write(&root, "src/a.rs", "a\nb", None).unwrap();
        write(&root, "run.cmd", "a\nb", None).unwrap();
        assert_eq!((on_disk("src/a.rs").as_str(), on_disk("run.cmd").as_str()), ("a\nb", "a\r\nb"));

        // What the editor would not keep as it is.
        for (p, bytes) in [("cr.txt", &b"a\rb\r\n"[..]), ("latin.txt", b"caf\xe9")] {
            put(p, bytes);
            assert_eq!(version(p), None, "{p}");
        }
        let v = version("run.cmd").unwrap();
        refused(write(&root, "run.cmd", "a\0", Some(&v)), "null character");
        refused(write(&root, "run.cmd", &"a".repeat(MAX_SHOWN as usize + 1), Some(&v)), "too large");
        refused(write(&root, "src", "a", None), "has changed on the disk");
        refused(write(&root, "../out.txt", "a", None), "outside the project");
        assert_eq!(on_disk("run.cmd"), "a\r\nb");
        assert!(!tmp.path().join("out.txt").exists());
        // No temporary file is left.
        assert_eq!(std::fs::read_dir(root.join("src")).unwrap().count(), 1);

        put("locked.txt", b"a");
        let mut rights = std::fs::metadata(root.join("locked.txt")).unwrap().permissions();
        rights.set_readonly(true);
        std::fs::set_permissions(root.join("locked.txt"), rights).unwrap();
        #[cfg(windows)]
        refused(write(&root, "locked.txt", "b", version("locked.txt").as_deref()), "cannot be written");
    }

    #[test]
    fn lines_left_alone_keep_their_endings() {
        let old = "a\r\nb\nc\r\nd\r\ne";
        for (new, expected) in [
            ("a\nb\nc\nd\ne", "a\r\nb\nc\r\nd\r\ne"),
            // Changed, added, deleted, and a last line that gets an ending.
            ("a\nB\nc\nd\ne", "a\r\nB\nc\r\nd\r\ne"),
            ("a\nb\nx\ny\nc\nd\ne", "a\r\nb\nx\r\ny\r\nc\r\nd\r\ne"),
            ("b\nc\nd\ne\n", "b\nc\r\nd\r\ne\r\n"),
            ("a\r\nb\r\nc", "a\r\nb\nc"),
            ("", ""),
        ] {
            assert_eq!(with_endings_of(old, new), expected, "{new:?}");
        }
        assert_eq!(with_endings_of("\u{feff}a\nb\r\nc\n", "a\nb\nc\n"), "\u{feff}a\nb\r\nc\n");
        assert_eq!(with_endings_of("a\nb", "x\r\ny"), "x\ny");
        assert_eq!(with_endings_of("", "x\ny"), "x\ny");
    }
}
