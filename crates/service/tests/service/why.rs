use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{Event, Limit, ListKind, ListOrder, Reach, Stand, Status, ThreadCall};
use shed_ui_service::now;

use crate::helpers::pair;
use crate::late::{fate, handed, steer_id, steers};
use crate::over::B;
use crate::queue::{send, working};
use crate::rig::{Rig, kept, rig, serve, until};

fn row(rig: &Rig, id: &str) -> Option<String> {
    let parts = rig.session.store().parts(&Reach::Here, "", None, ListOrder::State);
    let needs = parts.iter().filter(|p| p.kind == ListKind::NeedsYou);
    let own = needs.flat_map(|p| &p.threads).find(|t| t.id == id)?;
    Some(own.reason(now()).unwrap())
}

fn says(rig: &Rig, id: &str, want: Option<&str>) {
    until(want.unwrap_or("no line"), || {
        (row(rig, id).as_deref() == want).then_some(())
    });
}

fn begins(rig: &Rig, id: &str, prompt: &str) {
    handed(rig, id, prompt);
    rig.emit(id, json!({"event": "turn", "prompt": prompt, "agent": []}));
}

fn begun(rig: &Rig) -> String {
    let id = rig.start(&rig.project(false), false).id;
    begins(rig, &id, "Fix the login page");
    id
}

fn again(rig: &Rig, id: &str) {
    rig.hub.send(id, "Again", Vec::new()).unwrap();
    begins(rig, id, "Again");
}

#[test]
fn a_row_asks_what_the_agent_asks_until_that_is_answered() {
    let rig = rig();
    let id = begun(&rig);
    let field = json!({"id": "a", "kind": "text", "title": "Which"});
    let question = |id: &str, says: &str| json!({"event": "question", "id": id, "message": says, "fields": [field]});
    rig.emit(&id, question("q1", "Keep the old link?"));
    says(&rig, &id, Some("Keep the old link?"));
    let need = rig.session.store().need_you(&Reach::Here);
    assert_eq!((need.count, need.text.as_str()), (1, "1 needs you"));
    rig.emit(
        &id,
        json!({"event": "approval_request", "id": "7", "tool": "Run ls", "options": []}),
    );
    says(&rig, &id, Some("Run ls"));
    let (hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    let asks = session.store().thread(&id).unwrap().asks.clone();
    assert_eq!(asks.as_deref(), Some("Run ls"));
    drop(hub);
    rig.emit(&id, json!({"event": "approved", "id": "7", "option": "allow-once"}));
    says(&rig, &id, Some("Keep the old link?"));
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    says(&rig, &id, None);
    let store = rig.session.store();
    assert_eq!(store.thread(&id).unwrap().asks, None);
    assert_eq!(store.need_you(&Reach::Here).text, "Nothing needs you");
}

#[test]
fn a_row_says_the_error_of_the_agent_or_how_it_ended() {
    let rig = rig();
    let id = begun(&rig);
    rig.emit(
        &id,
        json!({"event": "state", "state": "error", "note": "The key is not valid"}),
    );
    says(&rig, &id, Some("The key is not valid"));
    again(&rig, &id);
    says(&rig, &id, None);
    rig.emit(
        &id,
        json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"}),
    );
    until("the end", || {
        let store = rig.session.store();
        (store.thread(&id)?.status == Status::Idle).then_some(())
    });
    rig.emit(&id, json!({"event": "exited", "code": 3}));
    says(&rig, &id, Some("The agent exited with status 3"));
    rig.call(ThreadCall::Settle {
        thread: id.clone(),
        settled: true,
    });
    says(&rig, &id, None);
}

#[test]
fn a_row_says_the_usage_limit_with_the_time_until_the_thread_goes_on_by_itself() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    handed(&rig, &id, "Fix the login page");
    rig.finish(&id, "Fix the login page", "Done");
    let limit = |resume| {
        rig.hub
            .edit(&id, |r| {
                r.thread.limit = Some(Limit {
                    since: now(),
                    resets: Some(now() + 7_230),
                    resume,
                });
            })
            .unwrap();
    };
    limit(None);
    until("the limit", || {
        row(&rig, &id).filter(|why| why.starts_with("It reached its usage limit. Resets in 2h"))
    });
    limit(Some(now() + 7_230));
    says(&rig, &id, None);
}

#[test]
fn a_message_that_waits_for_the_person_needs_them() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, B, true);
    send(&rig, &id, "second", false);
    let steer = steer_id(&rig, B);
    fate(&rig, &id, &steer, "failed");
    let mut events = rig.hub.listen();
    let ends = || json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"});
    rig.emit(&id, ends());
    begins(&rig, &id, "second");
    until("the second turn", || {
        (rig.hub.world().thread(&id).unwrap().status == Status::Working).then_some(())
    });
    while let Ok((_, event)) = events.try_recv() {
        if let Event::Thread { thread } = event {
            assert_eq!(thread.unsent, None, "the next message goes by itself");
        }
    }
    rig.emit(&id, ends());
    says(&rig, &id, Some("A message waits for you"));
    rig.call(ThreadCall::Unqueue {
        thread: id.clone(),
        index: 0,
        key: None,
    });
    says(&rig, &id, None);
}

#[test]
fn a_row_names_the_computer_on_which_an_agent_of_it_asks() {
    let pair = pair();
    let thread = pair.hands_over();
    pair.begins(&thread);
    assert_eq!(pair.look(), Stand::Working);
    says(&pair.here, &pair.id, None);
    let asks = json!({"event": "approval_request", "id": "7", "tool": "Run ls", "options": []});
    pair.there.emit(&thread, asks);
    until("the question there", || (pair.look() == Stand::NeedsYou).then_some(()));
    let want = format!("Its agent on {} asks", pair.helper().on);
    says(&pair.here, &pair.id, Some(&want));
}
