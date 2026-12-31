use serde_json::json;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::{Access, Change, Cloud, Stage, Status, ThreadCall};
use shed_ui_service::now;

use crate::answers::ends;
use crate::late::is;
use crate::laters::{ask, away, busy, change, effort, kinds, made, of, restarts, sets, with_full_access};
use crate::over::{begins, queued, says};
use crate::queue::send;
use crate::rig::{Rig, takes_all, until};

fn late(more: &[&str]) -> (Rig, String) {
    let (rig, id) = busy();
    for text in more {
        send(&rig, &id, text, false);
    }
    change(&rig, &id, effort("high"));
    away(&rig, Method::Set, ErrorCode::Internal);
    ends(&rig, &id);
    is(&rig, &id, Status::Idle);
    until("the first try", || rig.hub.world().live(&id).unwrap().tried);
    (rig, id)
}

fn goes_after_the_change(rig: &Rig, id: &str, text: &str) {
    assert_eq!((kinds(&of(rig, id)), rig.told(id).len()), (vec!["effort"], 1));
    restarts(rig);
    rig.hub.mind_kept();
    until("the prompt", || (rig.told(id).len() == 2).then_some(()));
    assert!(rig.told(id)[1].contains(text), "{:?}", rig.told(id));
    assert_eq!(made(rig, id).effort.as_deref(), Some("high"));
}

#[test]
fn send_now_while_a_change_is_late_makes_that_message_the_first_after_it() {
    let (rig, id) = late(&["And the footer?", "And the header?"]);
    let hurry = ThreadCall::Hurry {
        thread: id.clone(),
        index: 1,
        key: None,
    };
    rig.call(hurry);
    goes_after_the_change(&rig, &id, "header");
}

#[test]
fn resume_while_a_change_is_late_lets_the_messages_go_after_it() {
    let (rig, id) = late(&["And the footer?"]);
    rig.hub
        .edit(&id, |r| {
            r.rest();
        })
        .unwrap();
    rig.call(ThreadCall::Resume { thread: id.clone() });
    goes_after_the_change(&rig, &id, "footer");
}

#[test]
fn a_change_that_is_taken_back_while_it_is_late_lets_the_messages_go() {
    let (rig, id) = late(&["And the footer?"]);
    let call = ThreadCall::TakeBack {
        thread: id.clone(),
        kind: "effort".into(),
    };
    rig.call(call);
    until("the prompt", || (rig.told(&id).len() == 2).then_some(()));
}

#[test]
fn a_change_after_the_agent_got_its_prompt_is_tried_again_when_the_turn_begins() {
    let (rig, id) = busy();
    ends(&rig, &id);
    is(&rig, &id, Status::Idle);
    away(&rig, Method::Set, ErrorCode::Internal);
    send(&rig, &id, "And the footer?", false);
    until("the prompt", || (rig.told(&id).len() == 2).then_some(()));
    until("the handover", || {
        (!rig.hub.world().live(&id).unwrap().coming()).then_some(())
    });
    let before = sets(&rig, false);
    assert_eq!(kinds(&change(&rig, &id, effort("high"))), ["effort"]);
    assert!(sets(&rig, false) > before, "it was not tried at once");
    takes_all(&rig.shed);
    begins(&rig, &id, "And the footer?");
    assert_eq!(made(&rig, &id).effort.as_deref(), Some("high"));
    assert!(of(&rig, &id).status.busy());
}

#[test]
fn a_mode_that_is_picked_after_less_access_stays_and_so_does_the_access() {
    for full in [false, true] {
        let (rig, id) = busy();
        with_full_access(&rig, &id);
        if full {
            rig.hub.edit(&id, |r| r.thread.access = Access::Ask).unwrap();
        }
        let access = if full { Access::Full } else { Access::Ask };
        assert_eq!(kinds(&change(&rig, &id, Change::Access { access })), ["access"]);
        rig.call(ThreadCall::SetMode {
            thread: id.clone(),
            mode: "auto".into(),
        });
        assert_eq!(kinds(&of(&rig, &id)).len(), usize::from(!full));
        ends(&rig, &id);
        assert_eq!(made(&rig, &id).access, Access::Ask);
        let mode = rig.hub.world().live(&id).unwrap().record.mode.clone();
        assert_eq!(mode.as_deref(), Some("auto"));
    }
}

#[test]
fn less_access_at_rest_lets_go_of_the_full_access_that_was_kept_even_when_it_fails() {
    let (rig, id) = busy();
    change(&rig, &id, Change::Access { access: Access::Full });
    away(&rig, Method::Set, ErrorCode::Internal);
    ends(&rig, &id);
    is(&rig, &id, Status::Idle);
    until("the first try", || rig.hub.world().live(&id).unwrap().tried);
    let call = ThreadCall::Change {
        thread: id.clone(),
        change: ask(),
    };
    rig.session.call(call).ok();
    assert_eq!(kinds(&of(&rig, &id)), [""; 0]);
}

#[test]
fn a_limit_that_is_over_waits_for_a_late_change() {
    let (rig, id) = late(&[]);
    let limit = json!({"since": now() - 60, "resets": now() - 5, "resume": now() - 5});
    rig.hub
        .edit(&id, |r| r.thread.limit = Some(serde_json::from_value(limit).unwrap()))
        .unwrap();
    rig.hub.mind_limits(now());
    rig.hub.mind_limits(now() + 5);
    assert_eq!((rig.told(&id).len(), rig.detail(&id).queued.len()), (1, 0));
}

#[test]
fn an_agent_that_does_not_take_less_access_before_its_message_is_ended_and_the_message_stays() {
    for at_the_handover in [false, true] {
        let (rig, id) = busy();
        with_full_access(&rig, &id);
        ends(&rig, &id);
        is(&rig, &id, Status::Idle);
        rig.shed.handle(Method::Set, |_, p| {
            if p.to_string().contains("high") {
                Ok(json!("live"))
            } else {
                Err(RpcError::new(ErrorCode::InvalidParams, "not now"))
            }
        });
        let seen = |method| rig.shed.seen().iter().filter(|(m, _)| *m == method).count();
        let gets = seen(Method::Get);
        rig.shed.hold(Method::Get, None);
        send(&rig, &id, "And the footer?", false);
        until("the look", || (seen(Method::Get) > gets).then_some(()));
        if at_the_handover {
            assert_eq!(kinds(&change(&rig, &id, effort("high"))), ["effort"]);
            rig.shed.hold(Method::Set, None);
            rig.shed.release(Method::Get, None);
            until("the effort", || (seen(Method::Set) == 1).then_some(()));
        }
        assert!(kinds(&change(&rig, &id, ask())).contains(&"access"));
        let held = if at_the_handover { Method::Set } else { Method::Get };
        rig.shed.release(held, None);
        if at_the_handover {
            until("the message", || {
                (queued(&rig, &id) == ["And the footer?"]).then_some(())
            });
            assert_eq!(rig.told(&id).len(), 1);
            rig.call(ThreadCall::Resume { thread: id.clone() });
        }
        until("the prompt", || {
            let sent = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Send);
            (sent.filter(|(_, p)| p.to_string().contains("footer")).count() == 1).then_some(())
        });
        assert_eq!(made(&rig, &id).access, Access::Ask);
        let starts = rig.starts(&id);
        assert_eq!(starts.len(), 2);
        assert!(!starts[1].to_string().contains("full"), "{}", starts[1]);
    }
}

#[test]
fn nothing_that_is_kept_or_fails_ends_the_agent_of_a_cloud_machine() {
    let (rig, id) = busy();
    let up = Cloud {
        stage: Stage::Runs,
        ..Cloud::default()
    };
    rig.hub
        .edit(&id, |r| (r.thread.cloud, r.thread.access) = (Some(up), Access::Full))
        .unwrap();
    for change in [Change::Session, Change::Restart] {
        let thread = id.clone();
        assert!(rig.session.call(ThreadCall::Change { thread, change }).is_err());
    }
    ends(&rig, &id);
    is(&rig, &id, Status::Idle);
    away(&rig, Method::Set, ErrorCode::InvalidParams);
    let gets = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Get).count();
    let before = gets();
    rig.shed.hold(Method::Get, None);
    send(&rig, &id, "And the footer?", false);
    until("the look", || (gets() > before).then_some(()));
    assert_eq!(kinds(&change(&rig, &id, ask())), ["access"]);
    rig.shed.release(Method::Get, None);
    until("the message", || {
        (queued(&rig, &id) == ["And the footer?"]).then_some(())
    });
    let thread = of(&rig, &id);
    assert_eq!((thread.access, kinds(&thread)), (Access::Full, vec!["access"]));
    assert_eq!((thread.status, thread.error), (Status::Idle, None));
    until("the note", || {
        (says(&rig, &id, "So messages wait here") == 1).then_some(())
    });
    restarts(&rig);
    until("the prompt", || {
        rig.hub.mind_kept();
        (rig.told(&id).len() == 2).then_some(())
    });
    assert_eq!(
        (made(&rig, &id).access, says(&rig, &id, "was not done")),
        (Access::Ask, 0)
    );
    assert_eq!(rig.starts(&id).len(), 1);
}
