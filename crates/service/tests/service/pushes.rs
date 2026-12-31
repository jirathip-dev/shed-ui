use crate::rig::{Rig, rig, ring, rows, until};
use axum::http::StatusCode;
use serde_json::{Value, json};
use shed_ui_core::{DeviceCall, Helper, Reply, Stand, Status};
use std::process::Command as Shell;
use std::sync::{Arc, Mutex};

pub type Letters = Arc<Mutex<Vec<(String, [String; 3], Value)>>>;

const GONE: &str = "dd";

pub fn apple(rig: &Rig) -> (String, Letters) {
    let letters = Letters::default();
    let log = Arc::clone(&letters);
    let answer = move |request: axum::extract::Request| {
        let log = Arc::clone(&log);
        async move {
            let (head, body) = request.into_parts();
            let body = axum::body::to_bytes(body, 4_096).await.unwrap();
            let of = |name: &str| head.headers.get(name).map_or("", |v| v.to_str().unwrap()).to_owned();
            let kept = ["authorization", "apns-topic", "apns-collapse-id"].map(of);
            let path = head.uri.path().to_owned();
            let gone = path.ends_with(GONE);
            log.lock()
                .unwrap()
                .push((path, kept, serde_json::from_slice(&body).unwrap()));
            ring();
            if gone { StatusCode::GONE } else { StatusCode::OK }
        }
    };
    let _inside = rig.runtime.enter();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = format!("http://{}/production", listener.local_addr().unwrap());
    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
    let app = axum::Router::new().fallback(answer);
    rig.runtime
        .spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, letters)
}

pub fn made() -> String {
    let line = "openssl ecparam -name prime256v1 -genkey -noout | openssl pkcs8 -topk8 -nocrypt";
    let out = Shell::new("sh").args(["-c", line]).output().unwrap();
    String::from_utf8(out.stdout).unwrap().replace('\n', " ")
}

pub fn set(rig: &Rig, address: &str, key: &str) -> bool {
    let form = [("id", "KEY"), ("team", "TEAM"), ("address", address), ("key", key)];
    rig.act("push.save", &form).is_ok()
}

pub fn phone(rig: &Rig, name: &str) -> shed_ui_client::Session {
    let Reply::Code { code, .. } = rig.call(DeviceCall::PairingCode) else {
        panic!()
    };
    let token = rig.hub.pair(&code, name).unwrap();
    shed_ui_client::Session::open(&rig.url, &token, ring).unwrap()
}

pub fn hear(phone: &shed_ui_client::Session, end: &str, done: bool, asks: bool) -> bool {
    let call = DeviceCall::Hear {
        token: format!("{}{end}", "AB".repeat(31)),
        topic: "com.jirathip.shedui".into(),
        sandbox: false,
        done,
        asks,
    };
    phone.call(call).unwrap() == Reply::Text { text: "reached".into() }
}

#[test]
fn a_phone_hears_of_a_finished_thread_without_its_title() {
    let rig = rig();
    let (address, letters) = apple(&rig);
    let mine = phone(&rig, "Phone");
    assert!(!hear(&mine, "01", true, false), "nothing can send yet");
    assert!(set(&rig, &address, &made()));
    assert!(hear(&mine, "01", true, false));
    let other = phone(&rig, "Tablet");
    assert!(hear(&other, "02", false, true));
    let id = rig.start(&rig.project(false), false).id;
    until("the prompt", || rig.prompts().first().cloned());
    rig.finish(&id, "Fix the login page", "Done");
    until("the alert", || (!letters.lock().unwrap().is_empty()).then_some(()));
    assert_eq!(
        rig.act("push.test", &[]).unwrap().text.as_deref(),
        Some("Sent to 2 phones")
    );
    let all = letters.lock().unwrap().clone();
    assert_eq!(all.len(), 3, "{all:?}");
    let (path, [bearer, topic, name], body) = &all[0];
    assert_eq!(*path, format!("/production/3/device/{}01", "ab".repeat(31)));
    assert_eq!((topic.as_str(), name), ("com.jirathip.shedui", &id));
    let alert = json!({"title": "shed-ui", "body": "A thread finished"});
    assert_eq!((&body["aps"]["alert"], &body["thread"]), (&alert, &json!(id)));
    let parts: Vec<&str> = bearer.split('.').collect();
    assert_eq!((parts.len(), parts[2].len()), (3, 86));
    assert!(
        all.iter().all(|(_, [b, ..], _)| b == bearer),
        "Apple refuses a new token each time"
    );
    let page = format!("{:?}", rig.page("push"));
    assert!(page.contains("Tablet") && !page.contains("PRIVATE"), "{page}");
}

#[test]
fn a_phone_that_is_gone_or_cut_off_hears_nothing_more() {
    let rig = rig();
    let (address, letters) = apple(&rig);
    assert!(set(&rig, &address, &made()));
    let (gone, cut) = (phone(&rig, "Gone"), phone(&rig, "Cut"));
    assert!(hear(&gone, GONE, true, true) && hear(&cut, "02", true, true));
    let Reply::Devices { devices } = rig.call(DeviceCall::List) else {
        panic!()
    };
    let device = devices.iter().find(|d| d.name == "Cut").unwrap().id.clone();
    rig.call(DeviceCall::Revoke { device });
    assert_eq!(
        rig.act("push.test", &[]).unwrap().text.as_deref(),
        Some("No phone took it")
    );
    let told = rig.act("push.test", &[]).unwrap().text.unwrap();
    assert!(told.starts_with("No phone yet"), "{told}");
    assert_eq!(letters.lock().unwrap().len(), 1);
    assert!(!hear(&gone, "03", false, false));
}

#[test]
fn a_test_without_a_phone_says_what_to_do() {
    let rig = rig();
    let (address, letters) = apple(&rig);
    assert!(set(&rig, &address, &made()));
    let first = rows(&rig.page("push"))[0].clone();
    assert!(first.actions.iter().any(|a| a.act == "push.test"), "{first:?}");
    let told = rig.act("push.test", &[]).unwrap().text.unwrap();
    assert!(told.contains("on the phone open Settings"), "{told}");
    assert!(letters.lock().unwrap().is_empty());
}

#[test]
fn a_key_stays_with_its_server_and_trouble_is_shown() {
    let rig = rig();
    let shut = "http://127.0.0.1:1";
    assert!(!set(&rig, shut, "s3cret"));
    assert!(!set(&rig, "http://push.example.com", &made()));
    assert!(set(&rig, shut, &made()));
    assert!(set(&rig, shut, ""), "the key is kept");
    assert!(!set(&rig, "https://push.example.com", ""), "but not for another server");
    let mine = phone(&rig, "Phone");
    assert!(hear(&mine, "01", true, true));
    let why = rig.act("push.test", &[]).unwrap_err().to_string();
    assert!(why.contains("cannot be reached"), "{why}");
    assert_eq!(rows(&rig.page("push"))[0].tags[0].text, "Not working");
    assert!(!hear(&mine, "01", true, true), "the phone looks by itself then");
    rig.act("push.forget", &[]).unwrap();
    assert_eq!(rows(&rig.page("push"))[0].title, "Not set up");
}

#[test]
fn a_phone_hears_of_a_failure_with_either_switch() {
    let rig = rig();
    let (address, letters) = apple(&rig);
    assert!(set(&rig, &address, &made()));
    let phones = [("01", true, false), ("02", false, true)].map(|(end, done, asks)| {
        let phone = phone(&rig, end);
        assert!(hear(&phone, end, done, asks));
        phone
    });
    let id = rig.start(&rig.project(false), false).id;
    until("the prompt", || rig.prompts().first().cloned());
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    rig.emit(
        &id,
        json!({"event": "state", "state": "error", "note": "The key is not valid"}),
    );
    let all = until("both alerts", || {
        Some(letters.lock().unwrap().clone()).filter(|l| l.len() == 2)
    });
    let ends = ["01", "02"].map(|end| all.iter().any(|(path, ..)| path.ends_with(end)));
    assert_eq!(ends, [true, true], "{all:?}");
    let told = json!({"title": "shed-ui", "body": "A thread stopped with an error"});
    assert!(
        all.iter()
            .all(|(_, _, body)| body["aps"]["alert"] == told && body["failed"] == true)
    );
    let page = format!("{:?}", rig.page("push"));
    assert!(
        page.contains("breaks or needs an answer") && page.contains("finishes or breaks"),
        "{page}"
    );
    drop(phones);
}

#[test]
fn each_phone_hears_what_it_wants_when_a_thread_ends_as_an_agent_elsewhere_asks() {
    let rig = rig();
    let (address, letters) = apple(&rig);
    assert!(set(&rig, &address, &made()));
    let (mine, other) = (phone(&rig, "Phone"), phone(&rig, "Tablet"));
    assert!(hear(&mine, "01", true, false) && hear(&other, "02", false, true));
    let id = crate::queue::working(&rig);
    rig.hub
        .edit(&id, |r| {
            (r.thread.status, r.thread.unread) = (Status::Idle, true);
            r.thread.helpers.push(Helper {
                on: "Studio".into(),
                stand: Stand::NeedsYou,
                ..Helper::default()
            });
        })
        .unwrap();
    until("both", || (letters.lock().unwrap().len() == 2).then_some(()));
    let mut told: Vec<(String, String)> = letters
        .lock()
        .unwrap()
        .iter()
        .map(|(path, _, body)| {
            (
                path[path.len() - 2..].to_owned(),
                body["aps"]["alert"]["body"].to_string(),
            )
        })
        .collect();
    told.sort();
    let want = [
        ("01", "\"A thread finished\""),
        ("02", "\"A thread needs your answer\""),
    ];
    assert_eq!(told, want.map(|(a, b)| (a.to_owned(), b.to_owned())));
}
