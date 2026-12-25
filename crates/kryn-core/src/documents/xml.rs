//! Parts of a Word or PowerPoint file: XML in a zip.

use std::io::{Cursor, Read};

use quick_xml::events::BytesStart;

use super::Refusal::{self, *};

/// Of the XML of a file, once unzipped.
const MAX_XML: u64 = 200 * 1024 * 1024;

pub struct Parts {
    zip: zip::ZipArchive<Cursor<Vec<u8>>>,
    left: u64,
}

impl Parts {
    pub fn open(bytes: Vec<u8>) -> Result<Self, Refusal> {
        Ok(Self { zip: zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| Unreadable)?, left: MAX_XML })
    }

    /// In the order of their numbers: `slide10.xml` after `slide9.xml`.
    pub fn names(&self, start: &str) -> Vec<String> {
        let number = |n: &str| n.strip_prefix(start)?.strip_suffix(".xml").and_then(|n| if n.is_empty() { Some(0) } else { n.parse::<u32>().ok() });
        let mut names: Vec<_> = self.zip.file_names().flatten().filter_map(|n| Some((number(&n)?, n.into_owned()))).collect();
        names.sort();
        names.into_iter().map(|(_, n)| n).collect()
    }

    /// `None`: there is no such part.
    pub fn get(&mut self, name: &str) -> Result<Option<String>, Refusal> {
        let Ok(part) = self.zip.by_name(name) else { return Ok(None) };
        let mut xml = String::new();
        let read = part.take(self.left).read_to_string(&mut xml).map_err(|_| Unreadable)? as u64;
        self.left -= read;
        if self.left == 0 { Err(TooLong) } else { Ok(Some(xml)) }
    }

    /// Identifier, type and target of what a part refers to.
    pub fn relations(&mut self, name: &str) -> Result<Vec<[String; 3]>, Refusal> {
        let (folder, file) = name.rsplit_once('/').unwrap_or(("", name));
        let Some(xml) = self.get(&format!("{folder}/_rels/{file}.rels"))? else { return Ok(vec![]) };
        let mut reader = quick_xml::Reader::from_str(&xml);
        let mut all = vec![];
        loop {
            use quick_xml::events::Event::*;
            match reader.read_event().map_err(|_| Unreadable)? {
                Start(e) | Empty(e) if e.local_name().as_ref() == "Relationship" => {
                    let target = attribute(&e, "Target").unwrap_or_default();
                    let path = match (target.strip_prefix('/'), target.strip_prefix("../")) {
                        (Some(t), _) => t.to_owned(),
                        (_, Some(t)) => format!("{}/{t}", folder.rsplit_once('/').map_or("", |(f, _)| f)),
                        _ => format!("{folder}/{target}"),
                    };
                    all.push([attribute(&e, "Id").unwrap_or_default(), attribute(&e, "Type").unwrap_or_default(), path]);
                }
                Eof => return Ok(all),
                _ => {}
            }
        }
    }
}

pub fn attribute(e: &BytesStart, name: &str) -> Option<String> {
    e.try_get_attribute(name).ok().flatten().map(|a| a.value.into_owned())
}
