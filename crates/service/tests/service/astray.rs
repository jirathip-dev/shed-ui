use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::answers::Answer::{Done, Nothing, Refused};
use crate::computers::link_at;
use crate::late::{end, fate, heard, is, steer_id, steers};
use crate::leaving::{both, done};
use crate::queue::send;
use crate::rig::{Rig, kept, plain, rig, rows, serve, texts, until};
use crate::spreading::asked;
use crate::stops::asks;
use crate::turns::sent;
use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{Command, Outcome, Status, ThreadCall};

#[derive(Clone, Copy, PartialEq)]
pub enum Fate {
    Lose,
    LoseAnswer,
    Refuse,
}

#[derive(Default)]
pub struct Road {
    pub to: Mutex<String>,
    pub shut: AtomicBool,
    fates: Mutex<Vec<(&'static str, Fate)>>,
    lost: Mutex<Vec<Vec<u8>>>,
    pub old: AtomicBool,
    pub gate: Mutex<()>,
    pub waits: AtomicBool,
    pub answered: AtomicBool,
    pub only_first: AtomicBool,
}

fn without(bytes: &[u8], word: &str) -> Vec<u8> {
    let (mut out, word) = (bytes.to_vec(), word.as_bytes());
    while let Some(at) = out.windows(word.len()).position(|w| w == word) {
        out[at + 1] = b'_';
    }
    out
}

fn request(from: &mut TcpStream) -> Vec<u8> {
    let (mut all, mut part) = (Vec::new(), vec![0; 64 << 10]);
    loop {
        let count = from.read(&mut part).unwrap_or(0);
        all.extend(&part[..count]);
        let end = all.windows(4).position(|w| w == b"\r\n\r\n");
        let head = String::from_utf8_lossy(&all[..end.unwrap_or(0)]).to_lowercase();
        let size = head.lines().find_map(|l| l.strip_prefix("content-length: "));
        let size: usize = size.map_or(0, |s| s.trim().parse().unwrap());
        if count == 0 || end.is_some_and(|end| all.len() >= end + 4 + size) {
            return all;
        }
    }
}

impl Road {
    fn wait(&self, answer: Option<&TcpStream>) {
        if self.answered.load(Ordering::SeqCst) != answer.is_some() {
            return;
        }
        if self.only_first.load(Ordering::SeqCst) && self.waits.load(Ordering::SeqCst) {
            return;
        }
        answer.map(|far| far.peek(&mut [0]).unwrap());
        self.waits.store(true, Ordering::SeqCst);
        drop(self.gate.lock().unwrap());
    }

    fn carry(&self, mut near: TcpStream) {
        let asked = request(&mut near);
        let to = self.to.lock().unwrap().clone();
        self.wait(None);
        if self.shut.load(Ordering::SeqCst) {
            return;
        }
        let path = String::from_utf8_lossy(&asked[..asked.len().min(80)]).into_owned();
        let fate = {
            let mut fates = self.fates.lock().unwrap();
            let body = String::from_utf8_lossy(&asked);
            let said = |p: &str| !p.starts_with('/') && body.contains(p);
            let at = fates.iter().position(|(p, _)| {
                said(p) || path.starts_with(&format!("POST {p} ")) || path.starts_with(&format!("POST {p}/"))
            });
            at.map(|at| fates.remove(at).1)
        };
        if fate == Some(Fate::Lose) {
            self.lost.lock().unwrap().push(asked);
            return;
        }
        if fate == Some(Fate::Refuse) {
            let no =
                "HTTP/1.1 422 Unprocessable Entity\r\ncontent-length: 16\r\nconnection: close\r\n\r\nThe disk is full";
            near.write_all(no.as_bytes()).unwrap();
            return;
        }
        let mut far = TcpStream::connect(to).unwrap();
        if self.old.load(Ordering::SeqCst) {
            let newer = ["helpers", "list", "bring/asking"];
            if newer.iter().any(|p| path.starts_with(&format!("POST /outside/{p} "))) {
                near.write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                    .unwrap();
                return;
            }
            let (line, rest) = asked.split_at(asked.windows(2).position(|w| w == b"\r\n").unwrap());
            let last = [line, b"\r\nconnection: close", &without(rest, "once")].concat();
            far.write_all(&last).unwrap();
            let mut answer = Vec::new();
            far.read_to_end(&mut answer).unwrap();
            let newer = ["\"disk\":", "\"ours\":", "repeats", "turn\":", "\"read\":", "\"last\":"];
            let answer = newer.iter().fold(answer, |a, word| without(&a, word));
            near.write_all(&answer).unwrap();
            return;
        }
        far.write_all(&asked).unwrap();
        if fate == Some(Fate::LoseAnswer) {
            far.read_exact(&mut [0]).unwrap();
            return;
        }
        self.wait(Some(&far));
        let (mut up, mut on) = (near.try_clone().unwrap(), far.try_clone().unwrap());
        std::thread::spawn(move || {
            std::io::copy(&mut up, &mut on).ok();
            on.shutdown(Shutdown::Write).ok();
        });
        std::io::copy(&mut far, &mut near).ok();
        near.shutdown(Shutdown::Both).ok();
    }

    pub fn to(there: &Rig) -> (Arc<Self>, String) {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", door.local_addr().unwrap());
        let road = Arc::new(Self::default());
        road.leads_to(&there.url);
        let own = Arc::clone(&road);
        std::thread::spawn(move || {
            for near in door.incoming().flatten() {
                let road = Arc::clone(&own);
                std::thread::spawn(move || road.carry(near));
            }
        });
        (road, url)
    }

    pub fn leads_to(&self, url: &str) {
        url.strip_prefix("http://")
            .unwrap()
            .clone_into(&mut self.to.lock().unwrap());
    }

    pub fn next(&self, path: &'static str, fate: Fate) {
        self.fates.lock().unwrap().push((path, fate));
    }
}

struct Trip {
    here: Rig,
    there: Rig,
    road: Arc<Road>,
    far: String,
    id: String,
}

fn ready() -> Trip {
    let (here, there) = (rig(), rig());
    let (project, _) = both(&here, &there);
    let (road, url) = Road::to(&there);
    let far = link_at(&here, &there, &url, "full");
    let id = here.start(&project, true).id;
    until("the first prompt", || (here.prompts().len() == 1).then_some(()));
    here.finish(&id, "Fix the login page", "I changed the form");
    Trip {
        here,
        there,
        road,
        far,
        id,
    }
}

impl Trip {
    fn go(&self) -> Outcome {
        let args = [("thread", self.id.as_str()), ("computer", &self.far)];
        self.here.act("move.to", &args).unwrap()
    }

    fn wait_with(&self, next: &str) {
        let args = [("thread", self.id.as_str()), ("computer", &self.far), ("next", next)];
        self.here.act("move.later", &args).unwrap();
    }

    fn asks(&self, text: &str) {
        let (rig, before) = (&self.here, self.here.prompts().len());
        rig.call(ThreadCall::Send {
            thread: self.id.clone(),
            text: text.into(),
            files: Vec::new(),
            now: false,
        });
        let sent = until("the prompt", || rig.prompts().get(before).cloned());
        assert!(plain(&sent).ends_with(text), "{sent}");
        rig.finish(&self.id, &plain(&sent), "Done");
        rig.hub.send_left();
        assert_eq!(rig.prompts().len(), before + 1);
        assert_eq!(
            rig.hub.world().live(&self.id).unwrap().record.queued(),
            ["Run the slow tests"]
        );
    }

    fn arrived(&self) -> Vec<String> {
        self.there.hub.snapshot().threads.into_iter().map(|t| t.id).collect()
    }
}

fn done_with(rig: &Rig, id: &str, prompt: &str) {
    rig.turn(id, prompt, "Done");
    done(rig, id);
}

fn much_later() -> u64 {
    shed_ui_service::now() + 3_600
}

#[test]
fn a_thread_whose_answer_was_lost_is_there_once() {
    let trip = ready();
    trip.road.next("/outside/bring", Fate::LoseAnswer);
    let place = trip.go().place.unwrap();
    let new = trip.arrived();
    assert_eq!((new.len(), place), (1, format!("far/{}/{}", trip.far, new[0])));
    done(&trip.there, &new[0]);
    let said = texts(&trip.there.detail(&new[0]));
    assert_eq!(said[..2], ["Fix the login page", "I changed the form"]);
}

#[test]
fn what_the_agent_goes_on_with_is_said_once_although_the_answer_was_lost() {
    let trip = ready();
    trip.road.next("/outside/bring", Fate::LoseAnswer);
    trip.wait_with("Run the slow tests");
    trip.here.hub.mind_moves();
    let new = trip.arrived();
    assert_eq!(new.len(), 1);
    until("the prompt", || (trip.there.prompts().len() == 1).then_some(()));
    trip.here.hub.mind_moves();
    trip.here.hub.follow_moves(much_later());
    trip.there.hub.send_left();
    let sent = trip.there.prompts();
    assert!(plain(&sent[0]).ends_with("Run the slow tests"), "{sent:?}");
    done_with(&trip.there, &new[0], &plain(&sent[0]));
    assert_eq!((trip.there.prompts().len(), trip.arrived()), (1, new));
    let said = texts(&trip.here.detail(&trip.id));
    assert!(!said.iter().any(|t| t.contains("did not move")), "{said:?}");
}

#[test]
fn a_planned_move_waits_until_a_message_for_the_last_turn_is_settled() {
    let trip = ready();
    let (rig, id) = (&trip.here, &trip.id);
    send(rig, id, "Look again", false);
    until("the prompt", || (sent(rig, "Look again") == 1).then_some(()));
    let prompt = plain(rig.prompts().last().unwrap());
    rig.emit(id, json!({"event": "turn", "prompt": prompt, "agent": []}));
    is(rig, id, Status::Working);
    steers(rig, id);
    rig.shed.answer(Method::Send, json!({}));
    send(rig, id, "Use the new form", true);
    let steer = steer_id(rig, "Use the new form");
    trip.wait_with("Run the slow tests");
    let before = heard(rig, id);
    end(rig, id);
    until("the end", || (heard(rig, id) > before).then_some(()));
    rig.hub.mind_moves();
    assert_eq!(trip.arrived(), [""; 0]);
    assert!(rig.hub.world().live(id).unwrap().record.going.is_some());
    fate(rig, id, &steer, "joined");
    rig.hub.mind_moves();
    assert_eq!(trip.arrived().len(), 1);
    rig.hub.mind_moves();
    assert_eq!(trip.arrived().len(), 1);
    let said = texts(&rig.detail(id));
    assert!(!said.iter().any(|t| t.contains("still wait here")), "{said:?}");
}

#[test]
fn a_stop_without_an_answer_is_settled_when_a_thread_that_arrives_is_ready() {
    let trip = ready();
    let copy = trip.there.hub.snapshot().projects[0].id.clone();
    let door = crate::helped::slow_file(&trip.there.dir.path().join("door"));
    let setup = format!("cat '{}'", door.display());
    trip.there
        .act("project.setup", &[("id", &copy), ("setup", &setup)])
        .unwrap();
    trip.wait_with("Run the slow tests");
    let new = std::thread::scope(|scope| {
        scope.spawn(|| trip.here.hub.mind_moves());
        crate::helped::while_read(&door, || {
            let new = until("the thread", || trip.arrived().first().cloned());
            let mut world = trip.there.hub.world();
            let record = &mut world.live(&new).unwrap().record;
            record.asked.resize_with(1, Default::default);
            new
        })
    });
    is(&trip.there, &new, Status::Idle);
    let record = trip.there.hub.world().live(&new).unwrap().record.clone();
    assert_eq!(
        (record.queued(), record.asked),
        (vec!["Run the slow tests".into()], vec![])
    );
    trip.there.hub.send_left();
    assert_eq!(trip.there.prompts(), [""; 0]);
    trip.there.call(ThreadCall::Resume { thread: new });
    until("the prompt", || (trip.there.prompts().len() == 1).then_some(()));
}

#[test]
fn a_thread_that_arrived_and_was_deleted_there_does_not_come_back_here() {
    let trip = ready();
    trip.road.next("/outside/bring", Fate::LoseAnswer);
    trip.road.next("/outside/brought", Fate::Lose);
    trip.go();
    let new = trip.arrived().remove(0);
    done(&trip.there, &new);
    trip.there.hub.delete_thread(&new, false).unwrap();
    trip.here.hub.follow_moves(much_later());
    let left = trip.here.hub.world().thread(&trip.id).unwrap().clone();
    assert_eq!(left.moved.unwrap().place, format!("far/{}/{new}", trip.far));
}

#[test]
fn a_move_nobody_confirmed_is_settled_later_also_after_a_new_start() {
    let trip = ready();
    trip.road.next("/outside/bring", Fate::LoseAnswer);
    trip.road.next("/outside/brought", Fate::Lose);
    let said = trip.go().text.unwrap();
    assert!(said.contains("did not say yet whether the thread arrived"), "{said}");
    let new = trip.arrived();
    assert_eq!(new.len(), 1);
    let page = trip.here.page(&format!("move/{}", trip.id));
    assert!(rows(&page)[0].title.starts_with("On its way to "));

    let (hub, ..) = serve(&trip.here.shed, &kept(&trip.here));
    for hub in [&hub, &trip.here.hub] {
        hub.follow_moves(much_later());
        let left = hub.snapshot().threads.into_iter().find(|t| t.id == trip.id).unwrap();
        assert_eq!(left.moved.unwrap().place, format!("far/{}/{}", trip.far, new[0]));
        assert!(left.settled);
    }
    assert_eq!(trip.arrived(), new);
}

#[test]
fn a_move_that_never_arrived_goes_on_here_and_is_refused_when_it_comes_late() {
    let trip = ready();
    trip.road.next("/outside/bring", Fate::Lose);
    trip.road.next("/outside/brought", Fate::Lose);
    trip.go();
    trip.here.hub.follow_moves(much_later());
    let stays = until("the thread", || {
        let store = trip.here.session.store();
        store.thread(&trip.id).filter(|t| t.moved.is_none()).cloned()
    });
    assert_eq!(
        (stays.status, stays.settled),
        (Status::Idle, false),
        "{:?}",
        stays.error
    );
    until("the note", || {
        let said = texts(&trip.here.detail(&trip.id));
        said.last()?.starts_with("This thread did not arrive on ").then_some(())
    });
    let late = trip.road.lost.lock().unwrap().remove(0);
    let mut far = TcpStream::connect(trip.there.url.strip_prefix("http://").unwrap()).unwrap();
    far.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    far.write_all(&late).unwrap();
    let answer = request(&mut far);
    let answer = String::from_utf8_lossy(&answer);
    assert!(answer.contains("given up before it arrived"), "{answer}");
    assert_eq!(trip.arrived(), [""; 0]);
    trip.here.call(ThreadCall::Send {
        thread: trip.id.clone(),
        text: "More".into(),
        files: Vec::new(),
        now: false,
    });
    let sent = until("the prompt", || {
        trip.here.prompts().into_iter().find(|p| plain(p).ends_with("More"))
    });
    trip.here.finish(&trip.id, &plain(&sent), "Done");
    assert!(Path::new(&stays.cwd).is_dir());
}

fn refused(old: bool, why: &str) {
    let trip = ready();
    trip.road.old.store(old, Ordering::SeqCst);
    if !old {
        trip.road.next("/outside/bring", Fate::Refuse);
    }
    trip.wait_with("Run the slow tests");
    trip.here.hub.mind_moves();
    let stays = trip.here.hub.world().live(&trip.id).unwrap().record.clone();
    assert!(stays.thread.moved.is_none() && stays.going.is_none() && stays.way.is_none());
    assert_eq!(stays.queued(), ["Run the slow tests"]);
    until("the note", || {
        let said = texts(&trip.here.detail(&trip.id));
        said.last()?.contains(why).then_some(())
    });
    trip.here.hub.mind_moves();
    trip.here.hub.send_left();
    assert_eq!((trip.arrived(), trip.here.prompts().len()), (vec![], 1));
    trip.asks("And the hall");
    trip.here.call(ThreadCall::Resume {
        thread: trip.id.clone(),
    });
    until("the prompt", || (trip.here.prompts().len() == 3).then_some(()));
}

#[test]
fn a_waiting_move_that_was_refused_says_so_and_keeps_what_the_agent_was_to_do() {
    refused(false, "The disk is full");
    refused(true, "has an older shed-ui");
}

#[test]
fn a_planned_move_waits_until_a_stop_is_settled_and_stays_when_it_was_taken() {
    for answer in [Refused, Done, Nothing] {
        let trip = ready();
        let hub = &trip.here.hub;
        trip.wait_with("Run the slow tests");
        let record = || hub.world().live(&trip.id).unwrap().record.clone();
        asks(&trip.here, &trip.id, false, answer, || {
            hub.mind_moves();
            assert!(
                record().going.is_some() && record().thread.moved.is_none(),
                "{answer:?}"
            );
        });
        trip.here.shed.handle(Method::Kill, |w, p| {
            w.exit(p["name"].as_str().unwrap(), 143).map(|t| json!(t))
        });
        hub.mind_moves();
        let goes = answer == Refused;
        assert_eq!(
            (trip.arrived().len(), record().thread.moved.is_some()),
            (usize::from(goes), goes)
        );
        if !goes {
            assert_eq!(
                (record().going, record().queued()),
                (None, vec!["Run the slow tests".into()])
            );
            until("the note", || {
                let said = texts(&trip.here.detail(&trip.id));
                said.last()?.contains("You stopped its agent").then_some(())
            });
            until("its words", || {
                (trip.here.detail(&trip.id).queued == ["Run the slow tests"]).then_some(())
            });
        }
    }
}

#[test]
fn a_message_that_comes_by_itself_takes_nothing_from_a_planned_move() {
    for answer in [Refused, Done] {
        let trip = ready();
        let hub = &trip.here.hub;
        trip.wait_with("Run the slow tests");
        let record = || hub.world().live(&trip.id).unwrap().record.clone();
        asks(&trip.here, &trip.id, false, answer, || {
            hub.send_itself(&trip.id, "Look for news").unwrap();
            assert!(record().going.is_some(), "{answer:?}");
        });
        trip.here.shed.handle(Method::Kill, |w, p| {
            w.exit(p["name"].as_str().unwrap(), 143).map(|t| json!(t))
        });
        if answer == Done {
            hub.mind_moves();
            let stays = record();
            assert_eq!((stays.going.clone(), stays.first_free()), (None, None));
            assert_eq!(stays.queued(), ["Look for news", "Run the slow tests"]);
            until("the note", || {
                let said = texts(&trip.here.detail(&trip.id));
                said.last()?.contains("You stopped its agent").then_some(())
            });
            continue;
        }
        until("the news", || (sent(&trip.here, "Look for news") == 1).then_some(()));
        hub.mind_moves();
        done_with(&trip.here, &trip.id, "Look for news");
        hub.mind_moves();
        assert_eq!(trip.arrived().len(), 1);
        until("the prompt", || {
            (sent(&trip.there, "Run the slow tests") == 1).then_some(())
        });
    }
}

#[test]
fn a_message_of_the_person_into_the_turn_keeps_the_thread_here() {
    let trip = ready();
    let (rig, id) = (&trip.here, &trip.id);
    send(rig, id, "And the hall", false);
    until("the prompt", || (sent(rig, "And the hall") == 1).then_some(()));
    rig.emit(id, json!({"event": "turn", "prompt": "And the hall", "agent": []}));
    is(rig, id, Status::Working);
    steers(rig, id);
    trip.wait_with("Run the slow tests");
    rig.shed.answer(Method::Send, json!({}));
    send(rig, id, "Stay a while", true);
    assert_eq!(rig.hub.world().live(id).unwrap().record.going, None);
    end(rig, id);
    fate(rig, id, &steer_id(rig, "Stay a while"), "joined");
    is(rig, id, Status::Idle);
    rig.hub.mind_moves();
    assert_eq!(trip.arrived(), [""; 0]);
}

#[test]
fn a_planned_move_waits_for_a_message_that_is_about_to_go() {
    let trip = ready();
    let hub = &trip.here.hub;
    trip.wait_with("Run the slow tests");
    let record = || hub.world().live(&trip.id).unwrap().record.clone();
    let mut planned = false;
    asks(&trip.here, &trip.id, false, Refused, || {
        hub.send_itself(&trip.id, "Look for news").unwrap();
        hub.edit(&trip.id, |r| r.asked.clear()).unwrap();
        hub.mind_moves();
        planned = record().going.is_some();
    });
    assert!(planned);
    until("the news", || (sent(&trip.here, "Look for news") == 1).then_some(()));
}

#[test]
fn what_comes_back_by_hand_is_shown_to_every_app_and_waits_for_the_person() {
    let trip = ready();
    trip.road.next("/outside/bring", Fate::Lose);
    trip.road.next("/outside/brought", Fate::Lose);
    trip.wait_with("Run the slow tests");
    trip.here.hub.mind_moves();
    trip.here.act("move.back", &[("thread", &trip.id)]).unwrap();
    until("the queue", || {
        (trip.here.detail(&trip.id).queued == ["Run the slow tests"]).then_some(())
    });
    trip.asks("And the hall");
}

#[test]
fn a_thread_that_did_not_arrive_whole_does_not_go_on_after_a_restart() {
    let trip = ready();
    let disk = trip.there.refuse("INSERT ON kv WHEN NEW.key = 'moves received'");
    disk.execute_batch(
        "CREATE TRIGGER stays BEFORE DELETE ON threads BEGIN SELECT RAISE(ABORT, 'the disk is full'); END",
    )
    .unwrap();
    trip.wait_with("Run the slow tests");
    trip.here.hub.mind_moves();
    let new = trip.arrived();
    assert_eq!(new.len(), 1);
    let (hub, ..) = serve(&trip.there.shed, &kept(&trip.there));
    let record = hub.world().live(&new[0]).unwrap().record.clone();
    assert_eq!((record.thread.status, record.queued()), (Status::Failed, vec![]));
    hub.send_left();
    assert_eq!(trip.there.prompts(), [""; 0]);
}

#[test]
fn an_older_computer_is_not_asked_twice_to_start_the_same() {
    let (here, there) = (rig(), rig());
    let (project, _) = both(&here, &there);
    let (road, url) = Road::to(&there);
    let far = link_at(&here, &there, &url, "full");
    road.old.store(true, Ordering::SeqCst);
    let start = || {
        here.hub.world().db.remove("heard once").unwrap();
        let command: Command = ThreadCall::Start(asked(&project, &far)).into();
        here.hub.call_once(command, "phone", "1")
    };
    start().unwrap();
    until("the prompt", || (there.prompts().len() == 1).then_some(()));
    for old in [true, false] {
        road.old.store(old, Ordering::SeqCst);
        let no = start().unwrap_err().0;
        assert!(no.contains("cannot say whether this started there"), "{no}");
    }
    assert_eq!((there.hub.snapshot().threads.len(), there.prompts().len()), (1, 1));
}
