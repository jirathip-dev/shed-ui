use std::sync::MutexGuard;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::rig::{Rig, rig, ring, until};
use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{Event, Moved, Reply, Screen, TerminalCall};
use tokio::sync::broadcast::Receiver;

const STILL: usize = 3_000;

fn told_by_then(
    rig: &Rig,
    act: impl FnOnce() + Send,
    changed: impl Fn() -> bool + Sync,
    says: impl Fn(&Event) -> bool + Sync,
) {
    let events = rig.hub.listen();
    std::thread::scope(|scope| {
        let silence = rig.hub.told();
        scope.spawn(act);
        nobody_sees(silence, events, changed, says);
    });
}

fn nobody_sees(
    silence: MutexGuard<'_, u64>,
    mut events: Receiver<(u64, Event)>,
    changed: impl Fn() -> bool + Sync,
    says: impl Fn(&Event) -> bool + Sync,
) {
    let looks = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let sees = scope.spawn(|| {
            until("the change", || {
                looks.fetch_add(1, Ordering::SeqCst);
                let mut told = std::iter::from_fn(|| events.try_recv().ok());
                changed().then(|| told.any(|(_, event)| says(&event)))
            })
        });
        let (mut still, mut last) = (0, 0);
        while still < STILL && !sees.is_finished() {
            ring();
            let now = looks.load(Ordering::SeqCst);
            still = if now > 0 && now == last { still + 1 } else { 0 };
            last = now;
            std::thread::yield_now();
        }
        drop(silence);
        assert!(
            sees.join().unwrap(),
            "somebody else saw the change before the apps heard of it"
        );
    });
}

#[test]
fn a_project_that_moves_is_told_of_before_somebody_else_can_change_it() {
    let rig = rig();
    let project = rig.project(false);
    for name in ["one", "two", "three"] {
        let at = rig.dir.path().join(name);
        std::fs::create_dir(&at).unwrap();
        let at = at.canonicalize().unwrap();
        let path = at.display().to_string();
        told_by_then(
            &rig,
            || drop(rig.hub.move_project(&project.id, &at).unwrap()),
            || rig.hub.world().projects[0].path == path,
            |event| matches!(event, Event::Project { project } if project.path == path),
        );
    }
}

#[test]
fn new_agents_are_told_of_before_somebody_else_can_change_them() {
    let rig = rig();
    for name in ["One", "Two", "Three"] {
        let agent = json!({"id": "a", "name": name, "source": "built-in", "provider": null, "installed": null});
        rig.shed.answer(Method::Agents, json!([agent]));
        told_by_then(
            &rig,
            || rig.hub.refresh_agents().unwrap(),
            || rig.hub.world().agents[0].name == name,
            |event| matches!(event, Event::Agents { agents } if agents[0].name == name),
        );
    }
}

#[test]
fn a_thread_that_comes_back_tells_what_waits_before_somebody_else_can_change_it() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    rig.finish(&id, "Fix the login page", "Done");
    let waits = |event: &Event| matches!(event, Event::Queue { thread, .. } if *thread == id);
    let back = |event: &Event| matches!(event, Event::Thread { thread } if thread.id == id && thread.moved.is_none());
    let held_there = |text: &str| {
        rig.hub
            .edit(&id, |r| {
                r.held.clear();
                r.thread.moved = Some(Moved::default());
                r.way.get_or_insert_default().next = Some(text.into());
            })
            .unwrap();
        let (mut events, later) = (rig.hub.listen(), rig.hub.listen());
        std::thread::scope(|scope| {
            let act = scope.spawn(|| rig.act("move.back", &[("thread", &id)]).map(drop).unwrap());
            loop {
                let silence = rig.hub.told();
                let told: Vec<Event> = std::iter::from_fn(|| events.try_recv().ok()).map(|(_, e)| e).collect();
                if told.iter().any(waits) || act.is_finished() {
                    ring();
                    return None;
                }
                if told.iter().any(back) {
                    let record = || rig.hub.world().live(&id).unwrap().record.clone();
                    let whole = |event: &Event| {
                        matches!(event, Event::Queue { thread, queued, keys }
                            if *thread == id && *queued == [text] && *keys == record().keys())
                    };
                    nobody_sees(silence, later, || record().thread.moved.is_none(), whole);
                    return Some(());
                }
            }
        })
    };
    for text in ["Look there", "Look here", "Look again"] {
        until("a hold right before the queue is told", || held_there(text));
    }
}

fn says(screen: &Screen, text: &str) -> bool {
    screen.lines.iter().flatten().any(|c| c.text == text)
}

#[test]
fn a_screen_is_told_of_before_a_newer_one_can_be() {
    let rig = rig();
    let thread = rig.start(&rig.project(false), false).id;
    let Reply::Terminal { terminal } = rig.call(TerminalCall::Open { thread }) else {
        panic!()
    };
    rig.hub.watch_shell(&terminal, "one").unwrap();
    let shows = |text: &str| {
        let text = text.to_owned();
        move |event: &Event| matches!(event, Event::Screen { screen, .. } if says(screen, &text))
    };
    for text in ["first", "second", "third"] {
        told_by_then(
            &rig,
            || rig.shed.with(|w| w.write(&terminal, &format!("{text}\n"))),
            || rig.hub.world().screens.get(&terminal).is_some_and(|s| says(s, text)),
            shows(text),
        );
    }
    let watched = |by: &'static str| {
        let (hub, terminal) = (&rig.hub, terminal.clone());
        move || hub.world().watchers[&terminal].contains(by)
    };
    for by in ["two", "three", "four"] {
        let act = || rig.hub.watch_shell(&terminal, by).unwrap();
        told_by_then(&rig, act, watched(by), shows("third"));
    }
    for by in ["phone one", "phone two", "phone three"] {
        let _seat = rig.hub.sits(by.into());
        let act = || rig.hub.look_at_shells(std::slice::from_ref(&terminal), 1, by);
        told_by_then(&rig, act, watched(by), shows("third"));
    }
}
