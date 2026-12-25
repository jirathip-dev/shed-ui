use crate::rig::{Rig, rig, rows, until};
use crate::sites::site;
use shed_client::proto::Method;
use shed_ui_core::call::StartThread;
use shed_ui_core::{Outcome, Reply, ThreadCall};

const TITLES: &str = r#"{"choices": [{"message": {"content": "{\"title\": \"Blinking hall lamp\"}"}}]}"#;

fn begin(rig: &Rig, project: &str, text: &str) -> String {
    let start = StartThread {
        project: Some(project.into()),
        text: text.into(),
        agent: "claude-acp".into(),
        ..StartThread::default()
    };
    match rig.call(ThreadCall::Start(start)) {
        Reply::Thread { thread } => thread.id,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_key_from_the_vault_writes_titles_and_is_shown_nowhere() {
    let rig = rig();
    rig.shed.answer(Method::SecretLs, serde_json::json!([]));
    let (web, asked) = site(
        &rig,
        &[
            ("GET /v1/models", r#"{"data": [{"id": "small"}, {"id": "large"}]}"#),
            ("POST /v1/chat/completions", TITLES),
        ],
    );
    rig.op("[ \"$1 $2 $3 $4 $5\" = 'read --no-newline --account work op://Forge/Writer/key' ] && printf s3cret");
    rig.act("vault.account", &[("account", "work")]).unwrap();
    let address = format!("{web}/v1");
    let at = "op://Forge/Writer/key";
    rig.act("pen.save", &[("kind", "own"), ("address", &address), ("key", at)])
        .unwrap();
    let models: Vec<String> = rows(&rig.page("writing")).iter().map(|r| r.title.clone()).collect();
    assert_eq!(models, ["Your own server", "large", "small"]);
    rig.act("pen.model", &[("id", "small")]).unwrap();
    let project = rig.project(true);
    let id = begin(&rig, &project.id, "The lamp in the hall\nblinks when the door opens");
    until("the title", || {
        (rig.session.store().thread(&id)?.title == "Blinking hall lamp").then_some(())
    });
    let said = asked.lock().unwrap().join("\n");
    assert!(
        said.contains("Bearer s3cret") && said.contains("\"model\":\"small\""),
        "{said}"
    );
    let shown = format!("{:?}{:?}", rig.page("writing"), rig.page("secrets"));
    assert!(shown.contains(at) && !shown.contains("s3cret"));
    let known = |act: &str, args: &[(&str, &str)]| rig.act(act, args).map(|o: Outcome| o.text);
    assert_eq!(known("vault.try", &[("at", at)]).unwrap().unwrap(), "1Password has it");
    assert!(known("vault.try", &[("at", "op://Forge/Other/key")]).is_err());
    assert!(known("secret.save", &[("name", "one"), ("value", at)]).is_err());
}

#[test]
fn an_agent_gets_the_value_and_does_not_start_without_it() {
    let rig = rig();
    let project = rig.project(true).id;
    let value = [
        ("id", project.as_str()),
        ("name", "API_KEY"),
        ("value", "op://Work/Shop/key"),
    ];
    rig.act("project.set", &value).unwrap();
    rig.op("echo 'the vault is locked' >&2; exit 1");
    let id = begin(&rig, &project, "Fix it");
    let why = until("the reason", || rig.session.store().thread(&id)?.error.clone());
    assert_eq!(why, "API_KEY: 1Password: the vault is locked");
    rig.op("printf fresh");
    rig.act("vault.again", &[]).unwrap();
    rig.call(ThreadCall::Send {
        thread: id,
        text: "Again".into(),
        files: Vec::new(),
        now: false,
    });
    let given = until("the agent", || {
        let mut runs = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Run);
        runs.next_back().map(|(_, p)| p["env"]["API_KEY"].clone())
    });
    assert_eq!(given, "fresh");
}
