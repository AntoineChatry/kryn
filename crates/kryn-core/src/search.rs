//! Search in the conversations of every project: titles and messages, without case or accents.
//!
//! No index: the messages are read, the most recent first. An index would keep a second copy
//! of them to follow at each change, for what takes less than a second.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::error::{CoreError, Result};
use crate::storage::Db;

const MAX_SESSIONS: usize = 50;
const MAX_EXCERPTS: usize = 3;
const MAX_QUERY: usize = 200;
/// The database is free for the sessions at work between two groups.
const GROUP: i64 = 200;
/// Characters shown before and after the first word found.
const BEFORE: usize = 50;
const AFTER: usize = 130;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Part {
    pub text: String,
    pub found: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Excerpt {
    /// In the session shown: for an agent it asked, the message that asked.
    pub message_id: i64,
    /// user | assistant
    pub role: String,
    /// From the conversation of an agent asked by the session.
    pub asked: bool,
    pub at: String,
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub session_id: i64,
    pub project_id: Option<i64>,
    pub project: Option<String>,
    pub title: Vec<Part>,
    pub archived: bool,
    pub updated_at: String,
    /// The most recent ones.
    pub excerpts: Vec<Excerpt>,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Results {
    pub sessions: Vec<Found>,
    /// What was searched, without case or accents.
    pub terms: Vec<String>,
    /// Older sessions may match too.
    pub more: bool,
}

/// Without case or accent. Nothing for a combining accent.
fn fold(c: char, mut put: impl FnMut(char)) {
    let base = match c {
        '\u{300}'..='\u{36F}' => return,
        'à'..='å' | 'À'..='Å' | 'ā' | 'ă' | 'ą' | 'Ā' | 'Ă' | 'Ą' => 'a',
        'ç' | 'Ç' | 'ć' | 'č' | 'Ć' | 'Č' => 'c',
        'è'..='ë' | 'È'..='Ë' | 'ē' | 'ę' | 'ě' | 'Ē' | 'Ę' | 'Ě' => 'e',
        'ì'..='ï' | 'Ì'..='Ï' | 'ī' | 'Ī' | 'İ' => 'i',
        'ñ' | 'Ñ' | 'ń' | 'ň' | 'Ń' | 'Ň' => 'n',
        'ò'..='ö' | 'ø' | 'Ò'..='Ö' | 'Ø' | 'ō' | 'ő' | 'Ō' | 'Ő' => 'o',
        'ù'..='ü' | 'Ù'..='Ü' | 'ū' | 'ů' | 'ű' | 'Ū' | 'Ů' | 'Ű' => 'u',
        'ý' | 'ÿ' | 'Ý' | 'Ÿ' => 'y',
        'š' | 'ś' | 'Š' | 'Ś' => 's',
        'ž' | 'ź' | 'ż' | 'Ž' | 'Ź' | 'Ż' => 'z',
        'œ' | 'Œ' => {
            put('o');
            'e'
        }
        '’' => '\'',
        '\u{a0}' | '\u{202f}' | '\n' | '\t' => ' ',
        c if c.is_ascii() => c.to_ascii_lowercase(),
        c => return c.to_lowercase().for_each(put),
    };
    put(base);
}

fn folded(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    s.chars().for_each(|c| fold(c, |f| out.push(f)));
    out
}

/// Words, or what is between quotes as it is.
fn terms(query: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for (n, part) in query.split(['"', '«', '»', '“', '”']).enumerate() {
        let part = folded(part);
        if n % 2 == 1 {
            out.push(part.trim().to_owned());
        } else {
            out.extend(part.split_whitespace().map(str::to_owned));
        }
    }
    let mut seen = HashSet::new();
    out.retain(|t| !t.is_empty() && seen.insert(t.clone()));
    out
}

/// The part of `text` around the first place found, or all of it; `None`: a term is missing.
fn parts(text: &str, terms: &[String], whole: bool) -> Option<Vec<Part>> {
    let plain = folded(text);
    if !terms.iter().all(|t| plain.contains(t.as_str())) {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    // Character of the text that each byte of `plain` comes from.
    let mut from = Vec::with_capacity(plain.len());
    for (n, c) in chars.iter().enumerate() {
        fold(*c, |f| from.extend(std::iter::repeat_n(n, f.len_utf8())));
    }
    let first = terms.iter().filter_map(|t| plain.find(t.as_str())).min().map_or(0, |at| from[at]);
    let (start, end) = if whole { (0, chars.len()) } else { (first.saturating_sub(BEFORE), chars.len().min(first + AFTER)) };
    let mut found = vec![false; end - start];
    for t in terms {
        for (at, _) in plain.match_indices(t.as_str()) {
            let (a, b) = (from[at], from[at + t.len() - 1] + 1);
            if a >= end {
                break;
            }
            (a.max(start)..b.min(end)).for_each(|i| found[i - start] = true);
        }
    }
    let mut out: Vec<Part> = vec![];
    for (c, found) in chars[start..end].iter().zip(found) {
        let c = if c.is_whitespace() { ' ' } else { *c };
        match out.last_mut() {
            Some(p) if p.found == found => p.text.push(c),
            _ => out.push(Part { text: c.into(), found }),
        }
    }
    if start > 0 {
        out.insert(0, Part { text: "…".into(), found: false });
    }
    if end < chars.len() {
        out.push(Part { text: "…".into(), found: false });
    }
    Some(out)
}

/// All the terms in one title or in one message. `stop`: asked now and then, the answer is no
/// longer wanted.
pub fn search(db: &Db, query: &str, stop: &dyn Fn() -> bool) -> Result<Results> {
    if query.chars().count() > MAX_QUERY {
        return Err(CoreError::InvalidInput(format!("Search too long (maximum {MAX_QUERY} characters).")));
    }
    let terms = terms(query);
    // One letter is everywhere.
    if terms.iter().map(|t| t.chars().count()).sum::<usize>() < 2 {
        return Ok(Results::default());
    }
    let mut all: HashMap<i64, Found> = HashMap::new();
    let mut order: Vec<i64> = vec![];
    {
        let conn = db.conn()?;
        let mut st = conn.prepare(
            "SELECT s.id, s.project_id, p.name, s.title, s.archived, s.updated_at FROM sessions s LEFT JOIN projects p ON p.id = s.project_id
             WHERE s.root_id IS NULL ORDER BY s.updated_at DESC, s.id DESC",
        )?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let (id, title): (i64, String) = (r.get(0)?, r.get(3)?);
            let shown = parts(&title, &terms, true);
            if shown.is_some() {
                order.push(id);
            }
            let title = shown.unwrap_or_else(|| vec![Part { text: title, found: false }]);
            let found = Found {
                session_id: id,
                project_id: r.get(1)?,
                project: r.get(2)?,
                title,
                archived: r.get(4)?,
                updated_at: r.get(5)?,
                excerpts: vec![],
            };
            all.insert(id, found);
        }
    }
    let mut more = order.len() > MAX_SESSIONS;
    order.truncate(MAX_SESSIONS);
    let mut chosen: HashSet<i64> = order.iter().copied().collect();
    let mut before = i64::MAX;
    loop {
        if stop() {
            return Ok(Results::default());
        }
        let group: Vec<(i64, i64, String, bool, String, String, i64)> = {
            let conn = db.conn()?;
            let mut st = conn.prepare_cached(
                // `c`: the call of the session that led to this conversation.
                "SELECT COALESCE(s.root_id, s.id), COALESCE(c.message_id, m.id), m.role, s.root_id IS NOT NULL, m.created_at,
                        CASE WHEN m.left_at IS NULL AND o.left_at IS NULL THEN m.content ELSE '' END, m.id
                 FROM messages m JOIN sessions s ON s.id = m.session_id
                 LEFT JOIN tool_calls c ON c.id = s.root_call LEFT JOIN messages o ON o.id = c.message_id
                 WHERE m.id < ?1 ORDER BY m.id DESC LIMIT ?2",
            )?;
            let rows = st.query_map((before, GROUP), |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let Some(last) = group.last() else { break };
        before = last.6;
        for (session, message_id, role, asked, at, content, _) in group {
            // Not there: created since.
            let Some(found) = all.get_mut(&session).filter(|f| f.excerpts.len() < MAX_EXCERPTS) else { continue };
            let Some(parts) = parts(&content, &terms, false) else { continue };
            if !chosen.contains(&session) {
                if order.len() == MAX_SESSIONS {
                    more = true;
                    continue;
                }
                chosen.insert(session);
                order.push(session);
            }
            found.excerpts.push(Excerpt { message_id, role, asked, at, parts });
        }
        if more {
            break;
        }
    }
    Ok(Results { sessions: order.iter().filter_map(|id| all.remove(id)).collect(), terms, more })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Storage;

    fn text(p: &[Part]) -> String {
        p.iter().map(|p| if p.found { format!("[{}]", p.text) } else { p.text.clone() }).collect()
    }

    #[test]
    fn words_and_quotes() {
        assert_eq!(terms("  Été  \"Le Cœur d’Or\" été «a b» fin"), ["ete", "le coeur d'or", "a b", "fin"]);
        assert_eq!(terms("\"non fermé"), ["non ferme"]);
        assert!(terms(" \"\" ").is_empty());
    }

    #[test]
    fn excerpts_keep_the_text_as_it_is_written() {
        let t = |s: &str| terms(s);
        assert_eq!(text(&parts("Le CŒUR de l’Été\nà 日本", &t("coeur ete"), true).unwrap()), "Le [CŒUR] de l’[Été] à 日本");
        // An accent apart from its letter.
        assert_eq!(text(&parts("cafe\u{301} noir", &t("café"), true).unwrap()), "[cafe]\u{301} noir");
        assert_eq!(text(&parts("aaa", &t("aa"), true).unwrap()), "[aa]a");
        assert!(parts("one two", &t("one three"), true).is_none());
        let long = format!("{} needle {}", "é".repeat(500), "x".repeat(500));
        let cut = text(&parts(&long, &t("NEEDLE"), false).unwrap());
        assert!(cut.starts_with("…é") && cut.contains(" [needle] x") && cut.ends_with("x…") && cut.chars().count() < 200, "{cut}");
    }

    fn storage() -> (tempfile::TempDir, Storage) {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(tmp.path()).unwrap();
        st.data.conn().unwrap().execute_batch("INSERT INTO projects (id, name, path) VALUES (1, 'One', 'C:/1'), (2, 'Two', 'C:/2')").unwrap();
        (tmp, st)
    }

    fn session(db: &Db, id: i64, project: i64, title: &str, messages: &[&str]) {
        let conn = db.conn().unwrap();
        conn.execute("INSERT INTO sessions (id, project_id, title, provider_id, provider_name, model) VALUES (?1, ?2, ?3, 1, 'P', 'm')", (id, project, title)).unwrap();
        for m in messages {
            conn.execute("INSERT INTO messages (session_id, role, content, status) VALUES (?1, 'user', ?2, 'done')", (id, m)).unwrap();
        }
    }

    #[test]
    fn every_project_the_recent_ones_first() {
        let (_tmp, st) = storage();
        let db = &st.data;
        session(db, 1, 1, "Cache bug", &["nothing here"]);
        session(db, 2, 1, "Other", &["the cache is full", "of the cache", "cache", "last cache"]);
        session(db, 3, 2, "Third", &["Caché, plein", "gone cache"]);
        session(db, 4, 2, "Asked", &["the cache of an agent"]);
        db.conn()
            .unwrap()
            .execute_batch(
                "UPDATE messages SET left_at = 'x' WHERE content = 'gone cache';
                 INSERT INTO tool_calls (id, session_id, message_id, call_id, tool, args) VALUES (9, 3, (SELECT id FROM messages WHERE content = 'Caché, plein'), 'c', 'ask_agent', '{}');
                 UPDATE sessions SET root_id = 3, root_call = 9, parent_id = 3, parent_call = 9 WHERE id = 4;",
            )
            .unwrap();
        let find = |q: &str| search(db, q, &|| false).unwrap();
        let r = find("cache");
        assert_eq!(r.sessions.iter().map(|s| s.session_id).collect::<Vec<_>>(), [1, 3, 2]);
        assert_eq!((text(&r.sessions[0].title), r.sessions[0].excerpts.len(), r.more), ("[Cache] bug".into(), 0, false));
        let third = &r.sessions[1];
        assert_eq!((third.project.as_deref().unwrap(), third.excerpts.len()), ("Two", 2));
        // That of the agent leads to the message that asked it.
        assert!(third.excerpts[0].asked && !third.excerpts[1].asked);
        assert_eq!(third.excerpts[0].message_id, third.excerpts[1].message_id);
        assert_eq!(r.sessions[2].excerpts.iter().map(|e| text(&e.parts)).collect::<Vec<_>>(), ["last [cache]", "[cache]", "of the [cache]"]);
        // All the words in the same message, not in the same session.
        assert_eq!(find("cache FULL").sessions.len(), 1);
        assert!(find("last full").sessions.is_empty() && find("gone").sessions.is_empty() && find("c").sessions.is_empty());
        assert!(find("100%").sessions.is_empty());
        assert!(search(db, &"a".repeat(201), &|| false).is_err());
        assert_eq!(search(db, "cache", &|| true).unwrap(), Results::default());
    }

    #[test]
    fn at_most_so_many_sessions() {
        let (_tmp, st) = storage();
        for id in 1..=60 {
            session(&st.data, id, 1, "t", &["a word"]);
        }
        let r = search(&st.data, "word", &|| false).unwrap();
        assert_eq!((r.sessions.len(), r.sessions[0].session_id, r.more), (MAX_SESSIONS, 60, true));
    }

    /// `cargo test --release -p kryn-core search_speed -- --ignored --nocapture`
    #[test]
    #[ignore = "a measure"]
    fn search_speed() {
        let (_tmp, st) = storage();
        let db = &st.data;
        session(db, 1, 1, "t", &[]);
        let text = "Une réponse assez longue, avec du code `let x = 1;` et des accents é à ç. ".repeat(27);
        db.conn()
            .unwrap()
            .execute(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 50000)
                 INSERT INTO messages (session_id, role, content, status) SELECT 1, 'assistant', ?1, 'done' FROM n",
                [&text],
            )
            .unwrap();
        let start = std::time::Instant::now();
        assert!(search(db, "introuvable", &|| false).unwrap().sessions.is_empty());
        println!("50000 messages, {} MB: {:?}", 50000 * text.len() / 1_000_000, start.elapsed());
    }
}
