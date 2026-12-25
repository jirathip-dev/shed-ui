use std::sync::Arc;

use crate::rig::{Rig, rig, ring, texts, until};
use serde_json::json;
use shed_client::proto::Method;
use shed_ui_client::{Letter, Link, Packed, Session};
use shed_ui_core::ThreadCall;
use shed_ui_core::call::StartThread;

fn away(rig: &Rig, port: u16) -> Session {
    let token = std::fs::read_to_string(rig.dir.path().join("data/token")).unwrap();
    let folder = rig.dir.path().join("phone");
    Session::open_kept(&format!("http://127.0.0.1:{port}"), &token, &folder, ring).unwrap()
}

fn back(rig: &Rig, port: u16) {
    let app = shed_ui_service::router(Arc::clone(&rig.hub));
    rig.runtime.spawn(async move {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.unwrap();
        axum::serve(listener, app).await.unwrap();
    });
}

fn told(rig: &Rig, text: &str) -> usize {
    let asked = rig.shed.seen().into_iter();
    asked.filter(|(_, asked)| asked.to_string().contains(text)).count()
}

fn send(thread: &str, text: &str) -> ThreadCall {
    ThreadCall::Send {
        thread: thread.into(),
        text: text.into(),
        files: Vec::new(),
        now: false,
    }
}

#[test]
fn what_was_read_and_written_while_away_is_there_after_a_restart_and_sent_once_back() {
    let rig = rig();
    rig.shed
        .handle(Method::Upload, |_, _| Ok(json!({"handle": "0-lamp.txt", "size": 4})));
    let project = rig.project(false);
    let thread = rig.start(&project, false).id;
    let prompt = until("the prompt", || rig.prompts().first().cloned());
    rig.finish(&thread, &prompt, "Done with it");
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    back(&rig, port);
    let phone = away(&rig, port);
    until("online", || (phone.link() == Link::Online).then_some(()));
    phone.call(ThreadCall::Open { thread: thread.clone() }).unwrap();
    phone.keep();
    drop(phone);
    let gone = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let phone = away(&rig, gone);
    assert_eq!(phone.store().thread(&thread).unwrap().id, thread);
    phone.call(ThreadCall::Open { thread: thread.clone() }).unwrap();
    assert!(texts(&phone.store().details[&thread]).contains(&"Done with it".to_owned()));
    let write = |phone: &Session, call: ThreadCall, files: Vec<Packed>| {
        rig.runtime.block_on(phone.post(call.into(), files)).unwrap()
    };
    let file = Packed {
        name: "lamp.txt".into(),
        bytes: b"lamp".to_vec(),
    };
    assert_eq!(write(&phone, send(&thread, "And the hall"), vec![file]), None);
    assert_eq!(write(&phone, send("nowhere", "Lost"), Vec::new()), None);
    let start = StartThread {
        project: Some(project.id),
        text: "Begin later".into(),
        agent: rig.detail(&thread).thread.agent,
        ..StartThread::default()
    };
    write(&phone, ThreadCall::Start(start), Vec::new());
    drop(phone);
    let phone = away(&rig, gone);
    let waiting: Vec<Letter> = phone.letters();
    assert_eq!(
        waiting.iter().filter_map(Letter::text).collect::<Vec<_>>(),
        ["And the hall", "Lost", "Begin later"]
    );
    back(&rig, gone);
    until("the late prompts", || {
        (told(&rig, "And the hall") == 1 && told(&rig, "Begin later") > 0).then_some(())
    });
    let left = until("only the refused one", || {
        let left = phone.letters();
        (left.len() == 1 && left[0].refused.is_some()).then_some(left)
    });
    assert_eq!(phone.take_back(&left[0].id).unwrap().text(), Some("Lost"));
    assert_eq!((told(&rig, "And the hall"), told(&rig, "0-lamp.txt")), (1, 1));
}

#[test]
fn a_command_heard_twice_under_one_name_is_done_once() {
    let rig = rig();
    let thread = rig.start(&rig.project(false), false).id;
    let prompt = until("the prompt", || rig.prompts().first().cloned());
    rig.finish(&thread, &prompt, "ok");
    for (name, device) in [("1", "a"), ("1", "a"), ("1", "b"), ("2", "a")] {
        rig.hub
            .call_once(ThreadCall::Unread { thread: thread.clone() }.into(), device, name)
            .unwrap();
    }
    let lost = || rig.hub.call_once(send("nowhere", "x").into(), "a", "3");
    assert!(lost().is_err() && lost().is_err());
    for _ in 0..2 {
        rig.hub.call_once(send(&thread, "Once").into(), "a", "4").unwrap();
    }
    let sent = || rig.prompts().iter().filter(|p| p.contains("Once")).count();
    until("it", || (sent() > 0).then_some(()));
    rig.finish(&thread, "Once", "ok");
    assert_eq!(sent(), 1);
}
