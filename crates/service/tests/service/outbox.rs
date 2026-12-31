use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use crate::rig::{Rig, rig, ring, texts, until};
use serde_json::json;
use shed_client::proto::Method;
use shed_ui_client::{Error, Letter, Link, Packed, Session};
use shed_ui_core::ThreadCall;
use shed_ui_core::call::StartThread;

pub fn away(rig: &Rig, port: u16) -> Session {
    let token = std::fs::read_to_string(rig.dir.path().join("data/token")).unwrap();
    let folder = rig.dir.path().join("phone");
    Session::open_kept(&format!("http://127.0.0.1:{port}"), &token, &folder, ring).unwrap()
}

/// The service answers on this port from now on. 0: on one that nobody has.
pub fn back(rig: &Rig, port: u16) -> u16 {
    let app = shed_ui_service::router(Arc::clone(&rig.hub));
    let door = rig.runtime.block_on(tokio::net::TcpListener::bind(("127.0.0.1", port)));
    let door = door.unwrap();
    let port = door.local_addr().unwrap().port();
    rig.runtime.spawn(async move { axum::serve(door, app).await });
    port
}

fn told(rig: &Rig, text: &str) -> usize {
    let asked = rig.shed.seen().into_iter();
    asked.filter(|(_, asked)| asked.to_string().contains(text)).count()
}

pub fn send(thread: &str, text: &str) -> ThreadCall {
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
    let port = back(&rig, 0);
    let phone = away(&rig, port);
    until("online", || (phone.link() == Link::Online).then_some(()));
    phone.call(ThreadCall::Open { thread: thread.clone() }).unwrap();
    phone.keep();
    drop(phone);
    let gone = free();
    let phone = away(&rig, gone);
    assert_eq!(phone.store().thread(&thread).unwrap().id, thread);
    phone.call(ThreadCall::Open { thread: thread.clone() }).unwrap();
    assert!(texts(&phone.store().details[&thread]).contains(&"Done with it".to_owned()));
    let write = |phone: &Session, call: ThreadCall, files: Vec<Packed>| {
        rig.runtime.block_on(phone.post(call.into(), files)).unwrap()
    };
    let file = Packed {
        name: "lamp.txt".into(),
        contents: b"lamp".to_vec().into(),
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
    assert_eq!(phone.take_back(&left[0].id).unwrap().unwrap().text(), Some("Lost"));
    assert_eq!((told(&rig, "And the hall"), told(&rig, "0-lamp.txt")), (1, 1));
}

/// A port that nobody has, and that the system gives to nobody by itself before this test takes it.
pub fn free() -> u16 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let own = std::process::id() % 2_500 * 8;
    let mut ports = std::iter::repeat_with(|| 10_240 + (own + NEXT.fetch_add(1, Ordering::Relaxed)) % 20_000);
    let free = ports.find_map(|port| {
        let port = u16::try_from(port).ok()?;
        TcpListener::bind(("127.0.0.1", port)).is_ok().then_some(port)
    });
    free.unwrap()
}

pub fn quiet(rig: &Rig) -> String {
    rig.shed
        .handle(Method::Upload, |_, p| Ok(json!({"handle": p["file"], "size": 0})));
    let id = rig.start(&rig.project(false), false).id;
    let prompt = until("the prompt", || rig.prompts().first().cloned());
    rig.finish(&id, &prompt, "ok");
    id
}

pub fn packed(name: &str, bytes: &[u8]) -> Packed {
    Packed {
        name: name.into(),
        contents: bytes.to_vec().into(),
    }
}

pub fn prompted(rig: &Rig, text: &str) -> usize {
    rig.prompts().iter().filter(|p| p.contains(text)).count()
}

#[test]
fn a_message_that_a_full_disk_did_not_keep_goes_out_only_when_it_is_sent_again() {
    let rig = rig();
    let thread = quiet(&rig);
    let port = back(&rig, 0);
    let phone = away(&rig, port);
    until("online", || (phone.link() == Link::Online).then_some(()));
    let write = |text: &str| {
        let file = packed("lamp.txt", b"lamp");
        rig.runtime.block_on(phone.post(send(&thread, text).into(), vec![file]))
    };
    let full = rig.dir.path().join("phone/letters.json.half");
    std::fs::create_dir(&full).unwrap();
    assert!(write("And the hall").is_err());
    assert_eq!(phone.letters(), []);
    std::fs::remove_dir(&full).unwrap();
    write("Another one").unwrap();
    until("the other", || (prompted(&rig, "Another one") == 1).then_some(()));
    assert_eq!(prompted(&rig, "And the hall"), 0);
    rig.finish(&thread, "Another one", "ok");
    write("And the hall").unwrap();
    until("it", || (prompted(&rig, "And the hall") == 1).then_some(()));
}

#[test]
fn a_file_that_cannot_be_read_stops_its_message_and_an_empty_one_goes() {
    let rig = rig();
    let thread = quiet(&rig);
    let port = free();
    let phone = away(&rig, port);
    let write = |text: &str, name: &str| {
        let file = packed(name, b"");
        let sent = rig.runtime.block_on(phone.post(send(&thread, text).into(), vec![file]));
        sent.unwrap();
    };
    write("With a lost file", "lost.txt");
    let own = rig.dir.path().join("phone").join(&phone.letters()[0].id);
    std::fs::remove_file(own.join("0")).unwrap();
    write("With an empty file", "empty.txt");
    back(&rig, port);
    until("the good one", || {
        (prompted(&rig, "With an empty file") == 1).then_some(())
    });
    let left = until("only the other", || Some(phone.letters()).filter(|l| l.len() == 1));
    let why = left[0].refused.clone().unwrap();
    assert!(why.contains("lost.txt"), "{why}");
    assert_eq!(prompted(&rig, "With a lost file"), 0);
    let sent = rig.shed.seen().into_iter().rfind(|(m, _)| *m == Method::Send).unwrap();
    assert_eq!(sent.1["attachments"], json!(["empty.txt"]));
}

#[test]
fn a_message_that_went_out_is_not_sent_again_when_the_disk_took_no_note_of_that() {
    let rig = rig();
    let thread = quiet(&rig);
    let (between, phone) = through(&rig);
    between.hold("And the hall");
    let file = packed("lamp.txt", b"lamp");
    let sent = phone.post(send(&thread, "And the hall").into(), vec![file]);
    rig.runtime.block_on(sent).unwrap();
    between.wait();
    let own = rig.dir.path().join("phone").join(&phone.letters()[0].id);
    let full = rig.dir.path().join("phone/letters.json.half");
    std::fs::create_dir(&full).unwrap();
    between.release();
    until("it", || (prompted(&rig, "And the hall") == 1).then_some(()));
    until("nothing that waits", || phone.letters().is_empty().then_some(()));
    assert!(own.join("0").exists());
    drop(phone);
    std::fs::remove_dir(&full).unwrap();
    let list = std::fs::read_to_string(rig.dir.path().join("phone/letters.json")).unwrap();
    assert!(list.contains("And the hall"));
    let phone = away(&rig, between.port);
    until("nothing that waits", || {
        (phone.letters().is_empty() && !own.exists()).then_some(())
    });
    assert_eq!(prompted(&rig, "And the hall"), 1);
}

#[derive(Clone)]
pub struct Between {
    pub port: u16,
    holds: Arc<Mutex<Option<&'static str>>>,
    held: Arc<Mutex<usize>>,
    drops: Arc<AtomicBool>,
    loses: Arc<Mutex<Option<&'static str>>>,
    away: Arc<AtomicBool>,
    clients: Arc<Mutex<Vec<TcpStream>>>,
}

impl Between {
    fn at(to: u16) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let all = Self {
            port: listener.local_addr().unwrap().port(),
            holds: Arc::default(),
            held: Arc::default(),
            drops: Arc::default(),
            loses: Arc::default(),
            away: Arc::default(),
            clients: Arc::default(),
        };
        let own = all.clone();
        std::thread::spawn(move || {
            for client in listener.incoming().map_while(Result::ok) {
                if own.away.load(Ordering::SeqCst) {
                    continue;
                }
                own.clients.lock().unwrap().push(client.try_clone().unwrap());
                let (server, own) = (TcpStream::connect(("127.0.0.1", to)).unwrap(), own.clone());
                std::thread::spawn(move || own.pass(client, server));
            }
        });
        all
    }

    fn pass(&self, mut client: TcpStream, mut server: TcpStream) {
        let last: Arc<Mutex<String>> = Arc::default();
        let (mut up, mut down) = (client.try_clone().unwrap(), server.try_clone().unwrap());
        let asked = Arc::clone(&last);
        std::thread::spawn(move || {
            let mut part = [0; 16_384];
            while let Ok(count @ 1..) = up.read(&mut part) {
                *asked.lock().unwrap() = String::from_utf8_lossy(&part[..count]).into_owned();
                if down.write_all(&part[..count]).is_err() {
                    return;
                }
            }
        });
        let mut part = [0; 16_384];
        while let Ok(count @ 1..) = server.read(&mut part) {
            let ours = || {
                let holds = *self.holds.lock().unwrap();
                holds.is_some_and(|path| last.lock().unwrap().contains(path))
            };
            if ours() {
                *self.held.lock().unwrap() += 1;
                ring();
                until("the answer may go on", || (!ours()).then_some(()));
                if self.drops.swap(false, Ordering::SeqCst) {
                    client.shutdown(std::net::Shutdown::Both).ok();
                    return;
                }
            }
            let loses = *self.loses.lock().unwrap();
            if loses.is_some_and(|text| last.lock().unwrap().contains(text)) {
                client.shutdown(std::net::Shutdown::Both).ok();
                return;
            }
            if client.write_all(&part[..count]).is_err() {
                return;
            }
        }
    }

    pub fn lose(&self, text: Option<&'static str>) {
        *self.loses.lock().unwrap() = text;
    }

    pub fn go_away(&self, away: bool) {
        self.away.store(away, Ordering::SeqCst);
        for client in self.clients.lock().unwrap().drain(..).filter(|_| away) {
            client.shutdown(std::net::Shutdown::Both).ok();
        }
    }

    pub fn hold(&self, path: &'static str) {
        (*self.held.lock().unwrap(), *self.holds.lock().unwrap()) = (0, Some(path));
    }

    pub fn wait(&self) {
        until("an answer that is held", || {
            (*self.held.lock().unwrap() > 0).then_some(())
        });
    }

    pub fn release(&self) {
        *self.holds.lock().unwrap() = None;
        ring();
    }
}

pub fn between(rig: &Rig) -> Between {
    Between::at(back(rig, 0))
}

pub fn through(rig: &Rig) -> (Between, Session) {
    let between = between(rig);
    let phone = away(rig, between.port);
    until("online", || (phone.link() == Link::Online).then_some(()));
    (between, phone)
}

#[test]
fn a_message_is_kept_before_it_goes_out_also_when_the_service_is_there() {
    let rig = rig();
    let thread = quiet(&rig);
    let (between, phone) = through(&rig);
    let write = |to: &str, text: &str| rig.runtime.block_on(phone.post(send(to, text).into(), Vec::new()));
    let full = rig.dir.path().join("phone/letters.json.half");
    std::fs::create_dir(&full).unwrap();
    assert!(write(&thread, "And the hall").is_err());
    assert_eq!(prompted(&rig, "And the hall"), 0);
    std::fs::remove_dir(&full).unwrap();
    assert!(write("nowhere", "Lost").is_err());
    assert_eq!(phone.letters(), []);
    between.hold("And the hall");
    std::thread::scope(|scope| {
        let sent = scope.spawn(|| write(&thread, "And the hall"));
        between.wait();
        let list = std::fs::read_to_string(rig.dir.path().join("phone/letters.json")).unwrap();
        assert!(list.contains("And the hall") && !list.contains("Lost"));
        assert_eq!(phone.letters(), []);
        between.drops.store(true, Ordering::SeqCst);
        between.release();
        assert_eq!(sent.join().unwrap(), Ok(None));
    });
    until("nothing that waits", || phone.letters().is_empty().then_some(()));
    until("it", || (prompted(&rig, "And the hall") == 1).then_some(()));
    rig.finish(&thread, "And the hall", "ok");
    assert_eq!(rig.detail(&thread).queued, [""; 0]);
    assert_eq!(
        texts(&rig.detail(&thread))
            .iter()
            .filter(|t| *t == "And the hall")
            .count(),
        1
    );
}

#[test]
fn a_message_can_be_taken_back_until_it_goes_out() {
    let rig = rig();
    let thread = quiet(&rig);
    let (between, phone) = through(&rig);
    let write = |text: &str| {
        let file = packed("lamp.txt", b"lamp");
        let sent = phone.post(send(&thread, text).into(), vec![file]);
        assert_eq!(rig.runtime.block_on(sent).unwrap(), None);
    };
    between.hold("/api/v1/upload");
    write("Never mind");
    between.wait();
    assert!(phone.take_back(&phone.letters()[0].id).unwrap().is_some());
    between.release();
    write("And the hall");
    until("the other", || (prompted(&rig, "And the hall") == 1).then_some(()));
    assert_eq!(prompted(&rig, "Never mind"), 0);
    rig.finish(&thread, "And the hall", "ok");
    until("nothing that waits", || phone.letters().is_empty().then_some(()));
    between.hold("Too late");
    write("Too late");
    between.wait();
    let late = phone.take_back(&phone.letters()[0].id).unwrap_err().to_string();
    assert!(late.contains("already on its way"), "{late}");
    between.release();
    until("it", || (prompted(&rig, "Too late") == 1).then_some(()));
    until("nothing that waits", || phone.letters().is_empty().then_some(()));
}

#[test]
fn a_damaged_list_of_messages_is_told_of_once_and_the_rest_goes_out() {
    let rig = rig();
    let thread = quiet(&rig);
    let port = free();
    let phone = away(&rig, port);
    for text in ["The first", "And the hall"] {
        rig.runtime
            .block_on(phone.post(send(&thread, text).into(), Vec::new()))
            .unwrap();
    }
    drop(phone);
    let file = rig.dir.path().join("phone/letters.json");
    let list = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, list.replacen("\"files\":[]", "\"files\":7", 1)).unwrap();
    let phone = away(&rig, port);
    assert!(phone.lost().unwrap().contains("letters-"));
    assert!(phone.lost().is_none());
    drop(phone);
    let phone = away(&rig, port);
    assert!(phone.lost().is_none());
    back(&rig, port);
    until("the rest", || (prompted(&rig, "And the hall") == 1).then_some(()));
    assert_eq!(prompted(&rig, "The first"), 0);
}

#[test]
fn a_shared_message_that_is_handed_in_twice_arrives_once() {
    let rig = rig();
    let thread = quiet(&rig);
    let port = free();
    let share = |phone: &Session| {
        let id = "0F6E3C1A-5B7D-4E21-9A10-3D2C1B0A9F8E".to_owned();
        let file = packed("lamp.txt", b"lamp");
        let sent = phone.post_as(id, send(&thread, "And the hall").into(), vec![file]);
        rig.runtime.block_on(sent).unwrap();
    };
    share(&away(&rig, port));
    let phone = away(&rig, port);
    share(&phone);
    assert_eq!(phone.letters().len(), 1);
    back(&rig, port);
    until("nothing that waits", || phone.letters().is_empty().then_some(()));
    until("it", || (prompted(&rig, "And the hall") == 1).then_some(()));
    rig.finish(&thread, "And the hall", "ok");
    share(&phone);
    until("nothing that waits", || phone.letters().is_empty().then_some(()));
    assert_eq!(prompted(&rig, "And the hall"), 1);
    assert_eq!(rig.detail(&thread).queued, [""; 0]);
    let bad = phone.post_as("../up".into(), send(&thread, "Out").into(), Vec::new());
    assert!(rig.runtime.block_on(bad).is_err());
}

#[test]
fn where_nothing_can_be_kept_a_message_goes_out_at_once_or_not_at_all() {
    let rig = rig();
    let thread = quiet(&rig);
    let folder = rig.dir.path().join("phone");
    std::fs::create_dir_all(folder.join("letters.json.next")).unwrap();
    std::fs::write(folder.join("letters.json"), "damaged").unwrap();
    let id = |n: u8| format!("shared-{n}");
    let write = |phone: &Session, n: u8, text: &str| {
        let file = packed("lamp.txt", b"lamp");
        let sent = phone.post_as(id(n), send(&thread, text).into(), vec![file]);
        rig.runtime.block_on(sent)
    };
    let gone = away(&rig, free());
    let why = write(&gone, 1, "Never mind").unwrap_err();
    assert!(matches!(why, Error::Unsure(_)));
    let why = why.to_string();
    assert!(why.contains("not sent") && gone.letters().is_empty(), "{why}");
    drop(gone);
    let (between, phone) = through(&rig);
    assert!(phone.lost().unwrap().contains("not kept"));
    assert!(write(&phone, 2, "The first").unwrap().is_some());
    until("the first", || (prompted(&rig, "The first") == 1).then_some(()));
    rig.finish(&thread, "The first", "ok");
    between.hold("And the hall");
    std::thread::scope(|scope| {
        let sent = scope.spawn(|| write(&phone, 3, "And the hall"));
        between.wait();
        between.drops.store(true, Ordering::SeqCst);
        between.release();
        let why = sent.join().unwrap().unwrap_err();
        assert!(
            matches!(&why, Error::Unsure(why) if why.contains("may have arrived")),
            "{why}"
        );
    });
    assert_eq!(phone.letters(), []);
    until("online", || (phone.link() == Link::Online).then_some(()));
    assert!(write(&phone, 3, "And the hall").unwrap().is_some());
    until("it", || (prompted(&rig, "And the hall") == 1).then_some(()));
    rig.finish(&thread, "And the hall", "ok");
    let detail = rig.detail(&thread);
    assert_eq!(texts(&detail).iter().filter(|t| *t == "And the hall").count(), 1);
    assert_eq!((detail.queued.len(), prompted(&rig, "Never mind")), (0, 0));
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

#[test]
fn what_was_kept_of_a_thread_gives_way_to_the_answer_and_stays_away_once_it_is_removed() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    let port = rig.url.rsplit_once(':').unwrap().1.parse().unwrap();
    let phone = away(&rig, port);
    until("the list", || phone.store().thread(&id).map(drop));
    let open = || phone.call(ThreadCall::Open { thread: id.clone() });
    open().unwrap();
    phone.store().details.get_mut(&id).unwrap().at = 99_999;
    phone.close(&id);
    open().unwrap();
    assert!(phone.store().details[&id].at < 99_999);
    phone.close(&id);
    rig.call(ThreadCall::Delete {
        thread: id.clone(),
        remove_worktree: false,
    });
    until("the removal", || phone.store().thread(&id).is_none().then_some(()));
    assert!(open().is_err());
    assert!(!phone.store().details.contains_key(&id));
}

#[test]
fn a_message_whose_answer_was_lost_is_found_or_can_never_arrive_any_more() {
    let rig = rig();
    let thread = quiet(&rig);
    let app = &rig.session;
    app.call_as("a-1", send(&thread, "Heard")).unwrap();
    until("it", || (prompted(&rig, "Heard") == 1).then_some(()));
    rig.finish(&thread, "Heard", "ok");
    assert!(app.arrived("a-1").unwrap() && app.arrived("a-1").unwrap());
    assert!(!app.arrived("a-2").unwrap());
    let late = app.call_as("a-2", send(&thread, "Too late"));
    assert!(matches!(late, Err(Error::Refused(_))));
    assert!(!app.arrived("a-2").unwrap());
    let texts = texts(&rig.detail(&thread));
    assert_eq!(texts.iter().filter(|t| *t == "Heard").count(), 1);
    assert!(!texts.contains(&"Too late".to_owned()) && prompted(&rig, "Too late") == 0);
}

#[test]
fn a_send_that_is_repeated_after_a_lost_answer_is_one_message() {
    let rig = rig();
    let thread = quiet(&rig);
    let (between, app) = through(&rig);
    between.hold("Only once");
    std::thread::scope(|scope| {
        let sent = scope.spawn(|| app.call_as("b-1", send(&thread, "Only once")));
        between.wait();
        between.drops.store(true, Ordering::SeqCst);
        between.release();
        assert!(sent.join().unwrap().unwrap_err().leaves_open());
    });
    until("online", || (app.link() == Link::Online).then_some(()));
    assert!(app.call_as("b-1", send(&thread, "Only once")).is_ok());
    until("it", || (prompted(&rig, "Only once") == 1).then_some(()));
    rig.finish(&thread, "Only once", "ok");
    let all = texts(&rig.detail(&thread));
    assert_eq!(all.iter().filter(|t| *t == "Only once").count(), 1);
    let nowhere = app.call_as("b-2", send("nowhere", "Hi")).unwrap_err();
    assert!(!nowhere.leaves_open());
}
