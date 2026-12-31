use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{Access, Approval, Status, ThreadCall};

use crate::asked::asks;
use crate::computers::{begun, link};
use crate::helped::{slow_folder, while_read};
use crate::lists::{looks, picks, sent, trusts};
use crate::pushes::{Letters, apple, hear, made, phone, set};
use crate::questions::{asked, colour, given};
use crate::rig::{Rig, kept, rig, rows, serve, until};

#[test]
fn only_new_questions_after_the_first_list_alert_once() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "read");
    let (address, letters) = apple(&here);
    assert!(set(&here, &address, &made()));
    let one = phone(&here, "One");
    assert!(hear(&one, "01", false, true));
    let project = there.project(false);
    let question = || {
        let id = there.start(&project, false).id;
        asks(&there, &id, "Continue?");
        id
    };
    question();
    looks(&here, &far);
    assert_eq!(sent(&letters).len(), 0);
    let new = question();
    looks(&here, &far);
    looks(&here, &far);
    let all = sent(&letters);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].1["page"], format!("far/{far}/{new}"));
    here.hub.world().there.get_mut(&far).unwrap().since = 1;
    question();
    looks(&here, &far);
    assert_eq!(sent(&letters).len(), 1);
}

#[test]
fn a_link_without_answers_gets_only_the_permission_heading() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "read");
    let id = begun(&there, Access::Ask);
    let card = Approval {
        id: "request".into(),
        tool: "Run command".into(),
        detail: "cat example.txt".into(),
        ..Approval::default()
    };
    there
        .hub
        .edit(&id, |r| {
            r.thread.status = Status::Approval;
            r.approval = Some(card.clone());
        })
        .unwrap();
    let computer = here.hub.computer(&far).unwrap();
    let read = || computer.have("thread_read", &json!({"thread": id})).unwrap()["structuredContent"].clone();
    let seen = read();
    assert_eq!(seen["answers"], false);
    assert_eq!(seen["asks"]["tool"], card.tool);
    assert!(!seen.to_string().contains(&card.detail));
    there
        .hub
        .edit(&id, |r| r.approval.as_mut().unwrap().tool.clone_from(&card.detail))
        .unwrap();
    assert!(!read().to_string().contains(&card.detail));
    trusts(&there, "true");
    let allowed = read();
    assert_eq!(allowed["answers"], true);
    assert_eq!(allowed["asks"]["detail"], card.detail);
}

#[test]
fn an_old_linked_button_and_form_cannot_answer_the_same_question_again() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "full");
    let (id, first) = asked(&there, colour("q1"));
    let page = format!("far/{far}/{id}");
    let shown = here.page(&page);
    let button = rows(&shown)
        .into_iter()
        .flat_map(|r| &r.actions)
        .find(|a| a.name == "Red")
        .unwrap();
    let form = picks(&here, &page, "Write an answer")
        .unwrap()
        .ask
        .unwrap()
        .arg("field question_0_custom", "Green");
    there
        .hub
        .answer(&id, (&first.id, Some(first.asking)), "pick:0")
        .unwrap();
    there.emit(&id, colour("q1"));
    let next = until("asked again", || {
        there.detail(&id).approval.filter(|a| a.asking > first.asking)
    });
    assert_eq!(first.id, next.id);
    for old in [button, &form] {
        let args: Vec<_> = old.args.iter().map(|a| (a.key.as_str(), a.value.as_str())).collect();
        let why = here.act(&old.act, &args).unwrap_err().to_string();
        assert!(
            why.contains("That request is over, so your answer went to nobody"),
            "{why}"
        );
        assert_eq!(there.hub.world().live(&id).unwrap().waiting().as_ref(), Some(&next));
        assert_eq!(given(&there).len(), 1);
    }
}

fn revoke(there: &Rig, remove: bool) -> &'static str {
    if remove {
        there.hub.drop_outsider(&there.hub.outsiders()[0].id).unwrap();
        "It does not know this link any more. Link that computer again"
    } else {
        trusts(there, "false");
        "There is no such tool, or this app may not use it"
    }
}

#[test]
fn a_linked_start_checks_its_right_after_choosing_the_worktree() {
    for remove in [false, true] {
        let (here, there) = (rig(), rig());
        let far = link(&here, &there, "ask");
        trusts(&there, "true");
        let computer = here.hub.computer(&far).unwrap();
        let project = there.project(true);
        let slow = slow_folder(std::path::Path::new(&project.path));
        let start = json!({"project": project.id, "worktree": true, "prompt": "Look", "once": "first"});
        std::thread::scope(|scope| {
            let pending = scope.spawn(|| computer.have("thread_start", &start));
            let why = while_read(&slow, || revoke(&there, remove));
            let refused = pending.join().unwrap().unwrap_err().0;
            assert!(refused.ends_with(why), "{refused}");
        });
        assert_eq!(there.hub.snapshot().threads.len(), 0);
        assert_eq!(there.prompts().len(), 0);
    }
}

fn starting(there: &Rig) -> (Rig, String) {
    let here = rig();
    let far = link(&here, there, "ask");
    trusts(there, "true");
    there.shed.hold(Method::Run, None);
    let computer = here.hub.computer(&far).unwrap();
    let start = json!({"prompt": "Look", "once": "first"});
    let told = computer.have("thread_start", &start).unwrap();
    let id = told["structuredContent"]["thread"].as_str().unwrap();
    until("the agent starting", || (!there.starts(id).is_empty()).then_some(()));
    (here, id.to_owned())
}

fn refused(there: &Rig, id: &str, why: &str) {
    crate::late::is(there, id, Status::Failed);
    let record = there.hub.world().live(id).unwrap().record.clone();
    assert_eq!(record.thread.error.as_deref(), Some(why));
    assert_eq!(record.queued(), ["Look"]);
    assert!(record.waits_for_person());
    assert!(!there.hub.send_due(id).unwrap());
    assert_eq!(there.prompts().len(), 0);
}

#[test]
fn a_linked_start_checks_again_before_giving_the_first_prompt() {
    for remove in [false, true] {
        let there = rig();
        let (_here, id) = starting(&there);
        let why = revoke(&there, remove);
        there.shed.release(Method::Run, None);
        refused(&there, &id, why);
    }
}

fn put_off(there: &Rig, id: &str, remove: Option<bool>) {
    let (setting, turn) = {
        let mut world = there.hub.world();
        let live = world.live(id).unwrap();
        (std::sync::Arc::clone(&live.setting), live.turn)
    };
    let guard = setting.lock().unwrap();
    there.shed.release(Method::Run, None);
    until("the first prompt being tried again", || {
        (there.hub.world().live(id).unwrap().turn > turn).then_some(())
    });
    let why = remove.map(|remove| revoke(there, remove));
    drop(guard);
    if let Some(why) = why {
        refused(there, id, why);
    }
}

#[test]
fn a_linked_start_checks_its_right_on_retry() {
    for remove in [false, true] {
        let there = rig();
        let (_here, id) = starting(&there);
        put_off(&there, &id, Some(remove));
    }
}

#[test]
fn a_linked_start_retries_once_while_allowed() {
    let there = rig();
    let (_here, id) = starting(&there);
    put_off(&there, &id, None);
    crate::late::handed(&there, &id, "Look");
    assert_eq!(there.prompts().len(), 1);
    assert_eq!(crate::over::queued(&there, &id).len(), 0);
}

#[test]
fn send_now_takes_over_a_refused_linked_start() {
    let there = rig();
    let (_here, id) = starting(&there);
    put_off(&there, &id, Some(true));
    there.call(ThreadCall::Hurry {
        thread: id.clone(),
        index: 0,
        key: None,
    });
    crate::late::handed(&there, &id, "Look");
    assert_eq!(there.prompts().len(), 1);
}

fn listening(here: &Rig) -> Letters {
    let (address, letters) = apple(here);
    assert!(set(here, &address, &made()));
    assert!(hear(&phone(here, "Here"), "02", false, true));
    letters
}

#[test]
fn a_permission_hiding_a_question_does_not_make_it_news_again() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "read");
    let letters = listening(&here);
    looks(&here, &far);
    let (id, first) = asked(&there, colour("q1"));
    let alerts = || {
        looks(&here, &far);
        sent(&letters).len()
    };
    assert_eq!(alerts(), 1);
    let old = shed_ui_service::now() - 20 * 60;
    there.hub.edit(&id, |r| r.thread.stood = Some(old)).unwrap();
    assert_eq!(alerts(), 1);
    there.emit(
        &id,
        json!({"event":"approval_request","id":"7","tool":"ls","options":[]}),
    );
    let permission = until("the permission", || there.detail(&id).approval.filter(|a| a.id == "7"));
    assert!(permission.asking > first.asking);
    assert_eq!(alerts(), 2);
    here.hub.hand_there(&far, false).unwrap();
    assert_eq!(alerts(), 2);
    there.emit(&id, json!({"event":"approved","id":"7","option":"allow-once"}));
    until("the original question", || {
        there.detail(&id).approval.filter(|a| a == &first)
    });
    assert_eq!(alerts(), 2);
    for status in [Status::Working, Status::Approval] {
        there.hub.edit(&id, |r| r.thread.status = status).unwrap();
        assert_eq!(alerts(), 2);
    }
    there
        .hub
        .answer(&id, (&first.id, Some(first.asking)), "pick:0")
        .unwrap();
    there.emit(&id, colour("q2"));
    until("a new question", || {
        there.detail(&id).approval.filter(|a| a.asking > permission.asking)
    });
    assert_eq!(alerts(), 3);
}

#[test]
fn a_question_that_a_permission_hid_from_the_start_is_news_when_it_shows() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "read");
    let letters = listening(&here);
    looks(&here, &far);
    let (id, first) = asked(&there, colour("q1"));
    there.emit(
        &id,
        json!({"event":"approval_request","id":"7","tool":"ls","options":[]}),
    );
    until("the permission", || there.detail(&id).approval.filter(|a| a.id == "7"));
    looks(&here, &far);
    assert_eq!(sent(&letters).len(), 1);
    there.emit(&id, json!({"event":"approved","id":"7","option":"allow-once"}));
    until("the question behind it", || {
        there.detail(&id).approval.filter(|a| a == &first)
    });
    for _ in 0..2 {
        looks(&here, &far);
        assert_eq!(sent(&letters).len(), 2);
    }
}

#[test]
fn a_phone_hears_the_same_question_again_only_when_asked_anew() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "read");
    let (id, first) = asked(&there, colour("q1"));
    let letters = listening(&here);
    let look = || {
        let list = looks(&here, &far);
        assert_eq!(list.threads[0].status, Status::Approval);
        sent(&letters).len()
    };
    assert_eq!(look(), 0);
    there.hub.edit(&id, |r| r.thread.title = "Changed".into()).unwrap();
    assert_eq!(look(), 0);
    there
        .hub
        .answer(&id, (&first.id, Some(first.asking)), "pick:0")
        .unwrap();
    there.emit(&id, colour("q1"));
    until("the next asking", || {
        there.detail(&id).approval.filter(|a| a.asking > first.asking)
    });
    assert_eq!(look(), 1);
    assert_eq!(look(), 1);
    there
        .hub
        .edit(&id, |r| r.thread.title = "Changed again".into())
        .unwrap();
    assert_eq!(look(), 1);
    {
        let world = here.hub.world();
        world.db.set("there", &world.there).unwrap();
    }
    let (hub, _, _session, _runtime) = serve(&here.shed, &kept(&here));
    hub.look_at_list(&far, 0);
    let restored = hub.snapshot().there.remove(0);
    assert_eq!(restored.contact, shed_ui_core::Contact::Online);
    assert_eq!(restored.threads[0].status, Status::Approval);
    assert_eq!(sent(&letters).len(), 1);
}
