use serde_json::json;
use shed_client::proto::{Input, Method, unframe};
use shed_ui_core::{Approval, Reply, Status, ThreadCall};
use shed_ui_service::now;

use crate::charge::{news, without_done};
use crate::control::{LATE, LATER, control, done, hears, of, silent};
use crate::late::handed;
use crate::own::{self, Agent, busy};
use crate::rig::{Rig, kept, rig, serve, until};

fn question(id: &str, says: &str) -> serde_json::Value {
    let field = json!({"id": "a", "kind": "text", "title": "Which"});
    json!({"event": "question", "id": id, "message": says, "fields": [field]})
}

pub fn asks(rig: &Rig, id: &str, question: &str) {
    asks_as(rig, id, question, question);
}

fn asks_as(rig: &Rig, id: &str, card: &str, question: &str) {
    let card = Approval {
        id: card.into(),
        tool: question.into(),
        ..Approval::default()
    };
    rig.hub
        .edit(id, |r| (r.thread.status, r.approval) = (Status::Approval, Some(card)))
        .unwrap();
}

#[test]
fn two_questions_before_one_message_are_both_told() {
    let rig = rig();
    let id = control(&rig);
    without_done(&rig);
    let one = done(&rig);
    asks(&rig, &one, "Push it");
    asks(&rig, &one, "Merge it");
    let said = hears(&rig, &id, now() + LATER);
    let all = news(&said);
    assert!(all.contains("needed the person, but that is over: Push it"), "{all}");
    assert!(all.contains("needs the person: Merge it"), "{all}");
}

#[test]
fn a_question_that_stands_through_a_start_is_told_once() {
    let rig = rig();
    let id = control(&rig);
    without_done(&rig);
    let one = done(&rig);
    rig.hub.send(&one, "Go on", Vec::new()).unwrap();
    handed(&rig, &one, "Go on");
    rig.emit(&one, json!({"event": "turn", "prompt": "Go on", "agent": []}));
    for id in ["q1", "q2", "q3"] {
        rig.emit(&one, question(id, "Which lamp?"));
    }
    let open = || rig.hub.world().live(&one).unwrap().asks.len();
    until("the questions", || (open() == 3).then_some(()));
    let said = hears(&rig, &id, now() + LATER);
    assert!(news(&said).contains("needs the person"), "{said}");
    silent(&rig, &id, &said);
    let (hub, _url, _session, _runtime) = serve(&rig.shed, &kept(&rig));
    until("the connection", || hub.world().hears.then_some(()));
    for id in ["q1", "q2", "q3"] {
        rig.emit(&one, question(id, "Which lamp?"));
    }
    let open = || hub.world().live(&one).unwrap().asks.len();
    until("the questions again", || (open() == 3).then_some(()));
    hub.mind_control(now() + LATE);
    assert!(!hub.world().thread(&id).unwrap().status.busy());
}

#[test]
fn a_question_under_an_old_id_is_news_once_the_first_is_answered() {
    for session in [None, Some("s2")] {
        let rig = rig();
        let id = control(&rig);
        without_done(&rig);
        let one = done(&rig);
        asks(&rig, &one, "q1");
        let said = hears(&rig, &id, now() + LATER);
        silent(&rig, &id, &said);
        rig.hub
            .edit(&one, |r| {
                (r.thread.status, r.approval) = (Status::Working, None);
                r.thread.session = session.map(str::to_owned).or(r.thread.session.take());
            })
            .unwrap();
        asks(&rig, &one, "q1");
        let said = hears(&rig, &id, now() + LATE);
        assert!(news(&said).contains("needs the person: q1"), "{said}");
    }
}

#[test]
fn a_new_session_asks_anew_although_the_last_question_was_open_through_a_start() {
    for session in ["s1", "s2"] {
        let rig = rig();
        let id = control(&rig);
        without_done(&rig);
        let one = done(&rig);
        asks(&rig, &one, "q1");
        let called = rig.hub.world().live(&one).unwrap().record.called.clone();
        rig.hub
            .edit(&one, |r| (r.thread.status, r.approval) = (Status::Working, None))
            .unwrap();
        crate::control::forgets(&rig);
        rig.hub.world().live(&one).unwrap().record.called = called;
        rig.hub
            .edit(&one, |r| r.thread.session = Some(session.to_owned()))
            .unwrap();
        asks(&rig, &one, "q1");
        let waits = rig.hub.world().ledger.lines.len();
        assert_eq!(waits, usize::from(session == "s2"), "{session}");
        assert!(of(&rig, &id).control);
    }
}

#[test]
fn a_question_that_came_second_is_told_also_when_it_was_taken_back() {
    let rig = rig();
    let id = control(&rig);
    without_done(&rig);
    let one = done(&rig);
    rig.hub.send(&one, "Go on", Vec::new()).unwrap();
    handed(&rig, &one, "Go on");
    rig.emit(&one, json!({"event": "turn", "prompt": "Go on", "agent": []}));
    rig.emit(&one, question("q1", "Which lamp?"));
    rig.emit(&one, question("q2", "Which hall?"));
    let open = || rig.hub.world().live(&one).unwrap().asks.len();
    until("both", || (open() == 2).then_some(()));
    rig.emit(
        &one,
        json!({"event": "question_closed", "id": "q2", "outcome": "withdrawn"}),
    );
    until("the first one", || (open() == 1).then_some(()));
    let said = hears(&rig, &id, now() + LATER);
    let all = news(&said);
    assert!(all.contains("needs the person: Which lamp?"), "{all}");
    assert!(
        all.contains("needed the person, but that is over: Which hall?"),
        "{all}"
    );
}

#[test]
fn another_question_under_the_id_of_a_closed_one_is_not_taken_for_that() {
    let rig = rig();
    let id = control(&rig);
    without_done(&rig);
    let one = done(&rig);
    let works = || {
        rig.hub
            .edit(&one, |r| (r.thread.status, r.approval) = (Status::Working, None))
            .unwrap()
    };
    asks_as(&rig, &one, "q1", "Push it");
    works();
    asks_as(&rig, &one, "q1", "Merge it");
    let said = hears(&rig, &id, now() + LATER);
    let all = news(&said);
    assert!(all.contains("needed the person, but that is over: Push it"), "{all}");
    assert!(all.contains("needs the person: Merge it"), "{all}");
}

#[test]
fn a_second_question_counts_also_when_only_the_list_of_shed_tells_of_it() {
    let rig = rig();
    control(&rig);
    without_done(&rig);
    let one = done(&rig);
    let open = |ids: &[&str]| {
        let form = |id: &&str| {
            let mut form = question(id, id);
            form.as_object_mut().unwrap().remove("event");
            serde_json::from_value(form).unwrap()
        };
        let all: Vec<_> = ids.iter().map(form).collect();
        rig.hub.line_up_questions(&one, &all).unwrap();
        let world = rig.hub.world();
        world.ledger.lines.iter().map(|l| l.why.clone()).collect::<Vec<_>>()
    };
    assert_eq!(open(&["q1"]), ["q1"]);
    assert_eq!(open(&["q1", "q2"]), ["q1", "q2"]);
    assert_eq!(open(&["q2"]), ["q1", "q2"]);
}

#[test]
fn a_question_that_takes_the_place_of_another_under_the_same_id_is_told_too() {
    let rig = rig();
    let id = control(&rig);
    without_done(&rig);
    let one = done(&rig);
    asks_as(&rig, &one, "q1", "Push it");
    asks_as(&rig, &one, "q1", "Merge it");
    let said = hears(&rig, &id, now() + LATER);
    let all = news(&said);
    assert!(all.contains("needed the person, but that is over: Push it"), "{all}");
    assert!(all.contains("needs the person: Merge it"), "{all}");
}

#[test]
fn a_question_that_is_asked_twice_is_open_only_once() {
    let rig = rig();
    let id = control(&rig);
    without_done(&rig);
    let one = done(&rig);
    asks_as(&rig, &one, "q1", "Push it");
    rig.hub
        .edit(&one, |r| (r.thread.status, r.approval) = (Status::Working, None))
        .unwrap();
    asks_as(&rig, &one, "q1", "Push it");
    let said = hears(&rig, &id, now() + LATER);
    let all = news(&said);
    assert_eq!(
        all.matches("needed the person, but that is over: Push it").count(),
        1,
        "{all}"
    );
    assert_eq!(all.matches("needs the person: Push it").count(), 1, "{all}");
}

fn opens(rig: &Rig) -> String {
    let one = done(rig);
    rig.hub.send(&one, "Go on", Vec::new()).unwrap();
    handed(rig, &one, "Go on");
    rig.emit(&one, json!({"event": "turn", "prompt": "Go on", "agent": []}));
    one
}

fn shows(rig: &Rig, id: &str, want: &[&str]) {
    until("the questions", || {
        let mut world = rig.hub.world();
        let open: Vec<&str> = world.live(id).unwrap().forms().map(|c| c.tool.as_str()).collect();
        (open == want).then_some(())
    });
}

fn meanwhile(rig: &Rig, id: &str, open: &[(&str, &str)]) {
    let form = |(id, says): &(&str, &str)| {
        let mut form = question(id, says);
        form.as_object_mut().unwrap().remove("event");
        serde_json::from_value(form).unwrap()
    };
    let signs = || rig.hub.world().live(id).unwrap().signs;
    let before = signs();
    rig.shed.with(|w| {
        w.close_streams();
        let session = w.terminal(&format!("ui-{id}")).unwrap().session.as_mut().unwrap();
        session.questions = open.iter().map(form).collect();
    });
    until("the connection", || (signs() > before).then_some(()));
}

fn withdrawn(rig: &Rig, id: &str, question: &str) {
    rig.emit(
        id,
        json!({"event": "question_closed", "id": question, "outcome": "withdrawn"}),
    );
}

#[test]
fn a_question_that_changed_while_shed_was_away_takes_the_place_of_the_old_one() {
    let rig = rig();
    let id = control(&rig);
    without_done(&rig);
    let one = opens(&rig);
    rig.emit(&one, question("q1", "Push it"));
    rig.emit(&one, question("q2", "Which lamp?"));
    shows(&rig, &one, &["Push it", "Which lamp?"]);
    meanwhile(&rig, &one, &[("q1", "Push it"), ("q2", "Which hall?")]);
    shows(&rig, &one, &["Push it", "Which hall?"]);
    assert_eq!(rig.hub.world().ledger.lines.len(), 3);
    meanwhile(&rig, &one, &[("q1", "Merge it"), ("q2", "Which hall?")]);
    shows(&rig, &one, &["Merge it", "Which hall?"]);
    until("the card in the app", || {
        rig.detail(&one).approval.filter(|card| card.tool == "Merge it")
    });
    let all = hears(&rig, &id, now() + LATER);
    for (old, new) in [("Push it", "Merge it"), ("Which lamp?", "Which hall?")] {
        assert!(
            all.contains(&format!("needed the person, but that is over: {old}")),
            "{all}"
        );
        assert!(all.contains(&format!("needs the person: {new}")), "{all}");
    }
}

fn answers(rig: &Rig) -> Vec<String> {
    let seen = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Answer);
    seen.map(|(_, p)| p["request"].as_str().unwrap().to_owned()).collect()
}

fn choose(rig: &Rig, thread: &str, card: &str, choice: &str) -> Result<Reply, shed_ui_client::Error> {
    choose_as(rig, thread, (card, None), choice)
}

fn choose_as(
    rig: &Rig,
    thread: &str,
    (card, asking): (&str, Option<u64>),
    choice: &str,
) -> Result<Reply, shed_ui_client::Error> {
    rig.session.call(ThreadCall::Answer {
        thread: thread.into(),
        approval: card.into(),
        asking,
        choice: choice.into(),
    })
}

fn card(rig: &Rig, id: &str, says: &str) -> Approval {
    until("the card", || {
        rig.hub.world().live(id).unwrap().waiting().filter(|c| c.tool == says)
    })
}

#[test]
fn an_answer_takes_away_only_the_question_it_was_for() {
    let rig = rig();
    let one = opens(&rig);
    rig.shed.answer(Method::Answer, json!({}));
    rig.emit(&one, question("q1", "Push it"));
    let old = card(&rig, &one, "Push it").id;
    rig.shed.hold(Method::Answer, None);
    std::thread::scope(|scope| {
        scope.spawn(|| choose(&rig, &one, &old, "decline"));
        until("the answer", || (answers(&rig).len() == 1).then_some(()));
        rig.emit(&one, question("q1", "Merge it"));
        shows(&rig, &one, &["Merge it"]);
        rig.shed.release(Method::Answer, None);
    });
    shows(&rig, &one, &["Merge it"]);
}

#[test]
fn an_answer_to_the_card_of_before_is_refused_when_another_question_took_its_id() {
    let rig = rig();
    let one = opens(&rig);
    rig.shed.answer(Method::Answer, json!({}));
    let pick = |says: &str, first: &str| {
        let options = [
            json!({"value": first, "title": first}),
            json!({"value": "No", "title": "No"}),
        ];
        json!({"event": "question", "id": "q1", "message": says,
            "fields": [{"id": "a", "kind": "choice", "title": "Which", "options": options}]})
    };
    rig.emit(&one, pick("Which way?", "Push it"));
    let old = card(&rig, &one, "Which way?");
    assert_eq!(old.id, "q1");
    rig.emit(&one, pick("Which way?", "Delete it"));
    let new = until("the other options", || {
        let card = rig.hub.world().live(&one).unwrap().waiting();
        card.filter(|c| c.options.iter().any(|o| o.name == "Delete it"))
    });
    let filled = [("thread", one.as_str()), ("ask", old.id.as_str()), ("field a", "0")];
    for refused in [
        choose(&rig, &one, &old.id, "pick:0").err(),
        choose(&rig, &one, &old.id, "decline").err(),
        choose(&rig, &one, &old.id, "fill").err(),
        rig.act("ask.fill", &filled).err(),
    ] {
        assert!(refused.is_some());
    }
    assert_eq!(answers(&rig), [""; 0]);
    choose(&rig, &one, &new.id, "pick:0").unwrap();
    assert_eq!(answers(&rig), ["q1"]);
    shows(&rig, &one, &[]);
}

#[test]
fn a_question_keeps_the_id_of_its_card_through_a_start_and_an_old_card_stays_refused() {
    let rig = rig();
    let one = opens(&rig);
    rig.emit(&one, question("q1", "Push it"));
    let old = card(&rig, &one, "Push it").id;
    meanwhile(&rig, &one, &[("q1", "Merge it")]);
    let new = card(&rig, &one, "Merge it").id;
    assert_ne!(old, new);
    let (hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    let again = until("the card after the start", || hub.world().live(&one).unwrap().waiting());
    assert_eq!((again.id, again.tool.as_str()), (new, "Merge it"));
    let answer = ThreadCall::Answer {
        thread: one,
        approval: old,
        asking: None,
        choice: "decline".into(),
    };
    let no = session.call(answer).unwrap_err().to_string();
    assert!(no.contains("your answer went to nobody"), "{no}");
}

fn allowed(rig: &Rig) -> Vec<String> {
    let sent = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Send);
    let inputs = sent.flat_map(|(_, p)| unframe(p["text"].as_str().unwrap_or_default()).unwrap_or_default());
    let named = inputs.filter_map(|i| match i {
        Input::Approve { request, .. } => request,
        _ => None,
    });
    named.collect()
}

#[test]
fn a_permission_is_not_given_to_another_command_under_the_same_id() {
    let rig = rig();
    let one = opens(&rig);
    let wants = |tool: &str| {
        let options = json!([{"id": "yes", "name": "Yes", "kind": "allow_once"}]);
        rig.emit(
            &one,
            json!({"event": "approval_request", "id": "7", "tool": tool, "options": options}),
        );
        card(&rig, &one, tool).id
    };
    let old = wants("ls");
    let new = wants("rm notes");
    assert_eq!((old.as_str(), wants("rm notes") == new), ("7", true));
    let no = choose(&rig, &one, &old, "yes").unwrap_err().to_string();
    assert!(no.contains("your answer went to nobody"), "{no}");
    assert_eq!(allowed(&rig), [""; 0]);
    choose(&rig, &one, &new, "yes").unwrap();
    assert_eq!(allowed(&rig), ["7"]);
}

#[test]
fn an_old_card_does_not_give_the_same_permission_again() {
    let rig = rig();
    let one = opens(&rig);
    let wants = || {
        let options = json!([{"id": "yes", "name": "Yes", "kind": "allow_once"}]);
        rig.emit(
            &one,
            json!({"event": "approval_request", "id": "7", "tool": "ls", "options": options}),
        );
        card(&rig, &one, "ls")
    };
    let old = wants();
    rig.emit(&one, json!({"event": "approved", "id": "7", "option": "yes"}));
    until("no card", || {
        rig.hub.world().live(&one).unwrap().waiting().is_none().then_some(())
    });
    let new = wants();
    assert_eq!(old.id, new.id);
    let no = choose_as(&rig, &one, (&old.id, Some(old.asking)), "yes")
        .unwrap_err()
        .to_string();
    assert!(no.contains("your answer went to nobody"), "{no}");
    assert_eq!(allowed(&rig), [""; 0]);
    choose_as(&rig, &one, (&new.id, Some(new.asking)), "yes").unwrap();
    assert_eq!(allowed(&rig), ["7"]);
}

#[test]
fn a_question_whose_end_was_told_is_news_when_it_is_open_again() {
    for away in [false, true] {
        let rig = rig();
        let id = control(&rig);
        without_done(&rig);
        let one = opens(&rig);
        rig.emit(&one, question("q1", "Push it"));
        rig.emit(&one, question("q2", "Which hall?"));
        shows(&rig, &one, &["Push it", "Which hall?"]);
        withdrawn(&rig, &one, "q2");
        shows(&rig, &one, &["Push it"]);
        let said = hears(&rig, &id, now() + LATER);
        assert!(said.contains("but that is over: Which hall?"), "{said}");
        let (first, news) = if away {
            meanwhile(&rig, &one, &[("q1", "Merge it"), ("q2", "Which hall?")]);
            ("Merge it", 2)
        } else {
            rig.emit(&one, question("q2", "Which hall?"));
            ("Push it", 1)
        };
        shows(&rig, &one, &[first, "Which hall?"]);
        silent(&rig, &id, &said);
        let said = hears(&rig, &id, now() + LATE);
        assert!(said.contains("needs the person: Which hall?"), "{said}");
        assert_eq!(said.matches("needs the person").count(), news, "{said}");
    }
}

#[test]
fn a_secret_may_have_the_name_that_the_number_of_an_asking_has() {
    let rig = rig();
    let id = busy(&rig);
    let agent = Agent::of(&rig, &id);
    let wants = json!({"title": "A word", "reason": "To go on", "names": ["asking"]});
    let (filled, given) = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| agent.call("ask_secret", &wants));
        let ask = own::card(&rig, &id);
        let sent = [("thread", id.as_str()), ("ask", &ask), ("asking", "words")];
        let filled = rig.act("ask.fill", &sent);
        if filled.is_err() {
            rig.call(ThreadCall::Answer {
                thread: id.clone(),
                approval: ask.clone(),
                asking: None,
                choice: "decline".into(),
            });
        }
        (filled.map(drop), waiting.join().unwrap())
    });
    filled.unwrap();
    assert!(given.0 && given.1.contains("asking: /"), "{}", given.1);
}
