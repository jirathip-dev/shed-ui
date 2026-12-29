use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::json;
use shed_ui_core::{Stand, Status};
use shed_ui_service::{Hub, now};

use crate::astray::Fate;
use crate::control::{LATE, call, control, forgets};
use crate::heard::{sent, tells};
use crate::helpers::{Pair, pair};
use crate::late::is;
use crate::rig::{kept, serve};

const ASKS: &str = "needs the person, who can answer it only on ";

fn lines(hub: &Hub) -> usize {
    let world = hub.world();
    world.ledger.lines.iter().filter(|l| l.far.is_some()).count()
}

fn news(pair: &Pair, hub: &Arc<Hub>, control: &str, at: u64) -> Vec<String> {
    let before = sent(&pair.here).len();
    tells(&pair.here, hub, control, at);
    let new = sent(&pair.here).split_off(before);
    let all = new.iter().flat_map(|(_, text)| text.lines());
    all.filter(|l| l.contains("its agent ")).map(str::to_owned).collect()
}

fn watched() -> (Pair, String, String) {
    let pair = pair();
    let control = control(&pair.here);
    forgets(&pair.here);
    let thread = pair.hands_over();
    pair.begins(&thread);
    assert_eq!((pair.look(), lines(&pair.here.hub)), (Stand::Working, 0));
    (pair, control, thread)
}

fn stands(pair: &Pair, thread: &str, status: Status) {
    pair.there.hub.edit(thread, |r| r.thread.status = status).unwrap();
}

fn asks(pair: &Pair, thread: &str) {
    stands(pair, thread, Status::Approval);
    assert_eq!(pair.look(), Stand::NeedsYou);
}

#[test]
fn the_control_thread_hears_once_when_an_agent_elsewhere_asks_and_not_when_it_is_done() {
    let (pair, control, thread) = watched();
    let hub = &pair.here.hub;
    asks(&pair, &thread);
    pair.look();
    let on = pair.helper().on;
    let heard = news(&pair, hub, &control, now() + LATE);
    assert_eq!(heard.len(), 1, "{heard:?}");
    let own = hub.world().thread(&pair.id).unwrap().link();
    let line = format!("- {own}: its agent [Slow tests](");
    assert!(heard[0].starts_with(&line), "{heard:?}");
    assert!(
        heard[0].contains(&thread) && heard[0].ends_with(&format!("{ASKS}{on}")),
        "{heard:?}"
    );
    pair.look();
    assert_eq!(news(&pair, hub, &control, now() + 2 * LATE), [""; 0]);
    stands(&pair, &thread, Status::Working);
    assert_eq!(pair.look(), Stand::Working);
    pair.ends(&thread);
    assert_eq!(pair.look(), Stand::Done);
    assert_eq!(
        lines(hub),
        0,
        "that a helper is done is told to the thread it works for"
    );
}

#[test]
fn news_of_an_agent_elsewhere_outlives_a_restart_and_is_told_once() {
    for heard_before in [true, false] {
        let (pair, control, thread) = watched();
        if heard_before {
            asks(&pair, &thread);
            assert_eq!(lines(&pair.here.hub), 1);
        }
        let data = kept(&pair.here);
        if !heard_before {
            stands(&pair, &thread, Status::Approval);
        }
        let (again, ..) = &serve(&pair.here.shed, &data);
        for _ in 0..2 {
            again.look_there(&pair.far, 0);
            assert_eq!(lines(again), 1, "{heard_before}");
        }
        let heard = news(&pair, again, &control, now() + LATE);
        assert!(heard.len() == 1 && heard[0].contains(ASKS), "{heard:?}");
        again.look_there(&pair.far, 0);
        assert_eq!(lines(again), 0);
        assert_eq!(news(&pair, again, &control, now() + 2 * LATE), [""; 0]);
    }
}

#[test]
fn a_broken_link_or_a_stop_is_no_news_and_what_is_over_says_so() {
    let (pair, control, thread) = watched();
    let hub = &pair.here.hub;
    pair.road.shut.store(true, Ordering::SeqCst);
    assert_eq!((pair.look(), lines(hub)), (Stand::Working, 0));
    pair.road.shut.store(false, Ordering::SeqCst);
    assert_eq!((pair.look(), lines(hub)), (Stand::Working, 0));
    asks(&pair, &thread);
    pair.road.shut.store(true, Ordering::SeqCst);
    assert_eq!((pair.look(), lines(hub)), (Stand::NeedsYou, 1));
    pair.road.shut.store(false, Ordering::SeqCst);
    assert_eq!((pair.look(), lines(hub)), (Stand::NeedsYou, 1));
    stands(&pair, &thread, Status::Working);
    pair.look();
    pair.there.emit(
        &thread,
        json!({"event": "reply", "text": "", "stop_reason": "cancelled"}),
    );
    is(&pair.there, &thread, Status::Idle);
    assert_eq!((pair.look(), lines(hub)), (Stand::Stopped, 1));
    let heard = news(&pair, hub, &control, now() + LATE);
    assert!(
        heard.len() == 1 && heard[0].ends_with("needed the person, but that is over"),
        "{heard:?}"
    );
    pair.here.act("computer.forget", &[("id", &pair.far)]).unwrap();
    assert_eq!((pair.look(), lines(hub)), (Stand::Stopped, 0));
}

#[test]
fn an_agent_elsewhere_that_failed_is_news_unless_somebody_took_it_away() {
    let (pair, control, thread) = watched();
    let hub = &pair.here.hub;
    stands(&pair, &thread, Status::Failed);
    assert_eq!((pair.look(), lines(hub)), (Stand::Failed, 1));
    let heard = news(&pair, hub, &control, now() + LATE);
    assert!(heard.len() == 1 && heard[0].ends_with(" failed"), "{heard:?}");

    let (pair, _, thread) = watched();
    pair.there.hub.delete_thread(&thread, false).unwrap();
    assert_eq!((pair.look(), lines(&pair.here.hub)), (Stand::Failed, 0));

    pair.road.next("thread_start", Fate::Lose);
    assert!(!pair.agent.call("delegate", &pair.work(false)).0);
    pair.here
        .hub
        .edit(&pair.id, |r| {
            r.errands
                .values_mut()
                .for_each(|e| e.open.iter_mut().for_each(|s| s.at = 1));
        })
        .unwrap();
    pair.look();
    assert_eq!(lines(&pair.here.hub), 1);
}

#[test]
fn who_may_be_told_of_what_counts_for_agents_elsewhere_too() {
    let (pair, _, thread) = watched();
    let hub = &pair.here.hub;
    let hears = |on: &str| {
        let kinds = [("fails", "false"), ("limit", "false"), ("done", "false"), ("asks", on)];
        pair.here
            .act("control.hear", &[&kinds[..], &[("every", "1")]].concat())
            .unwrap();
    };
    hears("false");
    asks(&pair, &thread);
    assert_eq!(lines(hub), 0);
    hears("true");
    pair.look();
    assert_eq!(lines(hub), 0);
    pair.ends(&thread);
    assert_eq!((pair.look(), lines(hub)), (Stand::Done, 0));

    let (pair, control, thread) = watched();
    let mute = json!({"mute": [pair.id]});
    assert!(call(&pair.here, &control, "control_hear", &mute).0);
    asks(&pair, &thread);
    assert_eq!(lines(&pair.here.hub), 0);
}
