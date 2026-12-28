use crate::own::Agent;
use crate::rig::{Rig, rig, rows, until};
use crate::sites::on_github;
use serde_json::json;
use shed_client::proto::{EventKind, Method};
use shed_ui_core::{Block, Page, Project, Tone};
use std::path::Path;
use std::process::Command as Shell;

const ANSWER: &str = r#"{"stops": [
  {"title": "The heart", "text": "It says two now.", "look": "Callers may count on one",
   "parts": [{"path": "a.txt", "from": 1, "to": 1, "about": "The new word"}], "questions": ["Who reads it?"]},
  {"title": "Later", "text": "Nothing more."}]}"#;

fn sh(at: &str, line: &str) {
    assert!(
        Shell::new("sh")
            .args(["-c", line])
            .current_dir(at)
            .status()
            .unwrap()
            .success()
    );
}

fn with_pull(rig: &Rig) -> Project {
    let project = on_github(rig);
    let origin = rig.dir.path().join("origin.git").display().to_string();
    let script = format!(
        "git clone -q --bare . '{origin}' && git remote set-url origin git@github.com:o/r.git && \
         git config ssh.variant simple && git config core.sshCommand \"git-upload-pack '{origin}' #\" && \
         git checkout -q fix-login && echo two > a.txt && git commit -qam two && \
         git push -q '{origin}' HEAD:refs/pull/7/head && git checkout -q main"
    );
    sh(&project.path, &script);
    says(rig, "two");
    project
}

fn says(rig: &Rig, word: &str) {
    rig.gh(&format!(
        "case \"$2\" in diff) printf 'diff --git a/a.txt b/a.txt\\n@@ -1 +1 @@\\n-one\\n+{word}\\n';; \
         *) echo '{{\"number\": 7, \"title\": \"Fix login\", \"state\": \"OPEN\", \"headRefName\": \"fix-login\"}}';; esac"
    ));
}

fn place(project: &Project) -> String {
    format!("pull/{}/7/guide", project.id)
}

fn write(rig: &Rig, project: &Project) -> String {
    let before = rig.prompts().len();
    let at = [("project", project.id.as_str()), ("number", "7")];
    assert_eq!(rig.act("guide.write", &at).unwrap().place, Some(place(project)));
    until("the question", || (rig.prompts().len() > before).then_some(()));
    let sent = rig.shed.seen().into_iter().rfind(|(m, _)| *m == Method::Send).unwrap();
    sent.1["name"].as_str().unwrap().to_owned()
}

fn answer(rig: &Rig, name: &str, kind: serde_json::Value) {
    let kind: EventKind = serde_json::from_value(kind).unwrap();
    rig.shed.with(|w| w.emit(name, kind));
}

fn settled(rig: &Rig, project: &Project) -> Page {
    loop {
        let page = rig.page(&place(project));
        if page.refresh == 0 {
            return page;
        }
        std::thread::yield_now();
    }
}

fn names(page: &Page) -> Vec<&str> {
    page.actions.iter().map(|a| a.name.as_str()).collect()
}

#[test]
fn a_guide_is_written_by_an_agent_that_can_only_read() {
    let rig = rig();
    let project = with_pull(&rig);
    rig.act("guide.set", &[("wishes", "Look at the words")]).unwrap();
    rig.act("guide.set", &[("project", &project.id), ("wishes", "Be short")])
        .unwrap();
    assert_eq!(names(&rig.page(&place(&project))), ["Write guide"]);
    let name = write(&rig, &project);
    let question = rig.prompts().pop().unwrap();
    assert!(
        question.contains("Fix login") && question.contains("- Look at the words\\n- Be short"),
        "{question}"
    );
    let run = rig.shed.seen().into_iter().find(|(m, _)| *m == Method::Run).unwrap().1;
    assert_eq!(run["policy"], "deny");
    let dir = Path::new(run["cwd"].as_str().unwrap()).to_owned();
    assert_eq!(std::fs::read_to_string(dir.join("code/a.txt")).unwrap(), "two\n");
    assert!(
        std::fs::read_to_string(dir.join("change.diff"))
            .unwrap()
            .contains("+two")
    );
    assert_eq!(rig.page(&place(&project)).refresh, 3);
    let at = [("project", project.id.as_str()), ("number", "7")];
    rig.act("guide.write", &at).unwrap();
    assert_eq!(rig.prompts().len(), 1);
    answer(
        &rig,
        &name,
        json!({"event": "reply", "text": ANSWER, "stop_reason": "end_turn"}),
    );
    let page = settled(&rig, &project);
    assert!(!dir.exists());
    let stops = rows(&page);
    assert_eq!((stops.len(), stops[0].tags[0].text.as_str()), (2, "Look closely"));
    let stop = rig.page(stops[0].place.as_deref().unwrap());
    let diffs = stop
        .blocks
        .iter()
        .filter(|b| matches!(b, Block::Diff(patch) if patch.text.contains("+two")));
    assert_eq!((diffs.count(), names(&stop)), (1, vec!["Next stop", "Ask an agent"]));
    let next = [&at[..], &[("stop", "0")]].concat();
    let next = rig.act("guide.next", &next).unwrap().place.unwrap();
    assert_eq!(names(&rig.page(&next)), ["Finish", "Previous stop", "Ask an agent"]);
    let page = rig.page(&place(&project));
    assert_eq!((rows(&page)[0].tone, rows(&page)[1].tone), (Tone::Good, Tone::Plain));
    says(&rig, "three");
    assert!(rows(&rig.page(&place(&project)))[0].title.contains("changed after"));
}

#[test]
fn a_guide_that_fails_says_why_and_leaves_nothing_behind() {
    let rig = rig();
    let project = with_pull(&rig);
    let name = write(&rig, &project);
    answer(
        &rig,
        &name,
        json!({"event": "reply", "text": "No idea", "stop_reason": "end_turn"}),
    );
    let page = settled(&rig, &project);
    assert!(rows(&page)[0].about.contains("did not answer with a guide"));
    assert_eq!(names(&page), ["Write guide"]);
    let name = write(&rig, &project);
    answer(&rig, &name, json!({"event": "killed"}));
    assert!(rows(&settled(&rig, &project))[0].about.contains("stopped"));
    let left = std::fs::read_dir(rig.dir.path().join("data/guides")).unwrap();
    assert_eq!(left.count(), 0);
}

#[test]
fn an_agent_can_have_guides_written_and_read_them() {
    let rig = rig();
    let project = with_pull(&rig);
    let id = rig.start(&project, false).id;
    let agent = Agent::of(&rig, &id);
    until("the first prompt", || (rig.prompts().len() == 1).then_some(()));
    let read = || agent.call("read_review_guide", &json!({"number": 7}));
    assert!(read().1.contains("no guide"));
    assert!(!agent.call("write_review_guides", &json!({"numbers": []})).0);
    assert!(agent.call("write_review_guides", &json!({"numbers": [7]})).0);
    assert!(read().1.contains("being written"));
    until("the question", || (rig.prompts().len() == 2).then_some(()));
    let sent = rig.shed.seen().into_iter().rfind(|(m, _)| *m == Method::Send).unwrap();
    let reply = json!({"event": "reply", "text": ANSWER, "stop_reason": "end_turn"});
    answer(&rig, sent.1["name"].as_str().unwrap(), reply);
    settled(&rig, &project);
    let (_, text) = read();
    assert!(
        text.contains("## 1. The heart") && text.contains("Look closely: Callers may count on one"),
        "{text}"
    );
}
