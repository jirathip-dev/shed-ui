use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{Limit, Status, Thread, ThreadCall};
use shed_ui_service::now;

use crate::answers::Answer::{Done, Refused};
use crate::answers::{error, given, goes_after};
use crate::asked::asks;
use crate::charge::{news, without_done};
use crate::control::{LATE, LATER, control, done, fails, of};
use crate::late::is;
use crate::outside::{call, enter};
use crate::over::{begins, queued, tell};
use crate::own::Agent;
use crate::queue::send;
use crate::rig::{Rig, kept, plain, rig, serve, until};
use crate::stops;

const NEWS: &str = "News of the threads:";

struct Busy {
    rig: Rig,
    id: String,
    other: String,
    app: String,
}

fn ages(rig: &Rig, secs: u64) {
    let mut world = rig.hub.world();
    let mut all = serde_json::to_value(&world.ledger).unwrap();
    let back = |at: &mut serde_json::Value| *at = json!(at.as_u64().unwrap().saturating_sub(secs));
    back(&mut all["charge"]["last"]);
    for line in all["lines"].as_array_mut().unwrap() {
        back(&mut line["at"]);
    }
    world.ledger = serde_json::from_value(all).unwrap();
}

fn busy() -> Busy {
    let rig = rig();
    let id = control(&rig);
    without_done(&rig);
    let other = done(&rig);
    let app = enter(&rig, "full");
    let busy = Busy { rig, id, other, app };
    busy.says("one");
    busy.has("one");
    tell(&busy.rig, &busy.id, json!({"event": "state", "state": "working"}));
    busy
}

impl Busy {
    fn says(&self, text: &str) {
        let given = json!({"thread": self.id, "text": text});
        call(&self.rig, &self.app, "thread_send", &given).unwrap();
    }

    fn has(&self, text: &str) -> String {
        let last = || self.rig.told(&self.id).pop().map(|p| plain(&p));
        let said = until(text, || last().filter(|p| p.contains(text)));
        begins(&self.rig, &self.id, &said);
        is(&self.rig, &self.id, Status::Working);
        said
    }

    fn ends(&self) {
        self.ends_as("end_turn");
    }

    fn ends_as(&self, reason: &str) {
        let reply = json!({"event": "reply", "text": "", "stop_reason": reason});
        tell(&self.rig, &self.id, reply);
    }

    fn hears_nothing(&self, why: &str) {
        let went = self.rig.hub.tells_between(&self.id, now());
        assert!(!went && !of(&self.rig, &self.id).status.busy(), "{why}");
    }

    fn fails(&self) {
        self.rig
            .hub
            .edit(&self.other, |r| r.thread.status = Status::Working)
            .unwrap();
        fails(&self.rig, &self.other);
    }

    fn told(&self) -> usize {
        given(&self.rig, NEWS)
    }
}

#[test]
fn a_control_thread_that_is_written_to_all_the_time_hears_its_news_in_turn_with_the_messages() {
    let busy = busy();
    for text in ["two", "three", "four", "five"] {
        busy.says(text);
    }
    busy.fails();
    busy.ends();
    busy.has("two");
    assert_eq!(busy.told(), 0, "it is new");
    ages(&busy.rig, LATER);
    busy.ends();
    let said = busy.has(NEWS);
    assert!(news(&said).contains(&of(&busy.rig, &busy.other).link()), "{said}");
    assert_eq!(queued(&busy.rig, &busy.id), ["three", "four", "five"]);
    busy.fails();
    busy.ends();
    busy.has("three");
    busy.ends();
    busy.has("four");
    assert_eq!(busy.told(), 1, "a minute is not over");
    ages(&busy.rig, LATER);
    busy.ends();
    busy.has(NEWS);
    busy.ends();
    busy.has("five");
    busy.ends();
    is(&busy.rig, &busy.id, Status::Idle);
    assert_eq!((busy.told(), queued(&busy.rig, &busy.id)), (2, vec![]));
}

#[test]
fn a_message_goes_after_every_turn_for_news_however_old_the_next_news_is() {
    let busy = busy();
    busy.says("two");
    busy.says("three");
    let more = || {
        busy.fails();
        ages(&busy.rig, LATER);
        busy.ends();
    };
    for next in [NEWS, "two", NEWS, "three", NEWS] {
        more();
        busy.has(next);
    }
    assert_eq!((busy.told(), queued(&busy.rig, &busy.id)), (3, vec![]));
    more();
    until("news again, as no message waits", || (busy.told() == 4).then_some(()));
}

#[test]
fn the_news_goes_after_a_turn_also_when_no_message_waits() {
    let busy = busy();
    busy.fails();
    ages(&busy.rig, LATER);
    busy.ends();
    busy.has(NEWS);
}

#[test]
fn what_the_person_wrote_goes_before_the_news() {
    let busy = busy();
    busy.says("two");
    send(&busy.rig, &busy.id, "mine", false);
    busy.says("three");
    busy.fails();
    ages(&busy.rig, LATER);
    busy.ends();
    busy.has("two");
    busy.ends();
    busy.has("mine");
    assert_eq!(busy.told(), 0);
    busy.ends();
    busy.has(NEWS);
    busy.ends();
    busy.has("three");
}

type Held<'a> = (&'a str, &'a dyn Fn(&Busy));

#[test]
fn whatever_holds_the_news_back_at_rest_does_so_after_a_turn() {
    let stop = |busy: &Busy| {
        stops::asks(&busy.rig, &busy.id, false, Done, || {});
        busy.ends_as("cancelled");
    };
    let question = |busy: &Busy| {
        asks(&busy.rig, &busy.id, "Push it");
        busy.rig.hub.edit(&busy.id, |r| r.thread.status = Status::Idle).unwrap();
    };
    let writes = |busy: &Busy| {
        busy.rig.act("control.writing", &[("thread", &busy.id)]).unwrap();
        busy.ends();
    };
    let other = |busy: &Busy| {
        busy.rig.act("control.off", &[("thread", &busy.id)]).unwrap();
        busy.ends();
    };
    let mark = |busy: &Busy| {
        let one = |r: &mut Vec<_>| r.resize_with(1, Default::default);
        busy.ends();
        busy.rig.hub.edit(&busy.id, |r| one(&mut r.asked)).unwrap();
    };
    let known = |busy: &Busy| {
        busy.ends();
        busy.rig
            .hub
            .edit(&busy.id, |r| r.thread.limit = Some(Limit::default()))
            .unwrap();
    };
    let cases: [Held<'_>; 8] = [
        ("stop", &stop),
        ("limit", &|busy| busy.ends_as("rate_limited")),
        ("failure", &|busy| busy.ends_as("error")),
        ("question", &question),
        ("writes", &writes),
        ("other", &other),
        ("mark", &mark),
        ("known limit", &known),
    ];
    for (name, holds) in cases {
        let busy = busy();
        let after = ["mark", "known limit"].contains(&name);
        if !after {
            busy.fails();
            ages(&busy.rig, LATER);
        }
        holds(&busy);
        if after {
            busy.fails();
            ages(&busy.rig, LATER);
        }
        busy.hears_nothing(name);
    }
}

#[test]
fn news_waits_while_a_message_waits_for_the_person_although_others_go_past_it() {
    let busy = busy();
    busy.says("held");
    stops::asks(&busy.rig, &busy.id, false, Done, || {});
    busy.ends_as("cancelled");
    is(&busy.rig, &busy.id, Status::Idle);
    busy.fails();
    ages(&busy.rig, LATER);
    Agent::of(&busy.rig, &done(&busy.rig)).call("thread_send", &json!({"thread": busy.id, "text": "past"}));
    busy.has("past");
    busy.ends();
    is(&busy.rig, &busy.id, Status::Idle);
    busy.hears_nothing("a message waits for the person");
}

#[test]
fn the_end_of_another_thread_tells_that_one_nothing() {
    let busy = busy();
    busy.ends();
    is(&busy.rig, &busy.id, Status::Idle);
    busy.fails();
    ages(&busy.rig, LATER);
    let another = done(&busy.rig);
    assert!(!busy.rig.hub.tells_between(&another, now()));
    assert!(!of(&busy.rig, &another).status.busy());
}

#[test]
fn news_does_not_come_between_the_note_and_the_new_session() {
    let busy = busy();
    busy.ends();
    is(&busy.rig, &busy.id, Status::Idle);
    let full = |r: &mut Thread| (r.used, r.window) = (90, 100);
    busy.rig.hub.edit(&busy.id, |r| full(&mut r.thread)).unwrap();
    busy.rig.hub.mind_control(now() + LATER);
    busy.has("Your session is nearly full");
    busy.fails();
    ages(&busy.rig, LATER);
    busy.ends();
    busy.hears_nothing("the session starts over first");
}

#[test]
fn the_pause_that_the_person_chose_counts_between_two_turns_as_well() {
    let busy = busy();
    busy.fails();
    ages(&busy.rig, LATER);
    busy.ends();
    busy.has(NEWS);
    busy.rig
        .act("control.hear", &[("every", "5"), ("fails", "true")])
        .unwrap();
    busy.says("two");
    busy.fails();
    ages(&busy.rig, LATER);
    busy.ends();
    busy.has("two");
    assert_eq!(busy.told(), 1, "five minutes are not over");
    ages(&busy.rig, 4 * LATER);
    busy.ends();
    busy.has(NEWS);
}

#[test]
fn news_that_shed_refuses_stays_on_the_list_and_the_messages_wait_as_after_any_refusal() {
    let busy = busy();
    busy.says("two");
    busy.fails();
    ages(&busy.rig, LATER);
    busy.rig.shed.fail(Method::Send, error(Refused));
    busy.ends();
    is(&busy.rig, &busy.id, Status::Failed);
    busy.rig.shed.answer(Method::Send, json!({}));
    assert_eq!(busy.rig.hub.world().ledger.lines.len(), 1);
    assert_eq!(queued(&busy.rig, &busy.id), ["two"]);
    busy.hears_nothing("the message waits for the person");
    let thread = busy.id.clone();
    busy.rig.call(ThreadCall::Resume { thread });
    busy.has("two");
    ages(&busy.rig, LATER);
    busy.ends();
    busy.has(NEWS);
}

#[test]
fn a_kill_before_the_receipt_of_the_news_is_like_one_before_that_of_any_message() {
    for arrived in [false, true] {
        let busy = busy();
        busy.says("two");
        busy.fails();
        ages(&busy.rig, LATER);
        busy.rig.shed.hold(Method::Send, None);
        busy.ends();
        until("the news", || (busy.told() == 1).then_some(()));
        let left = kept(&busy.rig);
        busy.rig.hub.edit(&busy.id, |r| r.held.clear()).unwrap();
        let said = plain(&busy.rig.told(&busy.id).pop().unwrap());
        if arrived {
            begins(&busy.rig, &busy.id, &said);
        }
        let (hub, _url, session, _runtime) = serve(&busy.rig.shed, &left);
        busy.rig.shed.release(Method::Send, None);
        until("the connection", || hub.world().hears.then_some(()));
        let lines = || hub.world().ledger.lines.len();
        let is_busy = || hub.world().thread(&busy.id).unwrap().status.busy();
        if arrived {
            until("the receipt", || (lines() == 0).then_some(()));
            busy.ends();
            until("the end", || (!is_busy()).then_some(()));
        }
        hub.mind_control(now() + LATE);
        let thread = hub.world().thread(&busy.id).unwrap().clone();
        assert_eq!((lines(), thread.unsent.is_some()), (usize::from(!arrived), true));
        assert_eq!((is_busy(), given(&busy.rig, "two")), (false, 0));
        let thread = busy.id.clone();
        session.call(ThreadCall::Resume { thread }).unwrap();
        goes_after(&busy.rig, &busy.id, "two");
        until("the end", || (!is_busy()).then_some(()));
        hub.mind_control(now() + LATE);
        assert_eq!(is_busy(), !arrived, "it is told once");
    }
}
