use std::sync::Arc;

use serde_json::{Value, json};
use shed_client::fake::Server;
use shed_client::proto::{CloudEnded, CloudInfo, ErrorCode, Method, RpcError};
use shed_ui_core::call::StartThread;
use shed_ui_core::cloud::CLOUD;
use shed_ui_core::{Body, Item, Project, Reply, Stage, Status, Thread, ThreadCall};
use shed_ui_service::Hub;

use crate::queue::send;
use crate::rig::{Rig, fake, kept, plain, rig_with, run, serve, texts, until};

const PROMPT: &str = "Fix the login page";
pub const FINE: &str =
    r#"{"machine": "vm-1", "deleted": true, "commit": "0123456789", "branch": "at", "unsaved_lost": false}"#;

fn on_vm(p: &Value) -> bool {
    p["cloud"].is_object()
}

fn clouds(shed: &Server, ended: &str, note: Option<&str>) {
    let ended: CloudEnded = serde_json::from_str(ended).unwrap();
    let note = note.map(str::to_owned);
    shed.handle(Method::Run, |w, p| {
        let there = on_vm(&p);
        let info = run(w, p)?;
        let name = info["name"].as_str().unwrap();
        let cloud: CloudInfo = serde_json::from_value(json!({"place": "cloud", "name": "vm-1"})).unwrap();
        w.terminal(name)?.cloud = there.then_some(cloud);
        Ok(json!(w.terminal(name)?.clone()))
    });
    shed.handle(Method::Kill, move |w, p| {
        let info = w.terminal(p["name"].as_str().unwrap())?;
        if let Some(cloud) = &mut info.cloud {
            cloud.ended = Some(ended.clone());
            let said = note.as_ref().map(|note| json!({"state": "done", "note": note}));
            info.reported = said.map(|said| serde_json::from_value(said).unwrap());
        }
        let name = info.name.clone();
        w.exit(&name, 143).map(|t| json!(t))
    });
}

pub struct Vms {
    pub rig: Rig,
    project: Project,
}

pub fn vms(ended: &str, note: Option<&str>) -> Vms {
    let shed = fake();
    clouds(&shed, ended, note);
    let rig = rig_with(shed);
    let project = rig.project(true);
    rig.act("cloud.allow", &[("project", &project.id)]).unwrap();
    Vms { rig, project }
}

fn asks(project: &Project) -> StartThread {
    StartThread {
        project: Some(project.id.clone()),
        text: PROMPT.into(),
        agent: "claude-acp".into(),
        on: Some(CLOUD.into()),
        ..StartThread::default()
    }
}

pub fn of(hub: &Hub, id: &str) -> Thread {
    hub.world().thread(id).unwrap().clone()
}

pub fn stage(hub: &Arc<Hub>, id: &str, wanted: Stage) -> Thread {
    until("the stage", || {
        hub.mind_clouds();
        Some(of(hub, id)).filter(|t| t.cloud.as_ref().is_some_and(|c| c.stage == wanted))
    })
}

impl Vms {
    fn asked(&self) -> String {
        let Reply::Thread { thread } = self.rig.call(ThreadCall::Start(asks(&self.project))) else {
            panic!()
        };
        self.rig.call(ThreadCall::Open {
            thread: thread.id.clone(),
        });
        thread.id
    }

    fn started(&self) -> String {
        let id = self.asked();
        until("the prompt", || (!self.rig.told(&id).is_empty()).then_some(()));
        id
    }

    pub fn worked(&self) -> String {
        let id = self.started();
        self.rig.finish(&id, &plain(&self.rig.told(&id)[0]), "Done");
        id
    }

    pub fn act(&self, verb: &str, id: &str) {
        self.rig.act(&format!("cloud.{verb}"), &[("thread", id)]).unwrap();
    }

    pub fn settles(&self, id: &str) {
        let thread = id.to_owned();
        self.rig.call(ThreadCall::Settle { thread, settled: true });
    }

    fn comes_late(&self, hub: &Arc<Hub>, id: &str, run: Value) {
        self.rig.shed.with(|w| {
            let name = crate::rig::run(w, run).unwrap()["name"].as_str().unwrap().to_owned();
            let cloud = json!({"place": "cloud", "name": "vm-1"});
            w.terminal(&name).unwrap().cloud = Some(serde_json::from_value(cloud).unwrap());
        });
        stage(hub, id, Stage::Planned);
        assert_eq!(self.live(), 0);
    }

    pub fn live(&self) -> usize {
        self.rig
            .shed
            .with(|w| w.terminals.values().filter(|t| t.live()).count())
    }
}

#[test]
fn a_thread_starts_on_a_machine_of_its_own_and_nothing_of_this_computer_goes_along() {
    let vms = vms(FINE, None);
    let id = vms.started();
    let run = &vms.rig.starts(&id)[0];
    assert_eq!(run["cloud"], json!({"workspace": "git", "fallback_local": false}));
    assert!(run["id"].as_str().unwrap().starts_with(&id));
    assert!(run["tools"].is_null() && run["env"].as_object().is_none_or(serde_json::Map::is_empty));
    let first = plain(&vms.rig.told(&id)[0]);
    assert!(first.contains("commit your work") && first.ends_with(PROMPT), "{first}");
    let thread = of(&vms.rig.hub, &id);
    let cloud = thread.cloud.unwrap();
    assert_eq!((cloud.stage, cloud.name.as_str()), (Stage::Runs, "vm-1"));
    assert!(thread.worktree);
}

#[test]
fn a_second_message_goes_to_the_same_machine_without_the_brief() {
    let vms = vms(FINE, None);
    let id = vms.worked();
    let (thread, text) = (id.clone(), "And the footer".to_owned());
    vms.rig.call(ThreadCall::Send {
        thread,
        text,
        files: Vec::new(),
        now: false,
    });
    let told = until("the second", || vms.rig.told(&id).get(1).cloned());
    assert_eq!(plain(&told), "And the footer");
    assert_eq!(vms.rig.starts(&id).len(), 1);
}

#[test]
fn settling_brings_the_commits_back_and_ends_the_machine() {
    let vms = vms(FINE, None);
    let id = vms.worked();
    vms.settles(&id);
    let thread = stage(&vms.rig.hub, &id, Stage::Ended);
    assert_eq!((thread.settled, thread.status), (true, Status::Idle), "{thread:?}");
    let left = thread.cloud.unwrap().left.unwrap();
    assert!(left.contains("Its commits are on "), "{left}");
    assert_eq!(vms.live(), 0);
    until("the note", || texts(&vms.rig.detail(&id)).contains(&left).then_some(()));
}

#[test]
fn the_end_of_an_agent_that_rests_is_no_failure() {
    let vms = vms(FINE, None);
    let id = vms.worked();
    vms.rig.emit(&id, json!({"event": "exited", "code": 143}));
    vms.settles(&id);
    let thread = stage(&vms.rig.hub, &id, Stage::Ended);
    assert_eq!((thread.status, thread.error), (Status::Idle, None));
}

#[test]
fn a_working_machine_stays_until_the_person_ends_it() {
    let vms = vms(FINE, None);
    let id = vms.started();
    vms.rig.emit(
        &id,
        json!({"event": "turn", "prompt": plain(&vms.rig.told(&id)[0]), "agent": []}),
    );
    assert!(vms.rig.act("cloud.end", &[("thread", &id)]).is_err());
    let reply = json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"});
    vms.rig.emit(&id, reply);
    until("the end", || {
        (of(&vms.rig.hub, &id).status == Status::Idle).then_some(())
    });
    vms.rig.hub.follow_cloud(&id, false).unwrap();
    assert_eq!(vms.live(), 1);
    vms.act("end", &id);
    stage(&vms.rig.hub, &id, Stage::Ended);
    assert_eq!(vms.live(), 0);
}

#[test]
fn commits_beside_the_branch_and_lost_ones_need_the_person() {
    let kept = r#"{"machine": "vm-1", "deleted": true, "commit": "0123456789", "branch": "lacks",
        "kept": "refs/shed-cloud/0123456789", "unsaved_lost": false}"#;
    let lost = r#"{"machine": "vm-1", "deleted": true, "branch": null, "unsaved_lost": null}"#;
    for (ended, word) in [(kept, "refs/shed-cloud/0123456789"), (lost, "shed says: no copy")] {
        let vms = vms(ended, Some("no copy"));
        let id = vms.worked();
        vms.settles(&id);
        let thread = stage(&vms.rig.hub, &id, Stage::Ended);
        assert_eq!((thread.status, thread.settled), (Status::Failed, false));
        assert!(thread.error.as_ref().unwrap().contains(word), "{:?}", thread.error);
        assert_eq!(thread.error, thread.cloud.unwrap().left);
    }
}

pub fn times_out(vms: &Vms, id: &str) {
    let end: CloudEnded = serde_json::from_str(FINE).unwrap();
    vms.rig.shed.with(|w| {
        let name = format!("ui-{id}");
        w.terminal(&name).unwrap().cloud.as_mut().unwrap().ended = Some(end);
        w.exit(&name, 1).unwrap();
    });
    stage(&vms.rig.hub, id, Stage::Ended);
}

#[test]
fn a_machine_whose_time_is_up_says_where_the_work_is_and_a_message_asks_where_to_go_on() {
    for again in [false, true] {
        let vms = vms(FINE, None);
        let id = vms.worked();
        times_out(&vms, &id);
        send(&vms.rig, &id, "Go on", false);
        let asks = until("the question", || {
            Some(of(&vms.rig.hub, &id)).filter(|t| t.status == Status::Failed)
        });
        assert!(asks.error.unwrap().contains("Choose where it goes on"));
        assert_eq!(vms.rig.starts(&id).len(), 1);
        vms.act(if again { "again" } else { "here" }, &id);
        let told = until("the message", || vms.rig.told(&id).get(1).cloned());
        let (starts, told) = (vms.rig.starts(&id), plain(&told));
        assert_eq!(on_vm(&starts[1]), again);
        assert!(told.contains(PROMPT) && told.ends_with("Go on"), "{told}");
        assert_eq!(told.contains("commit your work"), again);
        assert_ne!(starts[0]["id"], starts[1]["id"]);
    }
}

#[test]
fn a_message_that_the_agent_may_have_got_does_not_go_again_by_itself() {
    for by_hand in [true, false] {
        let vms = vms(FINE, None);
        let id = vms.worked();
        times_out(&vms, &id);
        send(&vms.rig, &id, "Go on", false);
        until("the question", || {
            (of(&vms.rig.hub, &id).status == Status::Failed).then_some(())
        });
        vms.rig
            .hub
            .edit(&id, |r| {
                r.held[0].by_hand = by_hand;
                let out = json!({"prompt": r.held[0], "item": 1, "text": "Go on", "unsure": true});
                r.doubt = (!by_hand).then(|| serde_json::from_value(out).unwrap());
            })
            .unwrap();
        vms.act("here", &id);
        assert_eq!(of(&vms.rig.hub, &id).status, Status::Idle);
        assert_eq!(crate::over::queued(&vms.rig, &id), ["Go on"]);
        assert_eq!(vms.rig.starts(&id).len(), 1);
        vms.rig.call(ThreadCall::Hurry {
            thread: id.clone(),
            index: 0,
            key: None,
        });
        until("the message", || vms.rig.told(&id).get(1).cloned());
    }
}

#[test]
fn a_machine_whose_first_message_never_went_is_ended() {
    for refused in [Method::Upload, Method::Send] {
        let vms = vms(FINE, None);
        vms.rig.shed.answer(Method::Upload, json!({"handle": "h", "size": 1}));
        let no = |_: &mut _, _| Err(RpcError::new(ErrorCode::InvalidParams, "no room"));
        vms.rig.shed.handle(refused, no);
        let file = vms.rig.hub.keep_upload("notes.txt", b"x").unwrap();
        let ask = StartThread {
            files: vec![file],
            ..asks(&vms.project)
        };
        let Reply::Thread { thread } = vms.rig.call(ThreadCall::Start(ask)) else {
            panic!()
        };
        until("the end of the machine", || {
            vms.rig.hub.mind_clouds();
            (vms.rig.starts(&thread.id).len() == 1 && vms.live() == 0).then_some(())
        });
    }
}

#[test]
fn a_refused_start_says_why_and_never_runs_on_this_computer() {
    let vms = vms(FINE, None);
    let why = "cloud lanes are disabled";
    vms.rig
        .shed
        .fail(Method::Run, RpcError::new(ErrorCode::InvalidParams, why));
    let id = vms.asked();
    let thread = until("the failure", || {
        Some(of(&vms.rig.hub, &id)).filter(|t| t.status == Status::Failed)
    });
    assert!(thread.error.unwrap().contains(why));
    assert_eq!(thread.cloud.unwrap().stage, Stage::Planned);
    clouds(&vms.rig.shed, FINE, None);
    vms.rig.call(ThreadCall::Resume { thread: id.clone() });
    until("the prompt", || (!vms.rig.told(&id).is_empty()).then_some(()));
    let starts = vms.rig.starts(&id);
    assert!(starts.iter().all(on_vm) && starts[0]["id"] != starts[1]["id"]);
}

#[test]
fn a_service_that_stops_while_the_machine_starts_finds_the_same_one_and_ends_it() {
    let vms = vms(FINE, None);
    vms.rig.shed.hold(Method::Run, None);
    let id = vms.asked();
    until("the start", || (vms.rig.starts(&id).len() == 1).then_some(()));
    let (hub, ..) = serve(&vms.rig.shed, &kept(&vms.rig));
    assert_eq!(of(&hub, &id).status, Status::Failed);
    let run = vms.rig.starts(&id)[0].clone();
    hub.follow_cloud(&id, false).unwrap();
    assert_eq!(of(&hub, &id).cloud.unwrap().stage, Stage::Starting);
    vms.comes_late(&hub, &id, run);
}

#[test]
fn a_thread_is_deleted_only_after_its_machine_and_the_person_hears_first_what_is_missing() {
    let vms = vms(r#"{"machine": "vm-1", "deleted": true, "unsaved_lost": true}"#, None);
    let id = vms.worked();
    let delete = || {
        vms.rig.session.call(ThreadCall::Delete {
            thread: id.clone(),
            remove_worktree: false,
        })
    };
    let why = delete().unwrap_err().to_string();
    assert!(why.contains("are lost") && why.contains("Nothing was deleted"), "{why}");
    assert_eq!(vms.live(), 0);
    delete().unwrap();
    assert!(vms.rig.hub.world().thread(&id).is_err());
}

#[test]
fn only_an_allowed_project_and_an_agent_that_can_work_there_start() {
    let vms = vms(FINE, None);
    let no = |start: StartThread| vms.rig.session.call(ThreadCall::Start(start)).unwrap_err().to_string();
    let other = StartThread {
        agent: "gemini".into(),
        ..asks(&vms.project)
    };
    assert!(no(other).contains("Only Claude and Codex"));
    let bare = StartThread {
        project: None,
        ..asks(&vms.project)
    };
    assert!(no(bare).contains("needs a project"));
    vms.rig.act("cloud.forbid", &[("project", &vms.project.id)]).unwrap();
    assert!(no(asks(&vms.project)).contains("Allow first"));
    assert_eq!(vms.rig.hub.snapshot().threads.len(), 0);
}

#[test]
fn what_would_end_the_machine_by_the_way_is_refused() {
    let vms = vms(FINE, None);
    let id = vms.worked();
    for call in [
        ThreadCall::Clear { thread: id.clone() },
        ThreadCall::Restart { thread: id.clone() },
        ThreadCall::Relocate {
            thread: id.clone(),
            project: None,
        },
    ] {
        let why = vms.rig.session.call(call).unwrap_err().to_string();
        assert!(why.contains("End the machine first"), "{why}");
    }
    assert_eq!(vms.live(), 1);
}

pub fn notes(vms: &Vms, id: &str, says: &str) -> usize {
    let mut world = vms.rig.hub.world();
    let items = &world.fold(id).unwrap().items;
    let said = |i: &&Item| matches!(&i.body, Body::Note { text } if text.contains(says));
    items.iter().filter(said).count()
}

fn note(vms: &Vms, id: &str, says: &str) {
    until(says, || (notes(vms, id, says) > 0).then_some(()));
}

fn fails(vms: &Vms, id: &str) -> String {
    let failed = until("the failure", || {
        Some(of(&vms.rig.hub, id)).filter(|t| t.status == Status::Failed)
    });
    failed.error.unwrap()
}

#[test]
fn a_written_title_leaves_the_branch_of_a_machine_alone() {
    let vms = vms(FINE, None);
    vms.rig.act("writer.set", &[("titles", "true")]).unwrap();
    let text = "The lamp in the hall blinks when somebody opens the door, and it did not do that last week. Find out why \
                and repair it";
    let start = StartThread {
        text: text.into(),
        ..asks(&vms.project)
    };
    let Reply::Thread { thread } = vms.rig.call(ThreadCall::Start(start)) else {
        panic!()
    };
    let own = json!(format!("ui-{}", thread.id));
    let writer = until("the writer", || {
        let seen = vms.rig.shed.seen().into_iter();
        let mut asked = seen.filter(|(m, p)| *m == Method::Send && p["name"] != own);
        asked.find_map(|(_, p)| p["name"].as_str().map(str::to_owned))
    });
    let said = json!({"event": "reply", "text": "{\"title\": \"Blinking hall lamp\"}", "stop_reason": "end_turn"});
    vms.rig
        .shed
        .with(|w| w.emit(&writer, serde_json::from_value(said).unwrap()));
    let after = until("the title", || {
        Some(of(&vms.rig.hub, &thread.id)).filter(|t| t.title == "Blinking hall lamp")
    });
    until("the prompt", || (!vms.rig.told(&thread.id).is_empty()).then_some(()));
    assert_eq!(after.branch, thread.branch);
    assert_eq!(of(&vms.rig.hub, &thread.id).branch, thread.branch);
}

#[test]
fn a_machine_that_still_starts_is_ended_when_it_is_there_and_its_thread_stays_until_then() {
    let vms = vms(FINE, None);
    vms.rig.shed.hold(Method::Run, None);
    let id = vms.asked();
    until("the start", || (vms.rig.starts(&id).len() == 1).then_some(()));
    let run = vms.rig.starts(&id)[0].clone();
    let (hub, ..) = serve(&vms.rig.shed, &kept(&vms.rig));
    hub.end_cloud(&id).unwrap();
    hub.follow_cloud(&id, false).unwrap();
    assert_eq!(of(&hub, &id).cloud.unwrap().stage, Stage::Ending);
    assert!(hub.delete_thread(&id, false).is_err());
    vms.comes_late(&hub, &id, run);
}

#[test]
fn a_project_that_is_not_allowed_any_more_gets_no_new_machine() {
    let vms = vms(FINE, None);
    let forbid = || vms.rig.act("cloud.forbid", &[("project", &vms.project.id)]).unwrap();
    let id = vms.worked();
    vms.settles(&id);
    stage(&vms.rig.hub, &id, Stage::Ended);
    forbid();
    let why = vms.rig.act("cloud.again", &[("thread", &id)]).unwrap_err().to_string();
    assert!(why.contains("Allow first"), "{why}");
    vms.rig.act("cloud.allow", &[("project", &vms.project.id)]).unwrap();
    vms.act("again", &id);
    forbid();
    let (thread, text) = (id.clone(), "Go on".to_owned());
    vms.rig.call(ThreadCall::Send {
        thread,
        text,
        files: Vec::new(),
        now: false,
    });
    assert!(fails(&vms, &id).contains("Allow first"));
    assert_eq!(vms.rig.starts(&id).len(), 1);
}

#[test]
fn a_machine_that_is_not_deleted_needs_the_person_and_is_followed_on() {
    let stays = r#"{"machine": "vm-1", "deleted": false}"#;
    let vms = vms(stays, Some("vm-1 stays up until its TTL"));
    let id = vms.worked();
    vms.settles(&id);
    let thread = until("the word", || {
        vms.rig.hub.mind_clouds();
        Some(of(&vms.rig.hub, &id)).filter(|t| t.status == Status::Failed)
    });
    assert!(thread.error.unwrap().contains("vm-1 stays up until its TTL"));
    assert_eq!((thread.settled, thread.cloud.unwrap().stage), (false, Stage::Ending));
    vms.settles(&id);
    vms.rig.hub.follow_cloud(&id, false).unwrap();
    assert!(of(&vms.rig.hub, &id).settled, "it was told once");
    vms.rig.shed.with(|w| {
        let info = w.terminal(&format!("ui-{id}")).unwrap();
        info.cloud.as_mut().unwrap().ended = Some(serde_json::from_str(FINE).unwrap());
        info.reported = None;
    });
    let thread = stage(&vms.rig.hub, &id, Stage::Ended);
    assert_eq!((thread.status, thread.error), (Status::Idle, None));
}

#[test]
fn the_branch_of_the_start_is_named_also_when_another_one_is_checked_out() {
    let vms = vms(FINE, None);
    let id = vms.worked();
    let own = of(&vms.rig.hub, &id).branch.unwrap();
    vms.rig
        .hub
        .edit(&id, |r| r.thread.branch = Some("another".into()))
        .unwrap();
    vms.settles(&id);
    let left = stage(&vms.rig.hub, &id, Stage::Ended).cloud.unwrap().left.unwrap();
    assert!(left.contains(&own) && !left.contains("another"), "{left}");
}

#[test]
fn a_message_to_a_machine_that_was_to_end_keeps_it() {
    let vms = vms(FINE, None);
    let id = vms.worked();
    vms.rig.hub.let_go(&format!("ui-{id}"));
    let (thread, text) = (id.clone(), "And the footer".to_owned());
    vms.rig.call(ThreadCall::Send {
        thread,
        text,
        files: Vec::new(),
        now: false,
    });
    until("the second", || vms.rig.told(&id).get(1).cloned());
    vms.rig.finish(&id, "And the footer", "Done");
    vms.rig.hub.follow_cloud(&id, false).unwrap();
    assert_eq!(vms.live(), 1);
}

#[test]
fn changes_that_shed_put_aside_are_named_before_a_thread_is_deleted() {
    let vms = vms(FINE, Some("uncommitted changes are kept at refs/shed-cloud/4567"));
    let id = vms.worked();
    let why = vms.rig.hub.delete_thread(&id, false).unwrap_err().to_string();
    assert!(why.contains("refs/shed-cloud/4567"), "{why}");
    vms.rig.hub.delete_thread(&id, false).unwrap();
}

#[test]
fn a_copy_works_on_this_computer_and_says_so() {
    let vms = vms(FINE, None);
    let id = vms.worked();
    let Reply::Thread { thread } = vms.rig.call(ThreadCall::Fork {
        thread: id.clone(),
        item: None,
    }) else {
        panic!()
    };
    assert_eq!(thread.cloud, None);
    note(&vms, &thread.id, "not on the cloud machine");
    vms.rig.call(ThreadCall::Send {
        thread: thread.id.clone(),
        text: "Another way".into(),
        files: Vec::new(),
        now: false,
    });
    until("the prompt", || (!vms.rig.told(&thread.id).is_empty()).then_some(()));
    let starts = vms.rig.starts(&thread.id);
    assert_eq!(starts.len(), 1);
    assert!(starts[0]["fork"].is_null() && !on_vm(&starts[0]));
}

#[test]
fn a_planned_thread_that_moves_says_that_it_works_here() {
    let vms = vms(FINE, None);
    let id = vms.worked();
    vms.settles(&id);
    stage(&vms.rig.hub, &id, Stage::Ended);
    vms.act("again", &id);
    vms.rig.call(ThreadCall::Relocate {
        thread: id.clone(),
        project: None,
    });
    note(&vms, &id, "It works on this computer now");
}

#[test]
fn an_agent_that_shed_starts_on_this_computer_instead_is_ended() {
    let vms = vms(FINE, None);
    vms.rig.shed.handle(Method::Run, |w, p| {
        let info = run(w, p)?;
        let name = info["name"].as_str().unwrap();
        w.terminal(name)?.cloud = serde_json::from_value(json!({"place": "host", "name": "here"})).unwrap();
        Ok(json!(w.terminal(name)?.clone()))
    });
    let id = vms.asked();
    assert!(fails(&vms, &id).contains("did not start the agent on a cloud machine"));
    assert_eq!((vms.live(), vms.rig.told(&id).len()), (0, 0));
}
