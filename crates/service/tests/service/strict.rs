use std::sync::atomic::Ordering;

use serde_json::{Value, json};
use shed_ui_core::{Limit, Stand, Status};
use shed_ui_service::{Hub, now};

use crate::answers::given;
use crate::astray::Fate;
use crate::control::{control, forgets};
use crate::errands::{MORE, ages, answered, asks, at_work, finished, more, news, words};
use crate::helpers::Pair;
use crate::late::is;
use crate::own::Agent;
use crate::queue::send;
use crate::rig::{Rig, kept, rows, serve, until};

const AFTER: &str = "And write it down";

fn message(pair: &Pair, text: &str) -> bool {
    let thread = pair.helper().thread.unwrap();
    let ask = json!({"computer": pair.far, "thread": thread, "text": text});
    pair.agent.call("thread_send", &ask).0
}

fn stops_at_a_limit(pair: &Pair, thread: &str) {
    let end = json!({"event": "reply", "text": "No", "stop_reason": "rate_limited"});
    pair.there.emit(thread, end);
    is(&pair.there, thread, Status::Idle);
}

#[test]
fn an_agent_that_goes_on_after_a_usage_limit_is_followed_until_it_rests() {
    let (pair, thread) = at_work();
    stops_at_a_limit(&pair, &thread);
    pair.there
        .hub
        .edit(&thread, |r| {
            r.thread.limit = Some(Limit {
                resume: Some(now() + 9_000),
                ..Limit::default()
            });
        })
        .unwrap();
    assert_eq!((pair.look(), pair.helper().runs()), (Stand::Working, true));
    assert!(pair.there.hub.working(&thread).unwrap(), "who waits for it waits on");
    let before = words(&pair);
    send(&pair.there, &thread, "Go on", false);
    until("the prompt", || (given(&pair.there, "Go on") == 1).then_some(()));
    pair.there.finish(&thread, "Go on", "Found it");
    assert_eq!((pair.look(), words(&pair)), (Stand::Done, before + 1));
}

#[test]
fn a_failed_turn_with_a_message_behind_it_is_not_the_end() {
    let (pair, thread) = at_work();
    send(&pair.there, &thread, AFTER, false);
    let stand = |failed: bool| {
        pair.there
            .hub
            .edit(&thread, |r| {
                r.thread.status = if failed { Status::Failed } else { Status::Working };
                r.due = failed;
            })
            .unwrap();
        pair.look()
    };
    assert_eq!((stand(true), words(&pair)), (Stand::Working, 0));
    stand(false);
    pair.there.hub.edit(&thread, |r| r.held.clear()).unwrap();
    assert_eq!((stand(true), words(&pair)), (Stand::Failed, 1));
}

#[test]
fn a_message_that_was_lost_while_the_agent_worked_is_told_after_its_turn_ended() {
    let (pair, thread) = at_work();
    pair.road.next("thread_send", Fate::Lose);
    assert!(!message(&pair, MORE));
    pair.ends(&thread);
    assert_eq!((pair.look(), words(&pair)), (Stand::Starting, 1));
    ages(&pair.here.hub, &pair.id);
    pair.road.next("thread_send", Fate::Lose);
    assert!(!message(&pair, AFTER));
    assert_eq!((pair.look(), words(&pair)), (Stand::Starting, 2));
    let left = {
        let mut world = pair.here.hub.world();
        world.live(&pair.id).unwrap().record.errands.clone()
    };
    let open: Vec<String> = left.into_values().flat_map(|e| e.open).map(|s| s.words).collect();
    assert_eq!(open, [AFTER]);
    pair.turn_ends();
    let news = news(&pair);
    assert!(
        news.contains("is done") && news.matches("did not get a message").count() == 1,
        "{news}"
    );
    assert!(!news.contains(MORE) && !news.contains(AFTER), "{news}");
}

#[test]
fn events_push_out_no_name_and_wait_for_none() {
    let (pair, thread) = at_work();
    pair.road.next("thread_send", Fate::Lose);
    assert!(!message(&pair, AFTER));
    asks(&pair, &thread, "Push it");
    assert_eq!((pair.look(), words(&pair)), (Stand::NeedsYou, 1));
    pair.road.next("thread_send", Fate::LoseAnswer);
    assert!(!message(&pair, MORE));
    let arrived = || {
        let mut world = pair.there.hub.world();
        let queued = world.live(&thread).unwrap().record.queued();
        queued.contains(&MORE.to_owned())
    };
    until("the message", || arrived().then_some(()));
    for _ in 0..205 {
        answered(&pair, &thread);
        asks(&pair, &thread, "Push it");
    }
    pair.there
        .hub
        .edit(&thread, |r| {
            let from = r.by.clone().unwrap();
            for n in 0..290 {
                r.note_name(Some(&format!("phone {n}")));
                r.note_name(Some(&format!("start {from} message {n}")));
            }
        })
        .unwrap();
    pair.look();
    let mut world = pair.here.hub.world();
    let errand = world
        .live(&pair.id)
        .unwrap()
        .record
        .errands
        .values()
        .next()
        .unwrap()
        .clone();
    let open: Vec<&str> = errand.open.iter().map(|s| s.words.as_str()).collect();
    assert_eq!(open, [AFTER]);
}

fn may_go(pair: &Pair) -> bool {
    pair.here.hub.world().held_by_helpers(&pair.id).is_ok()
}

fn left(pair: &Pair) {
    pair.look();
    let (helper, team) = (pair.helper(), pair.team());
    assert!(helper.apart && !helper.runs() && helper.lost.is_none(), "{helper:?}");
    assert_eq!((team.running.len(), team.previous.len()), (0, 1));
    assert!(may_go(pair));
}

#[test]
fn a_link_that_may_not_watch_any_more_lets_its_helpers_go() {
    let (pair, _) = at_work();
    assert!(!may_go(&pair));
    let id = pair.there.hub.outsiders()[0].id.clone();
    pair.there.act("outside.remove", &[("id", &id)]).unwrap();
    left(&pair);

    let (pair, thread) = at_work();
    asks(&pair, &thread, "Push it");
    pair.look();
    pair.road.old.store(true, Ordering::SeqCst);
    let id = pair.there.hub.outsiders()[0].id.clone();
    pair.there.act("outside.remove", &[("id", &id)]).unwrap();
    left(&pair);
    left(&pair);
    assert_eq!(words(&pair), 0, "an older computer only refuses the reading");

    let (pair, _) = at_work();
    crate::computers::link(&pair.here, &pair.there, "read");
    left(&pair);
}

#[test]
fn a_message_of_another_thread_is_followed_for_the_one_that_started_the_agent() {
    let (pair, thread) = finished();
    let project = pair.here.hub.snapshot().projects[0].clone();
    let other = pair.here.start(&project, false).id;
    let agent = Agent::of(&pair.here, &other);
    let ask = json!({"computer": pair.far, "thread": thread, "text": MORE});
    pair.road.next("thread_send", Fate::LoseAnswer);
    let (fine, said) = agent.call("thread_send", &ask);
    assert!(!fine && said.contains("The thread that it works for is told"), "{said}");
    assert_eq!(pair.helper().stand, Stand::Starting);
    until("the far prompt", || (given(&pair.there, MORE) == 1).then_some(()));
    pair.look();
    pair.there.finish(&thread, MORE, "Fixed");
    assert_eq!((pair.look(), words(&pair)), (Stand::Done, 2));
    let mut world = pair.here.hub.world();
    assert_eq!(world.live(&other).unwrap().record.words.len(), 0);
    drop(world);

    let args = [("computer", pair.far.as_str()), ("thread", &thread), ("text", AFTER)];
    pair.here.act("far.send", &args).unwrap();
    assert!(pair.helper().runs(), "the person's message is followed too");
}

#[test]
fn what_is_left_of_a_computer_that_was_forgotten_halfway_goes_at_the_next_start() {
    let (pair, thread) = at_work();
    control(&pair.here);
    forgets(&pair.here);
    asks(&pair, &thread, "Push it");
    assert_eq!((pair.look(), words(&pair)), (Stand::NeedsYou, 1));
    pair.here.hub.world().db.set("computers", &json!([])).unwrap();
    let (again, ..) = serve(&pair.here.shed, &kept(&pair.here));
    let mut world = again.world();
    assert!(world.ledger.lines.iter().all(|l| l.far.is_none()));
    let record = world.live(&pair.id).unwrap().record.clone();
    assert!(record.words.is_empty() && record.thread.helpers[0].apart);
    drop(world);
    again.world().follow_links().unwrap();
}

#[test]
fn numbers_that_went_back_there_begin_again_from_how_it_stands_now() {
    let (pair, thread) = at_work();
    asks(&pair, &thread, "Push it");
    assert_eq!((pair.look(), words(&pair)), (Stand::NeedsYou, 1));
    pair.there
        .hub
        .edit(&thread, |r| {
            r.log.truncate(1);
            r.log[0].n = 5;
        })
        .unwrap();
    pair.look();
    assert_eq!(words(&pair), 1, "it stands as before");
    answered(&pair, &thread);
    pair.ends(&thread);
    assert_eq!((pair.look(), words(&pair)), (Stand::Done, 2));

    let (pair, thread) = at_work();
    asks(&pair, &thread, "Push it");
    pair.look();
    pair.ends(&thread);
    pair.there
        .hub
        .edit(&thread, |r| {
            r.log.truncate(1);
            r.log[0].n = 5;
        })
        .unwrap();
    assert_eq!((pair.look(), words(&pair)), (Stand::Done, 2), "nobody heard of the end");
}

#[test]
fn an_agent_on_an_older_computer_that_was_read_when_it_was_done_is_over() {
    let (pair, thread) = at_work();
    pair.road.old.store(true, Ordering::SeqCst);
    pair.look();
    pair.ends(&thread);
    let read = json!({"computer": pair.far, "thread": thread});
    assert!(pair.agent.call("thread_read", &read).0);
    assert_eq!((pair.helper().stand, pair.helper().runs()), (Stand::Done, false));
    pair.look();
    assert_eq!(words(&pair), 0);
    assert!(more(&pair).0);
    until("the far prompt", || (given(&pair.there, MORE) == 1).then_some(()));
    pair.there.finish(&thread, MORE, "Fixed");
    assert_eq!(
        (pair.look(), words(&pair)),
        (Stand::Done, 1),
        "quick, but it was at work"
    );
}

fn cancelled(rig: &Rig, id: &str) {
    rig.emit(id, json!({"event": "reply", "text": "", "stop_reason": "cancelled"}));
    is(rig, id, Status::Idle);
}

#[test]
fn an_agent_and_the_page_read_that_a_thread_was_stopped_here_and_elsewhere() {
    let (pair, thread) = at_work();
    cancelled(&pair.there, &thread);
    let tool = |name: &str, given: Value| {
        let (fine, said) = pair.agent.call(name, &given);
        assert!(fine, "{said}");
        said
    };
    for wait in [false, true] {
        let said = tool(
            "thread_read",
            json!({"computer": pair.far, "thread": thread, "wait": wait}),
        );
        assert!(said.contains("\": stopped\n"), "{said}");
    }
    let page = pair.here.page(&format!("far/{}/{thread}", pair.far));
    assert_eq!(rows(&page)[0].tags[0].text, "Stopped");

    let said = tool("delegate", json!({"prompt": "Count the files", "wait": false}));
    let here = said.rsplit(' ').next().unwrap();
    crate::late::handed(&pair.here, here, "Count the files");
    pair.here
        .emit(here, json!({"event": "turn", "prompt": "Count the files", "agent": []}));
    is(&pair.here, here, Status::Working);
    cancelled(&pair.here, here);
    let said = tool("thread_read", json!({"thread": here}));
    assert!(said.contains("\": stopped\n"), "{said}");
    pair.here.hub.edit(here, |r| r.began = 0).unwrap();
    let said = tool("thread_read", json!({"thread": here}));
    assert!(said.contains("\": done\n"), "no turn of it ran here: {said}");
}

#[test]
fn reading_a_thread_there_does_not_clear_what_it_cannot_show() {
    let (pair, thread) = at_work();
    pair.road.next("thread_send", Fate::Lose);
    assert!(!message(&pair, MORE));
    ages(&pair.here.hub, &pair.id);
    pair.ends(&thread);
    assert_eq!((pair.look(), words(&pair)), (Stand::Done, 2));
    let read = json!({"computer": pair.far, "thread": thread});
    assert!(pair.agent.call("thread_read", &read).0);
    assert_eq!(words(&pair), 1);
    pair.turn_ends();
    let news = news(&pair);
    assert!(
        news.contains("did not get a message from here") && !news.contains("is done"),
        "{news}"
    );
}

#[test]
fn what_an_agent_asked_is_told_to_nobody_once_the_link_may_not_watch() {
    for revoked in [true, false] {
        let (pair, thread) = at_work();
        control(&pair.here);
        forgets(&pair.here);
        asks(&pair, &thread, "Push it");
        assert_eq!((pair.look(), words(&pair)), (Stand::NeedsYou, 1));
        if revoked {
            let id = pair.there.hub.outsiders()[0].id.clone();
            pair.there.act("outside.remove", &[("id", &id)]).unwrap();
            pair.look();
        } else {
            crate::computers::link(&pair.here, &pair.there, "read");
        }
        assert_eq!(words(&pair), 0, "{revoked}");
        let far = |hub: &Hub| hub.world().ledger.lines.iter().any(|l| l.far.is_some());
        assert!(!far(&pair.here.hub), "{revoked}");
    }
}

#[test]
fn a_late_answer_of_a_start_settles_only_that() {
    let (pair, thread) = at_work();
    pair.road.next("thread_send", Fate::Lose);
    assert!(!message(&pair, MORE));
    let helper = pair.helper();
    pair.here.hub.began(&pair.id, &helper.id, &thread, 1).unwrap();
    let errand = {
        let mut world = pair.here.hub.world();
        world.live(&pair.id).unwrap().record.errands[&helper.id].clone()
    };
    assert_eq!((errand.open.len(), pair.helper().turn), (1, helper.turn));
}

#[test]
fn links_that_cannot_be_read_are_not_taken_for_none() {
    let (pair, thread) = at_work();
    asks(&pair, &thread, "Push it");
    assert_eq!((pair.look(), words(&pair)), (Stand::NeedsYou, 1));
    let good: Value = pair.here.hub.world().db.get("computers").unwrap().unwrap();
    pair.here.hub.world().db.set("computers", &json!("torn")).unwrap();
    assert!(pair.here.hub.world().follow_links().is_err());
    assert_eq!((words(&pair), pair.helper().apart), (1, false));
    let (again, ..) = serve(&pair.here.shed, &kept(&pair.here));
    let known = |hub: &Hub| {
        let mut world = hub.world();
        let record = &world.live(&pair.id).unwrap().record;
        (record.words.len(), record.thread.helpers[0].apart)
    };
    assert_eq!(known(&again), (1, false));
    again.world().db.set("computers", &good).unwrap();
    again.world().follow_links().unwrap();
    assert_eq!(known(&again), (1, false));
}

fn relinked_during_a_look(pair: &Pair, before_it_arrives: impl FnOnce()) {
    pair.road.waits.store(false, Ordering::SeqCst);
    std::thread::scope(|scope| {
        let door = pair.road.gate.lock().unwrap();
        let look = scope.spawn(|| pair.here.hub.look_there(&pair.far, 0));
        until("the look", || pair.road.waits.load(Ordering::SeqCst).then_some(()));
        assert_eq!(crate::computers::link(&pair.here, &pair.there, "full"), pair.far);
        before_it_arrives();
        drop(door);
        look.join().unwrap();
    });
}

#[test]
fn an_answer_over_a_link_that_was_made_anew_meanwhile_counts_for_nothing() {
    for (old, shut) in [(false, false), (true, false), (false, true)] {
        let (pair, thread) = at_work();
        relinked_during_a_look(&pair, || {
            pair.road.old.store(old, Ordering::SeqCst);
            pair.road.shut.store(shut, Ordering::SeqCst);
        });
        let helper = pair.helper();
        assert!(helper.runs() && helper.lost.is_none(), "{old} {shut} {helper:?}");
        pair.ends(&thread);
        assert_eq!((pair.look(), words(&pair)), (Stand::Done, 1), "{old} {shut}");
    }

    let (pair, thread) = at_work();
    asks(&pair, &thread, "Push it");
    pair.road.answered.store(true, Ordering::SeqCst);
    relinked_during_a_look(&pair, || ());
    assert_eq!(words(&pair), 0, "the next look over the new link brings it");
    assert_eq!((pair.look(), words(&pair)), (Stand::NeedsYou, 1));
}

#[test]
fn a_question_on_an_older_computer_stays_open_until_it_is_answered_there() {
    let (pair, thread) = at_work();
    pair.road.old.store(true, Ordering::SeqCst);
    asks(&pair, &thread, "Push it");
    for _ in 0..3 {
        assert_eq!((pair.look(), words(&pair)), (Stand::NeedsYou, 1));
    }
    assert!(more(&pair).0);
    for _ in 0..2 {
        assert_eq!(
            (pair.look(), words(&pair)),
            (Stand::NeedsYou, 1),
            "it is the same question"
        );
    }
    answered(&pair, &thread);
    assert_eq!((pair.look(), words(&pair)), (Stand::Working, 1));
    asks(&pair, &thread, "Merge it");
    for _ in 0..3 {
        assert_eq!((pair.look(), words(&pair)), (Stand::NeedsYou, 2));
    }
    pair.turn_ends();
    let news = news(&pair);
    assert_eq!(news.matches("needed the person, but that is over").count(), 1, "{news}");
    assert_eq!(
        news.matches("needs the person, who answers it there").count(),
        1,
        "{news}"
    );
    assert_eq!((pair.look(), words(&pair)), (Stand::NeedsYou, 0));
}
