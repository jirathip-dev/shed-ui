use crate::rig::{Rig, rig, rows};
use crate::sites::{at_site, on_github, site};
use shed_ui_core::{Block, Page, Patch, Project};

const CHANGE: &str =
    "diff --git a/a.txt b/a.txt\n@@ -1,2 +1,2 @@\n same\n-old\n+new\ndiff --git a/b.txt b/b.txt\n@@ -1 +1 @@\n-x\n+y\n";

const SAID: &str = r#"[{"id": 5, "path": "a.txt", "line": 2, "side": "RIGHT", "body": "Why new?", "user": {"login": "kim"}},
    {"id": 6, "path": "a.txt", "line": null, "side": "RIGHT", "body": "Gone", "user": {"login": "kim"}}]"#;

type Args<'a> = Vec<(&'a str, &'a str)>;

fn github(rig: &Rig, change: &str) {
    rig.gh(&format!(
        "case \"$1 $2\" in 'pr view') echo '{}';; 'pr diff') printf '%s' '{change}';; \
         'api --paginate') echo '{SAID}';; esac",
        crate::sites::PULL
    ));
}

fn patch(page: &Page) -> &Patch {
    let found = page.blocks.iter().find_map(|b| match b {
        Block::Diff(patch) => Some(patch),
        _ => None,
    });
    found.unwrap()
}

fn files(rig: &Rig, project: &Project) -> Page {
    rig.page(&format!("pull/{}/7/files", project.id))
}

fn note<'a>(project: &'a Project, text: &'a str) -> Args<'a> {
    vec![
        ("project", &project.id),
        ("number", "7"),
        ("path", "a.txt"),
        ("old", ""),
        ("new", "2"),
        ("code", "new"),
        ("text", text),
        ("how", "draft"),
    ]
}

fn draft(page: &Page) -> Vec<(String, String)> {
    let drafts = patch(page).marks.iter().filter(|m| m.draft);
    let id = |m: &shed_ui_core::Remark| m.actions[0].args.iter().find(|a| a.key == "id").unwrap().value.clone();
    drafts.map(|m| (id(m), m.text.clone())).collect()
}

fn review<'a>(project: &'a Project, how: &'a str) -> Args<'a> {
    vec![("project", &project.id), ("number", "7"), ("how", how), ("text", "")]
}

#[test]
fn notes_wait_on_their_lines_and_go_with_the_review() {
    let rig = rig();
    let project = on_github(&rig);
    github(&rig, CHANGE);
    let page = files(&rig, &project);
    let said: Vec<_> = patch(&page)
        .marks
        .iter()
        .map(|m| (m.line, m.text.as_str(), m.actions[0].name.as_str()))
        .collect();
    assert_eq!(said, [(2, "Why new?", "Reply")]);
    assert!(rows(&page)[0].tags[0].text.contains("changed since"));
    assert!(rig.act("pull.review", &review(&project, "comment")).is_err());
    rig.act("review.note", &note(&project, "First")).unwrap();
    rig.act("review.note", &note(&project, "Second")).unwrap();
    let kept = draft(&files(&rig, &project));
    assert_eq!(kept.len(), 2);
    let at = [("project", project.id.as_str()), ("number", "7")];
    let of = |more: &[(&'static str, &str)], id| {
        let mut args: Vec<(&str, String)> = at.iter().map(|(k, v)| (*k, (*v).to_owned())).collect();
        args.push(("id", id));
        args.extend(more.iter().map(|(k, v)| (*k, (*v).to_owned())));
        args
    };
    let act = |name: &str, args: Vec<(&str, String)>| {
        let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
        rig.act(name, &args).unwrap();
    };
    act("review.edit", of(&[("text", "Better")], kept[0].0.clone()));
    act("review.drop", of(&[], kept[1].0.clone()));
    let page = files(&rig, &project);
    assert_eq!(draft(&page)[0].1, "Better");
    assert!(page.actions.iter().any(|a| a.name == "Send review (1 note)"));
    assert!(!rig.asked().contains("pulls/7/reviews"));
    rig.act("pull.review", &review(&project, "comment")).unwrap();
    let sent = "-f event=COMMENT -f body= -f comments[][path]=a.txt -F comments[][line]=2 \
                -f comments[][side]=RIGHT -f comments[][body]=Better";
    assert!(rig.asked().contains(sent), "{}", rig.asked());
    assert_eq!(draft(&files(&rig, &project)).len(), 0);
    let reply = [&at[..], &[("to", "5"), ("text", "Because")]].concat();
    rig.act("review.answer", &reply).unwrap();
    assert!(rig.asked().contains("pulls/7/comments/5/replies -f body=Because"));
}

#[test]
fn a_note_on_a_line_that_changed_is_not_sent() {
    let rig = rig();
    let project = on_github(&rig);
    github(&rig, CHANGE);
    rig.act("review.note", &note(&project, "Hm")).unwrap();
    github(&rig, &CHANGE.replace("+new", "+newer"));
    let page = files(&rig, &project);
    assert_eq!(draft(&page).len(), 0);
    assert!(rows(&page).iter().any(|r| r.title == "You"));
    assert!(rig.act("pull.review", &review(&project, "approve")).is_err());
    assert!(rig.act("review.note", &note(&project, "Hm")).is_err());
    assert!(!rig.asked().contains("pulls/7/reviews"));
}

#[test]
fn a_viewed_file_comes_back_when_it_changes() {
    let rig = rig();
    let project = on_github(&rig);
    github(&rig, CHANGE);
    let at = [("project", project.id.as_str()), ("number", "7"), ("path", "b.txt")];
    let marks = || {
        let page = files(&rig, &project);
        (patch(&page).seen.clone(), patch(&page).stale.clone())
    };
    rig.act("review.seen", &at).unwrap();
    assert_eq!(marks(), (vec!["b.txt".to_owned()], vec![]));
    github(&rig, &CHANGE.replace("+y", "+z"));
    assert_eq!(marks(), (vec![], vec!["b.txt".to_owned()]));
    rig.act("review.seen", &at).unwrap();
    rig.act("review.seen", &at).unwrap();
    assert_eq!(marks(), (vec![], vec![]));
}

#[test]
fn an_agent_can_be_asked_about_a_line() {
    let rig = rig();
    let project = on_github(&rig);
    let script = crate::sites::PULL;
    rig.gh(&format!(
        "case \"$2\" in view) echo '{script}';; diff) printf '%s' '{CHANGE}';; checkout) git checkout -q fix-login;; esac"
    ));
    crate::sites::use_claude(&rig);
    let mut ask = note(&project, "Is this right?");
    ask.pop();
    ask.push(("how", "ask"));
    assert!(rig.act("review.note", &ask).unwrap().thread.is_some());
    let prompt = crate::rig::until("the prompt", || rig.prompts().first().cloned());
    assert!(
        prompt.contains("a.txt:2") && prompt.contains("new") && prompt.contains("Is this right?"),
        "{prompt}"
    );
}

fn sent(kind: &str, answers: &'static [(&'static str, &'static str)], how: &str) -> Vec<String> {
    let rig = rig();
    let (web, asked) = site(&rig, answers);
    let project = at_site(&rig, kind, &web);
    rig.act("review.note", &note(&project, "Hm")).unwrap();
    rig.act("pull.review", &review(&project, how)).unwrap();
    asked
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.starts_with("POST"))
        .cloned()
        .collect()
}

#[test]
fn gitlab_gets_all_notes_at_once() {
    let sent = sent(
        "gitlab",
        vec![
            ("GET /api/v4/projects/team%2Fapp/merge_requests/7/raw_diffs", CHANGE),
            (
                "GET /api/v4/projects/team%2Fapp/merge_requests/7 ",
                r#"{"iid": 7, "diff_refs": {"base_sha": "b", "start_sha": "s", "head_sha": "h"}}"#,
            ),
            (
                "POST /api/v4/projects/team%2Fapp/merge_requests/7/draft_notes/bulk_publish",
                "{}",
            ),
            (
                "POST /api/v4/projects/team%2Fapp/merge_requests/7/draft_notes ",
                r#"{"id": 1}"#,
            ),
        ]
        .leak(),
        "comment",
    );
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert!(sent[0].contains(r#""new_line":2"#) && sent[0].contains(r#""head_sha":"h""#));
    assert!(sent[1].contains("bulk_publish"));
}

#[test]
fn forgejo_and_anvil_get_the_notes_with_the_review() {
    let forgejo = sent(
        "gitea",
        vec![
            ("GET /api/v1/repos/team/app/pulls/7.diff", CHANGE),
            ("POST /api/v1/repos/team/app/pulls/7/reviews", "{}"),
        ]
        .leak(),
        "approve",
    );
    assert!(
        forgejo[0].contains(r#""new_position":2"#) && forgejo[0].contains("APPROVED"),
        "{forgejo:?}"
    );
    let pull = r#"{"number": 7, "title": "Fix", "state": "open", "head_branch": "fix", "base_branch": "main", "head_sha": "abc"}"#;
    let anvil = sent(
        "anvil",
        vec![
            (
                "GET /api/v1/repos/team%2Fapp/prs/7/diff",
                r#"{"diff": "diff --git a/a.txt b/a.txt\n@@ -1,2 +1,2 @@\n same\n-old\n+new\n"}"#,
            ),
            ("GET /api/v1/repos/team%2Fapp/prs/7 ", pull),
            ("POST /api/v1/repos/team%2Fapp/prs/7/comments", "{}"),
        ]
        .leak(),
        "comment",
    );
    assert!(anvil[0].contains("a.txt:2") && anvil[0].contains("Hm"), "{anvil:?}");
}
