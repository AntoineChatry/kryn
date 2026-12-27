//! Tools that create or change a file of the project.
//!
//! `prepare` computes the whole new content, so that the user decides on the exact change;
//! `execute` applies it only if the file is still the one they saw.

use std::io::Write;
use std::path::Path;

use serde::Deserialize;
use serde_json::json;

use super::text_edit::{main_ending, replace_once, with_ending, EditError, MAX_MATCHES};
use super::ToolSpec;
use crate::diff::{file_diff, FileDiff};
use crate::error::{CoreError, Result};
use crate::paths::{ProjectPath, Reach};
use crate::permissions::Risk;
use crate::sensitive::{is_sensitive, TEMP_PREFIX, TEMP_SUFFIX};

/// Larger files are refused, before or after the change: both versions are stored.
const MAX_BYTES: usize = 256 * 1024;

pub const WRITE_FILE: ToolSpec = ToolSpec {
    name: "write_file",
    description: "Create a file with this content, or replace the whole content of an existing file. \
                  To change a part of a file, use edit_file.",
    risk: Risk::Write,
    parameters: || {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "File path relative to the project root. Missing folders are created." },
                "content": { "type": "string", "description": "Complete content of the file." }
            },
            "required": ["path", "content"],
            "additionalProperties": false
        })
    },
};

pub const EDIT_FILE: ToolSpec = ToolSpec {
    name: "edit_file",
    description: "Replace one excerpt of an existing file. old_text is copied exactly from the file, \
                  with its indentation, and must be found only once: include neighbouring lines if needed.",
    risk: Risk::Write,
    parameters: || {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "File path relative to the project root." },
                "old_text": { "type": "string", "description": "Text to replace, without line numbers." },
                "new_text": { "type": "string", "description": "Text that takes its place. Empty: delete old_text." }
            },
            "required": ["path", "old_text", "new_text"],
            "additionalProperties": false
        })
    },
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WriteFileArgs {
    path: String,
    content: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditFileArgs {
    path: String,
    old_text: String,
    new_text: String,
}

/// A change ready to be shown, then applied.
#[derive(Debug)]
pub struct Change {
    reach: Reach,
    /// As given by the model, to resolve it again when writing.
    input: String,
    pub file: ProjectPath,
    /// `None`: the file does not exist.
    pub before: Option<String>,
    pub after: String,
    /// The excerpt was found by ignoring spaces at the end of lines.
    approximate: bool,
}

fn invalid(message: String) -> CoreError {
    CoreError::InvalidInput(message)
}

/// Checked before looking at the file: the answer says nothing about its content.
fn check_text(text: &str) -> Result<()> {
    if text.len() > MAX_BYTES {
        return Err(invalid(format!("Text too large (maximum {} KB).", MAX_BYTES / 1024)));
    }
    if text.contains('\0') {
        return Err(invalid("The proposed content is not text (null character).".into()));
    }
    Ok(())
}

fn current_text(file: &ProjectPath) -> Result<Option<String>> {
    let name = file.display();
    if file.abs.is_dir() {
        return Err(invalid(format!("“{name}” is a folder.")));
    }
    if std::fs::metadata(&file.abs).is_ok_and(|m| m.len() > MAX_BYTES as u64) {
        return Err(invalid(format!("“{name}” is too large to be changed (maximum {} KB).", MAX_BYTES / 1024)));
    }
    let Some(bytes) = read_current(file)? else { return Ok(None) };
    String::from_utf8(bytes)
        .ok()
        .filter(|t| !t.contains('\0'))
        .map(Some)
        .ok_or_else(|| invalid(format!("“{name}” is not a UTF-8 text file.")))
}

impl Change {
    fn new(
        reach: &Reach,
        input: String,
        file: ProjectPath,
        before: Option<String>,
        after: String,
        approximate: bool,
    ) -> Result<Self> {
        let name = file.display();
        // Not said for a secret file: it would confirm a guess about its content.
        if !is_sensitive(&file.rel) {
            if after.len() > MAX_BYTES {
                return Err(invalid(format!("Content too large for “{name}” (maximum {} KB).", MAX_BYTES / 1024)));
            }
            if before.as_deref() == Some(after.as_str()) {
                return Err(invalid(format!("“{name}” already has this text: nothing to change.")));
            }
        }
        Ok(Self { reach: reach.clone(), input, file, before, after, approximate })
    }

    pub fn write(args: WriteFileArgs, reach: &Reach) -> Result<Self> {
        check_text(&args.content)?;
        let file = reach.resolve_for_write(&args.path)?;
        let before = current_text(&file)?;
        if before.is_some() && is_sensitive(&file.rel) {
            return Err(invalid(format!(
                "“{}” may contain secrets: replacing it entirely is not allowed, use edit_file.",
                file.display()
            )));
        }
        let content = args.content.trim_start_matches('\u{feff}');
        let after = match &before {
            Some(b) => {
                let bom = if b.starts_with('\u{feff}') { "\u{feff}" } else { "" };
                format!("{bom}{}", with_ending(content, main_ending(b)))
            }
            None => {
                let ext = file.rel.extension().unwrap_or_default().to_ascii_lowercase();
                with_ending(content, if ext == "bat" || ext == "cmd" { "\r\n" } else { "\n" })
            }
        };
        Self::new(reach, args.path, file, before, after, false)
    }

    pub fn edit(args: EditFileArgs, reach: &Reach) -> Result<Self> {
        check_text(&args.new_text)?;
        let file = reach.resolve_existing(&args.path)?;
        reach.check_write(&file)?;
        let name = file.display();
        let before = current_text(&file)?.ok_or_else(|| invalid(format!("“{name}” was not found.")))?;
        let edited = replace_once(&before, &args.old_text, &args.new_text).map_err(|e| {
            if is_sensitive(&file.rel) {
                return invalid(format!("old_text was not found or is not unique in “{name}”."));
            }
            invalid(match e {
                EditError::Empty => "old_text is empty: give the text to replace.".into(),
                EditError::NotFound => {
                    format!("old_text was not found in “{name}”: read the file again and copy the exact text.")
                }
                EditError::Indentation(line) => format!(
                    "old_text is on line {line} of “{name}” with another indentation: \
                     copy the lines exactly, including the spaces at the beginning."
                ),
                EditError::Multiple(n) => format!(
                    "old_text is found {}{n} times in “{name}”: add neighbouring lines to designate a single place.",
                    if n >= MAX_MATCHES { "at least " } else { "" }
                ),
            })
        })?;
        Self::new(reach, args.path, file, Some(before), edited.text, edited.approximate)
    }

    pub fn risk(&self) -> Risk {
        risk_of(&self.file)
    }

    pub fn diff(&self) -> FileDiff {
        file_diff(&self.file.display(), self.before.as_deref(), &self.after)
    }

    pub fn execute(&self) -> Result<String> {
        let name = self.file.display();
        // The user may have taken hours to answer: the path may lead elsewhere now.
        if self.reach.resolve_for_write(&self.input)? != self.file {
            return Err(changed(&name));
        }
        replace(&self.file, self.before.as_deref().map(str::as_bytes), self.after.as_bytes())?;
        let d = self.diff();
        let mut done = match &self.before {
            None => format!("{name} created ({} lines).", d.added),
            Some(_) => format!("{name} changed (+{} -{} lines).", d.added, d.removed),
        };
        if self.approximate {
            done.push_str(" old_text did not match exactly: spaces at the end of lines were ignored.");
        }
        Ok(done)
    }
}

/// Files of git itself can make it run commands, also in a repository without `.git`
/// folder (bare), recognised by its content.
pub(super) fn risk_of(file: &ProjectPath) -> Risk {
    let is_repository = |d: &Path| d.join("HEAD").exists() && d.join("objects").is_dir() && d.join("refs").is_dir();
    let head = file.rel.file_name().is_some_and(|n| n.eq_ignore_ascii_case("HEAD"));
    let depth = file.rel.components().count();
    if head || file.abs.ancestors().skip(1).take(depth).any(is_repository) {
        Risk::Critical
    } else {
        Risk::Write
    }
}

/// Puts `before` back in a file that a change left as `after`. `None`: the file does not
/// exist then. Nothing to write if it is already so. `false`: the file holds something else,
/// it is left as it is.
///
/// `path`: as `ProjectPath::display` gave it.
pub(crate) fn undo(reach: &Reach, path: &str, before: Option<&[u8]>, after: Option<&[u8]>) -> Result<bool> {
    if !can_undo(reach, path, before, after)? {
        return Ok(false);
    }
    let file = reach.resolve_for_write(path)?;
    if read_current(&file)?.as_deref() == before {
        return Ok(true);
    }
    match before {
        Some(b) => replace(&file, after, b)?,
        None => std::fs::remove_file(&file.abs)?,
    }
    Ok(true)
}

pub(crate) fn can_undo(reach: &Reach, path: &str, before: Option<&[u8]>, after: Option<&[u8]>) -> Result<bool> {
    let file = reach.resolve_for_write(path)?;
    if file.display() != path || file.abs.is_dir() {
        return Ok(false);
    }
    let current = read_current(&file)?;
    Ok(current.as_deref() == before || current.as_deref() == after)
}

pub(super) fn changed(name: &str) -> CoreError {
    invalid(format!("“{name}” has changed since the proposal: nothing was written. Read the file again."))
}

/// Content of the file, `None` if it does not exist.
pub(crate) fn read_current(file: &ProjectPath) -> Result<Option<Vec<u8>>> {
    match std::fs::read(&file.abs) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Writes `after`, provided that the file still holds `before` (`None`: does not exist).
///
/// The content goes to a temporary file that then takes the place of the target: the file
/// is never half written, and another name of the same file (hard link) is not changed.
/// The permissions set on the file itself are lost, those of its folder apply.
pub(crate) fn replace(file: &ProjectPath, before: Option<&[u8]>, after: &[u8]) -> Result<()> {
    let check = || {
        if read_current(file)?.as_deref() == before {
            return Ok(());
        }
        Err(changed(&file.display()))
    };
    check()?;
    let folder = file.abs.parent().ok_or_else(|| CoreError::Internal("file without folder".into()))?;
    std::fs::create_dir_all(folder)?;
    // Name known by `sensitive`: it may be left behind if the computer stops right now.
    let mut tmp = tempfile::Builder::new().prefix(TEMP_PREFIX).suffix(TEMP_SUFFIX).tempfile_in(folder)?;
    tmp.write_all(after)?;
    tmp.as_file().sync_all()?;
    check()?;
    match before {
        Some(_) => tmp.persist(&file.abs),
        None => tmp.persist_noclobber(&file.abs),
    }
    .map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::paths::resolve_for_write;
    use crate::tools::{prepare, Action};

    fn change(root: &Path, tool: &str, args: Value) -> Result<Change> {
        match prepare(tool, &args, root, &Default::default())?.action {
            Action::Change(c) => Ok(c),
            other => panic!("{other:?}"),
        }
    }
    fn edit(root: &Path, path: &str, old: &str, new: &str) -> Result<Change> {
        change(root, "edit_file", json!({"path": path, "old_text": old, "new_text": new}))
    }
    fn write(root: &Path, path: &str, content: &str) -> Result<Change> {
        change(root, "write_file", json!({"path": path, "content": content}))
    }
    fn message<T: std::fmt::Debug>(r: Result<T>) -> String {
        r.unwrap_err().to_string()
    }

    #[test]
    fn undo_only_touches_what_was_written() {
        let undo = |root: &Path, path: &str, before: Option<&str>, after: &str| {
            super::undo(&root.into(), path, before.map(str::as_bytes), Some(after.as_bytes()))
        };
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let file = root.join("src/a.txt");
        let put = |text: &str| std::fs::write(&file, text).unwrap();
        let read = || std::fs::read_to_string(&file).unwrap();
        std::fs::create_dir(root.join("src")).unwrap();

        put("new\r\n");
        assert!(undo(root, "src/a.txt", Some("\u{feff}old\r\n"), "new\r\n").unwrap());
        assert_eq!(read(), "\u{feff}old\r\n");
        // Already undone, by Git for example.
        assert!(undo(root, "src/a.txt", Some("\u{feff}old\r\n"), "new\r\n").unwrap());

        put("new\r\nby the user");
        for before in [Some("old"), None] {
            assert!(!undo(root, "src/a.txt", before, "new\r\n").unwrap());
            assert_eq!(read(), "new\r\nby the user");
        }
        // Deleted meanwhile: not created again.
        std::fs::remove_file(&file).unwrap();
        assert!(!undo(root, "src/a.txt", Some("old"), "new").unwrap());
        assert!(!file.exists());

        put("created");
        assert!(undo(root, "src/a.txt", None, "created").unwrap());
        assert!(!file.exists() && root.join("src").exists());
        assert!(undo(root, "src/a.txt", None, "created").unwrap());
        std::fs::create_dir(&file).unwrap();
        assert!(!undo(root, "src/a.txt", None, "created").unwrap());
        assert!(undo(root, "../a.txt", None, "created").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn undo_does_not_follow_a_folder_that_became_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::create_dir(root.join("other")).unwrap();
        std::fs::write(root.join("other/a.txt"), "new").unwrap();
        let (link, target) = (root.join("src"), root.join("other"));
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&target).output().unwrap();
        assert!(made.status.success());
        assert!(!undo(&root.into(), "src/a.txt", Some(b"old"), Some(b"new")).unwrap());
        assert_eq!(std::fs::read_to_string(root.join("other/a.txt")).unwrap(), "new");
    }

    #[test]
    fn edit_and_write() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let read = |p: &str| String::from_utf8(std::fs::read(root.join(p)).unwrap()).unwrap();
        std::fs::write(root.join("a.rs"), "\u{feff}fn a() {\r\n    1\r\n}\r\n").unwrap();

        let c = edit(root, "a.rs", "    1", "    2\n    3").unwrap();
        assert_eq!(read("a.rs"), "\u{feff}fn a() {\r\n    1\r\n}\r\n", "nothing is written before execute");
        assert_eq!(c.execute().unwrap(), "a.rs changed (+2 -1 lines).");
        assert_eq!(read("a.rs"), "\u{feff}fn a() {\r\n    2\r\n    3\r\n}\r\n");

        assert!(write(root, "a.rs", "x\ny").unwrap().execute().unwrap().contains("changed"));
        assert_eq!(read("a.rs"), "\u{feff}x\r\ny");
        assert_eq!(write(root, "new/b.rs", "x\r\ny\r\n").unwrap().execute().unwrap(), "new/b.rs created (2 lines).");
        assert_eq!(read("new/b.rs"), "x\ny\n");
        write(root, "run.CMD", "a\nb").unwrap().execute().unwrap();
        assert_eq!(read("run.CMD"), "a\r\nb");

        std::fs::write(root.join("t.txt"), "a  \nb\n").unwrap();
        assert!(edit(root, "t.txt", "a\nb", "c").unwrap().execute().unwrap().contains("spaces at the end"));
    }

    #[test]
    fn refused_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let w = |p: &str, c: &[u8]| std::fs::write(root.join(p), c).unwrap();
        w("a.txt", b"one\n  two\none\n");
        w("latin.txt", b"caf\xe9");
        w("big.txt", "x".repeat(MAX_BYTES + 1).as_bytes());
        std::fs::create_dir(root.join("src")).unwrap();
        assert!(message(edit(root, "a.txt", "one", "x")).contains("2 times"));
        assert!(message(edit(root, "a.txt", "three", "x")).contains("not found"));
        assert!(message(edit(root, "a.txt", "", "x")).contains("empty"));
        assert!(message(edit(root, "a.txt", "one\ntwo", "x")).contains("line 1"));
        assert!(message(edit(root, "a.txt", "two", "two")).contains("nothing to change"));
        assert!(message(edit(root, "no.txt", "a", "b")).contains("not found"));
        assert!(message(edit(root, "latin.txt", "caf", "b")).contains("UTF-8"));
        assert!(message(write(root, "latin.txt", "b")).contains("UTF-8"));
        assert!(message(write(root, "big.txt", "b")).contains("too large"));
        assert!(message(write(root, "c.txt", &"x".repeat(MAX_BYTES + 1))).contains("too large"));
        assert!(message(write(root, "src", "b")).contains("folder"));
        assert!(message(write(root, ".", "b")).contains("folder"));
        assert!(message(write(root, "../c.txt", "b")).contains("outside"));
    }

    /// Errors come before the user's agreement: they must not describe the file.
    #[test]
    fn errors_about_secret_files_say_nothing_of_their_content() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::write(root.join(".env"), "A=1\nB=1\n  C=2\nD=4\nE=5\n").unwrap();
        let errors: Vec<String> = ["=1", "Z", "B=1\nC=2", ""].iter().map(|old| message(edit(root, ".env", old, "x"))).collect();
        assert!(errors.iter().all(|e| *e == errors[0] && e.contains("not found or is not unique")), "{errors:?}");
        assert!(message(write(root, ".env", "x")).contains("edit_file"));
        // Same answer for a right and a wrong guess.
        for new in ["\0".to_owned(), "x".repeat(MAX_BYTES + 1)] {
            assert_eq!(message(edit(root, ".env", "A=1", &new)), message(edit(root, ".env", "Z", &new)));
        }
        edit(root, ".env", "A=1", &"x".repeat(MAX_BYTES)).unwrap();
        // Without change: the question is asked like for any other excerpt found.
        edit(root, ".env", "A=1", "A=1").unwrap();
        write(root, "new.env", "x").unwrap();
    }

    #[test]
    fn files_of_git_are_critical() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for d in ["bare/objects", "bare/refs", "src"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        std::fs::write(root.join("bare/HEAD"), "ref").unwrap();
        let risk = |p: &str| write(root, p, "x").unwrap().risk();
        for p in ["HEAD", "src/head", "bare/config", "bare/hooks/pre-commit"] {
            assert_eq!(risk(p), Risk::Critical, "{p}");
        }
        for p in ["config", "src/config", "src/new/x.rs"] {
            assert_eq!(risk(p), Risk::Write, "{p}");
        }
    }

    /// The folder becomes a link to another place while the user thinks.
    #[cfg(windows)]
    #[test]
    fn a_folder_replaced_by_a_junction() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, outside) = (tmp.path().join("p"), tmp.path().join("outside"));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir(&outside).unwrap();
        let c = write(&root, "src/a.txt", "x").unwrap();
        std::fs::remove_dir(root.join("src")).unwrap();
        let link = |to: &Path| {
            let out = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(root.join("src")).arg(to).output();
            assert!(out.unwrap().status.success());
        };
        link(&outside);
        assert!(message(c.execute()).contains("outside"));
        std::fs::remove_dir(root.join("src")).unwrap();
        std::fs::create_dir(root.join("other")).unwrap();
        link(&root.join("other"));
        assert!(message(c.execute()).contains("has changed"));
        assert_eq!(std::fs::read_dir(&outside).unwrap().count() + std::fs::read_dir(root.join("other")).unwrap().count(), 0);
    }

    #[test]
    fn replacing_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let names = || {
            let mut n: Vec<_> =
                std::fs::read_dir(root).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            n.sort();
            n
        };
        let a = resolve_for_write(root, "a.txt").unwrap();
        replace(&a, None, b"one").unwrap();
        assert_eq!(std::fs::read(&a.abs).unwrap(), b"one");
        std::fs::hard_link(&a.abs, root.join("b.txt")).unwrap();
        replace(&a, Some(b"one"), b"two").unwrap();
        assert_eq!(std::fs::read(&a.abs).unwrap(), b"two");
        assert_eq!(std::fs::read(root.join("b.txt")).unwrap(), b"one", "the other name keeps its content");

        // Changed, created or deleted since the proposal: nothing is written.
        for before in [Some(&b"one"[..]), None] {
            assert!(replace(&a, before, b"three").unwrap_err().to_string().contains("has changed"));
        }
        let gone = resolve_for_write(root, "gone.txt").unwrap();
        assert!(replace(&gone, Some(b"x"), b"y").unwrap_err().to_string().contains("has changed"));
        assert_eq!(std::fs::read(&a.abs).unwrap(), b"two");

        let deep = resolve_for_write(root, "x/y/z.txt").unwrap();
        replace(&deep, None, b"z").unwrap();
        assert_eq!(std::fs::read(&deep.abs).unwrap(), b"z");
        assert_eq!(names(), ["a.txt", "b.txt", "x"], "no temporary file is left");
    }

    /// A file open in a program that does not share it: an error, the content is intact.
    #[cfg(windows)]
    #[test]
    fn locked_files_are_left_intact() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let a = resolve_for_write(tmp.path(), "a.txt").unwrap();
        std::fs::write(&a.abs, "one").unwrap();
        const SHARE_READ: u32 = 1;
        let lock = std::fs::OpenOptions::new().read(true).share_mode(SHARE_READ).open(&a.abs).unwrap();
        replace(&a, Some(b"one"), b"two").unwrap_err();
        drop(lock);
        assert_eq!(std::fs::read(&a.abs).unwrap(), b"one");
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 1);
    }
}
