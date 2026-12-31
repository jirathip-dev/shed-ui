use crate::outbox::{Between, away as phone, between, packed, prompted, quiet, send, through};
use crate::rig::{Rig, rig, ring, texts, until};
use shed_ui_client::{Link, Session};
use shed_ui_core::{Reply, Thread};

fn write(rig: &Rig, app: &Session, id: &str, to: &str, text: &str) -> bool {
    let sent = app.post_as(id.into(), send(to, text).into(), Vec::new());
    rig.runtime.block_on(sent).unwrap().is_some()
}

fn lose(between: &Between, text: &'static str, send: impl FnOnce() + Send) {
    between.hold(text);
    std::thread::scope(|scope| {
        let asked = scope.spawn(send);
        between.wait();
        between.go_away(true);
        between.release();
        asked.join().unwrap();
    });
}

fn away(app: &Session) {
    until("the service is away", || (app.link() != Link::Online).then_some(()));
}

#[test]
fn a_message_that_may_have_arrived_is_not_given_back() {
    let rig = rig();
    let thread = quiet(&rig);
    let (between, app) = through(&rig);
    lose(&between, "Is it there", || {
        assert!(!write(&rig, &app, "c-1", &thread, "Is it there"));
    });
    until("it", || (prompted(&rig, "Is it there") == 1).then_some(()));
    away(&app);
    assert_eq!(phone_ids(&app), ["c-1"]);
    for _ in 0..3 {
        assert!(
            app.take_back("c-1")
                .unwrap_err()
                .to_string()
                .contains("already on its way")
        );
    }
    between.go_away(false);
    app.retry();
    until("nothing that waits", || app.letters().is_empty().then_some(()));
    assert_eq!(prompted(&rig, "Is it there"), 1);
}

fn phone_ids(app: &Session) -> Vec<String> {
    app.letters().into_iter().map(|l| l.id).collect()
}

fn mac(rig: &Rig) -> (Between, Session) {
    let token = std::fs::read_to_string(rig.dir.path().join("data/token")).unwrap();
    let between = between(rig);
    let url = format!("http://127.0.0.1:{}", between.port);
    let app = Session::open_waiting(&url, &token, ring).unwrap();
    until("online", || (app.link() == Link::Online).then_some(()));
    (between, app)
}

fn online(between: &Between, app: &Session) {
    between.go_away(false);
    app.retry();
    until("the service is back", || (app.link() == Link::Online).then_some(()));
}

#[test]
fn a_message_that_waits_shows_at_once_and_is_never_sent_once_it_is_taken_back() {
    let rig = rig();
    let thread = quiet(&rig);
    let (between, app) = mac(&rig);
    between.go_away(true);
    away(&app);
    assert!(!write(&rig, &app, "d-1", &thread, "Never mind"));
    assert!(!write(&rig, &app, "d-2", &thread, "Do this"));
    assert_eq!(phone_ids(&app), ["d-1", "d-2"]);
    let letter = app.take_back("d-1").unwrap().unwrap();
    assert_eq!(
        (letter.text(), letter.thread()),
        (Some("Never mind"), Some(thread.as_str()))
    );
    online(&between, &app);
    until("the other one", || (prompted(&rig, "Do this") == 1).then_some(()));
    until("nothing that waits", || app.letters().is_empty().then_some(()));
    assert_eq!((prompted(&rig, "Never mind"), app.arrived("d-1").unwrap()), (0, false));
}

#[test]
fn a_message_that_is_on_its_way_shows_after_a_moment_and_says_so() {
    let rig = rig();
    let thread = quiet(&rig);
    let (between, app) = mac(&rig);
    between.hold("Going now");
    std::thread::scope(|scope| {
        let sent = scope.spawn(|| write(&rig, &app, "e-1", &thread, "Going now"));
        between.wait();
        until("it to show", || (phone_ids(&app) == ["e-1"]).then_some(()));
        assert!(
            app.take_back("e-1")
                .unwrap_err()
                .to_string()
                .contains("already on its way")
        );
        between.release();
        assert!(sent.join().unwrap());
    });
    assert_eq!((app.letters().len(), prompted(&rig, "Going now")), (0, 1));
    assert_eq!(app.take_back("e-1"), Ok(None));
}

#[test]
fn a_message_that_waits_when_the_app_quits_is_the_draft_again_and_never_goes_out() {
    let rig = rig();
    let thread = quiet(&rig);
    let (between, app) = mac(&rig);
    between.go_away(true);
    away(&app);
    assert!(!write(&rig, &app, "f-1", &thread, "Left behind"));
    drop(app);
    let (_between, again) = mac(&rig);
    assert_eq!(again.letters(), []);
    assert!(!again.arrived("f-1").unwrap());
    assert_eq!(prompted(&rig, "Left behind"), 0);
    let late = again.call_as("f-1", send(&thread, "Left behind"));
    assert!(late.is_err() && prompted(&rig, "Left behind") == 0);
}

#[test]
fn when_the_service_is_back_at_the_moment_of_the_tap_a_message_is_sent_or_given_back_and_never_both() {
    let rig = rig();
    let thread = quiet(&rig);
    let (between, app) = mac(&rig);
    between.go_away(true);
    away(&app);
    let ids: Vec<String> = (0..12).map(|n| format!("g-{n}")).collect();
    for id in &ids {
        assert!(!write(&rig, &app, id, &thread, &format!("Number {id}.")));
    }
    between.go_away(false);
    app.retry();
    let mut back = Vec::new();
    until("every one to be decided", || {
        if app.link() == Link::Online
            && let Some(last) = phone_ids(&app).pop()
            && let Ok(Some(letter)) = app.take_back(&last)
        {
            back.push(letter.id);
        }
        app.letters().is_empty().then_some(())
    });
    for id in &ids {
        let gone = back.contains(id);
        assert_eq!(app.arrived(id).unwrap(), !gone, "{id}: {back:?}");
        let there = || {
            let (text, detail) = (format!("Number {id}."), rig.detail(&thread));
            prompted(&rig, &text) > 0 || texts(&detail).contains(&text) || detail.queued.contains(&text)
        };
        if gone {
            assert!(!there(), "{id}: {back:?}");
        } else {
            until("it in the thread", || there().then_some(()));
        }
    }
}

#[test]
fn what_two_windows_send_while_the_service_is_away_arrives_in_the_order_it_was_sent() {
    let rig = rig();
    let thread = quiet(&rig);
    let (between, line) = mac(&rig);
    between.go_away(true);
    away(&line);
    std::thread::scope(|scope| {
        let detached = scope.spawn(|| write(&rig, &line, "h-1", &thread, "First A"));
        assert!(!detached.join().unwrap());
        let main = scope.spawn(|| write(&rig, &line, "h-2", &thread, "Then B"));
        assert!(!main.join().unwrap());
    });
    online(&between, &line);
    until("nothing that waits", || line.letters().is_empty().then_some(()));
    let all = || {
        let detail = rig.detail(&thread);
        let all: Vec<String> = texts(&detail).into_iter().chain(detail.queued).collect();
        ["First A", "Then B"].map(|text| all.iter().position(|t| t == text))
    };
    let at = until("both", || Some(all()).filter(|at| at.iter().all(Option::is_some)));
    assert!(at[0] < at[1], "{at:?}");
}

#[test]
fn a_window_knows_a_thread_at_once_that_the_line_of_the_app_was_answered_with() {
    let rig = rig();
    let (between, window) = mac(&rig);
    between.go_away(true);
    away(&window);
    let asked = window.store().asks();
    let thread = Thread {
        id: "new-one".into(),
        ..Thread::default()
    };
    let thread = Box::new(thread);
    window.learn(&Reply::Thread { thread }, asked);
    assert!(window.store().thread("new-one").is_some());
}

fn list(rig: &Rig) -> String {
    std::fs::read_to_string(rig.dir.path().join("phone/letters.json")).unwrap()
}

#[test]
fn a_message_does_not_leave_until_it_is_saved_that_it_began() {
    let rig = rig();
    let thread = quiet(&rig);
    let (between, app) = through(&rig);
    between.go_away(true);
    away(&app);
    assert!(!write(&rig, &app, "i-1", &thread, "Not yet"));
    let full = rig.dir.path().join("phone/letters.json.half");
    std::fs::create_dir(&full).unwrap();
    online(&between, &app);
    app.call(send(&thread, "Something else")).unwrap();
    until("the other", || (prompted(&rig, "Something else") == 1).then_some(()));
    assert_eq!((prompted(&rig, "Not yet"), phone_ids(&app)), (0, vec!["i-1".into()]));
    std::fs::remove_dir(&full).unwrap();
    rig.finish(&thread, "Something else", "ok");
    until("it", || (prompted(&rig, "Not yet") == 1).then_some(()));
    until("nothing that waits", || app.letters().is_empty().then_some(()));
}

#[test]
fn after_a_lost_answer_a_file_that_is_gone_does_not_make_a_message_refused() {
    let rig = rig();
    let thread = quiet(&rig);
    let (between, app) = through(&rig);
    let with_file = |app: &Session, id: &str, text: &str| {
        let sent = app.post_as(id.into(), send(&thread, text).into(), vec![packed("lamp.txt", b"lamp")]);
        assert_eq!(rig.runtime.block_on(sent).unwrap(), None);
    };
    lose(&between, "It arrived", || with_file(&app, "j-1", "It arrived"));
    away(&app);
    with_file(&app, "j-2", "Never there");
    drop(app);
    let folder = rig.dir.path().join("phone");
    for id in ["j-1", "j-2"] {
        std::fs::remove_file(folder.join(id).join("0")).unwrap();
    }
    let began = list(&rig).replace("\"begun\":false", "\"begun\":true");
    std::fs::write(folder.join("letters.json"), began).unwrap();
    let app = phone(&rig, between.port);
    between.go_away(false);
    app.retry();
    let left = until("only the one that never arrived", || {
        let left = app.letters();
        (left.len() == 1 && left[0].refused.is_some()).then_some(left)
    });
    assert_eq!(left[0].id, "j-2");
    assert!(left[0].refused.as_ref().unwrap().contains("lamp.txt"));
    assert_eq!((prompted(&rig, "It arrived"), prompted(&rig, "Never there")), (1, 0));
    assert!(app.take_back("j-2").unwrap().is_some() && !app.arrived("j-2").unwrap());
}

#[test]
fn a_message_that_an_older_app_saved_is_not_given_back_until_the_service_answered_for_it() {
    let rig = rig();
    let thread = quiet(&rig);
    let (between, app) = through(&rig);
    between.go_away(true);
    away(&app);
    assert!(!write(&rig, &app, "k-1", &thread, "From before"));
    drop(app);
    let older = list(&rig).replace(",\"begun\":false", "");
    assert!(!older.contains("begun"));
    std::fs::write(rig.dir.path().join("phone/letters.json"), older).unwrap();
    let app = phone(&rig, between.port);
    let why = app.take_back("k-1").unwrap_err().to_string();
    assert!(why.contains("already on its way"), "{why}");
    online(&between, &app);
    until("nothing that waits", || app.letters().is_empty().then_some(()));
    until("it", || (prompted(&rig, "From before") == 1).then_some(()));
}

#[test]
fn a_message_is_in_the_line_when_it_is_sent_and_not_when_its_answer_is_awaited() {
    let rig = rig();
    let thread = quiet(&rig);
    let (between, line) = mac(&rig);
    between.go_away(true);
    away(&line);
    let sent = |id: &str| line.post_as(id.into(), send(&thread, id).into(), Vec::new());
    let (first, second) = (sent("l-1"), sent("l-2"));
    assert_eq!(phone_ids(&line), ["l-1", "l-2"]);
    assert_eq!(rig.runtime.block_on(second), Ok(None));
    assert_eq!(rig.runtime.block_on(first), Ok(None));
    assert_eq!(phone_ids(&line), ["l-1", "l-2"]);
}

#[test]
fn a_message_that_loses_its_answer_again_and_again_holds_only_its_own_thread() {
    let rig = rig();
    let thread = quiet(&rig);
    let other = rig.start(&rig.project(false), false).id;
    let (between, line) = mac(&rig);
    between.go_away(true);
    away(&line);
    assert!(!write(&rig, &line, "m-1", &thread, "Stuck one"));
    assert!(!write(&rig, &line, "m-2", &thread, "After it"));
    assert!(!write(&rig, &line, "m-3", &other, "Elsewhere"));
    between.lose(Some("Stuck one"));
    online(&between, &line);
    until("only the others", || (phone_ids(&line) == ["m-1", "m-2"]).then_some(()));
    assert!(line.arrived("m-3").unwrap());
    assert_eq!(prompted(&rig, "After it"), 0);
    between.lose(None);
    until("nothing that waits", || line.letters().is_empty().then_some(()));
    until("the first", || (prompted(&rig, "Stuck one") == 1).then_some(()));
    until("both in their order", || {
        let all = texts(&rig.detail(&thread)).into_iter();
        let all: Vec<String> = all.chain(rig.detail(&thread).queued).collect();
        let at = ["Stuck one", "After it"].map(|text| all.iter().position(|t| t == text));
        (at[0].is_some() && at[0] < at[1]).then_some(())
    });
}

#[test]
fn a_message_says_what_it_waits_for_before_it_goes_while_it_goes_and_after_a_lost_answer() {
    let rig = rig();
    let thread = quiet(&rig);
    let (between, line) = mac(&rig);
    let is = |says: &str, back: bool| {
        until(says, || {
            let letters = line.letters();
            let letter = letters.first()?;
            (letter.says() == says && letter.can_come_back() == back).then_some(())
        });
    };
    let (waits, sent) = ("Waiting to send", "Checking whether it arrived");
    between.go_away(true);
    away(&line);
    assert!(!write(&rig, &line, "n-1", &thread, "What of it"));
    is(waits, true);
    between.hold("What of it");
    online(&between, &line);
    between.wait();
    is(sent, false);
    between.go_away(true);
    between.release();
    away(&line);
    is(sent, false);
    assert!(line.take_back("n-1").is_err());
    online(&between, &line);
    until("nothing that waits", || line.letters().is_empty().then_some(()));
    assert_eq!(prompted(&rig, "What of it"), 1);
}
