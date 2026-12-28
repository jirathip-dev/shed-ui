use std::sync::Arc;

use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{Status, ThreadCall};
use shed_ui_service::now;

use crate::answers::Answer::{self, Done, Gone, Nothing, Refused};
use crate::answers::{at_once, ends, error, given, goes_after, joins, over};
use crate::late::{is, kills, steers};
use crate::limits::knows;
use crate::over::{B, GO_ON, exits, queued, tell};
use crate::queue::{cancelled, send, working};
use crate::rig::{Rig, allow, kept, rig, serve, texts, until};
use crate::schedules::{FAR, once};
use crate::seldom::limited;
use crate::turns::idle;

const C: &str = "later";
const TASK: &str = "Look for news";
const EARLY: &str = "Stopped before the agent started";

#[derive(Debug, Clone, Copy, PartialEq)]
enum When {
    Never,
    Before,
    During,
    After,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum End {
    Not,
    Well,
    Failed,
    Limit,
}

#[derive(Debug, Clone, Copy)]
struct Stop {
    open: bool,
    end: End,
    answer: Answer,
    when: When,
}

pub fn replies(rig: &Rig, answer: Answer) {
    let fails = matches!(answer, Gone | Refused);
    rig.shed.handle(Method::Send, move |_, p| {
        if fails && p["text"].as_str().is_some_and(|t| t.contains("cancel")) {
            return Err(error(answer));
        }
        Ok(json!({}))
    });
    if fails {
        rig.shed.fail(Method::Kill, error(answer));
    }
}

pub fn asks(rig: &Rig, id: &str, kill: bool, answer: Answer, meanwhile: impl FnOnce()) -> bool {
    let method = if kill { Method::Kill } else { Method::Send };
    replies(rig, answer);
    rig.shed.hold(method, None);
    std::thread::scope(|scope| {
        let before = kills(rig);
        let stopping = scope.spawn(|| rig.hub.stop(id));
        until("the stop", || {
            (if kill { kills(rig) > before } else { cancelled(rig) }).then_some(())
        });
        meanwhile();
        if answer == Nothing {
            rig.shed.hang_up(method);
        }
        rig.shed.release(method, None);
        let ended = stopping.join().unwrap().is_ok();
        if answer == Nothing {
            replies(rig, Done);
        }
        ended
    })
}

impl Stop {
    fn ends(self, rig: &Rig, id: &str, reset: u64) {
        match self.end {
            End::Not => {}
            End::Well => over(rig, id, self.open),
            End::Failed => {
                exits(rig, id, 1);
                is(rig, id, Status::Failed);
            }
            End::Limit => {
                let limit = json!({"event": "reply", "text": "No", "stop_reason": "rate_limited"});
                tell(rig, id, limit);
                if self.open {
                    joins(rig, id);
                }
                until("the limit", || rig.hub.world().thread(id).unwrap().limit.clone());
                rig.hub
                    .edit(id, |r| r.thread.limit.iter_mut().for_each(|l| l.resume = Some(reset)))
                    .unwrap();
                for at in [reset, reset + 5] {
                    rig.hub.mind_limits(at);
                }
                assert_eq!(rig.hub.world().thread(id).unwrap().status, Status::Idle, "{self:?}");
            }
        }
    }

    fn check(self) {
        let rig = rig();
        let reset = now() + 600;
        knows(&rig, Some(reset));
        let id = working(&rig);
        steers(&rig, &id);
        replies(&rig, Done);
        if self.open {
            send(&rig, &id, B, true);
        }
        if self.when == When::Before {
            send(&rig, &id, C, false);
        }
        rig.hub.edit(&id, |r| r.thread.watched = true).unwrap();
        let ended = matches!(self.answer, Done | Gone);
        let answered = asks(&rig, &id, self.open, self.answer, || {
            if self.when == When::During {
                send(&rig, &id, C, false);
            }
            self.ends(&rig, &id, reset);
            assert_eq!(given(&rig, C), 0, "{self:?}");
        });
        assert_eq!(answered, ended, "{self:?}");
        let thread = || rig.hub.world().thread(&id).unwrap().clone();
        assert!(self.answer != Refused || thread().watched, "{self:?}");
        let runs = self.end == End::Not && self.answer != Gone && !(self.open && self.answer == Done);
        if self.when == When::After {
            send(&rig, &id, C, false);
        }
        if runs {
            assert_eq!(thread().status, Status::Working, "{self:?}");
            over(&rig, &id, self.open);
        }
        self.settles(&rig, &id, runs);
        if self.end == End::Limit && !self.goes(runs) {
            rig.hub.learn_limit(&id);
            rig.hub.mind_limits(reset + 5);
            let goes_on = self.answer == Refused;
            assert_eq!(thread().limit.is_none(), goes_on, "{self:?}");
            assert!(!goes_on || thread().status == Status::Starting, "{self:?}");
            until(GO_ON, || (given(&rig, GO_ON) == usize::from(goes_on)).then_some(()));
        }
    }

    fn goes(self, runs: bool) -> bool {
        match self.when {
            When::Never => false,
            When::Before | When::During => self.answer == Refused && self.end != End::Limit,
            When::After => !(runs && self.answer == Nothing),
        }
    }

    fn settles(self, rig: &Rig, id: &str, runs: bool) {
        let goes = self.goes(runs);
        if goes {
            goes_after(rig, id, C);
        }
        let failed = self.end == End::Failed && !goes;
        is(rig, id, if failed { Status::Failed } else { Status::Idle });
        rig.hub.send_left();
        let lost = self.open && !runs && matches!(self.end, End::Not | End::Failed);
        let left = [(lost, B), (self.when != When::Never && !goes, C)];
        let left: Vec<&str> = left.iter().filter(|(is, _)| *is).map(|(_, t)| *t).collect();
        assert_eq!(queued(rig, id), left, "{self:?}");
        assert_eq!(given(rig, C), usize::from(goes), "{self:?}");
        assert_eq!(rig.hub.world().live(id).unwrap().record.asked, None, "{self:?}");
    }
}

fn stops(open: bool, end: End) {
    let whens = [When::Never, When::Before, When::During, When::After];
    let all = [Done, Gone, Refused, Nothing].into_iter().flat_map(|answer| {
        whens.map(|when| Stop {
            open,
            end,
            answer,
            when,
        })
    });
    at_once(&all.collect::<Vec<_>>(), Stop::check);
}

#[test]
fn a_stop_ends_as_shed_answers() {
    stops(false, End::Not);
}

#[test]
fn a_stop_ends_as_shed_answers_when_the_turn_ends_first() {
    stops(false, End::Well);
}

#[test]
fn a_stop_ends_as_shed_answers_when_the_agent_fails_first() {
    stops(false, End::Failed);
}

#[test]
fn a_stop_ends_as_shed_answers_when_the_limit_comes_first() {
    stops(false, End::Limit);
}

#[test]
fn a_stop_with_an_open_message_ends_as_shed_answers() {
    stops(true, End::Not);
}

#[test]
fn a_stop_with_an_open_message_ends_as_shed_answers_when_the_turn_ends_first() {
    stops(true, End::Well);
}

#[test]
fn a_stop_with_an_open_message_ends_as_shed_answers_when_the_agent_fails_first() {
    stops(true, End::Failed);
}

#[test]
fn a_stop_with_an_open_message_ends_as_shed_answers_when_the_limit_comes_first() {
    stops(true, End::Limit);
}

#[derive(Debug, Clone, Copy)]
struct Start {
    has: bool,
    end: End,
    answer: Answer,
    when: When,
}

impl Start {
    fn begins(self, rig: &Rig) -> String {
        let id = idle(rig);
        replies(rig, Done);
        let file = rig.hub.keep_upload("notes.txt", b"x").unwrap();
        rig.shed.answer(Method::Upload, json!({"handle": "h", "size": 1}));
        if !self.has {
            rig.shed.hold(Method::Upload, None);
        }
        rig.hub.send(&id, B, vec![file]).unwrap();
        until("the start", || {
            let out = rig.hub.world().live(&id).unwrap().record.out.clone();
            let uploads = rig.shed.seen().iter().any(|(m, _)| *m == Method::Upload);
            (uploads && out.is_some_and(|o| o.handed) == self.has).then_some(())
        });
        if self.when == When::Before {
            send(rig, &id, C, false);
        }
        id
    }

    fn meanwhile(self, rig: &Rig, id: &str) {
        if self.when == When::During {
            send(rig, id, C, false);
        }
        match self.end {
            End::Failed => {
                exits(rig, id, 1);
                is(rig, id, Status::Failed);
            }
            End::Well => {
                rig.turn(id, B, "Done");
                is(rig, id, Status::Idle);
            }
            End::Not | End::Limit => {}
        }
        assert_eq!(given(rig, C), 0, "{self:?}");
    }

    fn check(self) {
        let rig = rig();
        let id = self.begins(&rig);
        let stopped = asks(&rig, &id, true, self.answer, || self.meanwhile(&rig, &id));
        if self.when == When::After {
            send(&rig, &id, C, false);
        }
        rig.shed.release(Method::Upload, None);
        let (ended, refused) = (self.end != End::Not, self.answer == Refused);
        let runs = !ended && (refused || (self.answer == Nothing && self.has));
        if runs {
            until(B, || (given(&rig, B) == 1).then_some(()));
            rig.turn(&id, B, "Done");
        }
        let goes = match self.when {
            When::Never => false,
            When::After => ended || stopped || refused,
            When::Before | When::During => refused,
        };
        if goes {
            goes_after(&rig, &id, C);
        }
        let early = !ended && !runs && !goes;
        let failed = early || (self.end == End::Failed && !goes);
        is(&rig, &id, if failed { Status::Failed } else { Status::Idle });
        let waits: &[&str] = if self.when == When::Never || goes { &[] } else { &[C] };
        assert_eq!(queued(&rig, &id), waits, "{self:?}");
        assert_eq!(given(&rig, C), usize::from(goes), "{self:?}");
        assert_eq!(
            given(&rig, B),
            usize::from(self.has || runs),
            "{self:?} {:?}",
            rig.prompts()
        );
        let why = rig.hub.world().thread(&id).unwrap().error.clone();
        assert_eq!(why.as_deref() == Some(EARLY), early, "{self:?}: {why:?}");
    }
}

fn starting(has: bool, end: End) {
    let whens = [When::Never, When::Before, When::During, When::After];
    let answers = [Done, Gone, Refused, Nothing].into_iter();
    let all = answers.flat_map(|answer| whens.map(|when| Start { has, end, answer, when }));
    at_once(&all.collect::<Vec<_>>(), Start::check);
}

#[test]
fn a_stop_while_the_prompt_is_on_its_way_ends_as_shed_answers() {
    starting(false, End::Not);
}

#[test]
fn a_stop_before_the_turn_begins_ends_as_shed_answers() {
    starting(true, End::Not);
}

#[test]
fn a_stop_before_the_turn_begins_ends_as_shed_answers_when_the_agent_fails_first() {
    starting(true, End::Failed);
}

#[test]
fn a_stop_before_the_turn_begins_ends_as_shed_answers_when_the_turn_ends_first() {
    starting(true, End::Well);
}

fn finds_its_place((method, hurried, first): (Method, bool, bool)) {
    const LAST: &str = "Use the blue one";
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    replies(&rig, Done);
    rig.shed.answer(Method::Upload, json!({"handle": "h", "size": 1}));
    if first {
        send(&rig, &id, B, true);
    }
    send(&rig, &id, C, false);
    let files = vec![rig.hub.keep_upload("notes.txt", b"x").unwrap()];
    let say = |now| ThreadCall::Send {
        thread: id.clone(),
        text: LAST.into(),
        files: files.clone(),
        now,
    };
    let (thread, index) = (id.clone(), 1);
    let mut call = say(true);
    if hurried {
        rig.call(say(false));
        call = ThreadCall::Hurry {
            thread,
            index,
            key: None,
        };
    }
    let count = |rig: &Rig| rig.shed.seen().iter().filter(|(m, _)| *m == method).count();
    let before = count(&rig);
    rig.shed.hold(method, None);
    std::thread::scope(|scope| {
        let saying = scope.spawn(|| rig.hub.call(call, "local"));
        until("the call", || (count(&rig) > before).then_some(()));
        over(&rig, &id, first);
        assert!(!rig.hub.send_due(&id).unwrap());
        let stopping = Arc::clone(&rig.hub.world().live(&id).unwrap().stopping);
        let door = stopping.lock().unwrap();
        if method != Method::Get {
            rig.shed.fail(method, error(Gone));
        }
        rig.shed.release(method, None);
        if method != Method::Get {
            is(&rig, &id, Status::Idle);
            assert!(!rig.hub.send_due(&id).unwrap());
        }
        rig.shed.answer(Method::Upload, json!({"handle": "h", "size": 1}));
        replies(&rig, Done);
        drop(door);
        saying.join().unwrap().unwrap();
    });
    until(LAST, || {
        (rig.hub.world().thread(&id).unwrap().status == Status::Starting).then_some(())
    });
    assert_eq!((given(&rig, C), queued(&rig, &id)), (0, vec![C.into()]));
}

#[test]
fn a_message_on_its_way_into_a_turn_that_ends_goes_before_what_waits() {
    let ways = [Method::Get, Method::Upload, Method::Send].map(|m| [(m, false), (m, true)]);
    let all = ways
        .concat()
        .into_iter()
        .flat_map(|(m, h)| [(m, h, false), (m, h, true)]);
    at_once(&all.collect::<Vec<_>>(), finds_its_place);
}

fn cannot_be_saved((open, saves): (bool, u32)) {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    replies(&rig, Done);
    if open {
        send(&rig, &id, B, true);
    }
    send(&rig, &id, C, false);
    let disk = rig.refuse("INSERT ON threads WHEN (SELECT n FROM saves) = 0");
    let count = format!(
        "CREATE TABLE saves (n INTEGER); INSERT INTO saves VALUES ({saves});
         CREATE TRIGGER fresh AFTER INSERT ON threads BEGIN UPDATE saves SET n = n - 1; END"
    );
    disk.execute_batch(&count).unwrap();
    let stopped = rig.hub.stop(&id).is_ok();
    allow(&disk);
    let asked = kills(&rig) == 1 || cancelled(&rig);
    assert_eq!((asked, stopped), (saves > 0, saves > 0), "{open} {saves}");
    if stopped && open {
        is(&rig, &id, Status::Idle);
    } else {
        over(&rig, &id, open);
    }
    if !stopped {
        goes_after(&rig, &id, C);
    }
    is(&rig, &id, Status::Idle);
    rig.hub.send_left();
    assert_eq!(given(&rig, C), usize::from(!stopped), "{open} {saves}");
}

#[test]
fn a_stop_that_cannot_be_saved_asks_nobody_and_leaves_nothing_behind() {
    at_once(&[(false, 0), (true, 0), (false, 1), (true, 1)], cannot_be_saved);
}

#[test]
fn an_answer_that_cannot_be_saved_still_decides() {
    for (answer, goes) in [(Done, false), (Refused, true)] {
        let rig = rig();
        let id = working(&rig);
        send(&rig, &id, C, false);
        let mut disk = None;
        asks(&rig, &id, false, answer, || {
            disk = Some(rig.refuse("INSERT ON threads"));
        });
        allow(&disk.unwrap());
        ends(&rig, &id);
        if goes {
            goes_after(&rig, &id, C);
        }
        is(&rig, &id, Status::Idle);
        rig.hub.send_left();
        assert_eq!(given(&rig, C), usize::from(goes), "{answer:?}");
    }
}

fn task((answer, to, goes): (Answer, &str, bool)) {
    let rig = rig();
    let id = working(&rig);
    let more = [("to", to), ("thread", id.as_str()), ("joins", "true")];
    once(&rig, &more);
    asks(&rig, &id, false, answer, || {
        ends(&rig, &id);
        is(&rig, &id, Status::Idle);
        rig.hub.run_due(FAR);
        assert_eq!((given(&rig, TASK), queued(&rig, &id)), (0, vec![TASK.into()]));
        assert!(!texts(&rig.detail(&id)).contains(&"New session".into()));
    });
    if goes {
        goes_after(&rig, &id, TASK);
    }
    is(&rig, &id, Status::Idle);
    rig.hub.run_due(FAR);
    rig.hub.send_left();
    let left: &[&str] = if goes { &[] } else { &[TASK] };
    assert_eq!(queued(&rig, &id), left, "{answer:?} {to}");
    assert_eq!(given(&rig, TASK), usize::from(goes), "{answer:?} {to}");
    until("what every app shows", || {
        (rig.session.store().snapshot.threads[0].unsent.is_none() == goes).then_some(())
    });
}

#[test]
fn a_scheduled_task_waits_until_a_stop_is_settled() {
    let all = [(Done, false), (Gone, false), (Refused, true), (Nothing, false)];
    let all = all.map(|(answer, goes)| [(answer, "one", goes), (answer, "fresh", goes)]);
    at_once(all.as_flattened(), task);
}

#[test]
fn a_scheduled_task_lets_a_message_go_first_that_looks_for_its_place() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    replies(&rig, Done);
    once(&rig, &[("to", "one"), ("thread", &id)]);
    let looks = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Get).count();
    let before = looks();
    rig.shed.hold(Method::Get, None);
    std::thread::scope(|scope| {
        let saying = scope.spawn(|| send(&rig, &id, B, true));
        until("the look", || (looks() > before).then_some(()));
        ends(&rig, &id);
        is(&rig, &id, Status::Idle);
        rig.hub.run_due(FAR);
        assert_eq!((given(&rig, TASK), queued(&rig, &id)), (0, vec![TASK.into()]));
        rig.shed.release(Method::Get, None);
        saying.join().unwrap();
    });
    until(B, || (given(&rig, B) == 1).then_some(()));
    assert_eq!(given(&rig, TASK), 0);
    rig.turn(&id, B, "Done");
    goes_after(&rig, &id, TASK);
}

#[test]
fn a_stop_that_is_refused_does_not_undo_one_that_had_no_answer() {
    let rig = rig();
    let reset = now() + 600;
    let (id, _) = limited(&rig, reset);
    let nothing = || {};
    assert!(!asks(&rig, &id, true, Nothing, nothing));
    assert!(!asks(&rig, &id, true, Refused, nothing));
    joins(&rig, &id);
    is(&rig, &id, Status::Idle);
    rig.hub.learn_limit(&id);
    for at in [reset, reset + 5] {
        rig.hub.mind_limits(at);
    }
    rig.hub.send_left();
    let world = rig.hub.world();
    let record = &world.threads[&id].record;
    assert!(record.thread.limit.as_ref().is_some_and(|l| l.resume.is_none()));
    assert_eq!(
        (record.thread.status, record.queued()),
        (Status::Idle, vec!["second".into()])
    );
}

#[test]
fn a_stop_that_had_no_answer_is_kept_over_a_restart() {
    for ended in [false, true] {
        let rig = rig();
        let id = working(&rig);
        send(&rig, &id, C, false);
        let stops = |kept_: &mut Option<std::path::PathBuf>| {
            if ended {
                ends(&rig, &id);
            }
            *kept_ = Some(kept(&rig));
        };
        let mut data = None;
        asks(&rig, &id, false, Nothing, || stops(&mut data));
        let (again, ..) = serve(&rig.shed, &data.unwrap());
        let status = || again.world().thread(&id).unwrap().status;
        if !ended {
            assert_eq!(status(), Status::Working);
            ends(&rig, &id);
        }
        until("the end", || (status() == Status::Idle).then_some(()));
        again.send_left();
        assert!(!again.send_due(&id).unwrap());
        assert_eq!(given(&rig, C), 0);
        let record = again.world().live(&id).unwrap().record.clone();
        assert_eq!((record.queued(), record.asked), (vec![C.into()], None));
    }
}
