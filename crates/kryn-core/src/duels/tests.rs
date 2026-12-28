use std::path::PathBuf;

use super::*;
use crate::git::tests::{commit, git, repo, write};
use crate::providers::{ProviderInput, ProviderKind};

struct Env {
    _tmp: (tempfile::TempDir, tempfile::TempDir),
    st: Storage,
    dir: PathBuf,
    project: i64,
    local: i64,
    remote: i64,
}

fn env() -> Env {
    let (tmp, dir) = repo();
    write(&dir, "a.txt", "one\n");
    git(&dir, &["add", "."]);
    commit(&dir, "init");
    let data = tempfile::tempdir().unwrap();
    let st = Storage::open(data.path()).unwrap();
    let project = projects::add(&st.data, &dir).unwrap().id;
    let provider = |name: &str, url: &str| {
        let input = ProviderInput { id: None, kind: ProviderKind::Ollama, name: name.into(), base_url: url.into(), enabled: true, max_parallel: None };
        providers::upsert(&st.config, &input).unwrap().id
    };
    let (local, remote) = (provider("Local", "http://127.0.0.1:1"), provider("Remote", "https://models.example.com"));
    Env { _tmp: (tmp, data), st, dir, project, local, remote }
}

impl Env {
    fn db(&self) -> &Db {
        &self.st.data
    }

    fn input(&self, providers: &[i64], check: bool) -> DuelInput {
        DuelInput {
            project_id: self.project,
            request: " Do it all\nwith care ".into(),
            autonomous: true,
            check: check.then(|| Check { command: " cargo test ".into(), timeout_s: 60 }),
            contestants: providers.iter().map(|p| ContestantInput { agent_id: None, provider_id: *p, model: "m".into() }).collect(),
        }
    }

    fn start(&self, duel: i64) -> Vec<Launch> {
        std::iter::from_fn(|| start_next(&self.st, duel).unwrap()).map(|s| s.launch.unwrap()).collect()
    }

    /// The number of the last start or check.
    fn run(&self, session: i64) -> i64 {
        self.db().conn().unwrap().query_row("SELECT check_number FROM contestants WHERE session_id = ?1", [session], |r| r.get(0)).unwrap()
    }

    fn sending(&self, session: i64) -> bool {
        sending(self.db(), session, self.run(session)).unwrap()
    }

    /// What a turn leaves in the database, then its end.
    fn answer(&self, session: i64, status: &str) -> Ended {
        assert!(self.sending(session));
        {
            let conn = self.db().conn().unwrap();
            conn.execute("INSERT INTO messages (session_id, role, content, status) VALUES (?1, 'user', 'Do it all\nwith care', 'done')", [session]).unwrap();
            conn.execute("INSERT INTO messages (session_id, role, content, status) VALUES (?1, 'assistant', 'ok', 'done')", [session]).unwrap();
            conn.execute("UPDATE sessions SET status = ?1 WHERE id = ?2", (status, session)).unwrap();
            conn.execute("UPDATE contestants SET started_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-2 seconds') WHERE session_id = ?1", [session]).unwrap();
        }
        session_ended(self.db(), session, None).unwrap().unwrap()
    }

    fn states(&self, duel: i64) -> Vec<String> {
        get(self.db(), duel).unwrap().contestants.into_iter().map(|c| c.status).collect()
    }
}

#[test]
fn a_local_project_refuses_remote_contestants() {
    let e = env();
    projects::set_local_only(e.db(), e.project, true).unwrap();
    let error = create(&e.st, &e.input(&[e.local, e.remote], false)).unwrap_err().to_string();
    assert!(error.contains("only uses local models: “Remote”"), "{error}");
    create(&e.st, &e.input(&[e.local, e.local], false)).unwrap();
}

fn passed() -> CheckRun {
    CheckRun { command: "cargo test".into(), passed: true, ending: checks::Ending::Exited, exit_code: Some(0), duration_ms: 5, output: "ok".into() }
}

#[test]
fn local_models_take_turns_and_all_start_from_the_same_commit() {
    let e = env();
    let duel = create(&e.st, &e.input(&[e.local, e.remote, e.local, e.remote], true)).unwrap();
    assert_eq!((duel.title.as_str(), duel.request.as_str()), ("Do it all", "Do it all\nwith care"));
    assert_eq!(duel.check.as_ref().unwrap().command, "cargo test");
    let first = e.start(duel.id);
    assert_eq!(first.len(), 3);
    assert_eq!(e.states(duel.id), ["running", "running", "waiting", "running"]);
    // A commit of the user meanwhile does not change where the others start.
    write(&e.dir, "a.txt", "two\n");
    git(&e.dir, &["add", "."]);
    commit(&e.dir, "later");

    let local = first[0].session_id;
    let run = e.answer(local, "idle").to_check.unwrap();
    assert!(e.start(duel.id).is_empty(), "the check of the first one is not over");
    assert!(check_of(e.db(), local, run).unwrap().is_some() && check_of(e.db(), first[1].session_id, 1).unwrap().is_none());
    checked(e.db(), local, run, &Ok(passed())).unwrap();
    let next = e.start(duel.id);
    assert_eq!(next.len(), 1);
    for l in first.iter().chain(&next) {
        let s = sessions::get(e.db(), l.session_id).unwrap();
        assert_eq!((s.permission_level, l.text.as_str()), (PermissionLevel::Autonomous, "Do it all\nwith care"));
        assert_eq!(std::fs::read_to_string(Path::new(&s.worktree.unwrap().path).join("a.txt")).unwrap().trim(), "one");
    }
    let c = get(e.db(), duel.id).unwrap().contestants.remove(0);
    assert!(c.status == "done" && c.check.unwrap().passed && (1900..10_000).contains(&c.worked_ms) && c.started_at.is_none());
    // Another message of the user in this session changes nothing.
    assert!(!session_ended(e.db(), local, None).unwrap().unwrap().to_check.is_some());
    assert!(session_ended(e.db(), 9999, None).unwrap().is_none());
    assert_eq!(e.states(duel.id)[0], "done");
}

#[test]
fn a_duel_stops_and_a_contestant_goes_on() {
    let e = env();
    let id = create(&e.st, &e.input(&[e.local, e.local, e.remote], true)).unwrap().id;
    let first = e.start(id);
    let (local, remote) = (first[0].session_id, first[1].session_id);
    let run = e.answer(remote, "idle").to_check.unwrap();
    assert!(e.sending(local));
    assert!(delete(e.db(), id, true).unwrap_err().to_string().contains("Stop this duel first"));
    assert_eq!(stop(e.db(), id).unwrap(), [local, remote]);
    assert_eq!(e.states(id), ["running", "cancelled", "done"]);
    // A check that ends after that says nothing.
    checked(e.db(), remote, run, &Ok(passed())).unwrap();
    assert!(get(e.db(), id).unwrap().contestants[2].check.is_none());
    e.db().conn().unwrap().execute("UPDATE contestants SET started_at = NULL WHERE session_id = ?1", [local]).unwrap();
    assert!(e.answer(local, "cancelled").to_check.is_none());
    assert!(e.start(id).is_empty());

    retry(e.db(), id, 1).unwrap();
    assert!(retry(e.db(), id, 3).is_err(), "it is done");
    let again = e.start(id);
    assert_eq!((again[0].session_id, again[0].text.as_str()), (local, GO_ON));
    let run = e.answer(local, "idle").to_check.unwrap();
    assert!(get(e.db(), id).unwrap().contestants[0].worked_ms >= 3900, "both times count");
    // Could not run: said, and the work is done all the same.
    checked(e.db(), local, run, &Err("no such program".into())).unwrap();
    let c = get(e.db(), id).unwrap().contestants.remove(0);
    assert_eq!((c.status.as_str(), c.check_error.as_deref(), c.check.is_none()), ("done", Some("no such program"), true));
    let (session, again) = check_again(e.db(), id, 1).unwrap();
    assert!(session == local && again > run);
    assert!(check_again(e.db(), id, 1).is_err(), "it runs already");
    // The end of the previous run, stopped, is not the result of this one.
    checked(e.db(), local, run, &Err("stopped".into())).unwrap();
    assert!(e.states(id)[0] == "checking" && check_of(e.db(), local, run).unwrap().is_none());
    checked(e.db(), local, again, &Ok(passed())).unwrap();

    // Its request never reached the session: it is sent there, not "go on". A check changes neither
    // its state nor its error.
    retry(e.db(), id, 2).unwrap();
    let second = e.start(id).remove(0).session_id;
    start_failed(e.db(), second, e.run(second), "The preparation of the copy was stopped.").unwrap();
    assert!(!e.sending(second));
    let (_, run) = check_again(e.db(), id, 2).unwrap();
    checked(e.db(), second, run, &Ok(passed())).unwrap();
    let c = get(e.db(), id).unwrap().contestants.remove(1);
    assert!(c.status == "error" && c.error.unwrap().contains("preparation") && c.check.unwrap().passed);
    retry(e.db(), id, 2).unwrap();
    let third = e.start(id).remove(0);
    assert!(third.session_id == second && third.text.starts_with("Do it all"));
    // Stopped before its request is sent: it is not sent.
    let old = e.run(second);
    assert!(preparing(e.db(), second, old).unwrap());
    stop(e.db(), id).unwrap();
    assert!(!preparing(e.db(), second, old).unwrap() && !e.sending(second));
    assert_eq!(e.states(id)[1], "cancelled");
    // The user wrote there meanwhile: that is not the request.
    e.db().conn().unwrap().execute("INSERT INTO messages (session_id, role, content, status) VALUES (?1, 'user', 'hello', 'done')", [second]).unwrap();
    assert_eq!(retry(e.db(), id, 2).unwrap(), Some(second));
    assert!(e.start(id).remove(0).text.starts_with("Do it all"));
    // Nor does the end of an answer to the user, before the request is sent.
    session_ended(e.db(), second, None).unwrap();
    assert_eq!(e.states(id)[1], "running");
    // The end of the start that was stopped says nothing of this one.
    start_failed(e.db(), second, old, "stopped").unwrap();
    assert!(!sending(e.db(), second, old).unwrap() && preparing(e.db(), second, e.run(second)).unwrap());

    // Kryn closed meanwhile, then a session deleted.
    recover_interrupted(e.db()).unwrap();
    assert_eq!(e.states(id), ["done", "interrupted", "done"]);
    sessions::delete(e.db(), third.session_id, true).unwrap();
    assert!(check_again(e.db(), id, 2).is_err());
    assert_eq!((merged(e.db(), remote).unwrap(), merged(e.db(), 9999).unwrap()), (Some(id), None));
    assert_eq!(list(e.db(), e.project).unwrap()[0].winner, Some(3));
    delete(e.db(), id, false).unwrap();
    assert!(list(e.db(), e.project).unwrap().is_empty() && sessions::get(e.db(), local).is_ok());
}

#[test]
fn what_was_compared_stays_as_it_was() {
    let e = env();
    let id = create(&e.st, &e.input(&[e.local, e.remote, e.remote, e.remote], true)).unwrap().id;
    let s: Vec<i64> = e.start(id).iter().map(|l| l.session_id).collect();
    let used = |session: i64| {
        let sql = "INSERT INTO messages (session_id, role, content, status, provider_name, model, metrics) VALUES (?1, 'assistant', 'x', 'done', 'P', 'm', '{\"promptTokens\":7}')";
        e.db().conn().unwrap().execute(sql, [session]).unwrap();
    };
    used(s[0]);
    let run = e.answer(s[0], "idle").to_check.unwrap();
    checked(e.db(), s[0], run, &Ok(passed())).unwrap();
    // Asked by the user afterwards: not part of the answer.
    used(s[0]);
    // The second one is still being checked, the third one failed, the last one still works.
    e.answer(s[1], "idle");
    e.answer(s[2], "error");
    assert!(results(e.db(), e.project).unwrap().is_empty());
    assert_eq!(merged(e.db(), s[0]).unwrap(), Some(id));
    let kept = results(e.db(), e.project).unwrap();
    assert_eq!(kept.iter().map(|r| (r.provider_id, r.kept, r.passed)).collect::<Vec<_>>(), [(e.local, true, Some(true)), (e.remote, false, None)]);
    assert!(kept[0].worked_ms >= 1900 && kept[0].uses.as_ref().unwrap().len() == 1);

    // Nothing that happens later changes it, not even another merge of the same one.
    e.answer(s[3], "idle");
    retry(e.db(), id, 3).unwrap();
    assert_eq!(merged(e.db(), s[0]).unwrap(), None);
    assert_eq!(results(e.db(), e.project).unwrap(), kept);
    // Another choice does.
    assert_eq!(merged(e.db(), s[1]).unwrap(), Some(id));
    assert_eq!(results(e.db(), e.project).unwrap().iter().map(|r| r.kept).collect::<Vec<_>>(), [false, true, false]);
    stop(e.db(), id).unwrap();
    delete(e.db(), id, false).unwrap();
    assert_eq!(results(e.db(), e.project).unwrap().len(), 3);
}

#[test]
fn a_contestant_merged_by_hand_is_found() {
    let e = env();
    let id = create(&e.st, &e.input(&[e.remote, e.remote, e.remote], false)).unwrap().id;
    let s: Vec<i64> = e.start(id).iter().map(|l| l.session_id).collect();
    let copy = |n: usize| PathBuf::from(sessions::get(e.db(), s[n]).unwrap().worktree.unwrap().path);
    write(&copy(0), "a.txt", "first\n");
    write(&copy(1), "a.txt", "second\n");
    write(&copy(2), "a.txt", "second\n");
    for x in &s {
        e.answer(*x, "idle");
    }
    assert!(!find_merged(e.db(), id).unwrap());
    let work = |n: usize| crate::git::merge::session_work(e.db(), e.project, s[n]).unwrap().to;
    // The same content does not tell where it comes from, the commits do.
    write(&e.dir, "a.txt", "second\n");
    git(&e.dir, &["add", "."]);
    commit(&e.dir, "by hand");
    assert!(!find_merged(e.db(), id).unwrap());
    git(&e.dir, &["checkout", "-q", "--detach", &work(0)]);
    assert!(!find_merged(e.db(), id).unwrap(), "only looked at");
    git(&e.dir, &["checkout", "-q", "main"]);
    git(&e.dir, &["-c", "user.name=t", "-c", "user.email=t@t", "merge", "-q", "-m", "m", &work(2)]);
    assert!(find_merged(e.db(), id).unwrap());
    assert_eq!(get(e.db(), id).unwrap().winner, Some(3));
    assert!(!find_merged(e.db(), id).unwrap(), "already known");
    assert!(keep(e.db(), s[0], false).unwrap().is_none(), "what is found does not replace a choice");
    delete(e.db(), id, true).unwrap();
    assert!(results(e.db(), e.project).unwrap().is_empty());
}

#[test]
fn a_deleted_session_does_not_block_the_next_ones() {
    let e = env();
    let id = create(&e.st, &e.input(&[e.local, e.local], false)).unwrap().id;
    let first = e.start(id).remove(0).session_id;
    sessions::delete(e.db(), first, true).unwrap();
    assert_eq!(e.states(id), ["interrupted", "waiting"]);
    let second = e.start(id).remove(0).session_id;
    assert!(e.answer(second, "idle").to_check.is_none());
    assert_eq!(e.states(id), ["interrupted", "done"]);
}

#[test]
fn a_duel_deleted_while_a_copy_is_made_leaves_no_session() {
    let e = env();
    let duel = create(&e.st, &e.input(&[e.local, e.local], false)).unwrap();
    stop(e.db(), duel.id).unwrap();
    delete(e.db(), duel.id, false).unwrap();
    assert!(prepare(&e.st, &duel, &duel.contestants[0]).is_err());
    assert!(sessions::list(e.db(), e.project).unwrap().is_empty());
}

#[test]
fn what_cannot_start_is_refused() {
    let e = env();
    let why = |i: DuelInput| create(&e.st, &i).unwrap_err().to_string();
    assert!(why(e.input(&[e.local], false)).contains("2 to 4"));
    assert!(why(e.input(&[e.local; 5], false)).contains("2 to 4"));
    assert!(why(DuelInput { request: " ".into(), ..e.input(&[e.local; 2], false) }).contains("have to do"));
    let shell = Some(Check { command: "a && b".into(), timeout_s: 60 });
    assert!(why(DuelInput { check: shell, ..e.input(&[e.local; 2], false) }).contains("No shell"));
    assert!(create(&e.st, &e.input(&[e.local, 999], false)).is_err());
    assert!(list(e.db(), e.project).unwrap().is_empty());
}
