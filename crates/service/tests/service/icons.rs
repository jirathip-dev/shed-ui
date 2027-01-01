use crate::rig::{fake, opened};
use serde_json::json;
use shed_client::fake::Server;
use shed_client::proto::Method;
use shed_ui_core::Emblem;
use shed_ui_service::Hub;

fn shape(color: &str) -> String {
    format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 9'><path fill='{color}' d='M0 0h9v9H0z'/></svg>")
}

fn icon((shed, hub): (&Server, &Hub), given: Option<&str>) -> Option<Emblem> {
    let agents = json!([{"id": "claude-acp", "name": "Claude", "icon": given, "source": "built-in", "provider": null,
        "installed": null}]);
    shed.answer(Method::Agents, agents);
    hub.draw_icons().unwrap();
    hub.snapshot()
        .agents
        .into_iter()
        .find(|a| a.id == "claude-acp")
        .unwrap()
        .icon
}

#[test]
fn an_agent_has_the_icon_that_shed_gives_it() {
    let (shed, dir) = (fake(), tempfile::tempdir().unwrap());
    let hub = opened(&shed, &dir.path().join("data"), 0).unwrap();
    hub.refresh_agents().unwrap();
    let rig = (&shed, &*hub);
    assert_eq!(icon(rig, None), None);
    let given = icon(rig, Some(&format!("data:image/svg+xml,{}", shape("red")))).unwrap();
    assert!(given.night.is_none());
    assert_eq!(icon(rig, Some("data:image/svg+xml,<svg")), None);
    assert_eq!(icon(rig, Some("http://127.0.0.1:9/a.svg")), None);

    let file = dir.path().join("a.svg");
    let path = file.to_str().unwrap();
    std::fs::write(&file, shape("red")).unwrap();
    assert_eq!(icon(rig, Some(path)), Some(given.clone()));
    std::fs::write(&file, shape("black")).unwrap();
    let changed = icon(rig, Some(path)).unwrap();
    assert!(changed.night.is_some() && changed != given);
    std::fs::write(&file, shape("red") + &" ".repeat(130 << 10)).unwrap();
    assert_eq!(icon(rig, Some(path)), Some(changed.clone()));
    std::fs::remove_file(&file).unwrap();
    assert_eq!(icon(rig, Some(path)), Some(changed));

    let large = dir.path().join("b.svg");
    std::fs::write(&large, shape("red") + &" ".repeat(130 << 10)).unwrap();
    assert_eq!(icon(rig, large.to_str()), None);
    assert_eq!(icon(rig, None), None);
}
