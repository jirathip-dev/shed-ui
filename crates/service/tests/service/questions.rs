use crate::late::{end, fate, steer_id, steers};
use crate::over::{B, begins};
use crate::queue::send;
use crate::rig::{Rig, kept, rig, serve, texts, until};
use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::question::written;
use shed_ui_core::{Action, Approval, InputKind, Reply, Status, ThreadCall};

pub fn colour(id: &str) -> Value {
    json!({"event": "question", "id": id, "message": "Which colour?", "fields": [
        {"id": "question_0", "kind": "choice", "title": "Colour", "options": [
            {"value": "Blue", "title": "Blue", "description": "Calm"}, {"value": "Red", "title": "Red"}]},
        {"id": "question_0_custom", "kind": "text", "title": "Other"}]})
}

pub fn asked(rig: &Rig, question: Value) -> (String, Approval) {
    rig.shed.answer(Method::Answer, json!({}));
    let id = rig.start(&rig.project(false), false).id;
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    rig.emit(&id, question);
    let card = until("the card", || {
        let detail = rig.detail(&id);
        detail.approval.filter(|_| detail.thread.status == Status::Approval)
    });
    (id, card)
}

fn answer(rig: &Rig, id: &str, card: &Approval, choice: &str) -> Reply {
    rig.call(ThreadCall::Answer {
        thread: id.into(),
        approval: card.id.clone(),
        asking: Some(card.asking),
        choice: choice.into(),
    })
}

fn form(rig: &Rig, id: &str, card: &Approval) -> Action {
    match answer(rig, id, card, "fill") {
        Reply::Outcome { outcome } => outcome.ask.unwrap(),
        other => panic!("{other:?}"),
    }
}

pub fn given(rig: &Rig) -> Vec<Value> {
    let seen = rig.shed.seen().into_iter();
    seen.filter(|(m, _)| *m == Method::Answer).map(|(_, p)| p).collect()
}

fn working(rig: &Rig, id: &str) {
    until("work without a card", || {
        let detail = rig.detail(id);
        (detail.approval.is_none() && detail.thread.status == Status::Working).then_some(())
    });
}

#[test]
fn only_an_answered_question_gets_a_new_number_when_asked_again() {
    let rig = rig();
    let (id, first) = asked(&rig, colour("q1"));
    let heard = || rig.hub.world().live(&id).unwrap().heard;
    let before = heard();
    rig.emit(&id, colour("q1"));
    until("the repeated question", || (heard() > before).then_some(()));
    assert_eq!(rig.hub.world().live(&id).unwrap().waiting().as_ref(), Some(&first));
    assert_eq!(answer(&rig, &id, &first, "pick:0"), Reply::Done);
    working(&rig, &id);
    rig.emit(&id, colour("q1"));
    let next = until("the same question again", || rig.detail(&id).approval);
    assert_eq!(first.id, next.id);
    assert!(next.asking > first.asking);
    assert_eq!(answer(&rig, &id, &next, "pick:1"), Reply::Done);
    working(&rig, &id);
    assert_eq!(given(&rig).len(), 2);
}

#[test]
fn an_old_card_and_form_cannot_answer_the_same_question_again() {
    let rig = rig();
    let (id, first) = asked(&rig, colour("q1"));
    let old = form(&rig, &id, &first).arg("field question_0", "1");
    let old: Vec<_> = old.args.iter().map(|a| (a.key.as_str(), a.value.as_str())).collect();
    answer(&rig, &id, &first, "pick:0");
    working(&rig, &id);
    rig.emit(&id, colour("q1"));
    let next = until("the same question again", || rig.detail(&id).approval);
    assert_eq!(first.id, next.id);
    let choose = |choice: &str| {
        let call = ThreadCall::Answer {
            thread: id.clone(),
            approval: first.id.clone(),
            asking: Some(first.asking),
            choice: choice.into(),
        };
        rig.session.call(call)
    };
    let filled = first.reply(&id, &written(&[], "field question_0", "1"));
    let refused = [
        choose("pick:1").err(),
        choose("decline").err(),
        choose("fill").err(),
        rig.session.call(filled).err(),
        rig.act("ask.fill", &old).err(),
    ];
    for (at, why) in refused.into_iter().enumerate() {
        let why = why.map_or_default(|w| w.to_string());
        assert!(why.contains("your answer went to nobody"), "{at}: {why}");
    }
    assert_eq!(given(&rig).len(), 1);
    assert_eq!(rig.detail(&id).approval.as_ref(), Some(&next));
    rig.call(next.reply(&id, &written(&[], "field question_0", "1")));
    assert_eq!(given(&rig)[1]["content"], json!({"question_0": "Red"}));
    working(&rig, &id);
}

#[test]
fn an_older_app_answers_without_the_number() {
    let rig = rig();
    let (id, card) = asked(&rig, colour("q1"));
    let old = json!({"do": "answer", "thread": id, "approval": card.id, "choice": "pick:1"});
    let old: ThreadCall = serde_json::from_value(old).unwrap();
    assert_eq!(rig.call(old), Reply::Done);
    working(&rig, &id);
    rig.emit(&id, colour("q2"));
    let next = until("the next card", || rig.detail(&id).approval);
    let old = [("thread", id.as_str()), ("ask", &next.id), ("field question_0", "0")];
    rig.act("ask.fill", &old).unwrap();
    let given: Vec<_> = given(&rig).iter().map(|g| g["content"].clone()).collect();
    assert_eq!(given, [json!({"question_0": "Red"}), json!({"question_0": "Blue"})]);
}

#[test]
fn a_question_gets_a_new_number_when_a_late_message_starts_another_turn() {
    let rig = rig();
    let (id, first) = asked(&rig, colour("q1"));
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, B, true);
    let steer = steer_id(&rig, B);
    end(&rig, &id);
    working(&rig, &id);
    fate(&rig, &id, &steer, "new_turn");
    begins(&rig, &id, B);
    rig.emit(&id, colour("q1"));
    let next = until("the same question again", || rig.detail(&id).approval);
    assert_eq!(first.id, next.id);
    assert!(next.asking > first.asking);
}

#[test]
fn an_option_of_a_single_question_is_a_button() {
    let rig = rig();
    let run = |rig: &Rig| rig.shed.seen().into_iter().find(|(m, _)| *m == Method::Run).unwrap().1;
    let (id, card) = asked(&rig, colour("q1"));
    assert_eq!(
        (&run(&rig)["questions"], &run(&rig)["no_default_mcp"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(
        (card.tool.as_str(), card.detail.as_str()),
        ("Which colour?", "Blue: Calm")
    );
    let names: Vec<&str> = card.options.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["Do not answer", "Blue", "Red", "Write an answer"]);
    assert_eq!(answer(&rig, &id, &card, "pick:1"), Reply::Done);
    let sent =
        json!({"name": format!("ui-{id}"), "request": "q1", "action": "accept", "content": {"question_0": "Red"}});
    assert_eq!(given(&rig), [sent]);
    working(&rig, &id);
    rig.emit(
        &id,
        json!({"event": "question_closed", "id": "q1", "outcome": "accept"}),
    );
    rig.emit(&id, colour("q2"));
    let next = until("the next card", || rig.detail(&id).approval);
    answer(&rig, &id, &next, "decline");
    assert_eq!(given(&rig)[1]["action"], "decline");
}

#[test]
fn a_question_comes_in_parts_and_an_own_answer_goes_beside_a_choice() {
    let rig = rig();
    let (id, card) = asked(&rig, colour("q1"));
    let parts = card.questions.clone().unwrap();
    let [one] = parts.all.as_slice() else {
        panic!("{parts:?}")
    };
    assert_eq!(
        (parts.intro.as_str(), one.text.as_str(), one.label.as_str()),
        ("", "Which colour?", "Colour")
    );
    let picks: Vec<(&str, &str)> = one.picks.iter().map(|p| (p.name.as_str(), p.about.as_str())).collect();
    assert_eq!(picks, [("Blue", "Calm"), ("Red", "")]);
    let given = written(&one.tap(&parts.begin(), "0"), one.own.as_ref().unwrap(), "A dark one");
    assert!(!parts.ready(&parts.begin()) && parts.ready(&given));
    rig.call(card.reply(&id, &given));
    let content = json!({"question_0": "Blue", "question_0_custom": "A dark one"});
    assert_eq!(self::given(&rig)[0]["content"], content);
    working(&rig, &id);
}

#[test]
fn a_question_of_codex_is_told_from_its_heading_and_its_note_is_an_own_answer() {
    let rig = rig();
    let options =
        json!([{"value": "Blue", "title": "Blue"}, {"value": "None of the above", "title": "None of the above"}]);
    let fields = json!([
        {"id": "shade", "kind": "choice", "title": "Which colour?", "description": "Colour", "required": true, "options": options},
        {"id": "shade_note", "kind": "text", "title": "Additional answer or note"},
        {"id": "shades_of_the_roof", "kind": "text", "title": "And the roof?", "default": "none"}]);
    let ask =
        json!({"event": "question", "id": "q1", "message": "Codex needs your input to continue.", "fields": fields});
    let (id, card) = asked(&rig, ask);
    let parts = card.questions.clone().unwrap();
    let [shade, roof] = parts.all.as_slice() else {
        panic!("{parts:?}")
    };
    assert_eq!((shade.text.as_str(), shade.label.as_str()), ("Which colour?", "Colour"));
    assert_eq!((roof.text.as_str(), roof.chosen.as_str()), ("And the roof?", "none"));
    let words = written(&parts.begin(), shade.own.as_ref().unwrap(), "Green");
    assert!(!parts.ready(&words));
    rig.call(card.reply(&id, &shade.tap(&words, "1")));
    let content = json!({"shade": "None of the above", "shade_note": "Green", "shades_of_the_roof": "none"});
    assert_eq!(given(&rig)[0]["content"], content);
    working(&rig, &id);
}

#[test]
fn a_text_that_is_not_beside_a_choice_stays_a_question_of_its_own() {
    let rig = rig();
    let options = json!([{"value": "a", "title": "A"}]);
    let fields = json!([
        {"id": "plan", "kind": "choice", "title": "Deployment environment", "description": "Where?", "options": options},
        {"id": "planning_notes", "kind": "text", "title": "What else?"},
        {"id": "size", "kind": "choice", "title": "Which size?", "options": options},
        {"id": "size_note", "kind": "text", "title": "Note", "default": "Not too big"},
        {"id": "place", "kind": "choice", "title": "Which place?", "options": options},
        {"id": "place_note", "kind": "text", "title": "How far?"},
        {"id": "time", "kind": "choice", "title": "When?", "options": options},
        {"id": "time_custom", "kind": "text", "title": "Duration", "description": "How long?"}]);
    let (_, card) = asked(
        &rig,
        json!({"event": "question", "id": "q1", "message": "Two things", "fields": fields}),
    );
    let all = card.questions.unwrap().all;
    let said: Vec<(&str, &str)> = all.iter().map(|q| (q.text.as_str(), q.label.as_str())).collect();
    let want = [
        ("Where?", "Deployment environment"),
        ("What else?", ""),
        ("Which size?", ""),
        ("Note", ""),
        ("Which place?", ""),
        ("How far?", ""),
        ("When?", ""),
        ("How long?", "Duration"),
    ];
    assert_eq!(said, want);
    assert!(all.iter().all(|q| q.own.is_none()) && all[3].chosen == "Not too big");
}

#[test]
fn the_question_is_found_without_a_question_mark() {
    let rig = rig();
    let options = json!([{"value": "a", "title": "A"}]);
    let fields = json!([
        {"id": "question_0", "kind": "choice", "title": "Deployment environment", "description": "Pick one", "options": options},
        {"id": "place", "kind": "choice", "title": "Pick one", "description": "Deployment environment", "options": options, "required": true}]);
    let (_, card) = asked(
        &rig,
        json!({"event": "question", "id": "q1", "message": "Two things", "fields": fields}),
    );
    let card = card.questions.unwrap();
    let said: Vec<(&str, &str)> = card.all.iter().map(|q| (q.text.as_str(), q.label.as_str())).collect();
    assert_eq!(said, [("Pick one", "Deployment environment"); 2]);
    assert_eq!(card.line, "Pick one Deployment environment");
}

#[test]
fn several_questions_keep_their_order_and_other_fields_stay_a_form() {
    let rig = rig();
    let fields = json!([
        {"id": "tags", "kind": "choices", "title": "Tags", "description": "Which tags?", "required": true,
            "options": [{"value": "a", "title": "A"}, {"value": "b", "title": "B"}]},
        {"id": "size", "kind": "choice", "title": "Which size?", "options": [{"value": "s", "title": "Small"}], "default": "s"},
        {"id": "note", "kind": "text", "title": "A note"}]);
    let ask = |id: &str, fields: &Value| json!({"event": "question", "id": id, "message": "Before I go on", "fields": fields});
    let (id, card) = asked(&rig, ask("q1", &fields));
    let parts = card.questions.clone().unwrap();
    let texts: Vec<&str> = parts.all.iter().map(|q| q.text.as_str()).collect();
    assert_eq!(
        (parts.intro.as_str(), texts),
        ("Before I go on", vec!["Which tags?", "Which size?", "A note"])
    );
    assert!(parts.all[0].several && parts.all[1].picked(&parts.begin(), "0") && parts.all[2].picks.is_empty());
    assert!(!parts.ready(&parts.begin()));
    let given = parts.all[0].tap(&parts.all[0].tap(&parts.begin(), "0"), "1");
    rig.call(card.reply(&id, &given));
    assert_eq!(
        self::given(&rig)[0]["content"],
        json!({"tags": ["a", "b"], "size": "s"})
    );
    working(&rig, &id);
    let mut other = fields;
    other
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "count", "kind": "integer"}));
    rig.emit(&id, ask("q2", &other));
    let next = until("the next card", || rig.detail(&id).approval);
    assert!(next.questions.is_none() && next.options.iter().any(|o| o.id == "fill"));
}

#[test]
fn a_form_sends_each_field_as_its_own_kind_and_stays_open_when_refused() {
    let rig = rig();
    let (id, card) = asked(
        &rig,
        json!({"event": "question", "id": "q1", "message": "Tell me", "fields": [
            {"id": "tags", "kind": "choices", "title": "Tags", "description": "Which tags?",
                "options": [{"value": "a", "title": "A"}, {"value": "b", "title": "B"}, {"value": "c", "title": "C"}]},
            {"id": "size", "kind": "choice", "description": "Which size?",
                "options": [{"value": "s", "title": "Small"}], "default": "s"},
            {"id": "count", "kind": "integer", "title": "Count", "required": true},
            {"id": "share", "kind": "number"},
            {"id": "sure", "kind": "boolean", "default": true},
            {"id": "note", "kind": "text"}]}),
    );
    let said = "The agent asked: Which tags? Which size?".to_owned();
    assert!(texts(&rig.detail(&id)).contains(&said));
    let form = form(&rig, &id, &card);
    let kinds: Vec<InputKind> = form.inputs.iter().map(|i| i.kind).collect();
    let line = InputKind::Line;
    assert_eq!(
        kinds,
        [InputKind::Many, InputKind::Choice, line, line, InputKind::Switch, line]
    );
    assert_eq!(
        (form.inputs[1].value.as_str(), form.inputs[4].value.as_str()),
        ("0", "true")
    );
    let fill = |count: &str| {
        let mut args: Vec<(&str, &str)> = form.args.iter().map(|a| (a.key.as_str(), a.value.as_str())).collect();
        args.extend([("field tags", "2,0"), ("field size", "none"), ("field count", count)]);
        args.extend([("field share", "1.5"), ("field sure", "false"), ("field note", "")]);
        rig.act(&form.act, &args)
    };
    for (count, why) in [("", "Answer “Count” first"), ("two", "“Count” takes a whole number")] {
        assert!(fill(count).unwrap_err().to_string().contains(why));
    }
    assert!(rig.detail(&id).approval.is_some() && given(&rig).is_empty());
    fill("2").unwrap();
    let content = json!({"tags": ["c", "a"], "count": 2, "share": 1.5, "sure": false});
    assert_eq!(given(&rig)[0]["content"], content);
    working(&rig, &id);
}

#[test]
fn a_question_goes_with_its_turn_and_comes_back_after_a_restart() {
    let rig = rig();
    let (id, first) = asked(&rig, colour("q1"));
    assert_eq!(answer(&rig, &id, &first, "pick:0"), Reply::Done);
    working(&rig, &id);
    rig.emit(&id, colour("q1"));
    let card = until("the second asking", || rig.detail(&id).approval);
    rig.shed.with(|w| {
        let mut open = colour("q1");
        open.as_object_mut().unwrap().remove("event");
        let session = w.terminal(&format!("ui-{id}")).unwrap().session.as_mut().unwrap();
        session.questions = vec![serde_json::from_value(open).unwrap()];
    });
    let (_hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    let restored = || {
        let opened = session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
        let Reply::Detail { detail } = opened else {
            panic!("no thread")
        };
        detail
    };
    let again = until("the card after a restart", || restored().approval);
    assert_eq!(again, card);
    rig.emit(
        &id,
        json!({"event": "question_closed", "id": "q1", "outcome": "withdrawn"}),
    );
    until("work without a card after a restart", || {
        let detail = restored();
        (detail.approval.is_none() && detail.thread.status == Status::Working).then_some(())
    });
}
