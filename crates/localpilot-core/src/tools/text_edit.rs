// SPDX-License-Identifier: Apache-2.0
//
// `split_lines` and `find_lines` are derived from OpenAI Codex
// (https://github.com/openai/codex, codex-rs/apply-patch/src/text_file.rs and
// seek_sequence.rs), Copyright 2025 OpenAI, under the Apache License 2.0.
// Changes: several matches are returned instead of the first one, only trailing spaces
// are ignored, the search time does not depend on repeated lines, no final newline is
// added. See THIRD_PARTY_NOTICES.md.

//! Replacing an excerpt of a text, as given by a model. No access to the disk.
//!
//! The excerpt must designate one place only. It is never adjusted beyond the spaces at
//! the end of lines, which models cannot see: a wrong indentation is an error, because
//! guessing it could change the meaning of the code.

#[derive(Debug, PartialEq)]
pub struct Edited {
    pub text: String,
    /// The excerpt was found by ignoring spaces at the end of lines.
    pub approximate: bool,
}

#[derive(Debug, PartialEq)]
pub enum EditError {
    Empty,
    NotFound,
    /// Found once at this line (from 1), with another indentation.
    Indentation(usize),
    Multiple(usize),
}

struct Line<'a> {
    text: &'a str,
    /// "\n", "\r\n", or "" for a last line without newline.
    ending: &'a str,
}

fn split_lines(contents: &str) -> Vec<Line<'_>> {
    contents
        .split_inclusive('\n')
        .map(|l| {
            let text = l.strip_suffix('\n').map(|t| t.strip_suffix('\r').unwrap_or(t)).unwrap_or(l);
            Line { text, ending: &l[text.len()..] }
        })
        .collect()
}

/// Matches looked for at most: beyond one, the excerpt is refused anyway.
pub const MAX_MATCHES: usize = 10;

/// Indexes where `pattern` is found, overlapping matches included. Lines are compared
/// through `key`.
fn find_lines(lines: &[Line<'_>], pattern: &[&str], key: fn(&str) -> &str) -> Vec<usize> {
    let joined = |l: &mut dyn Iterator<Item = &str>| l.fold("\n".to_owned(), |s, l| s + key(l) + "\n");
    let text = joined(&mut lines.iter().map(|l| l.text));
    let needle = joined(&mut pattern.iter().copied());
    positions(&text, &needle).into_iter().map(|i| text[..i].matches('\n').count()).collect()
}

/// The most frequent line ending, "\n" if there is none.
pub fn main_ending(text: &str) -> &'static str {
    let crlf = text.matches("\r\n").count();
    if crlf > text.matches('\n').count() - crlf { "\r\n" } else { "\n" }
}

pub fn with_ending(text: &str, ending: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', ending)
}

/// First positions of `needle`, overlapping matches included.
fn positions(text: &str, needle: &str) -> Vec<usize> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(i) = text[from..].find(needle).filter(|_| out.len() < MAX_MATCHES) {
        out.push(from + i);
        from += i + needle.chars().next().map_or(1, char::len_utf8);
    }
    out
}

pub fn replace_once(contents: &str, old: &str, new: &str) -> Result<Edited, EditError> {
    if old.is_empty() {
        return Err(EditError::Empty);
    }
    // 1. Exact text. Models write "\n" whatever the file uses.
    let lf = with_ending(old, "\n");
    let mut found: Vec<(usize, usize, &str)> = positions(contents, &lf)
        .into_iter()
        // "\nx" also matches inside "\r\nx", found below.
        .filter(|&i| !(lf.starts_with('\n') && contents[..i].ends_with('\r')))
        .map(|i| (i, lf.len(), "\n"))
        .collect();
    if lf.contains('\n') {
        let crlf = with_ending(old, "\r\n");
        found.extend(positions(contents, &crlf).into_iter().map(|i| (i, crlf.len(), "\r\n")));
    }
    if let [(start, len, style)] = found[..] {
        let ending = if lf.contains('\n') { style } else { main_ending(contents) };
        let text = [&contents[..start], &with_ending(new, ending), &contents[start + len..]].concat();
        return Ok(Edited { text, approximate: false });
    }
    if found.len() > 1 {
        return Err(EditError::Multiple(found.len()));
    }

    // 2. Whole lines, whatever the spaces at their end.
    if lf.trim().is_empty() {
        return Err(EditError::NotFound);
    }
    let lines = split_lines(contents);
    let pattern: Vec<&str> = lf.strip_suffix('\n').unwrap_or(&lf).split('\n').collect();
    let start = match find_lines(&lines, &pattern, str::trim_end)[..] {
        [i] => i,
        [] => {
            return Err(match find_lines(&lines, &pattern, str::trim)[..] {
                [i] => EditError::Indentation(i + 1),
                _ => EditError::NotFound,
            });
        }
        ref many => return Err(EditError::Multiple(many.len())),
    };
    let end = start + pattern.len();
    let join = |l: &[Line<'_>]| l.iter().flat_map(|l| [l.text, l.ending]).collect::<String>();
    let mut text = join(&lines[..start]);
    if !new.is_empty() {
        let new = with_ending(new, "\n");
        text += &with_ending(new.strip_suffix('\n').unwrap_or(&new), main_ending(contents));
        text += lines[end - 1].ending;
    }
    text += &join(&lines[end..]);
    Ok(Edited { text, approximate: true })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exact(c: &str, old: &str, new: &str) -> String {
        let e = replace_once(c, old, new).unwrap_or_else(|e| panic!("{old:?}: {e:?}"));
        assert!(!e.approximate, "{old:?}");
        e.text
    }
    fn loose(c: &str, old: &str, new: &str) -> String {
        let e = replace_once(c, old, new).unwrap_or_else(|e| panic!("{old:?}: {e:?}"));
        assert!(e.approximate, "{old:?}");
        e.text
    }
    fn fails(c: &str, old: &str) -> EditError {
        replace_once(c, old, "NEW").unwrap_err()
    }

    #[test]
    fn exact_excerpts() {
        assert_eq!(exact("a b c", "b", "X"), "a X c");
        assert_eq!(exact("a\nb\nc", "b\n", ""), "a\nc");
        assert_eq!(exact("é\nà\n", "à", "ù\nû"), "é\nù\nû\n");
        // No newline added or removed at the end of the file.
        assert_eq!(exact("a\nb", "b", "c"), "a\nc");
        assert_eq!(exact("a\nb\n", "b", "c"), "a\nc\n");
    }

    #[test]
    fn line_endings_are_kept() {
        assert_eq!(exact("a\r\nb\r\nc\r\n", "a\nb", "x\ny\nz"), "x\r\ny\r\nz\r\nc\r\n");
        assert_eq!(exact("a\r\nb\r\n", "b", "x\ny"), "a\r\nx\r\ny\r\n");
        assert_eq!(exact("a\r\nb\r\n", "\nb", "\nc"), "a\r\nc\r\n");
        // Mixed file: the lines that are not replaced keep their bytes.
        assert_eq!(exact("a\nb\r\nc\r\nd\n", "b\r\nc", "X\nY"), "a\nX\r\nY\r\nd\n");
        assert_eq!(loose("a\nb\r\nc\nd\r\n", "b\nc\nd", "X"), "a\nX\r\n");
    }

    #[test]
    fn spaces_at_the_end_of_lines_are_ignored() {
        assert_eq!(loose("a  \n  b\t\nc\n", "a\n  b", "x\ny"), "x\ny\nc\n");
        assert_eq!(loose("a\nb", "b  ", "c"), "a\nc");
        assert_eq!(loose("a\nb", "a\nb\n", "c\n"), "c");
        assert_eq!(loose("a \nb\nc", "a\nb\n", ""), "c");
        assert_eq!(loose("é \nb\n", "é\nb", "ü"), "ü\n");
    }

    #[test]
    fn ambiguous_or_missing_excerpts() {
        assert_eq!(fails("a", ""), EditError::Empty);
        assert_eq!(fails("a a", "a"), EditError::Multiple(2));
        assert_eq!(fails("a\na\na", "a\na"), EditError::Multiple(2), "overlapping");
        assert_eq!(fails("ééé", "éé"), EditError::Multiple(2));
        assert_eq!(fails("a\nb\r\na\r\nb", "a\nb"), EditError::Multiple(2), "both endings");
        assert_eq!(fails("a \nb\na \nb\n", "a\nb"), EditError::Multiple(2));
        assert_eq!(fails("x\n    a\n    b\n", "a\nb"), EditError::Indentation(2));
        assert_eq!(fails("  a\n  b\n\ta\n\tb\n", "a\nb"), EditError::NotFound);
        assert_eq!(fails("a\n\nb", "  \n"), EditError::NotFound);
        assert_eq!(fails("a", "a\nb\nc"), EditError::NotFound);
        assert_eq!(fails("", "a"), EditError::NotFound);
    }

    #[test]
    fn repetitive_files_are_searched_quickly() {
        let began = std::time::Instant::now();
        let a = "a".repeat(256 * 1024);
        assert_eq!(fails(&a, &a[..128 * 1024]), EditError::Multiple(MAX_MATCHES));
        let blank = "\n".repeat(256 * 1024);
        assert_eq!(fails(&blank, &(blank[..16 * 1024].to_owned() + "z")), EditError::NotFound);
        let lines = "a \n".repeat(80 * 1024);
        assert_eq!(fails(&lines, &("a\n".repeat(8 * 1024) + "z")), EditError::NotFound);
        assert!(began.elapsed().as_secs() < 5, "{:?}", began.elapsed());
    }

    #[test]
    fn most_frequent_ending() {
        assert_eq!(main_ending(""), "\n");
        assert_eq!(main_ending("a\r\nb\r\nc\n"), "\r\n");
        assert_eq!(main_ending("a\nb\nc\r\n"), "\n");
    }
}
