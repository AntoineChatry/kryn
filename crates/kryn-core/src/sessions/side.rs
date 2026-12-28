//! A question asked beside a session: answered with its whole conversation, by its model,
//! without a tool. Neither is stored, the session does not know about them: only what the
//! answer used is, for the statistics and the costs.
//!
//! The request starts exactly like the next one of the session (same instructions, tools and
//! messages), the question comes at the end: the cache of the provider serves both. This is
//! why the tools are declared, though none runs.

use super::*;

const NOTE: &str = "[Side question from the user, apart from your work. Answer it from what this conversation already says, \
in the language of the question. Do not call any tool: none would run. If the answer needs one, say what you would have to look at. \
It changes nothing in your work.]";

/// A question already asked beside this session, with its answer.
#[derive(Debug, Clone, Deserialize)]
pub struct Exchange {
    pub question: String,
    pub answer: String,
    /// Server that gave the answer: it may quote a secret file, no other one gets it.
    pub destination: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SideEvent {
    /// Waits for other answers of the provider to end, or no longer does.
    Queued { queued: bool },
    /// As `SessionEvent::Retry`.
    Retry { seconds: Option<u64>, error: String },
    /// The model reasons before it answers.
    Thinking,
    Text { text: String },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SideAnswer {
    pub text: String,
    /// See `Exchange`.
    pub destination: String,
    /// It called a tool instead of answering, or as well: not run.
    pub wanted_tools: bool,
    pub stopped: bool,
    /// The answer reached the limit of tokens.
    pub cut: bool,
    /// Kryn cut it: the model repeated itself.
    pub repeated: bool,
    pub prompt_tokens: Option<u64>,
    pub cached_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub total_ms: u64,
}

impl SideAnswer {
    fn stopped(ep: &Endpoint) -> Self {
        Self { text: String::new(), destination: ep.base_url.clone(), wanted_tools: false, stopped: true, cut: false, repeated: false, prompt_tokens: None, cached_tokens: None, completion_tokens: None, total_ms: 0 }
    }
}

/// What an answer used, with the names of `Message`. No `metrics`: it failed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SideUse {
    /// `question`, or `summary` of the conversation (see `sessions::summary`).
    pub kind: String,
    pub provider_name: String,
    pub model: String,
    pub metrics: Option<Metrics>,
}

fn record(db: &Db, session: &Session, kind: &str, status: &str, metrics: Option<&Metrics>) -> Result<()> {
    db.conn()?.execute(
        "INSERT INTO side_answers (session_id, kind, provider_name, model, status, metrics) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (session.id, kind, &session.provider_name, &session.model, status, metrics.map(serde_json::to_string).transpose()?),
    )?;
    Ok(())
}

/// Of all the side questions and summaries of a session, also those the interface no longer shows.
pub fn uses(db: &Db, session: i64) -> Result<Vec<SideUse>> {
    let conn = db.conn()?;
    let mut st = conn.prepare("SELECT provider_name, model, metrics, kind FROM side_answers WHERE session_id = ?1 ORDER BY id")?;
    let rows = st.query_map([session], |r| {
        let metrics: Option<String> = r.get(2)?;
        Ok(SideUse { kind: r.get(3)?, provider_name: r.get(0)?, model: r.get(1)?, metrics: metrics.and_then(|m| serde_json::from_str(&m).ok()) })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Of the earlier questions and answers, the last ones are sent up to this many characters: they
/// are not counted in the room left in the context.
const EARLIER_CHARS: usize = 12_000;

/// The earlier exchanges to send: of the same server, the last ones, the very last one in any case.
/// Of an answer that ends with copies of a passage, one is sent, and counted.
fn recent(earlier: &[Exchange], destination: &str) -> Vec<Exchange> {
    let mut size = 0;
    let mut out: Vec<_> = earlier
        .iter()
        .rev()
        .filter(|e| e.destination == destination)
        .cloned()
        .map(|mut e| {
            keep_one(&mut e.answer, IN_TEXT);
            e
        })
        .enumerate()
        .take_while(|(n, e)| {
            size += e.question.len() + e.answer.len();
            *n == 0 || size <= EARLIER_CHARS
        })
        .map(|(_, e)| e)
        .collect();
    out.reverse();
    out
}

/// What is asked beside the session.
#[derive(Clone, Copy)]
pub(super) enum Asked<'a> {
    Question { text: &'a str, earlier: &'a [Exchange] },
    /// `up_to`: receives the last message that the summary will replace, and the last one read.
    Summary { prompt: &'a str, up_to: &'a std::sync::OnceLock<(i64, i64)> },
}

async fn request(requests: &mut Requests<'_>, what: Asked<'_>) -> Result<ChatRequest> {
    let (db, ep) = (requests.db, requests.ep);
    let (question, earlier) = match what {
        Asked::Question { text, earlier } => (text, earlier),
        Asked::Summary { prompt, .. } => (prompt, &[][..]),
    };
    // Read now: the session may have gone on while this waited.
    let mut history = requests.history()?;
    let old = requests.excess(&history).await;
    if !old.is_empty() {
        requests.leave_out(&old, &mut history)?;
    }
    if let Asked::Summary { up_to, .. } = what {
        let first = requests.first(&history);
        let size = requests.context(&history).await.or(requests.params.num_ctx);
        if summary::too_long(&history[first..], &requests.session.model, &ep.base_url, size, requests.besides()) {
            return Err(CoreError::InvalidInput("This conversation no longer fits in the context of the model: it cannot summarize it whole. Choose a model with a larger context for the summary.".into()));
        }
        match summary::cut(&history, first, summary::budget(size), &ep.base_url) {
            Some(id) => _ = up_to.set((id, history.last().map_or(id, |s| s.msg.id))),
            None => return Err(CoreError::InvalidInput("There is nothing to summarize yet: the conversation is still short.".into())),
        }
    }
    let earlier = recent(earlier, &ep.base_url);
    let asked = |q: &str| match what {
        Asked::Question { .. } => format!("{NOTE}\n\n{q}"),
        Asked::Summary { .. } => q.to_owned(),
    };
    // As the next message of the user would be, with the notes of Kryn (another agent answered
    // before, changes were undone).
    let now: String = db.conn()?.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |r| r.get(0))?;
    history.push(Stored::said(requests.session.id, asked(earlier.first().map_or(question, |e| &e.question)), now));
    let with_tools = requests.offer.with_tools;
    let mut req = requests.build(history).await?;
    for (n, e) in earlier.iter().enumerate() {
        req.messages.push(ChatMessage::Assistant {
            content: e.answer.clone(),
            tool_calls: vec![],
            reasoning: (with_tools && llm::is_deepseek(&ep.base_url)).then(String::new),
            reasoning_details: vec![],
        });
        let next = asked(earlier.get(n + 1).map_or(question, |e| &e.question));
        req.messages.push(ChatMessage::User(UserContent { text: next, images: vec![] }));
    }
    Ok(req)
}

/// `earlier`: the questions before this one, kept by the interface.
#[allow(clippy::too_many_arguments)]
pub async fn ask<'p>(
    st: &Storage,
    client: &HttpClient,
    ep: &Endpoint,
    params: &ModelParams,
    project: impl Into<Option<&'p Project>>,
    session: &Session,
    question: &str,
    earlier: &[Exchange],
    servers: &Servers,
    slots: &Slots,
    cancel: &CancellationToken,
    emit: &(dyn Fn(SideEvent) + Send + Sync),
) -> Result<SideAnswer> {
    if question.trim().is_empty() {
        return Err(CoreError::InvalidInput("Empty message.".into()));
    }
    answer(st, client, ep, params, project.into(), session, Asked::Question { text: question, earlier }, servers, slots, cancel, emit).await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn answer(
    st: &Storage,
    client: &HttpClient,
    ep: &Endpoint,
    params: &ModelParams,
    project: Option<&Project>,
    session: &Session,
    what: Asked<'_>,
    servers: &Servers,
    slots: &Slots,
    cancel: &CancellationToken,
    emit: &(dyn Fn(SideEvent) + Send + Sync),
) -> Result<SideAnswer> {
    let db = &st.data;
    let version = slots.version(session.provider_id);
    let own = session.agent.as_ref().map_or("the assistant of Kryn".to_owned(), |a| a.name.clone());
    let root = place(db, session)?;
    let instr = project.and_then(|p| instructions(p).ok());
    let plan = plans::made_by(db, session.id)?;
    let offer = offer(st, client, ep, params, session, root.as_deref(), plan, servers, cancel).await?.map_err(CoreError::InvalidInput)?;
    let mut requests = Requests::new(db, client, ep, params, project, instr.as_ref(), session, &own, None, &offer, cancel)?;

    let mut waited = false;
    let slot = slots
        .acquire(session.provider_id, version, cancel, || {
            waited = true;
            emit(SideEvent::Queued { queued: true });
        })
        .await;
    if waited {
        emit(SideEvent::Queued { queued: false });
    }
    let _slot = match slot {
        Ok(slot) => slot,
        Err(Refused::Cancelled) => return Ok(SideAnswer::stopped(ep)),
        Err(Refused::ProviderChanged) => {
            return Err(provider_changed(session));
        }
    };
    let mut total_ms = 0;
    let check_provider = || if slots.version(session.provider_id) == version { Ok(()) } else { Err(provider_changed(session)) };
    let waits = |seconds, error: &str| emit(SideEvent::Retry { seconds, error: error.to_owned() });
    let patience = Patience { check_provider: &check_provider, waits: &waits };
    let (mut text, mut thinking) = (String::new(), false);
    let mut retried = false;
    let out = loop {
        let req = request(&mut requests, what).await?;
        let (mut sent, mut last) = (0, Instant::now());
        let out = stream_patiently(db, session.id, client, ep, &req, cancel, &patience, &mut |d| {
            match d {
                Some(Delta::Text(t)) => text.push_str(&t),
                Some(Delta::Reasoning(_)) if !thinking => {
                    thinking = true;
                    emit(SideEvent::Thinking);
                }
                _ => {}
            }
            if text.len() > sent && last.elapsed() >= DELTA_BATCH {
                emit(SideEvent::Text { text: text[sent..].to_owned() });
                (sent, last) = (text.len(), Instant::now());
            }
        })
        .await;
        match out {
            // As in a turn: asked once again without the images.
            Err(e) if !retried && gives_images(&req.messages) && refused_request(&e.to_string()) => {
                (requests.blind, retried) = (Some(true), true);
            }
            out => break out.map(|(out, ms)| {
                total_ms = ms;
                out
            }),
        }
    };
    let (status, metrics) = match &out {
        Ok(o) => {
            let status = if matches!(o.finish, Finish::Cancelled) { "cancelled" } else { "done" };
            (status, Some(Metrics::of(&o.usage, o.first_token_ms, total_ms, &o.finish, params)))
        }
        Err(_) => ("error", None),
    };
    // The answer is worth more than its count, and the session may just have been deleted.
    let kind = if matches!(what, Asked::Summary { .. }) { "summary" } else { "question" };
    let _ = record(db, session, kind, status, metrics.as_ref());
    let out = out?;
    let (stopped, cut, repeated) = match &out.finish {
        Finish::Cancelled => (true, false, false),
        Finish::Completed(r) => (false, r.as_deref() == Some("length"), r.as_deref() == Some(REPEATED)),
    };
    Ok(SideAnswer {
        text,
        destination: ep.base_url.clone(),
        wanted_tools: !out.tool_calls.is_empty(),
        stopped,
        cut,
        repeated,
        prompt_tokens: out.usage.prompt_tokens,
        cached_tokens: out.usage.cached_tokens,
        completion_tokens: out.usage.completion_tokens,
        total_ms,
    })
}
