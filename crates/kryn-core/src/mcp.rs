//! MCP servers: programs of the user, or remote servers, that give tools to the agents (docs/DESIGN.md §4.7).
//!
//! They are not trusted: a tool is only given to the agents it was chosen for, each call
//! needs the agreement of the user, and what a server says of its own tools ("read only")
//! decides nothing. A program runs with the user's rights: Kryn does not isolate it.
//!
//! This file holds the configuration; `client` runs the servers and talks to them, `login`
//! signs in to the remote ones, `offers` has their prompts and resources.

pub mod client;
pub mod login;
pub mod offers;

use std::collections::HashSet;

use rusqlite::{OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::{CoreError, Result};
use crate::{providers, secrets};
use crate::sessions::{self, json_col};
use crate::storage::{Db, Storage};

/// Between the name of a server and that of its tool. No tool of Kryn has it.
const SEPARATOR: &str = "__";
/// Characters of the name of a tool: the limit of the model providers.
const MAX_TOOL_NAME: usize = 64;
const MAX_NAME: usize = 24;
/// Characters of the description of a tool, sent with each request.
const MAX_DESCRIPTION: usize = 4000;
/// Bytes of the JSON Schema of a tool, sent with each request too.
const MAX_SCHEMA: usize = 32 * 1024;
/// Tools kept per server.
const MAX_TOOLS: usize = 500;
/// Characters of the value of a variable.
const MAX_VALUE: usize = 8192;

/// Whether this is the name of a tool of an MCP server.
pub fn is_external(tool: &str) -> bool {
    tool.contains(SEPARATOR)
}

pub(crate) fn server_of(tool: &str) -> Option<&str> {
    tool.split_once(SEPARATOR).map(|(server, _)| server)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpTool {
    /// For the model: `server__tool`.
    pub name: String,
    /// For the server.
    pub original: String,
    pub description: String,
    /// JSON Schema of the arguments.
    pub parameters: Value,
    /// `false`: model providers would refuse its name or its arguments, or another tool has the same name.
    pub usable: bool,
}

impl McpTool {
    pub fn declaration(&self) -> Value {
        json!({
            "type": "function",
            "function": { "name": self.name, "description": self.description, "parameters": self.parameters }
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServer {
    pub id: i64,
    pub name: String,
    /// Remote server: no program to start.
    pub url: Option<String>,
    pub command: String,
    pub args: Vec<String>,
    /// Names of the environment variables, or of the HTTP headers of a remote server.
    pub env: Vec<String>,
    /// Started with Kryn. Turned off, its tools are not given to any agent.
    pub enabled: bool,
    /// Tools of its last start.
    pub tools: Vec<McpTool>,
    /// Incremented when what is run changes.
    #[serde(skip)]
    pub(crate) revision: i64,
    #[serde(skip)]
    secret_ref: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EnvInput {
    pub name: String,
    /// `None`: the value already stored.
    pub value: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct McpInput {
    pub id: Option<i64>,
    pub name: String,
    #[serde(default)]
    pub url: Option<String>,
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<EnvInput>,
    pub enabled: bool,
}

fn bad(msg: &str) -> CoreError {
    CoreError::InvalidInput(msg.into())
}

fn not_found(id: i64) -> CoreError {
    CoreError::NotFound(format!("MCP server {id} not found."))
}

const COLUMNS: &str = "id, name, command, args, env, enabled, tools, secret_ref, revision, url";

fn from_row(r: &Row<'_>) -> rusqlite::Result<McpServer> {
    Ok(McpServer {
        id: r.get(0)?,
        name: r.get(1)?,
        command: r.get(2)?,
        args: json_col(3, &r.get::<_, String>(3)?)?,
        env: json_col(4, &r.get::<_, String>(4)?)?,
        enabled: r.get(5)?,
        tools: json_col(6, &r.get::<_, String>(6)?)?,
        secret_ref: r.get(7)?,
        revision: r.get(8)?,
        url: r.get(9)?,
    })
}

pub fn list(db: &Db) -> Result<Vec<McpServer>> {
    let conn = db.conn()?;
    let mut st = conn.prepare(&format!("SELECT {COLUMNS} FROM mcp_servers ORDER BY id"))?;
    let rows = st.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get(db: &Db, id: i64) -> Result<McpServer> {
    db.conn()?
        .query_row(&format!("SELECT {COLUMNS} FROM mcp_servers WHERE id = ?1"), [id], from_row)
        .optional()?
        .ok_or_else(|| not_found(id))
}

impl McpServer {
    fn value_ref(&self, variable: &str) -> String {
        format!("mcp:{}:{variable}", self.secret_ref)
    }

    /// What it has in the vault: the reference, and the variable or header (`None`: the sign-in).
    pub fn secrets(&self) -> Vec<(String, Option<String>)> {
        let values = self.env.iter().map(|n| (self.value_ref(n), Some(n.clone())));
        values.chain(login::reference(self).map(|r| (r, None))).collect()
    }

    /// Address of a remote server without its path, as shown with each call.
    pub(crate) fn origin(&self) -> Option<String> {
        providers::origin(self.url.as_deref()?)
    }

    /// Variables or headers with their values, from the vault.
    fn values(&self) -> Result<Vec<(String, String)>> {
        let to = self.origin();
        self.env
            .iter()
            .map(|n| match secrets::get(&self.value_ref(n), to.as_deref())? {
                Some(v) => Ok((n.clone(), v)),
                None => Err(CoreError::InvalidInput(format!("The value of “{n}” is missing: enter it again."))),
            })
            .collect()
    }
}

/// Address of a remote server. The keys and what the tools get go there: in clear only on
/// this computer or the local network.
fn address(input: &str) -> Result<String> {
    use std::net::IpAddr;
    let url = reqwest::Url::parse(input.trim()).map_err(|_| bad("The address must start with https://, or http:// on the local network."))?;
    let host = url.host_str().unwrap_or_default().trim_matches(['[', ']']);
    let local = match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private(),
        Ok(IpAddr::V6(ip)) => ip.is_loopback() || ip.is_unique_local(),
        Err(_) => host == "localhost" || host.ends_with(".local") || !host.contains('.'),
    };
    if host.is_empty() || !(url.scheme() == "https" || (url.scheme() == "http" && local)) {
        return Err(bad("The address must start with https://, or http:// on the local network."));
    }
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return Err(bad("The address must not hold a user name, a password or “#”: put the key in a header."));
    }
    Ok(url.into())
}

fn validated(input: &McpInput) -> Result<McpInput> {
    let mut s = input.clone();
    s.name = s.name.trim().to_owned();
    s.command = s.command.trim().to_owned();
    let ok = |c: char| c.is_ascii_alphanumeric() || c == '-';
    if s.name.is_empty() || s.name.len() > MAX_NAME || !s.name.chars().all(ok) {
        return Err(bad("The name of an MCP server has 1 to 24 characters: letters without accents, digits and hyphens."));
    }
    if let Some(url) = &s.url {
        s.url = Some(address(url)?);
        (s.command, s.args) = (String::new(), vec![]);
    } else if s.command.is_empty() {
        return Err(bad("The program is required."));
    }
    if std::iter::once(&s.command).chain(&s.args).any(|a| a.contains(['\0', '\n', '\r'])) {
        return Err(bad("The program and its arguments are each on one line."));
    }
    let mut seen = HashSet::new();
    for v in &mut s.env {
        v.name = v.name.trim().to_owned();
        let value = v.value.as_deref().map(str::trim);
        if s.url.is_some() {
            if reqwest::header::HeaderName::from_bytes(v.name.as_bytes()).is_err() {
                return Err(bad("The name of a header has letters without accents, digits and hyphens."));
            }
            if value.is_some_and(|v| reqwest::header::HeaderValue::from_str(v).is_err()) {
                return Err(CoreError::InvalidInput(format!("The value of “{}” cannot be sent in a header.", v.name)));
            }
        }
        let letters = |c: char| c.is_ascii_alphanumeric() || c == '_' || (c == '-' && s.url.is_some());
        if v.name.is_empty() || !v.name.chars().all(letters) || v.name.starts_with(|c: char| c.is_ascii_digit()) {
            return Err(bad("The name of a variable has letters without accents, digits and “_”."));
        }
        // Windows does not tell them apart.
        if !seen.insert(v.name.to_uppercase()) {
            return Err(bad("Two variables have the same name."));
        }
        if v.value.as_ref().is_some_and(|v| v.encode_utf16().count() > MAX_VALUE) {
            return Err(CoreError::InvalidInput(format!(
                "The value of “{}” is too long: Kryn keeps at most {MAX_VALUE} characters.",
                v.name
            )));
        }
    }
    Ok(s)
}

/// Creates (`id` = `None`) or changes a server. Its name cannot change: the agents have
/// its tools under this name.
pub fn save(db: &Db, input: &McpInput) -> Result<McpServer> {
    let s = validated(input)?;
    let before = s.id.map(|id| get(db, id)).transpose()?;
    if before.as_ref().is_some_and(|b| b.name != s.name) {
        return Err(bad("The name of an MCP server cannot be changed."));
    }
    // A value entered for a server is never sent to another one.
    let same_place = before.as_ref().is_some_and(|b| match (&b.url, &s.url) {
        (None, None) => true,
        (Some(a), Some(b)) => providers::same_server(a, b),
        _ => false,
    });
    let known = |n: &str| same_place && before.as_ref().is_some_and(|b| b.env.iter().any(|e| e == n));
    if let Some(v) = s.env.iter().find(|v| v.value.as_deref().map_or(!known(&v.name), |v| v.trim().is_empty())) {
        return Err(CoreError::InvalidInput(format!("Enter the value of “{}”.", v.name)));
    }
    let names: Vec<&str> = s.env.iter().map(|v| v.name.as_str()).collect();
    let runs_the_same = before
        .as_ref()
        .is_some_and(|b| b.url == s.url && b.command == s.command && b.args == s.args && b.env == names && s.env.iter().all(|v| v.value.is_none()));
    let revision = before.as_ref().map_or(1, |b| b.revision + i64::from(!runs_the_same));
    let values =
        (&s.name, &s.command, serde_json::to_string(&s.args)?, serde_json::to_string(&names)?, s.enabled, s.id, revision, &s.url, same_place);
    let saved = {
        let mut conn = db.conn()?;
        let conn = conn.transaction()?;
        let clash: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM mcp_servers WHERE name = ?1 AND id IS NOT ?2)",
            (&s.name, s.id),
            |r| r.get(0),
        )?;
        if clash {
            return Err(CoreError::AlreadyExists(format!("An MCP server is already named “{}”.", s.name)));
        }
        let sql = match s.id {
            // `?6` is always NULL here: SQLite picks the id.
            None => format!(
                "INSERT INTO mcp_servers (name, command, args, env, enabled, id, revision, url)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8 WHERE ?9 IS NOT NULL RETURNING {COLUMNS}"
            ),
            // Other values for another place: if the end fails, the old ones are still there.
            Some(_) => format!(
                "UPDATE mcp_servers SET name = ?1, command = ?2, args = ?3, env = ?4, enabled = ?5, revision = ?7, url = ?8,
                        secret_ref = CASE WHEN ?9 THEN secret_ref ELSE lower(hex(randomblob(8))) END
                 WHERE id = ?6 RETURNING {COLUMNS}"
            ),
        };
        let saved = conn.query_row(&sql, values, from_row)?;
        // Before the end of the transaction: without its values, the server is not saved.
        let to = saved.origin();
        for v in &s.env {
            if let Some(value) = &v.value {
                secrets::set(&saved.value_ref(&v.name), to.as_deref(), value)?;
            }
        }
        conn.commit()?;
        saved
    };
    if let Some(b) = before.as_ref().filter(|_| !same_place) {
        login::forget(b);
    }
    for (b, gone) in before.iter().flat_map(|b| b.env.iter().map(move |n| (b, n))).filter(|(_, n)| !same_place || !saved.env.contains(n)) {
        secrets::forget(&b.value_ref(gone));
    }
    Ok(saved)
}

/// Deletes a server, its values, and its tools from the agents and the sessions: another
/// server with the same name must not get them.
pub fn delete(st: &Storage, id: i64) -> Result<()> {
    let server = get(&st.config, id)?;
    sessions::forget_tools(&st.data, |t| server_of(t) == Some(&server.name))?;
    crate::agents::forget_assistant_tools(&st.config, |t| server_of(t) == Some(&server.name))?;
    let mut conn = st.config.conn()?;
    let tx = conn.transaction()?;
    let agents: Vec<(i64, Vec<String>)> = tx
        .prepare("SELECT id, tools FROM agents")?
        .query_map([], |r| Ok((r.get(0)?, json_col(1, &r.get::<_, String>(1)?)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (agent, tools) in agents {
        let kept: Vec<&String> = tools.iter().filter(|t| server_of(t) != Some(&server.name)).collect();
        if kept.len() < tools.len() {
            tx.execute("UPDATE agents SET tools = ?1 WHERE id = ?2", (serde_json::to_string(&kept)?, agent))?;
        }
    }
    tx.execute("DELETE FROM mcp_servers WHERE id = ?1", [id])?;
    tx.commit()?;
    drop(conn);
    login::forget(&server);
    for n in &server.env {
        secrets::forget(&server.value_ref(n));
    }
    Ok(())
}

fn keep_tools(db: &Db, id: i64, tools: &[McpTool]) -> Result<()> {
    db.conn()?.execute("UPDATE mcp_servers SET tools = ?1 WHERE id = ?2", (serde_json::to_string(tools)?, id))?;
    Ok(())
}

/// Keeps the beginning of a text written by a server.
fn cut(text: &mut String, characters: usize) {
    if let Some((end, _)) = text.char_indices().nth(characters) {
        text.truncate(end);
        text.push('…');
    }
}

/// The tools a server offers, under the names the models get.
fn named(server: &str, offered: impl IntoIterator<Item = (String, String, Value)>) -> Vec<McpTool> {
    let mut seen = HashSet::new();
    offered
        .into_iter()
        .take(MAX_TOOLS)
        .map(|(mut original, mut description, mut parameters)| {
            // MCP allows dots, model providers do not.
            let name = format!("{server}{SEPARATOR}{}", original.replace('.', "_"));
            let valid = name.len() <= MAX_TOOL_NAME
                && !original.is_empty()
                && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
                && parameters["type"] == "object"
                && parameters.get("properties").is_none_or(Value::is_object)
                && parameters.to_string().len() <= MAX_SCHEMA;
            cut(&mut description, MAX_DESCRIPTION);
            let usable = valid && seen.insert(name.clone());
            let mut name = name;
            if !usable {
                // Only shown.
                cut(&mut original, MAX_TOOL_NAME);
                cut(&mut name, MAX_TOOL_NAME);
                parameters = Value::Null;
            }
            McpTool { usable, name, original, description, parameters }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents;

    fn input(name: &str) -> McpInput {
        McpInput { id: None, name: name.into(), url: None, command: "npx".into(), args: vec!["-y".into()], env: vec![], enabled: true }
    }

    fn refused(db: &Db, i: McpInput) -> String {
        save(db, &i).unwrap_err().to_string()
    }

    #[test]
    fn servers_are_checked_and_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(tmp.path()).unwrap();
        let db = &st.config;
        let a = save(db, &McpInput { command: " npx ".into(), ..input(" files ") }).unwrap();
        assert_eq!((a.name.as_str(), a.command.as_str(), a.enabled, a.tools.len()), ("files", "npx", true, 0));
        assert!(refused(db, input("FILES")).contains("already named"));
        for name in ["", "a b", "a_b", "é", &"x".repeat(25)] {
            assert!(refused(db, input(name)).contains("1 to 24"), "{name}");
        }
        assert!(refused(db, McpInput { command: " ".into(), ..input("b") }).contains("required"));
        assert!(refused(db, McpInput { args: vec!["a\nb".into()], ..input("b") }).contains("one line"));
        assert!(refused(db, McpInput { id: Some(a.id), ..input("other") }).contains("cannot be changed"));
        assert_eq!(save(db, &McpInput { id: Some(99), ..input("b") }).unwrap_err().code(), "not_found");
        let var = |name: &str| vec![EnvInput { name: name.into(), value: None }];
        assert!(refused(db, McpInput { env: var("1A"), ..input("b") }).contains("variable"));
        assert!(refused(db, McpInput { env: var("A"), ..input("b") }).contains("Enter the value"));
        assert!(refused(db, McpInput { env: [var("A"), var("a")].concat(), ..input("b") }).contains("same name"));
        assert_eq!(list(db).unwrap(), [a]);
    }

    #[test]
    fn values_are_kept_outside_the_database() {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(tmp.path()).unwrap();
        let db = &st.config;
        let var = |name: &str, value: Option<&str>| EnvInput { name: name.into(), value: value.map(Into::into) };
        let env = vec![var("A_KEY", Some("one-secret")), var("B", Some("two"))];
        let s = save(db, &McpInput { env, ..input("x") }).unwrap();
        assert_eq!(s.values().unwrap(), [("A_KEY".into(), "one-secret".into()), ("B".into(), "two".into())]);
        let shown = serde_json::to_string(&s).unwrap();
        assert!(!shown.contains("one-secret") && !shown.contains(&s.secret_ref), "{shown}");
        // A value not entered again is kept, that of a variable removed is deleted.
        let s = save(db, &McpInput { id: Some(s.id), env: vec![var("A_KEY", None)], ..input("x") }).unwrap();
        assert_eq!(s.values().unwrap(), [("A_KEY".into(), "one-secret".into())]);
        assert_eq!(secrets::get(&s.value_ref("B"), None).unwrap(), None);
        // Too long: nothing is half saved.
        let long = vec![var("C", Some(&"x".repeat(MAX_VALUE + 1)))];
        assert!(refused(db, McpInput { env: long.clone(), ..input("long") }).contains("too long"));
        assert!(refused(db, McpInput { id: Some(s.id), env: long, ..input("x") }).contains("too long"));
        assert_eq!(list(db).unwrap(), std::slice::from_ref(&s));
        let longest = vec![var("C", Some(&"x".repeat(MAX_VALUE)))];
        let kept = save(db, &McpInput { env: longest, ..input("long") }).unwrap();
        delete(&st, kept.id).unwrap();
        // What the user agreed to only holds for the same program, arguments and values.
        let again = |args: &str, value: Option<&str>, enabled: bool| {
            let i = McpInput { id: Some(s.id), args: vec![args.into()], env: vec![var("A_KEY", value)], enabled, ..input("x") };
            save(db, &i).unwrap().revision - s.revision
        };
        assert_eq!([again("-y", None, false), again("-y", None, true)], [0, 0]);
        assert_eq!([again("-z", None, true), again("-z", Some("other"), true)], [1, 2]);
        delete(&st, s.id).unwrap();
        assert_eq!(secrets::get(&s.value_ref("A_KEY"), None).unwrap(), None);
        assert!(s.values().unwrap_err().to_string().contains("missing"));
    }

    #[test]
    fn addresses_of_remote_servers() {
        let ok = ["https://mcp.example.com/mcp", "http://localhost:3000/mcp", "http://127.0.0.1/x", "http://192.168.1.4:80/", "http://nas/mcp", "http://[::1]:3000/"];
        for a in ok {
            assert!(address(a).is_ok(), "{a}");
        }
        let refused = ["", "mcp.example.com", "http://mcp.example.com", "http://8.8.8.8/", "ftp://nas/", "https://me:pw@x.com/", "https://x.com/#a", "file:///c:/x"];
        for a in refused {
            assert!(address(a).is_err(), "{a}");
        }
    }

    #[test]
    fn a_key_stays_with_its_server() {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(tmp.path()).unwrap();
        let db = &st.config;
        let remote = |id, url: &str, value: Option<&str>| McpInput {
            id,
            url: Some(url.into()),
            env: vec![EnvInput { name: "X-Api-Key".into(), value: value.map(Into::into) }],
            ..input("web")
        };
        assert!(refused(db, remote(None, "https://a.example/mcp", Some("é\u{7f}"))).contains("cannot be sent"));
        let s = save(db, &remote(None, "https://a.example/mcp", Some("k1"))).unwrap();
        assert_eq!((s.command.as_str(), s.args.len(), s.origin().as_deref()), ("", 0, Some("https://a.example")));
        assert_eq!(save(db, &remote(Some(s.id), "https://a.example/v2", None)).unwrap().revision, 2);
        assert!(refused(db, remote(Some(s.id), "https://b.example/mcp", None)).contains("Enter the value"));
        let old = get(db, s.id).unwrap().value_ref("X-Api-Key");
        let moved = save(db, &remote(Some(s.id), "https://b.example/mcp", Some("k2"))).unwrap();
        assert_eq!(secrets::get(&old, Some("https://a.example")).unwrap(), None);
        assert_eq!(secrets::get(&moved.value_ref("X-Api-Key"), Some("https://b.example")).unwrap().as_deref(), Some("k2"));
        let local = McpInput { url: None, ..remote(Some(s.id), "", None) };
        assert!(refused(db, local).contains("variable"));
        delete(&st, s.id).unwrap();
    }

    #[test]
    fn a_deleted_server_leaves_the_agents() {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(tmp.path()).unwrap();
        let db = &st.config;
        let (a, b) = (save(db, &input("a")).unwrap(), save(db, &input("b")).unwrap());
        agents::add_presets(db).unwrap();
        let mut agent = agents::list(db).unwrap().remove(1);
        agent.spec.tools = ["b__y", "read_file", "a__x"].map(String::from).to_vec();
        let saved = agents::save(db, Some(agent.id), &agent.spec).unwrap();
        assert_eq!(saved.spec.tools, ["read_file", "a__x", "b__y"]);
        delete(&st, a.id).unwrap();
        assert_eq!(agents::get(db, agent.id).unwrap().spec.tools, ["read_file", "b__y"]);
        // A server that does not exist has no tool to give.
        assert!(agents::save(db, Some(agent.id), &agent.spec).unwrap_err().to_string().contains("a__x"));
        assert_eq!(list(db).unwrap(), [b]);
    }

    #[test]
    fn names_that_models_accept() {
        let tool = |n: &str| (n.to_owned(), "é".repeat(5000), json!({"type": "object"}));
        let t = named("srv", ["a.b", "a_b", "c/d", "", &"x".repeat(60), "ok-1"].map(tool));
        assert_eq!(t.iter().map(|t| t.usable).collect::<Vec<_>>(), [true, false, false, false, false, true]);
        assert_eq!((t[0].name.as_str(), t[0].original.as_str()), ("srv__a_b", "a.b"));
        assert_eq!(t[0].description.chars().count(), MAX_DESCRIPTION + 1);
        assert!(crate::tools::SPECS.iter().all(|s| !is_external(s.name)));
        assert_eq!(server_of("a__b__c"), Some("a"));
        // Arguments that would make a provider refuse the whole request.
        let schemas = [
            json!({"type": "object", "properties": {"a": {}}}),
            json!({"type": "banana"}),
            json!({"type": "object", "properties": 7}),
            json!({"type": "object", "x": "x".repeat(MAX_SCHEMA)}),
        ];
        let t = named("srv", schemas.into_iter().enumerate().map(|(i, s)| (format!("t{i}"), String::new(), s)));
        assert_eq!(t.iter().map(|t| t.usable).collect::<Vec<_>>(), [true, false, false, false]);
        assert_eq!(t[3].parameters, Value::Null);
        assert_eq!(named("srv", (0..9999).map(|i| tool(&i.to_string()))).len(), MAX_TOOLS);
    }
}
