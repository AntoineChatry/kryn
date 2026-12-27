//! Model providers configuration, stored in `config.db` (docs/DESIGN.md §4.5).
//!
//! Only the configuration lives here. Talking to the servers is in `llm`, API keys in
//! `secrets` (the table only holds a reference to an item of the vault).

use rusqlite::{OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::antigravity;
use crate::chatgpt;
use crate::error::{CoreError, Result};
use crate::llm;
use crate::secrets;
use crate::storage::Db;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    /// Native Ollama API (`/api/*`).
    Ollama,
    /// OpenAI-compatible API (`/v1/*`): LM Studio, llama.cpp server, vLLM…
    Openai,
    /// Responses API of OpenAI itself: its recent models refuse tools in the other one.
    Responses,
    Anthropic,
    /// Gemini API (`generateContent`).
    Google,
    /// Not a server: the agent of Google, a program of the user (see `antigravity`).
    Antigravity,
    /// OpenAI, paid by the ChatGPT plan of the user (see `chatgpt`).
    Chatgpt,
}

impl ProviderKind {
    fn as_str(self) -> &'static str {
        match self {
            ProviderKind::Ollama => "ollama",
            ProviderKind::Openai => "openai",
            ProviderKind::Responses => "responses",
            ProviderKind::Anthropic => "anthropic",
            ProviderKind::Google => "google",
            ProviderKind::Antigravity => "antigravity",
            ProviderKind::Chatgpt => "chatgpt",
        }
    }

    /// The only address of this kind, which the user does not choose. There is then one provider of
    /// this kind at most, which cannot become another one: it is an account, not a server.
    fn fixed_address(self) -> Option<&'static str> {
        match self {
            ProviderKind::Antigravity => Some(antigravity::ADDRESS),
            ProviderKind::Chatgpt => Some(chatgpt::ADDRESS),
            _ => None,
        }
    }

    fn parse(s: &str) -> rusqlite::Result<Self> {
        match s {
            "ollama" => Ok(ProviderKind::Ollama),
            "openai" => Ok(ProviderKind::Openai),
            "responses" => Ok(ProviderKind::Responses),
            "anthropic" => Ok(ProviderKind::Anthropic),
            "google" => Ok(ProviderKind::Google),
            "antigravity" => Ok(ProviderKind::Antigravity),
            "chatgpt" => Ok(ProviderKind::Chatgpt),
            other => Err(rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                format!("unknown provider kind {other}").into(),
            )),
        }
    }
}

/// A configured provider, as sent to the frontend. The API key itself never is:
/// `has_secret` only tells whether one is stored.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub id: i64,
    pub kind: ProviderKind,
    pub name: String,
    pub base_url: String,
    #[serde(skip)]
    pub secret_ref: Option<String>,
    pub has_secret: bool,
    pub enabled: bool,
    pub created_at: String,
    /// Answers generated at the same time, if the user decided (see `parallel`).
    pub max_parallel: Option<u32>,
    /// On this computer or the local network, judging by its address.
    pub local: bool,
}

impl ProviderConfig {
    /// Answers generated at the same time. A local server shares one GPU between them:
    /// one by one unless the user decides otherwise.
    pub fn parallel(&self) -> u32 {
        // One agent at a time: its quota is small, and Google counts what works in parallel.
        if self.kind == ProviderKind::Antigravity {
            return 1;
        }
        self.max_parallel.unwrap_or(if llm::is_local(&self.base_url) { LOCAL_PARALLEL } else { REMOTE_PARALLEL })
    }
}

pub const LOCAL_PARALLEL: u32 = 1;
pub const REMOTE_PARALLEL: u32 = 8;
pub const MAX_PARALLEL: u32 = 32;

/// Creation (`id` = None) or update of a provider.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInput {
    pub id: Option<i64>,
    pub kind: ProviderKind,
    pub name: String,
    pub base_url: String,
    pub enabled: bool,
    /// `None`: the default.
    #[serde(default)]
    pub max_parallel: Option<u32>,
}

const COLUMNS: &str = "id, kind, name, base_url, secret_ref, enabled, created_at, max_parallel";

fn from_row(r: &Row<'_>) -> rusqlite::Result<ProviderConfig> {
    let kind: String = r.get(1)?;
    let secret_ref: Option<String> = r.get(4)?;
    let (kind, base_url) = (ProviderKind::parse(&kind)?, r.get::<_, String>(3)?);
    Ok(ProviderConfig {
        id: r.get(0)?,
        kind,
        name: r.get(2)?,
        local: llm::is_here(kind, &base_url),
        base_url,
        has_secret: secret_ref.is_some(),
        secret_ref,
        enabled: r.get::<_, i64>(5)? != 0,
        created_at: r.get(6)?,
        max_parallel: r.get(7)?,
    })
}

/// Validates and normalizes an endpoint: http(s) URL with a host, no trailing slash.
pub fn normalize_base_url(input: &str) -> Result<String> {
    let s = input.trim().trim_end_matches('/');
    // The url crate's messages are in English and technical: give a usable hint instead.
    let url = reqwest::Url::parse(s).map_err(|_| {
        CoreError::InvalidInput(format!(
            "Invalid address “{s}”: a full URL is expected, for example http://127.0.0.1:11434."
        ))
    })?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(CoreError::InvalidInput(format!(
            "Invalid address “{s}”: an http:// or https:// URL is expected."
        )));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(CoreError::InvalidInput(format!(
            "Invalid address “{s}”: no parameters (?…) nor anchor (#…)."
        )));
    }
    Ok(s.to_owned())
}

pub fn list(db: &Db) -> Result<Vec<ProviderConfig>> {
    let conn = db.conn()?;
    let mut st = conn.prepare(&format!("SELECT {COLUMNS} FROM providers ORDER BY id"))?;
    let rows = st.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get(db: &Db, id: i64) -> Result<ProviderConfig> {
    let conn = db.conn()?;
    conn.query_row(&format!("SELECT {COLUMNS} FROM providers WHERE id = ?1"), [id], from_row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("Provider {id} not found.")))
}

/// Nothing is sent to a provider the user turned off.
pub fn check_enabled(p: &ProviderConfig) -> Result<()> {
    if p.enabled {
        return Ok(());
    }
    Err(CoreError::InvalidInput(format!(
        "The provider “{}” is turned off: turn it on in Providers or choose another model.",
        p.name
    )))
}

/// For what starts by itself, or goes on by itself: some providers are not for that.
pub fn check_alone(p: &ProviderConfig) -> Result<()> {
    match p.kind {
        ProviderKind::Antigravity => Err(crate::sessions::agy::not_with_it()),
        ProviderKind::Chatgpt => Err(chatgpt::not_alone()),
        _ => Ok(()),
    }
}

/// Protocol, host and port of an address: what an API key is bound to.
pub fn origin(url: &str) -> Option<String> {
    reqwest::Url::parse(url).ok().map(|u| u.origin().ascii_serialization())
}

/// API key of a provider, from the vault. Blocking.
pub fn key(p: &ProviderConfig) -> Result<Option<String>> {
    let Some(r) = &p.secret_ref else { return Ok(None) };
    let missing = || CoreError::NotFound(format!("The key of “{}” is no longer in the vault: enter it again.", p.name));
    let kept = secrets::get(r, origin(&p.base_url).as_deref())?;
    // Not a key: `chatgpt` gives its token for each request.
    if p.kind == ProviderKind::Chatgpt {
        return Ok(None);
    }
    kept.ok_or_else(missing).map(Some)
}

/// Protocol, host and port: what an API key is given to.
pub(crate) fn same_server(a: &str, b: &str) -> bool {
    match (reqwest::Url::parse(a), reqwest::Url::parse(b)) {
        (Ok(a), Ok(b)) => a.origin() == b.origin(),
        _ => false,
    }
}

/// Creates or updates a provider. Names are unique (case-insensitive).
///
/// A key is never sent to another server than the one it was entered for: when the address
/// moves to another one, the reference is cleared and the caller removes the stored secret.
pub fn upsert(db: &Db, input: &ProviderInput) -> Result<ProviderConfig> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(CoreError::InvalidInput("The name is required.".into()));
    }
    let fixed = input.kind.fixed_address();
    let base_url = fixed.map_or_else(|| normalize_base_url(&input.base_url), |a| Ok(a.to_owned()))?;
    if input.max_parallel.is_some_and(|n| !(1..=MAX_PARALLEL).contains(&n)) {
        return Err(CoreError::InvalidInput(format!(
            "The number of answers at the same time must be between 1 and {MAX_PARALLEL}."
        )));
    }
    let conn = db.conn()?;

    let clash: Option<i64> = conn
        .query_row(
            "SELECT id FROM providers WHERE name = ?1 AND id IS NOT ?2",
            (name, input.id),
            |r| r.get(0),
        )
        .optional()?;
    if clash.is_some() {
        return Err(CoreError::AlreadyExists(format!(
            "A provider is already named “{name}”."
        )));
    }

    let kind = input.kind.as_str();
    let mut same = conn.prepare("SELECT id FROM providers WHERE kind = ?1")?;
    let same = same.query_map([kind], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
    let was: Option<String> = conn.query_row("SELECT kind FROM providers WHERE id = ?1", [input.id], |r| r.get(0)).optional()?;
    let was = was.map(|k| ProviderKind::parse(&k)).transpose()?;
    if fixed.is_some() && same.iter().any(|id| Some(*id) != input.id) {
        return Err(CoreError::AlreadyExists("This provider is already in the list: there can only be one of this type.".into()));
    }
    if was.is_some_and(|w| w != input.kind && (fixed.is_some() || w.fixed_address().is_some())) {
        return Err(CoreError::InvalidInput("Antigravity and ChatGPT cannot take the place of another provider, nor the other way round: add a new one.".into()));
    }
    // Turned on by the user, once they have read what it does or signed in.
    let enabled = i64::from(input.enabled && !(fixed.is_some() && input.id.is_none()));
    let row = match input.id {
        None => conn.query_row(
            &format!(
                "INSERT INTO providers (kind, name, base_url, enabled, max_parallel, secret_ref) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 RETURNING {COLUMNS}"
            ),
            // At once: the vault may already hold a sign-in, from before a backup was put back.
            (kind, name, &base_url, enabled, input.max_parallel, (input.kind == ProviderKind::Chatgpt).then(|| chatgpt::reference(&base_url))),
            from_row,
        )?,
        Some(id) => {
            let missing = || CoreError::NotFound(format!("Provider {id} not found."));
            let current: String = conn
                .query_row("SELECT base_url FROM providers WHERE id = ?1", [id], |r| r.get(0))
                .optional()?
                .ok_or_else(missing)?;
            conn.query_row(
                &format!(
                    "UPDATE providers SET kind = ?1, name = ?2, base_url = ?3, enabled = ?4, max_parallel = ?7,
                            secret_ref = CASE WHEN ?6 THEN secret_ref END
                     WHERE id = ?5 RETURNING {COLUMNS}"
                ),
                (kind, name, &base_url, enabled, id, same_server(&current, &base_url), input.max_parallel),
                from_row,
            )
            .optional()?
            .ok_or_else(missing)?
        }
    };
    Ok(row)
}

/// Records (or clears) the reference of the key of a provider in the vault.
pub fn set_secret_ref(db: &Db, id: i64, secret_ref: Option<&str>) -> Result<ProviderConfig> {
    let conn = db.conn()?;
    conn.query_row(
        &format!("UPDATE providers SET secret_ref = ?1 WHERE id = ?2 RETURNING {COLUMNS}"),
        (secret_ref, id),
        from_row,
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("Provider {id} not found.")))
}

/// Deletes the row and returns it (the caller removes the stored secret).
pub fn delete(db: &Db, id: i64) -> Result<ProviderConfig> {
    let conn = db.conn()?;
    conn.query_row(&format!("DELETE FROM providers WHERE id = ?1 RETURNING {COLUMNS}"), [id], from_row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("Provider {id} not found.")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Storage;

    fn setup() -> (tempfile::TempDir, Storage) {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(tmp.path()).unwrap();
        (tmp, st)
    }

    fn input(name: &str, url: &str) -> ProviderInput {
        ProviderInput {
            id: None,
            kind: ProviderKind::Ollama,
            name: name.into(),
            base_url: url.into(),
            enabled: true,
            max_parallel: None,
        }
    }

    #[test]
    fn answers_at_the_same_time() {
        let (_t, st) = setup();
        let mut i = input("x", "http://127.0.0.1:11434");
        let local = upsert(&st.config, &i).unwrap();
        assert_eq!((local.max_parallel, local.parallel()), (None, LOCAL_PARALLEL));
        i.id = Some(local.id);
        i.max_parallel = Some(3);
        upsert(&st.config, &i).unwrap();
        assert_eq!(get(&st.config, local.id).unwrap().parallel(), 3);
        i.max_parallel = None;
        i.base_url = "https://api.example.com/v1".into();
        assert_eq!(upsert(&st.config, &i).unwrap().parallel(), REMOTE_PARALLEL);
        for bad in [0, MAX_PARALLEL + 1] {
            i.max_parallel = Some(bad);
            assert_eq!(upsert(&st.config, &i).unwrap_err().code(), "invalid_input", "{bad}");
        }
    }

    #[test]
    fn every_kind_is_stored() {
        let (_t, st) = setup();
        for kind in [ProviderKind::Ollama, ProviderKind::Openai, ProviderKind::Responses, ProviderKind::Anthropic, ProviderKind::Google, ProviderKind::Antigravity, ProviderKind::Chatgpt] {
            let id = upsert(&st.config, &ProviderInput { kind, ..input(kind.as_str(), "https://h") }).unwrap().id;
            assert_eq!(get(&st.config, id).unwrap().kind, kind);
        }
    }

    #[test]
    fn antigravity_is_alone_and_off() {
        let (_t, st) = setup();
        let mut i = ProviderInput { kind: ProviderKind::Antigravity, max_parallel: Some(8), ..input("Antigravity", "https://elsewhere") };
        let p = upsert(&st.config, &i).unwrap();
        assert_eq!((p.enabled, p.base_url.as_str(), p.parallel()), (false, antigravity::ADDRESS, 1));
        i.id = Some(p.id);
        assert!(upsert(&st.config, &i).unwrap().enabled);
        i.kind = ProviderKind::Google;
        assert_eq!(upsert(&st.config, &i).unwrap_err().code(), "invalid_input");
        let second = ProviderInput { id: None, name: "Two".into(), kind: ProviderKind::Antigravity, ..i.clone() };
        assert_eq!(upsert(&st.config, &second).unwrap_err().code(), "already_exists");
        let other = upsert(&st.config, &input("Other", "http://h")).unwrap();
        let turned = ProviderInput { id: Some(other.id), ..second };
        assert_eq!(upsert(&st.config, &turned).unwrap_err().code(), "already_exists");
    }

    #[test]
    fn chatgpt_has_one_address_and_no_key() {
        let (_t, st) = setup();
        let mut i = ProviderInput { kind: ProviderKind::Chatgpt, ..input("ChatGPT", "https://elsewhere") };
        let p = upsert(&st.config, &i).unwrap();
        assert_eq!((p.enabled, p.base_url.as_str()), (false, chatgpt::ADDRESS));
        assert!(upsert(&st.config, &ProviderInput { name: "Two".into(), ..i.clone() }).is_err());
        // The one of the API keys has the same address: its key must not follow, nor the token.
        (i.id, i.kind) = (Some(p.id), ProviderKind::Responses);
        assert_eq!(upsert(&st.config, &i).unwrap_err().code(), "invalid_input");
        let p = set_secret_ref(&st.config, p.id, Some(&chatgpt::reference("https://nowhere.test"))).unwrap();
        assert_eq!(key(&p).unwrap(), None);
        assert_eq!(check_alone(&p).unwrap_err().to_string(), chatgpt::not_alone().to_string());
        assert!(check_alone(&upsert(&st.config, &input("Other", "http://h")).unwrap()).is_ok());
    }

    #[test]
    fn url_normalization() {
        assert_eq!(normalize_base_url(" http://127.0.0.1:11434/ ").unwrap(), "http://127.0.0.1:11434");
        assert_eq!(normalize_base_url("http://localhost:1234/v1").unwrap(), "http://localhost:1234/v1");
        assert_eq!(normalize_base_url("https://api.example.com/v1/").unwrap(), "https://api.example.com/v1");
        for bad in ["", "localhost:1234", "ftp://x", "http://", "http://h/v1?x=1", "not a url"] {
            assert_eq!(normalize_base_url(bad).unwrap_err().code(), "invalid_input", "{bad}");
        }
    }

    #[test]
    fn create_update_list_delete() {
        let (_t, st) = setup();
        let a = upsert(&st.config, &input("Ollama local", "http://127.0.0.1:11434/")).unwrap();
        assert_eq!(a.base_url, "http://127.0.0.1:11434");
        assert!(a.enabled && !a.has_secret);

        let mut upd = input("Ollama", "http://127.0.0.1:11435");
        upd.id = Some(a.id);
        upd.enabled = false;
        let a2 = upsert(&st.config, &upd).unwrap();
        assert_eq!((a2.id, a2.name.as_str(), a2.enabled), (a.id, "Ollama", false));
        assert!(check_enabled(&a).is_ok());
        assert_eq!(check_enabled(&a2).unwrap_err().code(), "invalid_input");

        let mut b = input("LM Studio", "http://127.0.0.1:1234/v1");
        b.kind = ProviderKind::Openai;
        let b = upsert(&st.config, &b).unwrap();
        assert_eq!(list(&st.config).unwrap().iter().map(|p| p.id).collect::<Vec<_>>(), [a.id, b.id]);

        assert_eq!(delete(&st.config, a.id).unwrap().name, "Ollama");
        assert_eq!(get(&st.config, a.id).unwrap_err().code(), "not_found");
        assert_eq!(delete(&st.config, a.id).unwrap_err().code(), "not_found");
    }

    #[test]
    fn names_are_unique_case_insensitive_and_required() {
        let (_t, st) = setup();
        let a = upsert(&st.config, &input("Ollama", "http://h:1")).unwrap();
        assert_eq!(upsert(&st.config, &input("OLLAMA", "http://h:2")).unwrap_err().code(), "already_exists");
        assert_eq!(upsert(&st.config, &input("  ", "http://h:2")).unwrap_err().code(), "invalid_input");
        // Re-saving a provider under its own name is fine.
        let mut same = input("ollama", "http://h:1");
        same.id = Some(a.id);
        assert_eq!(upsert(&st.config, &same).unwrap().name, "ollama");
    }

    #[test]
    fn update_of_missing_provider_is_not_found() {
        let (_t, st) = setup();
        let mut i = input("x", "http://h:1");
        i.id = Some(42);
        assert_eq!(upsert(&st.config, &i).unwrap_err().code(), "not_found");
    }

    #[test]
    fn the_key_does_not_follow_to_another_server() {
        let (_t, st) = setup();
        let id = upsert(&st.config, &input("x", "https://api.example.com/v1")).unwrap().id;
        let kept = |url: &str| {
            let mut i = input("x", "https://api.example.com/v1");
            i.id = Some(id);
            upsert(&st.config, &i).unwrap();
            set_secret_ref(&st.config, id, Some("provider:1")).unwrap();
            i.base_url = url.into();
            let p = upsert(&st.config, &i).unwrap();
            assert_eq!(p.has_secret, get(&st.config, id).unwrap().has_secret);
            p.has_secret
        };
        for same in ["https://api.example.com/v1", "https://API.example.com:443/v2/"] {
            assert!(kept(same), "{same}");
        }
        for other in [
            "http://api.example.com/v1",
            "https://api.example.com:8443/v1",
            "https://api.example.com.evil.test/v1",
            "https://api.example.com@evil.test/v1",
            "https://example.com/v1",
        ] {
            assert!(!kept(other), "{other}");
        }
    }

    #[test]
    fn secret_ref_is_tracked_but_never_serialized() {
        let (_t, st) = setup();
        let a = upsert(&st.config, &input("x", "http://h:1")).unwrap();
        let a = set_secret_ref(&st.config, a.id, Some("provider:1")).unwrap();
        assert!(a.has_secret);
        let json = serde_json::to_string(&a).unwrap();
        assert!(!json.contains("provider:1") && !json.contains("secret_ref"), "{json}");
        assert!(!set_secret_ref(&st.config, a.id, None).unwrap().has_secret);
    }
}
