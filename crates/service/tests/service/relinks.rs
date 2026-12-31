use std::sync::atomic::Ordering;

use serde_json::json;
use shed_ui_core::call::{Picked, StartThread};
use shed_ui_core::{Access, Contact, Limit, Reply, Stand, Status, ThreadCall};
use shed_ui_service::now;

use crate::astray::Road;
use crate::computers::{begun, code, link, link_at, project};
use crate::errands::{asks, at_work};
use crate::helpers::Pair;
use crate::late::is;
use crate::lists::{looks, picks, sent, trusts};
use crate::outside::{call, web};
use crate::own::Agent;
use crate::pushes::{Letters, apple, hear, made, phone, set};
use crate::queue::working;
use crate::rig::{Rig, rig, until};

const LONG_AGO: u64 = 100;

fn hears(rig: &Rig, far: &str) {
    until("the rows", || {
        rig.hub.mind_lists();
        let list = rig.hub.world().there.get(far).cloned()?;
        (list.contact == Contact::Online && list.threads.len() == 1).then_some(())
    });
}

#[test]
fn a_computer_that_is_forgotten_and_linked_again_shows_its_threads_at_once() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "read");
    begun(&there, Access::Ask);
    hears(&here, &far);
    ages(&there);
    std::thread::scope(|scope| {
        let waits = scope.spawn(|| here.hub.look_at_list(&far, 30));
        arrives(&there);
        here.act("computer.forget", &[("id", &far)]).unwrap();
        assert_eq!(link(&here, &there, "read"), far);
        waits.join().unwrap();
    });
    hears(&here, &far);
    there.hub.drop_outsider(&there.hub.outsiders()[0].id).unwrap();
    assert_eq!(looks(&here, &far).contact, Contact::Ended);
    here.hub.mind_lists();
    link(&here, &there, "read");
    hears(&here, &far);
}

fn ages(rig: &Rig) {
    let world = rig.hub.world();
    let mut all: serde_json::Value = world.db.get("outsiders").unwrap().unwrap();
    all[0]["seen"] = json!(now() - LONG_AGO);
    world.db.set("outsiders", &all).unwrap();
}

fn arrives(rig: &Rig) {
    until("the request", || {
        (rig.hub.outsiders()[0].seen + LONG_AGO > now()).then_some(())
    });
}

fn token(rig: &Rig) -> String {
    let all: serde_json::Value = rig.hub.world().db.get("computers").unwrap().unwrap();
    all[0]["token"].as_str().unwrap().to_owned()
}

#[test]
fn a_link_that_took_the_place_of_another_one_gets_nothing_that_was_meant_for_that() {
    let (here, there) = (rig(), rig());
    let (road, back) = Road::to(&here);
    let first = code(&there);
    let both = [
        ("address", there.url.as_str()),
        ("code", &first),
        ("level", "ask"),
        ("hand", "true"),
        ("back", &back),
    ];
    let gate = road.gate.lock().unwrap();
    std::thread::scope(|scope| {
        let slow = scope.spawn(|| here.act("computer.link", &both).is_ok());
        until("the way back", || road.waits.load(Ordering::SeqCst).then_some(()));
        let far = link(&here, &there, "read");
        drop(gate);
        assert!(!slow.join().unwrap(), "the newer link stays");
        assert_eq!(looks(&here, &far).contact, Contact::Online);
    });
    let all = there.hub.outsiders();
    assert_eq!(
        (all.len(), all[0].level.name(), all[0].trusted),
        (1, "Read only", false)
    );
}

#[test]
fn a_wait_ends_with_the_link_and_tells_nothing_more() {
    let (here, there) = (rig(), rig());
    link(&here, &there, "read");
    let id = begun(&there, Access::Ask);
    let token = token(&here);
    let ask = json!({"thread": id, "seconds": 30});
    ages(&there);
    std::thread::scope(|scope| {
        let waits = scope.spawn(|| call(&there, &token, "thread_wait", &ask));
        arrives(&there);
        there.hub.drop_outsider(&there.hub.outsiders()[0].id).unwrap();
        there.hub.edit(&id, |r| r.thread.status = Status::Approval).unwrap();
        assert_eq!(waits.join().unwrap().unwrap_err(), "This link has ended");
    });
}

#[test]
fn an_answer_from_before_the_list_was_asked_for_anew_takes_no_thread_away() {
    let (here, there) = (rig(), rig());
    let (road, url) = Road::to(&there);
    let far = link_at(&here, &there, &url, "ask");
    begun(&there, Access::Ask);
    looks(&here, &far);
    road.answered.store(true, Ordering::SeqCst);
    road.only_first.store(true, Ordering::SeqCst);
    road.waits.store(false, Ordering::SeqCst);
    let gate = road.gate.lock().unwrap();
    std::thread::scope(|scope| {
        let late = scope.spawn(|| here.hub.look_at_list(&far, 0));
        until("the old answer", || road.waits.load(Ordering::SeqCst).then_some(()));
        here.hub.hand_there(&far, false).unwrap();
        here.hub.hand_there(&far, true).unwrap();
        let project = there.hub.world().projects[0].clone();
        there.start(&project, false);
        assert_eq!(looks(&here, &far).threads.len(), 2);
        drop(gate);
        late.join().unwrap();
    });
    assert_eq!(looks(&here, &far).threads.len(), 2);
}

fn hears_each_once(pair: &Pair, letters: &Letters, what: &str) {
    let to = |end: &str| sent(letters).iter().filter(|(path, _)| path.ends_with(end)).count();
    until("both alerts", || (to("01") > 0 && to("02") == 1).then_some(()));
    pair.here
        .hub
        .edit(&pair.id, |r| r.thread.status = Status::Failed)
        .unwrap();
    until("a later alert", || (to("02") == 2 && to("01") >= 2).then_some(()));
    assert_eq!(to("01"), 2, "{what}");
}

#[test]
fn a_phone_of_both_computers_hears_once_that_a_helper_asks() {
    for (known, before, asks_there) in [
        (true, true, true),
        (false, true, true),
        (true, false, false),
        (true, true, false),
        (true, false, true),
    ] {
        let (pair, thread) = at_work();
        let (address, letters) = apple(&pair.here);
        let key = made();
        assert!(set(&pair.here, &address, &key) && set(&pair.there, &address, &key));
        let (both, one) = (phone(&pair.here, "Both"), phone(&pair.here, "One"));
        assert!(hear(&both, "01", true, true) && hear(&one, "02", true, true));
        let same = phone(&pair.there, "Both");
        assert!(hear(&same, "01", true, before));
        if known {
            looks(&pair.here, &pair.far);
        }
        assert!(hear(&same, "01", true, asks_there));
        asks(&pair, &thread, "Push it");
        pair.look();
        let what = format!("{known} {before} {asks_there}: one for the question and one for the end");
        hears_each_once(&pair, &letters, &what);
    }
}

#[test]
fn a_phone_hears_also_of_the_next_question_that_a_helper_asks_meanwhile() {
    let (pair, thread) = at_work();
    let (address, letters) = apple(&pair.here);
    let key = made();
    for rig in [&pair.here, &pair.there] {
        assert!(set(rig, &address, &key) && hear(&phone(rig, "Both"), "01", true, true));
    }
    asks(&pair, &thread, "Push it");
    pair.look();
    until("the first question", || (sent(&letters).len() == 1).then_some(()));
    pair.here
        .hub
        .edit(&pair.id, |r| r.thread.helpers[0].since -= 5)
        .unwrap();
    until("the next question", || (sent(&letters).len() == 2).then_some(()));
}

#[test]
fn a_phone_hears_once_of_the_usage_limit_of_a_helper_whatever_it_wants_to_hear() {
    for done in [false, true] {
        let (pair, thread) = at_work();
        let (address, letters) = apple(&pair.here);
        let key = made();
        for rig in [&pair.here, &pair.there] {
            assert!(set(rig, &address, &key) && hear(&phone(rig, "Both"), "01", done, true));
        }
        assert!(hear(&phone(&pair.here, "One"), "02", true, true));
        let limit = Limit {
            since: now(),
            ..Limit::default()
        };
        pair.there
            .hub
            .edit(&thread, |r| {
                (r.thread.status, r.thread.limit) = (Status::Idle, Some(limit));
            })
            .unwrap();
        assert_eq!(pair.look(), Stand::NeedsYou);
        hears_each_once(
            &pair,
            &letters,
            &format!("{done}: one for the limit and one for the end"),
        );
    }
}

#[test]
fn a_computer_that_does_not_answer_holds_up_no_other_alert() {
    let (pair, _) = at_work();
    let (address, letters) = apple(&pair.here);
    assert!(set(&pair.here, &address, &made()) && hear(&phone(&pair.here, "One"), "02", true, true));
    let project = pair.here.hub.world().projects[0].clone();
    let other = pair.here.start(&project, false).id;
    pair.road.waits.store(false, Ordering::SeqCst);
    let gate = pair.road.gate.lock().unwrap();
    pair.here
        .hub
        .edit(&pair.id, |r| r.thread.helpers[0].stand = Stand::NeedsYou)
        .unwrap();
    until("the question there", || {
        pair.road.waits.load(Ordering::SeqCst).then_some(())
    });
    pair.here
        .hub
        .edit(&other, |r| r.thread.status = Status::Failed)
        .unwrap();
    until("the other alert", || (sent(&letters).len() == 1).then_some(()));
    drop(gate);
    until("the alert of the helper", || (sent(&letters).len() == 2).then_some(()));
}

#[test]
fn of_two_links_at_once_the_one_that_counts_there_stays() {
    for (newer_last, old) in [(true, false), (false, false), (true, true)] {
        let (here, there) = (rig(), rig());
        let ways = [Road::to(&there), Road::to(&there)];
        let gates = ways.each_ref().map(|(road, _)| {
            road.answered.store(true, Ordering::SeqCst);
            road.gate.lock().unwrap()
        });
        std::thread::scope(|scope| {
            let (here, there) = (&here, &there);
            let links = ways.each_ref().map(|(road, url)| {
                let code = code(there);
                let link = scope.spawn(move || {
                    let args = [("address", url.as_str()), ("code", &code), ("level", "ask")];
                    here.act("computer.link", &args).is_ok()
                });
                until("the answer", || road.waits.load(Ordering::SeqCst).then_some(()));
                link
            });
            for (road, _) in &ways {
                road.old.store(old, Ordering::SeqCst);
            }
            let mut both: Vec<_> = gates.into_iter().zip(links).enumerate().collect();
            if !newer_last {
                both.reverse();
            }
            for (at, (gate, link)) in both {
                drop(gate);
                assert_eq!(link.join().unwrap(), at == 1 || newer_last, "{at} {newer_last}");
            }
        });
        for (road, _) in &ways {
            road.old.store(false, Ordering::SeqCst);
        }
        let far = here.hub.computers()[0].id.clone();
        assert_eq!(looks(&here, &far).contact, Contact::Online, "{newer_last} {old}");
    }
}

fn asked(here: &Rig, there: &Rig, known: &serde_json::Value) -> String {
    let asked = web()
        .post(format!("{}/outside/list", there.url))
        .bearer_auth(token(here))
        .json(known)
        .send();
    asked.unwrap().text().unwrap()
}

#[test]
fn a_repository_that_is_a_folder_there_is_not_told() {
    for address in ["/Users/example/private/repo.git", "private/repo.git"] {
        let (here, there) = (rig(), rig());
        let project = there.project(true);
        let done = std::process::Command::new("git")
            .args(["remote", "add", "origin", address])
            .current_dir(&project.path)
            .status();
        assert!(done.unwrap().success());
        link(&here, &there, "read");
        let said = asked(&here, &there, &json!({}));
        assert!(said.contains(&project.id) && !said.contains("private"), "{said}");
    }
}

#[test]
fn what_is_known_already_is_not_sent_again() {
    let (here, there) = (rig(), rig());
    link(&here, &there, "read");
    let project = there.project(true);
    let ids: Vec<String> = (0..10).map(|_| there.start(&project, false).id).collect();
    let whole = asked(&here, &there, &json!({}));
    let all: serde_json::Value = serde_json::from_str(&whole).unwrap();
    let lines = all["lines"].as_array().unwrap();
    assert!(lines.len() == 10 && whole.len() < 10 * 1000, "{} bytes", whole.len());
    let marks: std::collections::BTreeMap<&str, &str> = lines
        .iter()
        .map(|l| (l["id"].as_str().unwrap(), l["mark"].as_str().unwrap()))
        .collect();
    let known = json!({"known": marks, "about": all["about"]["mark"]});
    let none = asked(&here, &there, &known);
    assert!(none.len() < 200, "{none}");
    there.hub.edit(&ids[7], |r| r.thread.title = "Another".into()).unwrap();
    let one: serde_json::Value = serde_json::from_str(&asked(&here, &there, &known)).unwrap();
    let new = one["lines"].as_array().unwrap();
    assert_eq!((new.len(), new[0]["id"].as_str()), (1, Some(ids[7].as_str())));
}

#[test]
fn a_project_that_comes_here_later_joins_the_one_there_with_its_threads() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "ask");
    begun(&there, Access::Ask);
    let list = looks(&here, &far);
    assert!(list.projects[0].id.starts_with("far/"));
    assert_eq!(list.threads[0].project.as_ref(), Some(&list.projects[0].id));
    let ours = project(&here).id;
    looks(&here, &far);
    let list = looks(&here, &far);
    assert_eq!(list.projects[0].id, ours);
    assert_eq!(list.threads[0].project, Some(ours));
}

#[test]
fn what_only_a_page_there_can_do_is_not_done_from_here_and_its_card_stays() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "ask");
    let id = begun(&there, Access::Ask);
    trusts(&there, "true");
    assert!(
        Agent::of(&there, &id)
            .call("computer_link", &json!({"name": "Studio"}))
            .0
    );
    let card = until("the card", || there.detail(&id).approval);
    let page = format!("far/{far}/{id}");
    let seen = format!("{:?}", here.page(&page));
    assert!(seen.contains("Link Studio?") && seen.contains("Do this on"), "{seen}");
    let computer = here.hub.computer(&far).unwrap();
    for how in [json!({"choice": "fill"}), json!({"form": []})] {
        let mut answer = json!({"thread": id, "asks": card.id});
        answer.as_object_mut().unwrap().extend(how.as_object().unwrap().clone());
        let no = computer.have("thread_answer", &answer).unwrap_err().0;
        assert!(no.contains("Do this on"), "{no}");
    }
    assert_eq!(there.detail(&id).approval, Some(card));
    picks(&here, &page, "Decline").unwrap();
    until("no card", || there.detail(&id).approval.is_none().then_some(()));
}

fn hears_once(ends: &str) {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "ask");
    let id = begun(&there, Access::Ask);
    let (address, letters) = apple(&here);
    assert!(set(&here, &address, &made()) && hear(&phone(&here, "Phone"), "01", true, true));
    looks(&here, &far);
    there.emit(&id, json!({"event": "reply", "text": "Done", "stop_reason": ends}));
    is(&there, &id, Status::Idle);
    looks(&here, &far);
    assert_eq!(sent(&letters).len(), 1, "{ends}");
    let project = there.hub.world().projects[0].clone();
    let below = there.start(&project, false).id;
    for (status, letters_then) in [(Status::Approval, 2), (Status::Working, 2)] {
        there
            .hub
            .edit(&below, |r| {
                (r.thread.parent, r.thread.task, r.thread.status) = (Some(id.clone()), true, status);
            })
            .unwrap();
        looks(&here, &far);
        assert_eq!(sent(&letters).len(), letters_then, "{status:?}");
    }
    assert!(sent(&letters).iter().all(|(_, body)| body["thread"].is_null()));
}

#[test]
fn a_phone_does_not_hear_again_that_a_thread_finished_when_its_helper_got_an_answer() {
    hears_once("end_turn");
    hears_once("max_tokens");
}

#[test]
fn several_models_in_a_project_that_is_only_there_get_a_worktree_each() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "ask");
    project(&there);
    let one = Picked {
        agent: "claude-acp".into(),
        model: None,
    };
    let start = StartThread {
        project: Some(looks(&here, &far).projects[0].id.clone()),
        text: "Find the slow test".into(),
        agent: one.agent.clone(),
        also: vec![one],
        base: Some("HEAD".into()),
        ..StartThread::default()
    };
    assert!(matches!(here.call(ThreadCall::Start(start)), Reply::Outcome { .. }));
    let new = there.hub.snapshot().threads;
    assert_eq!(new.iter().map(|t| t.worktree).collect::<Vec<_>>(), [true, true]);
}

#[test]
fn a_thread_there_that_waits_for_no_answer_says_why_and_offers_to_settle_it() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "full");
    let id = begun(&there, Access::Full);
    there.emit(
        &id,
        json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"}),
    );
    is(&there, &id, Status::Idle);
    let limit = Limit {
        since: 9,
        ..Limit::default()
    };
    there.hub.edit(&id, |r| r.thread.limit = Some(limit)).unwrap();
    let offers = || {
        let page = here.page(&format!("far/{far}/{id}"));
        assert!(format!("{page:?}").contains("reached its usage limit"), "{page:?}");
        page.actions.into_iter().map(|a| a.name).collect::<Vec<_>>()
    };
    assert_eq!(offers(), ["Message…", "Settle"]);
    there.act("control.set", &[("thread", &id), ("from", "")]).unwrap();
    assert_eq!(offers(), ["Message…"]);
    let row = looks(&here, &far).threads.remove(0);
    assert!(!row.control && row.elsewhere.unwrap().stays);
}

#[test]
fn projects_with_the_same_host_and_path_on_different_ports_stay_separate() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "read");
    let own = project(&here);
    begun(&there, Access::Ask);
    let address = "ssh://git@127.0.0.1:2/Team/App.git";
    let changed = std::process::Command::new("git")
        .args(["remote", "set-url", "origin", address])
        .current_dir(&own.path)
        .status();
    assert!(changed.unwrap().success());
    let list = looks(&here, &far);
    let remote = &list.projects[0].id;
    assert_ne!(remote, &own.id);
    assert_eq!(list.threads[0].project.as_ref(), Some(remote));
    assert_eq!(
        here.session
            .store()
            .snapshot
            .projects_of(&shed_ui_core::Reach::All)
            .len(),
        2
    );
}

#[test]
fn only_app_starts_on_a_trusted_link_carry_the_persons_right() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "ask");
    trusts(&there, "true");
    let right = |place: &str| {
        let id = place.rsplit('/').next().unwrap();
        let out = there.hub.world().live(id).unwrap().record.out.clone().unwrap();
        json!(out.prompt.right)
    };
    let start = StartThread {
        on: Some(far.clone()),
        text: "Find the slow test".into(),
        agent: "claude-acp".into(),
        ..StartThread::default()
    };
    let Reply::Outcome { outcome } = here.call(ThreadCall::Start(start)) else {
        panic!()
    };
    assert_eq!(right(&outcome.place.unwrap()), "person");
    let page = || {
        here.act("far.start", &[("computer", &far), ("text", "Look around")])
            .unwrap()
            .place
            .unwrap()
    };
    assert_eq!(right(&page()), "person");
    let agent = call(&there, &token(&here), "thread_start", &json!({"prompt": "Look"})).unwrap();
    assert_eq!(right(agent["thread"].as_str().unwrap()), "asks");
    here.hub.hand_there(&far, false).unwrap();
    assert_eq!(right(&page()), "asks");
}

#[test]
fn a_persons_message_passes_a_held_agent_message_on_the_same_link() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "full");
    let id = begun(&there, Access::Ask);
    let agent = |words: &str| {
        let given = json!({"thread": id, "text": words, "once": words});
        call(&there, &token(&here), "thread_send", &given).unwrap();
    };
    agent("First");
    there.hub.edit(&id, |r| r.held[0].by_hand = true).unwrap();
    agent("Second");
    agent("Second");
    here.act("far.send", &[("computer", &far), ("thread", &id), ("text", "Go")])
        .unwrap();
    let record = there.hub.world().live(&id).unwrap().record.clone();
    assert_eq!(record.queued(), ["First", "Second", "Go"]);
    assert_eq!(record.first_free(), Some(2));
    assert!(record.held[2].by.is_none());
}

#[test]
fn a_stop_waiting_for_the_thread_loses_the_right_when_the_link_changes() {
    for remove in [false, true] {
        let (here, there) = (rig(), rig());
        let far = link(&here, &there, "ask");
        trusts(&there, "true");
        let id = working(&there);
        let stopping = there.hub.world().live(&id).unwrap().stopping.clone();
        let gate = stopping.lock().unwrap();
        let stop = || {
            here.act("far.stop", &[("computer", &far), ("thread", &id)])
                .unwrap_err()
                .to_string()
        };
        std::thread::scope(|scope| {
            let waited = scope.spawn(stop);
            until("the pending stop", || {
                let mut world = there.hub.world();
                (!world.live(&id).ok()?.record.asked.is_empty()).then_some(())
            });
            if remove {
                there.hub.drop_outsider(&there.hub.outsiders()[0].id).unwrap();
            } else {
                trusts(&there, "false");
            }
            drop(gate);
            assert_eq!(waited.join().unwrap(), stop());
        });
        assert_eq!(there.hub.world().thread(&id).unwrap().status, Status::Working);
    }
}
