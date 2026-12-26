//! Pages of a PDF. Those without text are read from their image.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pdf_extract::{Document, LoadOptions, Object, PlainTextOutput};

use super::Refusal::*;
use super::{tidy, Text, MAX_TEXT};

/// Then the pages left are not read. Less than the time given to the whole file, which would be lost.
const MAX_TIME: Duration = Duration::from_secs(240);
const MAX_PAGE: Duration = Duration::from_secs(30);
/// Below, the text of a page may only be a stamp or a number on an image.
const SHORT: usize = 60;
/// Name of the threads that read the pages.
pub const READER: &str = "kryn-pages";
/// One of them panicked. The program must not end for a page: it stays there (see `answer_as_helper`).
pub static PANICKED: AtomicBool = AtomicBool::new(false);
const MAX_FIELDS: usize = 5000;

#[derive(PartialEq)]
enum State {
    Read,
    Broken,
    Skipped,
}

pub fn read(bytes: Vec<u8>, password: &str) -> Text {
    let start = Instant::now();
    // The password is needed to load: without it the objects are left out. Many files can be read by all, and only
    // limit what can be done with them: the library tries that first.
    let doc = if password.is_empty() { Document::load_mem(&bytes) } else { Document::load_mem_with_options(&bytes, LoadOptions::with_password(password)) };
    let doc = doc.map_err(|e| if matches!(e, pdf_extract::Error::InvalidPassword) { WrongPassword } else { Unreadable })?;
    if doc.is_encrypted() {
        return Err(Locked);
    }
    let doc = Arc::new(doc);
    let pages = texts(&doc, start);
    if pages.is_empty() {
        return Err(Unreadable);
    }
    if pages.iter().map(|p| p.1.len()).sum::<usize>() > MAX_TEXT {
        return Err(TooLong);
    }
    let mut scan = Scan::new(&bytes, password);
    let mut out = String::new();
    let (mut any, mut unable) = (false, false);
    for (page, text, state) in pages {
        let _ = writeln!(out, "\n[Page {page}]");
        if state == State::Skipped || start.elapsed() > MAX_TIME && text.is_empty() {
            out.push_str("[Not read: this document takes too long.]\n");
            continue;
        }
        let from_image = if text.len() < SHORT || state == State::Broken { scan.page(page) } else { Ok(String::new()) };
        unable |= from_image.is_err();
        match from_image {
            // A little more is only another way to read the same.
            Ok(t) if t.len() > text.len() + text.len() / 4 => {
                let _ = write!(out, "[Read from the image of the page: some letters may be wrong.]\n{t}");
                any = true;
            }
            image => {
                any |= !text.is_empty();
                out.push_str(&text);
                if state == State::Broken {
                    out.push_str("[The rest of this page could not be read.]\n");
                } else if text.is_empty() {
                    out.push_str(if image.is_ok() { "[No text on this page.]\n" } else { "[No text on this page. It may be an image, that could not be read.]\n" });
                }
            }
        }
        if out.len() > MAX_TEXT {
            return Err(TooLong);
        }
    }
    let fields = fields(&doc);
    if !fields.is_empty() {
        let _ = write!(out, "\n[Fields of the form, as filled in]\n{fields}");
        any = true;
    }
    match (any, unable) {
        (true, _) => Ok(out),
        (_, true) => Err(NoReader),
        _ => Err(NoText),
    }
}

/// When the library cannot open the file, or ended on it: Windows shows files that it refuses.
#[cfg(windows)]
pub fn read_images(bytes: &[u8], password: &str) -> Text {
    use super::scan::{load, Reader, PASSWORD};
    let start = Instant::now();
    let doc = load(bytes, password).map_err(|e| match e.code() {
        PASSWORD if password.is_empty() => Locked,
        PASSWORD => WrongPassword,
        _ => Unreadable,
    })?;
    let reader = Reader::of(doc).map_err(|_| NoReader)?;
    let (mut out, mut any, mut failed) = (String::new(), false, false);
    for page in 1..=reader.pages().map_err(|_| Unreadable)? {
        let _ = writeln!(out, "\n[Page {page}]");
        if start.elapsed() > MAX_TIME {
            out.push_str("[Not read: this document takes too long.]\n");
            failed = true;
            continue;
        }
        match reader.page(page).map(|t| tidy(&t)) {
            Ok(t) if t.is_empty() => out.push_str("[No text on this page.]\n"),
            Ok(t) => {
                out.push_str(&t);
                any = true;
            }
            Err(_) => {
                out.push_str("[This page could not be read.]\n");
                failed = true;
            }
        }
        if out.len() > MAX_TEXT {
            return Err(TooLong);
        }
    }
    match (any, failed) {
        (true, _) => Ok(out),
        (_, true) => Err(Unreadable),
        _ => Err(NoText),
    }
}

#[cfg(not(windows))]
pub fn read_images(_: &[u8], _: &str) -> Text {
    Err(Unreadable)
}

/// The text of each page, as written in the file.
fn texts(doc: &Arc<Document>, start: Instant) -> Vec<(u32, String, State)> {
    let pages: Vec<u32> = doc.get_pages().into_keys().collect();
    let mut all: Vec<(u32, String, State)> = vec![];
    while all.len() < pages.len() {
        let (done, results) = std::sync::mpsc::channel();
        let (doc, left) = (doc.clone(), pages[all.len()..].to_vec());
        let reader = std::thread::Builder::new().name(READER.into()).stack_size(16 * 1024 * 1024).spawn(move || {
            for page in left {
                let mut text = String::new();
                let read = pdf_extract::output_doc_page(&doc, &mut PlainTextOutput::new(&mut text), page).is_ok();
                if done.send((text, read)).is_err() {
                    return;
                }
            }
        });
        // Until a page stops the thread: another one goes on after this page.
        while let Some(page) = pages.get(all.len()) {
            if start.elapsed() > MAX_TIME {
                all.push((*page, String::new(), State::Skipped));
                continue;
            }
            match reader.as_ref().ok().and_then(|_| next(&results)) {
                Some((text, read)) => all.push((*page, tidy(&text), if read { State::Read } else { State::Broken })),
                None => {
                    all.push((*page, String::new(), State::Broken));
                    break;
                }
            }
        }
    }
    all
}

fn next(results: &Receiver<(String, bool)>) -> Option<(String, bool)> {
    let start = Instant::now();
    loop {
        match results.recv_timeout(Duration::from_millis(20)) {
            Ok(r) => return Some(r),
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) if PANICKED.swap(false, Ordering::SeqCst) || start.elapsed() > MAX_PAGE => return None,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

fn fields(doc: &Document) -> String {
    let form = doc.catalog().and_then(|c| c.get_deref(b"AcroForm", doc)).and_then(Object::as_dict);
    let Ok(top) = form.and_then(|f| f.get_deref(b"Fields", doc)).and_then(Object::as_array) else { return String::new() };
    let mut out = String::new();
    // With the name of the fields around. The number stops a form that contains itself.
    let mut left: Vec<(&Object, String)> = top.iter().rev().map(|f| (f, String::new())).collect();
    for _ in 0..MAX_FIELDS {
        let Some((field, around)) = left.pop() else { break };
        let Ok(field) = doc.dereference(field).and_then(|(_, f)| f.as_dict()) else { continue };
        let name = match field.get_deref(b"T", doc).and_then(pdf_extract::decode_text_string) {
            Ok(n) if around.is_empty() => n,
            Ok(n) => format!("{around}.{n}"),
            Err(_) => around,
        };
        let value = match field.get_deref(b"V", doc) {
            Ok(Object::Name(n)) => String::from_utf8_lossy(n).into_owned(),
            Ok(v) => pdf_extract::decode_text_string(v).unwrap_or_default(),
            Err(_) => String::new(),
        };
        if !value.trim().is_empty() && value != "Off" {
            let _ = writeln!(out, "{name}: {}", value.trim());
        }
        if let Ok(kids) = field.get_deref(b"Kids", doc).and_then(Object::as_array) {
            left.extend(kids.iter().rev().map(|k| (k, name.clone())));
        }
    }
    out
}

/// Opened for the first page that needs it.
struct Scan<'a> {
    bytes: &'a [u8],
    password: &'a str,
    #[cfg(windows)]
    reader: Option<Option<super::scan::Reader>>,
}

impl<'a> Scan<'a> {
    fn new(bytes: &'a [u8], password: &'a str) -> Self {
        Self {
            bytes,
            password,
            #[cfg(windows)]
            reader: None,
        }
    }

    /// `Err`: it cannot be read, for example because Windows has no recognition for the languages of the user.
    #[cfg(windows)]
    fn page(&mut self, page: u32) -> Result<String, ()> {
        let reader = self.reader.get_or_insert_with(|| super::scan::Reader::open(self.bytes, self.password).ok());
        let text = reader.as_ref().ok_or(())?.page(page).map_err(|_| ())?;
        Ok(tidy(&text))
    }

    #[cfg(not(windows))]
    fn page(&mut self, _: u32) -> Result<String, ()> {
        let _ = (self.bytes, self.password);
        Err(())
    }
}
