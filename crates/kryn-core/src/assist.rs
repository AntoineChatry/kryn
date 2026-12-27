//! The small model: a second model chosen in Settings (`models.small`) for side work, the
//! titles of the sessions and the messages of commits. Off until the user chooses one.

use serde::Deserialize;
use tokio_util::sync::CancellationToken;

use crate::error::{CoreError, Result};
use crate::llm::chat::{ChatMessage, ChatRequest, Delta, Finish, chat_stream};
use crate::llm::{Endpoint, http_client, repeat::REPEATED};
use crate::storage::{Db, Storage, settings};
use crate::{model_params, providers, sessions};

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
    ep: Endpoint,
    req: ChatRequest,
}

fn prepare(st: &Storage, small: &SmallModel, system: &str, user: String) -> Result<Ask> {
    let p = providers::get(&st.config, small.provider_id)
        .map_err(|_| CoreError::InvalidInput("The provider of the small model no longer exists: choose another one in Settings.".into()))?;
    providers::check_enabled(&p)?;
    // A title is asked by Kryn, not by the user.
    providers::check_alone(&p)?;
    let params = model_params::get(&st.config, p.id, &small.model)?;
    let ep = Endpoint::new(&p, providers::key(&p)?);
    let req = ChatRequest {
        model: small.model.clone(),
        messages: vec![ChatMessage::System(system.into()), ChatMessage::User(user.as_str().into())],
        params,
        tools: vec![],
    };
    Ok(Ask { ep, req })
}

/// The text of the answer, its reasoning left out.
pub async fn answer(ask: Ask) -> Result<String> {
    let mut text = String::new();
    let out = chat_stream(&http_client(), &ask.ep, &ask.req, &CancellationToken::new(), &mut |d| {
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
    Ok(Some((prepare(st, &small, TITLE_PROMPT, user)?, session.title)))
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

/// The request for the message of a commit of `diff` (what will be committed).
pub fn commit_request(st: &Storage, diff: &str) -> Result<Ask> {
    let small = chosen(&st.config)?
        .filter(|s| s.commits)
        .ok_or_else(|| CoreError::InvalidInput("Choose a small model for the commit messages in Settings.".into()))?;
    if diff.trim().is_empty() {
        return Err(CoreError::InvalidInput("Choose the changes to commit first.".into()));
    }
    prepare(st, &small, COMMIT_PROMPT, cut(diff, 12_000))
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
        assert!(answer(Ask { ep, req }).await.unwrap_err().to_string().contains("without end"));
    }

    #[test]
    fn commit_messages_lose_their_block() {
        assert_eq!(clean_commit("```\nAdd a test\n\nWhy.\n```"), "Add a test\n\nWhy.");
        assert_eq!(clean_commit("```text\nAdd a test\n```"), "Add a test");
        assert_eq!(clean_commit(" Add a test "), "Add a test");
    }
}
