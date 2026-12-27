//! Path validation for tools (docs/DESIGN.md §4.7).
//!
//! A path given by a model must designate something inside the project folder. Names
//! that Windows interprets in a special way are refused before touching the disk; the
//! path is then resolved by the OS (`..`, symlinks, junctions, short names) and the
//! *result* must be under the root.
//!
//! This is a control point, not isolation: another process could still swap a folder
//! for a junction between the check and the use.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf, Prefix};

use crate::error::{CoreError, Result};

/// A path inside the project, or a folder added to it. It exists, unless it comes from `resolve_for_write`.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectPath {
    /// Canonical path (verbatim form on Windows), to access the disk.
    pub abs: PathBuf,
    /// Path from the project root, empty for the root itself. In an added folder: the whole path.
    pub rel: PathBuf,
}

impl ProjectPath {
    /// Relative path with `/` separators ("." for the root), or the whole path in an added folder.
    pub fn display(&self) -> String {
        display_rel(&self.rel)
    }
}

pub fn display_rel(rel: &Path) -> String {
    if rel.as_os_str().is_empty() {
        return ".".into();
    }
    if rel.is_absolute() {
        return rel.display().to_string();
    }
    rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

const OUTSIDE: &str = "it is outside the project folder";

fn refuse(input: &str, why: &str) -> CoreError {
    CoreError::InvalidInput(format!("Path refused “{input}”: {why}."))
}

/// CON, NUL, COM1… are devices whatever the folder or the extension ("nul.txt").
fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str()) {
        return true;
    }
    let mut chars = stem.chars();
    let prefix: String = chars.by_ref().take(3).collect();
    // Windows also reserves the superscript digits ¹ ² ³.
    (prefix == "COM" || prefix == "LPT")
        && matches!((chars.next(), chars.next()), (Some(c), None) if c.is_ascii_digit() || "¹²³".contains(c))
}

fn check_name(input: &str, name: &str) -> Result<()> {
    if name.contains(':') {
        return Err(refuse(input, "data streams (“file:stream”) are not allowed"));
    }
    if name.chars().any(|c| c.is_control() || r#"<>"|?*"#.contains(c)) {
        return Err(refuse(input, "forbidden character in a file name"));
    }
    if name.ends_with(['.', ' ']) {
        // Windows drops them silently: the name would designate another file.
        return Err(refuse(input, "a name cannot end with a dot or a space"));
    }
    if is_device_name(name) {
        return Err(refuse(input, "name reserved by Windows"));
    }
    Ok(())
}

/// Whether the project is on this share.
fn on_share(root: &Path, server: &OsStr, share: &OsStr) -> bool {
    // Not `to_lowercase`: other letters become a “k” (the Kelvin sign), and would name another server.
    let same = |a: &OsStr, b: &OsStr| a.eq_ignore_ascii_case(b);
    let root = crate::projects::strip_verbatim(root.to_path_buf());
    matches!(root.components().next(), Some(Component::Prefix(p))
        if matches!(p.kind(), Prefix::UNC(s, h) if same(s, server) && same(h, share)))
}

/// Checks that need no access to the target. Returns the canonical root and the path to
/// resolve, in the usual form.
fn check_input(root: &Path, input: &str) -> Result<(PathBuf, PathBuf)> {
    let path = Path::new(input);
    let mut absolute = false;
    for c in path.components() {
        match c {
            Component::Prefix(p) => match p.kind() {
                Prefix::Disk(_) if path.is_absolute() => absolute = true,
                Prefix::Disk(_) => return Err(refuse(input, "path relative to a drive")),
                // Another server is not even contacted: Windows would introduce itself to it.
                Prefix::UNC(server, share) if on_share(root, server, share) => absolute = true,
                _ => return Err(refuse(input, "network paths and “\\\\?\\” are not allowed")),
            },
            Component::RootDir if !absolute && cfg!(windows) => {
                return Err(refuse(input, "use a path relative to the project root"));
            }
            Component::RootDir | Component::CurDir | Component::ParentDir => {}
            Component::Normal(n) => check_name(input, n.to_str().ok_or_else(|| refuse(input, "unreadable name"))?)?,
        }
    }

    let given_root = root;
    let root = std::fs::canonicalize(root)
        .map_err(|e| CoreError::InvalidInput(format!("Project folder not accessible: {} ({e})", root.display())))?;
    let joined = root_join(&root, path);
    // First without reading the disk, so that the answer does not tell whether a file
    // exists outside the project. Links are checked below, once resolved.
    let usual_root = root_join(&root, Path::new(""));
    let inside = |p: PathBuf| [usual_root.as_path(), given_root].iter().any(|r| starts_with_ignore_case(&p, r));
    if !std::path::absolute(&joined).is_ok_and(inside) {
        return Err(refuse(input, OUTSIDE));
    }
    Ok((root, joined))
}

/// Resolves a path given by a model, relative to `root` or absolute. The target must
/// exist and be inside `root` once resolved.
pub fn resolve_existing(root: &Path, input: &str) -> Result<ProjectPath> {
    let (root, joined) = check_input(root, input)?;
    let abs = std::fs::canonicalize(joined).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => refuse(input, "not found"),
        _ => refuse(input, &format!("not accessible ({e})")),
    })?;
    let rel = abs
        .strip_prefix(&root)
        .map_err(|_| refuse(input, OUTSIDE))?
        .to_path_buf();
    Ok(ProjectPath { abs, rel })
}

/// Characters that are not seen or change the order of the others: a name could be read
/// as another one.
pub(crate) fn is_invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// Whether `resolve_for_write` would accept this path if nothing was there any more: some
/// existing files have names that Kryn does not create.
pub(crate) fn can_be_created(rel: &Path) -> bool {
    rel.components().filter(|c| matches!(c, Component::Normal(_))).all(|c| {
        c.as_os_str().to_str().is_some_and(|n| check_name(n, n).is_ok() && !n.chars().any(is_invisible))
    })
}

/// Whether the path as given is itself a link, and not a file or folder reached through one.
pub(crate) fn is_link(root: &Path, input: &str) -> bool {
    std::fs::symlink_metadata(root_join(root, Path::new(input))).is_ok_and(|m| m.is_symlink())
}

/// Same as `resolve_existing`, for a target that may not exist yet, nor its folders. The
/// closest existing parent is resolved by the OS and must be a folder of the project.
pub fn resolve_for_write(root: &Path, input: &str) -> Result<ProjectPath> {
    let (root, joined) = check_input(root, input)?;
    let mut existing = std::path::absolute(joined).map_err(|e| refuse(input, &format!("not accessible ({e})")))?;
    let mut missing = Vec::new();
    // `symlink_metadata` also sees the links whose target does not exist: writing through
    // them would create a file wherever they lead.
    while let Err(e) = std::fs::symlink_metadata(&existing) {
        if !matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) {
            return Err(refuse(input, &format!("not accessible ({e})")));
        }
        let name = existing.file_name().ok_or_else(|| refuse(input, "not found"))?.to_owned();
        if name.to_string_lossy().chars().any(is_invisible) {
            return Err(refuse(input, "invisible character in a file name"));
        }
        missing.push(name);
        existing.pop();
    }
    let mut abs = std::fs::canonicalize(&existing).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => refuse(input, "a link leads to a place that does not exist"),
        _ => refuse(input, &format!("not accessible ({e})")),
    })?;
    let mut rel = abs.strip_prefix(&root).map_err(|_| refuse(input, OUTSIDE))?.to_path_buf();
    if !missing.is_empty() && !abs.is_dir() {
        return Err(refuse(input, &format!("“{}” is not a folder", display_rel(&rel))));
    }
    for name in missing.iter().rev() {
        abs.push(name);
        rel.push(name);
    }
    Ok(ProjectPath { abs, rel })
}

/// A folder outside the project that the user added to it (see `folders.rs`).
#[derive(Debug, Clone, PartialEq)]
pub struct OutsideFolder {
    /// As `projects::normalize_dir` gives it.
    pub path: PathBuf,
    pub can_write: bool,
}

/// Where the tools can go: the project, and the folders added to it, by their whole path.
#[derive(Debug, Clone)]
pub struct Reach {
    pub root: PathBuf,
    pub folders: Vec<OutsideFolder>,
}

impl<P: AsRef<Path> + ?Sized> From<&P> for Reach {
    fn from(root: &P) -> Self {
        Self { root: root.as_ref().to_owned(), folders: vec![] }
    }
}

impl Reach {
    /// The added folder that this path names, without reading the disk, and the path written as
    /// this folder is: Windows keeps the case given for a server. `None`: for the project.
    fn folder(&self, input: &str) -> Option<(&OutsideFolder, String)> {
        let given = Path::new(input);
        if !given.is_absolute() {
            return None;
        }
        let path = std::path::absolute(given).ok()?;
        if starts_with_ignore_case(&path, &self.root) {
            return None;
        }
        let found = self.folders.iter().filter(|f| starts_with_ignore_case(&path, &f.path)).max_by_key(|f| f.path.components().count())?;
        if !starts_with_ignore_case(given, &found.path) {
            return Some((found, input.to_owned()));
        }
        let rest: PathBuf = given.components().skip(found.path.components().count()).collect();
        Some((found, found.path.join(rest).to_string_lossy().into_owned()))
    }

    /// What `resolve` found in this folder, named by its whole path.
    fn named(&self, folder: &OutsideFolder, found: ProjectPath) -> ProjectPath {
        // The folder may hold the project: its files keep their usual name, and their rules.
        if let Ok(rel) = std::fs::canonicalize(&self.root).map_err(|_| ()).and_then(|r| found.abs.strip_prefix(r).map(Path::to_path_buf).map_err(|_| ())) {
            return ProjectPath { abs: found.abs, rel };
        }
        let rel = if found.rel.as_os_str().is_empty() { folder.path.clone() } else { folder.path.join(found.rel) };
        ProjectPath { abs: found.abs, rel }
    }

    /// As the function of the same name.
    pub fn resolve_existing(&self, input: &str) -> Result<ProjectPath> {
        match self.folder(input) {
            Some((f, input)) => Ok(self.named(f, resolve_existing(&f.path, &input)?)),
            None => resolve_existing(&self.root, input),
        }
    }

    /// As the function of the same name. Refused in a folder that is only read.
    pub fn resolve_for_write(&self, input: &str) -> Result<ProjectPath> {
        let Some((f, input)) = self.folder(input) else { return resolve_for_write(&self.root, input) };
        let file = self.named(f, resolve_for_write(&f.path, &input)?);
        self.check_write(&file)?;
        Ok(file)
    }

    /// The closest folder decides, once the links are followed.
    pub fn check_write(&self, file: &ProjectPath) -> Result<()> {
        if !file.rel.is_absolute() {
            return Ok(());
        }
        // The folders were stored as Windows resolves them: no need to read them again, one may be
        // on a share that does not answer.
        let real = crate::projects::strip_verbatim(file.abs.clone());
        let closest = self.folders.iter().filter(|f| starts_with_ignore_case(&real, &f.path)).max_by_key(|f| f.path.components().count());
        if closest.is_some_and(|f| f.can_write) {
            return Ok(());
        }
        Err(refuse(&file.display(), "the user only allows reading in this folder"))
    }
}

pub(crate) fn starts_with_ignore_case(path: &Path, root: &Path) -> bool {
    let mut p = path.components();
    root.components().all(|r| {
        p.next().is_some_and(|c| {
            c.as_os_str().to_string_lossy().to_lowercase() == r.as_os_str().to_string_lossy().to_lowercase()
        })
    })
}

/// The canonical root is a verbatim path, in which Windows takes `..` and `/`
/// literally: join on the usual form.
fn root_join(root: &Path, path: &Path) -> PathBuf {
    crate::projects::strip_verbatim(root.to_path_buf()).join(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("proj");
        std::fs::create_dir_all(root.join("src/sub")).unwrap();
        std::fs::write(root.join("src/a.rs"), "a").unwrap();
        std::fs::create_dir(tmp.path().join("proj-secret")).unwrap();
        std::fs::write(tmp.path().join("proj-secret/key.txt"), "k").unwrap();
        (tmp, root)
    }

    fn rel(root: &Path, p: &str) -> String {
        resolve_existing(root, p).unwrap_or_else(|e| panic!("{p}: {e}")).display()
    }

    fn refused(root: &Path, p: &str, why: &str) {
        let e = resolve_existing(root, p).expect_err(p).to_string();
        assert!(e.contains(why), "{p}: {e}");
    }

    #[test]
    fn paths_inside_the_project() {
        let (_t, root) = project();
        for p in [".", "", "./", "src/.."] {
            assert_eq!(rel(&root, p), ".", "{p:?}");
        }
        assert_eq!(rel(&root, "src/a.rs"), "src/a.rs");
        assert_eq!(rel(&root, "src/sub/../a.rs"), "src/a.rs");
        let abs = root.join("src").join("a.rs");
        assert_eq!(rel(&root, abs.to_str().unwrap()), "src/a.rs");
    }

    #[test]
    fn paths_outside_the_project_are_refused() {
        let (t, root) = project();
        refused(&root, "..", "outside");
        refused(&root, "src/../../proj-secret/key.txt", "outside");
        // Same textual prefix as the root, different folder.
        refused(&root, t.path().join("proj-secret").to_str().unwrap(), "outside");
        refused(&root, "src/missing.rs", "not found");
        // Same answer whether the outside file exists or not.
        refused(&root, "../proj-secret/nothing", "outside");
        refused(&root, "src/../../nothing", "outside");
    }

    #[cfg(windows)]
    #[test]
    fn windows_special_paths_are_refused() {
        let (_t, root) = project();
        assert_eq!(rel(&root, r"SRC\A.RS"), "src/a.rs", "real case is restored");
        refused(&root, r"\\server\share\x", "network");
        refused(&root, r"//server/share/x", "network");
        refused(&root, r"\\?\C:\Windows", "network");
        refused(&root, r"\\.\PhysicalDrive0", "network");
        refused(&root, r"\Windows", "relative to the project root");
        refused(&root, "/etc", "relative to the project root");
        refused(&root, "C:src", "relative to a drive");
        refused(&root, r"C:\Windows", "outside");
        refused(&root, r"C:\does-not-exist", "outside");
        let upper = root.canonicalize().unwrap().to_str().unwrap().trim_start_matches(r"\\?\").to_uppercase();
        assert_eq!(rel(&root, &format!(r"{upper}\SRC")), "src");
        refused(&root, "src/a.rs:secret", "data streams");
        refused(&root, "src/a.rs::$DATA", "data streams");
        refused(&root, "src/a.rs.", "dot or a space");
        refused(&root, "src/a.rs ", "dot or a space");
        refused(&root, "src/*.rs", "forbidden character");
        for d in ["CON", "src/nul.txt", "com1", "LPT9.log", "COM¹", "aux .txt"] {
            refused(&root, d, "reserved");
        }
        for ok in ["console", "com10", "nullable", "com"] {
            assert!(!is_device_name(ok), "{ok}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn whole_paths_of_a_project_on_a_share() {
        let on = |server: &str| on_share(Path::new(r"\\?\UNC\KNAS\Files\proj"), OsStr::new(server), OsStr::new("files"));
        assert!(on("KNAS") && on("knas"));
        assert!(!on("\u{212a}nas") && !on("knas.") && !on("knas@SSL"));

        let (_t, local) = project();
        // The share that Windows makes of each drive, for administrators only.
        let usual = crate::projects::strip_verbatim(local.canonicalize().unwrap()).display().to_string();
        let share = format!(r"\\localhost\{}$", &usual[..1]);
        let root = PathBuf::from(format!("{share}{}", &usual[2..]));
        if !root.is_dir() {
            return eprintln!("no access to {share}: not tried");
        }
        let whole = root.display().to_string();
        for p in [format!(r"{whole}\src\a.rs"), format!(r"{whole}\src\sub\..\a.rs"), format!(r"{whole}\src\a.rs").replace('\\', "/"), format!(r"{whole}\src\a.rs").to_uppercase()] {
            assert_eq!(rel(&root, &p), "src/a.rs");
            assert_eq!(rel(&root.canonicalize().unwrap(), &p), "src/a.rs");
            assert_eq!(resolve_for_write(&root, &p).unwrap().display(), "src/a.rs");
        }
        assert_eq!(resolve_for_write(&root, &format!(r"{whole}\new.txt")).unwrap().display(), "new.txt");
        refused(&root, &format!("{whole}-secret\\key.txt"), "outside");
        refused(&root, &format!(r"{whole}\..\proj-secret\key.txt"), "outside");
        refused(&root, &share, "outside");
        refused(&root, &format!(r"{share}\nothing"), "outside");
        refused(&root, &format!(r"{whole}\nul.txt"), "reserved");
        refused(&root, &format!(r"{whole}\src\a.rs:x"), "data streams");
        refused(&root, r"\\localhost\other\x", "network");
        refused(&root, &whole.replace("localhost", "server"), "network");
        refused(&root, &format!(r"\\?\UNC\{}\src", &whole[2..]), "network");
        refused(&local, &format!(r"{whole}\src\a.rs"), "network");
    }

    #[test]
    fn paths_to_write() {
        let (t, root) = project();
        let ok = |p: &str| resolve_for_write(&root, p).unwrap_or_else(|e| panic!("{p}: {e}"));
        assert_eq!(ok("src/a.rs"), resolve_existing(&root, "src/a.rs").unwrap());
        let new = ok("src/new/deep/b.rs");
        assert_eq!(new.display(), "src/new/deep/b.rs");
        assert!(new.abs.starts_with(root.canonicalize().unwrap()) && !new.abs.exists());
        assert_eq!(ok("nothing/../src/c.rs").display(), "src/c.rs");

        let refused = |p: &str, why: &str| {
            let e = resolve_for_write(&root, p).expect_err(p).to_string();
            assert!(e.contains(why), "{p}: {e}");
        };
        refused("../new.txt", "outside");
        refused(t.path().join("proj-secret/new.txt").to_str().unwrap(), "outside");
        refused("src/a.rs/b.rs", "is not a folder");
        refused("src/x.txt:flux", "data streams");
        refused("new/nul.txt", "reserved");
        refused("new./x", "dot or a space");
        refused("run\u{202e}txt.bat", "invisible");
    }

    #[cfg(windows)]
    fn mk(link: &Path, target: &Path) {
        let out =
            std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(link).arg(target).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }

    #[cfg(windows)]
    #[test]
    fn writing_through_junctions() {
        let (t, root) = project();
        let refused = |p: &str, why: &str| {
            let e = resolve_for_write(&root, p).expect_err(p).to_string();
            assert!(e.contains(why), "{p}: {e}");
        };
        mk(&root.join("out"), &t.path().join("proj-secret"));
        refused("out/new.txt", "outside");
        refused("out/new/deep.txt", "outside");
        // The target of the link is gone.
        let gone = t.path().join("gone");
        std::fs::create_dir(&gone).unwrap();
        mk(&root.join("dangling"), &gone);
        std::fs::remove_dir(&gone).unwrap();
        refused("dangling", "a link leads");
        refused("dangling/new.txt", "a link leads");
        mk(&root.join("in"), &root.join("src"));
        assert_eq!(resolve_for_write(&root, "in/new.rs").unwrap().display(), "src/new.rs");
    }

    #[cfg(windows)]
    #[test]
    fn junctions_leaving_the_project_are_refused() {
        let (t, root) = project();
        mk(&root.join("out"), &t.path().join("proj-secret"));
        refused(&root, "out", "outside");
        refused(&root, "out/key.txt", "outside");
        // A junction that stays inside is followed; the real path is reported.
        mk(&root.join("in"), &root.join("src"));
        assert_eq!(rel(&root, "in/a.rs"), "src/a.rs");
    }
}
