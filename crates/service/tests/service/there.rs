use serde_json::json;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::{Access, Stage, Stand, Status, ThreadCall};

use crate::commands::{QUIET, SOON, later, state, writes};
use crate::over::tell;
use crate::queue::send;
use crate::rig::{takes, takes_all, until};
use crate::vms::{FINE, Vms, notes, of, stage, vms};

fn goes_on(vms: &Vms) -> String {
    let id = vms.worked();
    state(&vms.rig, &id, &[]);
    vms.rig.hub.world().live(&id).unwrap().record.left.since -= SOON;
    writes(&vms.rig, &id);
    assert!(of(&vms.rig.hub, &id).awaits().is_some());
    id
}

#[test]
fn a_machine_stays_while_its_agent_goes_on_by_itself() {
    let vms = vms(FINE, None);
    let id = goes_on(&vms);
    let end = vms.rig.session.call(ThreadCall::Delete {
        thread: id.clone(),
        remove_worktree: false,
    });
    assert!(end.is_err());
    vms.settles(&id);
    for _ in 0..3 {
        vms.rig.hub.mind_clouds();
    }
    vms.rig.hub.follow_cloud(&id, false).unwrap();
    assert_eq!(
        (vms.live(), of(&vms.rig.hub, &id).cloud.unwrap().stage),
        (1, Stage::Runs)
    );
    assert!(!later(&vms.rig, &id, QUIET).active());
    stage(&vms.rig.hub, &id, Stage::Ended);
    assert_eq!(vms.live(), 0);
}

#[test]
fn a_thread_says_why_a_message_waits_while_its_agent_goes_on_by_itself() {
    let vms = vms(FINE, None);
    let id = goes_on(&vms);
    let hub = &vms.rig.hub;
    hub.edit(&id, |r| r.thread.access = Access::Full).unwrap();
    crate::laters::restarts(&vms.rig);
    crate::laters::change(&vms.rig, &id, crate::laters::ask());
    send(&vms.rig, &id, "And the footer?", false);
    let thread = of(hub, &id);
    assert_eq!((thread.status, vms.rig.told(&id).len()), (Status::Idle, 1));
    assert!(thread.kept[0].refused && thread.unsent.is_some(), "{thread:?}");
    assert_eq!(notes(&vms, &id, "So messages wait here"), 1);
    later(&vms.rig, &id, QUIET);
    until("the prompt", || {
        hub.mind_kept();
        (vms.rig.told(&id).len() == 2).then_some(())
    });
    assert_eq!((of(hub, &id).access, vms.live()), (Access::Ask, 1));
}

#[test]
fn an_agent_that_breaks_while_it_goes_on_by_itself_there_has_failed() {
    let vms = vms(FINE, None);
    let id = goes_on(&vms);
    tell(&vms.rig, &id, json!({"event": "exited", "code": 1}));
    until("the failure", || {
        (of(&vms.rig.hub, &id).status == Status::Failed).then_some(())
    });
}

#[test]
fn a_stop_without_an_answer_is_never_told_as_done() {
    let vms = vms(FINE, None);
    let id = goes_on(&vms);
    vms.rig.shed.hang_up(Method::Kill);
    assert!(vms.rig.session.call(ThreadCall::Stop { thread: id.clone() }).is_err());
    let stopped = || {
        let thread = of(&vms.rig.hub, &id);
        (thread.active(), thread.outcome().0, thread.finished.is_some())
    };
    assert_eq!(stopped(), (false, Stand::Stopped, false));
    tell(&vms.rig, &id, json!({"event": "killed"}));
    later(&vms.rig, &id, QUIET);
    assert_eq!(stopped(), (false, Stand::Stopped, false));
}

#[test]
fn an_agent_that_is_found_again_with_more_access_than_the_thread_says_is_asked_first() {
    for refused in [false, true] {
        let vms = vms(FINE, None);
        let id = vms.worked();
        let name = format!("ui-{id}");
        let allows = serde_json::from_value(json!("allow")).unwrap();
        vms.rig
            .shed
            .with(|w| w.terminal(&name).unwrap().session.as_mut().unwrap().policy = Some(allows));
        assert_eq!(of(&vms.rig.hub, &id).access, Access::Ask);
        vms.rig.shed.handle(Method::Set, move |w, p| {
            if refused {
                Err(RpcError::new(ErrorCode::InvalidParams, "not now"))
            } else {
                takes(w, &p, "live")
            }
        });
        send(&vms.rig, &id, "And the footer?", false);
        if refused {
            until("the note", || {
                (notes(&vms, &id, "So messages wait here") == 1).then_some(())
            });
            let thread = of(&vms.rig.hub, &id);
            assert_eq!((thread.access, thread.kept.len()), (Access::Full, 1));
            assert_eq!((thread.status, vms.rig.told(&id).len()), (Status::Idle, 1));
            takes_all(&vms.rig.shed);
            vms.rig.hub.mind_kept();
        }
        until("the prompt", || (vms.rig.told(&id).len() == 2).then_some(()));
        let thread = of(&vms.rig.hub, &id);
        assert_eq!((thread.access, thread.kept.len()), (Access::Ask, 0));
        assert_eq!(notes(&vms, &id, "leaves running"), 1, "said once for each machine");
        let seen = vms.rig.shed.seen();
        let first = seen.iter().position(|(m, _)| *m == Method::Set).unwrap();
        let handed = seen.iter().rposition(|(m, _)| *m == Method::Send).unwrap();
        assert!(first < handed, "{first} {handed}");
        assert_eq!(vms.live(), 1);
    }
}
