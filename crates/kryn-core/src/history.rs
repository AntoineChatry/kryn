//! Makes room in the context of the model: the oldest results of tools are no longer sent.
//!
//! Rarely and many at once: it changes the beginning of the conversation, which the cache of
//! the provider then no longer serves. So not to exceed the context, or, long before the limit of
//! a large one, when what each later request costs less pays for it (`to_save`).

use crate::error::Result;
use crate::llm::{self, Endpoint};
use crate::providers::ProviderKind;
use crate::sessions::Stored;
use crate::storage::Db;
use crate::tool_calls::ToolCallRecord;

/// Share of the context, in percent, from which results are removed, and the one aimed at.
const FULL: u64 = 80;
const AIM: u64 = 50;
/// Recent results are kept if the old ones bring it below this: closer to the limit, some would
/// have to be removed again at the next request.
const ENOUGH: u64 = 65;
/// From there, even a little room is worth losing the cache.
const URGENT: u64 = 95;
/// The results of the last answers with calls are sent, unless the context is too small for
/// them: then those of the last one only.
const RECENT_ANSWERS: usize = 3;
/// Shorter results are not worth the note that replaces them.
const MIN_CHARS: usize = 1000;

/// A paid server bills the whole conversation again at each answer, though less for what is in its
/// cache. From this size (the default of Anthropic for the same thing), old results are left out.
const LONG: u64 = 100_000;
/// The results of this many last answers with calls are then kept: there is no hurry.
const KEPT_ANSWERS: usize = 10;

/// Between text and tokens, the estimates err on the side of making room: what was added
/// counts for more, what is removed for less.
const ADDED_CHARS: usize = 3;
const REMOVED_CHARS: usize = 4;
/// An image, counted as text: about 1,500 tokens (Anthropic: 64 to 4,784, depending on its size).
const IMAGE_CHARS: usize = 1500 * ADDED_CHARS;

/// What the result of a call weighs in the request, its images included.
fn result_size(c: &ToolCallRecord, destination: &str) -> usize {
    let images = if c.images_for_model(destination) { c.images * IMAGE_CHARS } else { 0 };
    c.result_for_model(destination).len() + images
}

/// At most, for a text of this length.
pub(crate) fn tokens(chars: usize) -> u64 {
    (chars / ADDED_CHARS) as u64
}

/// Tokens of a conversation that the model never counted, rather too few.
/// `besides`: characters sent with it.
pub(crate) fn at_least(history: &[Stored], destination: &str, besides: usize) -> u64 {
    ((history.iter().map(|s| weight(s, destination)).sum::<usize>() + besides) / REMOVED_CHARS) as u64
}

/// What a message weighs in the request, with its calls and attachments, in characters.
pub(crate) fn weight(s: &Stored, destination: &str) -> usize {
    let attached: usize = s.attachments.iter().map(|a| if a.mime.is_some() { IMAGE_CHARS } else { a.content.len() }).sum();
    let calls: usize = s.msg.tool_calls.iter().map(|c| result_size(c, destination) + c.args_for_model(destination).to_string().len()).sum();
    s.msg.content.len() + attached + calls
}

/// Tokens of the next request, from what the server counted for the last answer of this
/// model. `None` if it never counted.
pub(crate) fn next_request(history: &[Stored], model: &str, destination: &str) -> Option<u64> {
    let (at, last, sent) = history.iter().enumerate().rev().find_map(|(i, s)| {
        let m = s.msg.metrics.as_ref()?;
        (s.msg.model.as_deref() == Some(model)).then_some((i, s, m.prompt_tokens?))
    })?;
    let added: usize = history[at..].iter().map(|s| weight(s, destination)).sum();
    // Removed since, for a request that failed.
    let removed: usize = history[..at]
        .iter()
        .flat_map(|s| &s.msg.tool_calls)
        .filter(|c| c.removed_at.as_deref().is_some_and(|r| r > last.msg.created_at.as_str()))
        .map(|c| c.removable_len(destination) + c.images * IMAGE_CHARS)
        .sum();
    Some((sent + tokens(added)).saturating_sub((removed / REMOVED_CHARS) as u64))
}

/// Results that may be left out, the oldest first, with the size this server gets. Changes of files,
/// commits, answers of other agents, refusals and errors stay: they say what happened, or cost a lot.
/// Of a file written whole, its content goes, not its result.
fn removable(history: &[Stored], recent: usize, destination: &str) -> Vec<(i64, usize)> {
    let with_calls: Vec<_> = history.iter().filter(|s| !s.msg.tool_calls.is_empty()).collect();
    let old = &with_calls[..with_calls.len().saturating_sub(recent)];
    old.iter()
        .flat_map(|s| s.msg.tool_calls.iter().map(move |c| (s, c)))
        .filter(|(_, c)| c.removed_at.is_none() && c.status == "done")
        .filter(|(s, c)| c.tool != "write_file" || !s.is_tied())
        .filter(|(_, c)| !matches!(c.tool.as_str(), "edit_file" | "move_file" | "delete_file" | "git_commit" | "propose_plan" | "ask_agent"))
        .map(|(_, c)| (c.id, c.removable_len(destination) + c.images * IMAGE_CHARS))
        .filter(|(_, len)| *len >= MIN_CHARS)
        .collect()
}

/// Whether the user set another context for this model since its last answer.
pub(crate) fn context_changed(history: &[Stored], model: &str, num_ctx: Option<u64>) -> bool {
    let last = history.iter().rev().find(|s| s.msg.model.as_deref() == Some(model)).and_then(|s| s.msg.metrics.as_ref());
    last.is_some_and(|m| m.params.as_ref().and_then(|p| p.num_ctx) != num_ctx)
}

/// Whether there may be something to do, before asking the server for the size of the context.
pub(crate) fn may_make_room(history: &[Stored], model: &str, destination: &str) -> bool {
    !removable(history, 1, destination).is_empty() && next_request(history, model, destination).is_some()
}

/// Calls whose result is to be left out of the next requests, for a context of `size` tokens.
pub(crate) fn to_remove(history: &[Stored], model: &str, destination: &str, size: u64) -> Vec<i64> {
    let Some(next) = next_request(history, model, destination).filter(|n| n * 100 >= size * FULL) else { return vec![] };
    let (mut ids, mut freed) = (vec![], 0);
    let old = removable(history, RECENT_ANSWERS, destination).len();
    for (i, (id, len)) in removable(history, 1, destination).into_iter().enumerate() {
        let left = next.saturating_sub(freed) * 100;
        // Recent ones only if the old ones were not enough, but then down to the aim: one at
        // each request would lose the cache each time.
        if left <= size * AIM || (i == old && left < size * ENOUGH) {
            break;
        }
        ids.push(id);
        freed += (len / REMOVED_CHARS) as u64;
    }
    // So little would only lose the cache, again at each request.
    if freed * 100 < size * 10 && next * 100 < size * URGENT { vec![] } else { ids }
}

/// Calls whose result is no longer worth sending to a paid server, whatever the size of the context.
/// All at once, and only if they are half of the request: what is left is then billed once without
/// the cache, which the next 10 answers or so pay for when the cache costs a tenth.
///
/// Only what can be read again, files written included, and the output of commands. Not a skill, which the work still follows.
/// Nor an image: only the last ones are sent anyway.
pub(crate) fn to_save(history: &[Stored], model: &str, destination: &str) -> Vec<i64> {
    let Some(next) = next_request(history, model, destination).filter(|n| *n >= LONG) else { return vec![] };
    let kept = |id: i64| {
        let c = history.iter().flat_map(|s| &s.msg.tool_calls).find(|c| c.id == id);
        c.is_none_or(|c| c.images > 0 || c.tool == "use_skill" || (c.risk.as_deref() != Some("read") && !matches!(c.tool.as_str(), "run_command" | "write_file")))
    };
    let mut old = removable(history, KEPT_ANSWERS, destination);
    old.retain(|(id, _)| !kept(*id));
    let freed = (old.iter().map(|(_, len)| len).sum::<usize>() / REMOVED_CHARS) as u64;
    if freed * 2 < next { vec![] } else { old.into_iter().map(|(id, _)| id).collect() }
}

/// Whether `to_save` is worth it there. Claude ties its reasoning to what came before it: it would
/// lose that of its last answers.
pub(crate) fn bills_again(ep: &Endpoint, model: &str) -> bool {
    !llm::is_local(&ep.base_url) && ep.kind != ProviderKind::Anthropic && !model.to_lowercase().contains("claude")
}

pub(crate) fn remove(db: &Db, ids: &[i64]) -> Result<()> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    for id in ids {
        tx.execute("UPDATE tool_calls SET removed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?1", [id])?;
        // Never sent again nor shown: data.db does not keep them.
        tx.execute("DELETE FROM call_images WHERE tool_call_id = ?1", [id])?;
    }
    tx.commit()?;
    Ok(())
}
