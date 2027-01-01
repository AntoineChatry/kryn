use std::path::PathBuf;

use super::*;
use crate::agents::Role;
use crate::git::tests::{commit, git, repo, write};
use crate::providers::{ProviderInput, ProviderKind};

struct Env {
    _tmp: (tempfile::TempDir, tempfile::TempDir),
    st: Storage,
    dir: PathBuf,
    project: i64,
    provider: i64,
}

impl Env {
    fn db(&self) -> &Db {
        &self.st.data
    }

    fn agent(&self, role: Role) -> i64 {
        agents::list(&self.st.config).unwrap().into_iter().find(|a| a.spec.role == role).unwrap().id
    }

    fn plan(&self) -> (Plan, Launch) {
        create(&self.st, self.project, self.agent(Role::Planner), self.provider, "m", "Do it all\nwith care").unwrap()
    }

    /// Approved, with these dependencies.
    fn approved(&self, deps: &[&[u32]], autonomous: bool) -> i64 {
        let id = self.plan().0.id;
        let tasks: Vec<_> = deps
            .iter()
            .enumerate()
            .map(|(i, d)| json!({"title": format!("T{}", i + 1), "instructions": "do", "agent": "Coder", "depends_on": d}))
            .collect();
        propose(self.db(), id, &json!({"title": "P", "tasks": tasks})).unwrap();
        approve(&self.st, id, autonomous).unwrap();
        id
    }

    fn start(&self, plan: i64) -> Vec<Started> {
        std::iter::from_fn(|| start_next(&self.st, plan).unwrap()).collect()
    }

    /// What a turn leaves in the database.
    fn answer(&self, session: i64, status: &str, text: &str) {
        let conn = self.db().conn().unwrap();
        conn.execute(
            "INSERT INTO messages (session_id, role, content, status) VALUES (?1, 'assistant', ?2, 'done')",
            (session, text),
        )
        .unwrap();
        conn.execute("UPDATE sessions SET status = ?1 WHERE id = ?2", (status, session)).unwrap();
    }

    fn copy(&self, session: i64) -> PathBuf {
        sessions::get(self.db(), session).unwrap().worktree.unwrap().path.into()
    }

    fn states(&self, plan: i64) -> Vec<String> {
        get(self.db(), plan).unwrap().tasks.into_iter().map(|t| t.status).collect()
    }
}

fn env() -> Env {
    let (tmp, dir) = repo();
    write(&dir, "a.txt", "one\n");
    git(&dir, &["add", "."]);
    commit(&dir, "init");
    let data = tempfile::tempdir().unwrap();
    let st = Storage::open(data.path()).unwrap();
    let project = projects::add(&st.data, &dir).unwrap().id;
    let input = ProviderInput {
        id: None,
        kind: ProviderKind::Ollama,
        name: "Local".into(),
        base_url: "http://127.0.0.1:1".into(),
        enabled: true,
        max_parallel: None,
    };
    let provider = providers::upsert(&st.config, &input).unwrap().id;
    Env { _tmp: (tmp, data), st, dir, project, provider }
}

fn launched(s: &Started) -> &Launch {
    s.launch.as_ref().unwrap()
}

#[test]
fn dependencies() {
    let check = |d: &[&[u32]]| check_dependencies(d).map_err(|e| e.to_string());
    assert!(check(&[]).is_ok());
    assert!(check(&[&[], &[1], &[1], &[2, 3]]).is_ok());
    assert!(check(&[&[2], &[]]).is_ok(), "the order of the list does not matter");
    assert!(check(&[&[1]]).unwrap_err().contains("Task 1 cannot depend on task 1"));
    assert!(check(&[&[0]]).is_err() && check(&[&[2]]).is_err());
    assert!(check(&[&[], &[3], &[2]]).unwrap_err().contains("Task 2 waits for itself"));
}

#[test]
fn each_task_gets_the_model_of_its_agent_or_of_its_type() {
    let e = env();
    let (coder, tester) = (e.agent(Role::Coder), e.agent(Role::Tester));
    routing::set(&e.st.config, Role::Coder, Some((e.provider, "code"))).unwrap();
    routing::set(&e.st.config, Role::Tester, Some((e.provider, "tests"))).unwrap();
    let mut own = agents::get(&e.st.config, tester).unwrap().spec;
    (own.provider_id, own.model) = (Some(e.provider), Some("own".into()));
    agents::save(&e.st.config, Some(tester), &own).unwrap();
    let id = e.plan().0.id;
    let task = |agent: &str| json!({"title": "T", "instructions": "i", "agent": agent, "depends_on": []});
    propose(e.db(), id, &json!({"title": "P", "tasks": [task("Coder"), task("Tester"), task("Reviewer")]})).unwrap();
    let tasks = get(e.db(), id).unwrap().tasks;
    assert_eq!(tasks[0].agent_id, coder);
    assert_eq!(tasks.iter().map(|t| t.model.as_str()).collect::<Vec<_>>(), ["code", "own", "m"]);
}

#[test]
fn a_local_project_keeps_the_tasks_on_local_models() {
    let e = env();
    let input = ProviderInput { id: None, kind: ProviderKind::Openai, name: "Far".into(), base_url: "https://models.example.com/v1".into(), enabled: true, max_parallel: None };
    let far = providers::upsert(&e.st.config, &input).unwrap().id;
    routing::set(&e.st.config, Role::Coder, Some((far, "code"))).unwrap();
    let propose_one = |plan: i64| {
        propose(e.db(), plan, &json!({"title": "P", "tasks": [{"title": "T", "instructions": "i", "agent": "Coder", "depends_on": []}]})).unwrap();
        get(e.db(), plan).unwrap().tasks[0].provider_id
    };
    let before = e.plan().0.id;
    assert_eq!(propose_one(before), far);
    projects::set_local_only(e.db(), e.project, true).unwrap();
    // The plan was made before: its task does not start.
    assert!(approve(&e.st, before, false).unwrap_err().to_string().contains("only uses local models: “Far”"));
    assert_eq!(propose_one(e.plan().0.id), e.provider);
    assert!(create(&e.st, e.project, e.agent(Role::Planner), far, "m", "x").unwrap_err().to_string().contains("only uses local models"));
}

#[test]
fn proposals_are_checked_and_can_be_replaced() {
    let e = env();
    let (p, launch) = e.plan();
    assert_eq!((p.title.as_str(), p.status.as_str(), p.tasks.len()), ("Do it all", "draft", 0));
    assert!(launch.text.contains("“Coder”: reads the project, changes files, runs commands."), "{}", launch.text);
    assert!(launch.text.contains("“Reviewer”: only reads the project.") && !launch.text.contains("“Planner”"));
    assert!(launch.text.ends_with("Request:\nDo it all\nwith care"));
    let s = sessions::get(e.db(), launch.session_id).unwrap();
    assert_eq!((s.permission_level, s.title.as_str()), (PermissionLevel::ReadOnly, "Do it all"));
    let tools = sessions::tools(&e.st, &Default::default(), s.id).unwrap();
    assert!(tools.iter().any(|t| t.name == "propose_plan"));

    let task = |agent: &str, deps: Value| json!({"title": "T", "instructions": "i", "agent": agent, "depends_on": deps});
    let refused = |v: Value| propose(e.db(), p.id, &v).unwrap_err().to_string();
    assert!(refused(json!({"title": "x", "tasks": []})).contains("no task"));
    assert!(refused(json!({"title": "x"})).contains("missing field `tasks`"));
    assert!(refused(json!({"title": "x", "tasks": [task("Boss", json!([]))]})).contains("Unknown agent “Boss”. Agents of the list: Coder"));
    assert!(refused(json!({"title": "x", "tasks": [task("Coder", json!([1]))]})).contains("cannot depend"));
    let many: Vec<_> = (0..=MAX_TASKS).map(|_| task("Coder", json!([]))).collect();
    assert!(refused(json!({"title": "x", "tasks": many})).contains("Too many"));
    assert!(approve(&e.st, p.id, false).unwrap_err().to_string().contains("no task"));

    propose(e.db(), p.id, &json!({"title": "First", "tasks": [task("Coder", json!([]))]})).unwrap();
    propose(e.db(), p.id, &json!({"title": "Second", "tasks": [task("coder ", json!([])), task("Tester", json!([1, 1]))]})).unwrap();
    let p = get(e.db(), p.id).unwrap();
    assert_eq!((p.title.as_str(), p.tasks.len()), ("Second", 2));
    assert_eq!((p.tasks[1].agent_name.as_str(), &p.tasks[1].depends_on, p.tasks[1].model.as_str()), ("Tester", &vec![1], "m"));

    // The user changes it.
    let input = TaskInput {
        title: "Mine".into(),
        instructions: "x".into(),
        agent_id: e.agent(Role::Reviewer),
        provider_id: e.provider,
        model: "big".into(),
        depends_on: vec![],
    };
    let saved = save(&e.st, p.id, "Third", std::slice::from_ref(&input)).unwrap();
    assert_eq!((saved.tasks.len(), saved.tasks[0].agent_name.as_str(), saved.tasks[0].model.as_str()), (1, "Reviewer", "big"));
    // Not while the planner may replace it.
    e.db().conn().unwrap().execute("UPDATE sessions SET status = 'running' WHERE id = ?1", [s.id]).unwrap();
    assert!(save(&e.st, p.id, "x", &[input]).is_err() && approve(&e.st, p.id, false).is_err());
    e.db().conn().unwrap().execute("UPDATE sessions SET status = 'idle' WHERE id = ?1", [s.id]).unwrap();

    refuse(e.db(), p.id).unwrap();
    assert!(refused(json!({"title": "x", "tasks": [task("Coder", json!([]))]})).contains("already answered"));
    assert!(approve(&e.st, p.id, false).is_err() && start_next(&e.st, p.id).unwrap().is_none());
    delete(e.db(), p.id).unwrap();
    assert!(sessions::get(e.db(), s.id).is_ok());
}

#[test]
fn tasks_run_in_order_from_the_work_of_the_others() {
    let e = env();
    // 3 waits for 1, 4 for both.
    let id = e.approved(&[&[], &[], &[1], &[1, 2]], true);
    let first = e.start(id);
    assert_eq!(first.iter().map(|s| s.number).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(e.states(id), ["running", "running", "waiting", "waiting"]);
    let (one, two) = (launched(&first[0]).session_id, launched(&first[1]).session_id);
    assert_ne!(e.copy(one), e.copy(two));
    let s = sessions::get(e.db(), one).unwrap();
    assert_eq!((s.permission_level, s.title.as_str()), (PermissionLevel::Autonomous, "1. T1"));
    assert!(launched(&first[0]).text.contains("<request>\nDo it all\nwith care\n</request>"));

    write(&e.copy(one), "one.txt", "1");
    write(&e.copy(two), "a.txt", "two\n");
    e.answer(one, "idle", "Made one.txt");
    assert_eq!(session_ended(e.db(), one, None).unwrap(), Some(id));
    let next = e.start(id);
    assert_eq!(next.iter().map(|s| s.number).collect::<Vec<_>>(), [3]);
    let l = launched(&next[0]);
    assert!(l.text.contains("Files changed: one.txt\nIts last answer:\nMade one.txt\n</task>"), "{}", l.text);
    assert!(e.copy(l.session_id).join("one.txt").exists());
    // The next agent can read what the first one changed.
    let commits = l.text.split("commits=\"").nth(1).unwrap().split('"').next().unwrap();
    let shown = tools::prepare("git_diff", &json!({"path": "one.txt", "commits": commits}), &e.copy(l.session_id), &Default::default()).unwrap();
    let shown = shown.action.execute(false, &Default::default(), &|_| {});
    assert_eq!(shown.unwrap(), "new: one.txt\n+1");
    assert_eq!(std::fs::read_to_string(e.copy(l.session_id).join("a.txt")).unwrap(), "one\n");

    e.answer(two, "idle", "ok");
    session_ended(e.db(), two, None).unwrap();
    let last = e.start(id);
    let four = e.copy(launched(&last[0]).session_id);
    assert!(four.join("one.txt").exists());
    assert_eq!(std::fs::read_to_string(four.join("a.txt")).unwrap(), "two\n");
    assert_eq!(std::fs::read_to_string(e.dir.join("a.txt")).unwrap(), "one\n", "the project is untouched");
    assert!(!e.dir.join("one.txt").exists());
    assert_eq!(under_way(e.db()).unwrap().len(), 1);
    for s in [l.session_id, launched(&last[0]).session_id] {
        e.answer(s, "idle", "done");
        session_ended(e.db(), s, None).unwrap();
    }
    assert!(under_way(e.db()).unwrap().is_empty());
    assert_eq!(get(e.db(), id).unwrap().tasks[0].answer.as_deref(), Some("Made one.txt"));
}

#[test]
fn the_work_of_the_tasks_is_compared_then_merged() {
    use crate::git::merge::{merge_sessions, preview_sessions, session_work, Agreed};
    let e = env();
    let id = e.approved(&[&[], &[1]], true);
    let one = launched(&e.start(id)[0]).session_id;
    write(&e.copy(one), "one.txt", "1\n");
    assert!(preview_sessions(e.db(), e.project, &[one]).is_ok());
    e.db().conn().unwrap().execute("UPDATE sessions SET status = 'running' WHERE id = ?1", [one]).unwrap();
    assert!(preview_sessions(e.db(), e.project, &[one]).unwrap_err().to_string().contains("still working"));
    e.answer(one, "idle", "ok");
    session_ended(e.db(), one, None).unwrap();
    let two = launched(&e.start(id)[0]).session_id;
    write(&e.copy(two), "one.txt", "1\n2\n");
    e.answer(two, "idle", "ok");
    session_ended(e.db(), two, None).unwrap();

    // To each its own changes, even on the same file.
    let lines = |s| {
        let w = session_work(e.db(), e.project, s).unwrap();
        w.files.iter().map(|f| (f.change.path.clone(), f.added, f.removed)).collect::<Vec<_>>()
    };
    assert_eq!(lines(one), [("one.txt".to_owned(), Some(1), Some(0))]);
    assert_eq!(lines(two), [("one.txt".to_owned(), Some(1), Some(0))]);
    assert!(!session_work(e.db(), e.project, one).unwrap().merged);

    let p = preview_sessions(e.db(), e.project, &[one, two]).unwrap();
    assert_eq!((p.total, p.files[0].added, p.done), (1, Some(2), false));
    assert!(!e.dir.join("one.txt").exists());
    let agreed = Agreed { branch: p.branch, head: p.head, work: p.work };
    merge_sessions(e.db(), e.project, &[one, two], &agreed, "All of it").unwrap();
    assert_eq!(std::fs::read_to_string(e.dir.join("one.txt")).unwrap(), "1\n2\n");
    assert!(preview_sessions(e.db(), e.project, &[one, two]).unwrap().done);
    let merged = || [one, two].map(|s| session_work(e.db(), e.project, s).unwrap().merged);
    assert_eq!(merged(), [true, true]);
    // What an agent does afterwards is still to merge.
    write(&e.copy(two), "one.txt", "1\n2\n3\n");
    assert_eq!(merged(), [true, false]);
    write(&e.copy(two), "one.txt", "1\n2\n");
    // Both copies can go without losing anything, and what each did can still be seen.
    for s in [one, two] {
        assert_eq!(lines(s).len(), 1);
        assert_eq!(sessions::worktree_state(e.db(), s).unwrap().unwrap(), Default::default());
        sessions::delete(e.db(), s, false).unwrap();
    }
    let plain = sessions::create(e.db(), e.project, e.provider, "Local", "m", None).unwrap().id;
    assert!(preview_sessions(e.db(), e.project, &[plain]).unwrap_err().to_string().contains("nothing to merge"));
}

#[test]
fn a_task_waits_for_a_session_at_work_then_starts() {
    let e = env();
    let id = e.approved(&[&[], &[1]], false);
    let first = launched(&e.start(id)[0]).session_id;
    e.answer(first, "idle", "done");
    session_ended(e.db(), first, None).unwrap();
    // Its conversation is being summarized.
    let set = |status: &str| e.db().conn().unwrap().execute("UPDATE sessions SET status = ?1 WHERE id = ?2", (status, first)).unwrap();
    set("running");
    assert!(e.start(id).is_empty());
    assert_eq!(e.states(id), ["done", "waiting"]);
    set("idle");
    assert_eq!(of_session(e.db(), first).unwrap(), Some(id));
    assert_eq!(e.start(id).len(), 1);
    let planner = get(e.db(), id).unwrap().session_id.unwrap();
    assert_eq!(of_session(e.db(), planner).unwrap(), None);
}

#[test]
fn a_task_can_go_on_after_another_started_from_it() {
    use crate::git::merge::{preview_sessions, session_work};
    let e = env();
    let id = e.approved(&[&[], &[1], &[1]], true);
    let one = launched(&e.start(id)[0]).session_id;
    write(&e.copy(one), "a.txt", "ONE\n2\n3\n4\n5\n6\n");
    e.answer(one, "idle", "ok");
    session_ended(e.db(), one, None).unwrap();
    let next = e.start(id);
    let (two, three) = (launched(&next[0]).session_id, launched(&next[1]).session_id);
    write(&e.copy(two), "a.txt", "ONE\n2\n3\n4\n5\nTWO\n");
    write(&e.copy(three), "three.txt", "3\n");
    for s in [two, three] {
        e.answer(s, "idle", "ok");
        session_ended(e.db(), s, None).unwrap();
    }
    // The user asks the first agent to correct what the others started from.
    assert_eq!(std::fs::read_to_string(e.copy(one).join("a.txt")).unwrap(), "ONE\n2\n3\n4\n5\n6\n");
    write(&e.copy(one), "a.txt", "one, better\n2\n3\n4\n5\n6\n");
    let p = preview_sessions(e.db(), e.project, &[one, two, three]).unwrap();
    assert_eq!((p.conflicts.len(), p.total), (0, 2));
    let merged = crate::git::tests::show(&e.dir, &format!("{}:a.txt", p.result.unwrap()));
    assert_eq!(merged, "one, better\n2\n3\n4\n5\nTWO\n");
    // All its work is still shown, not only the last part.
    assert_eq!(session_work(e.db(), e.project, one).unwrap().files[0].added, Some(6));

    // The same line on both sides: only the user can choose.
    write(&e.copy(one), "a.txt", "ONE\n2\n3\n4\n5\nsix\n");
    let refused = preview_sessions(e.db(), e.project, &[one, two]).unwrap_err().to_string();
    assert!(refused.ends_with("cannot be put together: a.txt"), "{refused}");
}

#[test]
fn a_new_copy_comes_with_the_command_that_prepares_it() {
    let e = env();
    let id = e.approved(&[&[]], false);
    projects::set_setup(e.db(), e.project, Some("npm install")).unwrap();
    let started = e.start(id);
    assert_eq!(launched(&started[0]).setup.as_deref(), Some("npm install"));
    let s = launched(&started[0]).session_id;
    assert!(may_send(e.db(), s).unwrap());
    stop(e.db(), id).unwrap();
    assert!(!may_send(e.db(), s).unwrap(), "stopped while its copy was prepared");
    set_status(e.db(), id, "stopped", "approved").unwrap();
    // Going on in the same copy prepares nothing.
    e.answer(s, "error", "");
    session_ended(e.db(), s, None).unwrap();
    assert_eq!(retry(e.db(), id, 1).unwrap().unwrap().setup, None);
}

#[test]
fn a_task_that_fails_blocks_the_next_ones_until_it_is_done() {
    let e = env();
    let id = e.approved(&[&[], &[1]], false);
    let s = launched(&e.start(id)[0]).session_id;
    assert_eq!(sessions::get(e.db(), s).unwrap().permission_level, PermissionLevel::Confirm);
    assert!(delete(e.db(), id).is_err());
    for (status, text, state) in [("error", "", "error"), ("cancelled", "half", "cancelled"), ("idle", " \n", "error")] {
        e.answer(s, status, text);
        session_ended(e.db(), s, None).unwrap();
        assert_eq!(e.states(id), [state, "waiting"]);
        assert!(e.start(id).is_empty());
        assert_eq!(retry(e.db(), id, 1).unwrap(), Some(Launch { session_id: s, text: GO_ON.into(), setup: None }));
        assert_eq!(e.states(id), ["running", "waiting"]);
        assert!(retry(e.db(), id, 1).is_err() && retry(e.db(), id, 2).is_err());
    }
    // The message could not be sent: the former answer is not the one of this attempt.
    session_ended(e.db(), s, Some("no key")).unwrap();
    assert_eq!(get(e.db(), id).unwrap().tasks[0].error.as_deref(), Some("no key"));

    // An answer cut by the limit of tokens is not an end.
    retry(e.db(), id, 1).unwrap();
    e.answer(s, "idle", "I will now");
    e.db().conn().unwrap().execute("UPDATE messages SET metrics = '{\"finishReason\":\"length\"}' WHERE id = (SELECT MAX(id) FROM messages)", []).unwrap();
    session_ended(e.db(), s, None).unwrap();
    assert!(get(e.db(), id).unwrap().tasks[0].error.as_deref().unwrap().contains("limit of tokens"));
    // Nor one of a model that repeated itself.
    retry(e.db(), id, 1).unwrap();
    e.answer(s, "idle", "Wait.");
    e.db().conn().unwrap().execute("UPDATE messages SET metrics = '{\"finishReason\":\"repeated\"}' WHERE id = (SELECT MAX(id) FROM messages)", []).unwrap();
    session_ended(e.db(), s, None).unwrap();
    assert!(get(e.db(), id).unwrap().tasks[0].error.as_deref().unwrap().contains("repeated itself"));

    // The user asks something in its session: only they can say that the task is done.
    e.db().conn().unwrap().execute("UPDATE sessions SET status = 'running' WHERE id = ?1", [s]).unwrap();
    assert!(retry(e.db(), id, 1).is_err() && mark_done(e.db(), id, 1).is_err());
    e.answer(s, "idle", "done at last");
    session_ended(e.db(), s, None).unwrap();
    assert_eq!(e.states(id), ["error", "waiting"]);
    assert!(e.start(id).is_empty());
    assert!(mark_done(e.db(), id, 2).is_err());
    mark_done(e.db(), id, 1).unwrap();
    assert!(mark_done(e.db(), id, 1).is_err());
    // Nor does a task start while the user goes on with the work it needs.
    e.db().conn().unwrap().execute("UPDATE sessions SET status = 'running' WHERE id = ?1", [s]).unwrap();
    assert!(e.start(id).is_empty());
    e.answer(s, "cancelled", "more");
    assert_eq!(session_ended(e.db(), s, None).unwrap(), Some(id));
    assert_eq!(e.states(id)[0], "done");

    // Its session is deleted: the next task cannot start, and says why.
    sessions::delete(e.db(), s, true).unwrap();
    assert!(e.start(id)[0].launch.is_none());
    let t = &get(e.db(), id).unwrap().tasks[1];
    assert!(t.status == "error" && t.error.as_deref().unwrap().contains("session of task 1 was deleted"), "{t:?}");
    assert_eq!(retry(e.db(), id, 2).unwrap(), None);
    assert_eq!(e.states(id)[1], "waiting");
    // The first one can be done again.
    assert_eq!(retry(e.db(), id, 1).unwrap(), None);
    let again = e.start(id);
    assert_eq!((again.len(), again[0].number), (1, 1));

    // Its message could not be sent: its session is empty, "go on" would mean nothing.
    let s = launched(&again[0]).session_id;
    session_ended(e.db(), s, Some("no key")).unwrap();
    assert_eq!(retry(e.db(), id, 1).unwrap(), None);
    assert!(sessions::get(e.db(), s).is_err());
    let s = launched(&e.start(id)[0]).session_id;
    // Deleted before its message is sent.
    sessions::delete(e.db(), s, true).unwrap();
    assert_eq!(e.states(id), ["interrupted", "waiting"]);
    delete(e.db(), id).unwrap();
}

#[test]
fn private_answers_stay_on_their_server() {
    let e = env();
    let id = e.approved(&[&[], &[1], &[2], &[]], false);
    let s = launched(&e.start(id)[0]).session_id;
    e.answer(s, "idle", "The key is 1234");
    e.db()
        .conn()
        .unwrap()
        .execute(
            "INSERT INTO tool_calls (session_id, message_id, call_id, tool, args, risk, decision, decided_by, status, target, scope, destination)
             VALUES (?1, (SELECT MAX(id) FROM messages), 'c', 'read_file', '{}', 'read', 'allow', 'user', 'done', '.env', 'once', 'http://127.0.0.1:1')",
            [s],
        )
        .unwrap();
    let p = get(e.db(), id).unwrap();
    // Also through the task that read its answer.
    let private = |n, to| is_private(e.db(), &p, n, to).unwrap();
    assert!(!private(1, "http://127.0.0.1:1") && private(1, "https://a.com") && private(2, "https://a.com"));
    assert!(!private(4, "https://a.com"));
    let text = describe_work(&Task { answer: Some("The key is 1234".into()), ..p.tasks[0].clone() }, &[], "a..b", true);
    assert!(text.contains("Not available") && !text.contains("1234"));
    // Marked as done though its model repeated itself, in a block of code: one copy, and the block is closed.
    let answer = "Done.\n```\n".to_owned() + &"<p>Bread</p>\n".repeat(3000);
    let text = describe_work(&Task { answer: Some(answer), ..p.tasks[0].clone() }, &[], "a..b", false);
    assert!(text.contains("Its last answer:\nDone.\n```\n<p>Bread</p>\n```\n</task>"), "{text}");
}

#[test]
fn conflicts_are_told() {
    let e = env();
    let id = e.approved(&[&[], &[], &[1, 2]], false);
    for (i, s) in e.start(id).iter().enumerate() {
        let s = launched(s).session_id;
        write(&e.copy(s), "a.txt", &format!("{i}\n"));
        e.answer(s, "idle", "ok");
        session_ended(e.db(), s, None).unwrap();
    }
    let before = sessions::list(e.db(), e.project).unwrap().len();
    assert!(e.start(id)[0].launch.is_none());
    let t = get(e.db(), id).unwrap().tasks.remove(2);
    assert!(t.error.unwrap().ends_with("a.txt") && t.session_id.is_none());
    assert_eq!(sessions::list(e.db(), e.project).unwrap().len(), before);
}

#[test]
fn stop_restart_and_resume() {
    let e = env();
    let id = e.approved(&[&[], &[], &[1]], false);
    let first = e.start(id);
    let (one, two) = (launched(&first[0]).session_id, launched(&first[1]).session_id);
    assert_eq!(stop(e.db(), id).unwrap(), [one, two]);
    e.answer(one, "idle", "finished just before");
    session_ended(e.db(), one, None).unwrap();
    assert!(e.start(id).is_empty(), "stopped");
    e.answer(two, "cancelled", "");
    session_ended(e.db(), two, None).unwrap();
    assert!(stop(e.db(), id).is_err());
    let again = resume(&e.st, id).unwrap();
    assert_eq!(again.iter().map(|l| l.session_id).collect::<Vec<_>>(), [two]);
    assert_eq!(e.start(id).len(), 1);

    // Kryn is closed.
    e.db().conn().unwrap().execute("UPDATE sessions SET status = 'running' WHERE id = ?1", [two]).unwrap();
    sessions::recover_interrupted(e.db()).unwrap();
    recover_interrupted(e.db()).unwrap();
    assert_eq!(e.states(id), ["done", "interrupted", "interrupted"]);
    assert_eq!(get(e.db(), id).unwrap().status, "stopped");
    assert!(e.start(id).is_empty());

    // Nothing starts with a provider turned off.
    let p = providers::get(&e.st.config, e.provider).unwrap();
    let off = ProviderInput { id: Some(p.id), kind: p.kind, name: p.name, base_url: p.base_url, enabled: false, max_parallel: None };
    providers::upsert(&e.st.config, &off).unwrap();
    assert!(resume(&e.st, id).unwrap_err().to_string().contains("turned off"));
    assert!(running_sessions(e.db(), id).unwrap().is_empty());
    assert_eq!(get(e.db(), id).unwrap().status, "stopped");
    // The sessions go on with another one, even if their agent is deleted.
    let other = ProviderInput { id: None, name: "Other".into(), enabled: true, ..off };
    let other = providers::upsert(&e.st.config, &other).unwrap();
    for t in get(e.db(), id).unwrap().tasks {
        e.answer(t.session_id.unwrap(), "interrupted", "half");
        sessions::set_model(e.db(), t.session_id.unwrap(), other.id, &other.name, "n").unwrap();
    }
    let custom = agents::list(&e.st.config).unwrap().remove(0).spec;
    let custom = agents::save(&e.st.config, None, &agents::AgentSpec { name: "Mine".into(), ..custom }).unwrap().id;
    e.db().conn().unwrap().execute("UPDATE tasks SET agent_id = ?1", [custom]).unwrap();
    agents::delete(&e.st.config, custom).unwrap();
    assert_eq!(resume(&e.st, id).unwrap().len(), 2);
    assert_eq!(get(e.db(), id).unwrap().tasks[1].model, "n");
}

#[test]
fn a_repository_is_needed() {
    let e = env();
    let (_tmp, empty) = repo();
    let project = projects::add(e.db(), &empty).unwrap().id;
    let err = create(&e.st, project, e.agent(Role::Planner), e.provider, "m", "x").unwrap_err();
    assert!(err.to_string().contains("no commit yet"));
    assert!(sessions::list(e.db(), project).unwrap().is_empty());
}

/// The question of an agent asked by the one of a task is the one of the task.
#[test]
fn a_task_waits_with_the_agent_it_asked() {
    let e = env();
    let plan = e.approved(&[&[]], true);
    let session = e.start(plan)[0].launch.as_ref().unwrap().session_id;
    e.answer(session, "running", "");
    let call = |session: i64, status: &str| -> i64 {
        e.db()
            .conn()
            .unwrap()
            .query_row(
                "INSERT INTO tool_calls (session_id, message_id, call_id, tool, args, status)
                 VALUES (?1, (SELECT max(id) FROM messages), 'c', 'x', '{}', ?2) RETURNING id",
                (session, status),
                |r| r.get(0),
            )
            .unwrap()
    };
    let asking = call(session, "running");
    let awaiting = || get(e.db(), plan).unwrap().tasks[0].awaiting;
    assert!(!awaiting());
    let parent = sessions::get(e.db(), session).unwrap();
    let agent = agents::get(&e.st.config, e.agent(Role::Reviewer)).unwrap();
    let child = sessions::create_asked(e.db(), &parent, asking, e.provider, "Local", "m", &agent).unwrap().id;
    e.answer(child, "running", "");
    call(child, "awaiting");
    assert!(awaiting());
}
