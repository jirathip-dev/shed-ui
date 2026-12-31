use crate::computers::link;
use crate::own::Agent;
use crate::rig::{Rig, rig, rows, texts, until};
use serde_json::json;
use shed_ui_core::call::StartThread;
use shed_ui_core::{Access, Project, ProjectCall, Reply, Runs, Status, Thread, ThreadCall};
use std::path::Path;
use std::process::Command as Shell;

pub fn sh(at: &Path, script: &str) -> String {
    let out = Shell::new("sh").args(["-c", script]).current_dir(at).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

fn add(rig: &Rig, path: &Path) -> Project {
    let path = path.display().to_string();
    let Reply::Project { project } = rig.call(ProjectCall::Add { path }) else {
        panic!()
    };
    *project
}

pub fn both(here: &Rig, there: &Rig) -> (Project, Project) {
    let project = here.project(true);
    let bare = here.dir.path().join("team/app.git").display().to_string();
    let share = format!("git clone -q --bare . '{bare}' && git remote add origin '{bare}' && git fetch -q origin");
    sh(Path::new(&project.path), &share);
    sh(
        there.dir.path(),
        &format!(
            "git clone -q '{bare}' app && git -C app config user.name t && git -C app config user.email t@example.com"
        ),
    );
    let copy = add(there, &there.dir.path().join("app"));
    (project, copy)
}

fn say(thread: &str, text: &str) -> ThreadCall {
    ThreadCall::Send {
        thread: thread.to_owned(),
        text: text.into(),
        files: Vec::new(),
        now: false,
    }
}

pub fn done(rig: &Rig, id: &str) -> Thread {
    let thread = until("the thread", || {
        let store = rig.session.store();
        let there = store.thread(id).filter(|t| !t.status.busy());
        there.cloned()
    });
    rig.call(ThreadCall::Open { thread: id.to_owned() });
    thread
}

fn go(here: &Rig, computer: &str, thread: &str) -> Result<String, String> {
    let done = here.act("move.to", &[("thread", thread), ("computer", computer)]);
    let place = done.map_err(|e| e.to_string())?.place.unwrap_or_default();
    Ok(place.rsplit('/').next().unwrap().to_owned())
}

#[test]
fn a_thread_goes_on_elsewhere_with_its_work_and_can_come_back() {
    let (here, there) = (rig(), rig());
    let (project, copy) = both(&here, &there);
    let far = link(&here, &there, "full");
    let thread = here.start(&project, true);
    until("the start", || here.prompts().first().map(|_| ()));
    let busy = go(&here, &far, &thread.id).unwrap_err();
    assert!(busy.contains("Stop the agent first"), "{busy}");
    here.finish(&thread.id, "Fix the login page", "I changed the form");
    let waits = |runs| here.hub.edit(&thread.id, |r| r.thread.runs = runs).unwrap();
    waits(Some(Runs {
        awaited: true,
        ..Runs::default()
    }));
    let busy = go(&here, &far, &thread.id).unwrap_err();
    assert!(busy.contains("Stop the agent first"), "a command still runs: {busy}");
    waits(None);
    let at = Path::new(&thread.cwd);
    sh(
        at,
        "echo two > b.txt && git add . && git commit -qm two && echo half > a.txt && echo new > c.txt",
    );
    let new = go(&here, &far, &thread.id).unwrap();

    let arrived = done(&there, &new);
    assert_eq!(
        (arrived.project.as_deref(), &arrived.branch),
        (Some(copy.id.as_str()), &thread.branch)
    );
    assert_eq!(
        (arrived.title.as_str(), arrived.access),
        (thread.title.as_str(), thread.access)
    );
    let tree = Path::new(&arrived.cwd);
    assert_eq!(
        sh(tree, "cat a.txt b.txt c.txt && git status --short"),
        "half\ntwo\nnew\n M a.txt\n?? c.txt\n"
    );
    let said = texts(&there.detail(&new));
    assert_eq!(said[..2], ["Fix the login page", "I changed the form"]);
    assert!(said[2].starts_with("Continued here from "), "{said:?}");

    let left = here.session.store().thread(&thread.id).unwrap().clone();
    assert_eq!(left.moved.unwrap().place, format!("far/{far}/{new}"));
    assert!(left.settled && at.is_dir());
    let send = |text: &str| say(&thread.id.clone(), text);
    let no = here.session.call(send("More")).unwrap_err().to_string();
    assert!(no.contains("This thread goes on on "), "{no}");
    there.call(say(&new, "Go on"));
    let prompt = until("the prompt", || {
        there.prompts().into_iter().find(|p| p.contains("Go on"))
    });
    assert!(prompt.contains("You: I changed the form"), "{prompt}");
    assert_eq!(rows(&here.page(&format!("move/{}", thread.id))).len(), 1);
    here.act("move.back", &[("thread", &thread.id)]).unwrap();
    here.call(send("More"));
}

#[test]
fn an_agent_asks_to_move_and_a_message_keeps_it_here() {
    let (here, there) = (rig(), rig());
    let (project, _) = both(&here, &there);
    let far = link(&here, &there, "full");
    let id = here.start(&project, false).id;
    until("the start", || here.prompts().first().map(|_| ()));
    here.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    let agent = Agent::of(&here, &id);
    let ask = || {
        let (fine, said) = agent.call("thread_move", &json!({"next": "Run the slow tests"}));
        assert!(fine, "{said}");
        let card = until("the card", || here.detail(&id).approval);
        let answer = ThreadCall::Answer {
            thread: id.clone(),
            approval: card.id,
            asking: None,
            choice: "fill".into(),
        };
        let Reply::Outcome { outcome } = here.call(answer) else {
            panic!()
        };
        let form = outcome.ask.unwrap();
        let mut args: Vec<(&str, &str)> = form.args.iter().map(|a| (a.key.as_str(), a.value.as_str())).collect();
        args.push(("computer", &far));
        here.act(&form.act, &args).unwrap();
        until("no card", || here.detail(&id).approval.is_none().then_some(()));
    };
    ask();
    here.hub.mind_moves();
    assert_eq!(there.hub.snapshot().threads, []);
    here.call(say(&id, "Wait"));
    here.call(ThreadCall::Unqueue {
        thread: id.clone(),
        index: 0,
        key: None,
    });
    ask();
    here.emit(
        &id,
        json!({"event": "reply", "text": "I pack up", "stop_reason": "end_turn"}),
    );
    done(&here, &id);
    here.hub.mind_moves();
    let prompt = until("the prompt", || there.prompts().first().cloned());
    assert!(
        prompt.contains("Run the slow tests") && prompt.contains("You: I pack up"),
        "{prompt}"
    );
    let new = there.hub.snapshot().threads[0].clone();
    assert_ne!(new.branch.as_deref(), Some("main"));
    there.call(ThreadCall::Open { thread: new.id.clone() });
    let said = texts(&there.detail(&new.id));
    assert!(
        said.iter().any(|t| t.starts_with("The branch main is in use here")),
        "{said:?}"
    );
}

#[test]
fn a_missing_project_is_cloned_when_the_person_agrees() {
    let (here, there) = (rig(), rig());
    let (project, copy) = both(&here, &there);
    there.project(true);
    there.call(ProjectCall::Remove { project: copy.id });
    std::fs::remove_dir_all(there.dir.path().join("app")).unwrap();
    let far = link(&here, &there, "full");
    let id = here.start(&project, false).id;
    here.finish(&id, "Fix the login page", "Done");
    let asked = here.act("move.to", &[("thread", &id), ("computer", &far)]).unwrap();
    let form = asked.ask.unwrap();
    assert!(form.confirm.unwrap().contains("team/app.git there?"));
    let args: Vec<(&str, &str)> = form.args.iter().map(|a| (a.key.as_str(), a.value.as_str())).collect();
    here.act(&form.act, &args).unwrap();
    let names: Vec<String> = there.hub.snapshot().projects.iter().map(|p| p.name.clone()).collect();
    assert_eq!(names, ["repo", "app"]);
}

#[test]
fn a_thread_from_a_careful_link_keeps_to_itself() {
    let (here, there) = (rig(), rig());
    let (project, copy) = both(&here, &there);
    let far = link(&here, &there, "ask");
    let own = there.start(&copy, false).id;
    there.finish(&own, "Fix the login page", "Done");
    let id = here.start(&project, true).id;
    here.finish(&id, "Fix the login page", "Done");
    here.hub.edit(&id, |r| r.thread.access = Access::Full).unwrap();
    let new = go(&here, &far, &id).unwrap();
    assert_eq!(done(&there, &new).access, Access::Ask);
    there.call(say(&new, "Go on"));
    let agent = Agent::of(&there, &new);
    for (tool, given) in [
        ("thread_send", json!({"thread": own, "text": "Hello"})),
        ("thread_change", json!({"thread": own, "title": "Mine"})),
        ("computers", json!({})),
        ("threads", json!({"computer": "x"})),
    ] {
        let (fine, said) = agent.call(tool, &given);
        assert!(
            !fine && said.contains("over a link without full access"),
            "{tool}: {said}"
        );
    }
    let page = there.page(&format!("move/{new}"));
    assert_eq!(rows(&page)[0].actions[0].act, "move.free");
    there.act("move.free", &[("thread", &new)]).unwrap();
    assert!(agent.call("thread_change", &json!({"thread": own, "title": "Mine"})).0);
}

#[test]
fn a_thread_without_a_project_takes_its_folder_along() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "full");
    let start = StartThread {
        text: "Compare two libraries".into(),
        agent: "claude-acp".into(),
        ..StartThread::default()
    };
    let Reply::Thread { thread } = here.call(ThreadCall::Start(start)) else {
        panic!()
    };
    here.call(ThreadCall::Open {
        thread: thread.id.clone(),
    });
    here.finish(&thread.id, "Compare two libraries", "Done");
    let at = Path::new(&thread.cwd);
    std::fs::write(at.join("notes.md"), "Smaller").unwrap();
    std::fs::write(at.join(".env"), "KEY=1").unwrap();
    let new = done(&there, &go(&here, &far, &thread.id).unwrap());
    let there_at = Path::new(&new.cwd);
    assert!(there_at.starts_with(there.hub.scratch()));
    assert_eq!(std::fs::read_to_string(there_at.join("notes.md")).unwrap(), "Smaller");
    assert!(!there_at.join(".env").exists() && new.status == Status::Idle);
}
