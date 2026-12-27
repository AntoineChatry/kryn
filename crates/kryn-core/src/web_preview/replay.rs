//! Plays a test again in the page of the web preview (see `page_tests`), without a model.
//!
//! In doubt it stops: another button of the same name must not be clicked instead.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::{cut, placed, script, site, Act, Action, Dialog, Frame, Look, WebPage, MAX_SAID};
use crate::error::Result;
use crate::page_tests::{NewPageTest, Step, StepAction};

/// For the page to show an element or a text: it may ask its server first.
const PATIENCE: Duration = Duration::from_secs(5);
const AGAIN: Duration = Duration::from_millis(250);
/// Of the text of the page given with a failure, in characters.
const MAX_SHOWN: usize = 3000;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Why {
    /// The server of the page does not answer.
    NotLoaded,
    /// The page is now on another site.
    Elsewhere,
    /// The step before led to another page, or changed the address: not this time.
    NotMoved,
    /// The page was closed.
    Closed,
    NotFound,
    /// One has this name, but not the same text around it.
    Changed,
    /// The page did not say whether the action was done.
    Silent,
    /// All the texts expected at the end were there at the start.
    Already,
    /// Several elements could be the one.
    Several,
    /// The page asks something that the test does not expect.
    Asks,
    /// It does not ask what the test answers.
    AsksNothing,
    /// The file is no longer in the project, or must not be given.
    File,
    /// The page, or its state, does not allow the action.
    Refused,
    /// The texts expected at the end are not all there.
    Missing,
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    /// From 0. `None`: before the first one; the number of steps: once all are done.
    pub step: Option<usize>,
    pub why: Why,
    /// Mostly written by the page.
    pub detail: Option<String>,
    pub missing: Vec<String>,
    /// What the page shows instead, for the agent. Written by the page.
    #[serde(skip)]
    pub shown: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Replay {
    pub passed: bool,
    pub failure: Option<Failure>,
    pub duration_ms: u64,
}

type Stop = (Why, Option<String>);
/// What was tried did nothing yet, and may do later: or not.
enum Miss {
    Later(Stop),
    Now(Stop),
}
type Try<T> = std::result::Result<T, Miss>;

fn later<T>(why: Why, detail: Option<String>) -> Result<Try<T>> {
    Ok(Err(Miss::Later((why, detail))))
}

fn never<T>(why: Why, detail: Option<String>) -> Result<Try<T>> {
    Ok(Err(Miss::Now((why, detail))))
}

/// A test stopped before it began.
pub fn stopped() -> Replay {
    Replay { passed: false, failure: Some(Failure { step: None, why: Why::Stopped, detail: None, missing: vec![], shown: None }), duration_ms: 0 }
}

struct Player<'a> {
    page: Arc<dyn WebPage>,
    project: i64,
    root: &'a Path,
    patience: Duration,
    stop: &'a CancellationToken,
}

/// What must be true before a step, besides its element.
#[derive(Clone, Copy, Default)]
struct Before<'a> {
    /// The page has to leave this address.
    from: Option<&'a str>,
    /// The first step: what the end must show is not there yet, now that the page shows its element.
    first: Option<&'a NewPageTest>,
}

/// Blocking. `at`: told the number of each step as it begins, from 0; that of the last one plus
/// one: the texts expected.
pub fn play(page: Arc<dyn WebPage>, project: i64, root: &Path, test: &NewPageTest, stop: &CancellationToken, at: impl Fn(usize)) -> Result<Replay> {
    Player { page, project, root, patience: PATIENCE, stop }.play(test, at)
}

impl Player<'_> {
    fn play(&self, test: &NewPageTest, at: impl Fn(usize)) -> Result<Replay> {
        let start = Instant::now();
        let failed = |step: Option<usize>, (why, detail): Stop, missing: Vec<String>| Failure { step, why, detail, missing, shown: None };
        let mut failure = self.begin(test)?.map(|s| failed(None, s, vec![]));
        let mut from = String::new();
        for (i, step) in test.steps.iter().enumerate() {
            if failure.is_some() {
                break;
            }
            at(i);
            let moved = i.checked_sub(1).and_then(|b| test.steps[b].page.as_ref()).zip(step.page.as_ref()).is_some_and(|(a, b)| a != b);
            let before = Before { from: moved.then_some(&*from), first: (i == 0).then_some(test) };
            let stop = self.step(step, before)?;
            // Where it was done.
            from = stop.1;
            failure = stop.0.map(|s| failed((s.0 != Why::Already).then_some(i), s, vec![]));
        }
        if failure.is_none() {
            at(test.steps.len());
            failure = self.end(test)?.map(|(s, missing)| failed(Some(test.steps.len()), s, missing));
        }
        if let Some(f) = &mut failure {
            f.shown = self.shown(test, f);
        }
        Ok(Replay { passed: failure.is_none(), failure, duration_ms: start.elapsed().as_millis() as u64 })
    }

    /// Asks again until it is done, or for a while: then why it is not.
    fn insist<T>(&self, mut attempt: impl FnMut() -> Result<Try<T>>) -> Result<std::result::Result<T, Stop>> {
        let start = Instant::now();
        loop {
            if self.stop.is_cancelled() {
                return Ok(Err((Why::Stopped, None)));
            }
            if self.page.address(self.project)?.is_none() {
                return Ok(Err((Why::Closed, None)));
            }
            match attempt()? {
                Ok(done) => return Ok(Ok(done)),
                Err(Miss::Later(_)) if start.elapsed() < self.patience => std::thread::sleep(AGAIN),
                Err(Miss::Later(stop) | Miss::Now(stop)) => return Ok(Err(stop)),
            }
        }
    }

    /// Which document the page is, and its site. `None`: no answer.
    fn document(&self) -> Result<Option<(Option<f64>, Option<String>)>> {
        let now = script(&*self.page, self.project, None, json!({ "todo": "where" }))?;
        Ok(now.map(|n| (n["doc"].as_f64(), n["site"].as_str().map(|s| cut(s, 300)))))
    }

    fn begin(&self, test: &NewPageTest) -> Result<Option<Stop>> {
        if self.page.address(self.project)?.is_none() {
            return Ok(Some((Why::Closed, None)));
        }
        let mut stop = self.load(test)?;
        if test.fresh && stop.is_none() {
            let mut sites = vec![site(&test.address)];
            for s in &test.steps {
                for s in [Some(&s.site), s.frame_of.as_ref()].into_iter().flatten() {
                    if !sites.contains(s) {
                        sites.push(s.clone());
                    }
                }
            }
            self.page.forget(self.project, &sites)?;
            stop = self.load(test)?;
        }
        if stop.is_some() {
            return Ok(stop);
        }
        let there = self.page.dialog(self.project)?.is_none() && self.missing(test)?.is_empty();
        Ok(there.then_some((Why::Already, None)))
    }

    /// Loads its first page again.
    fn load(&self, test: &NewPageTest) -> Result<Option<Stop>> {
        // It does not answer under a dialog.
        let before = if self.page.dialog(self.project)?.is_some() { None } else { self.document()?.map(|d| d.0) };
        self.page.open(self.project, &test.address)?;
        let loaded = self.insist(|| {
            if self.page.leaving(self.project)? {
                // The page shown may ask before it is left.
                return match self.page.dialog(self.project)? {
                    Some(d) => later(Why::Asks, Some(asked(&d))),
                    None => later(Why::NotLoaded, None),
                };
            }
            // The first step may answer it.
            if self.page.dialog(self.project)?.is_some() {
                return Ok(Ok(()));
            }
            match self.document()? {
                Some((doc, Some(s))) if s == site(&test.address) && before != Some(doc) => Ok(Ok(())),
                Some((_, Some(s))) if s != site(&test.address) => later(Why::Elsewhere, Some(s)),
                _ => later(Why::NotLoaded, None),
            }
        })?;
        Ok(loaded.err())
    }

    fn look(&self, site: &str) -> Look {
        Look { page: self.page.clone(), project: self.project, site: site.into(), reload: false, image: false, copy: false, elements: false, inner: false }
    }

    fn act(&self, step: &Step) -> Act {
        let action = match step.action {
            StepAction::Click => Action::Click,
            StepAction::Fill | StepAction::File => Action::Fill,
            StepAction::Press => Action::Press,
            StepAction::Scroll => Action::Scroll,
            StepAction::Accept => Action::Accept,
            StepAction::Dismiss => Action::Dismiss,
        };
        // `find` goes from the page to the frame.
        let look = self.look(step.frame_of.as_ref().unwrap_or(&step.site));
        Act { look, action, element: None, name: None, address: String::new(), value: step.value.clone(), inside: None, file: None, dialog: None }
    }

    /// And the address of the page just before.
    fn step(&self, step: &Step, before: Before<'_>) -> Result<(Option<Stop>, String)> {
        let mut at = String::new();
        let done = self.insist(|| {
            at = self.page.address(self.project)?.unwrap_or_default();
            // It may have been there already: a page can go by itself where it was left.
            if before.from == Some(&*at) && step.page.as_ref() != Some(&at) && self.page.dialog(self.project)?.is_none() {
                return later(Why::NotMoved, None);
            }
            self.attempt(step, before.first)
        })?;
        if done.is_ok() {
            self.page.settle(self.project)?;
        }
        Ok((done.err(), at))
    }

    fn attempt(&self, step: &Step, first: Option<&NewPageTest>) -> Result<Try<()>> {
        let mut act = self.act(step);
        let dialog = self.page.dialog(self.project)?;
        if matches!(act.action, Action::Accept | Action::Dismiss) {
            let Some(d) = dialog else { return later(Why::AsksNothing, None) };
            let asked = asked(&d);
            if step.element.as_ref() != Some(&asked) || site(&d.address) != step.site {
                return never(Why::Asks, Some(asked));
            }
            act.dialog = Some(d);
        } else {
            if let Some(d) = dialog {
                return never(Why::Asks, Some(asked(&d)));
            }
            if let Err(why) = self.aim(step, &mut act)? {
                return Ok(Err(why));
            }
            if let Some(test) = first
                && self.missing(test)?.is_empty()
            {
                return never(Why::Already, None);
            }
        }
        let before = if act.dialog.is_some() { None } else { self.document()?.map(|d| d.0) };
        match act.start() {
            Ok(Some(done)) if done["done"] == true => Ok(Ok(())),
            Ok(Some(done)) => {
                let why = done["error"].as_str().map(|e| cut(e, MAX_SAID));
                if done["early"] == true { later(Why::Refused, why) } else { never(Why::Refused, why) }
            }
            Ok(None) => self.follow(&act, before),
            Err(e) => match self.elsewhere(step)? {
                Some(stop) => Ok(Err(Miss::Now(stop))),
                None => never(if act.file.is_some() { Why::File } else { Why::Refused }, Some(e.to_string())),
            },
        }
    }

    /// The page did not answer to an action: it asks something, or it became another one.
    /// Otherwise the action may not have been done, and must not be done twice.
    fn follow(&self, act: &Act, before: Option<Option<f64>>) -> Result<Try<()>> {
        let done = self.insist(|| {
            if self.page.dialog(self.project)?.is_some() || self.page.leaving(self.project)? {
                return Ok(Ok(()));
            }
            if let Some(i) = &act.inside
                && !self.page.frames(self.project)?.iter().any(|f| f.context == i.frame.context)
            {
                return Ok(Ok(()));
            }
            match (self.document()?, before) {
                (Some((now, _)), Some(before)) if now != before => Ok(Ok(())),
                _ => later(Why::Silent, None),
            }
        })?;
        Ok(done.map_err(Miss::Now))
    }

    fn elsewhere(&self, step: &Step) -> Result<Option<Stop>> {
        let now = self.page.address(self.project)?.map(|a| site(&a)).unwrap_or_default();
        Ok((now != *step.frame_of.as_ref().unwrap_or(&step.site)).then_some((Why::Elsewhere, Some(now))))
    }

    /// Gives the action the element of the step, which must be the only one described like it.
    fn aim(&self, step: &Step, act: &mut Act) -> Result<Try<()>> {
        if self.page.leaving(self.project)? {
            return later(Why::NotLoaded, None);
        }
        if let Some((why, now)) = self.elsewhere(step)? {
            return later(why, now);
        }
        let Some(name) = step.element.as_ref().filter(|e| *e != "page") else {
            act.name.clone_from(&step.element);
            return Ok(Ok(()));
        };
        let ask = |frame: Option<&Frame>| script(&*self.page, self.project, frame, json!({ "todo": "locate", "site": step.site, "expected": name }));
        let answers = if step.frame_of.is_some() {
            // One that does not answer may hold the element too.
            for f in self.page.frames(self.project)?.iter().filter(|f| f.origin == step.site) {
                if script(&*self.page, self.project, Some(f), json!({ "todo": "where" }))?.is_none() {
                    return later(Why::Silent, None);
                }
            }
            let frames = placed(&*self.page, self.project)?.into_iter().filter(|p| p.site.as_ref() == Some(&step.site));
            frames.map(|p| ask(Some(&p.frame))).collect()
        } else {
            vec![ask(None)]
        };
        let (mut count, mut element, mut like) = (0, None, None);
        for a in answers {
            // The page may be changing.
            let Ok(Some(a)) = a else { return later(Why::Silent, None) };
            count += a["count"].as_u64().unwrap_or(0);
            element = element.or(a["element"].as_u64());
            like = like.or_else(|| a["like"].as_str().map(|l| cut(l, 300)));
        }
        if count > 1 {
            return later(Why::Several, None);
        }
        if element.is_none() {
            return if like.is_some() { later(Why::Changed, like) } else { later(Why::NotFound, None) };
        }
        act.element = element;
        let found = act.find();
        // What the page answers now must be what it answered, in the same place.
        let same = |f: &Value| f["name"].as_str().is_some_and(|n| cut(n, 300) == *name) && (step.action == StepAction::File) == (act.action == Action::Fill && f["file"] == true);
        if !found.is_ok_and(|f| same(&f)) || act.look.site != step.site || act.inside.as_ref().map(|i| &i.page) != step.frame_of.as_ref() {
            return later(Why::NotFound, None);
        }
        act.name = Some(name.clone());
        if step.action == StepAction::File
            && let Err(e) = act.choose(self.root)
        {
            return never(Why::File, Some(e.to_string()));
        }
        Ok(Ok(()))
    }

    /// The texts expected that the page does not show now, nor its frames of the sites of the test.
    fn missing(&self, test: &NewPageTest) -> Result<Vec<String>> {
        let mut missing = test.expected.clone();
        let mut look = |frame: Option<&Frame>, from: &str| {
            if missing.is_empty() {
                return;
            }
            let Ok(Some(a)) = script(&*self.page, self.project, frame, json!({ "todo": "texts", "site": from, "value": missing })) else { return };
            let mut found = a["found"].as_array().into_iter().flatten().map(|f| f == true);
            missing.retain(|_| !found.next().unwrap_or(false));
        };
        look(None, &self.page.address(self.project)?.map(|a| site(&a)).unwrap_or_default());
        for p in placed(&*self.page, self.project)? {
            if let Some(s) = p.site.as_deref().filter(|s| knows(test, s)) {
                look(Some(&p.frame), s);
            }
        }
        Ok(missing)
    }

    /// The text of the page where the test stopped, if this says something of the failure. Only
    /// that of the sites of the test, which the user agreed to.
    fn shown(&self, test: &NewPageTest, f: &Failure) -> Option<String> {
        if !matches!(f.why, Why::Missing | Why::NotFound | Why::Changed | Why::Several | Why::NotMoved | Why::AsksNothing | Why::Refused) {
            return None;
        }
        let read = |frame: Option<&Frame>, from: &str| {
            let a = script(&*self.page, self.project, frame, json!({ "todo": "shown", "site": from, "value": f.missing, "room": MAX_SHOWN })).ok()??;
            a["text"].as_str().filter(|t| !t.is_empty()).map(|t| cut(t, MAX_SHOWN))
        };
        let here = site(&self.page.address(self.project).ok()??);
        let mut all: Vec<String> = knows(test, &here).then(|| read(None, &here)).flatten().into_iter().collect();
        let page = all.len();
        for p in placed(&*self.page, self.project).unwrap_or_default() {
            if let Some(s) = p.site.as_deref().filter(|s| knows(test, s)) {
                all.extend(read(Some(&p.frame), s));
            }
        }
        // Where the step was to be done comes first: a long page would take all the room.
        if f.step.and_then(|i| test.steps.get(i)).is_some_and(|s| s.frame_of.is_some()) {
            all.rotate_left(page);
        }
        Some(cut(&all.join("\n"), MAX_SHOWN)).filter(|t| !t.is_empty())
    }

    fn end(&self, test: &NewPageTest) -> Result<Option<(Stop, Vec<String>)>> {
        let mut missing = vec![];
        let done = self.insist(|| {
            missing.clear();
            if let Some(d) = self.page.dialog(self.project)? {
                return never(Why::Asks, Some(asked(&d)));
            }
            if self.page.leaving(self.project)? {
                return later(Why::NotLoaded, None);
            }
            let now = self.page.address(self.project)?.map(|a| site(&a)).unwrap_or_default();
            if !knows(test, &now) {
                return later(Why::Elsewhere, Some(now));
            }
            missing = self.missing(test)?;
            if missing.is_empty() { Ok(Ok(())) } else { later(Why::Missing, None) }
        })?;
        Ok(done.err().map(|s| (s, missing)))
    }
}

fn asked(d: &Dialog) -> String {
    format!("{} {}", d.kind, json!(d.message))
}

/// Whether the user agreed for this site in the session the test comes from.
fn knows(test: &NewPageTest, s: &str) -> bool {
    s == site(&test.address) || test.steps.iter().any(|t| t.site == s)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use super::super::Seen;
    use super::*;

    const SITE: &str = "http://a.test";

    /// A shop: "Add" adds what the field holds, "Empty" asks first. What it was asked is kept.
    #[derive(Default)]
    struct Shop {
        /// Elements of this name.
        adds: u64,
        down: bool,
        closed: bool,
        /// Its buttons do nothing, and it does not say so.
        stuck: bool,
        /// What it shows from the start.
        full: bool,
        /// Shows it once it was asked for an element: late.
        late: bool,
        /// Its address does not change.
        still: bool,
        opened: Mutex<u64>,
        asked: Mutex<bool>,
        dialog: Mutex<Option<Dialog>>,
        said: Mutex<Vec<String>>,
    }

    impl WebPage for Shop {
        fn is_open(&self, _: i64) -> bool {
            !self.closed
        }
        fn address(&self, _: i64) -> Result<Option<String>> {
            let clicks = self.said.lock().unwrap().iter().filter(|s| s.starts_with("click")).count();
            Ok((!self.closed).then(|| format!("{SITE}/list{}", if self.still || clicks == 0 { "".into() } else { format!("?{clicks}") })))
        }
        fn reload(&self, _: i64) -> Result<()> {
            Ok(())
        }
        fn open(&self, _: i64, address: &str) -> Result<()> {
            self.said.lock().unwrap().push(format!("open {address}"));
            *self.opened.lock().unwrap() += 1;
            Ok(())
        }
        fn forget(&self, _: i64, sites: &[String]) -> Result<()> {
            self.said.lock().unwrap().push(format!("forget {}", sites.join(",")));
            Ok(())
        }
        fn look(&self, _: i64, _: bool) -> Result<Option<Seen>> {
            Ok(None)
        }
        fn frames(&self, _: i64) -> Result<Vec<Frame>> {
            Ok(vec![])
        }
        fn run(&self, _: i64, _: Option<&Frame>, expression: &str) -> Result<Option<Value>> {
            let r: Value = serde_json::from_str(expression.rsplit_once(")(").unwrap().1.trim_end_matches(')')).unwrap();
            let names = [(1, "button \"Add\", in: \"Shop\""), (2, "text field \"Name\""), (3, "button \"Empty\"")];
            let todo = r["todo"].as_str().unwrap();
            Ok(Some(match todo {
                "where" => json!({ "site": if self.down { Value::Null } else { json!(SITE) }, "doc": *self.opened.lock().unwrap() }),
                "locate" => {
                    *self.asked.lock().unwrap() = true;
                    let found = names.iter().find(|n| r["expected"] == n.1);
                    let count = found.map_or(0, |n| if n.0 == 1 { self.adds } else { 1 });
                    json!({ "count": count, "element": found.filter(|_| count == 1).map(|n| n.0), "like": if r["expected"].as_str().unwrap().starts_with("button \"Empty\"") { json!("button \"Empty\"") } else { Value::Null } })
                }
                "find" => json!({ "name": names.iter().find(|n| r["element"] == n.0).map(|n| n.1), "file": false }),
                "texts" => {
                    let list = r["value"].as_array().unwrap();
                    json!({ "found": list.iter().map(|t| (self.full || (self.late && *self.asked.lock().unwrap()) || self.said.lock().unwrap().len() > 1) && t == "Total : 3 €").collect::<Vec<_>>() })
                }
                "shown" => json!({ "text": "Shop\nTotal : 03 €" }),
                _ => {
                    self.said.lock().unwrap().push(format!("{todo} {} {}", r["element"], r["value"]));
                    if self.stuck {
                        return Ok(None);
                    }
                    if r["element"] == 3 {
                        let (session, kind, message) = (String::new(), "confirm".to_owned(), "Sure?".to_owned());
                        *self.dialog.lock().unwrap() = Some(Dialog { id: 1, session, kind, message, default: String::new(), address: format!("{SITE}/list") });
                        return Ok(None);
                    }
                    json!({ "done": true })
                }
            }))
        }
        fn give(&self, _: i64, _: Option<&Frame>, _: &str, _: &Path) -> Result<bool> {
            Ok(false)
        }
        fn dialog(&self, _: i64) -> Result<Option<Dialog>> {
            Ok(self.dialog.lock().unwrap().clone())
        }
        fn answer(&self, _: i64, _: &Dialog, accept: bool, _: &str) -> Result<bool> {
            self.said.lock().unwrap().push(format!("answer {accept}"));
            Ok(self.dialog.lock().unwrap().take().is_some())
        }
        fn leaving(&self, _: i64) -> Result<bool> {
            Ok(false)
        }
        fn settle(&self, _: i64) -> Result<()> {
            Ok(())
        }
    }

    fn step(action: StepAction, element: &str, value: Option<&str>) -> Step {
        Step { action, site: SITE.into(), element: Some(element.into()), frame_of: None, value: value.map(Into::into), page: None }
    }

    fn run(shop: &Arc<Shop>, steps: Vec<Step>, expected: &str) -> (Replay, usize) {
        let test = NewPageTest { name: "t".into(), address: format!("{SITE}/list"), steps, expected: vec!["Total : 3 €".into(), expected.into()], fresh: false };
        let last = Mutex::new(0);
        let stop = CancellationToken::new();
        let player = Player { page: shop.clone(), project: 1, root: &PathBuf::from("."), patience: Duration::ZERO, stop: &stop };
        let r = player.play(&test, |i| *last.lock().unwrap() = i).unwrap();
        (r, last.into_inner().unwrap())
    }

    #[test]
    fn plays_each_step_and_says_where_it_stops() {
        use StepAction::*;
        let add = || step(Click, "button \"Add\", in: \"Shop\"", None);
        let name = || step(Fill, "text field \"Name\"", Some("Bread"));
        let empty = || step(Click, "button \"Empty\"", None);
        let yes = || step(Accept, "confirm \"Sure?\"", None);
        let shop = Arc::new(Shop { adds: 1, ..Default::default() });

        let (r, last) = run(&shop, vec![name(), add(), empty(), yes()], "Total : 3 €");
        assert!(r.passed && r.failure.is_none() && last == 4, "{r:?}");
        assert_eq!(shop.said.lock().unwrap().drain(..).collect::<Vec<_>>(), ["open http://a.test/list", "fill 2 \"Bread\"", "click 1 null", "click 3 null", "answer true"]);

        let why = |shop: &Arc<Shop>, steps: Vec<Step>, expected: &str| {
            shop.said.lock().unwrap().clear();
            let f = run(shop, steps, expected).0.failure.unwrap();
            *shop.dialog.lock().unwrap() = None;
            (f.step, f.why, f.missing.len())
        };
        assert_eq!(why(&shop, vec![name()], "Bread"), (Some(1), Why::Missing, 1));
        // What the page shows, but not once it is on another site.
        assert_eq!(run(&shop, vec![name()], "Bread").0.failure.unwrap().shown.as_deref(), Some("Shop\nTotal : 03 €"));
        assert_eq!(run(&shop, vec![Step { site: "http://b.test".into(), ..name() }], "").0.failure.unwrap().shown, None);
        assert_eq!(why(&shop, vec![name(), step(Click, "button \"Buy\"", None)], ""), (Some(1), Why::NotFound, 0));
        assert_eq!(why(&shop, vec![yes()], ""), (Some(0), Why::AsksNothing, 0));
        // Another question than the one the agent answered, or one more.
        assert_eq!(why(&shop, vec![empty(), step(Accept, "confirm \"Delete all?\"", None)], ""), (Some(1), Why::Asks, 0));
        assert_eq!(why(&shop, vec![empty(), add()], ""), (Some(1), Why::Asks, 0));
        assert_eq!(why(&shop, vec![empty()], ""), (Some(1), Why::Asks, 0));
        // The same name in another row.
        assert_eq!(why(&shop, vec![step(Click, "button \"Empty\", in: \"Bread\"", None)], ""), (Some(0), Why::Changed, 0));
        // A file field was expected.
        assert_eq!(why(&shop, vec![step(File, "text field \"Name\"", Some("a.png"))], ""), (Some(0), Why::NotFound, 0));
        let other = Step { site: "http://b.test".into(), ..name() };
        assert_eq!(why(&shop, vec![other], ""), (Some(0), Why::Elsewhere, 0));

        // Done or not: never tried twice.
        let stuck = Arc::new(Shop { adds: 1, stuck: true, ..Default::default() });
        assert_eq!(why(&stuck, vec![add()], "Total : 3 €"), (Some(0), Why::Silent, 0));
        assert_eq!(stuck.said.lock().unwrap().len(), 2);
        assert_eq!(why(&Arc::new(Shop { adds: 1, full: true, ..Default::default() }), vec![add()], "Total : 3 €"), (None, Why::Already, 0));

        assert_eq!(why(&Arc::new(Shop { adds: 1, late: true, ..Default::default() }), vec![add()], "Total : 3 €"), (None, Why::Already, 0));

        // The address changed between the two steps.
        let on = |s: Step, page: &str| Step { page: Some(format!("{SITE}/{page}")), ..s };
        let moves = || vec![on(add(), "list"), on(name(), "order/7")];
        assert!(run(&Arc::new(Shop { adds: 1, ..Default::default() }), moves(), "Total : 3 €").0.passed);
        assert_eq!(why(&Arc::new(Shop { adds: 1, still: true, ..Default::default() }), moves(), ""), (Some(1), Why::NotMoved, 0));
        // It was there from the start.
        let there = vec![on(add(), "order/7"), on(name(), "list")];
        assert!(run(&Arc::new(Shop { adds: 1, still: true, ..Default::default() }), there, "Total : 3 €").0.failure.is_none_or(|f| f.why != Why::NotMoved));

        let clean = Arc::new(Shop { adds: 1, ..Default::default() });
        let test = NewPageTest { name: "t".into(), address: format!("{SITE}/list"), steps: vec![Step { site: "http://b.test".into(), ..add() }], expected: vec!["x".into()], fresh: true };
        play(clean.clone(), 1, &PathBuf::from("."), &test, &CancellationToken::new(), |_| {}).unwrap();
        assert_eq!(clean.said.lock().unwrap()[..3], ["open http://a.test/list", "forget http://a.test,http://b.test", "open http://a.test/list"]);

        let two = Arc::new(Shop { adds: 2, ..Default::default() });
        assert_eq!(why(&two, vec![add()], ""), (Some(0), Why::Several, 0));
        assert_eq!(two.said.lock().unwrap().len(), 1);
        assert_eq!(why(&Arc::new(Shop { down: true, ..Default::default() }), vec![name()], ""), (None, Why::NotLoaded, 0));
        assert_eq!(why(&Arc::new(Shop { closed: true, ..Default::default() }), vec![name()], ""), (None, Why::Closed, 0));
    }
}
