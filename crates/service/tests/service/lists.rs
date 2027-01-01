use std::sync::atomic::Ordering;

use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::call::StartThread;
use shed_ui_core::{
    Access, Contact, Light, ListOrder, Moved, Outcome, Reach, Reply, Status, There, Thread, ThreadCall,
};

use crate::astray::Road;
use crate::computers::{begun, code, link, link_at, project};
use crate::helpers::pair;
use crate::late::is;
use crate::pushes::{Letters, apple, hear, made, phone, set};
use crate::questions::{asked, colour, given};
use crate::rig::{Rig, kept, rig, rows, serve, texts, until};

const NOT_HERE: &str = "With this link that computer only changes threads it started itself";

pub fn there(rig: &Rig, far: &str) -> There {
    rig.hub.world().there[far].clone()
}

pub fn looks(rig: &Rig, far: &str) -> There {
    rig.hub.look_at_list(far, 0);
    let now = there(rig, far);
    until("the same list in the app", || {
        let store = rig.session.store();
        let same = |t: &There| (&t.id, t.contact, &t.threads) == (&now.id, now.contact, &now.threads);
        store.snapshot.there.iter().any(same).then_some(())
    });
    now
}

fn shown(rig: &Rig) -> Vec<String> {
    let store = rig.session.store();
    let parts = store.lists(&Reach::All, "", None, ListOrder::State).parts;
    let of = |t: &Thread| t.elsewhere.as_ref().map_or_else(|| t.id.clone(), |e| e.page.clone());
    parts.iter().flat_map(|p| &p.threads).map(of).collect()
}

fn finds(rig: &Rig, all: &[String]) {
    until("the list", || {
        let mut now = shown(rig);
        now.sort();
        let mut all = all.to_vec();
        all.sort();
        (now == all).then_some(())
    });
}

pub fn trusts(rig: &Rig, on: &str) {
    let id = rig.hub.outsiders()[0].id.clone();
    rig.act("outside.trust", &[("id", &id), ("on", on)]).unwrap();
}

pub fn picks(rig: &Rig, page: &str, name: &str) -> Result<Outcome, shed_ui_client::Error> {
    let page = rig.page(page);
    let all = rows(&page).into_iter().flat_map(|r| &r.actions).chain(&page.actions);
    let act = all.into_iter().find(|a| a.name == name).unwrap().clone();
    let args: Vec<(&str, &str)> = act.args.iter().map(|a| (&*a.key, &*a.value)).collect();
    rig.act(&act.act, &args)
}

#[test]
fn two_computers_that_are_linked_both_ways_show_each_thread_once() {
    let (here, there) = (rig(), rig());
    let (to, back) = (link(&here, &there, "ask"), link(&there, &here, "ask"));
    let (own, far) = (begun(&here, Access::Ask), begun(&there, Access::Ask));
    looks(&here, &to);
    looks(&there, &back);
    finds(&here, &[own.clone(), format!("far/{to}/{far}")]);
    finds(&there, &[far.clone(), format!("far/{back}/{own}")]);
    looks(&here, &to);
    let list = looks(&there, &back);
    assert_eq!((list.threads.len(), list.contact), (1, Contact::Online));
    let named = &list.projects[0];
    let ours = there.hub.world().projects[0].id.clone();
    assert_eq!(named.id, ours, "the same repository is the same project");
    assert_eq!(list.threads[0].project.as_ref(), Some(&ours));
    here.call(ThreadCall::Settle {
        thread: own,
        settled: true,
    });
    looks(&there, &back);
    finds(&there, &[far]);
}

#[test]
fn a_helper_there_is_no_row_of_its_own() {
    let pair = pair();
    let thread = pair.hands_over();
    pair.begins(&thread);
    assert_eq!(looks(&pair.here, &pair.far).threads.len(), 1);
    pair.look();
    finds(&pair.here, std::slice::from_ref(&pair.id));
}

#[test]
fn a_question_there_is_answered_from_here_only_when_that_computer_allows_it() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "ask");
    let (id, _) = asked(&there, colour("q1"));
    let page = format!("far/{far}/{id}");
    let row = looks(&here, &far).threads.remove(0);
    let place = row.elsewhere.unwrap();
    assert_eq!((row.status, place.may, place.answers), (Status::Approval, false, false));
    let seen = format!("{:?}", here.page(&page));
    assert!(
        seen.contains("Which colour?") && seen.contains("Let me answer from there"),
        "{seen}"
    );
    let computer = here.hub.computer(&far).unwrap();
    let card = there.detail(&id).approval.unwrap().id;
    let reply = json!({"thread": id, "asks": card, "choice": "pick:1"});
    assert!(
        computer
            .have("thread_answer", &reply)
            .unwrap_err()
            .0
            .contains("may not use it")
    );
    let words = json!({"thread": id, "text": "Take red"});
    assert!(computer.have("thread_send", &words).unwrap_err().0.contains(NOT_HERE));

    trusts(&there, "true");
    let place = looks(&here, &far).threads.remove(0).elsewhere.unwrap();
    assert!(place.may && place.answers);
    let level = computer.level;
    assert!(
        computer.call(level, "thread_answer", &reply).is_err() && computer.call(level, "thread_send", &words).is_err(),
        "an agent gets no more than before"
    );
    let form = picks(&here, &page, "Write an answer").unwrap().ask.unwrap();
    let mut args: Vec<(&str, &str)> = form.args.iter().map(|a| (&*a.key, &*a.value)).collect();
    args.push(("field question_0_custom", "Green"));
    here.act(&form.act, &args).unwrap();
    assert_eq!(given(&there)[0]["content"]["question_0_custom"], "Green");
    is(&there, &id, Status::Working);
    there.emit(
        &id,
        json!({"event": "question_closed", "id": "q1", "outcome": "accept"}),
    );
    there.emit(&id, colour("q2"));
    is(&there, &id, Status::Approval);
    assert_eq!(picks(&here, &page, "Red").unwrap().text.as_deref(), Some("Answered"));
    assert_eq!(given(&there)[1]["content"], json!({"question_0": "Red"}));
    says_that_came(&here, &there, &id, &["Answered"; 2]);
    is(&there, &id, Status::Working);
    let gone = [
        ("computer", far.as_str()),
        ("thread", &id),
        ("asks", "old"),
        ("choice", "pick:1"),
    ];
    assert!(here.act("far.answer", &gone).is_err());
    trusts(&there, "false");
    assert!(!looks(&here, &far).threads[0].elsewhere.as_ref().unwrap().may);
}

fn says_that_came(here: &Rig, there: &Rig, id: &str, all: &[&str]) {
    until("the lines of what came", || {
        (came(here, there, id) == all).then_some(())
    });
}

fn came(here: &Rig, there: &Rig, id: &str) -> Vec<String> {
    let from = format!(" from {}", here.hub.config.called());
    let all = texts(&there.detail(id));
    let what = all.iter().filter_map(|t| t.strip_suffix(&from));
    what.map(str::to_owned).collect()
}

#[test]
fn what_the_person_does_there_is_told_in_the_thread_and_ends_at_once_on_either_side() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "ask");
    let id = begun(&there, Access::Full);
    let rights = || {
        let place = looks(&here, &far).threads.remove(0).elsewhere.unwrap();
        (place.may, place.answers)
    };
    let acts = || -> Vec<String> {
        let page = here.page(&format!("computer/{far}"));
        page.actions.into_iter().map(|a| a.name).collect()
    };
    let has = |name: &str| acts().iter().any(|a| a == name);
    let (off, on) = ("Do not let me answer there", "Let me answer there again");
    let send = [("computer", far.as_str()), ("thread", &id), ("text", "Take red")];
    let hand = |on: &str| here.act("computer.hand", &[("id", &far), ("on", on)]).unwrap();
    assert_eq!(rights(), (false, false));
    assert!(!has(off) && !has(on));

    trusts(&there, "true");
    assert_eq!(rights(), (true, true));
    assert!(has(off) && !has(on));
    here.act("far.send", &send).unwrap();
    says_that_came(&here, &there, &id, &["Message"]);

    hand("false");
    let refused = here.act("far.send", &send).unwrap_err().to_string();
    assert!(refused.contains(NOT_HERE), "{refused}");
    assert_eq!(rights(), (false, false));
    assert!(has(on) && !has(off));
    assert!(there.hub.outsiders()[0].trusted, "that computer still allows it");

    hand("true");
    assert_eq!(rights(), (true, true));
    trusts(&there, "false");
    assert!(here.act("far.send", &send).is_err());
    assert_eq!(rights(), (false, false));
    assert_eq!(came(&here, &there, &id), ["Message"], "what was refused is not told");
}

#[test]
fn a_link_that_only_reads_never_lets_the_person_answer_by_itself() {
    let (here, there) = (rig(), rig());
    here.hub.world().db.set("own.address", &here.url).unwrap();
    for (level, given) in [("read", false), ("ask", true)] {
        there.act("outside.code", &[]).unwrap();
        let code = rows(&there.page("outside"))[0].title.clone();
        let args = [
            ("address", there.url.as_str()),
            ("code", &code),
            ("level", level),
            ("hand", "true"),
            ("both", "true"),
        ];
        here.act("computer.link", &args).unwrap();
        for rig in [&here, &there] {
            assert_eq!(rig.hub.outsiders()[0].trusted, given, "{level}");
        }
    }
    trusts(&there, "true");
    assert!(there.hub.outsiders()[0].trusted, "the person can still allow it there");
}

#[test]
fn a_link_whose_way_back_fails_goes_one_way_and_gives_no_right() {
    let (here, there) = (rig(), rig());
    let code = code(&there);
    let args = [
        ("address", there.url.as_str()),
        ("code", &code),
        ("level", "ask"),
        ("hand", "true"),
        ("back", "http://127.0.0.1:1"),
    ];
    let said = here.act("computer.link", &args).unwrap().text.unwrap();
    assert!(said.starts_with("Linked one way only"), "{said}");
    assert!(!there.hub.outsiders()[0].trusted);
}

#[test]
fn a_link_one_way_leaves_that_right_to_the_other_computer() {
    let (here, there) = (rig(), rig());
    let code = code(&there);
    let one = here.hub.link_form(&there.url, false);
    let mut args: Vec<(&str, &str)> = one.args.iter().map(|a| (&*a.key, &*a.value)).collect();
    args.extend([("address", there.url.as_str()), ("code", &code), ("level", "ask")]);
    assert!(args.contains(&("hand", "true")));
    here.act("computer.link", &args).unwrap();
    assert!(!there.hub.outsiders()[0].trusted);
}

#[test]
fn a_stop_from_there_is_told_when_something_was_stopped_and_a_message_only_when_it_was_taken() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "full");
    let id = begun(&there, Access::Full);
    let at = [("computer", far.as_str()), ("thread", &id), ("text", "Take red")];
    there
        .hub
        .edit(&id, |r| r.thread.moved = Some(Moved::default()))
        .unwrap();
    assert!(here.act("far.send", &at).is_err());
    there.hub.edit(&id, |r| r.thread.moved = None).unwrap();
    says_that_came(&here, &there, &id, &[""; 0]);
    here.act("far.stop", &at).unwrap();
    there.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "cancelled"}));
    until("the end", || {
        (!there.hub.world().thread(&id).unwrap().active()).then_some(())
    });
    here.act("far.stop", &at).unwrap();
    says_that_came(&here, &there, &id, &["Stopped"]);
}

#[test]
fn a_link_that_only_reads_shows_the_threads_and_changes_nothing() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "read");
    let id = begun(&there, Access::Ask);
    let place = looks(&here, &far).threads.remove(0).elsewhere.unwrap();
    assert!(!place.may && !place.answers);
    let page = here.page(&format!("far/{far}/{id}"));
    assert_eq!(page.actions, []);
    let sends = [("computer", far.as_str()), ("thread", &id), ("text", "Stop that")];
    assert!(here.act("far.send", &sends).is_err() && here.act("far.stop", &sends).is_err());
    is(&there, &id, Status::Working);
}

#[test]
fn a_computer_that_goes_away_leaves_its_rows_also_after_a_restart_and_comes_back() {
    let (here, there) = (rig(), rig());
    let (road, url) = Road::to(&there);
    let far = link_at(&here, &there, &url, "ask");
    let id = begun(&there, Access::Ask);
    let project = there.hub.world().projects[0].clone();
    let second = there.start(&project, false).id;
    assert_eq!(looks(&here, &far).threads.len(), 2);
    road.shut.store(true, Ordering::SeqCst);
    let known = looks(&here, &far);
    looks(&here, &far);
    assert_eq!(there_contact(&here, &far), Contact::Online, "a moment is no sleep");
    here.hub.world().there.get_mut(&far).unwrap().since -= 3_600;
    here.hub.look_at_list(&far, 0);
    let list = self::there(&here, &far);
    let asleep = list.threads[0].elsewhere.as_ref().unwrap().asleep;
    assert_eq!((list.contact, asleep), (Contact::Asleep, Some(known.since - 3_600)));
    until("the grey dot", || {
        let board = here.session.store().board(&Reach::All, "", None, ListOrder::State);
        (board.computers.all.get(1)?.light == Light::Off).then_some(())
    });
    let page = here.page(&format!("far/{far}/{id}"));
    let since = jiff::Timestamp::from_second(i64::try_from(list.since).unwrap()).unwrap();
    let local = since.to_zoned(jiff::tz::TimeZone::system());
    let time = local.strftime("%H:%M");
    let name = &list.name;
    let text = format!("{name} is asleep since {time}. It opens again when {name} is back.");
    assert_eq!(page.title, there.hub.world().thread(&id).unwrap().title);
    assert_eq!(page.blocks, [shed_ui_core::Block::Empty { text }]);
    let retry = shed_ui_core::Action::new("Try again", "far.again");
    assert!(page.refresh > 0 && page.actions == [retry]);
    here.hub.mind_lists();
    let data = kept(&here);
    let (hub, _, session, _runtime) = serve(&here.shed, &data);
    assert_eq!(session.store().snapshot.there[0].threads.len(), 2);
    there.call(ThreadCall::Settle {
        thread: second,
        settled: true,
    });
    road.shut.store(false, Ordering::SeqCst);
    crate::computers::retry_after_sleep(&here, &there, &road, &page);
    assert_ne!(here.page(&page.place).blocks, page.blocks);
    hub.look_at_list(&far, 0);
    let list = hub.world().there[&far].clone();
    assert_eq!((list.contact, list.threads.len()), (Contact::Online, 1));
    assert_eq!(list.threads[0].id, format!("far/{far}/{id}"));
    assert!(list.threads[0].elsewhere.as_ref().unwrap().asleep.is_none());
}

fn there_first(rig: &Rig, far: &str) -> Thread {
    there(rig, far).threads[0].clone()
}

fn there_contact(rig: &Rig, far: &str) -> Contact {
    there(rig, far).contact
}

#[test]
fn an_older_one_is_named_and_one_that_ended_the_link_takes_its_rows_along() {
    let (here, there) = (rig(), rig());
    let (road, url) = Road::to(&there);
    let far = link_at(&here, &there, &url, "ask");
    let id = begun(&there, Access::Ask);
    road.old.store(true, Ordering::SeqCst);
    let list = looks(&here, &far);
    assert_eq!((list.contact, list.threads.len()), (Contact::Old, 0));
    let page = format!("{:?}", here.page(&format!("computer/{far}")));
    assert!(page.contains(&id), "its page is as before: {page}");
    road.old.store(false, Ordering::SeqCst);
    assert_eq!(looks(&here, &far).threads.len(), 1);
    there.hub.drop_outsider(&there.hub.outsiders()[0].id).unwrap();
    let list = looks(&here, &far);
    assert_eq!((list.contact, list.threads.len()), (Contact::Ended, 0));
    here.act("computer.forget", &[("id", &far)]).unwrap();
    until("the empty line", || {
        here.session.store().snapshot.there.is_empty().then_some(())
    });
    assert_eq!(kept_there(&here), [""; 0]);
}

fn kept_there(rig: &Rig) -> Vec<String> {
    let kept: std::collections::BTreeMap<String, There> = rig.hub.world().db.get("there").unwrap().unwrap_or_default();
    kept.into_keys().collect()
}

#[test]
fn an_agent_at_work_says_nothing_new_until_it_stands_differently() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "ask");
    let id = begun(&there, Access::Ask);
    let before = looks(&here, &far).threads;
    let turn = here.session.store().list_turn();
    there.emit(&id, json!({"event": "text", "text": "I look at the page"}));
    there.hub.edit(&id, |r| r.thread.used = 9_000).unwrap();
    here.hub.look_at_list(&far, 0);
    assert_eq!(self::there(&here, &far).threads, before);
    assert_eq!(here.session.store().list_turn(), turn);
}

#[test]
fn a_change_there_comes_at_once_while_this_computer_waits() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "ask");
    let id = begun(&there, Access::Ask);
    looks(&here, &far);
    std::thread::scope(|scope| {
        scope.spawn(|| here.hub.look_at_list(&far, 30));
        there.hub.edit(&id, |r| r.thread.title = "A new name".into()).unwrap();
        until("the new name", || {
            let title = self::there(&here, &far).threads[0].title.clone();
            (title == "A new name").then_some(())
        });
    });
}

#[test]
fn a_new_thread_starts_in_a_project_that_is_only_there() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "ask");
    project(&there);
    let list = looks(&here, &far);
    let only = list.projects[0].clone();
    assert!(only.id.starts_with(&format!("far/{far}/")), "{only:?}");
    let places = here.session.store().snapshot.places(&only.id);
    assert_eq!(places.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), [far.as_str()]);
    let start = StartThread {
        project: Some(only.id),
        text: "Find the slow test".into(),
        agent: "claude-acp".into(),
        ..StartThread::default()
    };
    let Reply::Outcome { outcome } = here.call(ThreadCall::Start(start)) else {
        panic!()
    };
    let new = there.hub.snapshot().threads.remove(0);
    assert_eq!(outcome.place, Some(format!("far/{far}/{}", new.id)));
    assert_eq!(new.project, Some(there.hub.world().projects[0].id.clone()));
    there.hub.edit(&new.id, |r| r.thread.unread = true).unwrap();
    let row = looks(&here, &far).threads.remove(0);
    assert!(row.unread && row.elsewhere.unwrap().may, "started from here");
    here.page(&row.id);
    assert!(!looks(&here, &far).threads[0].unread, "it was looked at");
}

pub fn sent(letters: &Letters) -> Vec<(String, serde_json::Value)> {
    let all = letters.lock().unwrap().clone();
    all.into_iter().map(|(path, _, body)| (path, body)).collect()
}

#[test]
fn a_phone_is_told_once_of_a_thread_elsewhere() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "ask");
    let id = begun(&there, Access::Ask);
    let (address, letters) = apple(&here);
    let key = made();
    assert!(set(&here, &address, &key) && set(&there, &address, &key));
    let (both, one) = (phone(&here, "Both"), phone(&here, "One"));
    assert!(hear(&both, "01", true, true) && hear(&one, "02", true, true));
    let same = phone(&there, "Both");
    assert!(hear(&same, "01", true, true));
    looks(&here, &far);
    there.hub.edit(&id, |r| r.thread.status = Status::Approval).unwrap();
    looks(&here, &far);
    let all = until("both alerts", || Some(sent(&letters)).filter(|l| l.len() >= 2));
    let to = |end: &str| all.iter().filter(|(path, _)| path.ends_with(end)).count();
    assert_eq!((all.len(), to("01"), to("02")), (2, 1, 1), "{all:?}");
    let far_one = &all.iter().find(|(path, _)| path.ends_with("02")).unwrap().1;
    assert_eq!(far_one["page"], format!("far/{far}/{id}"));
    looks(&here, &far);
    assert_eq!(sent(&letters).len(), 2);
}

#[test]
fn the_list_of_fifty_linked_threads_averages_under_700_bytes_per_thread() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "ask");
    let project = there.project(true);
    for _ in 0..50 {
        there.start(&project, false);
    }
    let list = looks(&here, &far);
    assert_eq!(list.threads.len(), 50);
    let size = serde_json::to_string(&list).unwrap().len();
    assert!(size < 50 * 700, "{size} bytes");
}

#[test]
fn a_link_goes_both_ways_with_one_switch_once_the_own_address_is_known() {
    let (here, there) = (rig(), rig());
    here.shed.answer(Method::MachineLs, json!([]));
    there.shed.answer(Method::MachineLs, json!([]));
    let form = |rig: &Rig| {
        rows(&rig.page("machines"))
            .iter()
            .find_map(|r| Some(r.actions.first()?.clone()).filter(|a| a.act == "computer.link"))
            .unwrap()
    };
    let keys = |rig: &Rig| form(rig).inputs.iter().map(|i| i.key.clone()).collect::<Vec<_>>();
    assert_eq!(keys(&here), ["address", "code", "level", "back"]);
    here.hub.known_at("http://127.0.0.1:1");
    assert_eq!(here.hub.own_address(), None, "nobody else gets in there");
    here.hub.known_at("https://mini.example.ts.net");
    assert_eq!(keys(&here), ["address", "code", "level", "both"]);
    here.hub.world().db.set("own.address", &here.url).unwrap();
    project(&here);
    there.act("outside.code", &[]).unwrap();
    let code = rows(&there.page("outside"))[0].title.clone();
    let args = [
        ("address", there.url.as_str()),
        ("code", &code),
        ("level", "ask"),
        ("hand", "true"),
        ("both", "true"),
    ];
    let said = here.act("computer.link", &args).unwrap().text.unwrap();
    assert!(said.contains("in your list now. It does not have repo yet"), "{said}");
    assert_eq!((here.hub.computers().len(), there.hub.computers().len()), (1, 1));
    assert!(here.hub.outsiders()[0].trusted && there.hub.outsiders()[0].trusted);
}

#[test]
fn a_thread_there_whose_helper_asks_leads_to_the_helper() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "full");
    let id = begun(&there, Access::Ask);
    let project = there.hub.world().projects[0].clone();
    let below = there.start(&project, false).id;
    there
        .hub
        .edit(&below, |r| {
            r.thread.parent = Some(id.clone());
            r.thread.task = true;
            r.thread.status = Status::Approval;
        })
        .unwrap();
    let list = looks(&here, &far);
    assert_eq!((list.threads.len(), list.threads[0].status), (1, Status::Approval));
    let page = here.page(&format!("far/{far}/{id}"));
    let to: Vec<&str> = rows(&page).iter().filter_map(|r| r.place.as_deref()).collect();
    assert_eq!(to, [format!("far/{far}/{below}")]);
}

#[test]
fn a_finished_thread_there_is_seen_and_settled_from_here() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "full");
    let id = begun(&there, Access::Full);
    there.emit(
        &id,
        json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"}),
    );
    is(&there, &id, Status::Idle);
    there.hub.edit(&id, |r| r.thread.unread = true).unwrap();
    assert!(looks(&here, &far).threads[0].unread);
    let page = format!("far/{far}/{id}");
    here.page(&page);
    assert!(!looks(&here, &far).threads[0].unread);
    let row = there_first(&here, &far).settles_there().unwrap();
    let args: Vec<(&str, &str)> = row.args.iter().map(|a| (a.key.as_str(), a.value.as_str())).collect();
    assert_eq!(here.act(&row.act, &args).unwrap().place, None, "the list stays");
    assert_eq!(looks(&here, &far).threads, []);
    assert!(there.hub.world().thread(&id).unwrap().settled);
    says_that_came(&here, &there, &id, &["Settled"]);
}

#[test]
fn a_saved_online_list_stays_asleep_until_the_computer_answers_again() {
    let (here, there) = (rig(), rig());
    let (road, url) = Road::to(&there);
    let far = link_at(&here, &there, &url, "read");
    begun(&there, Access::Ask);
    let saved = looks(&here, &far);
    assert_eq!(saved.contact, Contact::Online);
    {
        let world = here.hub.world();
        world.db.set("there", &world.there).unwrap();
    }
    let data = kept(&here);
    let (hub, _, session, _runtime) = serve(&here.shed, &data);
    let restored = session.store().snapshot.there[0].clone();
    assert_eq!(restored.contact, Contact::Asleep);
    assert_eq!(restored.threads[0].id, saved.threads[0].id);
    assert_eq!(
        restored.threads[0].elsewhere.as_ref().unwrap().asleep,
        Some(saved.since)
    );
    assert_eq!(session.store().computers().short, "1 of 2 online");
    road.shut.store(true, Ordering::SeqCst);
    hub.look_at_list(&far, 0);
    assert_eq!(hub.snapshot().there[0], restored);
    road.shut.store(false, Ordering::SeqCst);
    hub.look_at_list(&far, 0);
    let fresh = hub.snapshot().there.remove(0);
    assert_eq!(fresh.contact, Contact::Online);
    assert_eq!(fresh.threads[0].elsewhere.as_ref().unwrap().asleep, None);
}
