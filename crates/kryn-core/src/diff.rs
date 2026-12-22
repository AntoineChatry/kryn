//! Differences between two versions of a file, as shown to the user.

use std::time::Duration;

use serde::Serialize;
use similar::{ChangeTag, TextDiff};

/// Unchanged lines shown around a change.
const CONTEXT: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LineKind {
    Add,
    Del,
    Context,
    /// Unchanged lines not shown here.
    Gap,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: LineKind,
    /// Line numbers, from 1.
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub text: String,
    /// "lf", "crlf", "cr", or "none" for a last line without newline.
    pub ending: &'static str,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub path: String,
    /// The file does not exist before.
    pub created: bool,
    /// Not a text: `lines` is empty.
    pub binary: bool,
    pub added: usize,
    pub removed: usize,
    /// Line endings deserve attention: not the same everywhere, or unusual.
    pub endings_matter: bool,
    /// Never cut: the user must be able to see everything they accept.
    pub lines: Vec<DiffLine>,
}

fn split_ending(line: &str) -> (&str, &'static str) {
    for (end, name) in [("\r\n", "crlf"), ("\n", "lf"), ("\r", "cr")] {
        if let Some(text) = line.strip_suffix(end) {
            return (text, name);
        }
    }
    (line, "none")
}

/// Compares the exact texts: a line whose ending alone changes is shown as changed.
pub fn file_diff(path: &str, before: Option<&str>, after: &str) -> FileDiff {
    let old = before.unwrap_or_default();
    // Past the timeout the result is less compact, but still exact.
    let diff = TextDiff::configure().timeout(Duration::from_secs(2)).diff_lines(old, after);
    let both = [old, after].concat();
    let crlf = both.matches("\r\n").count();
    let mixed = crlf > 0 && both.matches('\n').count() > crlf;
    let lone_cr = both.matches('\r').count() > crlf;
    let mut out = FileDiff {
        path: path.to_owned(),
        created: before.is_none(),
        binary: false,
        added: 0,
        removed: 0,
        endings_matter: mixed || lone_cr || (before.is_none() && crlf > 0),
        lines: vec![],
    };
    let mut next = 0;
    for group in diff.grouped_ops(CONTEXT) {
        for change in group.iter().flat_map(|op| diff.iter_changes(op)) {
            let kind = match change.tag() {
                ChangeTag::Insert => LineKind::Add,
                ChangeTag::Delete => LineKind::Del,
                ChangeTag::Equal => LineKind::Context,
            };
            if let Some(i) = change.old_index() {
                if i > next {
                    out.lines.push(DiffLine {
                        kind: LineKind::Gap,
                        old: None,
                        new: None,
                        text: (i - next).to_string(),
                        ending: "lf",
                    });
                }
                next = i + 1;
            }
            out.added += usize::from(kind == LineKind::Add);
            out.removed += usize::from(kind == LineKind::Del);
            let (text, ending) = split_ending(change.value());
            out.lines.push(DiffLine {
                kind,
                old: change.old_index().map(|i| i + 1),
                new: change.new_index().map(|i| i + 1),
                text: text.to_owned(),
                ending,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(d: &FileDiff) -> String {
        let line = |l: &DiffLine| match l.kind {
            LineKind::Add => format!("+{}", l.text),
            LineKind::Del => format!("-{}", l.text),
            LineKind::Context => format!(" {}", l.text),
            LineKind::Gap => format!("@{}", l.text),
        };
        d.lines.iter().map(line).collect::<Vec<_>>().join("|")
    }

    #[test]
    fn changes_with_context() {
        let before: String = (1..=20).map(|i| format!("l{i}\r\n")).collect();
        let after = before.replace("l10\r\n", "X\r\nY\r\n").replace("l20\r\n", "");
        let d = file_diff("a.txt", Some(&before), &after);
        assert_eq!(show(&d), "@6| l7| l8| l9|-l10|+X|+Y| l11| l12| l13|@3| l17| l18| l19|-l20");
        assert_eq!((d.added, d.removed, d.created), (2, 2, false));
        let x = d.lines.iter().find(|l| l.text == "l11").unwrap();
        assert_eq!((x.old, x.new), (Some(11), Some(12)));
    }

    #[test]
    fn new_files_and_final_newline() {
        let d = file_diff("a.txt", None, "é\nb");
        assert_eq!((show(&d).as_str(), d.created, d.lines[1].ending), ("+é|+b", true, "none"));
        let d = file_diff("a.txt", Some("a"), "a\n");
        assert_eq!((show(&d).as_str(), d.lines[0].ending, d.lines[1].ending), ("-a|+a", "none", "lf"));
        assert!(file_diff("a.txt", None, "").lines.is_empty());
    }

    /// Nothing that changes in the file may be missing from the diff.
    #[test]
    fn endings_and_byte_order_mark_are_shown() {
        let d = file_diff("a", Some("a\r\nb\nc\n"), "a\nb\nc\n");
        assert_eq!((show(&d).as_str(), d.endings_matter), ("-a|+a| b| c", true));
        assert_eq!((d.lines[0].ending, d.lines[1].ending), ("crlf", "lf"));
        assert_eq!(show(&file_diff("a", Some("\u{feff}a\n"), "a\n")), "-\u{feff}a|+a");
        assert!(file_diff("a.sh", None, "x\r\n").endings_matter);
        assert!(!file_diff("a", Some("a\r\n"), "b\r\n").endings_matter);
        assert!(!file_diff("a", Some("a\n"), "b\n").endings_matter);
    }
}
