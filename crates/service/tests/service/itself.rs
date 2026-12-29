use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{Limit, LimitCall, Reply, Status, ThreadCall};
use shed_ui_service::now;

use crate::answers::Answer::{self, Done, Gone, Nothing, Refused};
use crate::answers::{at_once, ends, error, given, goes_after, joins, over};
use crate::late::{is, kills, late_message, steers};
use crate::limits::knows;
use crate::outside::{call, enter};
use crate::over::{B, GO_ON, NEARLY, passes, queued};
use crate::own::Agent;
use crate::queue::{cancelled, send, working};
use crate::rig::{Rig, rig, until};
use crate::schedules::{joining, save};
use crate::sites::{PULL, on_github};
use crate::stops::asks;
use crate::turns::{idle, sent};

const C: &str = "later";
const NEWS: &str = "The check test failed.";

fn watching(rig: &Rig) -> String {
    let id = rig.start(&on_github(rig), false).id;
    let link = json!({"watch": true, "link": "https://github.com/o/r/pull/7"});
    assert!(Agent::of(rig, &id).call("watch_pull_request", &link).0);
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.finish(&id, "Fix the login page", "Done");
    id
}

fn slow_look<T>(rig: &Rig, meanwhile: impl FnOnce(&dyn Fn()) -> T) -> T {
    let [came, door] = ["came", "door"].map(|name| rig.dir.path().join(name));
    let made = std::process::Command::new("mkfifo").args([&came, &door]).status();
    assert!(made.unwrap().success());
    rig.gh(&format!(
        "case \"$1 $2\" in 'pr view') echo x >'{}'; read x <'{}'; echo '{PULL}';; 'api --paginate') echo '[]';; esac",
        came.display(),
        door.display()
    ));
    std::thread::scope(|scope| {
        let look = scope.spawn(|| rig.hub.mind_pulls());
        std::fs::read(&came).unwrap();
        let look = std::cell::Cell::new(Some(look));
        meanwhile(&|| {
            std::fs::write(&door, "x\n").unwrap();
            look.take().unwrap().join().unwrap();
        })
    })
}

#[test]
fn a_look_at_a_pull_request_that_the_person_overtakes_with_a_stop_wakes_nobody() {
    let rig = rig();
    let id = watching(&rig);
    slow_look(&rig, |ends| {
        rig.hub.stop(&id).unwrap();
        ends();
    });
    is(&rig, &id, Status::Idle);
    assert_eq!((given(&rig, NEWS), queued(&rig, &id)), (0, vec![]));
    assert!(!rig.hub.world().thread(&id).unwrap().watched);
}

#[test]
fn news_that_comes_while_a_stop_is_not_settled_is_told_later() {
    let rig = rig();
    let id = watching(&rig);
    slow_look(&rig, |look_ends| {
        asks(&rig, &id, false, Refused, || {
            look_ends();
            assert_eq!((given(&rig, NEWS), queued(&rig, &id)), (0, vec![]));
        });
    });
    assert_eq!(rig.hub.world().thread(&id).unwrap().status, Status::Idle);
    rig.gh(&format!(
        "case \"$1 $2\" in 'pr view') echo '{PULL}';; 'api --paginate') echo '[]';; esac"
    ));
    rig.hub.mind_pulls();
    until("the news", || (given(&rig, NEWS) == 1).then_some(()));
}

#[test]
fn a_thread_that_is_stopped_while_another_limit_is_looked_up_does_not_go_on() {
    let rig = rig();
    let (first, at) = (idle(&rig), now());
    let project = rig.hub.snapshot().projects[0].clone();
    let other = rig.start(&project, false).id;
    until("the prompt", || (rig.prompts().len() == 2).then_some(()));
    rig.finish(&other, "Fix the login page", "Done");
    let limit = |id: &str, resume| {
        let limit = Limit {
            since: at,
            resets: resume,
            resume,
        };
        rig.hub.edit(id, |r| r.thread.limit = Some(limit)).unwrap();
    };
    limit(&first, Some(at));
    limit(&other, None);
    knows(&rig, None);
    let looks = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::AccountLs).count();
    let before = looks();
    rig.shed.hold(Method::AccountLs, None);
    std::thread::scope(|scope| {
        let going = scope.spawn(|| rig.hub.mind_limits(at + 5));
        until("the look", || (looks() > before).then_some(()));
        rig.hub.stop(&first).unwrap();
        rig.shed.release(Method::AccountLs, None);
        going.join().unwrap();
    });
    assert_eq!(rig.hub.world().thread(&first).unwrap().status, Status::Idle);
    assert_eq!(given(&rig, GO_ON), 0);
    let (thread, resume) = (first.clone(), true);
    rig.call(LimitCall::AtReset { thread, resume });
    rig.hub.mind_limits(at + 5);
    until("going on", || (given(&rig, GO_ON) == 1).then_some(()));
}

fn way_back((answer, hurried): (Answer, bool)) {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    let files = vec![rig.hub.keep_upload("notes.txt", b"x").unwrap()];
    let (thread, text) = (id.clone(), B.to_owned());
    let mut call = ThreadCall::Send {
        thread,
        text,
        files,
        now: !hurried,
    };
    if hurried {
        rig.call(call);
        let thread = id.clone();
        call = ThreadCall::Hurry {
            thread,
            index: 0,
            key: None,
        };
    }
    rig.shed.hold(Method::Upload, None);
    std::thread::scope(|scope| {
        let saying = scope.spawn(|| rig.hub.call(call, "local"));
        let open = || rig.hub.world().live(&id).unwrap().record.joining.len();
        until("the upload", || (open() == 1).then_some(()));
        asks(&rig, &id, true, answer, || {
            rig.shed.fail(Method::Upload, error(Gone));
            rig.shed.release(Method::Upload, None);
            until("the way back", || (open() == 0).then_some(()));
            rig.shed.answer(Method::Upload, json!({"handle": "h", "size": 1}));
        });
        saying.join().unwrap().unwrap();
    });
    rig.hub.send_left();
    if answer == Refused {
        until(B, || (given(&rig, B) == 1).then_some(()));
        return;
    }
    is(&rig, &id, Status::Idle);
    assert_eq!((given(&rig, B), queued(&rig, &id)), (0, vec![B.into()]), "{answer:?}");
    rig.call(ThreadCall::Resume { thread: id });
    until(B, || (given(&rig, B) == 1).then_some(()));
}

#[test]
fn a_message_whose_way_into_the_turn_a_stop_ended_waits_for_the_person() {
    let all = [Done, Gone, Refused, Nothing].map(|answer| [(answer, false), (answer, true)]);
    at_once(&all.concat(), way_back);
}

#[test]
fn a_message_that_looks_for_the_agent_as_the_person_stops_it_waits_unless_the_stop_is_refused() {
    for (answer, joined) in [(Done, false), (Refused, true)] {
        let rig = rig();
        let id = working(&rig);
        steers(&rig, &id);
        send(&rig, &id, B, false);
        let looks = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Get).count();
        let before = looks();
        rig.shed.hold(Method::Get, None);
        std::thread::scope(|scope| {
            let (thread, index) = (id.clone(), 0);
            let hurry = ThreadCall::Hurry {
                thread,
                index,
                key: None,
            };
            let saying = scope.spawn(|| rig.hub.call(hurry, "local"));
            until("the look", || (looks() > before).then_some(()));
            crate::stops::replies(&rig, answer);
            let stopping = scope.spawn(|| rig.hub.stop(&id));
            until("the stop", || (looks() > before + 1).then_some(()));
            rig.shed.hold(Method::Send, None);
            rig.shed.release(Method::Get, None);
            until("the last look", || (looks() == before + 3).then_some(()));
            until("the cancel", || cancelled(&rig).then_some(()));
            for _ in 0..20 {
                assert_eq!(rig.detail(&id).queued, [B]);
            }
            rig.shed.release(Method::Send, None);
            assert_eq!(stopping.join().unwrap().is_ok(), !joined);
            saying.join().unwrap().unwrap();
        });
        assert!(cancelled(&rig));
        let open = rig.hub.world().live(&id).unwrap().record.joining.len();
        assert_eq!(open, usize::from(joined), "{answer:?}");
        over(&rig, &id, joined);
        is(&rig, &id, Status::Idle);
        rig.hub.send_left();
        assert_eq!(given(&rig, B), 0);
        assert_eq!(queued(&rig, &id).len(), usize::from(!joined), "{answer:?}");
    }
}

#[test]
fn sending_now_after_a_stop_without_an_answer_lets_the_queue_and_the_watch_go_on() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    send(&rig, &id, B, false);
    send(&rig, &id, C, false);
    rig.hub.edit(&id, |r| r.thread.watched = true).unwrap();
    assert!(!asks(&rig, &id, false, Nothing, || {}));
    let (thread, index) = (id.clone(), 0);
    rig.call(ThreadCall::Hurry {
        thread,
        index,
        key: None,
    });
    ends(&rig, &id);
    joins(&rig, &id);
    goes_after(&rig, &id, C);
    is(&rig, &id, Status::Idle);
    assert!(rig.hub.world().thread(&id).unwrap().watched);
    assert_eq!(queued(&rig, &id), [""; 0]);
}

#[test]
fn a_silent_agent_is_stopped_right_after_the_look_that_was_checked() {
    let rig = rig();
    late_message(&rig);
    let looks = Arc::new(AtomicUsize::new(0));
    let (seen, last) = (Arc::clone(&looks), Arc::new(AtomicUsize::new(0)));
    rig.shed.handle(Method::Get, move |w, p| {
        seen.fetch_add(1, Ordering::SeqCst);
        w.terminal(p["name"].as_str().unwrap()).map(|t| json!(t))
    });
    let (seen, at) = (Arc::clone(&looks), Arc::clone(&last));
    rig.shed.handle(Method::Kill, move |w, p| {
        at.store(seen.load(Ordering::SeqCst), Ordering::SeqCst);
        w.exit(p["name"].as_str().unwrap(), 143).map(|t| json!(t))
    });
    let at = passes(&rig.hub, now(), NEARLY);
    assert_eq!(rig.hub.mind_open(at + 5, at + 5), 1);
    until("the stop", || (kills(&rig) == 1).then_some(()));
    until("the end", || (last.load(Ordering::SeqCst) > 0).then_some(()));
    assert_eq!(last.load(Ordering::SeqCst), 1);
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Sender {
    Task,
    Agent,
    App,
}

fn waits_its_turn((sender, answer): (Sender, Answer)) {
    let rig = rig();
    let (id, own) = (idle(&rig), rig.hub.snapshot().projects[0].clone());
    let task = save(&rig, &[("to", "one"), ("thread", &id)]);
    let other = rig.start(&own, false).id;
    until("the other agent", || (rig.prompts().len() == 2).then_some(()));
    let (agent, app) = (Agent::of(&rig, &other), enter(&rig, "ask"));
    let ask = json!({"thread": id, "text": "Look for news"});
    asks(&rig, &id, false, answer, || {
        match sender {
            Sender::Task => assert!(rig.act("schedule.run", &[("id", &task)]).is_ok()),
            Sender::Agent => assert!(agent.call("thread_send", &ask).0),
            Sender::App => assert!(call(&rig, &app, "thread_send", &ask).is_ok()),
        }
        assert_eq!(rig.hub.world().thread(&id).unwrap().status, Status::Idle, "{sender:?}");
        assert_eq!(queued(&rig, &id), ["Look for news"], "{sender:?}");
    });
    rig.hub.send_left();
    let goes = answer == Refused;
    if goes {
        until("the prompt", || (given(&rig, "Look for news") == 1).then_some(()));
    }
    assert_eq!(given(&rig, "Look for news"), usize::from(goes), "{sender:?} {answer:?}");
    assert_eq!(queued(&rig, &id).len(), usize::from(!goes), "{sender:?} {answer:?}");
}

#[test]
fn what_no_person_sends_waits_until_a_stop_is_settled() {
    let all = [Sender::Task, Sender::Agent, Sender::App].map(|s| [(s, Done), (s, Refused)]);
    at_once(&all.concat(), waits_its_turn);
}

#[test]
fn a_task_does_not_join_a_turn_whose_stop_had_no_answer() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    let task = joining(&rig, &id);
    assert!(!asks(&rig, &id, false, Nothing, || {}));
    rig.act("schedule.run", &[("id", &task)]).unwrap();
    assert_eq!(queued(&rig, &id), ["Look for news"]);
    ends(&rig, &id);
    is(&rig, &id, Status::Idle);
    rig.hub.send_left();
    assert_eq!((given(&rig, "Look for news"), queued(&rig, &id).len()), (0, 1));
}

fn waits(rig: &Rig, id: &str) -> Vec<(u64, String)> {
    let detail = rig.hub.world().detail(id).unwrap();
    assert_eq!(detail.keys.len(), detail.queued.len());
    detail.keys.into_iter().zip(detail.queued).collect()
}

#[test]
fn an_app_names_the_message_it_shows_and_not_its_place() {
    let rig = rig();
    let id = working(&rig);
    for text in [C, "second", "third"] {
        send(&rig, &id, text, false);
    }
    let shown = until("the queue in the app", || {
        Some(rig.detail(&id)).filter(|d| d.keys.len() == 3 && d.queued.len() == 3)
    });
    let of = |place: usize| (id.clone(), 0, Some(shown.keys[place]));
    let take = |(thread, index, key): (String, u32, Option<u64>)| {
        rig.hub.call(ThreadCall::Unqueue { thread, index, key }, "a")
    };
    let hurry =
        |(thread, index, key): (String, u32, Option<u64>)| rig.hub.call(ThreadCall::Hurry { thread, index, key }, "a");
    let prompt = |text: &str| Reply::Prompt {
        text: text.into(),
        files: Vec::new(),
    };
    assert_eq!(take(of(0)).unwrap(), prompt(C));
    let gone = [take(of(0)), hurry(of(0))].map(|told| told.unwrap_err().0);
    assert_eq!(gone, ["That message is no longer waiting"; 2]);
    assert_eq!(waits(&rig, &id).len(), 2);
    assert_eq!(take(of(2)).unwrap(), prompt("third"));
    assert_eq!(waits(&rig, &id), [(shown.keys[1], "second".into())]);
    let again = until("the same in the app", || {
        Some(rig.detail(&id)).filter(|d| d.keys.len() == 1)
    });
    assert_eq!(again.keys, [shown.keys[1]]);
    assert_eq!(take((id.clone(), 0, None)).unwrap(), prompt("second"));
}

#[test]
fn a_hurried_message_goes_although_one_before_it_is_taken_away_meanwhile() {
    for steered in [true, false] {
        let rig = rig();
        let id = working(&rig);
        if steered {
            steers(&rig, &id);
        }
        for text in [C, "second"] {
            send(&rig, &id, text, false);
        }
        let [first, second] = waits(&rig, &id).try_into().unwrap();
        rig.shed.hold(Method::Get, None);
        let looks = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Get).count();
        let before = looks();
        let hurry = ThreadCall::Hurry {
            thread: id.clone(),
            index: 1,
            key: Some(second.0),
        };
        std::thread::scope(|scope| {
            let hurried = scope.spawn(|| rig.hub.call(hurry, "a"));
            until("the look", || (looks() > before).then_some(()));
            let (thread, index, key) = (id.clone(), 0, Some(first.0));
            rig.hub.call(ThreadCall::Unqueue { thread, index, key }, "b").unwrap();
            rig.shed.release(Method::Get, None);
            hurried.join().unwrap().unwrap();
        });
        if steered {
            until("the message", || (sent(&rig, "second") == 1).then_some(()));
            assert_eq!(waits(&rig, &id), []);
        } else {
            until("the stop", || cancelled(&rig).then_some(()));
            assert_eq!(waits(&rig, &id), [second]);
        }
    }
}

#[test]
fn a_turn_that_fails_after_a_stop_without_an_answer_settles_it() {
    let rig = rig();
    let id = idle(&rig);
    let file = rig.hub.keep_upload("notes.txt", b"x").unwrap();
    rig.shed.answer(Method::Send, json!({}));
    rig.shed.hold(Method::Upload, None);
    rig.hub.send(&id, B, vec![file]).unwrap();
    let uploads = || rig.shed.seen().iter().any(|(m, _)| *m == Method::Upload);
    until("the upload", || uploads().then_some(()));
    send(&rig, &id, C, false);
    let task = joining(&rig, &id);
    assert!(!asks(&rig, &id, true, Nothing, || ()));
    rig.shed.fail(Method::Upload, error(Refused));
    rig.shed.release(Method::Upload, None);
    is(&rig, &id, Status::Failed);
    let record = rig.hub.world().live(&id).unwrap().record.clone();
    assert_eq!((record.first_free(), record.asked), (None, vec![]));
    rig.act("schedule.run", &[("id", &task)]).unwrap();
    until("the task", || (given(&rig, "Look for news") == 1).then_some(()));
    assert_eq!((given(&rig, C), queued(&rig, &id)), (0, vec![B.into(), C.into()]));
}

#[test]
fn stops_that_overlap_leave_one_mark_when_they_are_answered() {
    for (open, method) in [(true, Method::Kill), (false, Method::Send)] {
        let rig = rig();
        let id = if open { late_message(&rig).0 } else { working(&rig) };
        let marks = || rig.hub.world().live(&id).unwrap().record.asked.len();
        rig.shed.answer(Method::Send, json!({}));
        rig.shed.hold(method, None);
        std::thread::scope(|scope| {
            let stops: Vec<_> = (0..6).map(|_| scope.spawn(|| rig.hub.stop(&id))).collect();
            until("the taps", || (marks() == 6).then_some(()));
            if open {
                rig.shed.hang_up(method);
            }
            rig.shed.release(method, None);
            for stop in stops {
                assert_eq!(stop.join().unwrap().is_ok(), !open);
            }
        });
        assert_eq!(marks(), 1);
    }
}
