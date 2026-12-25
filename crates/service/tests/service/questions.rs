use crate::rig::{Rig, kept, rig, serve, texts, until};
use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::{Action, Approval, InputKind, Reply, Status, ThreadCall};

fn colour(id: &str) -> Value {
    json!({"event": "question", "id": id, "message": "Which colour?", "fields": [
        {"id": "question_0", "kind": "choice", "title": "Colour", "options": [
            {"value": "Blue", "title": "Blue", "description": "Calm"}, {"value": "Red", "title": "Red"}]},
        {"id": "question_0_custom", "kind": "text", "title": "Other"}]})
}

fn asked(rig: &Rig, question: Value) -> (String, Approval) {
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
        choice: choice.into(),
    })
}

fn form(rig: &Rig, id: &str, card: &Approval) -> Action {
    match answer(rig, id, card, "fill") {
        Reply::Outcome { outcome } => outcome.ask.unwrap(),
        other => panic!("{other:?}"),
    }
}

fn given(rig: &Rig) -> Vec<Value> {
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
    let (id, card) = asked(&rig, colour("q1"));
    rig.shed.with(|w| {
        let mut open = colour("q1");
        open.as_object_mut().unwrap().remove("event");
        let session = w.terminal(&format!("ui-{id}")).unwrap().session.as_mut().unwrap();
        session.questions = vec![serde_json::from_value(open).unwrap()];
    });
    let (_hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    let again = until("the card after a restart", || {
        let opened = session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
        let Reply::Detail { detail } = opened else {
            panic!("no thread")
        };
        detail.approval
    });
    assert_eq!(again, card);
    rig.emit(
        &id,
        json!({"event": "question_closed", "id": "q1", "outcome": "withdrawn"}),
    );
    working(&rig, &id);
}
