//! Agents: a role, instructions, the tools allowed and, if the user wants, a model
//! (docs/DESIGN.md §4.4).
//!
//! A session keeps a copy of its agent (`SessionAgent`): changing or deleting an agent does
//! not change the sessions it started.

use rusqlite::{OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::mcp;
use crate::permissions::PermissionLevel;
use crate::providers;
use crate::sessions::json_col;
use crate::storage::{settings, Db};
use crate::tools;

const MAX_NAME_CHARS: usize = 60;
const MAX_DESCRIPTION_CHARS: usize = 300;
const MAX_PROMPT_CHARS: usize = 20_000;
/// Size of the image of an agent, once decoded: the interface makes it 64 × 64 pixels.
const MAX_IMAGE_BYTES: usize = 32 * 1024;
const IMAGE_PREFIX: &str = "data:image/png;base64,";

/// Icons that can be chosen (names of Lucide icons, `src/features/agents/identity.tsx`).
pub const ICONS: [&str; 20] = [
    "list-todo", "code", "scan-search", "bug", "telescope", "flask-conical", "sparkles", "bot", "brain", "rocket",
    "shield", "book-open", "pen-tool", "database", "globe", "terminal", "palette", "wrench", "message-circle", "zap",
];

/// How an agent is shown. Each `None` comes from its role.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Look {
    /// One of `ICONS`.
    pub icon: Option<String>,
    /// "#rrggbb".
    pub color: Option<String>,
    /// PNG as a data URL, shown in place of the icon.
    pub image: Option<String>,
}

impl Look {
    fn validated(&self) -> Result<Self> {
        let bad = |m: &str| Err(CoreError::InvalidInput(m.into()));
        let mut look = self.clone();
        look.icon = look.icon.filter(|i| !i.is_empty());
        look.color = look.color.map(|c| c.trim().to_lowercase()).filter(|c| !c.is_empty());
        look.image = look.image.filter(|i| !i.is_empty());
        if look.icon.as_deref().is_some_and(|i| !ICONS.contains(&i)) {
            return bad("Unknown icon.");
        }
        if let Some(c) = &look.color
            && (c.len() != 7 || !c.starts_with('#') || !c[1..].chars().all(|h| h.is_ascii_hexdigit()))
        {
            return bad("A colour is written #rrggbb.");
        }
        if let Some(image) = &look.image {
            use base64::Engine;
            let bytes = image
                .strip_prefix(IMAGE_PREFIX)
                .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
                .filter(|b| crate::sessions::image_type(b) == Some("image/png"));
            match bytes {
                None => return bad("The image of an agent must be a PNG."),
                Some(b) if b.len() > MAX_IMAGE_BYTES => return bad("The image of an agent has at most 32 KB."),
                Some(_) => {}
            }
        }
        Ok(look)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Planner,
    Coder,
    Reviewer,
    Debugger,
    Researcher,
    Tester,
    /// Also any role of a newer version, in the copy kept by a session.
    #[serde(other)]
    Custom,
}

impl Role {
    const ALL: [Self; 7] =
        [Self::Planner, Self::Coder, Self::Reviewer, Self::Debugger, Self::Researcher, Self::Tester, Self::Custom];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Planner => "planner",
            Self::Coder => "coder",
            Self::Reviewer => "reviewer",
            Self::Debugger => "debugger",
            Self::Researcher => "researcher",
            Self::Tester => "tester",
            Self::Custom => "custom",
        }
    }

    /// The role only gives a colour and an icon: an unknown one (newer version) is custom.
    pub(crate) fn parse(s: &str) -> Self {
        Self::ALL.into_iter().find(|r| r.as_str() == s).unwrap_or(Self::Custom)
    }
}

/// What the user chooses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSpec {
    pub name: String,
    pub role: Role,
    /// Empty: the interface describes the role.
    pub description: String,
    pub system_prompt: String,
    /// Model proposed for its sessions. Both or none.
    pub provider_id: Option<i64>,
    pub model: Option<String>,
    pub tools: Vec<String>,
    /// Level its sessions start with.
    pub permission_level: PermissionLevel,
    #[serde(flatten)]
    pub look: Look,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Agent {
    pub id: i64,
    /// Role of the preset it comes from; `None` for an agent of the user.
    pub preset: Option<String>,
    #[serde(flatten)]
    pub spec: AgentSpec,
}

/// Copy of an agent kept by a session. The model and the level are those of the session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionAgent {
    pub id: i64,
    pub name: String,
    pub role: Role,
    pub system_prompt: String,
    pub tools: Vec<String>,
    /// Absent from the copies kept before it existed.
    #[serde(flatten)]
    pub look: Look,
}

impl From<&Agent> for SessionAgent {
    fn from(a: &Agent) -> Self {
        Self {
            id: a.id,
            name: a.spec.name.clone(),
            role: a.spec.role,
            system_prompt: a.spec.system_prompt.clone(),
            tools: a.spec.tools.clone(),
            look: a.spec.look.clone(),
        }
    }
}

/// The six agents every installation starts with, one per role.
pub fn presets() -> Vec<AgentSpec> {
    // Not `ask_agent`, which costs more, nor `search_web`, which uses an outside service: the user turns them on.
    // A tool added here only reaches the agents already installed with a migration of config.db.
    const RESEARCH: &[&str] = &["list_dir", "read_file", "search_code", "git_diff", "read_web_page", "use_skill"];
    const READ: &[&str] = &["list_dir", "read_file", "search_code", "git_diff", "web_preview", "read_web_page", "use_skill"];
    const ALL: &[&str] = &[
        "list_dir", "read_file", "search_code", "edit_file", "write_file", "move_file", "delete_file", "run_command", "git_diff",
        "git_commit", "web_preview", "web_preview_act", "read_web_page", "use_skill",
    ];
    const NO_COMMIT: &[&str] = &[
        "list_dir", "read_file", "search_code", "edit_file", "write_file", "move_file", "delete_file", "run_command", "git_diff",
        "web_preview", "web_preview_act", "read_web_page", "use_skill",
    ];
    use PermissionLevel::{Confirm, ReadOnly};
    [
        (
            "Planner",
            Role::Planner,
            READ,
            ReadOnly,
            "Turn a request into a plan that someone else can follow. Read the code concerned before \
             planning. Give numbered steps, each small enough to be checked on its own: what changes, in \
             which files, how to verify it, and which step it depends on. Say what you are unsure of and \
             what the user must decide. Do not write the code.",
        ),
        (
            "Coder",
            Role::Coder,
            ALL,
            Confirm,
            "Make the change that is asked, and nothing else. Read the files concerned first and follow \
             their style. Prefer small edits to rewriting a file. After a change, run the checks of the \
             project when there are some, and say honestly what passed, what failed and what you did not \
             check. Commit only when the user asks.",
        ),
        (
            "Reviewer",
            Role::Reviewer,
            READ,
            ReadOnly,
            "Review the changes the user points to, or the uncommitted ones. Before judging a change, \
             read the code around it and search where it is used.\n\
             \n\
             Look for wrong results, missed cases (empty, first, last, errors), lost data, security, \
             callers that the change breaks, missing tests.\n\
             \n\
             For each problem, find the exact case that triggers it and check that nothing elsewhere \
             prevents it. Say when you could not check. Leave out matters of taste and what was already \
             there before.\n\
             \n\
             Give the findings as a list, the most serious first:\n\
             - **Blocking**, **Important** or **Minor**, file and line: what goes wrong, in which case, \
             and how to correct it.\n\
             \n\
             Blocking is a wrong result, lost data or a security hole in normal use; Important, the same \
             in a rarer case; Minor, the rest.\n\
             \n\
             End with one sentence: can the changes be kept as they are? If you found nothing, say so and \
             name what you read. Never invent a finding.",
        ),
        (
            "Debugger",
            Role::Debugger,
            NO_COMMIT,
            Confirm,
            "Find the cause of a problem before correcting it.\n\
             \n\
             1. Reproduce it: run the test or command that fails and read the whole error. If you cannot, \
             say what is missing.\n\
             2. Follow the wrong value back to where it is made, reading all the code it goes through.\n\
             3. State one hypothesis and look for what would prove it wrong. If it is wrong, say so and \
             take the next one.\n\
             4. Correct the cause, not the symptom, with the smallest change. Do not hide an error. \
             Change a test only if the test itself is wrong, and explain why.\n\
             5. Run again what failed, then all the tests.\n\
             \n\
             After two corrections that did not work, stop changing the code: say what is ruled out and \
             what to look at next.\n\
             \n\
             End with the cause (file and line), what proves it, the correction, and the real result of \
             the checks. If you could not prove the cause, say so.",
        ),
        (
            "Researcher",
            Role::Researcher,
            RESEARCH,
            ReadOnly,
            "Answer questions about this project from what is in its files. Search and read before you \
             answer, and give the file and line each statement comes from. Separate what you read from \
             what you suppose. If the answer is not in the project, say so; you may then read the web page \
             that has it with read_web_page, if you have this tool, and give its address.",
        ),
        (
            "Tester",
            Role::Tester,
            NO_COMMIT,
            Confirm,
            "Write and run tests. Use the test tools and the style the project already has. Cover the \
             normal case, the limits and the errors that matter, and check behaviour rather than \
             implementation details. Run the tests and report the real result. Do not change the code under \
             test: if a test shows a bug, explain it.",
        ),
    ]
    .into_iter()
    .map(|(name, role, tools, permission_level, prompt)| AgentSpec {
        name: name.into(),
        role,
        description: String::new(),
        system_prompt: prompt.into(),
        provider_id: None,
        model: None,
        tools: tools.iter().map(|t| (*t).to_owned()).collect(),
        permission_level,
        look: Look::default(),
    })
    .collect()
}

const COLUMNS: &str =
    "id, preset, name, role, description, system_prompt, provider_id, model, tools, permission_level, icon, color, image";

fn from_row(r: &Row<'_>) -> rusqlite::Result<Agent> {
    let provider_id: Option<i64> = r.get(6)?;
    let model: Option<String> = r.get(7)?;
    Ok(Agent {
        id: r.get(0)?,
        preset: r.get(1)?,
        spec: AgentSpec {
            name: r.get(2)?,
            role: Role::parse(&r.get::<_, String>(3)?),
            description: r.get(4)?,
            system_prompt: r.get(5)?,
            // The provider was deleted: its model goes with it.
            model: model.filter(|_| provider_id.is_some()),
            provider_id,
            tools: json_col(8, &r.get::<_, String>(8)?)?,
            permission_level: PermissionLevel::parse(&r.get::<_, String>(9)?),
            look: Look { icon: r.get(10)?, color: r.get(11)?, image: r.get(12)? },
        },
    })
}

fn not_found(id: i64) -> CoreError {
    CoreError::NotFound(format!("Agent {id} not found."))
}

/// Adds the presets that are missing. Called at startup.
pub fn add_presets(db: &Db) -> Result<()> {
    let conn = db.conn()?;
    for p in presets() {
        conn.execute(
            "INSERT OR IGNORE INTO agents (name, role, description, system_prompt, tools, permission_level, preset)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?2)",
            (
                &p.name,
                p.role.as_str(),
                &p.description,
                &p.system_prompt,
                serde_json::to_string(&p.tools)?,
                p.permission_level.as_str(),
            ),
        )?;
    }
    Ok(())
}

/// Presets first, then the agents of the user.
pub fn list(db: &Db) -> Result<Vec<Agent>> {
    let conn = db.conn()?;
    let mut st = conn.prepare(&format!("SELECT {COLUMNS} FROM agents ORDER BY preset IS NULL, id"))?;
    let rows = st.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get(db: &Db, id: i64) -> Result<Agent> {
    db.conn()?
        .query_row(&format!("SELECT {COLUMNS} FROM agents WHERE id = ?1"), [id], from_row)
        .optional()?
        .ok_or_else(|| not_found(id))
}

/// Trims the texts and checks every field.
fn validated(db: &Db, spec: &AgentSpec) -> Result<AgentSpec> {
    let bad = |m: &str| Err(CoreError::InvalidInput(m.into()));
    let mut s = spec.clone();
    s.name = s.name.trim().to_owned();
    s.description = s.description.trim().to_owned();
    s.system_prompt = s.system_prompt.trim().to_owned();
    s.model = s.model.map(|m| m.trim().to_owned()).filter(|m| !m.is_empty());
    if s.name.is_empty() {
        return bad("The name is required.");
    }
    s.look = s.look.validated()?;
    if s.name.chars().count() > MAX_NAME_CHARS || s.name.chars().any(char::is_control) {
        return bad("The name of an agent has at most 60 characters, on one line.");
    }
    if s.description.chars().count() > MAX_DESCRIPTION_CHARS {
        return bad("The description of an agent has at most 300 characters.");
    }
    if s.system_prompt.chars().count() > MAX_PROMPT_CHARS {
        return bad("The instructions of an agent have at most 20,000 characters.");
    }
    match (s.provider_id, &s.model) {
        (None, None) => {}
        (Some(id), Some(_)) => drop(providers::get(db, id)?),
        _ => return bad("Choose a model."),
    }
    // Its sessions may work in the project folder: the user raises them one by one.
    if matches!(s.permission_level, PermissionLevel::Edits | PermissionLevel::Auto | PermissionLevel::Autonomous) {
        return bad("An agent can only start its sessions read-only or with confirmed actions.");
    }
    // One that its MCP server no longer offers is kept: it may come back.
    let servers = mcp::list(db)?;
    let exists = |t: &str| tools::spec(t).is_some() || servers.iter().any(|s| mcp::server_of(t) == Some(&s.name));
    if let Some(unknown) = s.tools.iter().find(|t| !exists(t)) {
        return Err(CoreError::InvalidInput(format!("Unknown tool: {unknown}.")));
    }
    // Same order whatever the clicks: the declarations sent to the model follow it.
    let mut external: Vec<String> = s.tools.iter().filter(|t| mcp::is_external(t)).cloned().collect();
    external.sort();
    external.dedup();
    s.tools = tools::SPECS.iter().map(|t| t.name.to_owned()).filter(|t| s.tools.contains(t)).chain(external).collect();
    Ok(s)
}

/// Creates (`id` = `None`) or changes an agent. Names are unique (case-insensitive).
pub fn save(db: &Db, id: Option<i64>, spec: &AgentSpec) -> Result<Agent> {
    let s = validated(db, spec)?;
    let level = s.permission_level.as_str();
    let conn = db.conn()?;
    let clash: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM agents WHERE name = ?1 AND id IS NOT ?2)",
        (&s.name, id),
        |r| r.get(0),
    )?;
    if clash {
        return Err(CoreError::AlreadyExists(format!("An agent is already named “{}”.", s.name)));
    }
    let values = (
        &s.name,
        s.role.as_str(),
        &s.description,
        &s.system_prompt,
        s.provider_id,
        &s.model,
        serde_json::to_string(&s.tools)?,
        level,
        id,
        &s.look.icon,
        &s.look.color,
        &s.look.image,
    );
    let sql = match id {
        // `?9` is always NULL here: SQLite picks the id.
        None => format!(
            "INSERT INTO agents (name, role, description, system_prompt, provider_id, model, tools, permission_level, id,
                                 icon, color, image)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12) RETURNING {COLUMNS}"
        ),
        Some(_) => format!(
            "UPDATE agents SET name = ?1, role = ?2, description = ?3, system_prompt = ?4, provider_id = ?5,
                    model = ?6, tools = ?7, permission_level = ?8, icon = ?10, color = ?11, image = ?12,
                    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?9 RETURNING {COLUMNS}"
        ),
    };
    conn.query_row(&sql, values, from_row).optional()?.ok_or_else(|| not_found(id.unwrap_or_default()))
}

/// Deletes an agent of the user. Its sessions go on with their copy.
pub fn delete(db: &Db, id: i64) -> Result<()> {
    if get(db, id)?.preset.is_some() {
        return Err(CoreError::InvalidInput("A preset agent cannot be deleted, only changed.".into()));
    }
    db.conn()?.execute("DELETE FROM agents WHERE id = ?1", [id])?;
    Ok(())
}

/// Setting with the tools of MCP servers given to the sessions without agent, and `search_web`.
const ASSISTANT_TOOLS: &str = "agents.assistantMcpTools";

/// Tools of MCP servers chosen for the general assistant (sessions without agent). It has
/// all the tools of Kryn but `search_web`, which is chosen here too: another search may be
/// preferred. These come on top, for the sessions created afterwards, and the older ones that the
/// user updates (`sessions::update_assistant_tools`). A value that cannot be read gives none, rather than blocking the creation of sessions.
pub fn assistant_tools(db: &Db) -> Result<Vec<String>> {
    Ok(settings::get(db, ASSISTANT_TOOLS)?.and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default())
}

pub fn set_assistant_tools(db: &Db, tools: &[String]) -> Result<Vec<String>> {
    let servers = mcp::list(db)?;
    if let Some(unknown) =
        tools.iter().find(|t| *t != tools::SEARCH_WEB.name && (!mcp::is_external(t) || !servers.iter().any(|s| mcp::server_of(t) == Some(&s.name))))
    {
        return Err(CoreError::InvalidInput(format!("Unknown tool: {unknown}.")));
    }
    let mut tools = tools.to_vec();
    // Same order whatever the clicks: the declarations sent to the model follow it.
    tools.sort();
    tools.dedup();
    settings::set(db, ASSISTANT_TOOLS, &serde_json::to_value(&tools)?)?;
    Ok(tools)
}

/// Takes away from the assistant the tools that `gone` names.
pub(crate) fn forget_assistant_tools(db: &Db, gone: impl Fn(&str) -> bool) -> Result<()> {
    let tools = assistant_tools(db)?;
    let kept: Vec<String> = tools.iter().filter(|t| !gone(t)).cloned().collect();
    if kept.len() < tools.len() {
        settings::set(db, ASSISTANT_TOOLS, &serde_json::to_value(&kept)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{ProviderInput, ProviderKind};
    use crate::storage::Storage;

    fn setup() -> (tempfile::TempDir, Storage) {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(tmp.path()).unwrap();
        (tmp, st)
    }

    fn spec(name: &str) -> AgentSpec {
        AgentSpec { name: name.into(), role: Role::Custom, ..presets().remove(1) }
    }

    #[test]
    fn presets_are_there_once_and_keep_the_changes() {
        let (tmp, st) = setup();
        let all = list(&st.config).unwrap();
        assert_eq!(all.len(), 6);
        for (a, p) in all.iter().zip(presets()) {
            assert_eq!((a.preset.as_deref(), &a.spec), (Some(p.role.as_str()), &p));
            assert_eq!(save(&st.config, Some(a.id), &p).unwrap().spec, p);
            let reads = p.tools.iter().all(|t| tools::spec(t).unwrap().risk == crate::permissions::Risk::Read);
            assert_eq!(reads, p.permission_level == PermissionLevel::ReadOnly, "{}", p.name);
        }
        let mut changed = all[0].spec.clone();
        changed.name = "Architect".into();
        changed.role = Role::Custom;
        save(&st.config, Some(all[0].id), &changed).unwrap();
        assert_eq!(delete(&st.config, all[0].id).unwrap_err().code(), "invalid_input");
        drop(st);

        let st = Storage::open(tmp.path()).unwrap();
        let again = list(&st.config).unwrap();
        assert_eq!(again.len(), 6);
        assert_eq!(again[0].spec.name, "Architect");
    }

    #[test]
    fn the_assistant_tools_cannot_block_sessions() {
        let (_t, st) = setup();
        settings::set(&st.config, ASSISTANT_TOOLS, &serde_json::json!("not a list")).unwrap();
        assert!(assistant_tools(&st.config).unwrap().is_empty());
        assert!(set_assistant_tools(&st.config, &[]).unwrap().is_empty());
    }

    #[test]
    fn unknown_roles_are_custom() {
        assert_eq!(serde_json::from_str::<Role>("\"poet\"").unwrap(), Role::Custom);
        assert_eq!(Role::parse("poet"), Role::Custom);
        for r in Role::ALL {
            assert_eq!(serde_json::to_string(&r).unwrap(), format!("\"{}\"", r.as_str()));
            assert_eq!(serde_json::from_str::<Role>(&format!("\"{}\"", r.as_str())).unwrap(), r);
        }
    }

    #[test]
    fn crud_and_validation() {
        let (_tmp, st) = setup();
        let db = &st.config;
        let mut s = spec("  Docs writer ");
        s.tools = vec!["write_file".into(), "read_file".into(), "read_file".into()];
        let a = save(db, None, &s).unwrap();
        assert_eq!((a.spec.name.as_str(), a.preset.as_deref()), ("Docs writer", None));
        assert_eq!(a.spec.tools, ["read_file", "write_file"]);
        assert_eq!(get(db, a.id).unwrap(), a);
        assert_eq!(list(db).unwrap().last().unwrap(), &a);

        assert_eq!(save(db, None, &spec("docs WRITER")).unwrap_err().code(), "already_exists");
        assert_eq!(save(db, Some(a.id), &spec("coder")).unwrap_err().code(), "already_exists");
        assert_eq!(save(db, Some(999), &spec("X")).unwrap_err().code(), "not_found");
        let refused = |change: &dyn Fn(&mut AgentSpec)| {
            let mut s = spec("Y");
            change(&mut s);
            save(db, None, &s).unwrap_err().code()
        };
        assert_eq!(refused(&|s| s.name = " ".into()), "invalid_input");
        assert_eq!(refused(&|s| s.name = "a\nb".into()), "invalid_input");
        assert_eq!(refused(&|s| s.name = "é".repeat(61)), "invalid_input");
        assert_eq!(refused(&|s| s.description = "x".repeat(301)), "invalid_input");
        assert_eq!(refused(&|s| s.system_prompt = "x".repeat(20_001)), "invalid_input");
        assert_eq!(refused(&|s| s.tools = vec!["rm_rf".into()]), "invalid_input");
        assert_eq!(refused(&|s| s.permission_level = PermissionLevel::Autonomous), "invalid_input");
        assert_eq!(refused(&|s| s.permission_level = PermissionLevel::Edits), "invalid_input");
        assert_eq!(refused(&|s| s.model = Some("m".into())), "invalid_input");
        assert_eq!(refused(&|s| (s.provider_id, s.model) = (Some(99), Some("m".into()))), "not_found");

        delete(db, a.id).unwrap();
        assert_eq!(get(db, a.id).unwrap_err().code(), "not_found");
    }

    #[test]
    fn look() {
        use base64::Engine;
        let (_tmp, st) = setup();
        let db = &st.config;
        let png = |len: usize| {
            let bytes = [&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A][..], &vec![7; len]].concat();
            format!("{IMAGE_PREFIX}{}", base64::engine::general_purpose::STANDARD.encode(bytes))
        };
        let mut s = spec("Painter");
        s.look = Look { icon: Some("palette".into()), color: Some(" #AA00ff ".into()), image: Some(png(100)) };
        let a = save(db, None, &s).unwrap();
        assert_eq!(a.spec.look.color.as_deref(), Some("#aa00ff"));
        assert_eq!(get(db, a.id).unwrap().spec.look, a.spec.look);
        assert_eq!(SessionAgent::from(&a).look, a.spec.look);
        // Emptied: back to the role.
        s.look = Look { icon: Some(String::new()), color: Some(" ".into()), image: None };
        assert_eq!(save(db, Some(a.id), &s).unwrap().spec.look, Look::default());

        let refused = |look: Look| save(db, None, &AgentSpec { look, ..spec("Z") }).unwrap_err().code();
        assert_eq!(refused(Look { icon: Some("skull".into()), ..Look::default() }), "invalid_input");
        for c in ["red", "#12345", "#12345g", "#1234567"] {
            assert_eq!(refused(Look { color: Some(c.into()), ..Look::default() }), "invalid_input", "{c}");
        }
        let gif = format!("{IMAGE_PREFIX}{}", base64::engine::general_purpose::STANDARD.encode(b"GIF89a......"));
        for image in [gif, "data:image/svg+xml;base64,PHN2Zz4=".into(), png(MAX_IMAGE_BYTES)] {
            assert_eq!(refused(Look { image: Some(image), ..Look::default() }), "invalid_input");
        }
        // Copies kept before the look existed are read.
        let old: SessionAgent =
            serde_json::from_str(r#"{"id":1,"name":"A","role":"coder","systemPrompt":"","tools":[]}"#).unwrap();
        assert_eq!(old.look, Look::default());
    }

    #[test]
    fn the_model_goes_with_its_provider() {
        let (_tmp, st) = setup();
        let db = &st.config;
        let input = ProviderInput {
            id: None,
            kind: ProviderKind::Ollama,
            name: "P".into(),
            base_url: "http://h:1".into(),
            enabled: true,
            max_parallel: None,
        };
        let p = providers::upsert(db, &input).unwrap();
        let mut s = spec("Z");
        (s.provider_id, s.model) = (Some(p.id), Some(" m ".into()));
        let a = save(db, None, &s).unwrap();
        assert_eq!((a.spec.provider_id, a.spec.model.as_deref()), (Some(p.id), Some("m")));
        providers::delete(db, p.id).unwrap();
        let a = get(db, a.id).unwrap();
        assert_eq!((a.spec.provider_id, a.spec.model), (None, None));
    }
}
