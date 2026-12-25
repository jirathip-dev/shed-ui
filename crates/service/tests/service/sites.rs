use crate::rig::{Rig, rig, rows, until};
use shed_ui_core::{Block, Defaults, Page, PageCall, Project, ThreadCall, Tone};
use std::process::Command as Shell;
use std::sync::Arc;

pub const PULL: &str = r#"{"number": 7, "title": "Fix login", "state": "OPEN", "isDraft": false, "url": "https://github.com/o/r/pull/7",
    "author": {"login": "sam"}, "headRefName": "fix-login", "baseRefName": "main", "updatedAt": "2030-01-01T00:00:00Z",
    "reviewDecision": "APPROVED", "statusCheckRollup": [{"name": "test", "conclusion": "FAILURE", "detailsUrl": "https://ci"}],
    "additions": 3, "deletions": 1, "changedFiles": 1, "body": "It was broken", "mergeable": "MERGEABLE",
    "comments": [{"author": {"login": "kim"}, "body": "Nice", "createdAt": "2030-01-01T00:00:00Z"}], "reviews": [],
    "commits": [], "labels": [], "reviewRequests": [], "assignees": []}"#;

pub fn on_github(rig: &Rig) -> Project {
    let project = rig.project(true);
    let git = |args: &str| {
        let line = format!("cd '{}' && git {args}", project.path);
        assert!(Shell::new("sh").args(["-c", &line]).status().unwrap().success());
    };
    git("remote add origin https://github.com/o/r.git");
    git("branch fix-login");
    rig.gh(&format!(
        "case \"$2\" in list) echo '[{PULL}]';; view) echo '{PULL}';; diff) echo 'diff --git a/a b/a';; \
         checkout) git checkout -q fix-login;; esac"
    ));
    project
}

pub fn use_claude(rig: &Rig) {
    rig.session
        .call(ThreadCall::SetDefaults {
            defaults: Defaults {
                agent: Some("claude-acp".into()),
                ..Defaults::default()
            },
        })
        .unwrap();
}

#[test]
fn a_pull_request_is_listed_read_merged_and_worked_on_in_its_own_branch() {
    let rig = rig();
    let project = on_github(&rig);
    let list = rig.page("pulls");
    let place = rows(&list)[0].place.clone().unwrap();
    assert_eq!(place, format!("pull/{}/7", project.id));
    let page = rig.page(&place);
    assert_eq!(page.title, "Fix login");
    let follow = |rest: &str| rig.follow(&format!("https://github.com/{rest}"));
    assert_eq!(follow("o/r/pull/7/files#r1"), Some(format!("{place}/files")));
    assert_eq!(follow("o/r/issues/3"), Some(format!("issue/{}/3", project.id)));
    assert_eq!(follow("o/other/pull/7"), None);
    assert!(page.actions.iter().any(|a| a.act == "pull.merge"));
    let checks = rig.page(&format!("{place}/checks"));
    assert_eq!(
        (rows(&checks)[0].tone, rows(&checks)[0].link.as_deref()),
        (Tone::Bad, Some("https://ci"))
    );
    let at = [("project", project.id.as_str()), ("number", "7")];
    rig.act(
        "pull.merge",
        &[&at[..], &[("how", "rebase"), ("delete", "true")]].concat(),
    )
    .unwrap();
    assert!(
        rig.asked().contains("pr merge 7 --rebase --delete-branch"),
        "{}",
        rig.asked()
    );
    assert!(
        rig.act("pull.review", &[&at[..], &[("how", "comment")]].concat())
            .is_err()
    );
    assert!(
        rig.session
            .call(PageCall::Show {
                place: format!("pull/{}/--web", project.id)
            })
            .is_err()
    );
    use_claude(&rig);
    let started = rig.act("pull.thread", &[&at[..], &[("text", "Go")]].concat()).unwrap();
    let prompt = until("the prompt", || rig.prompts().first().cloned());
    assert!(prompt.contains("Fix login") && prompt.contains("Go"), "{prompt}");
    let thread = rig.session.store().thread(&started.thread.unwrap()).unwrap().clone();
    assert_eq!(thread.branch.as_deref(), Some("fix-login"));
    let head = Shell::new("git")
        .args(["branch", "--show-current"])
        .current_dir(&thread.cwd)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&head.stdout).trim(), "fix-login");
    assert!(
        rows(&rig.page(&place))
            .iter()
            .any(|r| r.thread.as_ref() == Some(&thread.id))
    );
}

pub type Asked = Arc<std::sync::Mutex<Vec<String>>>;

pub fn site(rig: &Rig, answers: &'static [(&'static str, &'static str)]) -> (String, Asked) {
    let asked = Asked::default();
    let log = Arc::clone(&asked);
    let answer = move |request: axum::extract::Request| {
        let log = Arc::clone(&log);
        async move {
            let (head, body) = request.into_parts();
            let body = axum::body::to_bytes(body, 1 << 20).await.unwrap();
            let auth = head.headers.get("authorization").map_or("", |a| a.to_str().unwrap());
            let line = format!("{} {} {}", head.method, head.uri, String::from_utf8_lossy(&body));
            let known = answers.iter().find(|(at, _)| line.starts_with(at));
            log.lock().unwrap().push(format!("{line} {auth}"));
            let (status, said) = known.map_or((axum::http::StatusCode::NOT_FOUND, ""), |(_, said)| {
                (axum::http::StatusCode::OK, said)
            });
            (status, [("x-ausername", "Me")], said)
        }
    };
    let _inside = rig.runtime.enter();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let web = format!("http://{}", listener.local_addr().unwrap());
    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
    let app = axum::Router::new().fallback(answer);
    rig.runtime
        .spawn(async move { axum::serve(listener, app).await.unwrap() });
    (web, asked)
}

pub fn at_site(rig: &Rig, kind: &str, web: &str) -> Project {
    let project = rig.project(true);
    let line = format!("cd '{}' && git remote add origin forge:git/team/app.git", project.path);
    assert!(Shell::new("sh").args(["-c", &line]).status().unwrap().success());
    let site = [
        ("kind", kind),
        ("web", web),
        ("remote", "forge:git"),
        ("token", "s3cret"),
    ];
    rig.act("site.save", &site).unwrap();
    project
}

pub fn merged(rig: &Rig, project: &Project, more: &[(&str, &str)]) {
    let at = [("project", project.id.as_str()), ("number", "7")];
    rig.act("pull.merge", &[&at[..], more].concat()).unwrap();
}

pub fn tags(page: &Page) -> Vec<String> {
    let rows = rows(page);
    rows.iter()
        .flat_map(|r| r.tags.iter().map(|t| t.text.clone()))
        .collect()
}

#[test]
fn a_gitlab_merge_request_reads_and_merges_like_any_other() {
    let rig = rig();
    let mr = r#"{"iid": 7, "title": "Draft: Fix login", "description": "It broke", "state": "opened", "source_branch": "fix",
        "target_branch": "main", "author": {"username": "sam"}, "web_url": "https://x/7", "changes_count": "2",
        "updated_at": "2030-01-01T00:00:00Z", "head_pipeline": {"id": 3}, "has_conflicts": true}"#;
    let list = format!("[{mr}]").leak();
    let answers: &[(&str, &str)] = &[
        ("GET /api/v4/projects/team%2Fapp/merge_requests?", list),
        (
            "GET /api/v4/projects/team%2Fapp/merge_requests/7/approvals",
            r#"{"approved_by": [{"user": {"username": "kim"}}]}"#,
        ),
        (
            "GET /api/v4/projects/team%2Fapp/merge_requests/7/notes",
            r#"[{"system": true, "body": "moved"}, {"body": "Nice", "author": {"username": "kim"}}]"#,
        ),
        ("GET /api/v4/projects/team%2Fapp/merge_requests/7/commits", "[]"),
        ("GET /api/v4/projects/team%2Fapp/merge_requests/7 ", mr),
        (
            "GET /api/v4/projects/team%2Fapp/pipelines/3/jobs",
            r#"[{"name": "test", "status": "failed"}]"#,
        ),
        ("PUT /api/v4/projects/team%2Fapp/merge_requests/7", "{}"),
    ];
    let (web, asked) = site(&rig, answers.to_vec().leak());
    let project = at_site(&rig, "gitlab", &web);
    let place = rows(&rig.page("pulls"))[0].place.clone().unwrap();
    assert_eq!(place, format!("pull/{}/7", project.id));
    let page = rig.page(&place);
    let seen = tags(&page);
    for tag in ["Approved", "1 failing", "Conflicts"] {
        assert!(seen.iter().any(|t| t == tag), "{tag}: {seen:?}");
    }
    assert!(
        page.blocks
            .iter()
            .all(|b| !matches!(b, Block::Markdown { text } if text == "moved"))
    );
    merged(&rig, &project, &[("how", "squash"), ("delete", "true")]);
    let asked = asked.lock().unwrap().join("\n");
    assert!(
        asked.contains("/merge_requests/7/merge {") && asked.contains(r#""squash":true"#),
        "{asked}"
    );
    assert!(asked.lines().all(|l| l.ends_with("Bearer s3cret")), "{asked}");
    let settings = format!("{:?}", rig.page("source"));
    assert!(settings.contains("with a token") && !settings.contains("s3cret"));
}

#[test]
fn a_forgejo_pull_request_shows_who_asked_for_changes() {
    let rig = rig();
    let pull = r#"{"number": 7, "title": "Fix login", "body": "", "state": "open", "head": {"ref": "fix", "sha": "abc"},
        "base": {"ref": "main"}, "user": {"login": "sam"}, "additions": 3, "deletions": 1, "changed_files": 1}"#;
    let answers: Vec<(&str, &str)> = vec![
        (
            "GET /api/v1/repos/team/app/pulls?state=open",
            format!("[{pull}]").leak(),
        ),
        (
            "GET /api/v1/repos/team/app/pulls/7/reviews",
            r#"[{"state": "REQUEST_CHANGES", "body": "No", "user": {"login": "kim"}}]"#,
        ),
        ("GET /api/v1/repos/team/app/pulls/7/commits", "[]"),
        ("GET /api/v1/repos/team/app/pulls/7 ", pull),
        ("GET /api/v1/repos/team/app/issues/7/comments", "[]"),
        (
            "GET /api/v1/repos/team/app/commits/abc/status",
            r#"{"statuses": [{"context": "ci", "status": "pending"}]}"#,
        ),
        ("POST /api/v1/repos/team/app/pulls/7/merge", ""),
    ];
    let (web, asked) = site(&rig, answers.leak());
    let project = at_site(&rig, "gitea", &web);
    let place = rows(&rig.page("pulls"))[0].place.clone().unwrap();
    let seen = tags(&rig.page(&place));
    assert!(
        seen.iter().any(|t| t == "Changes requested") && seen.iter().any(|t| t == "1 running"),
        "{seen:?}"
    );
    merged(&rig, &project, &[("how", "rebase")]);
    assert!(asked.lock().unwrap().iter().any(|l| l.contains(r#""Do":"rebase""#)));
}

#[test]
fn an_anvil_pull_request_offers_only_what_anvil_can_do() {
    let rig = rig();
    let pull = r#"{"number": 7, "title": "Fix login", "body": "Why", "state": "open", "head_branch": "fix",
        "base_branch": "staging", "head_sha": "abc", "updated_at": 1798097208, "labels": ["bug"]}"#;
    let answers: Vec<(&str, &str)> = vec![
        ("GET /api/v1/repos/team%2Fapp/prs?open=true", format!("[{pull}]").leak()),
        (
            "GET /api/v1/repos/team%2Fapp/prs/7/comments",
            r#"[{"author": "kim", "body": "Nice", "created_at": 1798097208}]"#,
        ),
        ("GET /api/v1/repos/team%2Fapp/prs/7 ", pull),
        (
            "GET /api/v1/repos/team%2Fapp/checks/abc",
            r#"[{"name": "gates", "state": "success"}]"#,
        ),
        (
            "GET /api/v1/repos/team%2Fapp/compare/staging...abc",
            r#"{"commits": [], "files": [{}], "stats": {"additions": 4, "deletions": 2}}"#,
        ),
        ("POST /api/v1/repos/team%2Fapp/prs/7/merge", "{}"),
        (
            "GET /api/v1/repos/team%2Fapp/issues?open=true",
            r#"[{"number": 2, "title": "Slow", "state": "open"}]"#,
        ),
    ];
    let (web, asked) = site(&rig, answers.leak());
    let project = at_site(&rig, "anvil", &web);
    let place = rows(&rig.page("pulls"))[0].place.clone().unwrap();
    let page = rig.page(&place);
    let names: Vec<&str> = page.actions.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["Start a thread", "Merge", "Edit", "Comment", "Open on Anvil"]);
    assert!(tags(&page).iter().any(|t| t == "Checks pass"));
    merged(&rig, &project, &[]);
    assert!(
        asked
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.contains(r#"/merge {"actor":"shed-ui"}"#))
    );
    assert_eq!(rows(&rig.page("issues"))[0].title, "Slow");
    let plain = [("kind", "gitlab"), ("web", "http://git.example.com"), ("token", "x")];
    assert!(rig.act("site.save", &plain).is_err());
}
