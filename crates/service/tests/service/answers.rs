use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use serde_json::{Value, json};
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::{Status, ThreadCall};
use shed_ui_service::now;

use crate::late::{is, kills, late_message, steers};
use crate::over::{B, NEARLY, passes, queued, says, tell};
use crate::queue::{cancelled, send, working};
use crate::rig::{Rig, rig, run, texts, until};

const NEW: &str = "Use the blue one";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Answer {
    Done,
    Gone,
    Refused,
    Nothing,
}
use Answer::{Gone, Nothing, Refused};

pub fn error(answer: Answer) -> RpcError {
    match answer {
        Gone => RpcError::new(ErrorCode::NoSuchTerminal, "gone"),
        _ => RpcError::new(ErrorCode::SpawnFailed, "shed is busy"),
    }
}

pub fn given(rig: &Rig, text: &str) -> usize {
    let seen = rig.shed.seen();
    let own = |p: &Value| p["steer"] != json!(true) && p["text"].as_str().is_some_and(|t| t.contains(text));
    seen.iter().filter(|(m, p)| *m == Method::Send && own(p)).count()
}

pub fn goes_after(rig: &Rig, id: &str, text: &str) {
    until(text, || (given(rig, text) == 1).then_some(()));
    rig.turn(id, text, "Done");
}

fn look(rig: &Rig, left: usize) {
    let (gone, looks) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicUsize::new(0)));
    let over = Arc::clone(&gone);
    rig.shed.handle(Method::Run, move |w, p| {
        if over.swap(false, Ordering::SeqCst) {
            w.exit(p["name"].as_str().unwrap(), 0)?;
        }
        run(w, p)
    });
    let over = Arc::clone(&gone);
    rig.shed.handle(Method::Get, move |w, p| {
        if looks.fetch_add(1, Ordering::SeqCst) >= left && over.load(Ordering::SeqCst) {
            return Err(error(Gone));
        }
        w.terminal(p["name"].as_str().unwrap()).map(|t| json!(t))
    });
    for method in [Method::Send, Method::Upload] {
        let over = Arc::clone(&gone);
        rig.shed.handle(method, move |_, _| {
            if over.load(Ordering::SeqCst) {
                return Err(error(Gone));
            }
            Ok(json!({"handle": "h", "size": 1}))
        });
    }
}

fn say(rig: &Rig, id: &str, files: &[String], now: bool) {
    rig.call(ThreadCall::Send {
        thread: id.into(),
        text: NEW.into(),
        files: files.to_vec(),
        now,
    });
}

fn finds_it_gone((left, with_file, hurried, before): (usize, bool, bool, bool)) {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    let file = rig.hub.keep_upload("notes.txt", b"x").unwrap();
    let files = if with_file { vec![file] } else { Vec::new() };
    if before {
        send(&rig, &id, "later", false);
    }
    if hurried {
        say(&rig, &id, &files, false);
    }
    look(&rig, left);
    if hurried {
        let (thread, index) = (id.clone(), u32::from(before));
        rig.call(ThreadCall::Hurry {
            thread,
            index,
            key: None,
        });
    } else {
        say(&rig, &id, &files, true);
    }
    goes_after(&rig, &id, NEW);
    if before {
        goes_after(&rig, &id, "later");
    }
    is(&rig, &id, Status::Idle);
    assert_eq!(queued(&rig, &id), [""; 0]);
    let said = || texts(&rig.detail(&id)).iter().filter(|t| *t == NEW).count();
    until("one entry", || (said() == 1).then_some(()));
}

fn found_gone(hurried: bool) {
    let places = [(0, false), (1, false), (2, true), (2, false)];
    let all = places.map(|(left, file)| [false, true].map(|before| (left, file, hurried, before)));
    at_once(&all.concat(), finds_it_gone);
}

#[test]
fn a_new_message_goes_on_wherever_it_finds_the_agent_gone() {
    found_gone(false);
}

#[test]
fn a_hurried_message_goes_on_wherever_it_finds_the_agent_gone() {
    found_gone(true);
}

#[test]
fn a_prompt_goes_on_past_an_open_message_when_the_agent_is_gone() {
    for text in [NEW, "/compact"] {
        let rig = rig();
        let id = working(&rig);
        steers(&rig, &id);
        rig.shed.answer(Method::Send, json!({}));
        send(&rig, &id, B, true);
        send(&rig, &id, text, false);
        look(&rig, 0);
        let (thread, index) = (id.clone(), 0);
        rig.call(ThreadCall::Hurry {
            thread,
            index,
            key: None,
        });
        goes_after(&rig, &id, text);
        is(&rig, &id, Status::Idle);
        assert_eq!(queued(&rig, &id), [B]);
        assert_eq!(says(&rig, &id, "may not have got"), 1);
    }
}

pub fn ends(rig: &Rig, id: &str) {
    let end = json!({"event": "reply", "text": "", "stop_reason": "end_turn"});
    tell(rig, id, end);
}

pub fn joins(rig: &Rig, id: &str) {
    let steer = crate::late::steer_id(rig, B);
    let joined = json!({"event": "steer", "prompt": B, "id": steer, "outcome": "joined"});
    tell(rig, id, joined);
}

pub fn over(rig: &Rig, id: &str, open: bool) {
    ends(rig, id);
    if open {
        joins(rig, id);
    }
}

pub fn at_once<T: Copy + Send + Sync>(cases: &[T], check: impl Fn(T) + Sync) {
    for some in cases.chunks(4) {
        std::thread::scope(|scope| {
            for case in some {
                scope.spawn(|| check(*case));
            }
        });
    }
}

#[test]
fn a_silent_agent_that_turns_out_to_be_gone_is_not_waited_for_again() {
    let rig = rig();
    let (id, _) = late_message(&rig);
    rig.shed.fail(Method::Kill, error(Gone));
    let at = passes(&rig.hub, now(), NEARLY);
    assert_eq!(rig.hub.mind_open(at + 5, at + 5), 1);
    until("the second", || (given(&rig, "second") == 1).then_some(()));
    assert_eq!(queued(&rig, &id), [B, "third"]);
}

#[test]
fn a_hurried_prompt_whose_turn_shed_does_not_end_goes_first_when_that_ends() {
    for answer in [Refused, Nothing] {
        let rig = rig();
        let id = working(&rig);
        send(&rig, &id, "later", false);
        send(&rig, &id, NEW, false);
        match answer {
            Nothing => rig.shed.hang_up(Method::Send),
            _ => rig.shed.fail(Method::Send, error(answer)),
        }
        let (thread, index) = (id.clone(), 1);
        assert!(
            rig.session
                .call(ThreadCall::Hurry {
                    thread,
                    index,
                    key: None
                })
                .is_err()
        );
        is(&rig, &id, Status::Working);
        assert_eq!(queued(&rig, &id), [NEW, "later"]);
        rig.shed.answer(Method::Send, json!({}));
        ends(&rig, &id);
        goes_after(&rig, &id, NEW);
        goes_after(&rig, &id, "later");
    }
}

#[test]
fn a_prompt_that_shed_does_not_take_waits_where_the_person_sees_it() {
    for answer in [Gone, Refused, Nothing] {
        let rig = rig();
        let id = working(&rig);
        send(&rig, &id, NEW, false);
        send(&rig, &id, "later", false);
        match answer {
            Nothing => rig.shed.hang_up(Method::Send),
            _ => rig.shed.fail(Method::Send, error(answer)),
        }
        ends(&rig, &id);
        is(&rig, &id, Status::Failed);
        assert_eq!(queued(&rig, &id), [NEW, "later"], "{answer:?}");
        assert!(rig.hub.world().thread(&id).unwrap().error.is_some());
        rig.shed.answer(Method::Send, json!({}));
        rig.call(ThreadCall::Resume { thread: id.clone() });
        until("the prompt", || (given(&rig, NEW) == 2).then_some(()));
        rig.turn(&id, NEW, "Done");
        goes_after(&rig, &id, "later");
    }
}

fn sees(rig: &Rig, fine: usize, answer: Answer) {
    let looks = AtomicUsize::new(0);
    rig.shed.handle(Method::Get, move |w, p| {
        if looks.fetch_add(1, Ordering::SeqCst) == fine {
            return Err(error(answer));
        }
        w.terminal(p["name"].as_str().unwrap()).map(|t| json!(t))
    });
}

#[test]
fn a_stop_that_cannot_look_at_the_agent_changes_nothing() {
    for open in [false, true] {
        let rig = rig();
        let id = working(&rig);
        steers(&rig, &id);
        rig.shed.answer(Method::Send, json!({}));
        if open {
            send(&rig, &id, B, true);
        }
        send(&rig, &id, "later", false);
        sees(&rig, 0, Refused);
        assert!(rig.hub.stop(&id).is_err());
        assert!(kills(&rig) == 0 && !cancelled(&rig));
        over(&rig, &id, open);
        goes_after(&rig, &id, "later");
        is(&rig, &id, Status::Idle);
    }
}

#[test]
fn a_prompt_whose_agent_cannot_be_looked_at_waits_where_the_person_sees_it() {
    for (fine, answer) in [(0, Refused), (1, Refused), (1, Gone)] {
        let rig = rig();
        let id = working(&rig);
        send(&rig, &id, NEW, false);
        send(&rig, &id, "later", false);
        sees(&rig, fine, answer);
        ends(&rig, &id);
        is(&rig, &id, Status::Failed);
        assert_eq!(
            (queued(&rig, &id), given(&rig, NEW)),
            (vec![NEW.into(), "later".into()], 0)
        );
        rig.call(ThreadCall::Resume { thread: id.clone() });
        goes_after(&rig, &id, NEW);
        goes_after(&rig, &id, "later");
    }
}

#[test]
fn a_message_that_shed_does_not_take_into_the_turn_changes_nothing() {
    for (method, hurried) in [
        (Method::Send, false),
        (Method::Send, true),
        (Method::Upload, false),
        (Method::Upload, true),
    ] {
        let rig = rig();
        let id = working(&rig);
        steers(&rig, &id);
        let file = rig.hub.keep_upload("notes.txt", b"x").unwrap();
        send(&rig, &id, "later", false);
        if hurried {
            say(&rig, &id, std::slice::from_ref(&file), false);
        }
        rig.shed.answer(Method::Upload, json!({"handle": "h", "size": 1}));
        rig.shed.fail(method, error(Refused));
        let (thread, files) = (id.clone(), vec![file]);
        let (text, now) = (NEW.to_owned(), true);
        let call = if hurried {
            ThreadCall::Hurry {
                thread,
                index: 1,
                key: None,
            }
        } else {
            ThreadCall::Send {
                thread,
                text,
                files,
                now,
            }
        };
        assert!(rig.session.call(call).is_err());
        is(&rig, &id, Status::Working);
        rig.shed.answer(Method::Send, json!({}));
        rig.shed.answer(Method::Upload, json!({"handle": "h", "size": 1}));
        let left: &[&str] = if hurried { &["later", NEW] } else { &["later"] };
        assert_eq!(queued(&rig, &id), left);
        ends(&rig, &id);
        goes_after(&rig, &id, "later");
        if hurried {
            goes_after(&rig, &id, NEW);
        }
        is(&rig, &id, Status::Idle);
    }
}
