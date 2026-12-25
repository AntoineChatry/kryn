//! A recent Word file: paragraphs, titles, lists, tables, then headers, footers, notes and comments.
//! Not what was deleted with the changes tracked.

use std::collections::HashMap;
use std::fmt::Write as _;

use quick_xml::events::{BytesStart, Event};

use super::xml::{attribute, Parts};
use super::Refusal::{self, *};
use super::{Text, MAX_TEXT};

pub fn read(bytes: Vec<u8>) -> Text {
    let mut parts = Parts::open(bytes)?;
    // `document2.xml` in some files of Word on the web.
    let name = parts.names("word/document").into_iter().next().ok_or(Unreadable)?;
    let body = parts.get(&name)?.ok_or(Unreadable)?;
    let mut lists = Lists {
        styles: parts.get("word/styles.xml")?.map(|x| styles(&x)).transpose()?.unwrap_or_default(),
        ..Default::default()
    };
    if let Some(xml) = parts.get("word/numbering.xml")? {
        lists.read(&xml)?;
    }
    let mut out = String::new();
    flow(&body, &mut lists, &mut out)?;
    // The first page and the even ones often have the same.
    let mut seen = vec![];
    for (start, title) in [("word/header", "Header"), ("word/footer", "Footer")] {
        for name in parts.names(start) {
            let mut text = String::new();
            flow(&parts.get(&name)?.unwrap_or_default(), &mut lists, &mut text)?;
            let text = text.trim().to_owned();
            if !text.is_empty() && !seen.contains(&text) {
                let _ = write!(out, "\n[{title} of the pages]\n{text}\n");
                seen.push(text);
            }
        }
    }
    for (name, title) in [("footnotes", "Footnotes"), ("endnotes", "Endnotes"), ("comments", "Comments")] {
        let Some(xml) = parts.get(&format!("word/{name}.xml"))? else { continue };
        let mut text = String::new();
        flow(&xml, &mut lists, &mut text)?;
        if !text.trim().is_empty() {
            let _ = write!(out, "\n[{title}]\n{text}");
        }
    }
    if out.len() > MAX_TEXT { Err(TooLong) } else { Ok(out) }
}

#[derive(Default, Clone)]
struct Style {
    based_on: Option<String>,
    /// From 1.
    title: Option<usize>,
    list: Option<String>,
    level: Option<usize>,
}

/// By identifier, which depends on the language of Word. The names of the titles do not.
fn styles(xml: &str) -> Result<HashMap<String, Style>, Refusal> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut all: HashMap<String, Style> = HashMap::new();
    let (mut id, mut style) = (String::new(), Style::default());
    loop {
        match reader.read_event().map_err(|_| Unreadable)? {
            Event::Start(e) if e.name().as_ref() == "w:style" => (id, style) = (attribute(&e, "w:styleId").unwrap_or_default(), Style::default()),
            Event::Empty(e) => {
                let value = attribute(&e, "w:val");
                match e.name().as_ref() {
                    "w:basedOn" => style.based_on = value,
                    "w:name" => style.title = value.and_then(|v| v.to_lowercase().strip_prefix("heading ")?.parse().ok()).filter(|n| (1..=9).contains(n)),
                    "w:numId" => style.list = value,
                    "w:ilvl" => style.level = value.and_then(|v| v.parse().ok()),
                    _ => {}
                }
            }
            Event::End(e) if e.name().as_ref() == "w:style" => drop(all.insert(std::mem::take(&mut id), std::mem::take(&mut style))),
            Event::Eof => return Ok(all),
            _ => {}
        }
    }
}

#[derive(Default, Clone)]
struct Level {
    start: u32,
    format: String,
    text: String,
}

#[derive(Default)]
struct Lists {
    styles: HashMap<String, Style>,
    /// Kind of list, by identifier of list.
    kinds: HashMap<String, String>,
    levels: HashMap<String, [Level; 9]>,
    /// Lists that start again, and at which number.
    restarts: HashMap<(String, usize), u32>,
    /// Last number given at each level, by kind of list: several lists may go on with the same numbers.
    counts: HashMap<String, [Option<u32>; 9]>,
    started: Vec<String>,
}

impl Lists {
    fn read(&mut self, xml: &str) -> Result<(), Refusal> {
        let mut reader = quick_xml::Reader::from_str(xml);
        let (mut kind, mut list, mut level) = (String::new(), String::new(), 0);
        loop {
            match reader.read_event().map_err(|_| Unreadable)? {
                Event::Start(e) | Event::Empty(e) => {
                    let value = || attribute(&e, "w:val").unwrap_or_default();
                    let index = || attribute(&e, "w:ilvl").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(8);
                    match e.name().as_ref() {
                        "w:abstractNum" => (kind, list) = (attribute(&e, "w:abstractNumId").unwrap_or_default(), String::new()),
                        "w:num" => list = attribute(&e, "w:numId").unwrap_or_default(),
                        "w:abstractNumId" => drop(self.kinds.insert(list.clone(), value())),
                        "w:lvl" | "w:lvlOverride" => level = index(),
                        "w:startOverride" => drop(self.restarts.insert((list.clone(), level), value().parse().unwrap_or(1))),
                        // The changes made to a list by a document are rare: only its start is followed.
                        "w:start" if list.is_empty() => self.level(&kind, level).start = value().parse().unwrap_or(1),
                        "w:numFmt" if list.is_empty() => self.level(&kind, level).format = value(),
                        "w:lvlText" if list.is_empty() => self.level(&kind, level).text = value(),
                        _ => {}
                    }
                }
                Event::Eof => return Ok(()),
                _ => {}
            }
        }
    }

    fn level(&mut self, kind: &str, level: usize) -> &mut Level {
        &mut self.levels.entry(kind.to_owned()).or_default()[level]
    }

    /// Written before a paragraph: marks of a title, number or dash of a list.
    fn mark(&mut self, p: &Paragraph, in_cell: bool) -> String {
        let (mut title, mut list, mut level) = (None, p.list.clone(), p.level);
        let mut id = p.style.clone();
        // A style takes from another what it does not say. Not without end.
        for _ in 0..10 {
            let Some(style) = id.and_then(|i| self.styles.get(&i)) else { break };
            title = title.or(style.title);
            level = level.or(style.level);
            list = list.or_else(|| style.list.clone());
            id = style.based_on.clone();
        }
        let mut mark = match title {
            Some(n) if !in_cell => format!("{} ", "#".repeat(n.min(6))),
            _ => String::new(),
        };
        if let Some(number) = list.filter(|l| l != "0").and_then(|l| self.number(&l, level.unwrap_or(0).min(8))) {
            // A title is not an item, even when Word makes it one without a number.
            if title.is_none() || number != "-" {
                if title.is_none() && !in_cell {
                    mark.push_str(&"  ".repeat(level.unwrap_or(0).min(8)));
                }
                mark.push_str(&number);
                mark.push(' ');
            }
        }
        mark
    }

    fn number(&mut self, list: &str, level: usize) -> Option<String> {
        let kind = self.kinds.get(list)?.clone();
        let levels = self.levels.get(&kind).cloned().unwrap_or_default();
        let counts = self.counts.entry(kind).or_default();
        if !self.started.iter().any(|l| l == list) {
            self.started.push(list.to_owned());
            for (n, count) in counts.iter_mut().enumerate() {
                if let Some(start) = self.restarts.get(&(list.to_owned(), n)) {
                    *count = start.checked_sub(1).filter(|_| n == level);
                }
            }
        }
        counts[level] = Some(counts[level].map_or(levels[level].start, |c| c.saturating_add(1)));
        counts[level + 1..].fill(None);
        let l = &levels[level];
        if l.format == "bullet" || l.format == "none" || l.text.is_empty() {
            return Some("-".into());
        }
        let mut text = l.text.clone();
        for n in 0..=level {
            let count = counts[n].unwrap_or(levels[n].start);
            text = text.replace(&format!("%{}", n + 1), &written(count, &levels[n].format));
        }
        Some(text)
    }
}

fn written(n: u32, format: &str) -> String {
    let text = match format {
        "lowerLetter" | "upperLetter" if n > 0 => {
            // After z: aa, bb.
            let letter = char::from(b'A' + ((n - 1) % 26) as u8);
            letter.to_string().repeat(((n - 1) / 26 + 1).min(20) as usize)
        }
        "lowerRoman" | "upperRoman" if (1..4000).contains(&n) => {
            let mut left = n;
            let mut roman = String::new();
            for (value, sign) in [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
                while left >= value {
                    roman.push_str(sign);
                    left -= value;
                }
            }
            roman
        }
        "decimalZero" => format!("{n:02}"),
        _ => n.to_string(),
    };
    if format.starts_with("lower") { text.to_lowercase() } else { text }
}

#[derive(Default)]
struct Paragraph {
    style: Option<String>,
    list: Option<String>,
    level: Option<usize>,
}

fn flow(xml: &str, lists: &mut Lists, out: &mut String) -> Result<(), Refusal> {
    let mut reader = quick_xml::Reader::from_str(xml);
    // Inside `w:t`. The rest is not text: names of fields, positions of drawings.
    let mut text = false;
    // Cells of tables that hold what is being read: their paragraphs are on one line.
    let mut cells = 0;
    // Columns taken by the cell of the outer table.
    let mut span = 1;
    let mut p = Paragraph::default();
    let id = |e: &BytesStart| attribute(e, "w:id").unwrap_or_default();
    loop {
        match reader.read_event().map_err(|_| Unreadable)? {
            Event::Start(e) => match e.name().as_ref() {
                "w:t" | "m:t" => text = true,
                "w:tr" if cells == 0 => out.push('|'),
                "w:tc" => {
                    cells += 1;
                    if cells == 1 {
                        span = 1;
                    }
                    if !out.ends_with(' ') {
                        out.push(' ');
                    }
                }
                "w:pPr" => p = Paragraph::default(),
                // The lines drawn above the notes are among them.
                "w:footnote" | "w:endnote" if attribute(&e, "w:type").is_some_and(|t| t != "normal") => {
                    reader.read_to_end(e.name()).map_err(|_| Unreadable)?;
                }
                "w:footnote" => drop(write!(out, "[note {}] ", id(&e))),
                "w:endnote" => drop(write!(out, "[endnote {}] ", id(&e))),
                "w:comment" => drop(write!(out, "[comment {}, by {}] ", id(&e), attribute(&e, "w:author").unwrap_or_default())),
                // The same drawing again for old programs, a text where it was before it was moved, the
                // positions of the tabs, and the style before a change.
                "mc:Fallback" | "w:moveFrom" | "w:tabs" | "w:pPrChange" => {
                    reader.read_to_end(e.name()).map_err(|_| Unreadable)?;
                }
                _ => {}
            },
            Event::Empty(e) => match e.name().as_ref() {
                "w:tab" if !out.ends_with('\n') => out.push('\t'),
                "w:p" | "w:br" | "w:cr" => out.push(if cells > 0 { ' ' } else { '\n' }),
                "w:noBreakHyphen" => out.push('-'),
                "w:gridSpan" if cells == 1 => span = attribute(&e, "w:val").and_then(|v| v.parse().ok()).unwrap_or(1).clamp(1, 100),
                "w:pStyle" => p.style = attribute(&e, "w:val"),
                "w:numId" => p.list = attribute(&e, "w:val"),
                "w:ilvl" => p.level = attribute(&e, "w:val").and_then(|v| v.parse().ok()),
                "w:footnoteReference" => drop(write!(out, "[note {}]", id(&e))),
                "w:endnoteReference" => drop(write!(out, "[endnote {}]", id(&e))),
                "w:commentReference" => drop(write!(out, "[comment {}]", id(&e))),
                _ => {}
            },
            Event::Text(e) if text => out.push_str(&e.xml10_content()),
            Event::CData(e) if text => out.push_str(&e.xml10_content()),
            Event::GeneralRef(e) if text => match e.resolve_char_ref() {
                Ok(Some(c)) => out.push(c),
                _ => out.push_str(quick_xml::escape::resolve_predefined_entity(&e.xml10_content()).unwrap_or_default()),
            },
            Event::End(e) => match e.name().as_ref() {
                "w:t" | "m:t" => text = false,
                "w:pPr" => out.push_str(&lists.mark(&p, cells > 0)),
                "w:p" => out.push(if cells > 0 { ' ' } else { '\n' }),
                "w:tc" => {
                    cells -= 1;
                    out.truncate(out.trim_end_matches(' ').len());
                    if cells == 0 {
                        out.push_str(&" |".repeat(span));
                    }
                }
                "w:tr" if cells == 0 => out.push('\n'),
                _ => {}
            },
            Event::Eof => return Ok(()),
            _ => {}
        }
        if out.len() > MAX_TEXT {
            return Err(TooLong);
        }
    }
}
