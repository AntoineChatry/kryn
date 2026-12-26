//! Tools that read folders and files.

use std::io::Read;
use std::path::Path;

use serde::Deserialize;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::ToolSpec;
use crate::documents;
use crate::error::{CoreError, Result};
use crate::llm::chat::Image;
use crate::paths::{resolve_existing, ProjectPath};
use crate::permissions::Risk;
use crate::sensitive::mask_env;
use crate::sessions::{image_type, MAX_IMAGE_BYTES};

/// Entries returned at most: beyond, the model is told how many are missing.
const MAX_ENTRIES: usize = 500;

pub const LIST_DIR: ToolSpec = ToolSpec {
    name: "list_dir",
    description: "List the files and folders directly inside a project folder (not recursive). \
                  Folders end with \"/\", files are followed by their size in bytes.",
    risk: Risk::Read,
    parameters: || {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Folder path relative to the project root. \".\" is the root."
                }
            },
            "required": ["path"],
            "additionalProperties": false
        })
    },
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListDirArgs {
    path: String,
}

#[derive(Debug)]
pub struct ListDir {
    pub dir: ProjectPath,
}

impl ListDir {
    pub fn prepare(args: ListDirArgs, root: &Path) -> Result<Self> {
        let dir = resolve_existing(root, &args.path)?;
        if !dir.abs.is_dir() {
            return Err(CoreError::InvalidInput(format!("“{}” is not a folder.", dir.display())));
        }
        Ok(Self { dir })
    }

    pub fn execute(&self) -> Result<String> {
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for entry in std::fs::read_dir(&self.dir.abs)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            // Not followed: a link is listed as such, wherever it leads.
            let ty = entry.file_type()?;
            if ty.is_symlink() {
                files.push(format!("{name} (link)"));
            } else if ty.is_dir() {
                dirs.push(format!("{name}/"));
            } else {
                files.push(format!("{name} ({})", entry.metadata()?.len()));
            }
        }
        dirs.sort_by_key(|n| n.to_lowercase());
        files.sort_by_key(|n| n.to_lowercase());
        dirs.append(&mut files);
        let total = dirs.len();
        if total == 0 {
            return Ok("(empty folder)".into());
        }
        dirs.truncate(MAX_ENTRIES);
        if total > MAX_ENTRIES {
            dirs.push(format!("… {} more entries not shown ({total} in total)", total - MAX_ENTRIES));
        }
        Ok(dirs.join("\n"))
    }
}

/// Read at once at most. Local models often have a context of a few thousand tokens.
pub(super) const MAX_READ_LINES: usize = 400;
const MAX_READ_BYTES: usize = 24 * 1024;
/// Larger files are refused: they are not source code.
const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;

pub const READ_FILE: ToolSpec = ToolSpec {
    name: "read_file",
    description: "Read a text file of the project, or the text of a Word, Excel, PowerPoint or PDF file, or look at an image (PNG, JPEG, GIF, WebP). The first line of the result tells which lines are shown; \
                  long files are read in several calls with start_line.",
    risk: Risk::Read,
    parameters: || {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "File path relative to the project root." },
                "start_line": { "type": "integer", "description": "First line to read, from 1. Default: 1." },
                "line_count": { "type": "integer", "description": "Number of lines to read, 400 at most. Default: 400." }
            },
            "required": ["path"],
            "additionalProperties": false
        })
    },
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadFileArgs {
    pub path: String,
    pub start_line: Option<usize>,
    pub line_count: Option<usize>,
}

#[derive(Debug)]
pub struct ReadFile {
    pub file: ProjectPath,
    start: usize,
    count: usize,
}

impl ReadFile {
    pub fn prepare(args: ReadFileArgs, root: &Path) -> Result<Self> {
        let file = resolve_existing(root, &args.path)?;
        if !file.abs.is_file() {
            return Err(CoreError::InvalidInput(format!("“{}” is not a file.", file.display())));
        }
        let (start, count) = (args.start_line.unwrap_or(1), args.line_count.unwrap_or(MAX_READ_LINES));
        if start == 0 || count == 0 {
            return Err(CoreError::InvalidInput("Invalid arguments: start_line and line_count start at 1.".into()));
        }
        Ok(Self { file, start, count: count.min(MAX_READ_LINES) })
    }

    /// For an image: what the result says of it, and the image. `None`: another file.
    pub fn image(&self) -> Result<Option<(String, Image)>> {
        let mut start = Vec::new();
        let mut file = std::fs::File::open(&self.file.abs)?;
        file.by_ref().take(16).read_to_end(&mut start)?;
        let Some(mime) = image_type(&start) else { return Ok(None) };
        let name = self.file.display();
        // One more byte than allowed: it may have grown meanwhile.
        let mut data = start;
        file.take(MAX_IMAGE_BYTES + 1 - data.len() as u64).read_to_end(&mut data)?;
        if data.len() as u64 > MAX_IMAGE_BYTES {
            return Err(CoreError::InvalidInput(format!("“{name}” is too large for an image (maximum {} MB).", MAX_IMAGE_BYTES / 1024 / 1024)));
        }
        let text = format!("{name}\n[image 1: {mime}, {} KB]", data.len().div_ceil(1024));
        Ok(Some((text, Image { mime: mime.into(), data: data.into() })))
    }

    pub fn execute(&self, masked: bool, stop: &CancellationToken) -> Result<String> {
        if documents::is_document(&self.file.abs) {
            let name = self.file.display();
            let text = documents::read_for_agent(&self.file.abs, &|| stop.is_cancelled()).map_err(|e| match e {
                CoreError::Locked(_) => CoreError::InvalidInput(format!("“{name}” is protected by a password: only the user can open it, by attaching it to a message.")),
                // For the model, the path in the project.
                e => CoreError::InvalidInput(e.to_string().replace(&self.file.abs.display().to_string(), &name)),
            })?;
            return self.show(text.as_bytes().to_vec(), masked);
        }
        self.show(self.content()?, masked)
    }

    pub fn content(&self) -> Result<Vec<u8>> {
        let name = self.file.display();
        let size = std::fs::metadata(&self.file.abs)?.len();
        if size > MAX_FILE_BYTES {
            return Err(CoreError::InvalidInput(format!(
                "“{name}” is too large ({} MB, maximum {} MB).",
                size / 1024 / 1024,
                MAX_FILE_BYTES / 1024 / 1024
            )));
        }
        Ok(std::fs::read(&self.file.abs)?)
    }

    /// The part that was asked of `content`.
    pub fn show(&self, content: Vec<u8>, masked: bool) -> Result<String> {
        let name = self.file.display();
        let text = String::from_utf8(content)
            .ok()
            .filter(|t| !t.contains('\0'))
            .ok_or_else(|| CoreError::InvalidInput(format!("“{name}” is not a UTF-8 text file.")))?;
        let text = if masked { mask_env(&text) } else { text };
        if text.lines().next().is_none() {
            return Ok(format!("{name} (empty file)"));
        }
        let (mut head, body) = excerpt(&name, &text, self.start, self.count)?;
        if masked {
            head.push_str(", values hidden by the user");
        }
        Ok(format!("{head}\n{body}"))
    }
}

/// The lines asked of a text, within the limits, and before them which ones they are.
pub(super) fn excerpt(name: &str, text: &str, start: usize, count: usize) -> Result<(String, String)> {
    let total = text.lines().count();
    if start > total {
        return Err(CoreError::InvalidInput(format!("“{name}” only has {total} lines: start_line {start} is too large.")));
    }
    let mut body = String::new();
    let mut last = start - 1;
    let mut cut = false;
    for line in text.trim_start_matches('\u{feff}').lines().skip(start - 1).take(count) {
        if body.len() + line.len() > MAX_READ_BYTES {
            if body.is_empty() {
                // A single huge line (minified file): its beginning only.
                body.push_str(&line[..line.floor_char_boundary(MAX_READ_BYTES)]);
                last += 1;
                cut = true;
            }
            break;
        }
        body.push_str(line);
        body.push('\n');
        last += 1;
    }
    let mut head = format!("{name}, lines {start}-{last} of {total}");
    if cut {
        head.push_str(&format!(", line {last} cut after {} KB", MAX_READ_BYTES / 1024));
    }
    if last < total {
        head.push_str(&format!(" (next: start_line {})", last + 1));
    }
    Ok((head, body.trim_end_matches('\n').to_owned()))
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use serde_json::json;

    use crate::tools::prepare;

    #[test]
    fn lists_folders_first_with_sizes_and_a_limit() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::write(root.join("b.txt"), "12345").unwrap();
        std::fs::write(root.join("A.md"), "").unwrap();
        std::fs::create_dir(root.join("zeta")).unwrap();
        std::fs::create_dir(root.join("empty")).unwrap();
        let run = |p: &str| prepare("list_dir", &json!({ "path": p }), root, &Default::default()).and_then(|c| c.action.execute(false, &Default::default(), &|_| {}));

        assert_eq!(run(".").unwrap(), "empty/\nzeta/\nA.md (0)\nb.txt (5)");
        assert_eq!(run("empty").unwrap(), "(empty folder)");
        assert!(run("b.txt").unwrap_err().to_string().contains("is not a folder"));
        assert!(run("../").unwrap_err().to_string().contains("outside"));

        for i in 0..505 {
            std::fs::write(root.join("zeta").join(format!("{i:03}")), "").unwrap();
        }
        let out = run("zeta").unwrap();
        assert_eq!(out.lines().count(), 501);
        assert!(out.ends_with("… 5 more entries not shown (505 in total)"));
    }

    #[test]
    fn reads_files_by_parts() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let call = |args: Value| prepare("read_file", &args, root, &Default::default()).and_then(|c| c.action.execute(false, &Default::default(), &|_| {}));
        let err = |args: Value| call(args).unwrap_err().to_string();
        std::fs::write(root.join("a.rs"), "\u{feff}un\r\ndeux\r\n\r\nquatre").unwrap();
        assert_eq!(call(json!({"path": "a.rs"})).unwrap(), "a.rs, lines 1-4 of 4\nun\ndeux\n\nquatre");
        assert_eq!(
            call(json!({"path": "a.rs", "start_line": 2, "line_count": 1})).unwrap(),
            "a.rs, lines 2-2 of 4 (next: start_line 3)\ndeux"
        );
        assert!(err(json!({"path": "a.rs", "start_line": 5})).contains("only has 4 lines"));
        assert!(err(json!({"path": "a.rs", "start_line": 0})).contains("start at 1"));
        assert!(err(json!({"path": "."})).contains("is not a file"));

        std::fs::write(root.join("long.txt"), "x\n".repeat(1000)).unwrap();
        let out = call(json!({"path": "long.txt", "line_count": 100000})).unwrap();
        assert!(out.starts_with("long.txt, lines 1-400 of 1000 (next: start_line 401)\n"));
        assert_eq!(out.lines().count(), 401);
        // Wide lines stop on size, a huge one is cut.
        std::fs::write(root.join("wide.txt"), format!("{}\n", "y".repeat(10_000)).repeat(5)).unwrap();
        assert!(call(json!({"path": "wide.txt"})).unwrap().starts_with("wide.txt, lines 1-2 of 5 (next: start_line 3)\n"));
        std::fs::write(root.join("min.js"), "é".repeat(50_000)).unwrap();
        let out = call(json!({"path": "min.js"})).unwrap();
        assert!(out.starts_with("min.js, lines 1-1 of 1, line 1 cut after 24 KB\n") && out.len() < 25_000);

        std::fs::write(root.join("empty"), "").unwrap();
        assert_eq!(call(json!({"path": "empty"})).unwrap(), "empty (empty file)");
        std::fs::write(root.join("bin"), [1u8, 0, 2]).unwrap();
        std::fs::write(root.join("latin1.txt"), [b'a', 0xe9]).unwrap();
        for f in ["bin", "latin1.txt"] {
            assert!(err(json!({"path": f})).contains("UTF-8"), "{f}");
        }
    }

    #[test]
    fn images_are_known_by_their_content() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let image = |f: &str| match prepare("read_file", &json!({ "path": f }), root, &Default::default()).unwrap().action {
            crate::tools::Action::ReadFile(r) => r.image(),
            _ => unreachable!(),
        };
        std::fs::write(root.join("a.jpg"), [0xFF, 0xD8, 0xFF, 1]).unwrap();
        // Named as a text, still an image; named as an image, still a text.
        std::fs::write(root.join("b.txt"), b"\x89PNG").unwrap();
        std::fs::write(root.join("c.png"), "text").unwrap();
        std::fs::write(root.join("empty.png"), "").unwrap();
        let (text, i) = image("a.jpg").unwrap().unwrap();
        assert_eq!((text.as_str(), i.mime.as_str(), &i.data[..]), ("a.jpg\n[image 1: image/jpeg, 1 KB]", "image/jpeg", &[0xFF, 0xD8, 0xFF, 1][..]));
        assert_eq!(image("b.txt").unwrap().unwrap().1.mime, "image/png");
        assert!(image("c.png").unwrap().is_none() && image("empty.png").unwrap().is_none());
        let mut big = vec![0; crate::sessions::MAX_IMAGE_BYTES as usize];
        big[..3].copy_from_slice(&[0xFF, 0xD8, 0xFF]);
        std::fs::write(root.join("big.jpg"), &big).unwrap();
        assert_eq!(image("big.jpg").unwrap().unwrap().1.data.len(), big.len());
        big.push(0);
        std::fs::write(root.join("big.jpg"), &big).unwrap();
        assert!(image("big.jpg").unwrap_err().to_string().contains("maximum 5 MB"));
    }

    #[test]
    fn env_files_can_be_read_masked() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join(".env"), "TOKEN=abc123\n").unwrap();
        std::fs::write(tmp.path().join("a.pem"), "abc123").unwrap();
        let action = |p: &str| prepare("read_file", &json!({ "path": p }), tmp.path(), &Default::default()).unwrap().action;
        assert_eq!(
            action(".env").execute(true, &Default::default(), &|_| {}).unwrap(),
            ".env, lines 1-1 of 1, values hidden by the user\nTOKEN=<masked>"
        );
        assert!(!action("a.pem").maskable());
        assert!(action("a.pem").execute(true, &Default::default(), &|_| {}).is_err());
    }
}
