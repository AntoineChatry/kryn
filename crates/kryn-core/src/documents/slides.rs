//! Slides of a recent PowerPoint file, in the order in which they are shown, with their notes.

use std::fmt::Write as _;

use quick_xml::events::Event;

use super::xml::{attribute, Parts};
use super::Refusal::{self, *};
use super::{Text, MAX_TEXT};

pub fn read(bytes: Vec<u8>) -> Text {
    let mut parts = Parts::open(bytes)?;
    let show = parts.get("ppt/presentation.xml")?.ok_or(Unreadable)?;
    let relations = parts.relations("ppt/presentation.xml")?;
    let mut reader = quick_xml::Reader::from_str(&show);
    let mut slides = vec![];
    loop {
        match reader.read_event().map_err(|_| Unreadable)? {
            Event::Start(e) | Event::Empty(e) if e.name().as_ref() == "p:sldId" => {
                let id = attribute(&e, "r:id").unwrap_or_default();
                slides.extend(relations.iter().find(|r| r[0] == id).map(|r| r[2].clone()));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let mut out = String::new();
    let mut any = false;
    for (n, slide) in slides.iter().enumerate() {
        let xml = parts.get(slide)?.ok_or(Unreadable)?;
        let (text, hidden) = slide_text(&xml)?;
        let _ = write!(out, "\n[Slide {}{}]\n{text}", n + 1, if hidden { ", hidden" } else { "" });
        any |= !text.is_empty();
        let notes = parts.relations(slide)?.into_iter().find(|r| r[1].ends_with("/notesSlide"));
        if let Some(xml) = notes.map(|r| parts.get(&r[2])).transpose()?.flatten() {
            let (text, _) = slide_text(&xml)?;
            if !text.is_empty() {
                any = true;
                let _ = write!(out, "[Notes of slide {}]\n{text}", n + 1);
            }
        }
        if out.len() > MAX_TEXT {
            return Err(TooLong);
        }
    }
    if any { Ok(out) } else { Err(NoText) }
}

fn slide_text(xml: &str) -> Result<(String, bool), Refusal> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut out = String::new();
    let (mut text, mut hidden, mut cells) = (false, false, 0);
    loop {
        match reader.read_event().map_err(|_| Unreadable)? {
            Event::Start(e) => match e.name().as_ref() {
                "p:sld" => hidden = attribute(&e, "show").is_some_and(|v| v == "0" || v == "false"),
                "a:t" => text = true,
                "a:tr" => out.push('|'),
                "a:tc" => {
                    cells += 1;
                    out.push(' ');
                }
                // Number of the slide, date. The same drawing again for old programs.
                "a:fld" | "mc:Fallback" => {
                    reader.read_to_end(e.name()).map_err(|_| Unreadable)?;
                }
                _ => {}
            },
            Event::Empty(e) if e.name().as_ref() == "a:br" => out.push(if cells > 0 { ' ' } else { '\n' }),
            Event::Text(e) if text => out.push_str(&e.xml10_content()),
            Event::CData(e) if text => out.push_str(&e.xml10_content()),
            Event::GeneralRef(e) if text => match e.resolve_char_ref() {
                Ok(Some(c)) => out.push(c),
                _ => out.push_str(quick_xml::escape::resolve_predefined_entity(&e.xml10_content()).unwrap_or_default()),
            },
            Event::End(e) => match e.name().as_ref() {
                "a:t" => text = false,
                "a:p" if cells > 0 => out.push(' '),
                "a:p" if !out.is_empty() && !out.ends_with('\n') => out.push('\n'),
                "a:tc" => {
                    cells -= 1;
                    out.truncate(out.trim_end_matches(' ').len());
                    out.push_str(" |");
                }
                "a:tr" => out.push('\n'),
                _ => {}
            },
            Event::Eof => return Ok((out, hidden)),
            _ => {}
        }
    }
}
