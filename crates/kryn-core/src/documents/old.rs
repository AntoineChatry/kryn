//! Word and PowerPoint files of 97 to 2003: binary records in a small file system
//! ([MS-DOC], [MS-PPT], [MS-CFB]). Every position comes from the file: each read is checked.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Cursor, Read};

use super::Refusal::*;
use super::{tidy, Text, MAX_TEXT};

type File = cfb::CompoundFile<Cursor<Vec<u8>>>;

fn stream(file: &mut File, name: &str) -> Option<Vec<u8>> {
    let mut bytes = vec![];
    file.open_stream(name).ok()?.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn utf16(b: &[u8]) -> String {
    String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())
}

/// Needs a password. A recent file with one is in the same container.
pub fn is_locked(bytes: &[u8]) -> bool {
    let Ok(mut file) = File::open(Cursor::new(bytes.to_vec())) else { return false };
    if file.exists("/EncryptionInfo") {
        return true;
    }
    if let Some(doc) = stream(&mut file, "/WordDocument") {
        return u16_at(&doc, 0x0A).is_some_and(|flags| flags & 0x0100 != 0);
    }
    if let Some(book) = stream(&mut file, "/Workbook") {
        return book_is_locked(&book);
    }
    stream(&mut file, "/Current User").is_some_and(|user| u32_at(&user, 12) == Some(0xF3D1_C4DF))
}

/// Whether the record of the password is among the first ones.
fn book_is_locked(book: &[u8]) -> bool {
    let mut at = 0;
    for _ in 0..20 {
        let (Some(kind), Some(length)) = (u16_at(book, at), u16_at(book, at + 2)) else { return false };
        match kind {
            // Nothing in it: written by some programs without a password.
            0x002F => return length > 2,
            0x000A => return false,
            _ => at += 4 + usize::from(length),
        }
    }
    false
}

pub fn word(bytes: Vec<u8>) -> Text {
    let mut file = File::open(Cursor::new(bytes)).map_err(|_| Unreadable)?;
    let doc = stream(&mut file, "/WordDocument").ok_or(Unreadable)?;
    // Before Word 97, everything is elsewhere.
    if u16_at(&doc, 0) != Some(0xA5EC) || u16_at(&doc, 2).is_none_or(|v| v < 0xC1) {
        return Err(Unreadable);
    }
    let table = if u16_at(&doc, 0x0A).unwrap_or(0) & 0x0200 != 0 { "/1Table" } else { "/0Table" };
    let table = stream(&mut file, table).ok_or(Unreadable)?;
    // Text deleted with the changes tracked (sprmCFRMarkDel), marks at the end of a row (sprmPFTtp).
    let deleted = marked(&doc, &table, 0x00FA, 0x0800).unwrap_or_default();
    let rows = marked(&doc, &table, 0x0102, 0x2417).unwrap_or_default();
    let within = |all: &[(u32, u32)], at: u32| all.get(all.partition_point(|r| r.1 <= at)).is_some_and(|r| r.0 <= at);
    // Replaced, not removed: the lengths below count them.
    let mark = |(c, at): (u16, u32)| match c {
        _ if within(&deleted, at) => 0,
        7 if within(&rows, at) => ROW,
        c => c,
    };
    let chars: Vec<u16> = pieces(&doc, &table).ok_or(Unreadable)?.into_iter().map(mark).collect();
    let mut out = String::new();
    let mut from = 0usize;
    // One after the other, with their lengths at the start of the file.
    for (at, title) in [(0x4C, ""), (0x50, "Footnotes"), (0x54, "Headers and footers"), (0x58, ""), (0x5C, "Comments"), (0x60, "Endnotes"), (0x64, "Text boxes")] {
        let length = u32_at(&doc, at).ok_or(Unreadable)? as usize;
        let to = from.saturating_add(length).min(chars.len());
        let text = tidy(&plain(&chars[from..to]));
        from = to;
        // The fourth one no longer exists.
        if at == 0x58 || text.trim().is_empty() {
            continue;
        }
        if !title.is_empty() {
            let _ = write!(out, "\n[{title}]\n");
        }
        out.push_str(&text);
        if out.len() > MAX_TEXT {
            return Err(TooLong);
        }
    }
    Ok(out)
}

/// End of a row of a table, for `plain`: Word has the same character there as at the end of a cell.
const ROW: u16 = 6;

/// Where a property is on, from the pages of properties of the characters or of the paragraphs.
/// `at`: where their list is told at the start of the file. In order.
fn marked(doc: &[u8], table: &[u8], at: usize, property: u16) -> Option<Vec<(u32, u32)>> {
    let paragraphs = at == 0x0102;
    let start = u32_at(doc, at)? as usize;
    let list = table.get(start..start.checked_add(u32_at(doc, at + 4)? as usize)?)?;
    let count = list.len().checked_sub(4)? / 8;
    let mut all = vec![];
    for n in 0..count {
        let page = (u32_at(list, (count + 1) * 4 + n * 4)? & 0x3F_FFFF) as usize * 512;
        let page = doc.get(page..page + 512)?;
        let runs = usize::from(page[511]);
        for run in 0..runs {
            let entry = (runs + 1) * 4 + run * if paragraphs { 13 } else { 1 };
            let place = usize::from(*page.get(entry)?) * 2;
            if place == 0 {
                continue;
            }
            let length = usize::from(*page.get(place)?);
            // Those of a paragraph start with its style.
            let (from, length) = match (paragraphs, length) {
                (false, n) => (place + 1, n),
                (true, 0) => (place + 4, (usize::from(*page.get(place + 1)?) * 2).saturating_sub(2)),
                (true, n) => (place + 3, (n * 2).saturating_sub(3)),
            };
            if is_on(page.get(from..(from + length).min(511))?, property) {
                all.push((u32_at(page, run * 4)?, u32_at(page, run * 4 + 4)?));
            }
        }
    }
    all.sort_unstable();
    Some(all)
}

fn is_on(properties: &[u8], property: u16) -> bool {
    let mut at = 0;
    while let Some(kind) = u16_at(properties, at) {
        at += 2;
        if kind == property {
            // The second one: the opposite of the style, where these are off.
            return matches!(properties.get(at), Some(1 | 0x81));
        }
        at += match kind >> 13 {
            0 | 1 => 1,
            2 | 4 | 5 => 2,
            3 => 4,
            7 => 3,
            // Of a variable length, told first: on two bytes for the definition of a table.
            _ if kind == 0xD608 => u16_at(properties, at).map_or(usize::MAX / 2, |n| usize::from(n) + 1),
            _ => properties.get(at).map_or(usize::MAX / 2, |n| usize::from(*n) + 1),
        };
    }
    false
}

/// The text is in pieces, in the order of the changes made to the file. In units of UTF-16, as its
/// lengths, each with its place in the file.
fn pieces(doc: &[u8], table: &[u8]) -> Option<Vec<(u16, u32)>> {
    let start = u32_at(doc, 0x01A2)? as usize;
    let list = table.get(start..start.checked_add(u32_at(doc, 0x01A6)? as usize)?)?;
    let mut at = 0;
    while *list.get(at)? == 1 {
        at += 3 + usize::from(u16_at(list, at + 1)?);
    }
    if list[at] != 2 {
        return None;
    }
    let plc = list.get(at + 5..(at + 5).checked_add(u32_at(list, at + 1)? as usize)?)?;
    let count = plc.len().checked_sub(4)? / 12;
    let mut out = vec![];
    for n in 0..count {
        let length = u32_at(plc, (n + 1) * 4)?.checked_sub(u32_at(plc, n * 4)?)? as usize;
        let position = u32_at(plc, (count + 1) * 4 + n * 8 + 2)?;
        let from = (position & 0x3FFF_FFFF) as usize;
        if position & 0x4000_0000 != 0 {
            let bytes = doc.get(from / 2..(from / 2).checked_add(length)?)?;
            let text = encoding_rs::WINDOWS_1252.decode_without_bom_handling(bytes).0;
            out.extend(text.encode_utf16().zip(from as u32 / 2..));
        } else {
            let bytes = doc.get(from..from.checked_add(length.checked_mul(2)?)?)?;
            out.extend(bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).zip((from as u32..).step_by(2)));
        }
        // Pieces may be the same ones a thousand times.
        if out.len() > MAX_TEXT * 2 {
            return None;
        }
    }
    Some(out)
}

fn plain(chars: &[u16]) -> String {
    let mut out = String::new();
    // Code of the fields around: not text, unlike their result.
    let mut codes: Vec<bool> = vec![];
    for c in char::decode_utf16(chars.iter().copied()).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)) {
        match c {
            '\u{13}' => codes.push(true),
            '\u{14}' => {
                if let Some(code) = codes.last_mut() {
                    *code = false;
                }
            }
            '\u{15}' => drop(codes.pop()),
            _ if codes.contains(&true) => {}
            '\u{7}' => out.push_str(" | "),
            // `ROW`.
            '\u{6}' | '\r' | '\u{B}' | '\u{C}' => out.push('\n'),
            '\u{1E}' => out.push('-'),
            '\t' => out.push('\t'),
            c if c < ' ' => {}
            c => out.push(c),
        }
    }
    out
}

/// Header of a record: kind, whether it holds others, and its content.
fn record(b: &[u8], at: usize) -> Option<(u16, u16, &[u8])> {
    let version = u16_at(b, at)?;
    let content = b.get(at + 8..(at + 8).checked_add(u32_at(b, at + 4)? as usize)?)?;
    Some((u16_at(b, at + 2)?, version, content))
}

fn records(b: &[u8]) -> impl Iterator<Item = (u16, u16, &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let r = record(b, at)?;
        at += 8 + r.2.len();
        Some(r)
    })
}

pub fn slides(bytes: Vec<u8>) -> Text {
    let mut file = File::open(Cursor::new(bytes)).map_err(|_| Unreadable)?;
    let user = stream(&mut file, "/Current User").ok_or(Unreadable)?;
    let doc = stream(&mut file, "/PowerPoint Document").ok_or(Unreadable)?;
    let (places, main) = places(&user, &doc).ok_or(Unreadable)?;
    let of = |id: u32| places.get(&id).and_then(|at| record(&doc, *at as usize));
    let (_, _, show) = of(main).ok_or(Unreadable)?;
    // Three lists: slides (0), their models (1), notes (2).
    let list = |n: u16| records(show).find(|(kind, version, _)| *kind == 0x0FF0 && version >> 4 == n).map_or(&[][..], |(_, _, c)| c);
    let content_of = |entry: &[u8]| u32_at(entry, 0).and_then(of).map(|(_, _, c)| c);
    // By identifier of slide, at the start of the first record of the notes.
    let mut notes = HashMap::new();
    for (_, _, entry) in records(list(2)).filter(|r| r.0 == 0x03F3) {
        let Some(page) = content_of(entry) else { continue };
        if let Some(slide) = records(page).find(|r| r.0 == 0x03F1).and_then(|(_, _, c)| u32_at(c, 0)) {
            let mut text = String::new();
            boxes(page, 0, &mut text);
            notes.insert(slide, text);
        }
    }
    // The titles and texts are in the list after each slide, the other boxes in the slide itself.
    let mut slides: Vec<(Option<u32>, String)> = vec![];
    for (kind, _, content) in records(list(0)) {
        if kind == 0x03F3 {
            let mut text = String::new();
            if let Some(slide) = content_of(content) {
                boxes(slide, 0, &mut text);
            }
            slides.push((u32_at(content, 12), text));
        } else if let (Some(slide), Some(text)) = (slides.last_mut(), atom(kind, content)) {
            slide.1.push_str(&text);
        }
    }
    let mut out = String::new();
    let mut any = false;
    for (n, (id, text)) in slides.iter().enumerate() {
        let _ = write!(out, "\n[Slide {}]\n{text}", n + 1);
        let notes = id.and_then(|id| notes.get(&id)).filter(|t| !t.trim().is_empty());
        if let Some(notes) = notes {
            let _ = write!(out, "[Notes of slide {}]\n{notes}", n + 1);
        }
        any |= notes.is_some() || !text.trim().is_empty();
    }
    if !any {
        return Err(NoText);
    }
    if out.len() > MAX_TEXT { Err(TooLong) } else { Ok(out) }
}

/// Where each object is now, and which one is the presentation: each save adds to the file.
fn places(user: &[u8], doc: &[u8]) -> Option<(HashMap<u32, u32>, u32)> {
    let mut places = HashMap::new();
    let mut edit = u32_at(user, 16)? as usize;
    let mut main = None;
    // From the last save to the first one: the last place is the right one.
    for _ in 0..10_000 {
        let (_, _, e) = record(doc, edit)?;
        main = main.or(u32_at(e, 16));
        let (_, _, list) = record(doc, u32_at(e, 12)? as usize)?;
        let mut at = 0;
        while let Some(head) = u32_at(list, at) {
            for n in 0..(head >> 20) {
                at += 4;
                places.entry((head & 0xF_FFFF) + n).or_insert(u32_at(list, at)?);
            }
            at += 4;
        }
        let before = u32_at(e, 8)? as usize;
        // Always earlier in the file: never without end.
        if before == 0 || before >= edit {
            break;
        }
        edit = before;
    }
    Some((places, main?))
}

fn atom(kind: u16, content: &[u8]) -> Option<String> {
    let text = match kind {
        0x0FA0 => utf16(content),
        0x0FA8 => content.iter().map(|b| char::from(*b)).collect(),
        _ => return None,
    };
    let text = text.replace(['\r', '\u{B}'], "\n");
    let text = text.trim_end();
    // `*` alone: where the number of the page is drawn.
    Some(if text.is_empty() || text == "*" { String::new() } else { format!("{text}\n") })
}

fn boxes(content: &[u8], depth: usize, out: &mut String) {
    for (kind, version, content) in records(content) {
        if let Some(text) = atom(kind, content) {
            out.push_str(&text);
        } else if (version & 0xF == 0xF || kind == 0xF00D) && depth < 30 {
            boxes(content, depth + 1, out);
        }
    }
}
