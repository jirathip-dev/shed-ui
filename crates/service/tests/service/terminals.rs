use crate::rig::{Rig, rig, ring, until};
use shed_ui_client::{Link, Session};
use shed_ui_core::{Reply, TerminalCall, ThreadCall};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot::{Receiver, channel};

#[derive(Default)]
struct Between {
    cut: AtomicBool,
    fail: AtomicU16,
    hold: Mutex<Option<Receiver<()>>>,
}

impl Between {
    async fn pass(
        self: Arc<Self>,
        request: axum::extract::Request,
        next: axum::middleware::Next,
    ) -> axum::response::Response {
        let call = request.uri().path().ends_with("/call");
        let cut = if self.cut.load(Ordering::SeqCst) { 503 } else { 0 };
        let fail = if call { self.fail.swap(0, Ordering::SeqCst) } else { cut };
        if cut.max(fail) > 0 {
            let mut answer = axum::response::Response::default();
            *answer.status_mut() = axum::http::StatusCode::from_u16(cut.max(fail)).unwrap();
            return answer;
        }
        let hold = if call { self.hold.lock().unwrap().take() } else { None };
        let answer = next.run(request).await;
        if let Some(hold) = hold {
            hold.await.ok();
        }
        answer
    }

    fn app(self: &Arc<Self>, rig: &Rig) -> Session {
        let between = Arc::clone(self);
        let layer = axum::middleware::from_fn(move |request, next| Arc::clone(&between).pass(request, next));
        let app = shed_ui_service::router(Arc::clone(&rig.hub)).layer(layer);
        let listener = rig
            .runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        rig.runtime
            .spawn(async move { axum::serve(listener, app).await.unwrap() });
        reach(rig, &url)
    }
}

fn another(rig: &Rig) -> Session {
    reach(rig, &rig.url)
}

fn reach(rig: &Rig, url: &str) -> Session {
    let token = std::fs::read_to_string(rig.dir.path().join("data/token")).unwrap();
    let app = Session::open(url, &token, ring).unwrap();
    until("the other app", || (app.link() == Link::Online).then_some(()));
    app
}

fn opened(app: &Session, call: TerminalCall) -> String {
    match app.call(call).unwrap() {
        Reply::Terminal { terminal } => terminal,
        other => panic!("{other:?}"),
    }
}

fn listed(app: &Session, thread: &str) -> Vec<String> {
    let mut names = app.store().details[thread].terminals.clone();
    names.sort();
    names
}

fn look(app: &Session, terminals: &[&String]) {
    app.look(terminals.iter().map(|t| (*t).clone()).collect::<BTreeSet<_>>());
}

fn says(app: &Session, terminal: &str, text: &str) -> bool {
    let store = app.store();
    let screen = store.screens.get(terminal);
    screen.is_some_and(|s| s.lines.iter().flatten().any(|c| c.text == text))
}

#[test]
fn a_shell_streams_its_screen_and_only_own_shells_can_be_driven() {
    let rig = rig();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    let Reply::Terminal { terminal } = rig.call(TerminalCall::Open { thread: id.clone() }) else {
        panic!()
    };
    rig.call(TerminalCall::Watch {
        terminal: terminal.clone(),
    });
    rig.shed.with(|w| w.write(&terminal, "$ ls"));
    let shown = |t: &str| {
        rig.session
            .store()
            .screens
            .get(t)
            .is_some_and(|s| s.lines.iter().flatten().any(|c| c.text == "$ ls"))
    };
    until("the screen", || shown(&terminal).then_some(()));
    let agent = TerminalCall::Write {
        terminal: format!("ui-{id}"),
        text: "x".into(),
    };
    assert!(rig.session.call(agent).is_err());
    rig.shed.with(|w| w.exit(&terminal, 0)).unwrap();
    until("closed", || rig.detail(&id).terminals.is_empty().then_some(()));
}

#[test]
fn a_new_terminal_is_listed_once_in_every_app() {
    let rig = rig();
    let project = rig.project(false);
    let script = [("id", project.id.as_str()), ("name", "Test"), ("command", "make test")];
    rig.act("project.script", &script).unwrap();
    let thread = rig.start(&project, false).id;
    let other = another(&rig);
    other.call(ThreadCall::Open { thread: thread.clone() }).unwrap();
    let run = TerminalCall::Run {
        thread: thread.clone(),
        name: "Test".into(),
    };
    let script = opened(&rig.session, run);
    assert_eq!(listed(&rig.session, &thread), std::slice::from_ref(&script));
    let by_hand = opened(&other, TerminalCall::Open { thread: thread.clone() });
    let mut both = [script.clone(), by_hand.clone()];
    both.sort();
    for app in [&rig.session, &other] {
        until("both terminals", || (listed(app, &thread) == both).then_some(()));
    }
    other.call(TerminalCall::Close { terminal: script }).unwrap();
    for app in [&rig.session, &other] {
        until("one is closed", || {
            (listed(app, &thread) == [by_hand.clone()]).then_some(())
        });
    }
}

#[test]
fn a_hidden_terminal_sends_nothing_until_it_is_watched_again() {
    let rig = rig();
    let project = rig.project(false);
    let thread = rig.start(&project, false).id;
    let (here, other) = (&rig.session, another(&rig));
    let terminal = opened(here, TerminalCall::Open { thread: thread.clone() });
    let write = |text: &str| rig.shed.with(|w| w.write(&terminal, &format!("{text}\n")));
    let shown = |app: &Session, text: &str| until(text, || says(app, &terminal, text).then_some(()));
    let followed = || rig.hub.world().watchers.contains_key(&terminal);
    look(here, &[&terminal]);
    look(&other, &[&terminal]);
    let watchers = || rig.hub.world().watchers.get(&terminal).map_or(0, BTreeSet::len);
    until("both look", || (watchers() == 2).then_some(()));
    write("one");
    shown(here, "one");
    shown(&other, "one");
    look(here, &[]);
    until("one looks", || (watchers() == 1).then_some(()));
    write("two");
    shown(&other, "two");
    let title = "After the second line";
    let rename = ThreadCall::Rename {
        thread: thread.clone(),
        title: title.into(),
    };
    other.call(rename).unwrap();
    until("later news", || {
        (rig.detail(&thread).thread.title == title).then_some(())
    });
    assert!(!says(here, &terminal, "two"));
    look(here, &[&terminal]);
    shown(here, "two");
    look(here, &[]);
    drop(other);
    until("nobody looks", || (!followed()).then_some(()));
    write("three");
    assert!(rig.shed.with(|w| w.terminal(&terminal).unwrap().live()));
    assert!(!says(here, &terminal, "three"));
    look(here, &[&terminal]);
    shown(here, "three");
}

#[test]
fn a_terminal_on_screen_is_watched_again_after_the_connection_was_lost() {
    let rig = rig();
    let project = rig.project(false);
    let thread = rig.start(&project, false).id;
    let [seen, hidden] = [(); 2].map(|()| opened(&rig.session, TerminalCall::Open { thread: thread.clone() }));
    look(&rig.session, &[&seen, &hidden]);
    let watchers = |terminal: &str| rig.hub.world().watchers.get(terminal).map_or(0, BTreeSet::len);
    until("both are watched", || {
        (watchers(&seen) + watchers(&hidden) == 2).then_some(())
    });
    look(&rig.session, &[&seen]);
    until("one is hidden", || (watchers(&hidden) == 0).then_some(()));
    for who in rig.hub.world().watchers.values_mut() {
        who.clear();
    }
    rig.session.retry();
    until("it is watched again", || (watchers(&seen) == 1).then_some(()));
    rig.shed.with(|w| w.write(&seen, "back\n"));
    until("the screen", || says(&rig.session, &seen, "back").then_some(()));
    assert_eq!(watchers(&hidden), 0);
}

#[test]
fn a_lost_word_about_a_hidden_terminal_is_said_again() {
    let rig = rig();
    let project = rig.project(false);
    let thread = rig.start(&project, false).id;
    let between = Arc::new(Between::default());
    let app = between.app(&rig);
    let terminal = opened(&app, TerminalCall::Open { thread });
    let looks = || rig.hub.world().watchers.get(&terminal).is_some_and(|w| !w.is_empty());
    between.fail.store(422, Ordering::SeqCst);
    look(&app, &[&terminal]);
    until("an older service is asked in its own words", || looks().then_some(()));
    between.fail.store(503, Ordering::SeqCst);
    look(&app, &[]);
    until("it is hidden", || (!looks()).then_some(()));
    assert_eq!(between.fail.load(Ordering::SeqCst), 0);
    assert_eq!(app.link(), Link::Online);
}

#[test]
fn a_late_answer_shows_a_terminal_only_when_it_is_still_open() {
    let rig = rig();
    let project = rig.project(false);
    let thread = rig.start(&project, false).id;
    let between = Arc::new(Between::default());
    let app = between.app(&rig);
    app.call(ThreadCall::Open { thread: thread.clone() }).unwrap();
    let late = |cut: bool, closes: bool| {
        let (release, held) = channel();
        *between.hold.lock().unwrap() = Some(held);
        std::thread::scope(|scope| {
            let late = scope.spawn(|| app.call(TerminalCall::Open { thread: thread.clone() }));
            let terminal = until("the terminal", || listed(&app, &thread).pop());
            if cut {
                between.cut.store(true, Ordering::SeqCst);
                app.retry();
                until("away", || (app.link() != Link::Online).then_some(()));
            }
            if closes {
                rig.shed.with(|w| w.exit(&terminal, 0)).unwrap();
                until("closed", || rig.detail(&thread).terminals.is_empty().then_some(()));
            }
            between.cut.store(false, Ordering::SeqCst);
            until("back", || {
                if app.link() != Link::Online {
                    app.retry();
                }
                (app.link() == Link::Online && listed(&app, &thread).is_empty() == closes).then_some(())
            });
            release.send(()).unwrap();
            (late.join().unwrap(), terminal)
        })
    };
    for cut in [false, true] {
        let gone = Err(shed_ui_client::Error::Refused("That terminal is closed".into()));
        assert_eq!(late(cut, true).0, gone);
    }
    assert_eq!(listed(&app, &thread), [""; 0]);
    let (there, terminal) = late(true, false);
    assert_eq!(
        there,
        Ok(Reply::Terminal {
            terminal: terminal.clone()
        })
    );
    assert_eq!(listed(&app, &thread), [terminal]);
}

#[test]
fn an_older_word_about_the_screen_never_undoes_a_newer_one() {
    let rig = rig();
    let project = rig.project(false);
    let thread = rig.start(&project, false).id;
    let all = [opened(&rig.session, TerminalCall::Open { thread })];
    let seat = rig.hub.sits("phone app".into());
    let look = |terminals: &[String], turn| {
        rig.hub.look_at_shells(terminals, turn, "phone app");
        rig.hub.watches("phone app", &all[0])
    };
    assert!(look(&all, 2));
    assert!(look(&[], 1));
    assert!(!look(&[], 3));
    assert!(!look(&all, 2));
    assert!(look(&all, 4));
    drop(seat);
    assert!(!look(&all, 5));
}
