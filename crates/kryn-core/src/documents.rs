//! Text of the Word, Excel, PowerPoint and PDF files: attached to a message, or read by an agent.
//!
//! A damaged or hostile file can make the libraries that read them panic, which ends the
//! program, never answer or fill the memory. So Kryn starts itself again to read a file
//! (`answer_as_helper`), with limits of time and memory: at worst, this one file is refused.

mod excel;
mod old;
mod pdf;
#[cfg(windows)]
mod scan;
mod slides;
mod word;
mod xml;

use std::fs::File;
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use crate::error::{CoreError, Result};
use crate::process::{safe_environment, Job, GRACE};

const EXTENSIONS: [&str; 11] = ["docx", "docm", "doc", "xlsx", "xlsm", "xls", "pptx", "pptm", "ppsx", "ppt", "pdf"];
/// Many sites export a text or a web page under these names.
const OLD: [&str; 3] = ["doc", "xls", "ppt"];
const MAX_BYTES: u64 = 100 * 1024 * 1024;
const MAX_TEXT: usize = 2 * 1024 * 1024;
const MAX_MEMORY: usize = 1024 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(300);
/// A first reading that took longer is not followed by another one.
const LATE: Duration = Duration::from_secs(120);
const HELPER: &str = "--read-document";
/// After the path, for a PDF: only the image of its pages.
const IMAGES: &str = "--images";
/// Of the texts kept: a document is read when it is attached, then when its message is sent.
const KEPT: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Refusal {
    Unreadable = 10,
    Locked,
    WrongPassword,
    /// A password this program cannot use.
    Sealed,
    NoText,
    /// Images, and nothing to read them.
    NoReader,
    TooLong,
}
use Refusal::*;

type Text = std::result::Result<String, Refusal>;

pub fn is_document(path: &Path) -> bool {
    let extension = extension(path);
    EXTENSIONS.contains(&extension.as_str()) && (!OLD.contains(&extension.as_str()) || is_old(path) || start(path) == *b"PK\x03\x04")
}

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn start(path: &Path) -> [u8; 4] {
    let mut start = [0; 4];
    let _ = File::open(path).and_then(|mut f| f.read_exact(&mut start));
    start
}

const CONTAINER: [u8; 4] = [0xD0, 0xCF, 0x11, 0xE0];

/// In the container of the old formats, where a recent file with a password is put too.
fn is_old(path: &Path) -> bool {
    start(path) == CONTAINER
}

#[derive(Clone, PartialEq)]
struct Key {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
}

struct Known {
    key: Key,
    text: Arc<str>,
    /// The user gave its password, to attach it: not for an agent that reads the file by itself.
    unlocked: bool,
}

/// The one used last at the end.
static READ: Mutex<Vec<Known>> = Mutex::new(vec![]);

fn known(key: &Key, by_agent: bool) -> Option<Arc<str>> {
    let mut all = READ.lock().unwrap_or_else(PoisonError::into_inner);
    let at = all.iter().position(|k| k.key == *key && !(by_agent && k.unlocked))?;
    let k = all.remove(at);
    let text = k.text.clone();
    all.push(k);
    Some(text)
}

fn keep(key: Key, text: Arc<str>, unlocked: bool) {
    let mut all = READ.lock().unwrap_or_else(PoisonError::into_inner);
    all.retain(|k| k.key.path != key.path);
    all.push(Known { key, text, unlocked });
    let mut size: usize = all.iter().map(|k| k.text.len()).sum();
    // Not those that would ask for their password again.
    while size > KEPT {
        let Some(at) = all.iter().position(|k| !k.unlocked) else { break };
        size -= all.remove(at).text.len();
    }
}

/// The text of a document, for a model. Blocking.
pub fn read(path: &Path) -> Result<Arc<str>> {
    read_with(path, "", false, &|| false)
}

/// `password`: given by the user, kept nowhere.
pub fn unlock(path: &Path, password: &str) -> Result<Arc<str>> {
    // More would fill the pipe to the helper.
    read_with(path, &password.chars().take(256).collect::<String>(), false, &|| false)
}

/// For an agent, that reads a file of the project. `stop`: the user stopped it.
pub fn read_for_agent(path: &Path, stop: &dyn Fn() -> bool) -> Result<Arc<str>> {
    read_with(path, "", true, stop)
}

fn read_with(path: &Path, password: &str, by_agent: bool, stop: &dyn Fn() -> bool) -> Result<Arc<str>> {
    let name = path.display();
    let meta = std::fs::metadata(path)?;
    let key = Key { path: path.to_owned(), size: meta.len(), modified: meta.modified().ok() };
    if let Some(text) = known(&key, by_agent) {
        return Ok(text);
    }
    if key.size > MAX_BYTES {
        return Err(CoreError::InvalidInput(format!("{name} is too large ({} KB, maximum {} KB for a document).", key.size.div_ceil(1024), MAX_BYTES / 1024)));
    }
    let ask = |images: bool| {
        #[cfg(test)]
        let text = Ok::<_, std::io::Error>(if stop() { Err(Unreadable) } else { extract(path, password, images) });
        #[cfg(not(test))]
        let text = std::env::current_exe().and_then(|program| ask_helper(&program, path, password, images, stop));
        text.map_err(|e| CoreError::InvalidInput(format!("{name} cannot be read: {e}")))
    };
    let start = Instant::now();
    let mut text = ask(false)?;
    // Even when the helper was ended by the library, or by its memory limit. The library also takes for a wrong
    // password a protection it does not know: Windows decides.
    if matches!(text, Err(Unreadable | Locked | WrongPassword)) && extension(path) == "pdf" && start.elapsed() < LATE && !stop() {
        let images = ask(true)?;
        if images != Err(Unreadable) {
            text = images;
        }
    }
    let text: Arc<str> = text
        .map_err(|e| match e {
            Unreadable => CoreError::InvalidInput(format!("{name} cannot be read: it may be damaged or too complex.")),
            Locked => CoreError::Locked(format!("{name} is protected by a password: attach it again to give it.")),
            WrongPassword => CoreError::Locked(format!("This is not the password of {name}, or the file is damaged.")),
            Sealed => CoreError::InvalidInput(format!("The password of {name} is of a kind Kryn cannot open: save the file without it.")),
            NoText => CoreError::InvalidInput(format!("{name} has no text, not even in its images.")),
            NoReader => CoreError::InvalidInput(format!("{name} can only be read from the image of its pages, and Windows cannot read text in images in your languages: add this in its language settings.")),
            TooLong => CoreError::InvalidInput(format!("The text of {name} is too long (maximum {} KB).", MAX_TEXT / 1024)),
        })?
        .into();
    keep(key, text.clone(), !password.is_empty());
    Ok(text)
}

#[cfg_attr(test, allow(dead_code))]
fn ask_helper(program: &Path, path: &Path, password: &str, images: bool, stop: &dyn Fn() -> bool) -> std::io::Result<Text> {
    let (reader, writer) = std::io::pipe()?;
    let (stdin, mut secret) = std::io::pipe()?;
    let mut cmd = std::process::Command::new(program);
    cmd.arg(HELPER).arg(path).args(images.then_some(IMAGES)).stdin(stdin).stdout(writer).stderr(std::process::Stdio::null());
    safe_environment(&mut cmd);
    let job = Job::new()?;
    job.limit_memory(MAX_MEMORY)?;
    let mut child = job.spawn(&mut cmd)?;
    // Holds the other ends of the pipes: reading would never end.
    drop(cmd);
    // Not in the arguments, that other programs can see. If it is gone already, its code tells why.
    let _ = secret.write_all(password.as_bytes());
    drop(secret);
    let (done, read) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = vec![];
        let _ = done.send(reader.take(MAX_TEXT as u64 + 1024).read_to_end(&mut text).map(|_| text));
    });
    let start = Instant::now();
    let code = loop {
        match child.try_wait()? {
            Some(status) => break status.code(),
            None if start.elapsed() >= TIMEOUT || stop() => break None,
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    };
    job.end(GRACE);
    // Waiting for a server that no longer answers, it may not end.
    let Ok(text) = read.recv_timeout(GRACE) else { return Ok(Err(Unreadable)) };
    let text = text?;
    Ok(match code {
        Some(0) => String::from_utf8(text).map_err(|_| Unreadable),
        Some(c) => Err([Locked, WrongPassword, Sealed, NoText, NoReader, TooLong].into_iter().find(|r| *r as i32 == c).unwrap_or(Unreadable)),
        None => Err(Unreadable),
    })
}

/// If Kryn was started to read a document: writes its text and ends. Called before anything else.
pub fn answer_as_helper() {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|a| a != HELPER) {
        return;
    }
    // Before the program is aborted, which Windows would report to the user.
    std::panic::set_hook(Box::new(|_| {
        if std::thread::current().name() == Some(pdf::READER) {
            pdf::PANICKED.store(true, Ordering::SeqCst);
            // Leaving would end the program.
            loop {
                std::thread::park();
            }
        }
        std::process::exit(Unreadable as i32)
    }));
    let mut password = String::new();
    let _ = std::io::stdin().take(4096).read_to_string(&mut password);
    let text = args.next().ok_or(Unreadable).and_then(|path| extract(Path::new(&path), &password, args.next().is_some_and(|a| a == IMAGES)));
    let written = text.and_then(|t| std::io::stdout().write_all(t.as_bytes()).map_err(|_| Unreadable));
    std::process::exit(written.map_or_else(|e| e as i32, |()| 0));
}

/// One empty line at most.
fn tidy(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines().map(str::trim_end) {
        if !line.is_empty() || !(out.is_empty() || out.ends_with("\n\n")) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.truncate(out.trim_end().len());
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

fn extract(path: &Path, password: &str, images: bool) -> Text {
    let mut bytes = std::fs::read(path).map_err(|_| Unreadable)?;
    let extension = extension(path);
    if extension != "pdf" && bytes.starts_with(&CONTAINER) && old::is_locked(&bytes) {
        if password.is_empty() {
            return Err(Locked);
        }
        bytes = office_crypto::decrypt_from_bytes(bytes, password).map_err(|e| match e {
            office_crypto::DecryptError::Unimplemented(_) => Sealed,
            _ => WrongPassword,
        })?;
        // The wrong password may give noise.
        if !bytes.starts_with(b"PK") && !bytes.starts_with(&CONTAINER) {
            return Err(WrongPassword);
        }
    }
    // By content: a file is often renamed from an old format to a recent one, or the other way round.
    let is_old = bytes.starts_with(&CONTAINER);
    // The model must not take for absent what is only left out.
    let (kind, text) = match (extension.as_str(), is_old) {
        ("pdf", _) if images => ("PDF, read by Kryn from the image of its pages: some letters may be wrong. Left out: images. Tables and columns may be out of order", pdf::read_images(&bytes, password)?),
        ("pdf", _) => ("PDF, extracted by Kryn. Left out: images. Tables and columns may be out of order, some text may be missing", pdf::read(bytes, password)?),
        ("docx" | "docm" | "doc", false) => ("Word document, extracted by Kryn. Left out: images", word::read(bytes)?),
        ("docx" | "docm" | "doc", true) => ("Word document, extracted by Kryn. Left out: images, and the numbers of lists and titles", old::word(bytes)?),
        ("pptx" | "pptm" | "ppsx" | "ppt", false) => ("PowerPoint presentation, extracted by Kryn. Left out: images, charts", slides::read(bytes)?),
        ("pptx" | "pptm" | "ppsx" | "ppt", true) => ("PowerPoint presentation, extracted by Kryn. Left out: images, charts", old::slides(bytes)?),
        _ => ("Excel workbook, extracted by Kryn. Left out: images, charts, comments, and the formats of numbers (25% reads 0.25)", excel::read(bytes)?),
    };
    if text.trim().is_empty() {
        return Err(NoText);
    }
    let text = format!("[Text of a {kind}.]\n{}", text.trim_end().replace('\0', ""));
    if text.len() > MAX_TEXT { Err(TooLong) } else { Ok(text) }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    fn write_zip(path: &Path, files: &[(&str, &str)]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, content) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    fn body(xml: &str) -> String {
        format!(r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="w" xmlns:mc="mc"><w:body>{xml}</w:body></w:document>"#)
    }

    /// Without the line that says where the text comes from.
    fn text(path: &Path) -> Text {
        extract(path, "", false).map(|t| t.split_once('\n').unwrap().1.to_owned())
    }

    #[test]
    fn word_documents() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("a.DOCX");
        let p = |s: &str| format!("<w:p><w:r><w:t>{s}</w:t></w:r></w:p>");
        let styles = r#"<w:styles xmlns:w="w"><w:style w:styleId="Titre2"><w:name w:val="heading 2"/></w:style><w:style w:styleId="Mine"><w:basedOn w:val="Titre2"/></w:style></w:styles>"#;
        write_zip(&file, &[("word/styles.xml", styles), ("word/document.xml", &body(&[
            r#"<w:p><w:pPr><w:pStyle w:val="Titre2"/></w:pPr><w:r><w:t>Été &amp; hiver &#233;</w:t></w:r></w:p>"#.into(),
            r#"<w:p><w:r><w:t xml:space="preserve">one </w:t></w:r><w:r><w:t>two</w:t><w:tab/><w:t>three</w:t><w:br/><w:t>four</w:t></w:r></w:p>"#.into(),
            r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="3"/></w:numPr></w:pPr><w:r><w:t>item</w:t></w:r></w:p>"#.into(),
            r#"<w:p><w:del><w:r><w:delText>gone</w:delText></w:r></w:del><w:r><w:instrText>PAGE</w:instrText><w:t>kept</w:t></w:r></w:p>"#.into(),
            format!("<w:tbl><w:tr><w:tc>{}</w:tc><w:tc>{}{}</w:tc></w:tr><w:tr><w:tc>{}</w:tc><w:tc><w:p/></w:tc></w:tr></w:tbl>", p("a"), p("b"), p("c"), p("d")),
            format!("<w:tbl><w:tr><w:tc><w:tcPr><w:gridSpan w:val=\"2\"/></w:tcPr>{}</w:tc><w:tc><w:tbl><w:tr><w:tc>{}</w:tc><w:tc>{}</w:tc></w:tr></w:tbl></w:tc></w:tr></w:tbl>", p("total"), p("x"), p("y")),
            format!("<w:p><w:pPr><w:tabs><w:tab w:val=\"left\"/></w:tabs></w:pPr><w:moveFrom><w:r><w:t>moved</w:t></w:r></w:moveFrom></w:p>{}", p("moved")),
            format!("<mc:AlternateContent><mc:Choice>{0}</mc:Choice><mc:Fallback>{0}</mc:Fallback></mc:AlternateContent>", p("box")),
        ].concat()))]);
        assert_eq!(text(&file).unwrap(), "## Été & hiver é\none two\tthree\nfour\nitem\nkept\n| a | b c |\n| d | |\n| total | | x y |\n\nmoved\nbox");
        assert!(extract(&file, "", false).unwrap().starts_with("[Text of a Word document"));

        write_zip(&file, &[("word/document.xml", &body(&p("")))]);
        assert_eq!(extract(&file, "", false), Err(NoText));
        write_zip(&file, &[("word/document.xml", &body(&p(&"x".repeat(MAX_TEXT))))]);
        assert_eq!(extract(&file, "", false), Err(TooLong));
        for bad in ["<w:document><w:p>", "", "<a></b>"] {
            write_zip(&file, &[("word/document.xml", bad)]);
            assert!(matches!(extract(&file, "", false), Err(Unreadable | NoText)), "{bad}");
        }
        write_zip(&file, &[("word/document2.xml", &body(&p("web")))]);
        assert_eq!(text(&file).unwrap(), "web");
        write_zip(&file, &[("other.xml", ""), ("word/documents.xml", "")]);
        assert_eq!(extract(&file, "", false), Err(Unreadable));
        std::fs::write(&file, "not a zip").unwrap();
        assert_eq!(extract(&file, "", false), Err(Unreadable));
        std::fs::write(&file, [0xD0, 0xCF, 0x11, 0xE0, 0xA1]).unwrap();
        assert_eq!(extract(&file, "", false), Err(Unreadable));
    }

    #[test]
    fn word_numbers_notes_and_headers() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("a.docx");
        let level = |n: u32, format: &str, text: &str| format!(r#"<w:lvl w:ilvl="{n}"><w:start w:val="1"/><w:numFmt w:val="{format}"/><w:lvlText w:val="{text}"/></w:lvl>"#);
        let numbering = format!(
            r#"<w:numbering xmlns:w="w"><w:abstractNum w:abstractNumId="5">{}{}</w:abstractNum><w:abstractNum w:abstractNumId="6">{}</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="5"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="6"/></w:num><w:num w:numId="3"><w:abstractNumId w:val="5"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride></w:num></w:numbering>"#,
            level(0, "upperRoman", "Article %1."), level(1, "lowerLetter", "%1.%2)"), level(0, "bullet", "\u{f0b7}")
        );
        let item = |list: u32, level: u32, text: &str| format!(r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{list}"/></w:numPr></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#);
        let document = body(&[
            item(1, 0, "one"), item(1, 1, "sub"), item(1, 1, "sub"), item(1, 0, "two"), item(1, 1, "again"), item(2, 0, "dot"), item(3, 0, "new"), item(3, 0, "next"),
            r#"<w:p><w:r><w:t>text</w:t><w:footnoteReference w:id="2"/><w:commentReference w:id="0"/></w:r></w:p>"#.into(),
        ].concat());
        let header = r#"<w:hdr xmlns:w="w"><w:p><w:r><w:t>Secret</w:t></w:r></w:p></w:hdr>"#;
        write_zip(&file, &[
            ("word/document.xml", &document), ("word/numbering.xml", &numbering), ("word/header1.xml", header), ("word/header2.xml", header),
            ("word/footnotes.xml", r#"<w:footnotes xmlns:w="w"><w:footnote w:type="separator" w:id="-1"><w:p/></w:footnote><w:footnote w:id="2"><w:p><w:r><w:t>small</w:t></w:r></w:p></w:footnote></w:footnotes>"#),
            ("word/comments.xml", r#"<w:comments xmlns:w="w"><w:comment w:id="0" w:author="Zoé"><w:p><w:r><w:t>why?</w:t></w:r></w:p></w:comment></w:comments>"#),
        ]);
        assert_eq!(
            text(&file).unwrap(),
            "Article I. one\n  I.a) sub\n  I.b) sub\nArticle II. two\n  II.a) again\n- dot\nArticle I. new\nArticle II. next\ntext[note 2][comment 0]\n\n[Header of the pages]\nSecret\n\n[Footnotes]\n[note 2] small\n\n[Comments]\n[comment 0, by Zoé] why?"
        );
    }

    #[test]
    fn presentations() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("a.pptx");
        let slide = |attributes: &str, text: &str| format!(r#"<p:sld xmlns:p="p" xmlns:a="a" {attributes}><a:p><a:r><a:t>{text}</a:t></a:r></a:p><a:p><a:fld><a:t>12</a:t></a:fld></a:p><a:tr><a:tc><a:p><a:r><a:t>a</a:t></a:r></a:p></a:tc><a:tc/></a:tr></p:sld>"#);
        write_zip(&file, &[
            ("ppt/presentation.xml", r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst><p:sldId id="256" r:id="b"/><p:sldId id="257" r:id="a"/></p:sldIdLst></p:presentation>"#),
            ("ppt/_rels/presentation.xml.rels", r#"<Relationships><Relationship Id="a" Type="t/slide" Target="slides/slide1.xml"/><Relationship Id="b" Type="t/slide" Target="/ppt/slides/slide2.xml"/></Relationships>"#),
            ("ppt/slides/slide1.xml", &slide("show=\"0\"", "last")),
            ("ppt/slides/slide2.xml", &slide("", "first &amp; best")),
            ("ppt/slides/_rels/slide2.xml.rels", r#"<Relationships><Relationship Id="x" Type="t/notesSlide" Target="../notesSlides/notesSlide1.xml"/></Relationships>"#),
            ("ppt/notesSlides/notesSlide1.xml", r#"<p:notes xmlns:p="p" xmlns:a="a"><a:p><a:r><a:t>say hello</a:t></a:r></a:p></p:notes>"#),
        ]);
        assert_eq!(text(&file).unwrap(), "\n[Slide 1]\nfirst & best\n| a |\n[Notes of slide 1]\nsay hello\n\n[Slide 2, hidden]\nlast\n| a |");
    }

    #[test]
    fn excel_workbooks() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("a.xlsx");
        let sheet = |rows: &str| format!(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#);
        let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        write_zip(&file, &[
            ("_rels/.rels", &format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="{rel}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#)),
            ("xl/workbook.xml", &format!(r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{rel}"><sheets><sheet name="Été" sheetId="1" r:id="r1"/><sheet name="Notes" sheetId="2" state="hidden" r:id="r2"/><sheet name="Broken" sheetId="3" r:id="r4"/></sheets></workbook>"#)),
            ("xl/_rels/workbook.xml.rels", &format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="{rel}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="r2" Type="{rel}/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="r4" Type="{rel}/worksheet" Target="worksheets/sheet3.xml"/><Relationship Id="r3" Type="{rel}/styles" Target="styles.xml"/></Relationships>"#)),
            ("xl/styles.xml", r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cellXfs><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="22"/><xf numFmtId="46"/><xf numFmtId="20"/></cellXfs></styleSheet>"#),
            ("xl/worksheets/sheet1.xml", &sheet(r#"<row r="2"><c r="B2" t="inlineStr"><is><t>Name</t></is></c><c r="C2" t="inlineStr"><is><t>two
lines</t></is></c></row><row r="3"><c r="B3" s="1"><v>46016</v></c><c r="C3" s="2"><v>46016.5</v></c></row><row r="4"><c r="B4" s="3"><v>1.5</v></c><c r="C4"><f>1+1.5</f><v>2.5</v></c></row><row r="5"><c r="B5" t="b"><v>1</v></c><c r="C5" s="4"><v>0.25</v></c></row>"#)),
            ("xl/worksheets/sheet2.xml", &sheet(r#"<row r="1"><c r="A1"><v>7</v></c><c r="B1"><f>A1*2</f></c></row>"#)),
            ("xl/worksheets/sheet3.xml", "<worksheet><sheetData><row r='1'><c r='A1'><v>1</w></c>"),
        ]);
        assert_eq!(
            text(&file).unwrap(),
            "\n[Sheet “Été”, from cell B2]\nName\ttwo lines\n2025-12-25\t2025-12-25 12:00:00\n36:00:00\t2.5\ntrue\t06:00:00\n\n[Sheet “Notes”: 1 formulas have no result in the file, their cells are empty here.]\n\n[Sheet “Notes”, hidden, from cell A1]\n7\n\n[Sheet “Broken”: it could not be read.]"
        );
        assert_eq!([0, 25, 26, 701, 702].map(excel::column), ["A", "Z", "AA", "ZZ", "AAA"]);
        std::fs::write(&file, "no").unwrap();
        assert_eq!(extract(&file, "", false), Err(Unreadable));
    }

    #[test]
    fn an_unlocked_document_stays_known_and_is_not_for_agents() {
        let key = |n: u32| Key { path: format!("known-{n}").into(), size: 1, modified: None };
        keep(key(0), "secret".into(), true);
        // Too much for all to be kept.
        for n in 1..=20 {
            keep(key(n), "x".repeat(KEPT / 10).into(), false);
        }
        assert_eq!(known(&key(0), false).as_deref(), Some("secret"));
        assert!(known(&key(0), true).is_none() && known(&key(1), false).is_none() && known(&key(20), true).is_some());
    }

    #[test]
    fn a_text_named_xls_stays_a_text() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("export.xls");
        std::fs::write(&file, "a\tb\n").unwrap();
        assert!(!is_document(&file) && is_document(&tmp.path().join("a.xlsx")));
        assert_eq!(crate::sessions::read_attachment(&file).unwrap().content, "a\tb\n");
        std::fs::write(&file, [0xD0, 0xCF, 0x11, 0xE0, 0xA1]).unwrap();
        assert!(is_document(&file));
    }

    fn write_pdf(path: &Path, pages: &[&str]) {
        let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 4 + i * 2)).collect();
        let mut objects = vec![
            "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
            format!("<</Type/Pages/Kids[{}]/Count {}>>", kids.join(" "), pages.len()),
            "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".to_owned(),
        ];
        for (i, text) in pages.iter().enumerate() {
            let draw = format!("BT /F1 12 Tf 72 700 Td ({text}) Tj ET");
            objects.push(format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 3 0 R>>>>/Contents {} 0 R>>", 5 + i * 2));
            objects.push(format!("<</Length {}>>\nstream\n{draw}\nendstream", draw.len()));
        }
        let mut pdf = "%PDF-1.4\n".to_owned();
        let mut at = vec![];
        for (i, o) in objects.iter().enumerate() {
            at.push(pdf.len());
            let _ = write!(pdf, "{} 0 obj\n{o}\nendobj\n", i + 1);
        }
        let table = pdf.len();
        let _ = write!(pdf, "xref\n0 {}\n0000000000 65535 f \n", at.len() + 1);
        for a in &at {
            let _ = writeln!(pdf, "{a:010} 00000 n ");
        }
        let _ = write!(pdf, "trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{table}\n%%EOF", at.len() + 1);
        std::fs::write(path, pdf).unwrap();
    }

    #[test]
    fn pdf_files() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("a.pdf");
        write_pdf(&file, &["Hello world", "Second"]);
        assert_eq!(text(&file).unwrap(), "\n[Page 1]\nHello world\n\n[Page 2]\nSecond");
        write_pdf(&file, &["Cover", ""]);
        assert_eq!(text(&file).unwrap(), "\n[Page 1]\nCover\n\n[Page 2]\n[No text on this page.]");
        write_pdf(&file, &[""]);
        assert_eq!(extract(&file, "", false), Err(NoText));
        std::fs::write(&file, "%PDF-1.4 no").unwrap();
        assert_eq!((extract(&file, "", false), extract(&file, "", true)), (Err(Unreadable), Err(Unreadable)));
        let error = read(&file).unwrap_err().to_string();
        assert!(error.contains("a.pdf cannot be read"), "{error}");
        // Refused by the library, not by Windows, which reads the image of the pages.
        write_pdf(&file, &["Hello world"]);
        let whole = std::fs::read_to_string(&file).unwrap();
        for damaged in [
            whole.replace("startxref\n", "startxref\n9"),
            whole.replace("00000000", "00000001"),
            format!("{whole}{}", "\0".repeat(3000)),
            whole.replace("/Length ", "/Length 9"),
        ] {
            std::fs::write(&file, damaged).unwrap();
            assert_eq!(extract(&file, "", false), Err(Unreadable));
            let text = read(&file).unwrap();
            assert!(text.contains("from the image of its pages") && text.ends_with("[Page 1]\nHello world"), "{text}");
        }
        let protect = |id: &str, password: &str| {
            write_pdf(&file, &["Hello world"]);
            let mut doc = pdf_extract::Document::load(&file).unwrap();
            let part = pdf_extract::Object::string_literal(id);
            doc.trailer.set("ID", vec![part.clone(), part]);
            let version = pdf_extract::EncryptionVersion::V2 { document: &doc, owner_password: "owner", user_password: password, key_length: 128, permissions: pdf_extract::Permissions::all() };
            let state = pdf_extract::EncryptionState::try_from(version).unwrap();
            doc.encrypt(&state).unwrap();
            if id.is_empty() {
                doc.trailer.remove(b"ID");
            }
            doc.save(&file).unwrap();
        };
        // Without an identifier, the library takes any password for a wrong one.
        protect("", "");
        assert_eq!(extract(&file, "", false), Err(Locked));
        assert!(read(&file).unwrap().ends_with("[Page 1]\nHello world"));
        protect("", "abc");
        assert_eq!(extract(&file, "abc", false), Err(WrongPassword));
        assert!(matches!(read_for_agent(&file, &|| false), Err(CoreError::Locked(_))));
        assert!(matches!(unlock(&file, "no"), Err(CoreError::Locked(_))));
        assert!(unlock(&file, "abc").unwrap().ends_with("[Page 1]\nHello world"));
        assert!(matches!(read_for_agent(&file, &|| false), Err(CoreError::Locked(_))));
        // With its password, the text itself.
        protect("0123456789abcdef", "abc");
        for images in [false, true] {
            assert_eq!((extract(&file, "", images), extract(&file, "no", images)), (Err(Locked), Err(WrongPassword)));
        }
        assert!(extract(&file, "abc", false).unwrap().ends_with("[Page 1]\nHello world"));
        let big = File::create(tmp.path().join("big.pdf")).unwrap();
        big.set_len(MAX_BYTES + 1).unwrap();
        assert!(read(&tmp.path().join("big.pdf")).unwrap_err().to_string().contains("too large"));
    }
}
