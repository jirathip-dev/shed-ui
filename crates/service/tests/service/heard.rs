use std::sync::Arc;

use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::{Approval, Body, Item, Status};
use shed_ui_service::{Hub, now};

use crate::answers::{Answer, at_once, error};
use crate::control::{LATE, control, done, fails, forgets, of};
use crate::late::handed;
use crate::rig::{Rig, allow, kept, plain, rig, serve, until};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    Due,
    Under,
    Delivered,
    Refused,
    Silent(bool),
    Again(bool),
}
use Way::{Again, Delivered, Due, Refused, Silent, Under};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Meanwhile {
    Over,
    New,
    Changed,
    Writes,
    Stop,
}
use Meanwhile::{Changed, New, Over, Stop, Writes};

pub fn sent(rig: &Rig) -> Vec<(String, String)> {
    let seen = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Send);
    let text = |p: &Value| plain(p["text"].as_str().unwrap());
    let all = seen.map(|(_, p)| {
        (
            p["name"].as_str().unwrap().trim_start_matches("ui-").to_owned(),
            text(&p),
        )
    });
    all.filter(|(_, text)| text.contains("News of the threads:")).collect()
}

fn news(text: &str) -> &str {
    let text = text.split_once("News of the threads:").unwrap().1;
    text.split_once("\n\n").map_or(text, |(news, _)| news)
}

fn busy(hub: &Hub, id: &str) -> bool {
    hub.world().thread(id).unwrap().status.busy()
}

fn answers(rig: &Rig, hub: &Hub, (id, text): &(String, String)) {
    until("the handover", || {
        let mut world = hub.world();
        let record = &world.live(id).unwrap().record;
        let there = record.out.as_ref().is_none_or(|o| o.handed) && record.thread.status != Status::Failed;
        there.then_some(())
    });
    rig.emit(id, json!({"event": "turn", "prompt": text, "agent": []}));
    rig.emit(id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    until("the end", || (!busy(hub, id)).then_some(()));
}

pub fn tells(rig: &Rig, hub: &Arc<Hub>, id: &str, at: u64) {
    let before = sent(rig).len();
    hub.mind_control(at);
    if busy(hub, id) {
        let new = until("the message", || sent(rig).get(before).cloned());
        answers(rig, hub, &new);
    }
}

type Service = (Arc<Hub>, String, shed_ui_client::Session, tokio::runtime::Runtime);

fn on_its_way(rig: &Rig, id: &str, way: Way) -> Option<Service> {
    if matches!(way, Under | Again(_)) {
        rig.shed.hold(Method::Send, None);
    }
    match way {
        Refused => rig.shed.fail(Method::Send, error(Answer::Refused)),
        Silent(_) => rig.shed.hang_up(Method::Send),
        _ => {}
    }
    if way == Due {
        return None;
    }
    rig.hub.mind_control(now() + LATE);
    let first = until("the first message", || sent(rig).first().cloned());
    let again = matches!(way, Again(_)).then(|| {
        let service = serve(&rig.shed, &kept(rig));
        rig.shed.release(Method::Send, None);
        service
    });
    let hub = again.as_ref().map_or(&rig.hub, |s| &s.0);
    if matches!(way, Refused | Silent(_)) {
        until("the failure", || (of(rig, id).status == Status::Failed).then_some(()));
        rig.shed.answer(Method::Send, json!({}));
    }
    if matches!(way, Delivered) {
        answers(rig, hub, &first);
    }
    if matches!(way, Silent(true) | Again(true)) {
        rig.emit(id, json!({"event": "turn", "prompt": first.1, "agent": []}));
        until("the turn", || {
            (hub.world().thread(id).unwrap().status == Status::Working).then_some(())
        });
        rig.emit(id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
        until("the end", || (!busy(hub, id)).then_some(()));
        let is_news = |i: &&Item| matches!(&i.body, Body::User { text, .. } if text.contains("News of the threads:"));
        let shown = hub.world().fold(id).unwrap().items.iter().filter(is_news).count();
        assert_eq!(shown, 1, "{way:?}");
    }
    again
}

fn wanted(way: Way, meanwhile: Meanwhile) -> (usize, usize) {
    let has = matches!(way, Delivered | Silent(true) | Again(true));
    match meanwhile {
        Changed if way == Under => (1, 1),
        Changed if !has => (0, 1),
        Stop if way == Under => (2, 0),
        _ => (1, 0),
    }
}

fn stays_away(rig: &Rig, hub: &Arc<Hub>, id: &str, (at, way): (u64, Way)) {
    hub.control_waits(id, at);
    let before = sent(rig).len();
    hub.mind_control(at);
    assert_eq!((sent(rig).len(), busy(hub, id)), (before, way == Under), "{way:?}");
}

fn lets_go(rig: &Rig, id: &str, meanwhile: Meanwhile) {
    rig.shed.release(Method::Send, None);
    if meanwhile == Stop {
        until("the stop", || (!busy(&rig.hub, id)).then_some(()));
    } else {
        answers(rig, &rig.hub, &sent(rig)[0]);
    }
}

fn check((way, meanwhile): (Way, Meanwhile)) {
    let told = format!("{way:?}, {meanwhile:?}");
    let rig = rig();
    let next = done(&rig);
    let id = control(&rig);
    let (one, two) = (done(&rig), done(&rig));
    forgets(&rig);
    fails(&rig, &one);
    let again = on_its_way(&rig, &id, way);
    let hub = again.as_ref().map_or(&rig.hub, |s| &s.0);
    let mut charge = id.clone();
    let mut at = now() + 2 * LATE;
    match meanwhile {
        Over => drop(hub.edit(&one, |r| r.thread.status = Status::Working).unwrap()),
        New => drop(hub.edit(&two, |r| r.thread.status = Status::Failed).unwrap()),
        Changed => {
            hub.set_control(&next, &id).unwrap();
            charge.clone_from(&next);
        }
        Writes => stays_away(&rig, hub, &id, (at, way)),
        Stop => {
            hub.stop(&id).ok();
        }
    }
    if way == Under {
        lets_go(&rig, &id, meanwhile);
    }
    for _ in 0..3 {
        at += LATE;
        tells(&rig, hub, &charge, at);
    }
    let lost = usize::from(matches!(way, Refused | Silent(false) | Again(false)));
    let all: Vec<(String, String)> = sent(&rig).split_off(lost);
    let gets = |to: &String, of: &String| {
        all.iter()
            .filter(|(id, text)| id == to && news(text).contains(of))
            .count()
    };
    assert_eq!(
        (gets(&id, &one), gets(&next, &one)),
        wanted(way, meanwhile),
        "{told}: {all:?}"
    );
    assert_eq!(gets(&charge, &two), usize::from(meanwhile == New), "{told}: {all:?}");
    let over = meanwhile == Over && matches!(way, Due | Refused | Silent(false) | Again(false));
    let first = all.iter().find(|(_, text)| news(text).contains(&one)).unwrap();
    assert_eq!(
        first.1.contains("failed, but that is over: The disk is full"),
        over,
        "{told}: {all:?}"
    );
    if way == Due && meanwhile == New {
        assert_eq!(all.len(), 1, "both come in one message");
    }
}

fn each(ways: &[Way]) {
    let all = [Over, New, Changed, Writes, Stop];
    let cases: Vec<(Way, Meanwhile)> = ways.iter().flat_map(|w| all.map(|m| (*w, m))).collect();
    at_once(&cases, check);
}

#[test]
fn news_that_is_due_or_under_way_is_told_whatever_happens_meanwhile() {
    each(&[Due, Under]);
}

#[test]
fn news_that_arrived_is_not_told_again() {
    each(&[Delivered, Silent(true)]);
}

#[test]
fn news_that_shed_did_not_take_or_answer_for_stays_on_the_list() {
    each(&[Refused, Silent(false)]);
}

#[test]
fn news_outlives_a_start_of_the_service_and_is_told_once() {
    each(&[Again(true), Again(false)]);
}

#[test]
fn a_long_list_comes_in_several_messages_and_nothing_of_it_is_dropped() {
    let rig = rig();
    let id = control(&rig);
    let one = done(&rig);
    forgets(&rig);
    for n in 0..25 {
        for status in [Status::Failed, Status::Working] {
            let why = format!("Reason {n:02}");
            rig.hub
                .edit(&one, |r| (r.thread.status, r.thread.error) = (status, Some(why)))
                .unwrap();
        }
    }
    let counts = [1, 2].map(|turn| {
        tells(&rig, &rig.hub, &id, now() + turn * LATE);
        let all = sent(&rig);
        assert_eq!(all.len(), usize::try_from(turn).unwrap());
        news(&all.last().unwrap().1).matches("Reason").count()
    });
    assert_eq!(counts, [20, 5]);
    let all: String = sent(&rig).iter().map(|(_, text)| news(text)).collect();
    assert!((0..25).all(|n| all.matches(&format!("Reason {n:02}")).count() == 1));
}

#[test]
fn news_is_kept_while_the_disk_refuses_and_of_what_failed_as_the_service_stopped() {
    let rig = rig();
    let id = control(&rig);
    let (one, two) = (done(&rig), done(&rig));
    forgets(&rig);
    rig.hub.send(&one, "Go on", Vec::new()).unwrap();
    handed(&rig, &one, "Go on");
    let disk = rig.refuse("INSERT ON threads");
    rig.finish(&one, "Go on", "Done");
    allow(&disk);
    rig.shed.hold(Method::Send, None);
    rig.hub.send(&two, "And you", Vec::new()).unwrap();
    until("the handover", || {
        rig.prompts().iter().any(|p| p.contains("And you")).then_some(())
    });
    let service = serve(&rig.shed, &kept(&rig));
    rig.shed.release(Method::Send, None);
    tells(&rig, &service.0, &id, now() + LATE);
    let all = sent(&rig);
    let told = news(&all[0].1);
    let line = |id: &str, what: &str| told.contains(&format!("{}: {what}", of(&rig, id).link()));
    assert!(line(&one, "is done"), "{told}");
    assert!(line(&two, "failed: The service stopped while your message"), "{told}");
}

#[test]
fn a_thread_that_was_stopped_is_no_news() {
    let rig = rig();
    let id = control(&rig);
    let one = done(&rig);
    forgets(&rig);
    rig.shed.hold(Method::Send, None);
    rig.hub.send(&one, "Go on", Vec::new()).unwrap();
    until("the handover", || {
        rig.prompts().iter().any(|p| p.contains("Go on")).then_some(())
    });
    rig.hub.stop(&one).unwrap();
    rig.shed.release(Method::Send, None);
    until("the stop", || (!busy(&rig.hub, &one)).then_some(()));
    rig.hub.mind_control(now() + LATE);
    assert_eq!((sent(&rig), busy(&rig.hub, &id)), (Vec::new(), false));
}

#[test]
fn another_question_is_news_also_while_the_first_one_is_open() {
    let rig = rig();
    let id = control(&rig);
    let one = done(&rig);
    forgets(&rig);
    let asks = |question: &str| {
        let card = Approval {
            id: question.into(),
            tool: question.into(),
            ..Approval::default()
        };
        rig.hub
            .edit(&one, |r| (r.thread.status, r.approval) = (Status::Approval, Some(card)))
            .unwrap();
    };
    for (turn, question) in [(1, "Push it"), (2, "Merge it")] {
        asks(question);
        rig.hub.edit(&one, |r| r.thread.title = "Lamps".into()).unwrap();
        tells(&rig, &rig.hub, &id, now() + turn * LATE);
        let all = sent(&rig);
        assert_eq!(all.len(), usize::try_from(turn).unwrap());
        let told = news(&all.last().unwrap().1);
        assert_eq!(
            told.matches(&format!("needs the person: {question}")).count(),
            1,
            "{told}"
        );
        rig.hub.edit(&one, |r| r.thread.title = "Lights".into()).unwrap();
        rig.hub.mind_control(now() + turn * LATE + 1_000);
        assert!(!busy(&rig.hub, &id), "it was told already");
    }
}
