use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::{Access, Deed, Doing, Helper, Reach, Reply, Stand, Status, Team, ThreadCall};
use shed_ui_service::Hub;

use crate::answers::{Answer::Done, given};
use crate::astray::{Fate, Road};
use crate::commands::{QUIET, check, later, state, waits};
use crate::computers::{begun, link, link_at, project};
use crate::control::now;
use crate::late::is;
use crate::over::queued;
use crate::own::Agent;
use crate::rig::{Rig, kept, rig, serve, until};
use crate::stops::asks;

const WORK: &str = "Find the slow test";
const NEWS: &str = "News of the agents";

pub struct Pair {
    pub here: Rig,
    pub there: Rig,
    pub road: Arc<Road>,
    pub far: String,
    pub id: String,
    pub agent: Agent,
}

pub fn pair() -> Pair {
    let (here, there) = (rig(), rig());
    project(&there);
    let (road, url) = Road::to(&there);
    let far = link_at(&here, &there, &url, "full");
    let id = begun(&here, Access::Ask);
    let agent = Agent::of(&here, &id);
    Pair {
        here,
        there,
        road,
        far,
        id,
        agent,
    }
}

fn helper(hub: &Hub, id: &str) -> Helper {
    hub.world().thread(id).unwrap().helpers[0].clone()
}

impl Pair {
    pub fn work(&self, wait: bool) -> Value {
        json!({"computer": self.far, "prompt": WORK, "worktree": false, "title": "Slow tests", "wait": wait})
    }

    pub fn hands_over(&self) -> String {
        let (fine, said) = self.agent.call("delegate", &self.work(false));
        assert!(fine && said.contains("You are told here when it is done"), "{said}");
        until("the far prompt", || (given(&self.there, WORK) == 1).then_some(()));
        self.helper().thread.unwrap()
    }

    pub fn hands_over_again(&self) -> String {
        let (fine, said) = self.agent.call("delegate", &self.work(false));
        assert!(fine, "{said}");
        until("the far prompt", || (given(&self.there, WORK) == 2).then_some(()));
        let all = self.here.hub.world().thread(&self.id).unwrap().helpers.clone();
        all.last().unwrap().thread.clone().unwrap()
    }

    pub fn helper(&self) -> Helper {
        helper(&self.here.hub, &self.id)
    }

    pub fn look(&self) -> Stand {
        self.here.hub.look_there(&self.far, 0);
        self.helper().stand
    }

    pub fn team(&self) -> Team {
        until("the same state", || {
            let now = self.here.hub.world().thread(&self.id).unwrap().clone();
            let store = self.here.session.store();
            (store.thread(&self.id) == Some(&now)).then(|| store.team(&self.id))
        })
    }

    /// End the turn here. News that waits then begins the next one at once
    pub fn turn_ends(&self) {
        let end = json!({"event": "reply", "text": "", "stop_reason": "end_turn"});
        self.here.emit(&self.id, end);
        let status = || self.here.hub.world().thread(&self.id).unwrap().status;
        until("the end", || (status() != Status::Working).then_some(()));
    }

    /// Wait until the agent here has the news that is on its way
    pub fn has_news(&self) {
        until("the news", || {
            let mut world = self.here.hub.world();
            let out = world.live(&self.id).unwrap().record.out.clone();
            out.is_none_or(|o| o.handed || !o.prompt.wakes()).then_some(())
        });
    }

    pub fn told(&self) -> usize {
        self.here.hub.tell_of_helpers(now());
        self.has_news();
        given(&self.here, NEWS)
    }

    pub fn ends(&self, thread: &str) {
        let end = json!({"event": "reply", "text": "", "stop_reason": "end_turn"});
        self.there.emit(thread, end);
        is(&self.there, thread, Status::Idle);
    }

    pub fn begins(&self, thread: &str) {
        let turn = json!({"event": "turn", "prompt": WORK, "agent": []});
        self.there.emit(thread, turn);
        is(&self.there, thread, Status::Working);
    }
}

#[test]
fn an_agent_elsewhere_is_listed_with_its_thread_and_its_end_is_told_once() {
    let pair = pair();
    let thread = pair.hands_over();
    assert_eq!(pair.look(), Stand::Starting);
    pair.begins(&thread);
    assert_eq!(pair.look(), Stand::Working);
    let team = pair.team();
    let row = &team.running[0];
    assert_eq!((team.count.as_str(), row.title.as_str()), ("1 running", "Slow tests"));
    assert!(row.who.starts_with("Claude on "), "{}", row.who);
    assert_eq!(row.place, Some(format!("far/{}/{thread}", pair.far)));
    pair.ends(&thread);
    assert_eq!(pair.look(), Stand::Done);
    assert_eq!((pair.told(), pair.team().previous.len()), (0, 1));
    assert_eq!(queued(&pair.here, &pair.id), [""; 0]);
    pair.turn_ends();
    pair.told();
    let news = until("the news", || {
        pair.here.prompts().into_iter().find(|p| p.contains(NEWS))
    });
    assert!(news.contains("is done") && news.contains(&thread), "{news}");
    let news = crate::rig::plain(&news);
    pair.here.finish(&pair.id, &news, "Fine");
    let (again, ..) = serve(&pair.here.shed, &kept(&pair.here));
    for hub in [&pair.here.hub, &again] {
        hub.look_there(&pair.far, 0);
        hub.tell_of_helpers(now());
        hub.send_left();
        assert_eq!(hub.world().thread(&pair.id).unwrap().status, Status::Idle);
    }
    assert_eq!(given(&pair.here, NEWS), 1);
}

#[test]
fn the_service_looks_and_tells_by_itself() {
    let pair = pair();
    let thread = pair.hands_over();
    pair.begins(&thread);
    pair.turn_ends();
    let seen = |hub: &Hub| {
        let mut world = hub.world();
        let errands = world.live(&pair.id).unwrap().record.errands.clone();
        errands.into_values().next().unwrap().seen
    };
    let hub = &pair.here.hub;
    assert_eq!(seen(hub), Stand::Starting, "nobody said yet that it works");
    until("the state", || {
        hub.mind_helpers();
        (pair.helper().stand == Stand::Working).then_some(())
    });
    pair.ends(&thread);
    until("the news", || {
        hub.mind_helpers();
        (given(&pair.here, NEWS) == 1).then_some(())
    });
    assert_eq!(pair.helper().stand, Stand::Done);
}

#[test]
fn what_ends_while_either_service_is_away_is_told_after_that() {
    let pair = pair();
    let thread = pair.hands_over();
    pair.begins(&thread);
    pair.turn_ends();
    let data = kept(&pair.here);
    pair.ends(&thread);
    let (_, url, ..) = &serve(&pair.there.shed, &kept(&pair.there));
    pair.road.leads_to(url);
    let (again, ..) = serve(&pair.here.shed, &data);
    assert_eq!(helper(&again, &pair.id).stand, Stand::Starting);
    again.look_there(&pair.far, 0);
    again.tell_of_helpers(now());
    assert_eq!(helper(&again, &pair.id).stand, Stand::Done);
    until("the news", || (given(&pair.here, NEWS) == 1).then_some(()));
    assert_eq!(pair.there.hub.snapshot().threads.len(), 1);
}

#[test]
fn a_question_there_shows_here_and_says_where_to_answer() {
    let pair = pair();
    let thread = pair.hands_over();
    pair.begins(&thread);
    pair.turn_ends();
    pair.there
        .hub
        .edit(&thread, |r| r.thread.status = Status::Approval)
        .unwrap();
    assert_eq!(pair.look(), Stand::NeedsYou);
    let team = pair.team();
    let on = &pair.helper().on;
    assert_eq!(team.running[0].note, Some(format!("Answer it on {on}")));
    let sections = pair.here.session.store().sections(&Reach::Here, "", None);
    assert_eq!(sections.open[0].status, Status::Approval);
    pair.told();
    let news = until("the news", || {
        pair.here.prompts().into_iter().find(|p| p.contains(NEWS))
    });
    assert!(news.contains("needs the person"), "{news}");
    pair.here.finish(&pair.id, &crate::rig::plain(&news), "Fine");
    assert_eq!((pair.look(), pair.told()), (Stand::NeedsYou, 1));
}

#[test]
fn a_broken_link_keeps_the_last_state_and_starts_nothing_again() {
    let pair = pair();
    let thread = pair.hands_over();
    pair.begins(&thread);
    assert_eq!(pair.look(), Stand::Working);
    pair.road.shut.store(true, Ordering::SeqCst);
    let known = pair.helper();
    assert_eq!(pair.look(), Stand::Working);
    let lost = pair.helper();
    assert_eq!((lost.since, lost.thread.as_ref()), (known.since, Some(&thread)));
    assert!(lost.lost.is_some() && pair.team().running[0].lost);
    pair.turn_ends();
    assert_eq!(pair.told(), 0);
    pair.road.shut.store(false, Ordering::SeqCst);
    assert_eq!(pair.look(), Stand::Working);
    assert_eq!(pair.helper().lost, None);
    pair.ends(&thread);
    assert_eq!((pair.look(), pair.there.hub.snapshot().threads.len()), (Stand::Done, 1));
    pair.told();
    until("the news", || (given(&pair.here, NEWS) == 1).then_some(()));
}

#[test]
fn a_start_whose_answer_is_lost_is_found_again_and_not_repeated() {
    let pair = pair();
    pair.road.next("thread_start", Fate::LoseAnswer);
    let (fine, said) = pair.agent.call("delegate", &pair.work(false));
    assert!(!fine && said.contains("do not start it again"), "{said}");
    let before = pair.helper();
    assert_eq!((before.thread.as_ref(), before.stand), (None, Stand::Starting));
    let thread = until("the thread there", || {
        pair.there.hub.snapshot().threads.first().map(|t| t.id.clone())
    });
    until("the far prompt", || (given(&pair.there, WORK) == 1).then_some(()));
    for _ in 0..2 {
        assert_eq!(
            (pair.look(), pair.helper().thread),
            (Stand::Starting, Some(thread.clone()))
        );
    }
    let there = pair.there.hub.snapshot().threads.len();
    assert_eq!((there, given(&pair.there, WORK)), (1, 1));
}

#[test]
fn a_start_that_never_arrived_is_told_as_one_and_a_refused_one_is_not_listed() {
    let pair = pair();
    pair.road.next("thread_start", Fate::Lose);
    let (fine, said) = pair.agent.call("delegate", &pair.work(false));
    assert!(!fine && said.contains("do not start it again"), "{said}");
    assert_eq!(pair.look(), Stand::Starting);
    pair.here
        .hub
        .edit(&pair.id, |r| r.errands.values_mut().for_each(|e| e.open[0].at = 1))
        .unwrap();
    assert_eq!(pair.look(), Stand::Failed);
    pair.turn_ends();
    pair.told();
    let news = until("the news", || {
        pair.here.prompts().into_iter().find(|p| p.contains(NEWS))
    });
    assert!(news.contains("never started there"), "{news}");
    let mut wrong = pair.work(false);
    wrong["agent"] = json!("nobody");
    let (fine, said) = pair.agent.call("delegate", &wrong);
    assert!(!fine && said.contains("no such agent"), "{said}");
    assert_eq!(pair.here.hub.world().thread(&pair.id).unwrap().helpers.len(), 1);
}

fn wait_for_helper(pair: &Pair, meanwhile: impl FnOnce()) {
    let work = pair.work(true);
    let answer = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| pair.agent.call("delegate", &work));
        until("the far prompt", || (given(&pair.there, WORK) == 1).then_some(()));
        let thread = until("the far thread", || pair.helper().thread);
        meanwhile();
        pair.there.turn(&thread, WORK, "It is the login test");
        waiting.join().unwrap()
    });
    assert!(answer.0 && answer.1.contains("It is the login test"), "{answer:?}");
}

#[test]
fn an_answer_that_the_agent_waited_for_is_not_told_again() {
    let pair = pair();
    wait_for_helper(&pair, || ());
    pair.turn_ends();
    assert_eq!((pair.look(), pair.told()), (Stand::Done, 0));
    let thread = pair.helper().thread.unwrap();
    pair.there
        .hub
        .edit(&thread, |r| r.thread.status = Status::Failed)
        .unwrap();
    assert_eq!((pair.look(), pair.told()), (Stand::Done, 0));
}

#[test]
fn an_agent_that_gets_more_to_do_is_told_of_again() {
    let pair = pair();
    let thread = pair.hands_over();
    pair.there.turn(&thread, WORK, "It is the login test");
    is(&pair.there, &thread, Status::Idle);
    assert_eq!(pair.look(), Stand::Done);
    let read = json!({"computer": pair.far, "thread": thread});
    assert!(pair.agent.call("thread_read", &read).0);
    let more = json!({"computer": pair.far, "thread": thread, "text": "Now fix it"});
    assert!(pair.agent.call("thread_send", &more).0);
    assert_eq!(pair.helper().stand, Stand::Starting);
    until("the far prompt", || {
        (given(&pair.there, "Now fix it") == 1).then_some(())
    });
    pair.there.turn(&thread, "Now fix it", "Fixed");
    is(&pair.there, &thread, Status::Idle);
    pair.turn_ends();
    assert_eq!(pair.look(), Stand::Done);
    pair.told();
    until("the news", || (given(&pair.here, NEWS) == 1).then_some(()));
}

#[test]
fn a_stop_leaves_the_far_agents_at_work_offers_to_stop_them_and_wakes_nobody() {
    let pair = pair();
    let thread = pair.hands_over();
    pair.begins(&thread);
    assert_eq!(pair.look(), Stand::Working);
    assert_eq!(pair.team().offers.len(), 0);
    asks(&pair.here, &pair.id, false, Done, || {
        let (fine, said) = pair.agent.call("delegate", &pair.work(false));
        assert!(!fine && said.contains("The person stopped this turn"), "{said}");
    });
    assert_eq!(pair.helper().thread.as_ref(), Some(&thread));
    pair.turn_ends();
    let offers = pair.team().offers;
    assert_eq!(offers[0].name, "Stop the agent on the other computer");
    assert!(pair.there.hub.world().thread(&thread).unwrap().status.busy());
    let args: Vec<(&str, &str)> = offers[0]
        .args
        .iter()
        .map(|a| (a.key.as_str(), a.value.as_str()))
        .collect();
    let done = pair.here.act(&offers[0].act, &args).unwrap();
    assert_eq!(done.text.as_deref(), Some("Told one agent to stop"));
    pair.there.emit(
        &thread,
        json!({"event": "reply", "text": "", "stop_reason": "cancelled"}),
    );
    is(&pair.there, &thread, Status::Idle);
    assert_eq!((pair.look(), pair.told()), (Stand::Stopped, 0));
    assert!(pair.team().offers.is_empty() && pair.team().running.is_empty());
}

#[test]
fn what_ended_while_the_thread_was_stopped_is_told_when_the_person_goes_on() {
    let pair = pair();
    let thread = pair.hands_over();
    pair.here.hub.stop(&pair.id).unwrap();
    pair.turn_ends();
    pair.there.turn(&thread, WORK, "It is the login test");
    is(&pair.there, &thread, Status::Idle);
    assert_eq!((pair.look(), pair.told()), (Stand::Done, 0));
    crate::queue::send(&pair.here, &pair.id, "Go on then", false);
    until("the prompt", || (given(&pair.here, "Go on then") == 1).then_some(()));
    pair.here.turn(&pair.id, "Go on then", "Fine");
    until("the news", || (pair.told() == 1).then_some(()));
}

#[test]
fn far_agents_count_among_the_most_at_once_and_hold_a_move() {
    let pair = pair();
    let thread = pair.hands_over();
    pair.here
        .hub
        .edit(&pair.id, |r| {
            let one = r.thread.helpers[0].clone();
            r.thread.helpers = (0..8)
                .map(|n| Helper {
                    id: format!("h{n}"),
                    ..one.clone()
                })
                .collect();
        })
        .unwrap();
    let here = json!({"prompt": "Look here", "wait": false});
    for work in [&here, &pair.work(false)] {
        let (fine, said) = pair.agent.call("delegate", work);
        assert!(!fine && said.contains("8 agents already work for one thread"), "{said}");
    }
    pair.turn_ends();
    let args = [("thread", pair.id.as_str()), ("computer", pair.far.as_str())];
    let no = pair.here.act("move.to", &args).unwrap_err().to_string();
    assert!(no.contains("Agents still work for this thread"), "{no}");
    let Reply::Thread { thread: fork } = pair.here.call(ThreadCall::Fork {
        thread: pair.id.clone(),
        item: None,
    }) else {
        panic!()
    };
    assert_eq!(fork.helpers, []);
    assert_eq!(pair.there.hub.snapshot().threads[0].id, thread);
}

#[test]
fn an_older_shed_ui_there_is_asked_in_the_old_way() {
    let pair = pair();
    let thread = pair.hands_over();
    pair.road.old.store(true, Ordering::SeqCst);
    pair.begins(&thread);
    assert_eq!(pair.look(), Stand::Working);
    pair.ends(&thread);
    assert_eq!(pair.look(), Stand::Done);
    pair.turn_ends();
    pair.told();
    until("the news", || (given(&pair.here, NEWS) == 1).then_some(()));
}

fn asked(there: &Rig, token: &str, names: &[&str]) -> (u16, Value) {
    let known: serde_json::Map<String, Value> = names.iter().map(|n| ((*n).to_owned(), json!({}))).collect();
    let answer = reqwest::blocking::Client::new()
        .post(format!("{}/outside/helpers", there.url))
        .bearer_auth(token)
        .json(&json!({"wait": 0, "known": known}))
        .send()
        .unwrap();
    let status = answer.status().as_u16();
    (status, answer.json().unwrap_or_default())
}

#[test]
fn a_computer_hears_only_of_what_it_started_and_only_when_it_may_do_more_than_read() {
    let pair = pair();
    let thread = pair.hands_over();
    let name = format!("helper {}", pair.helper().id);
    let token = |rig: &Rig| {
        let all: Value = rig.hub.world().db.get("computers").unwrap().unwrap();
        all[0]["token"].as_str().unwrap().to_owned()
    };
    let (status, told) = asked(&pair.there, &token(&pair.here), &[&name, "helper other"]);
    assert_eq!((status, told["found"].as_object().unwrap().len()), (200, 1));
    assert_eq!(told["found"][&name]["thread"], thread.as_str());

    let other = rig();
    link(&other, &pair.there, "ask");
    let (status, told) = asked(&pair.there, &token(&other), &[&name]);
    assert_eq!((status, told["found"].as_object().unwrap().len()), (200, 0));

    link(&other, &pair.there, "read");
    assert_eq!(asked(&pair.there, &token(&other), &[&name]).0, 401);
    assert_eq!(asked(&pair.there, "wrong", &[&name]).0, 401);
    let app = crate::outside::enter(&pair.there, "full");
    assert_eq!(asked(&pair.there, &app, &[&name]).0, 401);

    pair.begins(&thread);
    let stand = |by: Option<String>| {
        let deed = Deed::Testing;
        let doing = Some(Doing {
            deed,
            ..Doing::default()
        });
        let mut world = pair.there.hub.world();
        world.keep(&thread, |r| (r.by, r.thread.doing) = (by, doing)).unwrap();
        drop(world);
        let (_, told) = asked(&pair.there, &token(&pair.here), &[&name]);
        told["found"][&name]["stand"].as_str().unwrap().to_owned()
    };
    let by = pair.there.hub.world().live(&thread).unwrap().record.by.clone();
    assert_eq!((stand(by), stand(None)), ("testing".into(), "working".into()));
    assert_eq!(
        pair.here.shed.seen().iter().filter(|(m, _)| *m == Method::Kill).count(),
        0
    );
}

#[test]
fn a_computer_that_is_no_longer_linked_keeps_what_was_known_and_runs_no_more() {
    let pair = pair();
    let thread = pair.hands_over();
    pair.begins(&thread);
    assert_eq!(pair.look(), Stand::Working);
    pair.here.act("computer.forget", &[("id", &pair.far)]).unwrap();
    assert_eq!(pair.look(), Stand::Working);
    let team = pair.team();
    assert_eq!((team.running.len(), team.previous[0].stand), (0, Stand::Working));
    assert_eq!(team.previous[0].place, None);
}

#[test]
fn an_agent_that_goes_on_by_itself_waits_for_its_helper_on_another_computer() {
    let pair = pair();
    let (here, id) = (&pair.here, &pair.id);
    state(here, id, &[check()]);
    crate::answers::ends(here, id);
    state(here, id, &[]);
    wait_for_helper(&pair, || assert!(waits(&later(here, id, QUIET))));
}

fn directs(pair: &Pair, computer: &str, target: &str, allowed: bool) {
    let mut work = json!({"prompt": "Check the build", "worktree": false, "computer": computer});
    let send = json!({"thread": target, "text": "Check the log", "computer": computer});
    let start = work.clone();
    work["wait"] = json!(false);
    for (name, given) in [("delegate", work), ("thread_send", send), ("thread_start", start)] {
        let (fine, said) = pair.agent.call(name, &given);
        assert_eq!(fine, allowed, "{name}: {said}");
        if !allowed {
            assert_eq!(said, "The person stopped this turn");
        }
    }
}

#[test]
fn a_settled_stop_refuses_late_work_here_and_away_until_the_person_goes_on() {
    let pair = pair();
    let (here, there, id) = (&pair.here, &pair.there, &pair.id);
    let far = pair.hands_over();
    pair.begins(&far);
    let near = here.start(&here.project(false), false).id;
    crate::over::begins(here, &near, "Fix the login page");
    here.hub.stop(id).unwrap();
    crate::over::tell(
        here,
        id,
        json!({"event": "reply", "text": "", "stop_reason": "cancelled"}),
    );
    is(here, id, Status::Idle);
    assert_eq!(here.hub.world().threads[id].record.asked.len(), 0);
    let count = || (here.hub.snapshot().threads.len(), there.hub.snapshot().threads.len());
    let before = count();
    let both = |allowed| {
        directs(&pair, "", &near, allowed);
        directs(&pair, &pair.far, &far, allowed);
    };
    both(false);
    assert_eq!(count(), before);
    for (rig, target) in [(here, &near), (there, &far)] {
        assert_eq!(queued(rig, target).len(), 0);
        assert_eq!(given(rig, "Check the log") + given(rig, "Check the build"), 0);
    }
    crate::queue::send(here, id, "Go on", false);
    crate::late::handed(here, id, "Go on");
    crate::over::begins(here, id, "Go on");
    both(true);
}

#[test]
fn a_linked_helper_keeps_the_source_of_its_stop() {
    let pair = pair();
    let thread = pair.hands_over();
    pair.begins(&thread);
    let stop = json!({"computer": pair.far, "thread": thread});
    let (fine, said) = pair.agent.call("thread_stop", &stop);
    assert!(fine, "{said}");
    crate::over::tell(
        &pair.there,
        &thread,
        json!({"event": "reply", "text": "", "stop_reason": "cancelled"}),
    );
    let world = pair.there.hub.world();
    let record = &world.threads[&thread].record;
    assert_eq!(record.held_stop().unwrap().reason(), "Another agent stopped this turn");
}
