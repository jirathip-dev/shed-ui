use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::{Approval, Helper, Reach, Stand, Status};
use shed_ui_service::Hub;

use crate::answers::given;
use crate::astray::Fate;
use crate::control::now;
use crate::helpers::{Pair, pair};
use crate::late::is;
use crate::rig::{kept, serve, until};

pub const MORE: &str = "Now fix it";
const NEWS: &str = "News of the agents";

pub fn asks(pair: &Pair, thread: &str, question: &str) {
    let card = Approval {
        id: question.into(),
        tool: question.into(),
        ..Approval::default()
    };
    pair.there
        .hub
        .edit(thread, |r| {
            (r.thread.status, r.approval) = (Status::Approval, Some(card));
        })
        .unwrap();
}

pub fn answered(pair: &Pair, thread: &str) {
    pair.there
        .hub
        .edit(thread, |r| (r.thread.status, r.approval) = (Status::Working, None))
        .unwrap();
}

pub fn words(pair: &Pair) -> usize {
    let mut world = pair.here.hub.world();
    world.live(&pair.id).unwrap().record.words.len()
}

pub fn news(pair: &Pair) -> String {
    pair.told();
    until("the news", || {
        pair.here.prompts().into_iter().rev().find(|p| p.contains(NEWS))
    })
}

pub fn at_work() -> (Pair, String) {
    let pair = pair();
    let thread = pair.hands_over();
    pair.begins(&thread);
    assert_eq!(pair.look(), Stand::Working);
    (pair, thread)
}

pub fn finished() -> (Pair, String) {
    let (pair, thread) = at_work();
    pair.ends(&thread);
    assert_eq!((pair.look(), words(&pair)), (Stand::Done, 1));
    (pair, thread)
}

pub fn more(pair: &Pair) -> (bool, String) {
    let thread = pair.helper().thread.unwrap();
    let more = json!({"computer": pair.far, "thread": thread, "text": MORE});
    pair.agent.call("thread_send", &more)
}

pub fn ages(hub: &Hub, id: &str) {
    hub.edit(id, |r| {
        r.errands
            .values_mut()
            .for_each(|e| e.open.iter_mut().for_each(|s| s.at = 1));
    })
    .unwrap();
}

#[test]
fn a_second_question_is_told_although_nobody_saw_the_work_in_between() {
    let (pair, thread) = at_work();
    asks(&pair, &thread, "Push it");
    assert_eq!((pair.look(), words(&pair)), (Stand::NeedsYou, 1));
    answered(&pair, &thread);
    asks(&pair, &thread, "Merge it");
    assert_eq!((pair.look(), words(&pair)), (Stand::NeedsYou, 2));
    pair.look();
    assert_eq!(words(&pair), 2);
}

#[test]
fn two_questions_between_two_looks_are_two_and_only_the_open_one_needs_the_person() {
    let (pair, thread) = at_work();
    asks(&pair, &thread, "Push it");
    asks(&pair, &thread, "Merge it");
    assert_eq!((pair.look(), words(&pair)), (Stand::NeedsYou, 2));
    pair.turn_ends();
    let news = news(&pair);
    assert_eq!(
        news.matches("needs the person, who answers it there").count(),
        1,
        "{news}"
    );
    assert_eq!(news.matches("needed the person, but that is over").count(), 1, "{news}");
    assert_eq!(words(&pair), 0);
}

fn sends_with(fate: Fate) -> (Pair, Arc<Hub>, impl Sized) {
    let (pair, thread) = finished();
    pair.road.next("thread_send", fate);
    let (fine, said) = more(&pair);
    assert!(!fine && said.contains("so do not send it again"), "{said}");
    assert_eq!(pair.helper().stand, Stand::Starting);
    if fate == Fate::LoseAnswer {
        until("the far prompt", || (given(&pair.there, MORE) == 1).then_some(()));
    }
    pair.turn_ends();
    until("the first news", || (given(&pair.here, NEWS) == 1).then_some(()));
    pair.has_news();
    let there = serve(&pair.there.shed, &kept(&pair.there));
    pair.road.leads_to(&there.1);
    let here = serve(&pair.here.shed, &kept(&pair.here));
    let again = Arc::clone(&here.0);
    assert_eq!(again.world().thread(&pair.id).unwrap().helpers[0].thread, Some(thread));
    (pair, again, (there, here))
}

#[test]
fn a_message_to_a_finished_helper_is_asked_for_by_name_after_a_lost_answer_and_two_restarts() {
    let (pair, again, _alive) = sends_with(Fate::LoseAnswer);
    let stand = || again.world().thread(&pair.id).unwrap().helpers[0].stand;
    again.look_there(&pair.far, 0);
    assert!(
        matches!(stand(), Stand::Starting | Stand::Working | Stand::Failed),
        "{:?}",
        stand()
    );
    assert_eq!(given(&pair.there, MORE), 1);
    let left = again
        .world()
        .live(&pair.id)
        .unwrap()
        .record
        .errands
        .values()
        .next()
        .unwrap()
        .clone();
    assert!(left.open.is_empty(), "{left:?}");
}

#[test]
fn a_message_that_never_arrived_is_not_sent_again_and_the_agent_hears_that() {
    let (pair, again, _alive) = sends_with(Fate::Lose);
    let helper = || again.world().thread(&pair.id).unwrap().helpers[0].clone();
    again.look_there(&pair.far, 0);
    assert_eq!(helper().stand, Stand::Starting);
    ages(&again, &pair.id);
    again.look_there(&pair.far, 0);
    assert_eq!((helper().stand, given(&pair.there, MORE)), (Stand::Done, 0));
    pair.here.turn(&pair.id, NEWS, "Fine");
    let lost = "did not get a message from here";
    let news = until("the news", || {
        again.tell_of_helpers(now());
        let all = pair.here.prompts().into_iter().filter(|p| p.contains(NEWS));
        Some(all.collect::<String>()).filter(|all| all.contains(lost))
    });
    assert_eq!(news.matches("is done").count(), 1, "{news}");
    assert!(!news.contains(MORE), "news quotes nothing: {news}");
}

#[test]
fn a_repeated_message_from_a_computer_is_done_once() {
    let (pair, thread) = finished();
    let given_there = |token: &str| {
        let ask = json!({"thread": thread, "text": MORE, "once": "message 1"});
        crate::outside::call(&pair.there, token, "thread_send", &ask).unwrap();
    };
    let all: Value = pair.here.hub.world().db.get("computers").unwrap().unwrap();
    let token = all[0]["token"].as_str().unwrap();
    given_there(token);
    given_there(token);
    until("the prompt", || (given(&pair.there, MORE) == 1).then_some(()));
    assert_eq!(pair.there.hub.world().live(&thread).unwrap().record.queued(), [""; 0]);
}

#[test]
fn with_an_older_computer_a_lost_start_is_not_known_after_five_minutes_and_frees_its_place() {
    let pair = pair();
    pair.road.old.store(true, Ordering::SeqCst);
    pair.road.next("thread_start", Fate::Lose);
    assert!(!pair.agent.call("delegate", &pair.work(false)).0);
    assert_eq!(pair.look(), Stand::Starting);
    ages(&pair.here.hub, &pair.id);
    pair.look();
    let (helper, team) = (pair.helper(), pair.team());
    let words = format!("Not known whether it began on {}", helper.on);
    let row = &team.previous[0];
    assert!(!helper.runs() && row.word == "Not known", "{row:?}");
    assert!(row.note.as_ref().is_some_and(|n| n.starts_with(&words)), "{row:?}");
    assert_eq!(row.place, Some(format!("computer/{}", pair.far)));
    pair.turn_ends();
    let news = news(&pair);
    assert!(
        news.contains(&words) && news.contains("The tool threads with computer"),
        "{news}"
    );
    pair.look();
    assert_eq!(self::words(&pair), 0);
}

#[test]
fn with_an_older_computer_a_lost_message_is_not_known_either() {
    let (pair, _) = finished();
    pair.road.old.store(true, Ordering::SeqCst);
    pair.road.next("thread_send", Fate::Lose);
    assert!(!more(&pair).0);
    assert_eq!(pair.look(), Stand::Starting);
    ages(&pair.here.hub, &pair.id);
    pair.look();
    assert!(pair.helper().unknown && !pair.helper().runs());
    assert_eq!((words(&pair), given(&pair.there, MORE)), (2, 0));
    pair.look();
    assert_eq!(words(&pair), 2);
}

#[test]
fn a_message_that_wakes_a_helper_takes_a_place_like_a_new_one_and_a_refused_one_gives_it_back() {
    let (pair, _) = finished();
    let one = pair.helper();
    let running = |n: usize| {
        let clone = |n| Helper {
            id: format!("h{n}"),
            stand: Stand::Working,
            thread: Some(format!("t{n}")),
            ..one.clone()
        };
        pair.here
            .hub
            .edit(&pair.id, |r| {
                r.thread.helpers = std::iter::once(one.clone()).chain((0..n).map(clone)).collect();
            })
            .unwrap();
    };
    running(8);
    let (fine, said) = more(&pair);
    assert!(!fine && said.contains("8 agents already work for one thread"), "{said}");
    running(7);
    let thread = one.thread.clone().unwrap();
    let empty = json!({"computer": pair.far, "thread": thread, "text": " "});
    let (fine, said) = pair.agent.call("thread_send", &empty);
    assert!(!fine && said.contains("Give text"), "{said}");
    assert_eq!((pair.helper().stand, given(&pair.there, MORE)), (Stand::Done, 0));
    let (fine, said) = more(&pair);
    assert!(fine, "{said}");
    assert!(pair.helper().runs());
}

#[test]
fn every_helper_is_looked_at_however_many_there_are() {
    let (pair, thread) = at_work();
    let from: String = pair.there.hub.world().live(&thread).unwrap().record.by.clone().unwrap();
    let names = (0..101).map(|n| format!("start {from} helper h{n}"));
    pair.there.hub.edit(&thread, |r| r.took.extend(names)).unwrap();
    pair.here
        .hub
        .edit(&pair.id, |r| {
            let (helper, errand) = (r.thread.helpers[0].clone(), r.errands.values().next().unwrap().clone());
            r.thread.helpers = (0..101)
                .map(|n| Helper {
                    id: format!("h{n}"),
                    ..helper.clone()
                })
                .collect();
            r.errands = (0..101).map(|n| (format!("h{n}"), errand.clone())).collect();
        })
        .unwrap();
    pair.ends(&thread);
    pair.look();
    let all = pair.here.hub.world().thread(&pair.id).unwrap().helpers.clone();
    let done = all.iter().filter(|h| h.stand == Stand::Done).count();
    assert_eq!((done, words(&pair)), (101, 101));
}

#[test]
fn a_computer_that_is_back_after_a_day_answers_for_all_its_helpers() {
    let (pair, _) = finished();
    pair.road.shut.store(true, Ordering::SeqCst);
    pair.look();
    assert!(pair.helper().lost.is_some());
    pair.here
        .hub
        .edit(&pair.id, |r| r.thread.helpers[0].since -= 3 * 86_400)
        .unwrap();
    let saved = |hub: &Hub| {
        let world = hub.world();
        world
            .db
            .records()
            .unwrap()
            .into_iter()
            .find(|r| r.thread.id == pair.id)
            .unwrap()
    };
    assert_eq!(saved(&pair.here.hub).thread.helpers[0].lost, None);
    pair.road.shut.store(false, Ordering::SeqCst);
    until("the answer", || {
        pair.here.hub.look_there(&pair.far, 0);
        pair.helper().lost.is_none().then_some(())
    });
    assert_eq!((pair.helper().stand, words(&pair)), (Stand::Done, 1));
}

#[test]
fn a_result_is_told_also_when_its_helper_left_the_list_in_a_long_turn() {
    let (pair, thread) = finished();
    pair.here
        .hub
        .edit(&pair.id, |r| {
            let one = r.thread.helpers[0].clone();
            r.thread.helpers.extend((0..49).map(|n| Helper {
                id: format!("h{n}"),
                ..one.clone()
            }));
        })
        .unwrap();
    let new = pair.hands_over_again();
    let list = pair.here.hub.world().thread(&pair.id).unwrap().helpers.clone();
    assert_eq!((list.len(), list.iter().any(|h| h.id == one_of(&pair))), (50, false));
    assert_eq!(list.last().unwrap().thread.as_ref(), Some(&new));
    pair.turn_ends();
    let news = news(&pair);
    assert!(
        news.contains(&format!("thread {thread})")) && news.contains("is done"),
        "{news}"
    );
}

fn one_of(pair: &Pair) -> String {
    let mut world = pair.here.hub.world();
    let record = &world.live(&pair.id).unwrap().record;
    record.words[0].helper.clone()
}

#[test]
fn a_question_of_a_computer_that_is_forgotten_is_told_to_nobody() {
    let (pair, thread) = at_work();
    asks(&pair, &thread, "Push it");
    assert_eq!((pair.look(), words(&pair)), (Stand::NeedsYou, 1));
    pair.here.act("computer.forget", &[("id", &pair.far)]).unwrap();
    assert_eq!((words(&pair), pair.helper().apart), (0, true));
    pair.turn_ends();
    assert_eq!(pair.told(), 0);
    let asks = || {
        let shown = pair.here.session.store().raised(&Reach::Here);
        shown.iter().any(|t| t.status == Status::Approval)
    };
    until("the app to know", || (!asks()).then_some(()));
}

#[test]
fn a_thread_stays_while_a_helper_is_away_or_something_is_still_to_be_told() {
    let (pair, thread) = at_work();
    pair.turn_ends();
    pair.road.shut.store(true, Ordering::SeqCst);
    pair.look();
    let args = [("thread", pair.id.as_str()), ("computer", pair.far.as_str())];
    let no = || pair.here.act("move.to", &args).unwrap_err().to_string();
    let why = no();
    assert!(
        why.contains("Slow tests") && why.contains("does not answer now"),
        "{why}"
    );
    pair.road.shut.store(false, Ordering::SeqCst);
    pair.ends(&thread);
    assert_eq!((pair.look(), words(&pair)), (Stand::Done, 1));
    let why = no();
    assert!(why.contains("was not told yet"), "{why}");
}

#[test]
fn a_helper_that_comes_in_while_a_move_begins_keeps_the_thread_here() {
    let (pair, _) = finished();
    pair.here.hub.edit(&pair.id, |r| r.words.clear()).unwrap();
    pair.turn_ends();
    is(&pair.here, &pair.id, Status::Idle);
    pair.here.shed.hold(Method::Rm, None);
    let closes = || pair.here.shed.seen().iter().any(|(m, _)| *m == Method::Rm);
    let args = [("thread", pair.id.as_str()), ("computer", pair.far.as_str())];
    let gone = std::thread::scope(|scope| {
        let going = scope.spawn(|| pair.here.act("move.to", &args));
        until("the last moment", || closes().then_some(()));
        pair.here
            .hub
            .edit(&pair.id, |r| r.thread.helpers[0].stand = Stand::Working)
            .unwrap();
        pair.here.shed.release(Method::Rm, None);
        going.join().unwrap()
    });
    let why = gone.unwrap_err().to_string();
    assert!(why.contains("Agents still work for this thread"), "{why}");
    assert_eq!(pair.here.hub.world().thread(&pair.id).unwrap().moved, None);
}

#[test]
fn an_old_offer_to_stop_leaves_the_new_work_of_the_same_helper_alone() {
    let (pair, thread) = at_work();
    let offer = |pair: &Pair| {
        let offer = pair.team().offers.remove(0);
        let args: Vec<(String, String)> = offer.args.into_iter().map(|a| (a.key, a.value)).collect();
        (offer.act, args)
    };
    let tap = |(act, args): &(String, Vec<(String, String)>)| {
        let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        pair.here.act(act, &args).unwrap().text.unwrap()
    };
    pair.here.hub.stop(&pair.id).unwrap();
    pair.turn_ends();
    let old = offer(&pair);
    pair.ends(&thread);
    crate::queue::send(&pair.there, &thread, MORE, false);
    until("the far prompt", || (given(&pair.there, MORE) == 1).then_some(()));
    pair.there
        .emit(&thread, json!({"event": "turn", "prompt": MORE, "agent": []}));
    is(&pair.there, &thread, Status::Working);
    pair.look();
    assert!(pair.helper().left && pair.helper().runs());
    let busy = || pair.there.hub.world().live(&thread).unwrap().record.asked.is_empty();
    assert_eq!(tap(&old), "None of them is still at that work");
    assert!(busy());
    assert_eq!(tap(&offer(&pair)), "Told one agent to stop");
    assert!(!busy());
    let before = words(&pair);
    let end = json!({"event": "reply", "text": "", "stop_reason": "cancelled"});
    pair.there.emit(&thread, end);
    is(&pair.there, &thread, Status::Idle);
    assert_eq!((pair.look(), words(&pair)), (Stand::Stopped, before));
    assert_eq!(pair.team().previous[0].word, "Stopped");
}

#[test]
fn what_the_agent_read_itself_is_not_told_but_a_later_event_is() {
    let (pair, thread) = at_work();
    asks(&pair, &thread, "Push it");
    let read = json!({"computer": pair.far, "thread": thread});
    assert!(pair.agent.call("thread_read", &read).0);
    assert_eq!((pair.look(), words(&pair)), (Stand::NeedsYou, 0));
    asks(&pair, &thread, "Merge it");
    pair.look();
    assert_eq!(words(&pair), 1);
    assert!(pair.agent.call("thread_read", &read).0);
    assert_eq!(words(&pair), 0);
}

#[test]
fn what_somebody_did_there_after_the_end_is_not_told_as_the_answer_to_a_later_message() {
    let (pair, thread) = finished();
    crate::queue::send(&pair.there, &thread, "Look again", false);
    until("the prompt", || (given(&pair.there, "Look again") == 1).then_some(()));
    pair.there.finish(&thread, "Look again", "Nothing new");
    assert_eq!((pair.look(), words(&pair)), (Stand::Done, 1));
    assert!(more(&pair).0);
    until("the far prompt", || (given(&pair.there, MORE) == 1).then_some(()));
    pair.look();
    assert_eq!(words(&pair), 1);
    pair.there.finish(&thread, MORE, "Fixed");
    assert_eq!((pair.look(), words(&pair)), (Stand::Done, 2));
}

#[test]
fn the_agent_hears_when_somebody_stopped_its_helper_there() {
    let (pair, thread) = at_work();
    let end = json!({"event": "reply", "text": "", "stop_reason": "cancelled"});
    pair.there.emit(&thread, end);
    is(&pair.there, &thread, Status::Idle);
    pair.look();
    pair.turn_ends();
    let news = news(&pair);
    assert!(news.contains("was stopped there before it was done"), "{news}");
}
