//! Files of the project changed by a program that Kryn does not control (a local MCP
//! server): their content is kept before each call, so that the user can put it back.
//!
//! The copy is in memory. Only the files that changed are stored afterwards, see `tool_calls`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::paths::{display_rel, resolve_for_write};
use crate::sensitive::is_sensitive;
use crate::tools::search;

/// Content of larger files is not kept.
pub(super) const MAX_FILE: u64 = 1024 * 1024;
/// Memory used by the copies of all the sessions. Beyond, the changes are seen but cannot be undone.
const MAX_TOTAL: u64 = 200 * 1024 * 1024;
/// Used by them now.
static HELD: AtomicU64 = AtomicU64::new(0);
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
    /// `None`: too large, no room left, not readable, or may hold secrets.
    content: Option<Content>,
}

/// Shared by the copies that follow each other: counted once.
#[derive(Clone)]
struct Content {
    bytes: Arc<[u8]>,
    _room: Arc<Room>,
}

/// Memory taken in `held`, given back with the last copy that has the content.
struct Room {
    held: &'static AtomicU64,
    size: u64,
}

impl Room {
    fn take(held: &'static AtomicU64, size: u64, max: u64) -> Option<Self> {
        let more = |used: u64| used.checked_add(size).filter(|total| *total <= max);
        held.fetch_update(Ordering::Relaxed, Ordering::Relaxed, more).ok().map(|_| Self { held, size })
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        self.held.fetch_sub(self.size, Ordering::Relaxed);
    }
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

/// The last copy of each folder, as long as a session has it: another session or agent of the folder starts from it.
static LAST: Mutex<BTreeMap<PathBuf, Weak<Copy>>> = Mutex::new(BTreeMap::new());

pub fn last(root: &Path) -> Option<Arc<Copy>> {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).get(root)?.upgrade()
}

pub fn share(root: &Path, copy: Copy) -> Arc<Copy> {
    let copy = Arc::new(copy);
    let mut all = LAST.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|_, c| c.strong_count() > 0);
    all.insert(root.to_owned(), Arc::downgrade(&copy));
    copy
}

/// `None`: the folder has too many files, or `stop`. `previous`: an older copy of the same folder, so
/// that only the files whose size or date changed are read again.
///
/// Leaves out what `search_code` does: files ignored by Git, `.git`, installed packages.
pub fn copy(root: &Path, previous: Option<&Copy>, stop: &CancellationToken) -> Option<Copy> {
    copy_within(root, previous, false, &HELD, stop)
}

/// After a call: what it changed has some room of its own, or a project that takes all of it could never be undone.
pub fn copy_after(root: &Path, before: &Copy) -> Option<Copy> {
    copy_within(root, Some(before), true, &HELD, &CancellationToken::new())
}

fn copy_within(root: &Path, previous: Option<&Copy>, after: bool, held: &'static AtomicU64, stop: &CancellationToken) -> Option<Copy> {
    let began = Instant::now();
    let mut files = BTreeMap::new();
    let max = if after { MAX_TOTAL + MAX_STORED as u64 } else { MAX_TOTAL };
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
        let old = previous.and_then(|p| p.0.get(&path));
        let known = old.filter(|f| f.size == size && f.modified == modified && modified.is_some()).and_then(|f| f.content.clone());
        // Without what it held before, it could not be put back.
        let useless = after && old.is_some_and(|f| f.content.is_none());
        let content = if size > MAX_FILE || useless || is_sensitive(rel) {
            None
        } else {
            known.or_else(|| {
                let room = Arc::new(Room::take(held, size, max)?);
                Some(Content { bytes: std::fs::read(entry.path()).ok()?.into(), _room: room })
            })
        };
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
                        (Some(x), Some(y)) => x.bytes == y.bytes,
                        _ => b.size == a.size && b.modified == a.modified,
                    };
                    if same {
                        return None;
                    }
                    Kind::Changed
                }
            };
            let content = |f: Option<&File>| f.and_then(|f| f.content.as_ref()).map(|c| c.bytes.clone());
            let kept = [b, a].iter().flatten().all(|f| f.content.is_some());
            let (before, after) = if kept { (content(b), content(a)) } else { (None, None) };
            Some(Changed { path: path.clone(), kind, kept, before, after })
        })
        .collect();
    // The files these rules no longer hide look new.
    let rules = |p: &str| matches!(p.rsplit('/').next(), Some(".gitignore" | ".ignore"));
    let unhidden = out.iter().any(|c| rules(&c.path));
    // Only the case of the name changed: for Windows, both are the same file.
    let mut names = HashMap::new();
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

    #[test]
    fn the_copies_of_all_the_sessions_share_the_memory() {
        // Room for 10 bytes.
        static HELD: AtomicU64 = AtomicU64::new(MAX_TOTAL - 10);
        let used = || HELD.load(Ordering::Relaxed) - (MAX_TOTAL - 10);
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let put = |dir: &tempfile::TempDir, name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        let copy = |dir: &tempfile::TempDir, previous: Option<&Copy>, after| {
            copy_within(dir.path(), previous, after, &HELD, &CancellationToken::new()).unwrap()
        };
        let kept = |dir: &tempfile::TempDir, a: &Copy, b: &Copy| changes(dir.path(), a, b).iter().map(|c| c.kept).collect::<Vec<_>>();
        put(&one, "a", "12345678");
        put(&two, "b", "1234");

        let first = copy(&one, None, false);
        let other = copy(&two, None, false);
        assert_eq!(used(), 8);
        // What a call changes has its own room, but not a file that was not kept before it.
        put(&one, "a", "123456789");
        put(&two, "b", "12345");
        let (first_after, other_after) = (copy(&one, Some(&first), true), copy(&two, Some(&other), true));
        assert_eq!((kept(&one, &first, &first_after), kept(&two, &other, &other_after)), (vec![true], vec![false]));
        assert_eq!(used(), 17);
        drop(first);
        assert_eq!(used(), 9);
        // A content in two copies counts once, and what is freed serves the others.
        let again = copy(&one, Some(&first_after), false);
        assert_eq!(used(), 9);
        drop((first_after, again));
        let other = copy(&two, Some(&other_after), false);
        put(&two, "b", "1");
        assert_eq!(kept(&two, &other, &copy(&two, Some(&other), true)), [true]);
        drop((other, other_after));
        assert_eq!(used(), 0);

        // Another session of the folder starts from the copy of the first one, as long as it is there.
        let mine = share(one.path(), copy(&one, None, false));
        let theirs = copy(&one, last(one.path()).as_deref(), false);
        assert_eq!((used(), last(two.path()).is_none()), (9, true));
        drop((mine, theirs));
        assert!(last(one.path()).is_none() && used() == 0);
    }
}
