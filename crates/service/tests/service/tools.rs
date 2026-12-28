use crate::rig::{Rig, rig, rows, until};
use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::Body;

const DOCS: &str = r#"{"mcpServers": {"web": {"url": "https://mcp.test/", "headers": {"Authorization": "Bearer k"}}}}"#;

fn sent(rig: &Rig, method: Method) -> Vec<Value> {
    let seen = rig.shed.seen().into_iter().filter(|(m, _)| *m == method);
    seen.map(|(_, params)| params).collect()
}

#[test]
fn an_agent_starts_with_the_servers_that_can_load_and_hears_of_the_others() {
    let rig = rig();
    let project = rig.project(false);
    rig.shed.answer(Method::SecretSet, json!({}));
    rig.shed.answer(Method::SecretRm, json!({}));
    rig.shed.handle(Method::ToolsCheck, |_, params| {
        let servers = params["tools"]["servers"].as_array().unwrap().iter();
        let lacks = servers.filter(|s| s["name"] == "play");
        let missing = lacks.map(|s| json!({"kind": "server", "name": s["name"], "why": {"code": "no_command"}}));
        Ok(json!({"servers": [], "missing": missing.collect::<Vec<_>>()}))
    });
    let saved = |act: &str, args: &[(&str, &str)]| rig.act(act, args).is_ok();
    assert!(saved("tool.own", &[("group", "views")]));
    let off = rig.hub.withheld();
    assert!(!saved("tool.own", &[("group", "workflows")]));
    assert_eq!(rig.hub.withheld(), off);
    assert!(saved("tool.paste", &[("json", DOCS)]));
    assert!(!saved("tool.paste", &[("json", DOCS)]));
    assert!(saved(
        "tool.add",
        &[("name", "play"), ("at", "npx play"), ("tools", "a, b")]
    ));
    let kept = &sent(&rig, Method::SecretSet)[0];
    assert_eq!(
        (&kept["scope"], &kept["name"], &kept["value"]),
        (&json!("shed-ui"), &json!("web.Authorization"), &json!("Bearer k"))
    );
    let page = rig.page("tools");
    assert!(!serde_json::to_string(&page).unwrap().contains("Bearer k"));
    assert_eq!(rows(&page)[1].tags[0].text, "Its command is not installed");

    let id = rig.start(&project, false).id;
    rig.finish(&id, "Fix the login page", "Done");
    let run = &sent(&rig, Method::Run)[0]["tools"];
    let web = json!({"name": "web", "type": "http", "url": "https://mcp.test/",
        "headers": {"Authorization": {"secret": "web.Authorization"}}});
    assert_eq!((&run["keys"], &run["servers"][0]), (&json!("shed-ui"), &web));
    let notes = rig.detail(&id).items.into_iter().filter_map(|i| match i.body {
        Body::Note { text } => Some(text),
        _ => None,
    });
    assert_eq!(
        notes.collect::<Vec<_>>(),
        ["Started without play. Settings, Tools and secrets says why."]
    );

    let there = [("name", "web"), ("where", project.id.as_str())];
    assert!(saved("tool.without", &there) && saved("tool.flip", &[("name", "play")]));
    let other = rig.start(&project, false).id;
    until("the second start", || {
        (sent(&rig, Method::Run).len() == 2).then_some(())
    });
    let left = &sent(&rig, Method::Run)[1]["tools"]["servers"];
    assert_eq!(
        (left.as_array().unwrap().len(), &left[0]["name"]),
        (1, &json!("shed-ui")),
        "{other}"
    );
    assert!(saved("tool.remove", &[("name", "web")]));
    assert_eq!(sent(&rig, Method::SecretRm)[0]["name"], "web.Authorization");
}
