//! A model that writes the same passage again without end, as small local ones do: the answer
//! would only end at its limit of tokens, if it has one.

/// The reason for the end of an answer that Kryn cut for this.
pub const REPEATED: &str = "repeated";

/// Copies in a row, letter for letter, and their length together (bytes). Long: a table, a file
/// of data or a drawing also repeat themselves. Longer in an answer than in the reasoning, which
/// nobody asked for, and longer still in a block of code, where copies are often wanted.
const COPIES: usize = 4;
pub const IN_REASONING: usize = 3_000;
pub const IN_TEXT: usize = 8_000;
const IN_CODE: usize = 32_000;
/// What is looked at: a passage can be a quarter of it at most.
const WINDOW: usize = 36_000;
/// Looked at each time this much was written.
const EVERY: usize = 512;

/// Follows one text (that of the answer, or its reasoning) while it is written.
pub struct Watch {
    tail: Vec<u8>,
    new: usize,
    least: usize,
    block: Block,
}

/// Follows the blocks of code of a text.
#[derive(Default)]
struct Block {
    line: String,
    /// The marks that opened the block around the line, and whether it is in a quote (`>`).
    fence: Option<(String, bool)>,
}

impl Watch {
    pub fn text() -> Self {
        Self { tail: vec![], new: 0, least: IN_TEXT, block: Block::default() }
    }

    pub fn reasoning() -> Self {
        Self { least: IN_REASONING, ..Self::text() }
    }

    /// Whether the text, with this piece, ends with a passage repeated too many times.
    pub fn push(&mut self, piece: &str) -> bool {
        self.tail.extend_from_slice(piece.as_bytes());
        self.block.push(piece);
        self.new += piece.len();
        if self.new < EVERY {
            return false;
        }
        self.new = 0;
        self.tail.drain(..self.tail.len().saturating_sub(WINDOW));
        let least = if self.block.fence.is_some() && self.least == IN_TEXT { IN_CODE } else { self.least };
        period(&self.tail, least).is_some()
    }
}

impl Block {
    fn push(&mut self, piece: &str) {
        for part in piece.split_inclusive('\n') {
            // Enough to know the marks of a block.
            self.line.extend(part.chars().take(80_usize.saturating_sub(self.line.len())));
            if part.ends_with('\n') {
                self.end_line();
            }
        }
    }

    fn end_line(&mut self) {
        let line = std::mem::take(&mut self.line);
        let line = line.trim();
        if let Some((open, quoted)) = &self.fence {
            // Closed by as many marks at least, alone.
            let line = if *quoted { line.trim_start_matches(['>', ' ']) } else { line };
            if line.starts_with(open.as_str()) && line.chars().all(|c| open.starts_with(c)) {
                self.fence = None;
            }
            return;
        }
        let text = after_bullets(line);
        let quoted = line[..line.len() - text.len()].contains('>');
        for c in ['`', '~'] {
            let rest = text.trim_start_matches(c);
            // "```npm test``` runs all": code within a line.
            if text.len() - rest.len() >= 3 && !(c == '`' && rest.contains(c)) {
                self.fence = Some((text[..text.len() - rest.len()].to_owned(), quoted));
            }
        }
    }
}

/// A line without the marks of lists and quotes before its text.
fn after_bullets(mut line: &str) -> &str {
    loop {
        let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
        let rest = if let Some(quote) = line.strip_prefix('>') {
            Some(quote)
        } else if rest.len() < line.len() {
            rest.strip_prefix(['.', ')']).filter(|r| r.starts_with(' '))
        } else {
            line.strip_prefix(['-', '*', '+']).filter(|r| r.starts_with(' '))
        };
        match rest {
            Some(r) => line = r.trim_start(),
            None => return line,
        }
    }
}

fn block_at_end(text: &str) -> Option<String> {
    let mut block = Block::default();
    block.push(text);
    block.end_line();
    block.fence.map(|(marks, _)| marks)
}

/// Closes the block of code that a text cut in the middle leaves open: what Kryn writes after it
/// would be read as code.
pub fn close_block(text: &mut String) {
    if let Some(marks) = block_at_end(text) {
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&marks);
    }
}

/// Whether a text ends in a block of code that is still open.
pub fn in_block(text: &str) -> bool {
    block_at_end(text).is_some()
}

/// From how much copies are too many at the end of this answer.
pub fn limit_of(text: &str) -> usize {
    if in_block(text) { IN_CODE } else { IN_TEXT }
}

/// Keeps one copy of the passage that a text cut for this ends with, for a model: sent back, the
/// others would lead it to go on. The user keeps them all. `least`: the limit of its kind.
pub fn keep_one(text: &mut String, least: usize) {
    let all = text.as_bytes();
    let Some(p) = period(&all[all.len().saturating_sub(WINDOW)..], least) else { return };
    let mut start = all.len() - p;
    while start > 0 && all[start - 1] == all[start - 1 + p] {
        start -= 1;
    }
    let mut end = text.ceil_char_boundary(start + p);
    // Lines: what came before may end like them (`**`, a tag), the last one is kept whole.
    if text.as_bytes()[start..end].contains(&b'\n') && !text[..end].ends_with('\n') {
        end += text[end..].find('\n').filter(|n| *n < p).map_or(0, |n| n + 1);
    }
    // What came before may end with the same point and spaces: the copy keeps its own.
    let rest = text[end..].find(|c: char| !c.is_whitespace() && !".!?…,;:".contains(c)).filter(|n| *n < p).unwrap_or(0);
    text.truncate(end + rest);
}

/// Length of the shortest passage that `s` ends with, `COPIES` times and `least` bytes at least.
fn period(s: &[u8], least: usize) -> Option<usize> {
    let n = s.len();
    let at = |i: usize| s[n - 1 - i];
    // Z algorithm on the reversed text: `z[p]`, how long its end is the same `p` bytes before.
    let mut z = vec![0; n];
    let (mut left, mut right) = (0, 0);
    for p in 1..n {
        let mut same = if p < right { z[p - left].min(right - p) } else { 0 };
        while p + same < n && at(same) == at(p + same) {
            same += 1;
        }
        z[p] = same;
        if p + same > right {
            (left, right) = (p, p + same);
        }
        if p + same >= least.max(COPIES * p) {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// By pieces of a few characters, as a server gives them. Returns the length at the cut.
    fn cut_at(mut watch: Watch, text: &str) -> Option<usize> {
        let mut written = 0;
        for piece in text.chars().collect::<Vec<_>>().chunks(5) {
            let piece: String = piece.iter().collect();
            written += piece.len();
            if watch.push(&piece) {
                return Some(written);
            }
        }
        None
    }

    /// The round of a real model (Bonsai 27B), three paragraphs long.
    const ROUND: &str = "Non, je pense que le problème est que la variable `rate` n'est pas mise à jour correctement. Peut-être que la fonction `apply` ne met pas à jour la variable `rate` de façon globale.\n\nNon, dans `app.js`, `rate` est une variable globale (déclarée avec `let` au niveau du module). Donc `rate = 0.1;` dans la fonction `apply` devrait mettre à jour la variable globale.\n\nAttends, je pense que le problème est que la page n'est pas re-rendu correctement après l'application du code promo. Mais la fonction `render()` est appelée dans la fonction `apply`.\n\n";

    #[test]
    fn a_round_without_end_is_cut_and_kept_once() {
        let start = "Je vais relire le code.\n\n";
        let endless = start.to_owned() + &ROUND.repeat(60);
        let at = cut_at(Watch::reasoning(), &endless).unwrap();
        assert!((IN_REASONING..IN_REASONING + 2 * EVERY + start.len()).contains(&at), "{at}");
        assert!((IN_TEXT..IN_TEXT + 2 * EVERY + start.len()).contains(&cut_at(Watch::text(), &endless).unwrap()));
        let mut text = endless[..endless.ceil_char_boundary(at)].to_owned();
        keep_one(&mut text, IN_REASONING);
        assert_eq!(text, start.to_owned() + ROUND);
        // Not the start of the next copy.
        let mut list = "Intro.\n- **Foo** bar\n".to_owned() + &"- **Bread** and milk\n".repeat(400);
        keep_one(&mut list, IN_TEXT);
        assert_eq!(list, "Intro.\n- **Foo** bar\n- **Bread** and milk\n");
        let mut list = "- **Foo**\n".to_owned() + &"- **Bread**\n".repeat(700);
        keep_one(&mut list, IN_TEXT);
        assert_eq!(list, "- **Foo**\n- **Bread**\n");
        // One sentence, one letter, and an accent cut in the middle by the period.
        for passage in ["Le code est bon. ", "!", "é"] {
            let mut text = passage.repeat(IN_TEXT);
            assert!(cut_at(Watch::reasoning(), &text).is_some(), "{passage}");
            keep_one(&mut text, IN_REASONING);
            assert_eq!(text, passage);
        }
    }

    #[test]
    fn what_looks_alike_is_not_cut() {
        let rows = |n: usize| (0..n).map(|i| format!("| {i} | Bread | 3.00 € | yes |\n")).collect::<String>();
        let plan = (0..200).map(|i| format!("Step {i}: read the file, change it, run the tests.\n")).collect::<String>();
        for text in [rows(800), plan, ROUND.repeat(3), "=".repeat(200) + ROUND, "0, ".repeat(900)] {
            assert_eq!(cut_at(Watch::reasoning(), &text), None, "{}", &text[..40]);
            let mut kept = text.clone();
            keep_one(&mut kept, IN_REASONING);
            assert_eq!(kept, text);
        }
        // An answer may hold a longer one: rows of a file of data.
        assert_eq!(cut_at(Watch::text(), &"0;0;0;0;0\n".repeat(700)), None);
    }

    /// Copies are often wanted there: the page that the user asked for.
    #[test]
    fn a_block_of_code_may_hold_more_copies() {
        let cards = "<div class=\"card\">Bread</div>\n".repeat(900);
        assert!(cards.len() > 3 * IN_TEXT && cut_at(Watch::text(), &cards).is_some());
        for (open, close) in [("```html\n", "```\n"), ("  ~~~~\n~~~\n", "~~~~\n")] {
            let block = format!("Here:\n{open}{cards}");
            assert_eq!(cut_at(Watch::text(), &block), None, "{open}");
            assert!(cut_at(Watch::text(), &(block.clone() + &cards)).is_some());
            // Once closed, the usual limit.
            let after = block + close + &ROUND.repeat(20);
            assert!(cut_at(Watch::text(), &after).is_some());
        }
    }

    #[test]
    fn blocks_in_lists_and_quotes_are_known() {
        let cards = "<div class=\"card\">Bread</div>\n".repeat(900);
        for (open, close) in [("- ```html\n", "  ```\n"), ("1. ```\n", "```\n"), ("> ```\n", "> ```\n"), ("- > ~~~\n", "  > ~~~\n")] {
            let block = format!("Here:\n{open}{cards}");
            assert_eq!(cut_at(Watch::text(), &block), None, "{open}");
            assert_eq!((limit_of(&block), limit_of(&(block.clone() + close))), (IN_CODE, IN_TEXT), "{open}");
        }
        // None is opened: the usual limit.
        for line in ["```npm test``` runs all\n", "- a\n", "2026\n", "``\n", "-```\n"] {
            assert_eq!(limit_of(line), IN_TEXT, "{line}");
            let at = cut_at(Watch::text(), &(line.to_owned() + &ROUND.repeat(60))).unwrap();
            assert!(at < IN_TEXT + 2 * EVERY + line.len(), "{line} {at}");
        }
        let closed = |text: &str| {
            let mut text = text.to_owned();
            close_block(&mut text);
            text
        };
        assert_eq!(closed("a\n````html\n<p>"), "a\n````html\n<p>\n````");
        assert_eq!(closed("a\n```\nb\n```"), "a\n```\nb\n```");
        assert_eq!(closed("é"), "é");
    }

    /// Looked at while the answer arrives: it must not slow it down.
    #[test]
    fn a_long_answer_is_looked_at_quickly() {
        let text = (0..40_000).map(|i| format!("{i} ")).collect::<String>();
        let start = std::time::Instant::now();
        assert_eq!(cut_at(Watch::text(), &text), None);
        assert!(start.elapsed() < std::time::Duration::from_secs(4), "{:?}", start.elapsed());
    }
}
