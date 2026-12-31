use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::call::StartThread;
use shed_ui_core::{
    Access, Event, ListKind, ListOrder, ListPart, Reach, Reply, Status, Store, Thread, ThreadCall, WorkedIn,
};

use crate::computers::link;
use crate::late::handed;
use crate::leaving::{both, done, sh};
use crate::own::Agent;
use crate::rig::{Rig, kept, rig, serve, until};
use crate::spreading::asked;

fn of(rig: &Rig, id: &str) -> Thread {
    rig.hub.snapshot().threads.into_iter().find(|t| t.id == id).unwrap()
}

fn places(rig: &Rig, id: &str) -> Vec<String> {
    let projects = rig.hub.snapshot().projects;
    of(rig, id)
        .repositories(&projects)
        .into_iter()
        .map(|r| r.name)
        .collect()
}

fn parts(rig: &Rig) -> Vec<ListPart> {
    let mut store = Store::default();
    store.snapshot = rig.hub.snapshot();
    store.parts(&Reach::Here, "", None, ListOrder::State)
}

fn regroup(rig: &Rig, id: &str, group: Option<&str>) {
    let group = group.map(str::to_owned);
    rig.hub.edit(id, |r| r.thread.group = group).unwrap();
}

fn begin(rig: &Rig, id: &str) {
    handed(rig, id, "Fix the login page");
    rig.emit(
        id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
}

fn edits(rig: &Rig, id: &str, call: &str, (path, status): (&Path, &str)) {
    let step = json!({"event": "tool_call", "id": call, "title": "Edit", "kind": "edit", "status": status,
        "locations": [path], "raw_input": {"file_path": path, "old_string": "1", "new_string": "2"}});
    rig.emit(id, step);
    until("the step", || {
        let seen =
            |b: &shed_ui_core::Body| matches!(b, shed_ui_core::Body::Tool(t) if t.call == call && t.status == status);
        rig.detail(id).items.iter().any(|i| seen(&i.body)).then_some(())
    });
}

fn ends(rig: &Rig, id: &str) {
    rig.emit(id, json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"}));
    until("the end", || (of(rig, id).status == Status::Idle).then_some(()));
}

fn reordered(events: &mut tokio::sync::broadcast::Receiver<(u64, Event)>, shown: &[WorkedIn]) -> usize {
    let mut count = 0;
    while let Ok((_, event)) = events.try_recv() {
        count += usize::from(matches!(event, Event::Thread { thread } if thread.repos != shown));
    }
    count
}

#[test]
fn a_thread_shows_the_repositories_it_changes_the_latest_first() {
    let rig = rig();
    let project = rig.project(true);
    let web = rig.dir.path().join("web");
    std::fs::create_dir(&web).unwrap();
    sh(&web, "git init -q");
    let thread = rig.start(&project, true);
    let id = thread.id;
    begin(&rig, &id);
    assert_eq!(places(&rig, &id), ["repo"]);
    let (own, other) = (Path::new(&thread.cwd).join("a.txt"), web.join("src/new/b.txt"));
    edits(&rig, &id, "a", (&other, "in_progress"));
    edits(&rig, &id, "b", (&other, "failed"));
    assert_eq!(of(&rig, &id).repos, []);
    edits(&rig, &id, "a", (&other, "completed"));
    assert_eq!(places(&rig, &id), ["web"]);
    edits(&rig, &id, "c", (Path::new("a.txt"), "completed"));
    assert_eq!(of(&rig, &id).repos[0].path, project.path);
    assert_eq!(places(&rig, &id), ["repo", "web"]);
    let shown = of(&rig, &id).repos;
    let mut events = rig.hub.listen();
    for n in 0..4 {
        edits(&rig, &id, &format!("d{n}"), (&own, "completed"));
        edits(&rig, &id, &format!("e{n}"), (&other, "completed"));
    }
    assert_eq!(
        (reordered(&mut events, &shown), places(&rig, &id)),
        (0, vec!["repo".into(), "web".into()])
    );
    ends(&rig, &id);
    assert_eq!(places(&rig, &id), ["web", "repo"]);
    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    assert_eq!(hub.snapshot().threads[0].repos, of(&rig, &id).repos);
    let Reply::Thread { thread: fork } = rig.call(ThreadCall::Fork {
        thread: id.clone(),
        item: None,
    }) else {
        panic!()
    };
    assert_eq!(places(&rig, &fork.id), ["repo"]);
    rig.call(ThreadCall::Relocate {
        thread: id.clone(),
        project: None,
    });
    assert_eq!(of(&rig, &id).repos, []);
}

#[test]
fn a_pull_request_names_its_repository_and_a_move_takes_the_names_along() {
    let (here, there) = (rig(), rig());
    let (project, _) = both(&here, &there);
    let far = link(&here, &there, "full");
    let id = here.start(&project, true).id;
    here.finish(&id, "Fix the login page", "Done");
    assert_eq!(of(&here, &id).repos, []);
    let link = "https://github.com/o/r/pull/7";
    let git = format!(
        "cd '{}' && git remote set-url origin https://github.com/o/r.git",
        project.path
    );
    let was = sh(Path::new(&project.path), "git remote get-url origin");
    sh(Path::new(&project.path), &git);
    here.gh(&format!("echo '[{{\"url\": \"{link}\", \"state\": \"OPEN\"}}]'"));
    here.hub.look_at_pulls();
    assert_eq!(of(&here, &id).pull_request.as_deref(), Some(link));
    assert_eq!(of(&here, &id).repos[0].name, "repo");
    sh(
        Path::new(&project.path),
        &format!("git remote set-url origin '{}'", was.trim()),
    );
    let place = here.act("move.to", &[("thread", &id), ("computer", &far)]).unwrap();
    let new = place.place.unwrap().rsplit('/').next().unwrap().to_owned();
    let arrived = done(&there, &new);
    assert_eq!((arrived.repos.len(), arrived.repos[0].path.as_str()), (1, ""));
    assert_eq!(places(&there, &new), ["repo"]);
}

#[test]
fn an_agent_groups_threads_of_several_projects_and_renames_the_group() {
    let rig = rig();
    let project = rig.project(false);
    let ids: Vec<String> = (0..3).map(|_| rig.start(&project, false).id).collect();
    let [own, second, third] = &ids[..] else { panic!() };
    rig.hub.edit(third, |r| r.thread.project = None).unwrap();
    begin(&rig, own);
    let agent = Agent::of(&rig, own);
    let change = |given: Value| agent.call("thread_change", &given);
    let names = || {
        ids.iter()
            .map(|id| of(&rig, id).group.unwrap_or_default())
            .collect::<Vec<_>>()
    };
    assert!(change(json!({"threads": [second, third, second], "group": " Launch "})).0);
    assert_eq!(names(), ["", "Launch", "Launch"]);
    assert!(change(json!({"group": "Launch"})).0);
    begin(&rig, second);
    let question = json!({"event": "approval_request", "id": "7", "tool": "ls", "options": []});
    rig.emit(second, question);
    until("the question", || {
        (of(&rig, second).status == Status::Approval).then_some(())
    });
    let all = parts(&rig);
    let kinds: Vec<ListKind> = all.iter().map(|p| p.kind).collect();
    assert_eq!(kinds, [ListKind::NeedsYou, ListKind::Group]);
    assert_eq!(all[0].threads[0].group.as_deref(), Some("Launch"));
    assert_eq!((all[1].count, all[1].threads.len()), (3, 2));
    assert!(agent.call("threads", &json!({})).1.contains("in group Launch"));

    assert!(change(json!({"rename_group": "Launch", "group": "Release"})).0);
    assert_eq!(names(), ["Release", "Release", "Release"]);
    assert!(change(json!({"threads": [own, third], "group": ""})).0);
    assert_eq!(names(), ["", "Release", ""]);
    for (bad, why) in [
        (json!({"rename_group": "Launch", "group": "x"}), "no such group"),
        (json!({"rename_group": "Release"}), "Give the new name"),
        (
            json!({"rename_group": "Release", "group": "x", "thread": own}),
            "no thread",
        ),
        (json!({"threads": [own, third], "title": "Same"}), "Only one thread"),
        (json!({"threads": [own, "nowhere"], "group": "x"}), "gone"),
    ] {
        let (fine, said) = change(bad);
        assert!(!fine && said.contains(why), "{said}");
    }
    assert_eq!(names(), ["", "Release", ""]);
}

#[test]
fn a_thread_of_a_careful_link_groups_only_threads_of_that_link() {
    let (here, there) = (rig(), rig());
    let own = there.start(&there.project(false), false).id;
    let far = link(&here, &there, "ask");
    there.hub.edit(&own, |r| r.thread.group = Some("Mine".into())).unwrap();
    let begun = [
        ("computer", far.as_str()),
        ("text", "Look"),
        ("project", ""),
        ("worktree", ""),
    ];
    let place = here.act("far.start", &begun).unwrap().place.unwrap();
    let guest = place.rsplit('/').next().unwrap();
    let agent = Agent::of(&there, guest);
    for given in [
        json!({"thread": own, "group": "x"}),
        json!({"threads": [guest, own], "group": "x"}),
        json!({"rename_group": "Mine", "group": "x"}),
    ] {
        let (fine, said) = agent.call("thread_change", &given);
        assert!(!fine && said.contains("only changes threads of"), "{said}");
    }
    assert_eq!(of(&there, &own).group.as_deref(), Some("Mine"));
    assert_eq!(of(&there, guest).group, None);
    assert!(agent.call("thread_change", &json!({"group": "Theirs"})).0);
}

#[test]
fn a_group_goes_along_to_another_computer() {
    let (here, there) = (rig(), rig());
    let (project, _) = both(&here, &there);
    let far = link(&here, &there, "ask");
    let old = there.start(&there.project(false), false).id;
    regroup(&there, &old, Some("Launch"));
    let start = StartThread {
        group: Some("Launch".into()),
        ..asked(&project, &far)
    };
    let Reply::Outcome { outcome } = here.call(ThreadCall::Start(start)) else {
        panic!("it started here")
    };
    let last = |place: &str| place.rsplit('/').next().unwrap().to_owned();
    let new = last(&outcome.place.unwrap());
    assert_eq!(of(&there, &new).group.as_deref(), Some("Launch"));

    let id = here.start(&project, true).id;
    here.finish(&id, "Fix the login page", "Done");
    regroup(&here, &id, Some("Launch"));
    let place = here.act("move.to", &[("thread", &id), ("computer", &far)]).unwrap();
    let moved = done(&there, &last(&place.place.unwrap()));
    assert_eq!(moved.group.as_deref(), Some("Launch"));
    let all = parts(&there);
    let of = all.iter().find(|p| p.kind == ListKind::Group).unwrap();
    assert_eq!((of.name.as_str(), of.count), ("Launch", 3));
}

#[test]
fn what_a_helper_changes_counts_for_the_thread_at_the_top() {
    let rig = rig();
    let project = rig.project(false);
    let web = rig.dir.path().join("web");
    std::fs::create_dir(&web).unwrap();
    sh(&web, "git init -q");
    let id = rig.start(&project, false).id;
    begin(&rig, &id);
    let given = json!({"prompt": "Look around", "wait": false});
    let said = Agent::of(&rig, &id).call("delegate", &given).1;
    let helper = said.rsplit(' ').next().unwrap().to_owned();
    rig.call(ThreadCall::Open { thread: helper.clone() });
    handed(&rig, &helper, "Look around");
    rig.emit(&helper, json!({"event": "turn", "prompt": "Look around", "agent": []}));
    let mut events = rig.hub.listen();
    for n in 0..3 {
        edits(&rig, &helper, &format!("a{n}"), (&web.join("b.txt"), "completed"));
        edits(&rig, &helper, &format!("b{n}"), (Path::new("a.txt"), "completed"));
    }
    assert_eq!(places(&rig, &id), ["repo", "web"]);
    let mut told = 0;
    while let Ok((_, event)) = events.try_recv() {
        told += usize::from(matches!(event, Event::Thread { thread } if thread.id == id));
    }
    assert_eq!(told, 2, "once for each repository");
    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    let all = hub.snapshot().threads;
    assert_eq!(all.iter().find(|t| t.id == id).unwrap().repos.len(), 2);
}

type Heard = tokio::sync::broadcast::Receiver<(u64, Event)>;

fn meanwhile(rig: &Rig, agent: impl FnOnce() + Send, mut between: impl FnMut(&mut Heard)) {
    let (over, mut events) = (AtomicBool::new(false), rig.hub.listen());
    std::thread::scope(|scope| {
        scope.spawn(|| {
            agent();
            over.store(true, Ordering::Relaxed);
        });
        while !over.load(Ordering::Relaxed) {
            between(&mut events);
        }
        between(&mut events);
    });
}

#[test]
fn a_careful_agent_never_renames_a_group_that_got_another_thread_meanwhile() {
    let (here, there) = (rig(), rig());
    let own = there.start(&there.project(false), false).id;
    let far = link(&here, &there, "ask");
    let begun = [
        ("computer", far.as_str()),
        ("text", "Look"),
        ("project", ""),
        ("worktree", ""),
    ];
    let place = here.act("far.start", &begun).unwrap().place.unwrap();
    let guest = place.rsplit('/').next().unwrap();
    let agent = Agent::of(&there, guest);
    let renames = || {
        for _ in 0..150 {
            agent.call("thread_change", &json!({"group": "Mine"}));
            agent.call("thread_change", &json!({"rename_group": "Mine", "group": "Taken"}));
        }
    };
    let mut taken = 0;
    meanwhile(&there, renames, |events| {
        regroup(&there, &own, Some("Mine"));
        regroup(&there, &own, None);
        while let Ok((_, event)) = events.try_recv() {
            if let Event::Thread { thread } = event
                && thread.group.as_deref() == Some("Taken")
            {
                assert_ne!(thread.id, own, "it renamed a group with a thread of somebody else");
                taken += 1;
            }
        }
    });
    assert!(taken > 0);
}

#[test]
fn a_message_from_an_agent_waits_for_no_thread_that_may_do_more_by_then() {
    let rig = rig();
    let project = rig.project(false);
    let ids = [0, 1].map(|_| rig.start(&project, false).id);
    let agent = Agent::of(&rig, &ids[0]);
    let sends = || {
        for _ in 0..60 {
            agent.call("thread_send", &json!({"thread": ids[1], "text": "More"}));
        }
    };
    let (mut free, mut waiting) = (false, 0);
    meanwhile(&rig, sends, |events| {
        for access in [Access::Full, Access::Ask] {
            rig.hub.edit(&ids[1], |r| r.thread.access = access).unwrap();
        }
        while let Ok((_, event)) = events.try_recv() {
            match event {
                Event::Thread { thread } if thread.id == ids[1] => free = thread.access == Access::Full,
                Event::Queue { thread, queued, .. } if thread == ids[1] => {
                    assert!(!free, "it took a message while it may do more");
                    waiting = queued.len();
                }
                _ => {}
            }
        }
    });
    assert!(waiting > 0);
}

#[test]
fn no_more_agents_work_for_one_than_it_may_have_however_fast_it_asks() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    begin(&rig, &id);
    let agent = Agent::of(&rig, &id);
    let given = json!({"prompt": "Look", "wait": false});
    let began = std::thread::scope(|scope| {
        let all: Vec<_> = (0..12)
            .map(|_| scope.spawn(|| agent.call("delegate", &given)))
            .collect();
        all.into_iter()
            .map(|a| a.join().unwrap())
            .filter(|(fine, _)| *fine)
            .count()
    });
    assert_eq!((began, rig.hub.tasks(&id).len()), (8, 8));
    let first = rig.hub.tasks(&id)[0].id.clone();
    handed(&rig, &first, "Look");
    rig.emit(&first, json!({"event": "turn", "prompt": "Look", "agent": []}));
    ends(&rig, &first);
    assert!(agent.call("delegate", &given).0);
    let (fine, said) = agent.call("thread_send", &json!({"thread": first, "text": "Look again"}));
    assert!(!fine && said.contains("8 agents already work"), "{said}");
    assert_eq!(of(&rig, &first).status, Status::Idle);
    ends_one(&rig, &id, &first);
    assert!(
        agent
            .call("thread_send", &json!({"thread": first, "text": "Look again"}))
            .0
    );
}

fn ends_one(rig: &Rig, id: &str, but: &str) {
    let next = rig.hub.tasks(id).into_iter().find(|t| t.id != but).unwrap().id;
    handed(rig, &next, "Look");
    rig.emit(&next, json!({"event": "turn", "prompt": "Look", "agent": []}));
    ends(rig, &next);
}

fn helped(rig: &Rig, given: &serde_json::Value) -> (String, String) {
    let id = rig.start(&rig.project(true), false).id;
    begin(rig, &id);
    let said = Agent::of(rig, &id).call("delegate", given).1;
    let helper = said.rsplit(' ').next().unwrap().to_owned();
    rig.call(ThreadCall::Open { thread: helper.clone() });
    handed(rig, &helper, "Look around");
    rig.emit(&helper, json!({"event": "turn", "prompt": "Look around", "agent": []}));
    (id, helper)
}

#[test]
fn a_helper_that_may_do_more_than_who_stops_its_thread_goes_on() {
    let rig = rig();
    let (id, helper) = helped(&rig, &json!({"prompt": "Look around", "wait": false}));
    rig.hub.edit(&helper, |r| r.thread.access = Access::Full).unwrap();
    let other = rig.start(&rig.hub.snapshot().projects[0], false).id;
    let agent = Agent::of(&rig, &other);
    let (fine, said) = agent.call("thread_stop", &json!({"thread": id}));
    assert!(fine && said.contains("one of its helpers goes on"), "{said}");
    let cancelled = |id: &str| {
        let sent = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Send);
        let name = format!("ui-{id}");
        sent.filter(|(_, p)| p["name"] == name.as_str() && p["text"].as_str().is_some_and(|t| t.contains("cancel")))
            .count()
    };
    assert_eq!([&id, &helper].map(|id| cancelled(id)), [1, 0]);
    assert_eq!(of(&rig, &helper).status, Status::Working);
    rig.hub.edit(&helper, |r| r.thread.access = Access::Ask).unwrap();
    assert_eq!(agent.call("thread_stop", &json!({"thread": id})).1, "Stopped");
    assert_eq!(cancelled(&helper), 1);
    assert_ne!(other, id);
}

#[test]
fn a_helper_that_ends_last_leaves_the_latest_order_and_its_pull_request_counts() {
    let rig = rig();
    let given = json!({"prompt": "Look around", "wait": false, "worktree": true});
    let (id, helper) = helped(&rig, &given);
    let web = rig.dir.path().join("web");
    std::fs::create_dir(&web).unwrap();
    sh(&web, "git init -q");
    edits(&rig, &helper, "a", (&web.join("b.txt"), "completed"));
    edits(&rig, &helper, "b", (Path::new("a.txt"), "completed"));
    assert_eq!(places(&rig, &id), ["repo", "web"]);
    ends(&rig, &id);
    edits(&rig, &helper, "c", (&web.join("b.txt"), "completed"));
    ends(&rig, &helper);
    assert_eq!(places(&rig, &id), ["web", "repo"]);

    let repo = rig.hub.snapshot().projects[0].path.clone();
    rig.hub.edit(&id, |r| r.ground.clear()).unwrap();
    assert_eq!(of(&rig, &id).repos, []);
    sh(
        Path::new(&repo),
        "git remote remove origin; git remote add origin https://github.com/o/r.git",
    );
    rig.gh("echo '[{\"url\": \"https://github.com/o/r/pull/7\", \"state\": \"OPEN\"}]'");
    rig.hub.look_at_pulls();
    assert!(of(&rig, &helper).pull_request.is_some());
    assert_eq!(of(&rig, &id).repos[0].path, repo);
}

#[test]
fn a_group_kept_with_loose_blanks_is_read_with_its_tidy_name() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    begin(&rig, &id);
    regroup(&rig, &id, Some(" Big   launch "));
    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    assert_eq!(hub.snapshot().threads[0].group.as_deref(), Some("Big launch"));
    let agent = Agent::of(&rig, &id);
    assert!(agent.call("thread_change", &json!({"group": "Big  launch"})).0);
    assert_eq!(of(&rig, &id).group.as_deref(), Some("Big launch"));
    let rename = json!({"rename_group": " Big  launch", "group": "Small   one"});
    assert!(agent.call("thread_change", &rename).0);
    assert_eq!(of(&rig, &id).group.as_deref(), Some("Small one"));
}

#[test]
fn an_agent_changes_threads_of_its_link_on_another_computer_and_no_others() {
    let (here, there) = (rig(), rig());
    let (project, copy) = both(&here, &there);
    let own = there.start(&copy, false).id;
    let far = link(&here, &there, "ask");
    let id = here.start(&project, false).id;
    begin(&here, &id);
    let agent = Agent::of(&here, &id);
    let work = json!({"computer": far, "prompt": "Look", "wait": false, "worktree": false});
    let (fine, said) = agent.call("delegate", &work);
    assert!(fine, "{said}");
    let guest = there
        .hub
        .snapshot()
        .threads
        .into_iter()
        .find(|t| t.id != own)
        .unwrap()
        .id;
    let change = |given: serde_json::Value| agent.call("thread_change", &given);
    let given = json!({"computer": far, "thread": guest, "title": "Lamps", "group": "Launch", "settled": true});
    let (fine, said) = change(given);
    assert!(fine, "{said}");
    let thread = of(&there, &guest);
    assert_eq!(
        (thread.title.as_str(), thread.group.as_deref(), thread.settled),
        ("Lamps", Some("Launch"), true)
    );
    for given in [
        json!({"computer": far, "thread": own, "title": "Mine"}),
        json!({"computer": far, "threads": [guest, own], "settled": false}),
    ] {
        let (fine, said) = change(given);
        assert!(!fine && said.contains("only changes threads"), "{said}");
    }
    assert!(!change(json!({"computer": far, "title": "Nobody"})).0);
    assert!(of(&there, &guest).settled);
}
