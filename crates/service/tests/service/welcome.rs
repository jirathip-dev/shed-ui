use crate::rig::{rig, rows, until};
use serde_json::json;
use shed_client::proto::flow::account::State;
use shed_client::proto::{Method, Provider};
use shed_ui_core::Progress;

#[test]
fn a_new_computer_is_led_from_an_agent_to_a_project() {
    let rig = rig();
    let agent = |id: &str, name: &str| json!({"id": id, "name": name, "source": "built-in", "provider": null, "installed": null});
    let both = json!([
        agent("codex-acp", "Codex"),
        agent("other", "Other"),
        agent("claude-acp", "Claude")
    ]);
    rig.shed.answer(Method::Agents, both);
    rig.shed.answer(Method::AccountLs, json!([]));
    rig.shed.answer(Method::AgentsInstall, json!({}));
    let page = rig.page("welcome");
    let steps: Vec<_> = rows(&page).iter().take(3).map(|r| r.title.clone()).collect();
    assert_eq!(steps, ["Claude", "Codex", "Both"]);
    assert_eq!(page.actions[0].name, "Start without an agent");
    rig.act("welcome.install", &[]).unwrap();
    let asked = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::AgentsInstall);
    let asked: Vec<_> = asked.map(|(_, p)| p["id"].clone()).collect();
    assert_eq!(asked, ["claude-acp", "codex-acp"]);

    let mut ready = agent("claude-acp", "Claude");
    ready["installed"] =
        json!({"id": "claude-acp", "version": "1.0.0", "distribution": "binary", "cmd": ["claude"], "name": "Claude"});
    rig.shed.answer(Method::Agents, json!([ready]));
    let folder = rig.dir.path().join("shop");
    std::fs::create_dir(&folder).unwrap();
    rig.act("welcome.folder", &[("path", folder.to_str().unwrap())])
        .unwrap();
    let page = rig.page("welcome");
    assert_eq!((page.actions[0].name.as_str(), page.refresh), ("Start", 0));
    assert!(rows(&page).iter().any(|r| r.about == "1 project"));
    assert_eq!(rig.act("welcome.start", &[]).unwrap().place.as_deref(), Some("new"));
}

#[test]
fn an_agent_without_an_account_asks_to_sign_in() {
    let rig = rig();
    let provider = Provider {
        agent: "claude".into(),
        ..Provider::default()
    };
    let installed =
        json!({"id": "claude-acp", "version": "1.0.0", "distribution": "binary", "cmd": ["claude"], "name": "Claude"});
    let agent = json!({"id": "claude-acp", "name": "Claude", "source": "built-in", "provider": provider, "installed": installed});
    rig.shed.answer(Method::Agents, json!([agent]));
    let out =
        json!({"provider": "claude", "name": "default", "flow": {"state": State::SignedOut, "since": 1, "row": "a"}});
    rig.shed.answer(Method::AccountLs, json!([out]));
    let page = rig.page("welcome");
    let row = rows(&page)[0];
    assert_eq!(
        (row.actions[0].name.as_str(), row.actions[0].act.as_str()),
        ("Sign in", "account.login")
    );
    assert_eq!(page.actions[0].name, "Start without an agent");
    let says = |want: &str| {
        until(want, || {
            let steps = rig.session.store().first_steps().unwrap().steps;
            (steps[0].about == want).then_some(steps[0].progress)
        })
    };
    assert_eq!(says("Claude is not signed in"), Progress::Open);
    rig.shed.answer(Method::AccountLs, json!([]));
    rig.page("welcome");
    assert_eq!(says("Claude is ready"), Progress::Done);
}
