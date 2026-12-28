use crate::late::{fate, kills, steer_id, steers};
use crate::over::B;
use crate::queue::{cancelled, has_no_agent, working};
use crate::rig::{Rig, allow, fake, kept, rig, rows, serve, texts, until};
use serde_json::{Value, json};
use shed_client::fake::Server;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::call::StartThread;
use shed_ui_core::{Body, Status, Thread, ThreadCall};
use shed_ui_service::Hub;
use std::path::Path;
use std::sync::Arc;

pub fn save(rig: &Rig, more: &[(&str, &str)]) -> String {
    let form = [
        ("name", "Look"),
        ("prompt", "Look for news"),
        ("when", "every"),
        ("minutes", "10"),
    ];
    let place = rig.act("schedule.save", &[&form[..], more].concat()).unwrap().place;
    place.unwrap().strip_prefix("schedule/").unwrap().to_owned()
}

pub fn joining(rig: &Rig, id: &str) -> String {
    save(rig, &[("to", "one"), ("thread", id), ("joins", "true")])
}

fn given(rig: &Rig) -> usize {
    let seen = rig.shed.seen();
    let to_agent = |p: &Value| p["name"].as_str().is_some_and(|n| n.starts_with("ui-"));
    seen.iter().filter(|(m, p)| *m == Method::Send && to_agent(p)).count()
}

fn run(rig: &Rig, task: &str) -> String {
    let before = given(rig);
    let thread = rig.act("schedule.run", &[("id", task)]).unwrap().thread.unwrap();
    rig.call(ThreadCall::Open { thread: thread.clone() });
    until("its prompt", || (given(rig) > before).then_some(()));
    thread
}

fn now(rig: &Rig, id: &str) -> Thread {
    let all = rig.hub.snapshot().threads;
    all.into_iter().find(|t| t.id == id).unwrap()
}

fn silence(rig: &Rig, id: &str) {
    rig.emit(id, json!({"event": "turn", "prompt": "Look for news", "agent": []}));
    rig.emit(id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    until("the end", || (!now(rig, id).status.busy()).then_some(()));
}

#[test]
fn a_task_goes_on_in_one_thread_until_that_is_deleted() {
    let rig = rig();
    let task = save(&rig, &[("to", "one")]);
    let first = run(&rig, &task);
    rig.finish(&first, "Look for news", "Rain");
    assert_eq!(run(&rig, &task), first);
    rig.finish(&first, "Look for news", "Sun");
    let said = ["Look for news", "Rain", "Look for news", "Sun"];
    assert_eq!(texts(&rig.detail(&first)), said);
    let page = rig.page(&format!("schedule/{task}"));
    assert_eq!(rows(&page)[1].thread.as_ref(), Some(&first));
    let archive = |archived| ThreadCall::Archive {
        thread: first.clone(),
        archived,
    };
    rig.call(archive(true));
    assert!(rig.act("schedule.run", &[("id", &task)]).is_err());
    rig.call(archive(false));
    rig.call(ThreadCall::Delete {
        thread: first.clone(),
        remove_worktree: false,
    });
    assert_eq!(rows(&rig.page("schedules"))[0].tags[0].text, "Off");
    assert_ne!(run(&rig, &task), first);
}

#[test]
fn a_task_can_start_a_new_session_in_a_thread_you_pick() {
    let rig = rig();
    let project = rig.project(false);
    let thread = rig.start(&project, false).id;
    rig.finish(&thread, "Fix the login page", "Done");
    let task = save(&rig, &[("to", "fresh"), ("thread", &thread)]);
    assert_eq!(run(&rig, &task), thread);
    let told = texts(&rig.detail(&thread));
    assert_eq!(told[2..], ["New session", "Look for news"]);
    let last = until("the prompt", || {
        rig.prompts().into_iter().find(|p| p.contains("Look for news"))
    });
    assert!(!last.contains("login"), "{last}");
    assert!(
        rig.act(
            "schedule.save",
            &[("name", "x"), ("prompt", "x"), ("to", "one"), ("thread", "gone")]
        )
        .is_err()
    );
}

#[test]
fn a_run_with_nothing_to_say_settles_its_thread() {
    let rig = rig();
    let task = save(&rig, &[("to", "one")]);
    let id = run(&rig, &task);
    silence(&rig, &id);
    let thread = now(&rig, &id);
    assert!(thread.settled && !thread.unread && thread.news(Status::Working).is_none());
    run(&rig, &task);
    rig.finish(&id, "Look for news", "Rain");
    assert!(!now(&rig, &id).settled);
    rig.call(ThreadCall::Pin {
        thread: id.clone(),
        pinned: true,
    });
    run(&rig, &task);
    silence(&rig, &id);
    assert!(!now(&rig, &id).settled);
}

#[test]
fn a_silent_answer_to_a_person_does_not_settle() {
    let rig = rig();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    silence(&rig, &id);
    let thread = now(&rig, &id);
    assert!(!thread.settled && thread.news(Status::Working).is_some());
}

pub const FAR: u64 = 7_952_342_400;

pub fn once(rig: &Rig, more: &[(&str, &str)]) -> String {
    save(
        rig,
        &[&[("when", "once"), ("at", "2220-01-01 09:00")][..], more].concat(),
    )
}

fn stopped_after(rig: &Rig, act: impl FnOnce()) -> [std::path::PathBuf; 2] {
    let log = "CREATE TABLE said (json TEXT); CREATE TRIGGER told AFTER INSERT ON kv WHEN NEW.key = 'schedules' \
        BEGIN INSERT INTO said VALUES (NEW.json); END";
    let disk = |data: &Path| rusqlite::Connection::open(data.join("shed-ui.sqlite")).unwrap();
    let was = disk(&rig.dir.path().join("data"));
    was.busy_timeout(crate::rig::WAIT).unwrap();
    was.execute_batch(log).unwrap();
    let before = kept(rig);
    let early = before.with_file_name("early");
    std::fs::rename(&before, &early).unwrap();
    act();
    let first: String = was
        .query_row("SELECT json FROM said LIMIT 1", [], |r| r.get(0))
        .unwrap();
    let late = kept(rig);
    for data in [&early, &late] {
        let set = "UPDATE kv SET json = ?1 WHERE key = 'schedules'";
        assert_eq!(disk(data).execute(set, [&first]).unwrap(), 1);
    }
    [early, late]
}

fn sent(shed: &Server, text: &str) -> usize {
    let sent = shed.seen().into_iter().filter(|(m, _)| *m == Method::Send);
    sent.filter(|(_, p)| p["text"].as_str().unwrap().contains(text)).count()
}

fn asked(shed: &Server) -> usize {
    sent(shed, "Look for news")
}

fn taken(hub: &Hub, id: &str) -> usize {
    let mut world = hub.world();
    let ours = |text: &String| text == "Look for news";
    let said = world.fold(id).unwrap().items.iter();
    let said = said
        .filter(|i| matches!(&i.body, Body::User { text, .. } if ours(text)))
        .count();
    said + world
        .live(id)
        .unwrap()
        .record
        .held
        .iter()
        .filter(|h| ours(&h.text))
        .count()
}

fn left(hub: &Hub) -> (usize, bool) {
    let task = hub.schedules().remove(0);
    (task.ran.len(), task.on)
}

fn due_twice(hub: &Arc<Hub>) {
    hub.run_due(FAR);
    hub.run_due(FAR);
}

#[test]
fn a_task_that_was_due_as_the_service_stopped_runs_once_after_that() {
    let mut alive = Vec::new();
    for to in ["new", "one", "fresh"] {
        let rig = rig();
        once(&rig, &[("to", to)]);
        let [early, late] = stopped_after(&rig, || rig.hub.run_due(FAR));
        until("the prompt", || (asked(&rig.shed) == 1).then_some(()));
        for (data, prompts) in [(early, 1), (late, 0)] {
            let shed = fake();
            let served = serve(&shed, &data);
            let hub = &served.0;
            due_twice(hub);
            let (threads, task) = (hub.snapshot().threads, hub.schedules().remove(0));
            assert_eq!((threads.len(), taken(hub, &threads[0].id)), (1, 1), "{to}");
            until("the prompt", || (prompts == 0 || asked(&shed) == 1).then_some(()));
            let other = StartThread {
                text: "Something else".into(),
                agent: "claude-acp".into(),
                ..StartThread::default()
            };
            served.2.call(ThreadCall::Start(other)).unwrap();
            until("a later prompt", || (sent(&shed, "Something else") == 1).then_some(()));
            assert_eq!(asked(&shed), prompts, "{to}");
            assert_eq!(left(hub), (1, false), "{to}");
            assert_eq!(task.ran[0].thread.as_ref(), Some(&threads[0].id));
            assert_eq!(task.thread.is_some(), to != "new");
            assert_eq!(threads[0].title, "Look");
            alive.push((shed, served));
        }
    }
}

#[test]
fn a_task_that_is_due_waits_until_shed_is_there() {
    let rig = rig();
    once(&rig, &[]);
    let shed = rig.hub.world().shed.take();
    rig.hub.run_due(FAR);
    assert_eq!((rig.hub.snapshot().threads.len(), left(&rig.hub)), (0, (0, true)));
    rig.hub.world().shed = shed;
    due_twice(&rig.hub);
    assert_eq!((rig.hub.snapshot().threads.len(), left(&rig.hub)), (1, (1, false)));
}

#[test]
fn a_task_that_is_switched_off_at_the_last_moment_does_not_run() {
    for (to, joins) in [("fresh", "false"), ("one", "true")] {
        let rig = rig();
        let thread = working(&rig);
        steers(&rig, &thread);
        if to == "fresh" {
            rig.emit(
                &thread,
                json!({"event": "reply", "text": "", "stop_reason": "end_turn"}),
            );
            until("the end", || (!now(&rig, &thread).status.busy()).then_some(()));
        }
        let first = once(&rig, &[("to", to), ("thread", &thread), ("joins", joins)]);
        let second = once(&rig, &[]);
        rig.shed.hold(Method::Get, None);
        let looks = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Get).count();
        let before = looks();
        std::thread::scope(|scope| {
            let due = scope.spawn(|| rig.hub.run_due(FAR));
            until("the first task", || (looks() > before).then_some(()));
            for task in [&first, &second] {
                rig.act("schedule.toggle", &[("id", task)]).unwrap();
            }
            rig.shed.release(Method::Get, None);
            due.join().unwrap();
        });
        due_twice(&rig.hub);
        assert_eq!((rig.hub.snapshot().threads.len(), asked(&rig.shed)), (1, 0), "{to}");
        let said = texts(&rig.detail(&thread));
        assert!(
            !said
                .iter()
                .any(|t| ["Look for news", "New session"].contains(&t.as_str())),
            "{said:?}"
        );
        assert!(rig.hub.world().thread(&thread).unwrap().session.is_some());
        assert!(rig.shed.seen().iter().all(|(m, _)| *m != Method::Kill), "{to}");
        assert!(rig.hub.schedules().iter().all(|t| !t.on && t.ran.is_empty()));
    }
}

fn joins_while_stopped(rig: &Rig, id: &str, prepare: impl FnOnce()) -> bool {
    once(rig, &[("to", "one"), ("thread", id), ("joins", "true")]);
    let stops = || cancelled(rig) || kills(rig) > 0;
    std::thread::scope(|scope| {
        let stopping = scope.spawn(|| rig.hub.stop(id));
        until("the stop", || stops().then_some(()));
        let due = scope.spawn(|| rig.hub.run_due(FAR));
        until("the task", || (left(&rig.hub) == (1, false)).then_some(()));
        assert_eq!((asked(&rig.shed), taken(&rig.hub, id)), (0, 1));
        prepare();
        for method in [Method::Send, Method::Kill] {
            rig.shed.release(method, None);
        }
        due.join().unwrap();
        stopping.join().unwrap().is_ok()
    })
}

#[test]
fn a_task_that_joins_while_a_stop_is_on_its_way_waits_for_the_person_and_runs_once() {
    for (open, gone) in [(true, false), (true, true), (false, true)] {
        let rig = rig();
        let id = working(&rig);
        steers(&rig, &id);
        rig.shed.answer(Method::Send, json!({}));
        if open {
            crate::queue::send(&rig, &id, B, true);
        }
        rig.shed.hold(if open { Method::Kill } else { Method::Send }, None);
        let stopped = joins_while_stopped(&rig, &id, || match (open, gone) {
            (true, true) => rig
                .shed
                .fail(Method::Kill, RpcError::new(ErrorCode::NoSuchTerminal, "gone")),
            (false, _) => has_no_agent(&rig),
            _ => {}
        });
        assert!(stopped);
        until("the end", || (!now(&rig, &id).status.busy()).then_some(()));
        due_twice(&rig.hub);
        rig.hub.send_left();
        assert!(!rig.hub.send_due(&id).unwrap());
        let held = rig.hub.world().live(&id).unwrap().record.held.clone();
        let texts: Vec<&str> = held.iter().map(|h| h.text.as_str()).collect();
        let all: &[&str] = if open {
            &[B, "Look for news"]
        } else {
            &["Look for news"]
        };
        assert_eq!(texts, all, "{open} {gone}");
        assert_eq!((asked(&rig.shed), left(&rig.hub)), (0, (1, false)));
        rig.call(ThreadCall::Hurry {
            thread: id.clone(),
            index: u32::from(open),
            key: None,
        });
        until("the task by hand", || (asked(&rig.shed) == 1).then_some(()));
    }
}

#[test]
fn a_task_that_joins_while_a_stop_is_refused_goes_after_the_turn_and_runs_once() {
    for open in [true, false] {
        let rig = rig();
        let id = working(&rig);
        steers(&rig, &id);
        rig.shed.answer(Method::Send, json!({}));
        if open {
            crate::queue::send(&rig, &id, B, true);
        }
        rig.shed.hold(if open { Method::Kill } else { Method::Send }, None);
        let refused = || RpcError::new(ErrorCode::Internal, "shed is busy");
        let stopped = joins_while_stopped(&rig, &id, || {
            if open {
                rig.shed.fail(Method::Kill, refused());
            }
            rig.shed.handle(Method::Send, move |_, p| {
                if p["text"].as_str().unwrap().contains("cancel") {
                    return Err(refused());
                }
                Ok(json!({}))
            });
        });
        let record = rig.hub.world().live(&id).unwrap().record.clone();
        let stands = (record.thread.status, record.halted, record.parked, record.asked.len());
        assert_eq!((stopped, stands), (false, (Status::Working, false, false, 0)));
        assert_eq!((record.joining.len(), record.held.len()), (usize::from(open), 1));
        if open {
            fate(&rig, &id, &steer_id(&rig, B), "joined");
        }
        let end = json!({"event": "reply", "text": "", "stop_reason": "end_turn"});
        rig.emit(&id, end);
        until("the task", || (asked(&rig.shed) == 1).then_some(()));
        rig.turn(&id, "Look for news", "Done");
        until("the end", || (now(&rig, &id).status == Status::Idle).then_some(()));
        due_twice(&rig.hub);
        assert!(!rig.hub.send_due(&id).unwrap());
        assert_eq!((asked(&rig.shed), left(&rig.hub)), (1, (1, false)), "{open}");
        assert_eq!(taken(&rig.hub, &id), 1);
    }
}

#[test]
fn a_task_that_is_switched_off_as_its_agent_turns_out_to_be_gone_does_not_run() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    let task = once(&rig, &[("to", "one"), ("thread", &id), ("joins", "true")]);
    rig.shed.hold(Method::Send, None);
    std::thread::scope(|scope| {
        let due = scope.spawn(|| rig.hub.run_due(FAR));
        until("the task", || (asked(&rig.shed) == 1).then_some(()));
        rig.act("schedule.toggle", &[("id", &task)]).unwrap();
        rig.shed
            .fail(Method::Send, RpcError::new(ErrorCode::NoSuchTerminal, "gone"));
        rig.shed.release(Method::Send, None);
        due.join().unwrap();
    });
    until("the end", || (!now(&rig, &id).status.busy()).then_some(()));
    due_twice(&rig.hub);
    let task = rig.hub.schedules().remove(0);
    assert!(!task.on && task.ran.is_empty(), "{task:?}");
    assert_eq!((asked(&rig.shed), taken(&rig.hub, &id)), (1, 0));
}

#[test]
fn a_task_that_was_joining_as_the_person_pressed_stop_waits_for_the_person() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    once(&rig, &[("to", "one"), ("thread", &id), ("joins", "true")]);
    for method in [Method::Send, Method::Kill] {
        rig.shed.hold(method, None);
    }
    std::thread::scope(|scope| {
        let due = scope.spawn(|| rig.hub.run_due(FAR));
        until("the task", || (asked(&rig.shed) == 1).then_some(()));
        let stopping = scope.spawn(|| rig.hub.stop(&id));
        until("the stop", || (kills(&rig) == 1).then_some(()));
        rig.shed.handle(Method::Send, |_, p| {
            let text = p["text"].as_str().unwrap();
            if p["steer"] == json!(true) || text.contains("cancel") {
                return Err(RpcError::new(ErrorCode::NoSuchTerminal, "gone"));
            }
            Ok(json!({}))
        });
        for method in [Method::Send, Method::Kill] {
            rig.shed.release(method, None);
        }
        due.join().unwrap();
        stopping.join().unwrap().unwrap();
    });
    due_twice(&rig.hub);
    rig.hub.send_left();
    let record = rig.hub.world().live(&id).unwrap().record.clone();
    let open = (record.thread.status, record.held.len(), record.joining.len());
    assert_eq!(open, (Status::Idle, 1, 0));
    assert_eq!(left(&rig.hub), (1, false));
}

#[test]
fn a_one_time_task_that_could_not_start_stays_due() {
    for to in ["new", "fresh"] {
        let rig = rig();
        let thread = rig.start(&rig.project(false), false).id;
        rig.finish(&thread, "Fix the login page", "Done");
        let bound = if to == "new" { "" } else { thread.as_str() };
        once(&rig, &[("to", to), ("thread", bound)]);
        let threads = rig.hub.snapshot().threads.len();
        let full = |refused: &str| {
            let disk = rig.refuse(refused);
            due_twice(&rig.hub);
            assert_eq!(left(&rig.hub), (1, true), "{to}");
            assert!(rig.hub.schedules()[0].ran[0].error.is_some());
            allow(&disk);
        };
        full("INSERT ON items");
        rig.shed.handle(Method::Get, |_, _| {
            Err(RpcError::new(ErrorCode::Internal, "shed is gone"))
        });
        if to == "fresh" {
            rig.hub.run_due(FAR + 100);
            assert_eq!((left(&rig.hub), asked(&rig.shed)), ((2, true), 0));
        }
        rig.shed
            .handle(Method::Get, |w, p| Ok(json!(w.terminal(p["name"].as_str().unwrap())?)));
        rig.hub.run_due(FAR + 200);
        rig.hub.run_due(FAR + 300);
        until("the prompt", || (asked(&rig.shed) == 1).then_some(()));
        let now = rig.hub.snapshot().threads.len();
        assert_eq!((left(&rig.hub).1, now), (false, threads + usize::from(to == "new")));
        assert!(rig.hub.schedules()[0].ran[0].error.is_none());
    }
}

#[test]
fn a_task_that_comes_again_waits_for_its_next_time_when_it_could_not_start() {
    let rig = rig();
    save(&rig, &[]);
    let disk = rig.refuse("INSERT ON items");
    due_twice(&rig.hub);
    allow(&disk);
    let task = rig.hub.schedules().remove(0);
    assert_eq!((left(&rig.hub), task.waiting), ((1, true), None));
}

#[test]
fn a_task_that_cannot_start_yet_is_tried_less_often_and_writes_only_news() {
    let rig = rig();
    let thread = rig.start(&rig.project(false), false).id;
    rig.finish(&thread, "Fix the login page", "Done");
    once(&rig, &[("to", "fresh"), ("thread", &thread)]);
    rig.shed.handle(Method::Get, |_, _| {
        Err(RpcError::new(ErrorCode::Internal, "shed is gone"))
    });
    let disk = rusqlite::Connection::open(rig.dir.path().join("data/shed-ui.sqlite")).unwrap();
    disk.busy_timeout(crate::rig::WAIT).unwrap();
    let log = "CREATE TABLE said (json TEXT); CREATE TRIGGER told AFTER INSERT ON kv WHEN NEW.key = 'schedules' \
        BEGIN INSERT INTO said VALUES (NEW.json); END";
    disk.execute_batch(log).unwrap();
    let written = || -> u32 { disk.query_row("SELECT count(*) FROM said", [], |r| r.get(0)).unwrap() };
    let looks = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Get).count();
    rig.hub.run_due(FAR);
    let first = written();
    let before = looks();
    for later in (5..1_500).step_by(5) {
        rig.hub.run_due(FAR + later);
    }
    assert!((8..16).contains(&(looks() - before)), "{}", looks() - before);
    assert_eq!(written(), first);
}

#[test]
fn a_one_time_task_that_can_never_run_is_over_and_says_so_once() {
    let rig = rig();
    let thread = rig.start(&rig.project(false), false).id;
    rig.finish(&thread, "Fix the login page", "Done");
    once(&rig, &[("to", "one"), ("thread", &thread)]);
    rig.call(ThreadCall::Archive {
        thread: thread.clone(),
        archived: true,
    });
    for at in [FAR, FAR + 1_000, FAR + 2_000] {
        rig.hub.run_due(at);
    }
    assert_eq!(left(&rig.hub), (1, false));
    let error = rig.hub.schedules()[0].ran[0].error.clone().unwrap();
    assert!(error.contains("archived"), "{error}");
    rig.call(ThreadCall::Archive {
        thread,
        archived: false,
    });
    rig.hub.run_due(FAR + 3_000);
    assert_eq!((left(&rig.hub), asked(&rig.shed)), ((1, false), 0));
}

#[test]
fn a_task_leaves_the_agent_alone_that_a_person_gave_work_meanwhile() {
    for ended in [false, true] {
        let rig = rig();
        let thread = rig.start(&rig.project(false), false).id;
        until("the first prompt", || {
            (sent(&rig.shed, "Fix the login page") == 1).then_some(())
        });
        rig.finish(&thread, "Fix the login page", "Done");
        once(&rig, &[("to", "fresh"), ("thread", &thread)]);
        let looks = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Get).count();
        rig.shed.hold(Method::Get, None);
        let before = looks();
        std::thread::scope(|scope| {
            let due = scope.spawn(|| rig.hub.run_due(FAR));
            until("the look", || (looks() > before).then_some(()));
            rig.hub.send(&thread, "And the hall", Vec::new()).unwrap();
            assert!(rig.hub.clear(&thread).is_err());
            rig.shed.release(Method::Get, None);
            due.join().unwrap();
        });
        until("the person's prompt", || {
            (sent(&rig.shed, "And the hall") == 1).then_some(())
        });
        assert!(rig.shed.seen().iter().all(|(m, _)| *m != Method::Kill));
        assert!(!texts(&rig.detail(&thread)).contains(&"New session".into()));
        assert_eq!((left(&rig.hub), asked(&rig.shed)), ((0, true), 0));
        if ended {
            rig.finish(&thread, "And the hall", "Done");
            rig.hub.run_due(FAR + 5);
            until("the task", || (asked(&rig.shed) == 1).then_some(()));
            assert_eq!(left(&rig.hub), (1, false));
        } else {
            rig.hub.run_due(FAR + 5);
            assert_eq!((left(&rig.hub), asked(&rig.shed)), ((0, true), 0));
        }
    }
}
