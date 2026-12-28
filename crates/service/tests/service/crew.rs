use shed_ui_core::fmt::agent_name;
use shed_ui_core::{Body, Reply, Thread, ThreadCall};

use crate::computers::link;
use crate::leaving::{both, done};
use crate::rig::{Rig, kept, rig, serve, until};

fn hands(thread: &Thread) -> String {
    let name = |h: &shed_ui_core::Hand| agent_name(&h.agent);
    thread.crew().iter().map(name).collect::<Vec<_>>().join(" ")
}

fn change(rig: &Rig, id: &str, agent: &str) -> Thread {
    let call = ThreadCall::SetAgent {
        thread: id.to_owned(),
        agent: agent.into(),
        model: None,
    };
    let Reply::Thread { thread } = rig.call(call) else {
        panic!()
    };
    *thread
}

fn fork(rig: &Rig, id: &str, item: Option<u64>) -> Thread {
    let thread = id.to_owned();
    let Reply::Thread { thread } = rig.call(ThreadCall::Fork { thread, item }) else {
        panic!()
    };
    *thread
}

fn again(rig: &Rig, id: &str, text: &str) {
    rig.hub.send(id, text, Vec::new()).unwrap();
    until("the prompt", || {
        rig.prompts().iter().any(|p| p.contains(text)).then_some(())
    });
    rig.finish(id, text, "Done");
}

#[test]
fn a_thread_keeps_its_agents_through_forks_and_a_restart() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    rig.finish(&id, "Fix the login page", "First");
    let first = rig.detail(&id);
    assert_eq!(hands(&first.thread), "Claude");
    let reply = |b: &Body| matches!(b, Body::Assistant { text } if text == "First");
    let first = first.items.iter().find(|i| reply(&i.body)).unwrap().id;
    rig.shed
        .answer(shed_client::proto::Method::Model, serde_json::json!({}));
    let (thread, model) = (id.clone(), "m1".to_owned());
    rig.call(ThreadCall::SetModel { thread, model });
    let before = change(&rig, &id, "codex-acp");
    assert_eq!(hands(&before), "Claude Codex");
    assert_eq!(before.agents[0].model.as_deref(), Some("m1"));
    again(&rig, &id, "Go on");
    assert_eq!(hands(&change(&rig, &id, "claude-acp")), "Claude Codex Claude");
    assert_eq!(hands(&fork(&rig, &id, None)), "Claude Codex Claude");
    let early = change(&rig, &id, "codex-acp");
    assert_eq!(hands(&early), "Claude Codex Claude Codex");
    assert_eq!(hands(&fork(&rig, &id, Some(first))), "Claude Codex");
    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    let all = hub.snapshot().threads;
    let same = all.iter().find(|t| t.id == id).unwrap();
    assert_eq!(same.agents, early.agents);
}

#[test]
fn an_older_database_tells_by_its_notes_which_agents_took_over() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    rig.finish(&id, "Fix the login page", "First");
    change(&rig, &id, "codex-acp");
    again(&rig, &id, "Now with “care”");
    change(&rig, &id, "claude-acp");
    let data = kept(&rig);
    let disk = rusqlite::Connection::open(data.join("shed-ui.sqlite")).unwrap();
    disk.execute_batch(
        "UPDATE threads SET json = json_remove(json, '$.thread.agents', '$.thread.doing', '$.wrote', '$.review');
         DELETE FROM kv WHERE key = 'crews';",
    )
    .unwrap();
    let broken = r#"{"id":900,"at":1,"type":"note","text":"Now with Codex"#;
    disk.execute("INSERT INTO items VALUES (?1, 900, ?2)", [&id, broken])
        .unwrap();
    drop(disk);
    let (hub, ..) = serve(&rig.shed, &data);
    let threads = hub.snapshot().threads;
    assert_eq!(hands(&threads[0]), "Codex Claude");
}

#[test]
fn a_thread_takes_the_names_of_its_agents_to_another_computer() {
    let (here, there) = (rig(), rig());
    let (project, _) = both(&here, &there);
    let far = link(&here, &there, "full");
    let id = here.start(&project, true).id;
    until("the start", || here.prompts().first().map(|_| ()));
    here.finish(&id, "Fix the login page", "First");
    change(&here, &id, "codex-acp");
    change(&here, &id, "claude-acp");
    let place = here.act("move.to", &[("thread", &id), ("computer", &far)]).unwrap();
    let new = place.place.unwrap().rsplit('/').next().unwrap().to_owned();
    let arrived = done(&there, &new);
    assert_eq!(hands(&arrived), "Claude Codex Claude");
    assert_eq!(arrived.agents.len(), 3);
}
