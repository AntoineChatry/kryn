//! The small model: a second model chosen in Settings (`models.small`) for side work, the
//! titles of the sessions, the messages of commits and the review of commands (`review.rs`). Off until the user chooses one.

use serde::Deserialize;
use tokio_util::sync::CancellationToken;

use crate::error::{CoreError, Result};
use crate::llm::chat::{ChatMessage, ChatRequest, Delta, Finish, chat_stream};
use crate::llm::{Endpoint, http_client, is_local, repeat::REPEATED};
use crate::model_params::Reasoning;
use crate::storage::{Db, Storage, settings};
use crate::{model_params, projects, providers, sessions};

/// Setting read here and written by the interface.
pub const SETTING: &str = "models.small";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmallModel {
    pub provider_id: i64,
    pub model: String,
    #[serde(default)]
    pub titles: bool,
    #[serde(default)]
    pub commits: bool,
    /// Whether it answers for the commands at the Auto level.
    #[serde(default)]
    pub review: bool,
}

/// `None`: no small model chosen.
pub fn chosen(config: &Db) -> Result<Option<SmallModel>> {
    Ok(settings::get(config, SETTING)?
        .and_then(|v| serde_json::from_value::<SmallModel>(v).ok())
        .filter(|s| !s.model.trim().is_empty()))
}

/// What the small model needs to answer: read in the database, then the request is made
/// without holding it.
pub struct Ask {
    project: Option<i64>,
    ep: Endpoint,
    req: ChatRequest,
}

impl Ask {
    /// Address of the server it is sent to.
    pub(crate) fn destination(&self) -> &str {
        &self.ep.base_url
    }
}

fn prepare(st: &Storage, project: Option<i64>, small: &SmallModel, system: &str, user: String) -> Result<Ask> {
    let p = providers::get(&st.config, small.provider_id)
        .map_err(|_| CoreError::InvalidInput("The provider of the small model no longer exists: choose another one in Settings.".into()))?;
    providers::check_enabled(&p)?;
    // A title is asked by Kryn, not by the user.
    providers::check_alone(&p)?;
    projects::check_provider(&st.data, project, &p)?;
    let params = model_params::get(&st.config, p.id, &small.model)?;
    let ep = Endpoint::new(&p, providers::key(&p)?);
    let req = ChatRequest {
        model: small.model.clone(),
        messages: vec![ChatMessage::System(system.into()), ChatMessage::User(user.as_str().into())],
        params,
        tools: vec![],
    };
    Ok(Ask { project, ep, req })
}

/// The question about a command. A local model answers at once and always the same: its
/// reasoning takes much longer and was not found to judge better.
pub(crate) fn review_request(st: &Storage, project: Option<i64>, small: &SmallModel, system: &str, text: String) -> Result<Ask> {
    let mut ask = prepare(st, project, small, system, text)?;
    if is_local(&ask.ep.base_url) {
        ask.req.params.reasoning = Some(Reasoning::None);
        ask.req.params.temperature = Some(0.0);
    }
    Ok(ask)
}

/// The text of the answer, its reasoning left out.
pub async fn answer(db: &Db, ask: Ask) -> Result<String> {
    let client = http_client();
    projects::check_model(db, &client, ask.project, &ask.ep, &ask.req.model).await?;
    let mut text = String::new();
    let out = chat_stream(&client, &ask.ep, &ask.req, &CancellationToken::new(), &mut |d| {
        if let Delta::Text(t) = d {
            text.push_str(&t);
        }
    })
    .await?;
    if out.finish == Finish::Completed(Some(REPEATED.into())) {
        return Err(CoreError::InvalidInput("The small model repeated the same passage without end: try again, or choose another one in Settings.".into()));
    }
    // Some models write their reasoning in the text.
    let text = match text.rfind("</think>") {
        Some(i) => text[i + "</think>".len()..].to_owned(),
        None => text,
    };
    Ok(text.trim().to_owned())
}

fn cut(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_owned() } else { format!("{}…", s.chars().take(n).collect::<String>()) }
}

const TITLE_PROMPT: &str = "Write a title for the conversation below: at most 6 words, in the language of the user. \
Answer with the title only: no quotes, no final period, no explanation.";

/// For a session whose title is still the one taken from its first message: the request that
/// writes a better one. `None`: nothing to do (renamed by the user, no answer yet, option off).
pub fn title_request(st: &Storage, session_id: i64) -> Result<Option<(Ask, String)>> {
    let Some(small) = chosen(&st.config)?.filter(|s| s.titles) else { return Ok(None) };
    let session = sessions::get(&st.data, session_id)?;
    if session.root_id.is_some() {
        return Ok(None);
    }
    let msgs = sessions::messages(&st.data, session_id)?;
    let (Some(first), Some(reply)) = (
        msgs.iter().find(|m| m.role == "user"),
        msgs.iter().find(|m| m.role == "assistant" && m.status == "done" && !m.content.trim().is_empty()),
    ) else {
        return Ok(None);
    };
    if session.title != sessions::first_title(&st.data, session_id)? {
        return Ok(None);
    }
    let user = format!("User:\n{}\n\nAssistant:\n{}", cut(&first.content, 2000), cut(&reply.content, 1500));
    Ok(Some((prepare(st, session.project_id, &small, TITLE_PROMPT, user)?, session.title)))
}

/// The first line of the answer, without quotes nor Markdown, 60 characters at most.
pub fn clean_title(answer: &str) -> Option<String> {
    let line = answer.lines().map(str::trim).find(|l| !l.is_empty())?;
    let line = line.trim_start_matches(['#', '*', ' ']).trim_end_matches(['*', ' ']);
    let line = line.strip_prefix("Title:").unwrap_or(line).trim();
    let line = line.trim_matches(['"', '\'', '“', '”', '«', '»', '`', ' ']).trim_end_matches('.').trim();
    (!line.is_empty()).then(|| cut(line, 59))
}

const COMMIT_PROMPT: &str = "Write the message of a git commit for the changes below. First line: a summary in the \
imperative mood, 72 characters at most, no final period. If useful, a blank line then a short body saying why. \
Write in English. Answer with the message only, no code block.";

/// The request for the message of a commit of `diff` (what will be committed) in this project.
pub fn commit_request(st: &Storage, project: i64, diff: &str) -> Result<Ask> {
    let small = chosen(&st.config)?
        .filter(|s| s.commits)
        .ok_or_else(|| CoreError::InvalidInput("Choose a small model for the commit messages in Settings.".into()))?;
    if diff.trim().is_empty() {
        return Err(CoreError::InvalidInput("Choose the changes to commit first.".into()));
    }
    prepare(st, Some(project), &small, COMMIT_PROMPT, cut(diff, 12_000))
}

/// The message without a code block around it.
pub fn clean_commit(answer: &str) -> String {
    let t = answer.trim();
    let t = t.strip_prefix("```").map_or(t, |r| r.split_once('\n').map_or(r, |(_, rest)| rest));
    t.strip_suffix("```").unwrap_or(t).trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_cleaned() {
        assert_eq!(clean_title("\n\"Fix the parser.\"\n"), Some("Fix the parser".into()));
        assert_eq!(clean_title("## **Title: Réparer le parseur**"), Some("Réparer le parseur".into()));
        assert_eq!(clean_title("« Plan de test »"), Some("Plan de test".into()));
        assert_eq!(clean_title("  \n "), None);
        assert_eq!(clean_title(&"a".repeat(80)).unwrap().chars().count(), 60);
    }

    #[tokio::test]
    async fn an_answer_that_repeats_itself_is_not_used() {
        let server = wiremock::MockServer::start().await;
        let line = serde_json::json!({"message": {"role": "assistant", "content": "Fix the parser. "}, "done": false}).to_string() + "\n";
        wiremock::Mock::given(wiremock::matchers::path("/api/chat"))
            .respond_with(wiremock::ResponseTemplate::new(200).set_body_raw(line.repeat(2000), "application/x-ndjson"))
            .mount(&server)
            .await;
        let ep = Endpoint { kind: providers::ProviderKind::Ollama, base_url: server.uri(), api_key: None };
        let req = ChatRequest { model: "m".into(), messages: vec![], params: Default::default(), tools: vec![] };
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(tmp.path()).unwrap();
        assert!(answer(&st.data, Ask { project: None, ep, req }).await.unwrap_err().to_string().contains("without end"));
    }

    #[tokio::test]
    async fn nothing_of_a_local_project_goes_to_a_remote_model() {
        let server = wiremock::MockServer::start().await;
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(&tmp.path().join("data")).unwrap();
        let p = projects::add(&st.data, tmp.path()).unwrap().id;
        projects::set_local_only(&st.data, p, true).unwrap();
        let provider = |url: &str| {
            let input = serde_json::from_value(serde_json::json!({ "kind": "ollama", "name": url, "baseUrl": url, "enabled": true })).unwrap();
            providers::upsert(&st.config, &input).unwrap().id
        };
        let choose = |id: i64, model: &str| settings::set(&st.config, SETTING, &serde_json::json!({ "providerId": id, "model": model, "commits": true })).unwrap();

        choose(provider("https://models.example.com"), "m");
        let refused = |r: Result<Ask>| r.map(|_| ()).unwrap_err().to_string();
        assert!(refused(commit_request(&st, p, "diff")).contains("only uses local models"));
        // The address is local, the model is not.
        choose(provider(&server.uri()), "m:cloud");
        let ask = commit_request(&st, p, "diff").unwrap();
        assert!(answer(&st.data, ask).await.unwrap_err().to_string().contains("only uses local models"));
        assert!(server.received_requests().await.unwrap().is_empty());
    }

    #[test]
    fn commit_messages_lose_their_block() {
        assert_eq!(clean_commit("```\nAdd a test\n\nWhy.\n```"), "Add a test\n\nWhy.");
        assert_eq!(clean_commit("```text\nAdd a test\n```"), "Add a test");
        assert_eq!(clean_commit(" Add a test "), "Add a test");
    }
}
