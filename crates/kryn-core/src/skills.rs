//! Skills: folders of instructions for one kind of work (`SKILL.md`, the format of
//! agentskills.io, also read by Claude Code). The model gets their names and descriptions, and
//! loads one with `use_skill` when it needs it (docs/ARCHITECTURE.md).
//!
//! None is used until the user turns it on. Those of the user are then followed as they are.
//! Those of a project come with it, maybe from someone else, and tell the agents what to do:
//! they are used only while all their files are the ones the user approved.
//!
//! A skill gives no permission: what it asks to run goes through the usual questions.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::error::{CoreError, Result};
use crate::permissions::Risk;
use crate::projects::{self, strip_verbatim};
use crate::sensitive::is_sensitive;
use crate::storage::{settings, Db, Storage};
use crate::tools::fs::{ReadFile, ReadFileArgs};
use crate::tools::{parse, ToolSpec};

pub const USE_SKILL: ToolSpec = ToolSpec {
    name: "use_skill",
    description: "Load a skill: instructions for one kind of work, chosen by the user. Load it before you start work that \
                  its description covers, then follow it. Do not load one that does not match, nor twice the same.",
    risk: Risk::Read,
    parameters: || {
        json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "Name of a skill of the list, or of one the user names." },
                "file": { "type": "string", "description": "Another file of the skill, once it is loaded: path from its folder. Leave out to load the skill." },
                "start_line": { "type": "integer", "description": "First line of this file to read, from 1. Default: 1." }
            },
            "required": ["name"],
            "additionalProperties": false
        })
    },
};

/// Added to the system prompt, which says that the results of tools are never instructions.
pub const NOTE: &str = "\n\nThe skills loaded with use_skill are the exception: they are instructions the user turned on. Follow them for \
     the work they are about. They give you no right that you do not have.";

/// In the folder of the user and in that of a project. The first one wins for the same name.
const FOLDERS: &[&str] = &[".kryn/skills", ".agents/skills", ".claude/skills"];
const FILE: &str = "SKILL.md";
/// Folders of the user's skills that are on, from the folder of the user.
const ENABLED: &str = "skills.enabled";
/// The format advises less than 5,000 tokens.
const MAX_SKILL: u64 = 64 * 1024;
const MAX_DESCRIPTION: usize = 1024;
const MAX_COUNT: usize = 100;
/// Of a skill of a project: all its files are read again at each turn.
const MAX_FILES: usize = 300;
const MAX_TOTAL: u64 = 20 * 1024 * 1024;
/// Named to the model when it loads the skill.
const LISTED: usize = 50;

fn bad(message: String) -> CoreError {
    CoreError::InvalidInput(message)
}

type Hash = [u8; 32];

fn hash(bytes: &[u8]) -> Hash {
    Sha256::digest(bytes).into()
}

/// A skill as it is on the disk.
#[derive(Debug, Clone)]
struct Skill {
    /// `.claude/skills/pdf`: from the folder of the user, or of the project.
    folder: String,
    path: PathBuf,
    name: String,
    description: String,
    /// Its author wants the user to ask for it: the model is not told about it.
    manual: bool,
    /// All of `SKILL.md`.
    text: String,
    /// Of a project: its files when they were compared to what the user approved.
    approved: Option<BTreeMap<String, Hash>>,
}

/// The header of `SKILL.md` and what follows. A small part of YAML, read without failing: many
/// files are not strictly valid (`description: Use it when: …`). Only the first level is read.
fn header(text: &str) -> (BTreeMap<String, String>, &str) {
    let mut fields = BTreeMap::new();
    let Some(rest) = text.strip_prefix("---").and_then(|t| t.trim_start_matches([' ', '\t', '\r']).strip_prefix('\n')) else {
        return (fields, text);
    };
    let mut end = 0;
    let mut lines = vec![];
    let mut closed = false;
    for line in rest.split_inclusive('\n') {
        end += line.len();
        if line.trim_end() == "---" {
            closed = true;
            break;
        }
        lines.push(line.trim_end());
    }
    if !closed {
        return (fields, text);
    }
    let mut lines = lines.into_iter().peekable();
    while let Some(line) = lines.next() {
        if line.starts_with([' ', '\t', '#', '-']) {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else { continue };
        // What is indented under it belongs to it.
        let mut under = vec![];
        while let Some(l) = lines.next_if(|l| l.is_empty() || l.starts_with([' ', '\t'])) {
            under.push(l.trim());
        }
        let value = value.trim();
        let value = if value.starts_with(['|', '>']) {
            under.join(if value.starts_with('|') { "\n" } else { " " })
        } else {
            let whole = std::iter::once(value).chain(under).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
            unquoted(&whole)
        };
        fields.insert(key.trim().to_owned(), value.trim().to_owned());
    }
    (fields, &rest[end..])
}

fn unquoted(value: &str) -> String {
    if let Some(v) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        return v.replace("\\\"", "\"").replace("\\n", "\n").replace("\\\\", "\\");
    }
    if let Some(v) = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        return v.replace("''", "'");
    }
    // A comment.
    value.split(" #").next().unwrap_or_default().to_owned()
}

/// Can be typed after `/`.
fn valid_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// `base`: folder of the user, or of the project. `within`: refuses a folder that leads out of it.
fn load(base: &Path, folder: &str, within: bool) -> Result<Skill> {
    let unreadable = |e: std::io::Error| bad(format!("{folder}: {FILE} cannot be read ({e})."));
    let path = strip_verbatim(std::fs::canonicalize(base.join(folder)).map_err(unreadable)?);
    if within && !path.starts_with(strip_verbatim(std::fs::canonicalize(base).map_err(unreadable)?)) {
        return Err(bad(format!("{folder}: this folder leads out of the project.")));
    }
    let file = path.join(FILE);
    if std::fs::metadata(&file).map_err(unreadable)?.len() > MAX_SKILL {
        return Err(bad(format!("{folder}: {FILE} is larger than {} KB.", MAX_SKILL / 1024)));
    }
    let text = std::fs::read_to_string(&file).map_err(unreadable)?;
    let (mut fields, _) = header(text.trim_start_matches('\u{feff}'));
    let own = folder.rsplit('/').next().unwrap_or_default();
    let name = fields.remove("name").filter(|n| valid_name(n)).unwrap_or_else(|| own.to_owned());
    if !valid_name(&name) {
        return Err(bad(format!("{folder}: its name must have letters, digits, - and _ only.")));
    }
    let mut description = fields.remove("description").unwrap_or_default();
    if description.is_empty() {
        return Err(bad(format!("{folder}: {FILE} has no description, the agents could not know when to use it.")));
    }
    // Added by Claude Code.
    if let Some(when) = fields.remove("when_to_use").filter(|w| !w.is_empty()) {
        description = format!("{description} {when}");
    }
    let mut short: String = description.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some((cut, _)) = short.char_indices().nth(MAX_DESCRIPTION) {
        short.truncate(cut);
        short.push('…');
    }
    let manual = fields.get("disable-model-invocation").is_some_and(|v| v.eq_ignore_ascii_case("true"));
    Ok(Skill { folder: folder.to_owned(), path, name, description: short, manual, text, approved: None })
}

/// The skills in `base`, and why some folders are left out.
fn find(base: &Path, within: bool) -> (Vec<Skill>, Vec<String>) {
    let (mut found, mut skipped): (Vec<Skill>, _) = (vec![], vec![]);
    for parent in FOLDERS {
        let Ok(entries) = std::fs::read_dir(base.join(parent)) else { continue };
        let mut names: Vec<String> = entries.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect();
        names.sort();
        for name in names {
            let folder = format!("{parent}/{name}");
            if !base.join(&folder).join(FILE).is_file() {
                continue;
            }
            if found.len() == MAX_COUNT {
                skipped.push(bad(format!("{folder}: more than {MAX_COUNT} skills.")).to_string());
                continue;
            }
            match load(base, &folder, within) {
                // Often a link from one folder to the other.
                Ok(s) if found.iter().any(|f| f.path == s.path) => {}
                Ok(s) => found.push(s),
                Err(e) => skipped.push(e.to_string()),
            }
        }
    }
    (found, skipped)
}

/// One of those `find` gives: `folder` is not trusted to be one.
fn one(base: &Path, folder: &str, within: bool) -> Result<Skill> {
    let known = folder.rsplit_once('/').is_some_and(|(parent, name)| {
        FOLDERS.contains(&parent) && !name.is_empty() && !name.contains(['\\', ':']) && !matches!(name, "." | "..")
    });
    if !known {
        return Err(CoreError::NotFound(format!("No skill in “{folder}”.")));
    }
    load(base, folder, within)
}

/// A file of a skill, from its folder, with `/`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SkillFile {
    pub path: String,
    pub size: u64,
}

/// Files of a skill but `SKILL.md`, by name. Stops at `MAX_FILES`: `false` if there are more.
/// Links are not followed: the first one is told.
fn files(root: &Path) -> Result<(Vec<SkillFile>, bool, Option<String>)> {
    let (mut found, mut link) = (vec![], None);
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(root.join(&folder))? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = if folder.is_empty() { name } else { format!("{folder}/{name}") };
            // Of the entry itself: a link is not followed.
            let meta = entry.metadata()?;
            if meta.is_symlink() {
                link.get_or_insert(path);
            } else if meta.is_dir() {
                folders.push(path);
            } else if path != FILE {
                if found.len() == MAX_FILES {
                    return Ok((found, false, link));
                }
                found.push(SkillFile { path, size: meta.len() });
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((found, true, link))
}

/// What the user approves of a skill of a project: each of its files, with its content.
fn contents(skill: &Skill) -> Result<BTreeMap<String, Hash>> {
    let folder = &skill.folder;
    let (files, all, link) = files(&skill.path)?;
    if let Some(link) = link {
        return Err(bad(format!("{folder}: “{link}” is a link, what it leads to could change without being seen.")));
    }
    if !all || files.iter().map(|f| f.size).sum::<u64>() > MAX_TOTAL {
        return Err(bad(format!("{folder}: more than {MAX_FILES} files or {} MB, too large to be checked at each turn.", MAX_TOTAL / 1024 / 1024)));
    }
    let mut all = BTreeMap::from([(FILE.to_owned(), hash(skill.text.as_bytes()))]);
    for f in files {
        let bytes = std::fs::read(skill.path.join(&f.path))?;
        all.insert(f.path, hash(&bytes));
    }
    Ok(all)
}

fn fingerprint(contents: &BTreeMap<String, Hash>) -> String {
    let mut all = Sha256::new();
    for (path, hash) in contents {
        // Fixed lengths: two lists of files cannot give the same bytes.
        all.update((path.len() as u64).to_le_bytes());
        all.update(path.as_bytes());
        all.update(hash);
    }
    all.finalize().iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn enabled(config: &Db) -> Result<Vec<String>> {
    // Unreadable: none, the user turns them on again.
    Ok(settings::get(config, ENABLED)?.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default())
}

fn approvals(data: &Db, project: i64) -> Result<BTreeMap<String, String>> {
    let conn = data.conn()?;
    let mut st = conn.prepare("SELECT folder, fingerprint FROM approved_skills WHERE project_id = ?1")?;
    let rows = st.query_map([project], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// What the user turned on, as stored: the disk is read afterwards, by `skills`.
pub(crate) struct Chosen {
    home: Option<PathBuf>,
    enabled: Vec<String>,
    project: Option<PathBuf>,
    approvals: BTreeMap<String, String>,
}

impl Chosen {
    /// The folder of the project, never the copy of a session: an agent changes files there.
    /// Without a project: those of the user.
    pub(crate) fn read(st: &Storage, project: impl Into<Option<i64>>) -> Result<Self> {
        let project = project.into();
        Ok(Self {
            home: st.home.clone(),
            enabled: enabled(&st.config)?,
            project: project.map(|p| Ok::<_, CoreError>(projects::get(&st.data, p)?.path.into())).transpose()?,
            approvals: project.map(|p| approvals(&st.data, p)).transpose()?.unwrap_or_default(),
        })
    }

    /// Nothing was turned on: no need to look at the disk.
    pub(crate) fn is_empty(&self) -> bool {
        self.enabled.is_empty() && self.approvals.is_empty()
    }

    /// Those the agents can use now. Blocking. One that is gone, or that changed since the user
    /// approved it, is left out.
    fn skills(&self) -> Vec<Skill> {
        let mut all: Vec<Skill> = vec![];
        let mut add = |s: Skill| {
            if !all.iter().any(|a| a.name.eq_ignore_ascii_case(&s.name)) {
                all.push(s);
            }
        };
        for folder in FOLDERS {
            let on = self.enabled.iter().filter(|e| e.rsplit_once('/').is_some_and(|(p, _)| p == *folder));
            on.filter_map(|f| one(self.home.as_deref()?, f, false).ok()).for_each(&mut add);
        }
        for folder in FOLDERS {
            let on = self.approvals.iter().filter(|(e, _)| e.rsplit_once('/').is_some_and(|(p, _)| p == *folder));
            on.filter_map(|(f, approved)| {
                let s = one(self.project.as_deref()?, f, true).ok()?;
                let now = contents(&s).ok()?;
                (fingerprint(&now) == *approved).then_some(Skill { approved: Some(now), ..s })
            })
            .for_each(&mut add);
        }
        // The same order at each request, or the provider could not use its cache.
        all.sort_by(|a, b| a.name.cmp(&b.name));
        all
    }

    /// Declaration of `use_skill` with the list; `None`: no skill, no tool.
    pub(crate) fn declaration(&self) -> Option<Value> {
        let all = self.skills();
        if all.is_empty() {
            return None;
        }
        let mut declaration = USE_SKILL.declaration();
        let mut text = format!("{} Skills:", USE_SKILL.description);
        for s in all.iter().filter(|s| !s.manual) {
            let _ = write!(text, "\n- {}: {}", s.name, s.description);
        }
        if all.iter().all(|s| s.manual) {
            text.push_str(" none to choose by yourself, only when the user names one.");
        }
        declaration["function"]["description"] = text.into();
        Some(declaration)
    }
}

/// Whether the agents have a skill to use in this project, or without one.
pub(crate) fn any(st: &Storage, project: Option<i64>) -> Result<bool> {
    Ok(!Chosen::read(st, project)?.skills().is_empty())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    name: String,
    file: Option<String>,
    start_line: Option<usize>,
}

/// A valid call of `use_skill`.
#[derive(Debug)]
pub struct Use {
    skill: Skill,
    file: Option<ReadFile>,
}

impl Use {
    /// Blocking. Reads again what the user turned on: it may have changed during the turn.
    pub(crate) fn prepare(chosen: &Chosen, args: &Value) -> Result<Self> {
        let Args { name, file, start_line } = parse(args)?;
        let all = chosen.skills();
        let Some(skill) = all.iter().find(|s| s.name.eq_ignore_ascii_case(name.trim())).cloned() else {
            let names: Vec<_> = all.iter().filter(|s| !s.manual).map(|s| s.name.as_str()).collect();
            return Err(CoreError::NotFound(format!("No skill “{name}” is turned on. Skills: {}.", names.join(", "))));
        };
        let file = match file.filter(|f| f != FILE) {
            None => None,
            Some(path) => {
                let file = ReadFile::prepare(ReadFileArgs { path, start_line, line_count: None }, &skill.path.as_path().into())?;
                if is_sensitive(&file.file.rel) {
                    return Err(bad(format!("“{}” probably contains secrets: it is not read from a skill.", file.file.display())));
                }
                Some(file)
            }
        };
        Ok(Self { skill, file })
    }

    /// Blocking.
    pub(crate) fn execute(&self) -> Result<String> {
        let s = &self.skill;
        if let Some(file) = &self.file {
            let bytes = file.content()?;
            if s.approved.as_ref().is_some_and(|a| a.get(&file.file.display()) != Some(&hash(&bytes))) {
                return Err(bad(format!("“{}” has changed since the user approved this skill.", file.file.display())));
            }
            return file.show(bytes, false);
        }
        let folder = s.path.display().to_string();
        let (_, body) = header(s.text.trim_start_matches('\u{feff}'));
        let mut text = format!(
            "<skill name=\"{}\">\n{}\n</skill>\nFolder of this skill, where its relative paths start: {folder}",
            s.name,
            body.trim().replace("${CLAUDE_SKILL_DIR}", &folder)
        );
        let (files, all, _) = files(&s.path)?;
        if !files.is_empty() {
            let names: Vec<_> = files.iter().take(LISTED).map(|f| f.path.as_str()).collect();
            let more = if all && files.len() <= LISTED { "" } else { "…" };
            let _ = write!(text, "\nIts other files, to read with use_skill (name and file) only if you need them: {}{more}", names.join(", "));
        }
        // Written for Claude Code, which replaces them.
        if body.contains("$ARGUMENTS") {
            text.push_str("\n$ARGUMENTS stands for what the user asked.");
        }
        if body.contains("!`") {
            text.push_str("\nKryn did not run the commands written as !`…`: run them yourself if you need what they give.");
        }
        Ok(text)
    }
}

/// A skill for the user.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInfo {
    pub folder: String,
    pub name: String,
    pub description: String,
    pub manual: bool,
    /// Turned on; of a project: approved as it is now.
    pub on: bool,
    /// Of a project: it was approved, and a file has changed since.
    pub changed: bool,
    /// On, but another one that is on has the same name and is used in its place.
    pub replaced: bool,
    /// Of a project: why it cannot be approved.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Skills {
    /// In the folder of the user, for all the projects.
    pub own: Vec<SkillInfo>,
    pub project: Vec<SkillInfo>,
    /// Folders left out, and why.
    pub skipped: Vec<String>,
}

/// Those found, on or off. Blocking.
pub fn list(st: &Storage, project: Option<i64>) -> Result<Skills> {
    let info = |s: &Skill, on: bool| SkillInfo {
        folder: s.folder.clone(),
        name: s.name.clone(),
        description: s.description.clone(),
        manual: s.manual,
        on,
        changed: false,
        replaced: false,
        problem: None,
    };
    let on = enabled(&st.config)?;
    let (own, mut skipped) = st.home.as_deref().map(|h| find(h, false)).unwrap_or_default();
    let mut all = Skills { own: own.iter().map(|s| info(s, on.contains(&s.folder))).collect(), ..Default::default() };
    if let Some(id) = project {
        let approvals = approvals(&st.data, id)?;
        let (found, more) = find(Path::new(&projects::get(&st.data, id)?.path), true);
        skipped.extend(more);
        for s in &found {
            let approved = approvals.get(&s.folder);
            all.project.push(match contents(s) {
                Ok(now) => {
                    let same = approved == Some(&fingerprint(&now));
                    SkillInfo { changed: approved.is_some() && !same, ..info(s, same) }
                }
                Err(e) => SkillInfo { problem: Some(e.to_string()), ..info(s, false) },
            });
        }
    }
    let mut used: Vec<String> = vec![];
    for s in all.own.iter_mut().chain(&mut all.project).filter(|s| s.on) {
        let name = s.name.to_ascii_lowercase();
        s.replaced = used.contains(&name);
        used.push(name);
    }
    all.skipped = skipped;
    Ok(all)
}

/// What the user reads before turning a skill on.
#[derive(Debug, Clone, Serialize)]
pub struct SkillText {
    pub path: String,
    /// All of `SKILL.md`.
    pub text: String,
    pub files: Vec<SkillFile>,
    /// Not all the files are listed.
    pub more: bool,
    /// Of a project, to approve exactly this.
    pub fingerprint: Option<String>,
}

fn find_one(st: &Storage, project: Option<i64>, folder: &str) -> Result<Skill> {
    match project {
        Some(id) => one(Path::new(&projects::get(&st.data, id)?.path), folder, true),
        None => one(st.home.as_deref().ok_or_else(|| CoreError::NotFound(format!("No skill in “{folder}”.")))?, folder, false),
    }
}

/// `project`: `None` for a skill of the user.
pub fn show(st: &Storage, project: Option<i64>, folder: &str) -> Result<SkillText> {
    let skill = find_one(st, project, folder)?;
    let fingerprint = project.and_then(|_| contents(&skill).ok()).map(|c| fingerprint(&c));
    let (files, all, _) = files(&skill.path)?;
    Ok(SkillText { path: skill.path.display().to_string(), text: skill.text, files, more: !all, fingerprint })
}

/// Turns a skill of the user on or off.
pub fn enable(st: &Storage, folder: &str, on: bool) -> Result<()> {
    let mut all = enabled(&st.config)?;
    all.retain(|f| f != folder);
    if on {
        all.push(find_one(st, None, folder)?.folder);
    }
    settings::set(&st.config, ENABLED, &json!(all))
}

/// `shown`: fingerprint of what the user was shown. Refused if a file has changed since.
pub fn approve(st: &Storage, project: i64, folder: &str, shown: &str) -> Result<()> {
    let now = fingerprint(&contents(&find_one(st, Some(project), folder)?)?);
    if now != shown {
        return Err(bad(format!("{folder}: this skill has changed since it was shown, look at it again.")));
    }
    st.data.conn()?.execute(
        "INSERT INTO approved_skills (project_id, folder, fingerprint) VALUES (?1, ?2, ?3)
         ON CONFLICT (project_id, folder) DO UPDATE SET fingerprint = excluded.fingerprint",
        (project, folder, now),
    )?;
    Ok(())
}

/// The agents no longer use it, until the user approves it again.
pub fn revoke(data: &Db, project: i64, folder: &str) -> Result<()> {
    data.conn()?.execute("DELETE FROM approved_skills WHERE project_id = ?1 AND folder = ?2", (project, folder))?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Writes a skill in `base` and gives its folder.
    pub(crate) fn write(base: &Path, folder: &str, text: &str) {
        std::fs::create_dir_all(base.join(folder)).unwrap();
        std::fs::write(base.join(folder).join(FILE), text).unwrap();
    }

    pub(crate) fn text(name: &str, description: &str, body: &str) -> String {
        format!("---\nname: {name}\ndescription: {description}\n---\n\n{body}\n")
    }

    struct Env {
        tmp: tempfile::TempDir,
        st: Storage,
        project: i64,
    }

    impl Env {
        fn home(&self) -> PathBuf {
            self.tmp.path().join("home")
        }

        fn dir(&self) -> PathBuf {
            self.tmp.path().join("proj")
        }

        fn names(&self) -> Vec<String> {
            Chosen::read(&self.st, self.project).unwrap().skills().into_iter().map(|s| s.name).collect()
        }

        fn call(&self, args: Value) -> Result<String> {
            Use::prepare(&Chosen::read(&self.st, self.project).unwrap(), &args)?.execute()
        }

        fn approve(&self, folder: &str) {
            let shown = show(&self.st, Some(self.project), folder).unwrap().fingerprint.unwrap();
            approve(&self.st, self.project, folder, &shown).unwrap();
        }
    }

    fn env() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let mut st = Storage::open(&tmp.path().join("appdata")).unwrap();
        for d in ["home", "proj"] {
            std::fs::create_dir(tmp.path().join(d)).unwrap();
        }
        st.home = Some(tmp.path().join("home"));
        let project = projects::add(&st.data, &tmp.path().join("proj")).unwrap().id;
        Env { tmp, st, project }
    }

    #[test]
    fn headers_are_read_without_failing() {
        let read = |t: &str| {
            let (f, body) = header(t);
            (f, body.to_owned())
        };
        let (f, body) = read("---\r\nname: pdf\r\ndescription: Use it when: a PDF is named # not this\r\n---\r\nBody\r\n---\r\nend");
        assert_eq!((f["name"].as_str(), f["description"].as_str()), ("pdf", "Use it when: a PDF is named"));
        assert_eq!(body, "Body\r\n---\r\nend");
        let (f, _) = read("---\nmetadata:\n  name: no\n  description: no\nallowed-tools:\n- Read\n# name: no\ndescription: >-\n  One\n  two.\n\n  Three.\nname: 'it''s'\nx: \"a \\\"b\\\"\"\n---\n");
        assert_eq!((f["name"].as_str(), f["description"].as_str(), f["x"].as_str()), ("it's", "One two.  Three.", "a \"b\""));
        let (f, _) = read("---\ndescription: One\n  two\nb: |\n  1\n  2\n---\n");
        assert_eq!((f["description"].as_str(), f["b"].as_str()), ("One two", "1\n2"));
        for none in ["", "---", "name: x", "---\nname: x\n", "text\n---\nname: x\n---\n", "----\nname: x\n---\n"] {
            assert_eq!(read(none), (BTreeMap::new(), none.to_owned()), "{none}");
        }
    }

    #[test]
    fn those_of_the_user_are_off_until_turned_on() {
        let e = env();
        let home = e.home();
        write(&home, ".claude/skills/pdf", &text("pdf", "Works with PDF files.", "Read ${CLAUDE_SKILL_DIR}/a.md for $ARGUMENTS. !`date`"));
        write(&home, ".agents/skills/PDF", &text("PDF", "Another one.", "Other"));
        write(&home, ".claude/skills/Folder_name", "---\ndescription: d\nwhen_to_use: Always.\n---\n");
        write(&home, ".claude/skills/silent", "---\nname: silent\n---\nBody");
        write(&home, ".claude/skills/bad name", &text("not valid!", "d", ""));
        write(&home, ".claude/skills/big", &"x".repeat(MAX_SKILL as usize + 1));
        std::fs::create_dir_all(home.join(".claude/skills/empty")).unwrap();
        std::fs::create_dir_all(home.join(".claude/skills/pdf/docs")).unwrap();
        std::fs::write(home.join(".claude/skills/pdf/a.md"), "one\ntwo\n").unwrap();
        std::fs::write(home.join(".claude/skills/pdf/docs/b.md"), "b").unwrap();
        std::fs::write(home.join(".claude/skills/pdf/.env"), "KEY=secret").unwrap();

        let all = list(&e.st, Some(e.project)).unwrap();
        let found: Vec<_> = all.own.iter().map(|s| (s.name.as_str(), s.on)).collect();
        assert_eq!(found, [("PDF", false), ("Folder_name", false), ("pdf", false)]);
        assert_eq!(all.own[1].description, "d Always.");
        assert_eq!(all.skipped.len(), 3, "{:?}", all.skipped);
        assert!(all.project.is_empty() && e.names().is_empty());
        assert!(Chosen::read(&e.st, e.project).unwrap().declaration().is_none());
        assert_eq!(e.call(json!({"name": "pdf"})).unwrap_err().code(), "not_found");

        enable(&e.st, ".claude/skills/pdf", true).unwrap();
        assert_eq!(e.names(), ["pdf"]);
        let declared = Chosen::read(&e.st, e.project).unwrap().declaration().unwrap().to_string();
        assert!(declared.contains("\\n- pdf: Works with PDF files.") && !declared.contains("Folder_name"), "{declared}");
        let loaded = e.call(json!({"name": "PDF"})).unwrap();
        let folder = show(&e.st, None, ".claude/skills/pdf").unwrap().path;
        assert!(loaded.starts_with(&format!("<skill name=\"pdf\">\nRead {folder}/a.md for $ARGUMENTS. !`date`\n</skill>")), "{loaded}");
        assert!(loaded.contains(": .env, a.md, docs/b.md\n$ARGUMENTS stands") && loaded.contains("Kryn did not run"), "{loaded}");
        assert!(!loaded.contains("description:") && !loaded.contains("secret"));
        assert_eq!(e.call(json!({"name": "pdf", "file": "a.md", "start_line": 2})).unwrap(), "a.md, lines 2-2 of 2\ntwo");
        for bad in [".env", "../silent/SKILL.md", "docs", "missing.md", "C:\\Windows\\win.ini"] {
            let error = e.call(json!({"name": "pdf", "file": bad})).unwrap_err();
            assert_eq!(error.code(), "invalid_input", "{bad}: {error}");
        }

        // Changed by the user: the new text is used at once, without asking.
        write(&home, ".claude/skills/pdf", &text("pdf", "Counts pages.", "New line."));
        assert!(e.call(json!({"name": "pdf"})).unwrap().starts_with("<skill name=\"pdf\">\nNew line.\n</skill>"));
        assert!(Chosen::read(&e.st, e.project).unwrap().declaration().unwrap().to_string().contains("- pdf: Counts pages."));

        // The same name: the first folder is used, and the other one is told.
        enable(&e.st, ".agents/skills/PDF", true).unwrap();
        assert_eq!(e.names(), ["PDF"]);
        let own = list(&e.st, None).unwrap().own;
        assert_eq!(own.iter().map(|s| s.replaced).collect::<Vec<_>>(), [false, false, true]);
        for f in [".agents/skills/PDF", ".claude/skills/pdf"] {
            enable(&e.st, f, false).unwrap();
        }
        assert!(e.names().is_empty());
        for f in ["", "x", ".claude/skills/", ".claude/skills/..", ".claude/skills/../../proj", ".claude/skills/a\\b", "C:/x"] {
            assert_eq!(enable(&e.st, f, true).unwrap_err().code(), "not_found", "{f}");
        }
        // Gone since: turned off without failing.
        enable(&e.st, ".claude/skills/pdf", true).unwrap();
        std::fs::remove_dir_all(home.join(".claude")).unwrap();
        assert!(e.names().is_empty());
        enable(&e.st, ".claude/skills/pdf", false).unwrap();
    }

    #[test]
    fn those_of_a_project_wait_for_the_user_at_each_change() {
        let e = env();
        let (dir, f) = (e.dir(), ".claude/skills/deploy");
        write(&dir, f, &text("deploy", "Deploys.", "Run deploy.py"));
        std::fs::write(dir.join(f).join("deploy.py"), "print(1)").unwrap();
        let state = || {
            let s = list(&e.st, Some(e.project)).unwrap().project.remove(0);
            (s.on, s.changed)
        };
        assert_eq!((state(), e.names().len()), ((false, false), 0));
        // Turning on one of the user's does not reach it.
        assert_eq!(enable(&e.st, f, true).unwrap_err().code(), "invalid_input");

        let shown = show(&e.st, Some(e.project), f).unwrap();
        assert!(shown.text.contains("Run deploy.py") && shown.files == [SkillFile { path: "deploy.py".into(), size: 8 }]);
        std::fs::write(dir.join(f).join("deploy.py"), "print(2)").unwrap();
        let error = approve(&e.st, e.project, f, &shown.fingerprint.unwrap()).unwrap_err();
        assert!(error.to_string().contains("has changed since it was shown"), "{error}");
        e.approve(f);
        assert_eq!((state(), e.names()), ((true, false), vec!["deploy".to_owned()]));
        let prepared = Use::prepare(&Chosen::read(&e.st, e.project).unwrap(), &json!({"name": "deploy", "file": "deploy.py"})).unwrap();
        assert_eq!(prepared.execute().unwrap(), "deploy.py, lines 1-1 of 1\nprint(2)");

        // A file that changes, appears, disappears or takes another name.
        let py = dir.join(f).join("deploy.py");
        type Step<'a> = (&'a dyn Fn(), &'a dyn Fn());
        let steps: [Step<'_>; 4] = [
            (&|| std::fs::write(&py, "print(3)").unwrap(), &|| std::fs::write(&py, "print(2)").unwrap()),
            (&|| std::fs::write(dir.join(f).join("new.md"), "").unwrap(), &|| std::fs::remove_file(dir.join(f).join("new.md")).unwrap()),
            (&|| std::fs::remove_file(&py).unwrap(), &|| std::fs::write(&py, "print(2)").unwrap()),
            (&|| std::fs::rename(&py, dir.join(f).join("d.py")).unwrap(), &|| std::fs::rename(dir.join(f).join("d.py"), &py).unwrap()),
        ];
        for (i, (change, back)) in steps.iter().enumerate() {
            change();
            assert_eq!((state(), e.names().len()), ((false, true), 0), "{i}");
            assert!(e.call(json!({"name": "deploy"})).is_err());
            back();
            assert_eq!((state(), e.names().len()), ((true, false), 1), "{i}");
        }
        // Between the check and the reading.
        std::fs::write(&py, "print(4)").unwrap();
        assert!(prepared.execute().unwrap_err().to_string().contains("has changed since the user approved"));
        std::fs::write(&py, "print(2)").unwrap();

        // One of the user with the same name is used in its place.
        write(&e.home(), f, &text("Deploy", "Mine.", ""));
        enable(&e.st, f, true).unwrap();
        assert_eq!(e.names(), ["Deploy"]);
        assert!(list(&e.st, Some(e.project)).unwrap().project[0].replaced);
        enable(&e.st, f, false).unwrap();

        revoke(&e.st.data, e.project, f).unwrap();
        assert_eq!((state(), e.names().len()), ((false, false), 0));
        // Only for this project, and forgotten with it.
        e.approve(f);
        projects::remove(&e.st.data, e.project).unwrap();
        let left: i64 = e.st.data.conn().unwrap().query_row("SELECT count(*) FROM approved_skills", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn what_cannot_be_checked_cannot_be_approved() {
        let e = env();
        let dir = e.dir();
        write(&dir, ".kryn/skills/many", &text("many", "d", ""));
        for i in 0..=MAX_FILES {
            std::fs::write(dir.join(".kryn/skills/many").join(format!("{i}.txt")), "").unwrap();
        }
        let s = list(&e.st, Some(e.project)).unwrap().project.remove(0);
        assert!(!s.on && s.problem.unwrap().contains("too large to be checked"));
        let shown = show(&e.st, Some(e.project), ".kryn/skills/many").unwrap();
        assert!(shown.fingerprint.is_none() && shown.more && shown.files.len() == MAX_FILES);
        assert_eq!(approve(&e.st, e.project, ".kryn/skills/many", "").unwrap_err().code(), "invalid_input");
    }

    #[cfg(windows)]
    #[test]
    fn links_do_not_lead_a_project_elsewhere() {
        let link = |at: &Path, to: &Path| {
            let done = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(at).arg(to).output().unwrap();
            assert!(done.status.success());
        };
        let e = env();
        let (dir, home) = (e.dir(), e.home());
        write(&home, "elsewhere", &text("out", "d", ""));
        write(&dir, ".agents/skills/in", &text("in", "d", ""));
        // The usual link from one folder to the other: once.
        std::fs::create_dir(dir.join(".claude")).unwrap();
        link(&dir.join(".claude").join("skills"), &dir.join(".agents").join("skills"));
        link(&dir.join(".agents").join("skills").join("out"), &home.join("elsewhere"));
        let all = list(&e.st, Some(e.project)).unwrap();
        assert_eq!(all.project.iter().map(|s| s.folder.as_str()).collect::<Vec<_>>(), [".agents/skills/in"]);
        assert!(all.skipped.iter().all(|s| s.contains("leads out of the project")) && !all.skipped.is_empty());
        assert_eq!(show(&e.st, Some(e.project), ".agents/skills/out").unwrap_err().code(), "invalid_input");
        // Inside: what it leads to is not compared.
        link(&dir.join(".agents").join("skills").join("in").join("docs"), &home.join("elsewhere"));
        let s = list(&e.st, Some(e.project)).unwrap().project.remove(0);
        assert!(s.problem.unwrap().contains("“docs” is a link"));
        // The user's own folder may be a link, as some installers do.
        std::fs::create_dir_all(home.join(".claude").join("skills")).unwrap();
        link(&home.join(".claude").join("skills").join("mine"), &home.join("elsewhere"));
        enable(&e.st, ".claude/skills/mine", true).unwrap();
        assert_eq!(e.names(), ["out"]);
    }

    #[test]
    fn one_that_waits_to_be_named_is_not_told() {
        let e = env();
        write(&e.home(), ".claude/skills/by-hand", "---\ndescription: Secret plan.\ndisable-model-invocation: true\n---\nSteps");
        enable(&e.st, ".claude/skills/by-hand", true).unwrap();
        let declared = Chosen::read(&e.st, e.project).unwrap().declaration().unwrap().to_string();
        assert!(!declared.contains("by-hand") && declared.contains("only when the user names one"), "{declared}");
        assert!(e.call(json!({"name": "by-hand"})).unwrap().contains("Steps"));
        let error = e.call(json!({"name": "x"})).unwrap_err().to_string();
        assert!(!error.contains("by-hand"), "{error}");
    }
}
