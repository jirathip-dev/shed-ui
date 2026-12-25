use crate::rig::{rig, rows, until};
use crate::sites::on_github;
use shed_client::proto::Method;
use shed_ui_core::ProjectCall;

const GH: &str = r#"case "$*" in
    "auth status"*) echo '{"hosts": {"github.com": [{"login": "home", "active": true, "state": "success"}, {"login": "work", "active": false, "state": "success"}]}}';;
    "auth token"*work) echo key-of-work;;
    "auth token"*) exit 1;;
    "pr list"*) echo "used:$GH_TOKEN" >&2; exit 1;;
esac"#;

#[test]
fn a_chosen_github_account_is_used_for_its_owner_and_reaches_the_agents() {
    let rig = rig();
    let project = on_github(&rig);
    rig.gh(GH);
    let used = || rows(&rig.page("pulls"))[0].about.clone();
    assert_eq!(used(), "GitHub: used:");
    let page = rig.page("source");
    let form = page.actions.iter().find(|a| a.act == "github.pick").unwrap();
    let places: Vec<&str> = form.inputs[0].options.iter().map(|o| o.id.as_str()).collect();
    assert_eq!(places, ["o", "o/r"]);
    let pick = |place, login| rig.act("github.pick", &[("place", place), ("login", login)]);
    assert!(pick("o", "nobody").is_err());
    pick("o", "work").unwrap();
    assert_eq!(used(), "GitHub: used:key-of-work");
    let page = rig.page("source");
    assert!(!serde_json::to_string(&page).unwrap().contains("key-of-work"));
    rig.start(&project, false);
    until("the prompt", || rig.prompts().first().cloned());
    let asked = |n: usize| {
        let mut runs = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Run);
        runs.nth(n).unwrap().1
    };
    assert_eq!(asked(0)["env"]["GH_TOKEN"], "key-of-work");
    let own = [("id", project.id.as_str()), ("name", "GH_TOKEN"), ("value", "own")];
    rig.act("project.set", &own).unwrap();
    rig.start(&project, false);
    until("the second prompt", || rig.prompts().get(1).cloned());
    assert_eq!(asked(1)["env"]["GH_TOKEN"], "own");
    pick("o/r", "home").unwrap();
    assert_eq!(used(), "GitHub: used:");
    rig.act("github.drop", &[("place", "o/r")]).unwrap();
    assert_eq!(used(), "GitHub: used:key-of-work");
    rig.call(ProjectCall::Remove { project: project.id });
    assert!(rig.page("source").actions.iter().all(|a| a.act != "github.pick"));
}
