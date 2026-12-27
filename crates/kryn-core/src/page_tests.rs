//! Tests of the page of a project: what an agent did in the web preview, kept with the texts
//! that the page must show at the end, and played again without a model (`web_preview::replay`).

use reqwest::Url;
use rusqlite::Row;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::{CoreError, Result};
use crate::sessions;
use crate::storage::{events, Db};

pub const MAX_STEPS: usize = 50;
const MAX_EXPECTED: usize = 10;
/// Characters.
const MAX_TEXT: usize = 200;
const MAX_NAME: usize = 100;
const MAX_VALUE: usize = 10_000;
const MAX_TESTS: usize = 100;
const MAX_SUGGESTIONS: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepAction {
    Click,
    Fill,
    Press,
    Scroll,
    Accept,
    Dismiss,
    File,
}

/// What an agent did, with the element as the page described it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub action: StepAction,
    /// Of the page, or of the frame the element is in.
    pub site: String,
    /// `None`: the whole page.
    pub element: Option<String>,
    /// Site of the page, when the element is in one of its frames.
    pub frame_of: Option<String>,
    pub value: Option<String>,
    /// Address of the page before it: when it is not that of the step before, the page has to change.
    #[serde(default)]
    pub page: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewPageTest {
    pub name: String,
    pub address: String,
    pub steps: Vec<Step>,
    pub expected: Vec<String>,
    /// What the browser keeps for its sites is erased first.
    #[serde(default)]
    pub fresh: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageTest {
    pub id: i64,
    pub project_id: i64,
    #[serde(flatten)]
    pub test: NewPageTest,
}

impl Step {
    /// Whether its element can be found again: a place among others of the same name may become
    /// that of another one, and one without a name may be any.
    fn sure(&self) -> bool {
        let Some(e) = &self.element else { return self.action == StepAction::Scroll };
        let ranked = e.rsplit_once(", number ").is_some_and(|(_, n)| n.split_once(" of ").is_some_and(|(a, b)| [a, b].iter().all(|n| n.parse::<u32>().is_ok())));
        !ranked && !e.ends_with(" \"\"") && !(e == "page" && self.frame_of.is_some())
    }

    /// In one line, without what was typed in a password field.
    pub fn told(&self) -> String {
        let action = format!("{:?}", self.action).to_lowercase();
        let element = self.element.as_deref().filter(|e| *e != "page").unwrap_or_default();
        let value = match &self.value {
            // A key such as Enter says nothing of it.
            Some(v) if element.starts_with("password field ") && (self.action != StepAction::Press || v.chars().count() == 1) => "•••".into(),
            Some(v) => json!(v).to_string(),
            None => String::new(),
        };
        [&action, element, &value].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
    }
}

/// What can be kept of a session.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub address: String,
    pub steps: Vec<Step>,
    /// Lines the page showed after the last step, and not before the first one.
    pub suggestions: Vec<String>,
}

fn bad(msg: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(msg.into())
}

/// The step of a call, and the page it was done in. `None`: done by a version of Kryn that did
/// not keep enough of it.
fn step(target: &str) -> Option<(Step, String)> {
    let mut t: Value = serde_json::from_str(target).ok()?;
    let address = t["pageAddress"].as_str()?.to_owned();
    let frame_of = t["frameOf"].as_str().map(str::to_owned);
    let end = frame_of.as_ref().map(|p| format!(", in a frame of {p}")).unwrap_or_default();
    let element = t["element"].as_str().map(|e| e.strip_suffix(&end).unwrap_or(e).to_owned());
    let step = Step {
        action: serde_json::from_value(t["action"].take()).ok()?,
        site: t["site"].as_str()?.to_owned(),
        element,
        frame_of,
        value: t["value"].as_str().map(str::to_owned),
        page: Some(address.clone()),
    };
    Some((step, address))
}

/// Texts of a result of the tools, without the elements nor what Kryn says.
fn lines(result: &str) -> Vec<&str> {
    let page = result.split_once("Text of the page, with the number of each element you can use:\n").map_or("", |(_, p)| p);
    page.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with(['[', '(']) && !l.starts_with("Frame ") && !l.ends_with('…') && l.chars().count() <= MAX_TEXT)
        .collect()
}

/// What the agent of this session did last in the page, since it loaded it. `None`: nothing.
pub fn draft(db: &Db, session: i64) -> Result<Option<Draft>> {
    let calls: Vec<(String, bool, Option<String>, Option<String>)> = {
        let conn = db.conn()?;
        let mut stmt = conn.prepare(
            "SELECT tool, COALESCE(args ->> 'reload', 0) = 1, target, result FROM tool_calls
             WHERE session_id = ?1 AND status = 'done' AND tool IN ('web_preview', 'web_preview_act') ORDER BY id",
        )?;
        let rows = stmt.query_map([session], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let mut steps: Vec<Step> = vec![];
    let mut address = String::new();
    let (mut before, mut after) = (String::new(), String::new());
    // The page was loaded again since the last step: what follows is another try.
    let mut again = false;
    let mut seen = String::new();
    for (tool, reload, target, result) in calls {
        let result = result.unwrap_or_default();
        if tool == "web_preview" {
            again |= reload;
        } else {
            let done = target.as_deref().and_then(step);
            if std::mem::take(&mut again) || done.is_none() {
                steps.clear();
            }
            if let Some((step, from)) = done {
                if steps.is_empty() {
                    (address, before) = (from, std::mem::take(&mut seen));
                }
                steps.push(step);
                after.clone_from(&result);
            }
        }
        seen = result;
    }
    if steps.is_empty() {
        return Ok(None);
    }
    let old = lines(&before);
    let mut suggestions: Vec<String> = vec![];
    for l in lines(&after) {
        if !old.contains(&l) && !suggestions.iter().any(|s| s == l) && suggestions.len() < MAX_SUGGESTIONS {
            suggestions.push(l.to_owned());
        }
    }
    Ok(Some(Draft { address, steps, suggestions }))
}

fn web(address: &str) -> bool {
    Url::parse(address).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
}

fn validate(t: NewPageTest) -> Result<NewPageTest> {
    let name = t.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(bad(format!("The name has 1 to {MAX_NAME} characters.")));
    }
    if t.steps.is_empty() || t.steps.len() > MAX_STEPS {
        return Err(bad(format!("A test has 1 to {MAX_STEPS} steps.")));
    }
    let mut expected: Vec<String> = vec![];
    for e in &t.expected {
        // As the page is read.
        let e = e.split_whitespace().collect::<Vec<_>>().join(" ");
        if !e.is_empty() && !expected.contains(&e) {
            expected.push(e);
        }
    }
    if expected.is_empty() || expected.len() > MAX_EXPECTED || expected.iter().any(|e| e.chars().count() > MAX_TEXT) {
        return Err(bad(format!("Give 1 to {MAX_EXPECTED} texts that the page must show at the end, of {MAX_TEXT} characters at most.")));
    }
    let long = |s: &Option<String>| s.as_ref().is_some_and(|s| s.chars().count() > MAX_VALUE);
    if let Some(n) = t.steps.iter().position(|s| !s.sure()) {
        return Err(bad(format!("Step {n} cannot be kept: nothing tells its element from the others.", n = n + 1)));
    }
    if !web(&t.address) || t.steps.iter().any(|s| !web(&s.site) || [&s.frame_of, &s.page].into_iter().flatten().any(|a| !web(a)) || long(&s.element) || long(&s.value)) {
        return Err(bad("This test is not valid."));
    }
    Ok(NewPageTest { name, expected, ..t })
}

fn read(r: &Row<'_>) -> rusqlite::Result<PageTest> {
    fn parsed<T: serde::de::DeserializeOwned>(r: &Row<'_>, i: usize) -> rusqlite::Result<T> {
        serde_json::from_str(&r.get::<_, String>(i)?).map_err(|e| rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e)))
    }
    let test = NewPageTest { name: r.get(2)?, address: r.get(3)?, steps: parsed(r, 4)?, expected: parsed(r, 5)?, fresh: r.get(6)? };
    Ok(PageTest { id: r.get(0)?, project_id: r.get(1)?, test })
}

const COLUMNS: &str = "id, project_id, name, address, steps, expected, fresh";

pub fn list(db: &Db, project: i64) -> Result<Vec<PageTest>> {
    let conn = db.conn()?;
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM page_tests WHERE project_id = ?1 ORDER BY id"))?;
    let rows = stmt.query_map([project], read)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get(db: &Db, id: i64) -> Result<PageTest> {
    let found = db.conn()?.query_row(&format!("SELECT {COLUMNS} FROM page_tests WHERE id = ?1"), [id], read);
    match found {
        Err(rusqlite::Error::QueryReturnedNoRows) => Err(CoreError::NotFound("This test no longer exists.".into())),
        other => Ok(other?),
    }
}

/// Keeps a test made from a session, for its project.
pub fn save(db: &Db, session: i64, test: NewPageTest) -> Result<PageTest> {
    let test = validate(test)?;
    let project = sessions::get(db, session)?.project_id.ok_or_else(sessions::no_project)?;
    if list(db, project)?.len() >= MAX_TESTS {
        return Err(bad(format!("A project keeps {MAX_TESTS} tests at most: delete some.")));
    }
    let id = {
        let conn = db.conn()?;
        conn.execute(
            "INSERT INTO page_tests (project_id, name, address, steps, expected, fresh) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            (project, &test.name, &test.address, serde_json::to_string(&test.steps)?, serde_json::to_string(&test.expected)?, test.fresh),
        )?;
        conn.last_insert_rowid()
    };
    events::append(db, None, "page_test.kept", &json!({ "id": id, "project": project, "name": test.name, "steps": test.steps.len() }))?;
    Ok(PageTest { id, project_id: project, test })
}

pub fn set_fresh(db: &Db, id: i64, fresh: bool) -> Result<PageTest> {
    db.conn()?.execute("UPDATE page_tests SET fresh = ?1 WHERE id = ?2", (fresh, id))?;
    get(db, id)
}

pub fn remove(db: &Db, id: i64) -> Result<()> {
    if db.conn()?.execute("DELETE FROM page_tests WHERE id = ?1", [id])? > 0 {
        events::append(db, None, "page_test.removed", &json!({ "id": id }))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects;
    use crate::storage::Storage;

    #[test]
    fn made_from_the_last_try_of_a_session() {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(&tmp.path().join("appdata")).unwrap();
        let dir = tmp.path().join("proj");
        std::fs::create_dir(&dir).unwrap();
        let db = &st.data;
        let project = projects::add(db, &dir).unwrap().id;
        let session = sessions::create(db, project, 1, "Ollama", "m", None).unwrap().id;
        db.conn().unwrap().execute("INSERT INTO messages (session_id, role, content, status) VALUES (?1, 'assistant', '', 'done')", [session]).unwrap();
        let call = |tool: &str, args: Value, status: &str, target: Value, result: &str| {
            db.conn()
                .unwrap()
                .execute(
                    "INSERT INTO tool_calls (session_id, message_id, call_id, tool, args, status, target, result)
                     VALUES (?1, (SELECT max(id) FROM messages), 'c', ?2, ?3, ?4, ?5, ?6)",
                    (session, tool, args.to_string(), status, target.to_string(), result),
                )
                .unwrap();
        };
        let page = |text: &str| format!("[note]\nAddress: x\nText of the page, with the number of each element you can use:\n{text}");
        let act = |action: &str, element: &str, value: Value| {
            json!({ "site": "http://a.test", "action": action, "element": element, "value": value, "pageAddress": "http://a.test/list", "frameOf": null })
        };
        assert_eq!(draft(db, session).unwrap(), None);
        call("web_preview_act", json!({}), "done", act("click", "button \"Old\"", Value::Null), "");
        call("web_preview", json!({ "reload": true }), "done", json!({}), &page("Shop\nTotal : 0 €\n[1] button \"Add\""));
        call("web_preview_act", json!({}), "done", act("fill", "text field \"Name\"", json!("Bread")), "");
        call("web_preview_act", json!({}), "error", act("click", "button \"Gone\"", Value::Null), "no");
        let mut framed = act("click", "button \"Add\", in a frame of http://a.test", Value::Null);
        framed["frameOf"] = json!("http://a.test");
        call("web_preview_act", json!({}), "done", framed, &page("Shop\nBread\n(frame 1: see below)\nTotal : 3 €\n[1] button \"Add\"\nBread\n\nFrame 1, http://a.test/f:\nlong…"));
        // Looked at again, for nothing.
        call("web_preview", json!({ "reload": true }), "done", json!({}), &page("Shop"));

        let d = draft(db, session).unwrap().unwrap();
        assert_eq!(d.address, "http://a.test/list");
        assert_eq!(d.steps.iter().map(|s| (s.action, s.element.as_deref().unwrap(), s.frame_of.is_some())).collect::<Vec<_>>(), [
            (StepAction::Fill, "text field \"Name\"", false),
            (StepAction::Click, "button \"Add\"", true),
        ]);
        assert_eq!(d.steps[0].value.as_deref(), Some("Bread"));
        assert_eq!(d.suggestions, ["Bread", "Total : 3 €"]);

        let test = NewPageTest { name: " Add ".into(), address: d.address, steps: d.steps, expected: vec![" Total :\n3 € ".into(), "".into()], fresh: false };
        let on = |element: &str, frame_of: Option<&str>| {
            let element = Some(element.to_owned());
            NewPageTest { steps: vec![Step { element, frame_of: frame_of.map(Into::into), ..test.steps[0].clone() }], ..test.clone() }
        };
        for no in [
            on("button \"Add\", number 2 of 5", None),
            on("button \"\"", None),
            on("page", Some("http://a.test")),
            NewPageTest { name: " ".into(), ..test.clone() },
            NewPageTest { steps: vec![], ..test.clone() },
            NewPageTest { expected: vec![" ".into()], ..test.clone() },
            NewPageTest { address: "file:///C:/a".into(), ..test.clone() },
        ] {
            assert!(save(db, session, no).is_err());
        }
        for ok in [on("page", None), on("button \"\", in: \"Bread\"", None), on("button \"a, number 2 of 5\"", None)] {
            remove(db, save(db, session, ok).unwrap().id).unwrap();
        }
        let typed = |element: &str| Step { action: StepAction::Fill, element: Some(element.into()), value: Some("a\"b".into()), ..test.steps[0].clone() }.told();
        assert_eq!([typed("text field \"Name\""), typed("password field \"Code\"")], ["fill text field \"Name\" \"a\\\"b\"", "fill password field \"Code\" •••"]);
        let pressed = |key: &str| Step { action: StepAction::Press, element: Some("password field \"Code\"".into()), value: Some(key.into()), ..test.steps[0].clone() }.told();
        assert_eq!([pressed("Enter"), pressed("h")], ["press password field \"Code\" \"Enter\"", "press password field \"Code\" •••"]);
        let kept = save(db, session, test).unwrap();
        assert!(set_fresh(db, kept.id, true).unwrap().test.fresh && !set_fresh(db, kept.id, false).unwrap().test.fresh);
        assert_eq!((kept.test.name.as_str(), &kept.test.expected[..]), ("Add", &["Total : 3 €".to_owned()][..]));
        assert_eq!(get(db, kept.id).unwrap(), kept);
        assert_eq!(list(db, project).unwrap(), std::slice::from_ref(&kept));

        // A call of an older version, without the address: what follows it is not the whole test.
        call("web_preview_act", json!({}), "done", json!({ "site": "http://a.test", "action": "click", "element": "x" }), "");
        assert_eq!(draft(db, session).unwrap(), None);
        remove(db, kept.id).unwrap();
        assert!(list(db, project).unwrap().is_empty() && get(db, kept.id).is_err());
    }
}
