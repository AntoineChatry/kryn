//! Tools that delete or move a file of the project.
//!
//! Its content is kept before (`tool_calls::run`), so that the user can put it back. A file
//! that cannot be kept, too large or that may hold secrets, is refused.

use std::path::Path;

use serde::Deserialize;
use serde_json::json;

use super::outside::{Changed, Kind, MAX_FILE};
use super::write::{changed, read_current, risk_of};
use super::ToolSpec;
use crate::diff::{file_diff, FileDiff};
use crate::error::{CoreError, Result};
use crate::paths::{can_be_created, is_link, ProjectPath, Reach};
use crate::permissions::Risk;
use crate::sensitive::is_sensitive;

pub const DELETE_FILE: ToolSpec = ToolSpec {
    name: "delete_file",
    description: "Delete one file of the project, 1 MB at most. Not for folders.",
    risk: Risk::Critical,
    parameters: || {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "File path relative to the project root." }
            },
            "required": ["path"],
            "additionalProperties": false
        })
    },
};

pub const MOVE_FILE: ToolSpec = ToolSpec {
    name: "move_file",
    description: "Move or rename one file of the project, 1 MB at most. Not for folders. Never replaces \
                  another file, and does not change the files that mention it.",
    risk: Risk::Write,
    parameters: || {
        json!({
            "type": "object",
            "properties": {
                "from": { "type": "string", "description": "File path relative to the project root." },
                "to": { "type": "string", "description": "New path, with the file name. Missing folders are created." }
            },
            "required": ["from", "to"],
            "additionalProperties": false
        })
    },
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteFileArgs {
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveFileArgs {
    from: String,
    to: String,
}

/// A file that leaves its place, ready to be shown, then done.
#[derive(Debug)]
pub struct Relocation {
    reach: Reach,
    /// As given by the model, to resolve them again.
    input: String,
    input_to: String,
    pub file: ProjectPath,
    /// `None`: deleted.
    pub to: Option<ProjectPath>,
    content: Vec<u8>,
}

fn invalid(message: String) -> CoreError {
    CoreError::InvalidInput(message)
}

fn refuse_secret(file: &ProjectPath) -> Result<()> {
    if is_sensitive(&file.rel) {
        return Err(invalid(format!(
            "“{}” may contain secrets: Kryn keeps no copy of it and could not put it back. Ask the user to do it.",
            file.display()
        )));
    }
    Ok(())
}

impl Relocation {
    pub fn delete(args: DeleteFileArgs, reach: &Reach) -> Result<Self> {
        let (file, content) = Self::source(reach, &args.path)?;
        Ok(Self { reach: reach.clone(), input: args.path, input_to: String::new(), file, to: None, content })
    }

    pub fn rename(args: MoveFileArgs, reach: &Reach) -> Result<Self> {
        let (file, content) = Self::source(reach, &args.from)?;
        let to = reach.resolve_for_write(&args.to)?;
        refuse_secret(&to)?;
        if to == file {
            return Err(invalid(format!(
                "“{}” is already the path of this file (for Windows, the case of the letters makes no difference).",
                args.to
            )));
        }
        if to.abs.is_dir() {
            return Err(invalid(format!("“{}” is a folder: give the new path with the file name.", to.display())));
        }
        if to.abs.exists() {
            return Err(invalid(format!("“{}” already exists: it is not replaced.", to.display())));
        }
        Ok(Self { reach: reach.clone(), input: args.from, input_to: args.to, file, to: Some(to), content })
    }

    fn source(reach: &Reach, input: &str) -> Result<(ProjectPath, Vec<u8>)> {
        let file = reach.resolve_existing(input)?;
        reach.check_write(&file)?;
        let name = file.display();
        refuse_secret(&file)?;
        if is_link(&reach.root, input) {
            return Err(invalid(format!("“{input}” is a link to “{name}”: give the path of the file itself.")));
        }
        if !can_be_created(&file.rel) {
            return Err(invalid(format!("“{name}” has a name that Kryn does not create: it could not put it back.")));
        }
        let meta = std::fs::metadata(&file.abs)?;
        if !meta.is_file() {
            return Err(invalid(format!("“{name}” is not a file.")));
        }
        if meta.len() > MAX_FILE {
            return Err(invalid(format!("“{name}” is too large: Kryn could not put it back (maximum {} KB).", MAX_FILE / 1024)));
        }
        let content = read_current(&file)?.ok_or_else(|| invalid(format!("“{name}” was not found.")))?;
        Ok((file, content))
    }

    /// Both places count: a file moved among those of Git can make it run commands.
    pub fn risk(&self) -> Risk {
        match &self.to {
            None => Risk::Critical,
            Some(to) if risk_of(to) == Risk::Critical => Risk::Critical,
            Some(_) => risk_of(&self.file),
        }
    }

    /// Both paths of a move, as JSON.
    pub fn target(&self) -> Option<String> {
        let to = self.to.as_ref()?;
        Some(json!({ "from": self.file.display(), "to": to.display() }).to_string())
    }

    /// What is deleted. `None` for a move: the content does not change.
    pub fn diff(&self) -> Option<FileDiff> {
        self.to.is_none().then(|| deletion_diff(&self.file.display(), &self.content))
    }

    /// Both versions of each path, to undo it.
    pub fn files(&self) -> Vec<Changed> {
        let content = || Some(self.content.as_slice().into());
        let from = Changed { path: self.file.display(), kind: Kind::Deleted, kept: true, before: content(), after: None };
        let to = self.to.as_ref().map(|t| Changed { path: t.display(), kind: Kind::Created, kept: true, before: None, after: content() });
        [Some(from), to].into_iter().flatten().collect()
    }

    /// An error means that nothing was done.
    pub fn execute(&self) -> Result<String> {
        let name = self.file.display();
        // The user may have taken hours to answer: see `Change::execute`.
        if self.reach.resolve_for_write(&self.input)? != self.file || read_current(&self.file)?.as_ref() != Some(&self.content) {
            return Err(changed(&name));
        }
        let Some(to) = &self.to else {
            std::fs::remove_file(&self.file.abs)?;
            return Ok(format!("{name} deleted."));
        };
        if self.reach.resolve_for_write(&self.input_to)? != *to {
            return Err(changed(&to.display()));
        }
        if let Some(folder) = to.abs.parent() {
            std::fs::create_dir_all(folder)?;
        }
        rename_new(&self.file.abs, &to.abs)?;
        Ok(format!("{name} moved to {}.", to.display()))
    }
}

pub(crate) fn deletion_diff(path: &str, content: &[u8]) -> FileDiff {
    match std::str::from_utf8(content).ok().filter(|t| !t.contains('\0')) {
        Some(text) => file_diff(path, Some(text), ""),
        None => FileDiff { binary: true, ..file_diff(path, Some(""), "") },
    }
}

/// `std::fs::rename` would replace a file created at this path in the meantime.
#[cfg(windows)]
pub(crate) fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (from, to) = (wide(from), wide(to));
    // SAFETY: both are null-terminated and live until the end of the call.
    let done = unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileExW(from.as_ptr(), to.as_ptr(), 0) };
    if done == 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(not(windows))]
pub(crate) fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::hard_link(from, to)?;
    std::fs::remove_file(from)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::tools::{prepare, Action};

    fn relocation(root: &Path, tool: &str, args: Value) -> Result<Relocation> {
        match prepare(tool, &args, root, &Default::default())?.action {
            Action::Relocate(r) => Ok(r),
            other => panic!("{other:?}"),
        }
    }
    fn delete(root: &Path, path: &str) -> Result<Relocation> {
        relocation(root, "delete_file", json!({ "path": path }))
    }
    fn rename(root: &Path, from: &str, to: &str) -> Result<Relocation> {
        relocation(root, "move_file", json!({ "from": from, "to": to }))
    }
    fn message<T: std::fmt::Debug>(r: Result<T>) -> String {
        r.unwrap_err().to_string()
    }

    #[test]
    fn deleting_and_moving() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::write(root.join("a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(root.join("b.png"), b"\x89PNG\0\xff").unwrap();
        let d = delete(root, "a.txt").unwrap();
        assert_eq!(d.diff().map(|d| (d.added, d.removed, d.binary, d.created)), Some((0, 2, false, false)));
        assert!(root.join("a.txt").exists(), "nothing is done before execute");
        assert_eq!(d.execute().unwrap(), "a.txt deleted.");
        assert!(!root.join("a.txt").exists());

        assert_eq!(delete(root, "b.png").unwrap().diff().map(|d| (d.binary, d.lines.len())), Some((true, 0)));
        let m = rename(root, "b.png", "img/new/c.png").unwrap();
        assert!(m.diff().is_none());
        assert_eq!(m.execute().unwrap(), "b.png moved to img/new/c.png.");
        assert!(!root.join("b.png").exists());
        assert_eq!(std::fs::read(root.join("img/new/c.png")).unwrap(), b"\x89PNG\0\xff");
    }

    #[test]
    fn refused() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for (p, c) in [("a.txt", "a"), ("b.txt", "b"), (".env", "K=1")] {
            std::fs::write(root.join(p), c).unwrap();
        }
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join("big.txt"), "x".repeat(MAX_FILE as usize + 1)).unwrap();
        assert!(message(delete(root, "src")).contains("not a file"));
        assert!(message(delete(root, ".")).contains("not a file"));
        assert!(message(delete(root, "no.txt")).contains("not found"));
        assert!(message(delete(root, "../x")).contains("outside"));
        assert!(message(delete(root, "big.txt")).contains("too large"));
        assert!(message(rename(root, "a.txt", "b.txt")).contains("already exists"));
        assert!(message(rename(root, "a.txt", "src")).contains("is a folder"));
        assert!(message(rename(root, "a.txt", "../a.txt")).contains("outside"));
        // Moved, the content of a secret file would no longer be taken for one.
        for r in [delete(root, ".env"), rename(root, ".env", "x.txt"), rename(root, "a.txt", "new.env")] {
            assert!(message(r).contains("may contain secrets"));
        }
        #[cfg(windows)]
        assert!(message(rename(root, "a.txt", "A.TXT")).contains("already the path"));
        assert_eq!(std::fs::read_dir(root).unwrap().count(), 5);
    }

    #[test]
    fn names_that_could_not_be_put_back_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let name = "notes \u{1f469}\u{200d}\u{1f4bb}.md";
        std::fs::write(root.join(name), "x").unwrap();
        for r in [delete(root, name), rename(root, name, "notes.md")] {
            assert!(message(r).contains("could not put it back"));
        }
        assert!(root.join(name).exists());
    }

    #[test]
    fn links_are_not_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::write(root.join("AGENTS.md"), "x").unwrap();
        let link = root.join("CLAUDE.md");
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file("AGENTS.md", &link);
        #[cfg(not(windows))]
        let made = std::os::unix::fs::symlink("AGENTS.md", &link);
        if made.is_err() {
            eprintln!("SKIPPED: this account may not create links");
            return;
        }
        for r in [delete(root, "CLAUDE.md"), rename(root, "CLAUDE.md", "b.md")] {
            assert!(message(r).contains("is a link to “AGENTS.md”"));
        }
        assert!(delete(root, "AGENTS.md").is_ok());
    }

    #[test]
    fn nothing_is_done_if_something_changed_meanwhile() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::write(root.join("a.txt"), "a").unwrap();
        let (d, m) = (delete(root, "a.txt").unwrap(), rename(root, "a.txt", "b.txt").unwrap());
        std::fs::write(root.join("b.txt"), "user").unwrap();
        m.execute().unwrap_err();
        assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(), "user");
        std::fs::write(root.join("a.txt"), "changed").unwrap();
        assert!(message(d.execute()).contains("has changed"));
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "changed");
    }

    #[test]
    fn deletions_and_files_of_git_are_critical() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for d in ["bare/objects", "bare/refs"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        for f in ["bare/HEAD", "bare/config", "a.txt"] {
            std::fs::write(root.join(f), "x").unwrap();
        }
        assert_eq!(delete(root, "a.txt").unwrap().risk(), Risk::Critical);
        assert_eq!(rename(root, "a.txt", "b.txt").unwrap().risk(), Risk::Write);
        assert_eq!(rename(root, "a.txt", "bare/hooks/pre-commit").unwrap().risk(), Risk::Critical);
        assert_eq!(rename(root, "bare/config", "b.txt").unwrap().risk(), Risk::Critical);
    }
}
