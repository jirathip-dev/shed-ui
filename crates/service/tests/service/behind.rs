use crate::outbox::{quiet, send, through};
use crate::rig::{rig, until};
use serde_json::json;
use shed_ui_core::{Event, Status, ThreadCall};

#[test]
fn an_answer_that_comes_behind_the_end_of_a_turn_does_not_bring_the_turn_back() {
    let rig = rig();
    let thread = quiet(&rig);
    rig.call(send(&thread, "Go on"));
    rig.emit(&thread, json!({"event": "turn", "prompt": "Go on", "agent": []}));
    let (between, phone) = through(&rig);
    phone.call(ThreadCall::Open { thread: thread.clone() }).unwrap();
    let stands = || {
        let store = phone.store();
        let open = store.details[&thread].thread.status;
        (store.thread(&thread).unwrap().status, open)
    };
    until("the turn", || {
        (stands() == (Status::Working, Status::Working)).then_some(())
    });
    between.hold("Lamps");
    std::thread::scope(|scope| {
        let title = "Lamps".to_owned();
        let named = ThreadCall::Rename {
            thread: thread.clone(),
            title,
        };
        let named = scope.spawn(|| phone.call(named));
        between.wait();
        rig.emit(
            &thread,
            json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"}),
        );
        until("the end", || (stands() == (Status::Idle, Status::Idle)).then_some(()));
        between.release();
        named.join().unwrap().unwrap();
    });
    assert_eq!(stands(), (Status::Idle, Status::Idle));
    assert_eq!(phone.store().thread(&thread).unwrap().title, "Lamps");
}

#[test]
fn a_thread_that_comes_behind_more_than_an_app_remembers_is_read_again() {
    let rig = rig();
    let thread = quiet(&rig);
    rig.call(send(&thread, "Go on"));
    rig.emit(&thread, json!({"event": "turn", "prompt": "Go on", "agent": []}));
    rig.call(send(&thread, "Then the hall"));
    until("what waits", || {
        (rig.detail(&thread).queued == ["Then the hall"]).then_some(())
    });
    let (between, phone) = through(&rig);
    between.hold("\"open\"");
    std::thread::scope(|scope| {
        let open = ThreadCall::Open { thread: thread.clone() };
        let read = scope.spawn(|| phone.call(open));
        between.wait();
        let index = 0;
        let gone = ThreadCall::Unqueue {
            thread: thread.clone(),
            index,
            key: None,
        };
        rig.call(gone);
        for _ in 0..1_000 {
            let (thread, approval) = (thread.clone(), None);
            rig.hub.emit(Event::Approval { thread, approval });
        }
        let title = "Lamps".to_owned();
        let named = ThreadCall::Rename {
            thread: thread.clone(),
            title,
        };
        rig.call(named);
        until("the last word", || {
            (phone.store().thread(&thread)?.title == "Lamps").then_some(())
        });
        between.release();
        read.join().unwrap().unwrap();
    });
    let detail = phone.store().details[&thread].clone();
    assert_eq!((detail.queued, detail.keys), (Vec::new(), Vec::new()));
}
