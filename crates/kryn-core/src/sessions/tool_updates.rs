//! The updates of the tools of a session, told to its model.
//!
//! A model goes by what it said before: once it has answered that it has no such tool, it may go
//! on saying so although the tool comes with each request.

use std::collections::{BTreeMap, HashSet};

use rusqlite::Transaction;
use serde::Serialize;

use super::{json_col, Stored};
use crate::error::Result;
use crate::storage::Db;

/// Names told at most, of those added and of those taken away.
const NAMES: usize = 30;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolUpdate {
    pub id: i64,
    /// Last message of the session when it was made: told with the next one of the user.
    pub after: i64,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

/// Nothing to tell before the first message, nor if nothing changed.
pub(super) fn add(tx: &Transaction<'_>, session_id: i64, before: &[String], now: &[String]) -> Result<()> {
    let without = |a: &[String], b: &[String]| -> Vec<String> { a.iter().filter(|t| !b.contains(t)).cloned().collect() };
    let (added, removed) = (without(now, before), without(before, now));
    if added.is_empty() && removed.is_empty() {
        return Ok(());
    }
    tx.execute(
        "INSERT INTO tool_updates (session_id, after, added, removed)
         SELECT ?1, MAX(id), ?2, ?3 FROM messages WHERE session_id = ?1 HAVING MAX(id) IS NOT NULL",
        (session_id, serde_json::to_string(&added)?, serde_json::to_string(&removed)?),
    )?;
    Ok(())
}

/// The oldest first.
pub fn list(db: &Db, session_id: i64) -> Result<Vec<ToolUpdate>> {
    let conn = db.conn()?;
    let mut st = conn.prepare("SELECT id, after, added, removed FROM tool_updates WHERE session_id = ?1 ORDER BY id")?;
    let all = st.query_map([session_id], |r| {
        Ok(ToolUpdate { id: r.get(0)?, after: r.get(1)?, added: json_col(2, &r.get::<_, String>(2)?)?, removed: json_col(3, &r.get::<_, String>(3)?)? })
    })?;
    Ok(all.collect::<rusqlite::Result<_>>()?)
}

/// Tells each update with the first message of the user that follows it, or with what Kryn asks
/// (id 0: a side question, a summary). Only what is true of this request: `offered` has the names
/// of its tools.
pub(super) fn tell(updates: &[ToolUpdate], history: &mut [Stored], offered: &HashSet<&str>) {
    let mut notes: BTreeMap<usize, (Vec<&str>, Vec<&str>)> = BTreeMap::new();
    for u in updates {
        let Some(place) = history.iter().position(|s| s.msg.role == "user" && (s.msg.id == 0 || s.msg.id > u.after)) else { continue };
        let (added, removed) = notes.entry(place).or_default();
        added.extend(u.added.iter().map(String::as_str).filter(|t| offered.contains(t)));
        removed.extend(u.removed.iter().map(String::as_str).filter(|t| !offered.contains(t)));
    }
    for (place, (added, removed)) in notes {
        let mut note = String::new();
        for (label, mut names) in [("You now have", added), ("You no longer have", removed)] {
            names.sort_unstable();
            names.dedup();
            if names.is_empty() {
                continue;
            }
            let more = names.len().saturating_sub(NAMES);
            names.truncate(NAMES);
            note.push_str(&format!(" {label}: {}{}.", names.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() }));
        }
        if note.is_empty() {
            continue;
        }
        let text = &mut history[place].msg.content;
        *text = format!(
            "[Note from Kryn: before this message, the user changed your tools.{note} Whatever this conversation or its \
             summary says from before about the tools you have or lack was true then and no longer is: if the user asks, \
             go by this note and by the tools given with this request.]\n\n{text}"
        );
    }
}
