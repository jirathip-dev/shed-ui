use crate::computers::link;
use crate::leaving::{both, sh};
use crate::rig::{Rig, rig, rows, until};
use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::call::{Picked, StartThread};
use shed_ui_core::fleet::ANY;
use shed_ui_core::{Access, Outcome, Project, ProjectCall, Reply, Thread, ThreadCall};
use shed_ui_service::Reading;
use std::path::Path;

pub fn asked(project: &Project, on: &str) -> StartThread {
    StartThread {
        project: Some(project.id.clone()),
        text: "Fix the login page".into(),
        agent: "claude-acp".into(),
        worktree: true,
        on: Some(on.to_owned()),
        ..StartThread::default()
    }
}

fn went(rig: &Rig, start: StartThread) -> Outcome {
    match rig.call(ThreadCall::Start(start)) {
        Reply::Outcome { outcome } => outcome,
        _ => panic!("it started here"),
    }
}

fn refused(rig: &Rig, start: StartThread) -> String {
    rig.session.call(ThreadCall::Start(start)).unwrap_err().to_string()
}

fn stays(rig: &Rig, start: StartThread) -> bool {
    matches!(rig.call(ThreadCall::Start(start)), Reply::Thread { .. })
}

fn free(rig: &Rig, processors: f64) {
    rig.hub.feel(Reading {
        memory: Some(50.),
        lately: Some(0.),
        processors: Some(processors),
        ..Reading::default()
    });
}

fn last(place: &str) -> &str {
    place.rsplit('/').next().unwrap()
}

fn begun(rig: &Rig, id: &str) -> Thread {
    until("the worktree", || {
        let all = rig.hub.snapshot().threads;
        let thread = all.into_iter().find(|t| t.id == id)?;
        assert_eq!(thread.error, None);
        Path::new(&thread.cwd).join("b.txt").exists().then_some(thread)
    })
}

#[test]
fn a_new_thread_starts_on_the_chosen_computer_from_the_same_commit() {
    let (here, there) = (rig(), rig());
    there
        .shed
        .answer(Method::Upload, json!({"handle": "0-notes.txt", "size": 9}));
    let (project, copy) = both(&here, &there);
    let far = link(&here, &there, "full");
    assert_eq!(here.hub.snapshot().fleet.computers[0].id, far);
    let at = Path::new(&project.path);
    sh(at, "echo two > b.txt && git add . && git commit -qm two");
    let no = refused(&here, asked(&project, &far));
    assert!(no.contains("Push the branch first"), "{no}");
    sh(at, "git push -q origin HEAD");

    let file = here.hub.keep_upload("notes.txt", b"Look here").unwrap();
    let start = StartThread {
        access: Access::Full,
        effort: Some("high".into()),
        files: vec![file],
        also: vec![Picked {
            agent: "codex-acp".into(),
            model: None,
        }],
        ..asked(&project, &far)
    };
    let place = went(&here, start).place.unwrap();
    assert!(place.starts_with(&format!("far/{far}/")));
    let new = begun(&there, last(&place));
    assert_eq!(
        (new.project.as_deref(), new.access),
        (Some(copy.id.as_str()), Access::Full)
    );
    assert!(new.worktree);
    until("the effort", || {
        let mut seen = there.shed.seen().into_iter();
        seen.find(|(m, asked)| *m == Method::Run && asked.to_string().contains("\"high\""))
    });
    assert_eq!(
        std::fs::read_to_string(Path::new(&new.cwd).join("b.txt")).unwrap(),
        "two\n"
    );
    let agents: Vec<String> = there.hub.snapshot().threads.iter().map(|t| t.agent.clone()).collect();
    assert!(
        agents.len() == 2 && agents.contains(&"codex-acp".to_owned()),
        "{agents:?}"
    );
    assert_eq!(here.hub.snapshot().threads, []);
    let shown = here.page(&place);
    assert_eq!(shown.title, new.title);
}

#[test]
fn new_threads_go_where_there_is_room() {
    let (here, there) = (rig(), rig());
    let (project, _) = both(&here, &there);
    let far = link(&here, &there, "ask");
    here.shed.answer(Method::MachineLs, json!([]));
    free(&here, 5.);
    free(&there, 16.);
    let any = || asked(&project, ANY);
    assert!(stays(&here, any()), "it is off");
    here.act("computer.spread", &[("on", "true")]).unwrap();
    assert!(here.hub.snapshot().fleet.spread);
    let told = went(&here, any());
    assert!(told.text.unwrap().starts_with("Started on ") && told.place.unwrap().contains(&far));

    let weigh = |id: &str, weight: &str| here.act("computer.weigh", &[("id", id), ("weight", weight)]).unwrap();
    weigh(&far, "never");
    assert!(stays(&here, any()));
    weigh(&far, "less");
    weigh("", "prefer");
    let sides: Vec<String> = rows(&here.page("machines")).iter().map(|r| r.side.clone()).collect();
    assert!(
        sides.ends_with(&["On".into(), "Preferred".into(), "Less often".into()]),
        "{sides:?}"
    );
    assert!(stays(&here, any()), "5 times 2 is more than 16 times a half");
    weigh("", "normal");
    went(&here, any());
}

#[test]
fn only_a_computer_that_can_do_the_work_is_taken() {
    let (here, there) = (rig(), rig());
    let (project, _) = both(&here, &there);
    link(&here, &there, "ask");
    free(&here, 1.);
    free(&there, 16.);
    here.act("computer.spread", &[("on", "true")]).unwrap();
    let any = || asked(&project, ANY);
    let full = StartThread {
        access: Access::Full,
        ..any()
    };
    assert!(stays(&here, full), "the link has no full access");
    let odd = StartThread {
        model: Some("no-such-model".into()),
        ..any()
    };
    assert!(stays(&here, odd), "it lacks the model");
    let at = Path::new(&project.path);
    std::fs::write(at.join("a.txt"), "half").unwrap();
    let checkout = StartThread {
        worktree: false,
        ..any()
    };
    assert!(stays(&here, checkout), "its changes are only here");
    went(&here, any());
    sh(at, "git commit -qam half");
    assert!(stays(&here, any()), "the commit was not pushed");
}

#[test]
fn a_project_is_added_there_and_a_careful_link_picks_no_wild_mode() {
    let (here, there) = (rig(), rig());
    let (project, copy) = both(&here, &there);
    there.project(true);
    there.call(ProjectCall::Remove { project: copy.id });
    std::fs::remove_dir_all(there.dir.path().join("app")).unwrap();
    let far = link(&here, &there, "full");
    let no = refused(&here, asked(&project, &far));
    assert!(no.contains("does not have this project"), "{no}");
    here.act("computer.add", &[("id", &far), ("project", &project.id)])
        .unwrap();
    let names: Vec<String> = there.hub.snapshot().projects.iter().map(|p| p.name.clone()).collect();
    assert_eq!(names, ["repo", "app"]);
    went(&here, asked(&project, &far));

    link(&here, &there, "ask");
    let start = |mode: &str| StartThread {
        mode: Some(mode.into()),
        ..asked(&project, &far)
    };
    let no = refused(&here, start("bypassPermissions"));
    assert!(no.contains("cannot start in that mode"), "{no}");
    went(&here, start("plan"));
    link(&here, &there, "read");
    assert_eq!(here.hub.snapshot().fleet.computers, []);
    assert!(refused(&here, asked(&project, &far)).contains("only allows threads that ask first"));
}
