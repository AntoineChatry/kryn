//! Message templates of a project, chosen with `/name` in the message box: one file
//! `.kryn/commands/<name>.md` each (docs/ARCHITECTURE.md). Their text is only put in the box:
//! the user sees it before sending it, and nothing of it runs.

use std::path::Path;

use serde::Serialize;

use crate::error::Result;

pub const FOLDER: &str = ".kryn/commands";
/// More than any message written by hand.
const MAX_SIZE: u64 = 16 * 1024;
const MAX_COUNT: usize = 100;
const MAX_DESCRIPTION: usize = 100;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    /// Name of the file without `.md`: what follows `/`.
    pub name: String,
    /// Its first line that is not empty.
    pub description: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Templates {
    pub templates: Vec<Template>,
    /// Files left out, and why.
    pub skipped: Vec<String>,
}

/// Lower case letters, digits, `-` and `_`, as typed after `/`.
fn valid_name(name: &str) -> bool {
    (1..=40).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// The templates of the project in `project`, by name. No folder: none.
pub fn list(project: &Path) -> Result<Templates> {
    let dir = project.join(FOLDER);
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Templates::default()),
        Err(e) => return Ok(Templates { skipped: vec![format!("{FOLDER}: {e}")], ..Templates::default() }),
    };
    let mut found = Templates::default();
    let mut files: Vec<_> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    files.sort();
    for path in files {
        let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let Some(name) = file.strip_suffix(".md") else { continue };
        if !valid_name(name) {
            found.skipped.push(format!("{file}: name in lower case letters, digits, - and _ only"));
            continue;
        }
        if found.templates.len() == MAX_COUNT {
            found.skipped.push(format!("{file}: more than {MAX_COUNT} templates"));
            continue;
        }
        match std::fs::metadata(&path) {
            Ok(m) if !m.is_file() => continue,
            Ok(m) if m.len() > MAX_SIZE => {
                found.skipped.push(format!("{file}: larger than {} KB", MAX_SIZE / 1024));
                continue;
            }
            Err(e) => {
                found.skipped.push(format!("{file}: {e}"));
                continue;
            }
            Ok(_) => {}
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                found.skipped.push(format!("{file}: {e}"));
                continue;
            }
        };
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text).replace("\r\n", "\n").trim().to_owned();
        let first = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
        let description: String = first.trim_start_matches('#').trim().chars().take(MAX_DESCRIPTION).collect();
        found.templates.push(Template { name: name.to_owned(), description, text });
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_of_a_project() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(list(tmp.path()).unwrap().templates.is_empty());
        let dir = tmp.path().join(FOLDER);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("review.md"), "\u{feff}\r\n# Review the changes\r\nOf $ARGUMENTS.\r\n").unwrap();
        std::fs::write(dir.join("a-b_1.md"), "Plain").unwrap();
        std::fs::write(dir.join("Bad Name.md"), "x").unwrap();
        std::fs::write(dir.join("notes.txt"), "not a template").unwrap();
        std::fs::write(dir.join("big.md"), "x".repeat(16 * 1024 + 1)).unwrap();
        std::fs::create_dir(dir.join("folder.md")).unwrap();
        let found = list(tmp.path()).unwrap();
        let names: Vec<_> = found.templates.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["a-b_1", "review"]);
        assert_eq!(found.templates[1].description, "Review the changes");
        assert_eq!(found.templates[1].text, "# Review the changes\nOf $ARGUMENTS.");
        assert_eq!(found.skipped.len(), 2, "{:?}", found.skipped);
        assert!(found.skipped.iter().any(|s| s.starts_with("Bad Name.md")) && found.skipped.iter().any(|s| s.starts_with("big.md")));
    }
}
