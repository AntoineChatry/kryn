//! Session export (docs/DESIGN.md §4.4): Markdown to read or share, JSON to keep
//! everything (attachment contents, metrics, parameters).
//!
//! The system prompt (with the role of the agent and the project instructions) is the one Kryn
//! would build at the time of export: it is built at each turn, from files that may have
//! changed since. The export says so.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{plans, projects};
use crate::sessions::summary::{self, Summary};
use crate::sessions::{self, Message};
use crate::skills::{self, USE_SKILL};
use crate::storage::Storage;
use crate::{folders, Result, VERSION};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Markdown,
    Json,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Json => "json",
        }
    }
}

const PROMPT_NOTE: &str = "As Kryn would build it at the time of export, for a model that uses tools, with the role of the agent and \
     the project instructions (.kryn/INSTRUCTIONS.md) as they are now. It is built at each turn: earlier turns may have had another one.";

#[derive(Debug)]
pub struct Export {
    /// Suggested file name (title made safe for Windows), with extension.
    pub file_name: String,
    pub content: String,
}

pub fn export(st: &Storage, session_id: i64, format: ExportFormat, exported_at: &str) -> Result<Export> {
    let db = &st.data;
    let session = sessions::get(db, session_id)?;
    let project = session.project_id.map(|p| projects::get(db, p)).transpose()?;
    let stored = sessions::stored(db, session_id)?;
    let summaries = summary::list(db, session_id)?;
    // As for a model that uses tools. Unreadable instructions: the prompt without them.
    let instr = project.as_ref().and_then(|p| sessions::instructions(p).ok());
    let mut prompt = sessions::system_prompt(project.as_ref(), instr.as_ref(), &session, Some(session.permission_level));
    if folders::USED_BY.iter().any(|t| session.has_tool(t)) {
        prompt.push_str(&folders::note(db, session.project_id)?);
    }
    if session.has_tool(USE_SKILL.name) && skills::any(st, session.project_id)? {
        prompt.push_str(skills::NOTE);
    }
    if let Some(plan) = plans::made_by(db, session_id)? {
        prompt.push_str(plan.note());
    }

    let content = match format {
        ExportFormat::Json => {
            let messages: Vec<_> = stored
                .iter()
                .map(|s| {
                    let m = &s.msg;
                    json!({
                        "role": m.role,
                        "agent": m.agent,
                        "content": m.content,
                        "reasoning": m.reasoning,
                        "attachments": s.attachments,
                        "status": m.status,
                        "error": m.error,
                        "providerName": m.provider_name,
                        "model": m.model,
                        "metrics": m.metrics,
                        "createdAt": m.created_at,
                        "finishedAt": m.finished_at,
                        "toolCalls": m.tool_calls,
                    })
                })
                .collect();
            let doc = json!({
                "format": "kryn.session",
                "version": 1,
                "app": format!("Kryn {VERSION}"),
                "exportedAt": exported_at,
                "project": project.as_ref().map(|p| json!({ "name": p.name, "path": p.path })),
                "session": session,
                // That of Antigravity is not known.
                "systemPrompt": (!session.antigravity).then(|| json!({ "text": prompt, "builtAt": exported_at, "note": PROMPT_NOTE })),
                "messages": messages,
                "summaries": summaries.iter().map(|s| json!({
                    "messages": stored.iter().filter(|m| m.msg.id <= s.up_to).count(),
                    "text": s.text,
                    "providerName": s.provider_name,
                    "model": s.model,
                    "createdAt": s.created_at,
                })).collect::<Vec<_>>(),
            });
            serde_json::to_string_pretty(&doc)? + "\n"
        }
        ExportFormat::Markdown => {
            let mut out = format!("# {}\n\n", session.title);
            if let Some(p) = &project {
                out += &format!("- Project: {} (`{}`)\n", p.name, p.path);
            }
            if let Some(a) = &session.agent {
                out += &format!("- Agent: {}\n", a.name);
            }
            out += &format!("- Session model: {} ({})\n", session.model, session.provider_name);
            out += &format!("- Created: {}\n", short_time(&session.created_at));
            out += &format!("- Exported: {} by Kryn {VERSION}\n", short_time(exported_at));
            if !session.antigravity {
                let f = fence(&prompt);
                out += &format!("\n<details><summary>System prompt</summary>\n\n_{PROMPT_NOTE}_\n\n{f}text\n{prompt}\n{f}\n\n</details>\n");
            }
            for s in &stored {
                out += "\n---\n\n";
                out += &message_md(&s.msg, &s.attachments, if session.antigravity { "Antigravity" } else { "Assistant" });
                for s in summaries.iter().filter(|x| x.up_to == s.msg.id) {
                    out += &summary_md(s);
                }
            }
            out
        }
    };
    Ok(Export { file_name: format!("{}.{}", file_stem(&session.title, session_id), format.extension()), content })
}

/// After the last message it covers.
fn summary_md(s: &Summary) -> String {
    let head = format!("Summary of the messages above, sent to the model in their place · {} ({}) · {}", s.model, s.provider_name, short_time(&s.created_at));
    format!("\n---\n\n<details><summary>{}</summary>\n\n{}\n\n</details>\n\n", html_escape(&head), s.text.trim_end())
}

fn message_md(m: &Message, attachments: &[sessions::Attachment], who_else: &str) -> String {
    let mut out = if m.role == "user" {
        format!("## You · {}\n\n", short_time(&m.created_at))
    } else {
        let who = match (&m.model, &m.provider_name) {
            (Some(model), Some(p)) => format!(" · {model} ({p})"),
            (Some(model), None) => format!(" · {model}"),
            _ => String::new(),
        };
        let name = m.agent.as_ref().map_or(who_else, |a| a.name.as_str());
        format!("## {name}{who} · {}\n\n", short_time(&m.created_at))
    };
    for a in attachments {
        // Named, not copied: the export stays a text of a reasonable size.
        if a.mime.is_some() {
            out += &format!("*Attached image: {} ({} bytes, `{}`)*\n\n", html_escape(&a.name), a.size, a.path.replace('`', "'"));
            continue;
        }
        let f = fence(&a.content);
        out += &format!(
            "<details><summary>Attached file: {} ({} bytes, <code>{}</code>)</summary>\n\n{f}\n{}\n{f}\n\n</details>\n\n",
            html_escape(&a.name),
            a.size,
            html_escape(&a.path),
            a.content.trim_end_matches('\n'),
        );
    }
    if let Some(r) = m.reasoning.as_deref().filter(|r| !r.is_empty()) {
        out += &format!("<details><summary>Reasoning</summary>\n\n{}\n\n</details>\n\n", r.trim_end());
    }
    if !m.content.is_empty() {
        out += m.content.trim_end();
        out += "\n\n";
    }
    for c in &m.tool_calls {
        let args = c.args.to_string();
        let result = c.result.as_deref().unwrap_or("(no result)");
        let (fa, fr) = (fence(&args), fence(result));
        out += &format!(
            "<details><summary>Tool: <code>{}</code> ({})</summary>\n\n{fa}json\n{args}\n{fa}\n\n{fr}\n{}\n{fr}\n\n</details>\n\n",
            html_escape(&c.tool),
            if c.undone_at.is_some() { "undone by the user" } else { &c.status },
            result.trim_end_matches('\n'),
        );
    }
    match m.status.as_str() {
        "cancelled" => out += "> _Generation stopped by the user._\n\n",
        "interrupted" => out += "> _Generation interrupted: the application was closed during the answer._\n\n",
        "error" => out += &format!("> **Error**: {}\n\n", m.error.as_deref().unwrap_or("unknown")),
        _ => {}
    }
    if let Some(x) = &m.metrics {
        let mut parts = vec![];
        if let Some(n) = x.completion_tokens {
            parts.push(format!("{n} tokens"));
        }
        if let Some(t) = x.tokens_per_second {
            let src = if x.throughput_source.as_deref() == Some("server") { "server" } else { "measured" };
            parts.push(format!("{t:.1} tok/s ({src})"));
        }
        parts.push(format!("{} ms", x.total_ms));
        if let Some(p) = &x.params {
            let mut ps = vec![];
            if let Some(v) = p.temperature {
                ps.push(format!("temperature {v}"));
            }
            if let Some(v) = p.top_p {
                ps.push(format!("top_p {v}"));
            }
            if let Some(v) = p.max_tokens {
                ps.push(format!("max {v} tokens"));
            }
            if let Some(v) = p.num_ctx {
                ps.push(format!("num_ctx {v}"));
            }
            if !ps.is_empty() {
                parts.push(ps.join(", "));
            }
        }
        out += &format!("_{}_\n\n", parts.join(" · "));
    }
    out
}

/// "2026-12-15T01:05:12.123Z" → "2026-12-15 01:05 UTC" (stored times are UTC).
fn short_time(iso: &str) -> String {
    match (iso.get(..10), iso.get(11..16)) {
        (Some(d), Some(t)) => format!("{d} {t} UTC"),
        _ => iso.to_owned(),
    }
}

/// A code fence longer than any backtick run in the content, so a file containing
/// Markdown code blocks cannot close it early.
fn fence(content: &str) -> String {
    let longest = content.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// File name from the title: characters Windows refuses become `_`, at most 60
/// characters, never a reserved device name.
fn file_stem(title: &str, id: i64) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .take(60)
        .collect();
    let cleaned = cleaned.trim().trim_end_matches(['.', ' ']).to_owned();
    let upper = cleaned.to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&upper.as_str())
        || ((upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.len() == 4
            && upper.as_bytes()[3].is_ascii_digit());
    if cleaned.is_empty() || reserved { format!("session-{id}") } else { cleaned }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Storage;

    fn setup() -> (tempfile::TempDir, Storage, i64) {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(&tmp.path().join("appdata")).unwrap();
        let dir = tmp.path().join("proj");
        std::fs::create_dir_all(dir.join(".kryn")).unwrap();
        std::fs::write(dir.join(".kryn/INSTRUCTIONS.md"), "Always test.\n").unwrap();
        let p = projects::add(&st.data, &dir).unwrap();
        let s = sessions::create(&st.data, p.id, 1, "Ollama", "qwen2.5:3b", None).unwrap();
        sessions::rename(&st.data, s.id, "Fix: parser <v2>?").unwrap();
        let c = st.data.conn().unwrap();
        let att = serde_json::to_string(&[sessions::Attachment {
            name: "a.md".into(),
            path: "F:/x/a.md".into(),
            size: 20,
            content: "````\ncode\n````\n".into(),
            ..Default::default()
        }])
        .unwrap();
        c.execute(
            "INSERT INTO messages (session_id, role, content, attachments, status, created_at)
             VALUES (?1, 'user', 'Bonjour', ?2, 'done', '2026-12-15T01:05:12.123Z')",
            (s.id, att),
        )
        .unwrap();
        c.execute(
            "INSERT INTO messages (session_id, role, content, reasoning, status, provider_name, model, metrics, created_at)
             VALUES (?1, 'assistant', 'Hello **you**', 'I think', 'cancelled', 'Ollama', 'qwen2.5:3b',
               '{\"promptTokens\":10,\"completionTokens\":5,\"firstTokenMs\":20,\"totalMs\":300,\"loadMs\":null,\"tokensPerSecond\":50.0,\"throughputSource\":\"server\",\"finishReason\":null,\"params\":{\"temperature\":0.2}}',
               '2026-12-15T01:05:13.000Z')",
            [s.id],
        )
        .unwrap();
        c.execute(
            "INSERT INTO messages (session_id, role, content, status, error, provider_name, model)
             VALUES (?1, 'assistant', '', 'error', 'Could not connect', 'Ollama', 'qwen2.5:3b')",
            [s.id],
        )
        .unwrap();
        c.execute(
            "INSERT INTO tool_calls (session_id, message_id, call_id, tool, args, status, result)
             SELECT session_id, id, 'c1', 'list_dir', '{\"path\":\"src\"}', 'done', 'a.rs (1)'
             FROM messages WHERE status = 'cancelled'",
            [],
        )
        .unwrap();
        drop(c);
        (tmp, st, s.id)
    }

    #[test]
    fn markdown_export() {
        let (_t, st, id) = setup();
        let e = export(&st, id, ExportFormat::Markdown, "2026-12-15T02:00:00.000Z").unwrap();
        assert_eq!(e.file_name, "Fix_ parser <v2>_.md".replace(['<', '>'], "_"));
        let md = e.content;
        assert!(md.starts_with("# Fix: parser <v2>?\n"));
        assert!(md.contains("- Exported: 2026-12-15 02:00 UTC by Kryn"));
        assert!(md.contains("<summary>System prompt</summary>\n\n_As Kryn would build it"));
        assert!(md.contains("Project instructions written by the user (file .kryn/INSTRUCTIONS.md):\n<project_instructions>\nAlways test.\n</project_instructions>\n```"));
        assert!(md.contains("## You · 2026-12-15 01:05 UTC"));
        // The attachment is fenced with more backticks than it contains.
        assert!(md.contains("`````\n````\ncode\n````\n`````"));
        assert!(md.contains("## Assistant · qwen2.5:3b (Ollama) · 2026-12-15 01:05 UTC"));
        assert!(md.contains("<summary>Reasoning</summary>\n\nI think"));
        assert!(md.contains("Tool: <code>list_dir</code> (done)</summary>\n\n```json\n{\"path\":\"src\"}\n```\n\n```\na.rs (1)\n```"));
        assert!(md.contains("Hello **you**\n\n<details>"));
        assert!(md.contains("</details>\n\n> _Generation stopped by the user._"));
        assert!(md.contains("_5 tokens · 50.0 tok/s (server) · 300 ms · temperature 0.2_"));
        assert!(md.contains("> **Error**: Could not connect"));
    }

    #[test]
    fn a_summary_is_exported_at_its_place() {
        let (_t, st, id) = setup();
        let c = st.data.conn().unwrap();
        c.execute(
            "INSERT INTO summaries (session_id, up_to, read_to, text, destination, provider_name, model, created_at)
             SELECT session_id, id, id, 'They said hello.', 'http://x', 'Ollama', 'qwen2.5:3b', '2026-12-15T01:06:00.000Z'
             FROM messages WHERE status = 'cancelled'",
            [],
        )
        .unwrap();
        drop(c);
        let md = export(&st, id, ExportFormat::Markdown, "2026-12-15T02:00:00.000Z").unwrap().content;
        let mark = "<summary>Summary of the messages above, sent to the model in their place · qwen2.5:3b (Ollama) · 2026-12-15 01:06 UTC</summary>\n\nThey said hello.\n";
        let at = md.find(mark).unwrap();
        assert!(md.find("Generation stopped by the user").unwrap() < at && at < md.find("Could not connect").unwrap());
        let json = export(&st, id, ExportFormat::Json, "2026-12-15T02:00:00.000Z").unwrap().content;
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!((&v["summaries"][0]["messages"], &v["summaries"][0]["text"]), (&json!(2), &json!("They said hello.")));
        assert_eq!(v["messages"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn json_export_keeps_everything() {
        let (_t, st, id) = setup();
        let e = export(&st, id, ExportFormat::Json, "2026-12-15T02:00:00.000Z").unwrap();
        assert!(e.file_name.ends_with(".json"));
        let v: serde_json::Value = serde_json::from_str(&e.content).unwrap();
        assert_eq!(v["format"], "kryn.session");
        assert_eq!(v["session"]["title"], "Fix: parser <v2>?");
        assert!(v["systemPrompt"]["text"].as_str().unwrap().contains("Always test."));
        assert_eq!(v["systemPrompt"]["builtAt"], "2026-12-15T02:00:00.000Z");
        let m = v["messages"].as_array().unwrap();
        assert_eq!(m.len(), 3);
        assert_eq!(m[0]["attachments"][0]["content"], "````\ncode\n````\n");
        assert_eq!(m[1]["metrics"]["params"]["temperature"], 0.2);
        assert_eq!(m[2]["error"], "Could not connect");
        assert_eq!((m[1]["toolCalls"][0]["args"]["path"].as_str(), m[1]["toolCalls"][0]["result"].as_str()), (Some("src"), Some("a.rs (1)")));
    }

    #[test]
    fn file_names_are_safe_on_windows() {
        assert_eq!(file_stem("a/b\\c:d*e?", 1), "a_b_c_d_e_");
        assert_eq!(file_stem("  ...  ", 7), "session-7");
        assert_eq!(file_stem("con", 3), "session-3");
        assert_eq!(file_stem("COM1", 3), "session-3");
        assert_eq!(file_stem("Meeting notes.", 3), "Meeting notes");
        assert_eq!(file_stem(&"x".repeat(100), 1).len(), 60);
    }
}
