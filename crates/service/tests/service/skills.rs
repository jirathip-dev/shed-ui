use crate::rig::{Rig, rig, rows, told_first, until};
use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::call::StartThread;
use shed_ui_core::{Page, ProjectCall, Reply, ThreadCall};

fn skill(root: &std::path::Path, folder: &str, text: &str) {
    let folder = root.join(folder);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("SKILL.md"), text).unwrap();
}

fn started(rig: &Rig, count: usize) -> Value {
    until("the start", || {
        let seen = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Run);
        let runs: Vec<Value> = seen.map(|(_, params)| params).collect();
        (runs.len() == count).then(|| runs.into_iter().next_back()).flatten()
    })
}

fn told(page: &Page) -> Vec<(String, Vec<String>)> {
    let tags = |r: &&shed_ui_core::Row| r.tags.iter().map(|t| t.text.clone()).collect();
    rows(page).iter().map(|r| (r.title.clone(), tags(r))).collect()
}

fn off(run: &Value) -> Value {
    run["meta"]["claudeCode"]["options"]["settings"]["skillOverrides"].clone()
}

#[test]
fn a_hidden_skill_is_left_out_of_the_next_start_and_a_project_can_bring_it_back() {
    let rig = rig();
    let project = rig.project(false);
    let (home, repo) = (rig.dir.path().join("home"), rig.dir.path().join("repo"));
    skill(
        &home,
        ".claude/skills/neat",
        "---\nname: tidy\ndescription: Puts things in order\n---\n",
    );
    skill(
        &repo,
        ".agents/skills/ship",
        "---\nname: ship\ndescription: Sends it\n---\n",
    );
    let place = format!("In {}", project.name);
    assert_eq!(
        told(&told_first(&rig.page("skills"))),
        [("ship".to_owned(), vec![place]), ("tidy".to_owned(), vec![])]
    );

    rig.start(&project, false);
    assert!(started(&rig, 1).get("meta").is_none_or(Value::is_null));

    rig.act("skill.hide", &[("name", "tidy")]).unwrap();
    rig.act("skill.hide", &[("name", "$ship")]).unwrap();
    rig.start(&project, false);
    assert_eq!(
        off(&started(&rig, 2)),
        json!({"neat": "off", "tidy": "off", "ship": "off"})
    );

    let back = [("name", "ship"), ("project", project.id.as_str()), ("way", "show")];
    rig.act("skill.project", &back).unwrap();
    rig.start(&project, false);
    assert_eq!(off(&started(&rig, 3)), json!({"neat": "off", "tidy": "off"}));
    let shown = format!("Shown in {}", project.name);
    let ship = told(&told_first(&rig.page("skills")))
        .into_iter()
        .find(|(name, _)| name == "ship");
    assert!(ship.unwrap().1.contains(&shown));

    let gone = [("name", "ship"), ("project", "gone"), ("way", "show")];
    assert!(rig.act("skill.project", &gone).is_err());
    rig.call(ProjectCall::Remove {
        project: project.id.clone(),
    });
    assert!(!format!("{:?}", rig.page("skills")).contains(&shown));
}

#[test]
fn codex_starts_without_a_hidden_skill_and_the_prompt_does_not_offer_it() {
    let rig = rig();
    let project = rig.project(false);
    rig.act("skill.hide", &[("name", "ship")]).unwrap();
    let start = StartThread {
        project: Some(project.id),
        text: "Fix the login page".into(),
        agent: "codex-acp".into(),
        ..StartThread::default()
    };
    let Reply::Thread { thread } = rig.call(ThreadCall::Start(start)) else {
        panic!()
    };
    rig.call(ThreadCall::Open {
        thread: thread.id.clone(),
    });
    let config: Value = serde_json::from_str(started(&rig, 1)["env"]["CODEX_CONFIG"].as_str().unwrap()).unwrap();
    assert_eq!(
        config,
        json!({"skills": {"config": [{"name": "ship", "enabled": false}]}})
    );

    let commands = json!([["$ship", "", ""], ["$tidy", "", ""], ["ship", "", ""]]);
    rig.emit(
        &thread.id,
        json!({"event": "session", "id": "s1", "models": [], "modes": [], "commands": commands}),
    );
    let offered = || -> Vec<String> { rig.detail(&thread.id).commands.into_iter().map(|c| c.id).collect() };
    until("the offers", || (offered() == ["$tidy", "ship"]).then_some(()));
    rig.act("skill.show", &[("name", "ship")]).unwrap();
    until("all offers", || (offered().len() == 3).then_some(()));
}
