use crate::rig::{Rig, rig, texts, until};
use crate::sites::on_github;
use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{FilesCall, Offer, OfferKind, Reply, ThreadCall};

fn offered(rig: &Rig, place: &str, pulls: bool, query: &str) -> Vec<Offer> {
    let ask = FilesCall::Mention {
        thread: place.into(),
        pulls,
        query: query.into(),
    };
    let Reply::Offers { offers } = rig.call(ask) else {
        panic!()
    };
    offers
}

#[test]
fn an_agent_can_read_a_thread_that_a_message_names() {
    let rig = rig();
    let project = rig.project(true);
    let old = rig.start(&project, false).id;
    rig.finish(&old, "Fix the login page", "It needs a label");
    let new = rig.start(&project, false).id;
    until("both prompts", || (rig.prompts().len() == 2).then_some(()));
    rig.finish(&new, "Fix the login page", "Which one?");

    let found = offered(&rig, &new, false, "login");
    let threads: Vec<&Offer> = found.iter().filter(|o| o.kind == OfferKind::Thread).collect();
    assert_eq!((threads.len(), threads[0].about.as_str()), (1, "repo"));
    let text = format!("Do it like {}", threads[0].text);
    assert!(text.contains(&old));
    let send = |text: &str| {
        rig.call(ThreadCall::Send {
            thread: new.clone(),
            text: text.into(),
            files: Vec::new(),
            now: false,
        });
        until("its prompt", || rig.prompts().into_iter().find(|p| p.contains(text)))
    };
    let raw = send(&text);
    let frame: serde_json::Value = serde_json::from_str(&raw[raw.find("{\"").unwrap()..]).unwrap();
    let prompt = frame["prompt"].as_str().unwrap();
    let path = prompt.lines().last().unwrap().split_once(": ").unwrap().1;
    let whole = std::fs::read_to_string(path).unwrap();
    assert!(whole.contains("## Me\n\nFix the login page") && whole.contains("## You\n\nIt needs a label"));

    rig.finish(&new, prompt, "Done");
    let shown = texts(&rig.detail(&new));
    assert_eq!(shown[2..], [text, "Done".to_owned()]);
    assert!(!send("See [this](shed-ui://thread/gone)").contains("other conversations"));
    rig.call(ThreadCall::Delete {
        thread: old,
        remove_worktree: false,
    });
    assert!(!std::path::Path::new(path).exists());
}

#[test]
fn files_projects_and_models_complete_a_word() {
    let rig = rig();
    let project = rig.project(true);
    let seen = json!([{"agent": "claude-acp", "account": "default", "models": [["m1", "Model"]], "seen": 0}]);
    rig.shed.answer(Method::ModelsLs, seen);
    rig.hub.refresh_agents().unwrap();
    let kinds = |query: &str| -> Vec<(OfferKind, String)> {
        let found = offered(&rig, &project.id, false, query);
        found.into_iter().map(|o| (o.kind, o.text)).collect()
    };
    assert_eq!(kinds("a.t"), [(OfferKind::File, "@a.txt".to_owned())]);
    assert_eq!(kinds("repo"), [(OfferKind::Project, project.path.clone())]);
    assert_eq!(kinds("m1:cla"), [(OfferKind::Model, "@m1:claude-acp".to_owned())]);
}

#[test]
fn pull_requests_are_offered_and_read_once() {
    let rig = rig();
    let project = on_github(&rig);
    let found = offered(&rig, &project.id, true, "log");
    assert_eq!((found.len(), found[0].kind), (1, OfferKind::Pull));
    assert!(found[0].text.starts_with("[#7 ") && found[0].text.contains("](https://"));
    assert_eq!(offered(&rig, &project.id, true, "7"), found);
    assert_eq!(rig.asked().matches("pr list").count(), 1);
}
