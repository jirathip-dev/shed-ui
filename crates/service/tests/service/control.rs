use serde_json::json;
use shed_ui_core::call::StartThread;
use shed_ui_core::{Access, Event, Limit, ListKind, ListOrder, Moved, Reach, Reply, Status, Store, Thread, ThreadCall};
use shed_ui_service::Hub;

use crate::late::handed;
use crate::own::Agent;
use crate::rig::{Rig, kept, plain, rig, rows, serve, texts, until};

const FIRST: &str = "Fix the login page";
pub const LATER: u64 = 61;
pub const LATE: u64 = 9_000;

pub fn forgets(rig: &Rig) {
    let mut world = rig.hub.world();
    world.ledger.lines = std::sync::Arc::default();
    world.unwritten = true;
    world.catch_up().unwrap();
}

pub fn of(rig: &Rig, id: &str) -> Thread {
    rig.hub.world().thread(id).unwrap().clone()
}

pub fn now() -> u64 {
    shed_ui_service::now()
}

pub fn done(rig: &Rig) -> String {
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    handed(rig, &id, FIRST);
    rig.finish(&id, FIRST, "Done");
    id
}

pub fn control(rig: &Rig) -> String {
    rig.hub.mind_control(now());
    let id = done(rig);
    appoint(rig, &id);
    id
}

fn told(rig: &Rig) -> Vec<String> {
    let all = rig.prompts().into_iter();
    all.filter(|p| p.contains("News of the threads:")).collect()
}

pub fn hears(rig: &Rig, id: &str, at: u64) -> String {
    let before = rig.prompts().len();
    rig.hub.mind_control(at);
    let said = until("the message", || rig.prompts().get(before).map(|p| plain(p)));
    handed(rig, id, "");
    said
}

pub fn stays_quiet(rig: &Rig, id: &str, at: u64, why: &str) {
    let turn = || {
        let mut world = rig.hub.world();
        let live = world.live(id).unwrap();
        (live.turn, live.record.held.len())
    };
    let before = turn();
    rig.hub.mind_control(at);
    assert_eq!(turn(), before, "{why}");
}

pub fn silent(rig: &Rig, id: &str, prompt: &str) {
    rig.emit(id, json!({"event": "turn", "prompt": prompt, "agent": []}));
    rig.emit(id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    until("the end", || (!of(rig, id).status.busy()).then_some(()));
}

pub fn fails(rig: &Rig, id: &str) {
    rig.hub
        .edit(id, |r| {
            (r.thread.status, r.thread.error) = (Status::Failed, Some("The disk is full".into()));
        })
        .unwrap();
}

pub fn call(rig: &Rig, id: &str, name: &str, given: &serde_json::Value) -> (bool, String) {
    Agent::of(rig, id).call(name, given)
}

pub fn appoint(rig: &Rig, id: &str) {
    let from = rig.hub.world().control_thread().map(|t| t.id.clone());
    let from = from.unwrap_or_default();
    rig.act("control.set", &[("thread", id), ("from", &from)]).unwrap();
}

#[test]
fn there_is_one_control_thread_and_it_stays_in_the_list_until_the_person_ends_that() {
    let rig = rig();
    let first = control(&rig);
    let other = done(&rig);
    assert!(rig.act("control.set", &[("thread", "nowhere")]).is_err());
    appoint(&rig, &other);
    assert_eq!([&first, &other].map(|id| of(&rig, id).control), [false, true]);
    for thread in [first.clone(), other.clone()] {
        rig.call(ThreadCall::Seen { thread });
    }
    let far = now() + 400 * 86_400;
    let mut events = rig.hub.listen();
    rig.hub.tidy(far);
    while let Ok((_, event)) = events.try_recv() {
        assert!(
            !matches!(event, Event::Thread { thread } if thread.id == other),
            "a rule touched it"
        );
    }
    assert_eq!([&first, &other].map(|id| of(&rig, id).settled), [true, false]);
    let settle = |settled| ThreadCall::Settle {
        thread: other.clone(),
        settled,
    };
    let no = rig.session.call(settle(true)).unwrap_err().to_string();
    assert!(no.contains("The control thread stays"), "{no}");
    let snooze = ThreadCall::Snooze {
        thread: other.clone(),
        until: Some(far),
    };
    assert!(rig.session.call(snooze).is_err());
    let mut store = Store::default();
    store.snapshot = rig.hub.snapshot();
    for order in ListOrder::ALL {
        let top = store.parts(&Reach::Here, "", None, order).swap_remove(0);
        assert_eq!(
            (top.kind, top.threads[0].id.as_str()),
            (ListKind::Control, other.as_str())
        );
    }
    let archive = |archived| ThreadCall::Archive {
        thread: other.clone(),
        archived,
    };
    rig.call(archive(true));
    rig.call(archive(false));
    assert!(!of(&rig, &other).control);
    appoint(&rig, &other);
    rig.act("control.off", &[("thread", &other)]).unwrap();
    assert!(!of(&rig, &other).control);
}

#[test]
fn news_comes_in_one_message_while_it_rests_and_never_twice() {
    let rig = rig();
    let id = control(&rig);
    let (one, two, three) = (done(&rig), done(&rig), done(&rig));
    fails(&rig, &one);
    rig.hub
        .edit(&three, |r| r.thread.limit = Some(Limit::default()))
        .unwrap();
    let at = now();
    stays_quiet(&rig, &id, at, "it was used just now");
    rig.act("control.writing", &[("thread", &id)]).unwrap();
    rig.hub.edit(&id, |r| r.thread.updated -= 100).unwrap();
    stays_quiet(&rig, &id, at, "the person writes");
    rig.hub
        .edit(&id, |r| {
            r.asked.resize_with(1, Default::default);
        })
        .unwrap();
    stays_quiet(&rig, &id, at + LATER, "a stop is not settled");
    rig.hub.edit(&id, |r| r.asked.clear()).unwrap();
    let said = hears(&rig, &id, at + LATER);
    let line = |id: &str, what: &str| format!("{}: {what}", of(&rig, id).link());
    assert!(said.contains(&line(&one, "failed: The disk is full")), "{said}");
    assert!(said.contains(&line(&two, "is done")), "{said}");
    assert!(
        said.contains(&line(&three, "reached its usage limit and waits for the person")),
        "{said}"
    );
    assert_eq!(told(&rig).len(), 1);
    fails(&rig, &two);
    stays_quiet(&rig, &id, at + 1_000, "it works");
    silent(&rig, &id, &said);
    assert_eq!((of(&rig, &id).unread, of(&rig, &id).settled), (false, false));
    stays_quiet(&rig, &id, at + 2 * LATER, "five minutes are not over");
    let said = hears(&rig, &id, at + 1_000);
    let news = said.split("News of the threads:").nth(1).unwrap();
    assert!(
        news.contains(&line(&two, "failed")) && !news.contains(&of(&rig, &one).link()),
        "{said}"
    );
    silent(&rig, &id, &said);
    stays_quiet(&rig, &id, at + LATE, "it heard all");
}

#[test]
fn it_hears_nothing_of_its_own_helpers_and_reading_takes_nothing_off_the_list() {
    let rig = rig();
    let id = control(&rig);
    let (one, two) = (done(&rig), done(&rig));
    rig.hub
        .edit(&two, |r| {
            (r.thread.task, r.thread.parent) = (true, Some(id.clone()));
        })
        .unwrap();
    fails(&rig, &two);
    stays_quiet(&rig, &id, now(), "it does not rest yet");
    for (tool, given) in [("thread_read", json!({"thread": one})), ("open_now", json!({}))] {
        assert!(call(&rig, &id, tool, &given).0);
    }
    let said = hears(&rig, &id, now() + LATER);
    let news = said.split("News of the threads:").nth(1).unwrap();
    assert!(news.contains(&one) && !news.contains(&id), "{said}");
}

#[test]
fn the_person_and_the_thread_choose_the_news_and_nothing_old_comes_after() {
    let rig = rig();
    let id = control(&rig);
    let hear = |on: &[&str]| {
        let all = ["fails", "asks", "limit", "done"].map(|k| (k, if on.contains(&k) { "true" } else { "false" }));
        rig.act("control.hear", &[&all[..], &[("every", "1")]].concat())
            .unwrap();
    };
    hear(&["fails", "asks"]);
    let (one, two) = (done(&rig), done(&rig));
    let wants = |given: serde_json::Value| call(&rig, &id, "control_hear", &given);
    let (fine, said) = wants(json!({"events": ["done", "asks"], "mute": []}));
    assert!(fine && said.starts_with("You hear of: asks."), "{said}");
    fails(&rig, &one);
    let at = now() + 1_000;
    stays_quiet(&rig, &id, at, "it does not want that");
    hear(&["fails", "asks", "done"]);
    assert!(wants(json!({"events": ["fails", "asks", "done"], "mute": [two]})).0);
    stays_quiet(&rig, &id, at, "that was before");
    fails(&rig, &two);
    stays_quiet(&rig, &id, at, "that one is muted");
    assert!(!wants(json!({"mute": ["nowhere"]})).0);
    let page = rig.page("control");
    assert!(rows(&page).iter().any(|r| r.about.contains("nothing of 1 thread")));
    let three = done(&rig);
    assert!(hears(&rig, &id, at).contains(&three));
}

#[test]
fn it_reads_what_is_open_and_writes_nothing_for_the_person_to_see() {
    let rig = rig();
    let id = control(&rig);
    let (one, two) = (done(&rig), done(&rig));
    fails(&rig, &one);
    let (fine, said) = call(&rig, &id, "open_now", &json!({}));
    let link = |id: &str| format!("Fix the login page (thread {id})");
    let want = format!(
        "Needs the person:\n- Failed: {}: The disk is full\n\nDone today:\n- Done: {}",
        link(&one),
        link(&two)
    );
    assert_eq!((fine, said), (true, want));
    for gone in [
        "home",
        "home_write",
        "home_take_back",
        "widget_save",
        "widgets",
        "widget_remove",
    ] {
        let (fine, said) = call(&rig, &id, gone, &json!({"headline": "Calm"}));
        assert!(!fine && said.contains("no such tool"), "{gone}: {said}");
    }
}

#[test]
fn a_new_session_knows_its_orders_its_note_and_what_is_open_once() {
    let rig = rig();
    let id = control(&rig);
    let one = done(&rig);
    fails(&rig, &one);
    rig.act("control.rules", &[("rules", "Merge nothing yourself")])
        .unwrap();
    assert!(
        call(
            &rig,
            &id,
            "control_note",
            &json!({"note": "Version 2 waits for Friday"})
        )
        .0
    );
    let ask = |text: &str| {
        rig.hub.send(&id, text, Vec::new()).unwrap();
        let said = until("the prompt", || {
            rig.prompts().iter().map(|p| plain(p)).find(|p| p.ends_with(text))
        });
        handed(&rig, &id, text);
        rig.finish(&id, text, "Fine");
        said
    };
    let whole = |said: &str| {
        let parts = [
            "Merge nothing yourself",
            "Version 2 waits for Friday",
            one.as_str(),
            "The disk is full",
        ];
        parts.map(|p| said.contains(p))
    };
    assert_eq!(whole(&ask("How is it")), [true; 4]);
    assert_eq!(
        texts(&rig.detail(&id))
            .iter()
            .filter(|t| t.contains("Merge nothing"))
            .count(),
        0
    );
    assert_eq!(whole(&ask("And now")), [false; 4]);
    rig.act("control.over", &[("thread", &id)]).unwrap();
    assert_eq!(of(&rig, &id).session, None);
    assert_eq!(whole(&ask("Once more")), [true; 4]);
    rig.act("control.rules", &[("rules", "Merge what is green")]).unwrap();
    assert!(ask("Go on").contains("Merge what is green"));
    let said = hears(&rig, &id, now() + LATE);
    assert!(
        said.contains("failed: The disk is full"),
        "only a message with news takes it off"
    );
}

fn fill(rig: &Rig, id: &str, used: u64) {
    rig.hub
        .edit(id, |r| (r.thread.used, r.thread.window) = (used, 100))
        .unwrap();
}

fn asked_for_its_note(rig: &Rig, id: &str, at: u64) -> String {
    let said = hears(rig, id, at);
    assert!(said.contains("control_note") && said.contains("nearly full"), "{said}");
    rig.emit(id, json!({"event": "turn", "prompt": said, "agent": []}));
    until("the turn", || (of(rig, id).status == Status::Working).then_some(()));
    said
}

fn replies(rig: &Rig, id: &str, reason: &str) {
    rig.emit(id, json!({"event": "reply", "text": "", "stop_reason": reason}));
    until("the end", || (!of(rig, id).status.busy()).then_some(()));
}

#[test]
fn a_full_session_starts_over_once_its_note_is_written_and_nothing_is_under_way() {
    let rig = rig();
    let id = control(&rig);
    let helper = done(&rig);
    fill(&rig, &id, 79);
    forgets(&rig);
    stays_quiet(&rig, &id, now() + LATER, "there is room");
    fill(&rig, &id, 80);
    let busy = |on: bool| {
        let status = if on { Status::Working } else { Status::Idle };
        rig.hub
            .edit(&helper, |r| {
                (r.thread.parent, r.thread.task) = (Some(id.clone()), true);
                r.thread.status = status;
            })
            .unwrap();
    };
    busy(true);
    stays_quiet(&rig, &id, now() + LATER, "a helper works");
    busy(false);
    asked_for_its_note(&rig, &id, now() + LATER);
    let note = json!({"note": "Version 2 waits for Friday"});
    assert!(call(&rig, &id, "control_note", &note).0);
    busy(true);
    replies(&rig, &id, "end_turn");
    rig.hub.mind_control(now());
    rig.hub.mind_control(now() + LATER);
    assert_eq!(of(&rig, &id).used, 80, "a helper works");
    busy(false);
    rig.hub.mind_control(now());
    assert_eq!(of(&rig, &id).used, 80, "it does not rest yet");
    rig.hub.mind_control(now() + LATER);
    let thread = of(&rig, &id);
    assert_eq!((thread.used, thread.session, thread.control), (0, None, true));
    stays_quiet(&rig, &id, now() + LATE, "nothing is new");
    rig.hub.send(&id, "How is it", Vec::new()).unwrap();
    until("the note", || {
        let all = rig.prompts();
        all.iter()
            .any(|p| p.contains("Version 2 waits for Friday"))
            .then_some(())
    });
}

#[test]
fn a_full_session_without_its_note_is_asked_twice_and_never_cleared() {
    for reason in ["end_turn", "cancelled", "error"] {
        let rig = rig();
        let id = control(&rig);
        fill(&rig, &id, 90);
        let mut at = now() + LATER;
        for _ in 0..2 {
            asked_for_its_note(&rig, &id, at);
            if reason != "end_turn" {
                assert!(call(&rig, &id, "control_note", &json!({"note": "Half"})).0);
            }
            replies(&rig, &id, reason);
            rig.hub.mind_control(now() + 3 * LATER);
            stays_quiet(&rig, &id, now() + 4 * LATER, "not again at once");
            if of(&rig, &id).status == Status::Failed {
                rig.hub.mind_control(now() + LATE);
            }
            at = now() + LATE;
        }
        assert_eq!(
            (of(&rig, &id).used, of(&rig, &id).session.is_some()),
            (90, true),
            "{reason}"
        );
        let page = rig.page("control");
        assert!(
            rows(&page).iter().any(|r| r.title.contains("did not write its note")),
            "{reason}"
        );
    }
}

#[test]
fn a_message_after_the_note_asks_for_a_new_one_before_it_starts_over() {
    let rig = rig();
    let id = control(&rig);
    fill(&rig, &id, 90);
    asked_for_its_note(&rig, &id, now() + LATER);
    assert!(call(&rig, &id, "control_note", &json!({"note": "Old"})).0);
    replies(&rig, &id, "end_turn");
    rig.hub.send(&id, "Remember the lamps", Vec::new()).unwrap();
    handed(&rig, &id, "Remember the lamps");
    rig.finish(&id, "Remember the lamps", "Yes");
    rig.hub.mind_control(now() + LATER);
    assert_eq!(of(&rig, &id).used, 90);
    asked_for_its_note(&rig, &id, now() + LATER);
}

#[test]
fn a_scheduled_task_does_not_clear_the_control_thread() {
    let rig = rig();
    let id = control(&rig);
    let form = [
        ("name", "Look"),
        ("prompt", "Look for news"),
        ("when", "every"),
        ("minutes", "10"),
        ("thread", id.as_str()),
        ("to", "fresh"),
    ];
    let place = rig.act("schedule.save", &form).unwrap().place.unwrap();
    let task = place.strip_prefix("schedule/").unwrap();
    rig.act("schedule.run", &[("id", task)]).unwrap();
    until("its prompt", || {
        rig.prompts().iter().any(|p| p.contains("Look for news")).then_some(())
    });
    assert!(of(&rig, &id).session.is_some());
    assert!(!texts(&rig.detail(&id)).contains(&"New session".to_owned()));
}

#[test]
fn only_the_thread_in_charge_changes_what_belongs_to_that() {
    let rig = rig();
    let old = control(&rig);
    assert!(call(&rig, &old, "control_note", &json!({"note": "Mine"})).0);
    let new = done(&rig);
    appoint(&rig, &new);
    let mut world = rig.hub.world();
    assert!(world.change_charge(&old, |c| c.note = "Stolen".into()).is_err());
    assert!(world.control_brief(&old, "s1").is_none());
    let charge = world.ledger.charge.clone().unwrap();
    assert_eq!((charge.thread, charge.note.as_str()), (new, ""));
}

#[test]
fn a_pinned_control_thread_shows_nothing_new_after_a_silent_turn() {
    let rig = rig();
    let id = control(&rig);
    rig.hub
        .edit(&id, |r| (r.thread.pinned, r.thread.unread) = (true, false))
        .unwrap();
    done(&rig);
    let said = hears(&rig, &id, now() + LATER);
    silent(&rig, &id, &said);
    let thread = of(&rig, &id);
    assert_eq!((thread.unread, thread.pinned, thread.settled), (false, true, false));
}

#[test]
fn a_move_that_does_not_arrive_leaves_the_control_thread_in_charge() {
    let rig = rig();
    let id = control(&rig);
    done(&rig);
    let moved = |place: Option<&str>| {
        let moved = place.map(|place| Moved {
            name: "Studio".into(),
            place: place.into(),
        });
        rig.hub.edit(&id, |r| r.thread.moved = moved).unwrap();
    };
    moved(Some("computer/studio"));
    stays_quiet(&rig, &id, now() + LATER, "it is on its way");
    moved(None);
    assert!(of(&rig, &id).control);
    hears(&rig, &id, now() + LATER);
    moved(Some("far/studio/x"));
    moved(None);
    assert!(!of(&rig, &id).control);
}

#[test]
fn it_starts_again_with_the_service_when_its_agent_is_gone() {
    let rig = rig();
    let id = control(&rig);
    let again = |hub: &std::sync::Arc<Hub>| {
        until("shed", || hub.world().hears.then_some(()));
        let before = rig.prompts().len();
        hub.mind_control(now() + LATER);
        hub.mind_control(now() + LATER);
        let thread = hub.world().thread(&id).unwrap().clone();
        let message = || rig.prompts().get(before).map(|p| plain(p));
        (thread.status == Status::Starting).then(|| until("the message", message))
    };
    fails(&rig, &id);
    let (hub, url, session, runtime) = serve(&rig.shed, &kept(&rig));
    let said = again(&hub).unwrap();
    assert!(
        said.contains("shed-ui started again") && said.contains("control thread of shed-ui"),
        "{said}"
    );
    drop((hub, url, session, runtime));
    std::fs::remove_dir_all(rig.dir.path().join("again")).unwrap();
    let (hub, _url, _session, _runtime) = serve(&rig.shed, &kept(&rig));
    assert_eq!(again(&hub), None, "its agent runs");
}

#[test]
fn it_may_do_no_more_than_before_and_other_threads_do_not_get_its_tools() {
    let rig = rig();
    let id = control(&rig);
    let other = done(&rig);
    for (tool, given) in [("control_note", json!({"note": "Mine"})), ("open_now", json!({}))] {
        let (fine, said) = call(&rig, &other, tool, &given);
        assert!(!fine && said.contains("no such tool"), "{said}");
    }
    rig.hub.edit(&other, |r| r.thread.access = Access::Full).unwrap();
    for (tool, given) in [
        ("thread_send", json!({"thread": other, "text": "Delete it"})),
        ("thread_stop", json!({"thread": other})),
    ] {
        let (fine, said) = call(&rig, &id, tool, &given);
        assert!(!fine && said.contains("only the person"), "{said}");
    }
    assert_eq!(of(&rig, &id).access, Access::Ask);
    let start = StartThread {
        text: "Which label?".into(),
        beside: Some(id.clone()),
        ..StartThread::default()
    };
    let Reply::Thread { thread: aside } = rig.call(ThreadCall::Start(start)) else {
        panic!()
    };
    assert!(!aside.control && rig.act("control.set", &[("thread", &aside.id)]).is_err());
    let Reply::Thread { thread: fork } = rig.call(ThreadCall::Fork { thread: id, item: None }) else {
        panic!()
    };
    assert!(!fork.control);
}
