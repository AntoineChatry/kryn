//! What is written in the message box of a session and not sent yet: found again after a restart.
//! In a table of its own, that neither the models, the exports nor the search read.

use super::*;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unsent {
    pub session_id: i64,
    pub text: String,
    pub attachments: Vec<AttachmentMeta>,
}

pub fn list(db: &Db) -> Result<Vec<Unsent>> {
    let conn = db.conn()?;
    let mut st = conn.prepare("SELECT session_id, text, attachments FROM unsent_messages")?;
    let rows = st.query_map([], |r| Ok(Unsent { session_id: r.get(0)?, text: r.get(1)?, attachments: json_col(2, &r.get::<_, String>(2)?)? }))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Replaces what was kept for this session. An empty box is forgotten, and nothing is kept for a
/// session deleted meanwhile.
pub fn keep(db: &Db, session_id: i64, text: &str, attachments: &[AttachmentMeta]) -> Result<()> {
    let conn = db.conn()?;
    if text.trim().is_empty() && attachments.is_empty() {
        conn.execute("DELETE FROM unsent_messages WHERE session_id = ?1", [session_id])?;
    } else {
        conn.execute(
            "INSERT INTO unsent_messages (session_id, text, attachments)
             SELECT ?1, ?2, ?3 WHERE EXISTS (SELECT 1 FROM sessions WHERE id = ?1)
             ON CONFLICT (session_id) DO UPDATE SET text = excluded.text, attachments = excluded.attachments",
            (session_id, text, serde_json::to_string(attachments)?),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_export::{export, ExportFormat};
    use crate::storage::{migrate, DATA_FILE, DATA_MIGRATIONS};

    fn storage() -> (tempfile::TempDir, Storage, [i64; 2]) {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(&tmp.path().join("appdata")).unwrap();
        let ids = [(); 2].map(|()| create(&st.data, None, 1, "Ollama", "m", None).unwrap().id);
        (tmp, st, ids)
    }

    fn file(name: &str, mime: Option<&str>) -> AttachmentMeta {
        AttachmentMeta { name: name.into(), path: format!(r"C:\été\{name}"), size: 3, mime: mime.map(Into::into), text: None }
    }

    #[test]
    fn each_session_has_its_own_until_it_is_empty() {
        let (_tmp, st, [a, b]) = storage();
        let db = &st.data;
        let files = [file("a.txt", None), file("b.png", Some("image/png"))];
        keep(db, a, "first", &[]).unwrap();
        keep(db, a, "é 日本\n\n", &files).unwrap();
        keep(db, b, "", &files[..1]).unwrap();
        assert_eq!(
            list(db).unwrap(),
            [
                Unsent { session_id: a, text: "é 日本\n\n".into(), attachments: files.to_vec() },
                Unsent { session_id: b, text: String::new(), attachments: files[..1].to_vec() },
            ]
        );
        keep(db, a, " \n", &[]).unwrap();
        assert_eq!(list(db).unwrap().iter().map(|u| u.session_id).collect::<Vec<_>>(), [b]);
        keep(db, a, "", &[]).unwrap();
    }

    #[test]
    fn goes_with_its_session() {
        let (_tmp, st, [a, b]) = storage();
        let db = &st.data;
        keep(db, a, "x", &[]).unwrap();
        keep(db, b, "y", &[]).unwrap();
        delete(db, a, false).unwrap();
        // The box was still being written when the session was deleted.
        keep(db, a, "x again", &[]).unwrap();
        assert_eq!(list(db).unwrap().iter().map(|u| u.text.as_str()).collect::<Vec<_>>(), ["y"]);
    }

    #[test]
    fn is_found_again_and_stays_apart_from_the_conversation() {
        let (tmp, st, [a, _]) = storage();
        add_user_message(&st.data, a, "sent", &[]).unwrap();
        let before = get(&st.data, a).unwrap();
        keep(&st.data, a, "secretplan", &[file("secretplan.txt", None)]).unwrap();
        drop(st);
        let st = Storage::open(&tmp.path().join("appdata")).unwrap();
        assert_eq!(list(&st.data).unwrap()[0].text, "secretplan");
        assert_eq!(get(&st.data, a).unwrap(), before);
        assert_eq!(messages(&st.data, a).unwrap().len(), 1);
        assert!(crate::search::search(&st.data, "secretplan", &|| false).unwrap().sessions.is_empty());
        for format in [ExportFormat::Markdown, ExportFormat::Json] {
            let content = export(&st, a, format, "2026-12-23T00:00:00.000Z").unwrap().content;
            assert!(content.contains("sent") && !content.contains("secretplan"), "{content}");
        }
        let restored = tmp.path().join("copy");
        let saved = tmp.path().join("all.krynbackup");
        crate::backup::save(&st, &saved).unwrap();
        crate::backup::prepare(&restored, None, &saved).unwrap();
        crate::backup::commit(&restored, None).unwrap();
        crate::backup::apply(&restored).unwrap().unwrap();
        assert_eq!(list(&Storage::open(&restored).unwrap().data).unwrap(), list(&st.data).unwrap());
    }

    #[test]
    fn comes_to_a_database_of_before() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = rusqlite::Connection::open(tmp.path().join(DATA_FILE)).unwrap();
        c.pragma_update(None, "foreign_keys", true).unwrap();
        migrate::migrate(&mut c, "data", &DATA_MIGRATIONS[..31]).unwrap();
        c.execute_batch(
            "INSERT INTO sessions (id, title, provider_id, provider_name, model) VALUES (1, 'S', 1, 'O', 'm');
             INSERT INTO messages (session_id, role, content, status) VALUES (1, 'user', 'x', 'done');",
        )
        .unwrap();
        drop(c);
        let st = Storage::open(tmp.path()).unwrap();
        assert_eq!((messages(&st.data, 1).unwrap().len(), list(&st.data).unwrap()), (1, vec![]));
        keep(&st.data, 1, "y", &[]).unwrap();
        assert_eq!(list(&st.data).unwrap().len(), 1);
    }
}
