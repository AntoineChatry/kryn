//! Files of the project changed by a program that Kryn does not control (a local MCP
//! server): their content is kept before each call, so that the user can put it back.
//!
//! The copy is in memory. Only the files that changed are stored afterwards, see `tool_calls`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::paths::{display_rel, resolve_for_write};
use crate::sensitive::is_sensitive;
use crate::tools::search;

/// Content of larger files is not kept.
pub(super) const MAX_FILE: u64 = 1024 * 1024;
/// Memory used by a copy. Beyond, the changes are seen but cannot be undone.
const MAX_TOTAL: u64 = 200 * 1024 * 1024;
/// Beyond, no copy is made.
const MAX_FILES: usize = 50_000;
const MAX_TIME: Duration = Duration::from_secs(20);
/// Stored for one call. Beyond, nothing is: half of an undo would be worse than none.
const MAX_CHANGED: usize = 500;
const MAX_STORED: usize = 20 * 1024 * 1024;

#[derive(Clone)]
struct File {
    size: u64,
    modified: Option<SystemTime>,
    /// `None`: too large, not readable, or may hold secrets.
    content: Option<Arc<[u8]>>,
}

/// Files of a folder, by path relative to it.
pub struct Copy(BTreeMap<String, File>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Created,
    Changed,
    Deleted,
}

/// A file before and after a call. `None`: it did not exist.
pub struct Changed {
    pub path: String,
    pub kind: Kind,
    /// `false`: it cannot be put back, and `before` and `after` say nothing.
    pub kept: bool,
    pub before: Option<Arc<[u8]>>,
    pub after: Option<Arc<[u8]>>,
}

/// `None`: the folder has too many files, or `stop`. `previous`: an older copy of the same folder, so
/// that only the files whose size or date changed are read again.
///
/// Leaves out what `search_code` does: files ignored by Git, `.git`, installed packages.
pub fn copy(root: &Path, previous: Option<&Copy>, stop: &CancellationToken) -> Option<Copy> {
    let began = Instant::now();
    let mut files = BTreeMap::new();
    let mut total = 0;
    for entry in search::walk(root, root.to_owned()) {
        if files.len() >= MAX_FILES || began.elapsed() > MAX_TIME || stop.is_cancelled() {
            return None;
        }
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(root) else { continue };
        // Not from the folder: NTFS updates it later.
        let Ok(meta) = std::fs::metadata(entry.path()) else { continue };
        let (path, size, modified) = (display_rel(rel), meta.len(), meta.modified().ok());
        let known = previous.and_then(|p| p.0.get(&path)).filter(|f| f.size == size && f.modified == modified && modified.is_some());
        let content = if size > MAX_FILE || total + size > MAX_TOTAL || is_sensitive(rel) {
            None
        } else {
            known.and_then(|f| f.content.clone()).or_else(|| std::fs::read(entry.path()).ok().map(Into::into))
        };
        total += content.as_ref().map_or(0, |c| c.len() as u64);
        files.insert(path, File { size, modified, content });
    }
    Some(Copy(files))
}

/// What changed from one copy of `root` to the next.
///
/// A file that was not in the first copy may have existed: ignored by Git, or moved from
/// elsewhere. So the undo never deletes it for good (`tool_calls::undo_files`).
pub fn changes(root: &Path, before: &Copy, after: &Copy) -> Vec<Changed> {
    let paths: std::collections::BTreeSet<&String> = before.0.keys().chain(after.0.keys()).collect();
    let mut out: Vec<Changed> = paths
        .into_iter()
        .filter_map(|path| {
            let (b, a) = (before.0.get(path), after.0.get(path));
            let kind = match (b, a) {
                (None, _) => Kind::Created,
                (_, None) => Kind::Deleted,
                (Some(b), Some(a)) => {
                    let same = match (&b.content, &a.content) {
                        (Some(x), Some(y)) => x == y,
                        _ => b.size == a.size && b.modified == a.modified,
                    };
                    if same {
                        return None;
                    }
                    Kind::Changed
                }
            };
            let content = |f: Option<&File>| f.and_then(|f| f.content.clone());
            let kept = [b, a].iter().flatten().all(|f| f.content.is_some());
            let (before, after) = if kept { (content(b), content(a)) } else { (None, None) };
            Some(Changed { path: path.clone(), kind, kept, before, after })
        })
        .collect();
    // The files these rules no longer hide look new.
    let rules = |p: &str| matches!(p.rsplit('/').next(), Some(".gitignore" | ".ignore"));
    let unhidden = out.iter().any(|c| rules(&c.path));
    // Only the case of the name changed: for Windows, both are the same file.
    let mut names = std::collections::HashMap::new();
    for c in &out {
        *names.entry(c.path.to_lowercase()).or_insert(0) += 1;
    }
    for c in &mut out {
        let writable = || resolve_for_write(root, &c.path).is_ok_and(|f| f.display() == c.path);
        if (unhidden && c.kind == Kind::Created) || names[&c.path.to_lowercase()] > 1 || !writable() {
            (c.kept, c.before, c.after) = (false, None, None);
        }
    }
    let stored: usize = out.iter().flat_map(|c| [&c.before, &c.after]).flatten().map(|c| c.len()).sum();
    if out.len() > MAX_CHANGED || stored > MAX_STORED {
        out.truncate(MAX_CHANGED);
        for c in &mut out {
            (c.kept, c.before, c.after) = (false, None, None);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_changed_in_a_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let put = |name: &str, text: &[u8]| {
            std::fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
            std::fs::write(root.join(name), text).unwrap();
        };
        put("a.txt", b"one");
        put("bin", &[0, 159, 1]);
        put("gone/b.txt", b"b");
        put("same.txt", b"same");
        put(".env", b"KEY=1");
        put(".gitignore", b"out/\n");
        put("out/x", b"x");
        put("big", &vec![1; MAX_FILE as usize + 1]);
        let go = CancellationToken::new();
        let copy = |previous: Option<&Copy>| copy(root, previous, &go);
        let changes = |a: &Copy, b: &Copy| changes(root, a, b);
        let first = copy(None).unwrap();
        assert!(changes(&first, &copy(Some(&first)).unwrap()).is_empty());

        put("a.txt", b"two!");
        put("bin", &[7]);
        std::fs::remove_dir_all(root.join("gone")).unwrap();
        put("new/c.txt", b"c");
        // Written again as it was.
        put("same.txt", b"same");
        put(".env", b"KEY=12");
        put("out/x", b"xyz");
        put("big", &vec![1; MAX_FILE as usize + 2]);
        let next = copy(Some(&first)).unwrap();
        let found = changes(&first, &next);
        let brief: Vec<_> = found.iter().map(|c| (c.path.as_str(), c.kind, c.kept)).collect();
        assert_eq!(
            brief,
            [
                (".env", Kind::Changed, false),
                ("a.txt", Kind::Changed, true),
                ("big", Kind::Changed, false),
                ("bin", Kind::Changed, true),
                ("gone/b.txt", Kind::Deleted, true),
                ("new/c.txt", Kind::Created, true),
            ]
        );
        assert_eq!((found[1].before.as_deref(), found[1].after.as_deref()), (Some(&b"one"[..]), Some(&b"two!"[..])));
        assert!(found[0].before.is_none() && found[4].after.is_none() && found[5].before.is_none());

        // `out/x` was there, hidden: it is not new. The case of a name is not a change to undo.
        put(".gitignore", b"");
        std::fs::rename(root.join("a.txt"), root.join("A.txt")).unwrap();
        let shown = copy(Some(&next)).unwrap();
        let brief: Vec<_> = changes(&next, &shown).into_iter().map(|c| (c.path, c.kept)).collect();
        let expected = [(".gitignore", true), ("A.txt", false), ("a.txt", false), ("out/x", false)];
        assert_eq!(brief, expected.map(|(p, k)| (p.to_owned(), k)));
        let next = shown;

        // Too many to be put back: they are only told.
        for i in 0..=MAX_CHANGED {
            put(&format!("many/{i}"), b"x");
        }
        let many = changes(&next, &copy(Some(&next)).unwrap());
        assert!(many.len() == MAX_CHANGED && many.iter().all(|c| !c.kept));
        go.cancel();
        assert!(copy(None).is_none());
    }
}
