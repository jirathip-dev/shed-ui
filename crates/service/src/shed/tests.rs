use std::io::{BufRead as _, BufReader, ErrorKind, Write as _};
use std::os::fd::AsFd as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread;
use std::time::Duration;

use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
use serde_json::{Value, json};
use shed_client::fake::World;
use shed_client::proto::{
    AcpSession, EventKind, EventsParams, Hello, Method, Request, Response, RunParams, SteerOutcome,
};
use shed_client::{Calls as _, Error, Streamed};
use shed_ui_core::call::StartThread;
use shed_ui_core::{Change, Kept, Reply, Status, Thread, ThreadCall};
use socket2::{Domain, SockAddr, Socket, Type};

use super::{Deadline, LIMIT, Shed, before_call, extra};
use crate::calls::{Pressed, never_went};
use crate::db::{Held, Record};
use crate::hub::{Live, Seat};
use crate::{Config, Hub};

const GUARD: Duration = Duration::from_millis(950);
const ID: &str = "working";

struct Peer {
    listener: UnixListener,
    hub: Arc<Hub>,
    _dir: tempfile::TempDir,
}

impl Peer {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let shed = path.join("s");
        let listener = UnixListener::bind(&shed).unwrap();
        let hub = Hub::open(Config {
            name: Some("Here".into()),
            home: path.to_owned(),
            data: path.join("data"),
            shed,
            gh: path.join("gh"),
            op: path.join("op"),
            ssh: path.join("ssh"),
            browser: None,
            bench: None,
            port: None,
            relay: None,
        })
        .unwrap();
        Self {
            listener,
            hub,
            _dir: dir,
        }
    }

    fn accept(&self) -> BufReader<UnixStream> {
        let fd = PollFd::new(self.listener.as_fd(), PollFlags::POLLIN);
        assert_eq!(poll(&mut [fd], PollTimeout::try_from(GUARD).unwrap()).unwrap(), 1);
        let (stream, _) = self.listener.accept().unwrap();
        stream.set_read_timeout(Some(GUARD)).unwrap();
        let mut reader = BufReader::new(stream);
        let request = read(&mut reader, Method::Hello);
        let hello: Hello = serde_json::from_value(request.params).unwrap();
        assert_eq!(hello.source(), "shed-ui");
        reader
    }

    fn opened(&self) -> BufReader<UnixStream> {
        let reader = self.accept();
        reply(&reader, 1.into(), json!(Hello::ours()));
        reader
    }

    fn no_more_calls(&self) {
        let fd = PollFd::new(self.listener.as_fd(), PollFlags::POLLIN);
        assert_eq!(poll(&mut [fd], PollTimeout::ZERO).unwrap(), 0);
    }

    fn working(&self) -> u64 {
        let thread = Thread {
            id: ID.into(),
            status: Status::Working,
            ..Thread::default()
        };
        let prompt = Held::of_person("second".into(), Vec::new());
        let key = prompt.first_key();
        let record = Record {
            thread,
            terminal: ID.into(),
            held: vec![prompt],
            ..Record::default()
        };
        let mut world = self.hub.world();
        world.threads.insert(ID.into(), Live::again(record));
        world.keep(ID, |_| {}).unwrap();
        key
    }

    fn gets(&self, count: usize, effort: Option<&str>) {
        let mut info = World::default()
            .run(RunParams {
                name: Some(ID.into()),
                ..RunParams::default()
            })
            .unwrap();
        let mut session = AcpSession {
            effort: effort.map(str::to_owned),
            ..AcpSession::default()
        };
        session.capabilities.steer = Some(true);
        info.session = Some(session);
        for _ in 0..count {
            let mut reader = self.opened();
            let get = read(&mut reader, Method::Get);
            reply(&reader, get.id.unwrap(), json!(info));
        }
    }

    fn hurry(&self, key: u64, answer: Answer) -> Result<(), crate::Error> {
        let call = ThreadCall::Hurry {
            thread: ID.into(),
            index: 0,
            key: Some(key),
        };
        thread::scope(|scope| {
            let (done, result) = channel();
            scope.spawn(move || done.send(self.hub.call(call, crate::auth::LOCAL).map(drop)).unwrap());
            self.gets(2, None);
            let mut reader = self.accept();
            if !matches!(answer, Answer::NoHello) {
                reply(&reader, 1.into(), json!(Hello::ours()));
                let send = read(&mut reader, Method::Send);
                assert!(send.params["text"].as_str().unwrap().contains("second"));
                if matches!(answer, Answer::Yes) {
                    reply(&reader, send.id.unwrap(), json!({}));
                }
            }
            result.recv_timeout(GUARD).unwrap()
        })
    }
}

#[derive(Clone, Copy)]
enum Answer {
    NoHello,
    NoReceipt,
    Yes,
}

fn read(reader: &mut BufReader<UnixStream>, method: Method) -> Request {
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let request: Request = serde_json::from_str(&line).unwrap();
    assert_eq!(request.method, method.name());
    request
}

fn reply(reader: &BufReader<UnixStream>, id: Value, value: Value) {
    let response = Response::ok(id, value);
    writeln!(reader.get_ref(), "{}", serde_json::to_string(&response).unwrap()).unwrap();
}

#[test]
fn a_silent_hello_ends_starting_and_keeps_the_first_message() {
    let peer = Peer::new();
    let start = StartThread {
        text: "first".into(),
        agent: "claude-acp".into(),
        ..StartThread::default()
    };
    let Reply::Thread { thread } = peer.hub.start_on(start, Seat::New).unwrap() else {
        panic!()
    };
    let mut reader = peer.accept();
    assert_eq!(reader.read_line(&mut String::new()).unwrap(), 0);
    let launching = Arc::clone(&peer.hub.world().live(&thread.id).unwrap().launching);
    let _finished = launching.lock().unwrap();
    let mut world = peer.hub.world();
    let record = &world.live(&thread.id).unwrap().record;
    assert_eq!(record.thread.status, Status::Failed);
    let why = record.thread.error.as_deref().unwrap();
    assert_eq!(why, "shed did not answer");
    assert_eq!(crate::health::plain(why), why);
    assert_eq!(record.queued(), ["first"]);
}

#[test]
fn a_full_waiting_line_ends_the_call_before_it_is_made() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s");
    let at = SockAddr::unix(&path).unwrap();
    let socket = || Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
    let listener = socket();
    listener.bind(&at).unwrap();
    listener.listen(1).unwrap();
    let mut waiting = Vec::new();
    let full = (0..64).any(|_| {
        let next = socket();
        next.set_nonblocking(true).unwrap();
        let refused = next.connect(&at).is_err();
        waiting.push(next);
        refused
    });
    assert!(full);
    let (done, result) = channel();
    thread::spawn(move || done.send(Shed::at(&path).hello()).unwrap());
    let Err(Error::Io { source, .. }) = result.recv_timeout(GUARD).unwrap() else {
        panic!("a call went through a full line");
    };
    assert!(before_call(&source));
}

#[test]
fn what_is_left_is_never_so_short_that_it_means_no_limit() {
    let mut deadline = Deadline::new(Duration::from_nanos(1));
    deadline.start += GUARD;
    assert_eq!(deadline.left().unwrap(), Duration::from_millis(1));
    let over = Deadline::new(Duration::ZERO).left().unwrap_err();
    assert_eq!(over.kind(), ErrorKind::TimedOut);
}

#[test]
fn a_message_that_never_passed_hello_can_be_sent_by_hand_on_the_same_thread() {
    let peer = Peer::new();
    let key = peer.working();
    assert_eq!(peer.hurry(key, Answer::NoHello).unwrap_err().0, "shed did not answer");
    assert_eq!(peer.hub.pressed(ID, key).unwrap(), Pressed::Back);
    assert_eq!(peer.hub.world().live(ID).unwrap().record.queued(), ["second"]);
    peer.hurry(key, Answer::Yes).unwrap();
    assert_eq!(peer.hub.pressed(ID, key).unwrap(), Pressed::Joined);
    assert!(peer.hub.world().live(ID).unwrap().record.joining[0].handed);
}

#[test]
fn a_missing_receipt_leaves_one_open_message_and_no_retry() {
    let peer = Peer::new();
    let key = peer.working();
    peer.hurry(key, Answer::NoReceipt).unwrap();
    peer.hub.send_left();
    assert_eq!(peer.hub.pressed(ID, key).unwrap(), Pressed::Unsure(key));
    let mut world = peer.hub.world();
    let live = world.live(ID).unwrap();
    assert_eq!(live.record.held.len(), 0);
    assert_eq!(live.record.joining.len(), 1);
    assert!(live.setting.try_lock().is_ok());
    let joined = EventKind::Steer {
        id: Some(crate::fold::steer_name(live.record.joining[0].item)),
        prompt: "second".into(),
        outcome: SteerOutcome::Joined,
        reason: None,
    };
    drop(world);
    peer.hub.take(ID, 1, &joined, false).unwrap();
    assert_eq!(peer.hub.world().live(ID).unwrap().record.joining.len(), 0);
    assert_eq!(peer.hub.pressed(ID, key).unwrap(), Pressed::Joined);
    peer.no_more_calls();
}

#[test]
fn a_kept_effort_survives_a_silent_second_get_and_precedes_the_waiting_message() {
    let peer = Peer::new();
    peer.working();
    let hub = &peer.hub;
    let change = Change::Effort { effort: "high".into() };
    hub.edit(ID, |r| {
        r.thread.status = Status::Idle;
        r.thread.cwd = hub.config.home.display().to_string();
        r.thread.effort = Some("low".into());
        r.thread.keep(Kept {
            change: change.clone(),
            ..Kept::default()
        });
        r.due = true;
    })
    .unwrap();
    thread::scope(|scope| {
        let attempt = scope.spawn(|| hub.make_kept(ID));
        peer.gets(1, Some("low"));
        let mut silent = peer.opened();
        read(&mut silent, Method::Get);
        assert_eq!(silent.read_line(&mut String::new()).unwrap(), 0);
        attempt.join().unwrap();
        peer.no_more_calls();
        {
            let mut world = hub.world();
            assert!(world.stays(ID));
            let live = world.live(ID).unwrap();
            assert!(live.tried.is_some());
            assert_eq!(live.record.thread.kept[0].change, change);
            assert_eq!(live.record.thread.effort.as_deref(), Some("low"));
            assert_eq!(live.record.queued(), ["second"]);
        }
        let retry = scope.spawn(|| hub.send_due(ID));
        peer.gets(2, Some("low"));
        let mut settings = peer.opened();
        let set = read(&mut settings, Method::Set);
        assert_eq!(set.params["effort"], "high");
        peer.no_more_calls();
        reply(&settings, set.id.unwrap(), json!("live"));
        assert!(retry.join().unwrap().unwrap());
        peer.gets(2, Some("high"));
        let mut agent = peer.opened();
        let send = read(&mut agent, Method::Send);
        assert!(send.params["text"].as_str().unwrap().contains("second"));
        assert_eq!(hub.world().thread(ID).unwrap().effort.as_deref(), Some("high"));
        reply(&agent, send.id.unwrap(), json!({}));
    });
    let launching = Arc::clone(&hub.world().live(ID).unwrap().launching);
    let _finished = launching.lock().unwrap();
    let mut world = hub.world();
    let record = &world.live(ID).unwrap().record;
    assert_eq!(record.thread.kept.len(), 0);
    assert_eq!(record.held.len(), 0);
    assert!(record.out.as_ref().unwrap().handed);
    peer.no_more_calls();
}

#[test]
fn a_full_socket_stops_the_write_and_the_next_call_dials_again() {
    let peer = Peer::new();
    let shed = peer.hub.shed().timeout(Some(LIMIT * 3));
    let params = json!({"text": "x".repeat(2 << 20), "draft_wait": 5});
    thread::scope(|scope| {
        let (done, result) = channel();
        let client = &shed;
        scope.spawn(move || done.send(client.call_raw(Method::Send, params)).unwrap());
        let mut stuck = peer.opened();
        let error = result.recv_timeout(GUARD).unwrap().unwrap_err();
        assert!(!never_went(&error));
        assert_eq!(crate::Error::from(error).0, "shed did not answer");
        let mut prefix = Vec::new();
        stuck.read_until(b'\n', &mut prefix).unwrap();
        assert_ne!(prefix.len(), 0);
        assert!(!prefix.ends_with(b"\n"));
        let next = scope.spawn(|| shed.hello());
        let _fresh = peer.opened();
        assert!(next.join().unwrap().is_ok());
    });
}

fn quiet() {
    let (_keep, wait) = channel::<()>();
    assert_eq!(wait.recv_timeout(LIMIT * 2), Err(RecvTimeoutError::Timeout));
}

#[test]
fn the_server_has_its_own_wait_in_addition_to_the_call_limit() {
    let peer = Peer::new();
    let shed = peer.hub.shed();
    thread::scope(|scope| {
        let call = scope.spawn(|| shed.call_raw(Method::Wait, json!({"timeout": 0.6})));
        let mut reader = peer.opened();
        let wait = read(&mut reader, Method::Wait);
        quiet();
        reply(&reader, wait.id.unwrap(), json!("done"));
        assert_eq!(call.join().unwrap().unwrap(), "done");
    });
    assert_eq!(
        extra(Method::Exec, &json!({"timeout": 3, "slot": {"wait_s": 4}})),
        Duration::from_secs(7)
    );
    assert_eq!(extra(Method::Send, &json!({"draft_wait": 5})), Duration::from_secs(5));
    assert_eq!(extra(Method::Handover, &json!({})), Duration::from_secs(10));
}

#[test]
fn an_open_event_stream_can_be_quiet_and_then_tick() {
    let peer = Peer::new();
    thread::scope(|scope| {
        let call = scope.spawn(|| peer.hub.shed().timeout(None).events(&EventsParams::default()));
        let mut reader = peer.opened();
        let events = read(&mut reader, Method::Events);
        reply(&reader, events.id.unwrap(), json!({}));
        let mut stream = call.join().unwrap().unwrap();
        let first = scope.spawn(move || (stream.next(), stream));
        quiet();
        writeln!(reader.get_ref(), "{}", json!({"method":"reset","params":{"seq":42}})).unwrap();
        let (item, stream) = first.join().unwrap();
        assert!(matches!(item, Some(Streamed::Reset(42))));
        assert!(matches!(stream.tick(LIMIT).next(), Some(Streamed::Quiet)));
    });
}

#[test]
fn watching_waits_only_so_long_for_the_opening_answer() {
    let peer = Peer::new();
    thread::scope(|scope| {
        let call = scope.spawn(|| peer.hub.shed().timeout(None).watch(ID, None));
        let mut reader = peer.opened();
        read(&mut reader, Method::ScreenWatch);
        assert_eq!(reader.read_line(&mut String::new()).unwrap(), 0);
        let Err(error) = call.join().unwrap() else { panic!() };
        assert_eq!(crate::Error::from(error).0, "shed did not answer");
    });
}

#[test]
fn attach_keeps_buffered_output_and_leaves_both_halves_blocking() {
    let peer = Peer::new();
    thread::scope(|scope| {
        let call = scope.spawn(|| peer.hub.shed().attach(ID));
        let mut reader = peer.opened();
        let attach = read(&mut reader, Method::Attach);
        let answer = Response::ok(attach.id.unwrap(), json!({}));
        writeln!(reader.get_ref(), "{}\nready", serde_json::to_string(&answer).unwrap()).unwrap();
        let (mut output, input) = call.join().unwrap().unwrap();
        drop(reader);
        assert_eq!(input.write_timeout().unwrap(), None);
        assert_eq!(output.get_ref().read_timeout().unwrap(), None);
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        assert_eq!(line, "ready\n");
    });
}
