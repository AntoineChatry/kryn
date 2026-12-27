//! Generation parameters per model (docs/DESIGN.md §4.5).
//!
//! Every field is optional: `None` means "not sent", so the server's own default (or
//! the model's Modelfile / LM Studio preset) applies. Only what the user set is stored.

use std::collections::HashMap;

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::providers::{self, ProviderKind};
use crate::storage::Db;
use crate::{CoreError, Result};

/// Idle timeout used when none is set: maximum wait for the server's next bytes
/// (includes loading the model before the first token).
pub const DEFAULT_TIMEOUT_SECS: u64 = 300;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_p: Option<f64>,
    /// Maximum tokens generated (`num_predict` for Ollama, `max_tokens` otherwise).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u64>,
    /// Context window loaded by Ollama (`num_ctx`). Ollama only: the OpenAI API has no
    /// such parameter (LM Studio sets it when the model is loaded).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_ctx: Option<u64>,
    /// Client-side idle timeout in seconds (not sent to the server).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
    /// Whether tools are offered to the model (not sent as such). `None`: as declared by
    /// the server; many servers declare nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
    /// How much the model reasons before it answers. A server may refuse a level that its
    /// model does not have.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<Reasoning>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reasoning {
    None,
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl ModelParams {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn timeout_secs(&self) -> u64 {
        self.timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS)
    }

    /// Checks ranges and that every field is supported by the provider kind.
    pub fn validate(&self, kind: ProviderKind) -> Result<()> {
        let bad = |m: &str| Err(CoreError::InvalidInput(m.into()));
        if kind == ProviderKind::Anthropic && (self.temperature.is_some() || self.top_p.is_some()) {
            return bad("Anthropic no longer accepts Temperature nor Top P: leave them empty.");
        }
        if kind == ProviderKind::Antigravity {
            let only = Self { reasoning: self.reasoning, ..Self::default() };
            let known = matches!(self.reasoning, None | Some(Reasoning::Low | Reasoning::Medium | Reasoning::High | Reasoning::Xhigh));
            if *self != only || !known {
                return bad("Only the level of thinking can be set for Antigravity.");
            }
        }
        if kind == ProviderKind::Chatgpt && (self.temperature.is_some() || self.top_p.is_some() || self.max_tokens.is_some()) {
            return bad("OpenAI does not take Temperature, Top P nor Max output tokens with a ChatGPT plan: leave them empty.");
        }
        if let Some(t) = self.temperature
            && !(0.0..=2.0).contains(&t)
        {
            return bad("Temperature: between 0 and 2.");
        }
        if let Some(p) = self.top_p
            && !(p > 0.0 && p <= 1.0)
        {
            return bad("Top P: above 0 and at most 1.");
        }
        if let Some(m) = self.max_tokens
            && !(1..=1_000_000).contains(&m)
        {
            return bad("Max output tokens: between 1 and 1,000,000.");
        }
        if let Some(c) = self.num_ctx {
            if kind != ProviderKind::Ollama {
                return bad("The context (num_ctx) can only be set for Ollama: in LM Studio, it is chosen when the model is loaded.");
            }
            if !(256..=2_097_152).contains(&c) {
                return bad("Context (num_ctx): between 256 and 2,097,152 tokens.");
            }
        }
        if let Some(t) = self.timeout_secs
            && !(10..=3600).contains(&t)
        {
            return bad("Idle timeout: between 10 and 3600 seconds.");
        }
        Ok(())
    }
}

/// Parameters of a model; empty when never set.
pub fn get(db: &Db, provider_id: i64, model: &str) -> Result<ModelParams> {
    let raw: Option<String> = db
        .conn()?
        .query_row(
            "SELECT params FROM model_params WHERE provider_id = ?1 AND model = ?2",
            (provider_id, model),
            |r| r.get(0),
        )
        .optional()?;
    Ok(match raw {
        Some(s) => serde_json::from_str(&s)?,
        None => ModelParams::default(),
    })
}

/// The `tools` setting of every model of a provider that has one.
pub fn tools_settings(db: &Db, provider_id: i64) -> Result<HashMap<String, bool>> {
    let conn = db.conn()?;
    let mut st = conn.prepare("SELECT model, params FROM model_params WHERE provider_id = ?1")?;
    let rows = st.query_map([provider_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = HashMap::new();
    for row in rows {
        let (model, params) = row?;
        // An unreadable row only concerns its model: the others must still be listed.
        if let Some(t) = serde_json::from_str::<ModelParams>(&params).ok().and_then(|p| p.tools) {
            out.insert(model, t);
        }
    }
    Ok(out)
}

/// Saves the parameters of a model (validated against the provider kind). Saving
/// empty parameters removes the row.
pub fn set(db: &Db, provider_id: i64, model: &str, params: &ModelParams) -> Result<ModelParams> {
    let provider = providers::get(db, provider_id)?;
    if model.trim().is_empty() {
        return Err(CoreError::InvalidInput("Missing model.".into()));
    }
    params.validate(provider.kind)?;
    let conn = db.conn()?;
    if params.is_empty() {
        conn.execute("DELETE FROM model_params WHERE provider_id = ?1 AND model = ?2", (provider_id, model))?;
    } else {
        conn.execute(
            "INSERT INTO model_params (provider_id, model, params) VALUES (?1, ?2, ?3)
             ON CONFLICT (provider_id, model) DO UPDATE SET params = excluded.params,
               updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
            (provider_id, model, serde_json::to_string(params)?),
        )?;
    }
    Ok(params.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{ProviderInput, ProviderKind};
    use crate::storage::Storage;

    fn setup(kind: ProviderKind) -> (tempfile::TempDir, Storage, i64) {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(tmp.path()).unwrap();
        let p = providers::upsert(
            &st.config,
            &ProviderInput { id: None, kind, name: "p".into(), base_url: "http://127.0.0.1:1".into(), enabled: true, max_parallel: None },
        )
        .unwrap();
        (tmp, st, p.id)
    }

    #[test]
    fn round_trip_update_and_clear() {
        let (_t, st, id) = setup(ProviderKind::Ollama);
        assert!(get(&st.config, id, "m").unwrap().is_empty());
        let p = ModelParams { temperature: Some(0.2), num_ctx: Some(8192), ..Default::default() };
        set(&st.config, id, "m", &p).unwrap();
        assert_eq!(get(&st.config, id, "m").unwrap(), p);
        // Only the set fields are stored.
        let raw: String =
            st.config.conn().unwrap().query_row("SELECT params FROM model_params", [], |r| r.get(0)).unwrap();
        assert_eq!(raw, r#"{"temperature":0.2,"numCtx":8192}"#);

        let p2 = ModelParams { top_p: Some(0.9), reasoning: Some(Reasoning::Xhigh), ..Default::default() };
        set(&st.config, id, "m", &p2).unwrap();
        assert_eq!(get(&st.config, id, "m").unwrap(), p2);
        assert!(get(&st.config, id, "other").unwrap().is_empty());

        set(&st.config, id, "m", &ModelParams::default()).unwrap();
        let n: i64 = st.config.conn().unwrap().query_row("SELECT count(*) FROM model_params", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn tools_settings_of_a_provider() {
        let (_t, st, id) = setup(ProviderKind::Openai);
        let with = |tools| ModelParams { tools, ..Default::default() };
        set(&st.config, id, "a", &with(Some(true))).unwrap();
        set(&st.config, id, "b", &with(Some(false))).unwrap();
        set(&st.config, id, "c", &ModelParams { top_p: Some(0.5), ..Default::default() }).unwrap();
        let bad = "INSERT INTO model_params (provider_id, model, params) VALUES (?1, 'd', '{\"maxTokens\":-1}')";
        st.config.conn().unwrap().execute(bad, [id]).unwrap();
        let t = tools_settings(&st.config, id).unwrap();
        assert_eq!(t, HashMap::from([("a".to_owned(), true), ("b".to_owned(), false)]));
        assert!(tools_settings(&st.config, id + 1).unwrap().is_empty());
    }

    #[test]
    fn validation() {
        let ok = |p: ModelParams, k| p.validate(k).is_ok();
        let o = ProviderKind::Ollama;
        assert!(ok(ModelParams { temperature: Some(0.0), top_p: Some(1.0), max_tokens: Some(1), timeout_secs: Some(10), ..Default::default() }, o));
        assert!(!ok(ModelParams { temperature: Some(2.5), ..Default::default() }, o));
        assert!(!ok(ModelParams { top_p: Some(0.0), ..Default::default() }, o));
        assert!(!ok(ModelParams { max_tokens: Some(0), ..Default::default() }, o));
        assert!(!ok(ModelParams { num_ctx: Some(100), ..Default::default() }, o));
        assert!(!ok(ModelParams { timeout_secs: Some(5), ..Default::default() }, o));
        assert!(ok(ModelParams { num_ctx: Some(8192), ..Default::default() }, o));
        // num_ctx is not an OpenAI-compatible parameter.
        assert!(!ok(ModelParams { num_ctx: Some(8192), ..Default::default() }, ProviderKind::Openai));
        let agy = ProviderKind::Antigravity;
        assert!(ok(ModelParams::default(), agy) && ok(ModelParams { reasoning: Some(Reasoning::Xhigh), ..Default::default() }, agy));
        assert!(!ok(ModelParams { reasoning: Some(Reasoning::Max), ..Default::default() }, agy));
        assert!(!ok(ModelParams { tools: Some(false), ..Default::default() }, agy));
        assert!(ok(ModelParams { max_tokens: Some(512), ..Default::default() }, ProviderKind::Openai));
    }

    #[test]
    fn refused_values_are_not_stored_and_provider_delete_cascades() {
        let (_t, st, id) = setup(ProviderKind::Openai);
        assert!(set(&st.config, id, "m", &ModelParams { num_ctx: Some(4096), ..Default::default() }).is_err());
        set(&st.config, id, "m", &ModelParams { temperature: Some(1.0), ..Default::default() }).unwrap();
        providers::delete(&st.config, id).unwrap();
        let n: i64 = st.config.conn().unwrap().query_row("SELECT count(*) FROM model_params", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }
}
