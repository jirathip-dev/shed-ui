use crate::rig::{Rig, rig, rows};
use crate::sites::{Asked, at_site, merged, site, tags};
use serde_json::{Value, json};
use shed_ui_core::{Block, Page, Project};
use shed_ui_forge::publish::{Fresh, create};

type Known = Vec<(String, String)>;

fn known(all: &[(&str, &str)], front: &str) -> Known {
    let whole = |(at, said): &(&str, &str)| {
        let (method, rest) = at.split_once(' ').unwrap();
        (format!("{method} {front}{rest}"), (*said).to_owned())
    };
    all.iter().map(whole).collect()
}

fn open(rig: &Rig, kind: &str, answers: Known) -> (Project, Asked) {
    let answers: Vec<(&'static str, &'static str)> = answers
        .into_iter()
        .map(|(at, said)| (&*at.leak(), &*said.leak()))
        .collect();
    let (web, asked) = site(rig, answers.leak());
    (at_site(rig, kind, &web), asked)
}

fn change(page: &Page) -> (String, usize) {
    let found = page.blocks.iter().find_map(|b| match b {
        Block::Diff(patch) => Some((patch.text.clone(), patch.marks.len())),
        _ => None,
    });
    found.unwrap()
}

fn act(rig: &Rig, project: &Project, verb: &str, more: &[(&str, &str)]) -> Result<(), String> {
    let at = [("project", project.id.as_str()), ("number", "7")];
    let done = rig.act(verb, &[&at[..], more].concat());
    done.map(drop).map_err(|e| e.to_string())
}

fn names(page: &Page) -> Vec<&str> {
    page.actions.iter().map(|a| a.name.as_str()).collect()
}

fn worked(rig: &Rig, project: &Project, to: &str) {
    let note = [
        ("path", "a.txt"),
        ("old", ""),
        ("new", "1"),
        ("code", "new"),
        ("text", "Here"),
        ("how", "draft"),
    ];
    act(rig, project, "review.note", &note).unwrap();
    act(rig, project, "pull.review", &[("how", "approve"), ("text", "Good")]).unwrap();
    act(rig, project, "review.answer", &[("to", to), ("text", "Because")]).unwrap();
    merged(rig, project, &[("how", "squash")]);
    act(rig, project, "pull.close", &[]).unwrap();
}

fn within(body: &Value, part: &Value) -> bool {
    let part = part.as_object().unwrap();
    part.iter().all(|(key, value)| body.get(key) == Some(value))
}

fn has(asked: &Asked, parts: &[(&str, Value)]) {
    let asked = asked.lock().unwrap();
    assert!(asked.iter().all(|l| l.ends_with(" Bearer s3cret")), "{asked:?}");
    for (at, part) in parts {
        let sent = |line: &String| {
            let (head, body) = line.split_once(" {").unwrap_or((line, "}"));
            let body = format!("{{{}", body.trim_end_matches(" Bearer s3cret"));
            head.ends_with(at) && within(&serde_json::from_str(&body).unwrap_or_default(), part)
        };
        assert!(asked.iter().any(sent), "{at} {part}: {asked:#?}");
    }
}

const PATCH: &str = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1,1 +1,1 @@\n-old\n+new\n";

fn at_tanstack() -> Known {
    let row = r#"{"number": 7, "title": "Fix login", "state": "open", "draft": false, "author": "sam", "head": "fix",
        "createdAt": 1893456000000, "labels": ["bug"], "base": "main", "headSha": "abc", "mergeable": true, "body": "It broke"}"#;
    let patch = json!({"available": true, "patch": PATCH}).to_string();
    let list = format!(r#"{{"items": [{row}], "next": null}}"#);
    let answers = [
        ("GET /pulls?state=open", list.as_str()),
        ("GET /pulls/7/diff", &patch),
        (
            "GET /pulls/7/commits",
            r#"{"commits": [{"sha": "abc", "title": "Fix", "author": {"name": "Sam", "timestamp": 1893456000}}]}"#,
        ),
        (
            "GET /pulls/7/comments",
            r#"[{"id": 5, "path": "a.txt", "side": "new", "line": 1,
            "comments": [{"id": 5, "comment": "Why?", "author": "kim", "at": 1893456000000}]}]"#,
        ),
        ("GET /pulls/7 ", row),
        (
            "GET /check-runs?sha=abc",
            r#"[{"name": "test", "status": "completed", "conclusion": "failure"}]"#,
        ),
        (
            "GET /issues/7?cursor=two",
            r#"{"timeline": [{"id": 2, "comment": "Later", "author": "kim", "at": 1893456000000}], "next": null}"#,
        ),
        (
            "GET /issues/7 ",
            r#"{"timeline": [{"event": "head_updated", "at": 1}, {"id": 1, "comment": "Fine", "author": "kim",
            "at": 1893456000000, "review": "approved"}], "next": "two"}"#,
        ),
        ("POST /", "{}"),
        ("PUT /", "{}"),
        ("PATCH /", "{}"),
    ];
    known(&answers, "/api/v1/repos/team/app")
}

#[test]
fn a_pull_request_on_tanstack_source_is_read_and_worked_on() {
    let rig = rig();
    let (project, asked) = open(&rig, "tanstack", at_tanstack());
    let place = rows(&rig.page("pulls"))[0].place.clone().unwrap();
    let page = rig.page(&place);
    let seen = tags(&page);
    for tag in ["Approved", "1 failing"] {
        assert!(seen.iter().any(|t| t == tag), "{tag}: {seen:?}");
    }
    let said = format!("{:?}", page.blocks);
    assert!(["Later", "Fine", "bug"].iter().all(|w| said.contains(w)), "{said}");
    let merge = page.actions.iter().find(|a| a.name == "Merge").unwrap();
    assert!(merge.inputs.iter().all(|i| i.key != "delete"));
    assert_eq!(change(&rig.page(&format!("{place}/files"))), (PATCH.to_owned(), 1));
    worked(&rig, &project, "5");
    act(&rig, &project, "pull.ask", &[("names", "lee")]).unwrap();
    has(
        &asked,
        &[
            (
                "/pulls/7/reviews",
                json!({"body":"Good","comments":[{"body":"Here","commitId":"abc","line":1,"path":"a.txt","side":"new"}],"verdict":"approved"}),
            ),
            ("/pulls/7/comments", json!({"body":"Because","replyTo":5})),
            (
                "PUT /api/v1/repos/team/app/pulls/7/merge",
                json!({"merge_method":"squash"}),
            ),
            ("PATCH /api/v1/repos/team/app/pulls/7", json!({"state":"closed"})),
            ("/pulls/7/reviewers", json!({"add":["lee"]})),
        ],
    );
}

fn at_gitcafe() -> Known {
    let row = r#"{"number": 7, "title": "Fix login", "state": "open", "draft": false, "author": {"kind": "local", "handle": "sam"},
        "sourceBranch": "fix", "targetBranch": "main", "headOid": "abc", "createdAt": "2030-01-01T00:00:00Z",
        "updatedAt": "2030-01-01T00:00:00Z", "version": 4, "description": "It broke", "sourceRepo": null, "closedAt": null}"#;
    let whole = r#"{"items": [{"path": "a.txt", "status": "modified", "hunks": [{"oldStart": 1, "oldLines": 1, "newStart": 1,
        "newLines": 1, "lines": [{"origin": "-", "content": "old\n"}, {"origin": "+", "content": "new\n"}]}]}]}"#;
    let list = format!(r#"{{"items": [{row}], "next": null}}"#);
    let answers = [
        ("GET /pulls?state=open", list.as_str()),
        ("GET /pulls/7/status", r#"{"merge": {"conflicts": "none"}}"#),
        (
            "GET /pulls/7/reviewers?",
            r#"{"items": [{"id": "k", "actor": {"handle": "kim"}}]}"#,
        ),
        (
            "GET /pulls/7/reviewer-candidates",
            r#"{"items": [{"id": "l", "actor": {"login": "Lee"}}]}"#,
        ),
        ("GET /pulls/7/labels", r#"{"items": [{"id": "b", "name": "bug"}]}"#),
        (
            "GET /pulls/7/reviews",
            r#"{"items": [{"author": {"handle": "kim"}, "body": "Hm", "verdict": "request_changes",
            "dismissedAt": null, "createdAt": "2030-01-01T00:00:00Z"}]}"#,
        ),
        (
            "GET /pulls/7/comments",
            r#"{"items": [{"id": "c1", "threadId": "c1", "author": {"handle": "kim"}, "body": "Why?",
            "createdAt": "2030-01-01T00:00:00Z", "path": "a.txt", "line": 1, "side": "right"}]}"#,
        ),
        (
            "GET /pulls/7/commits",
            r#"{"items": [{"oid": "abc", "summary": "Fix", "time": 1893456000}]}"#,
        ),
        (
            "GET /pulls/7/changes?expectedVersion=4",
            r#"{"items": [{"path": "a.txt", "status": "modified"}]}"#,
        ),
        ("POST /pulls/7/diff-files", whole),
        ("GET /pulls/7 ", row),
        (
            "GET /commits/abc/checks",
            r#"{"items": [{"id": "1", "name": "test", "status": "queued", "conclusion": null}]}"#,
        ),
        ("GET /commit?ref=refs%2Fheads%2Fmain", r#"{"oid": "def"}"#),
        ("POST /", "{}"),
        ("PUT /", "{}"),
    ];
    known(&answers, "/api/repos/team/app")
}

#[test]
fn a_pull_request_on_gitcafe_is_read_and_worked_on() {
    let rig = rig();
    let (project, asked) = open(&rig, "gitcafe", at_gitcafe());
    let place = rows(&rig.page("pulls"))[0].place.clone().unwrap();
    let page = rig.page(&place);
    let seen = tags(&page);
    for tag in ["Changes requested", "1 running"] {
        assert!(seen.iter().any(|t| t == tag), "{tag}: {seen:?}");
    }
    assert!(format!("{:?}", page.blocks).contains("bug"));
    assert!(!names(&page).contains(&"Update branch"), "{:?}", names(&page));
    assert_eq!(change(&rig.page(&format!("{place}/files"))), (PATCH.to_owned(), 1));
    worked(&rig, &project, "c1");
    act(&rig, &project, "pull.ask", &[("names", "lee")]).unwrap();
    let nobody = act(&rig, &project, "pull.ask", &[("names", "nobody")]);
    assert!(nobody.unwrap_err().contains("nobody"));
    has(
        &asked,
        &[
            (
                "/pulls/7/reviews",
                json!({"body":"Good\n\n**`a.txt:1`**\n\nHere","commitOid":"abc","expectedVersion":4}),
            ),
            ("/pulls/7/comments/c1/replies", json!({"body":"Because"})),
            (
                "/pulls/7/merge",
                json!({"baseOid":"def","expectedVersion":4,"headOid":"abc"}),
            ),
            ("/pulls/7/close", json!({"expectedVersion":4})),
            ("/pulls/7/reviewers", json!({"actorIds":["l"],"expectedVersion":4})),
        ],
    );
}

#[test]
fn a_pull_request_on_cursor_origin_is_read_and_worked_on() {
    let rig = rig();
    let row = |more: &str| {
        format!(
            r#"{{"number": "7", "title": "Fix login", "state": "open", "author": {{"user": {{"handle": "sam"}}}},
            "head": {{"ref": "fix", "sha": "abc"}}, "base": {{"ref": "main"}}, "updatedAt": "2030-01-01T00:00:00Z",
            "webUrl": "https://cursor.com/codebase/team/app/pull/7", "additions": "4", "deletions": "2"{more}}}"#
        )
    };
    let above = row(r#", "stack": {"parentPullRequest": {"number": "6"}}"#);
    let list = format!(r#"{{"pullRequests": [{}]}}"#, row(""));
    let files = r#"{"files": [{"filename": "a.txt", "status": "modified", "patch": "@@ -1,1 +1,1 @@\n-old\n+new"}]}"#;
    let answers = [
        ("GET /pulls?state=open", list.as_str()),
        (
            "GET /pulls/7/reviews",
            r#"{"reviews": [{"author": {"app": {"displayName": "Bot"}}, "verdict": "approve", "submittedAt": "2030-01-01T00:00:00Z"}]}"#,
        ),
        (
            "GET /pulls/7/comments",
            r#"{"comments": [{"id": "1", "body": "Nice", "createdAt": "2030-01-01T00:00:00Z"},
            {"id": "2", "body": "Why?", "createdAt": "2030-01-01T00:00:00Z", "thread": {"id": "t1", "path": "a.txt", "side": "right", "endLine": "1"}}]}"#,
        ),
        (
            "GET /pulls/7/commits",
            r#"{"commits": [{"sha": "abc", "commit": {"message": "Fix\n\nMore"}}]}"#,
        ),
        ("GET /pulls/7/files", files),
        (
            "GET /commits/abc/check-runs",
            r#"{"checkRuns": [{"name": "test", "status": "completed", "conclusion": "success"}]}"#,
        ),
        ("GET /pulls/7 ", &above),
        ("GET /pulls/6 ", r#"{"number": "6", "state": "merged"}"#),
        ("POST /", "{}"),
        ("PATCH /", "{}"),
    ];
    let (project, asked) = open(&rig, "cursor", known(&answers, "/v1/origin/repos/team/app"));
    let place = rows(&rig.page("pulls"))[0].place.clone().unwrap();
    let page = rig.page(&place);
    let seen = tags(&page);
    for tag in ["Approved", "Checks pass"] {
        assert!(seen.iter().any(|t| t == tag), "{tag}: {seen:?}");
    }
    assert!(!names(&page).contains(&"Reviewers"), "{:?}", names(&page));
    assert_eq!(change(&rig.page(&format!("{place}/files"))), (PATCH.to_owned(), 1));
    worked(&rig, &project, "t1");
    has(
        &asked,
        &[
            (
                "/pulls/7/reviews",
                json!({"body":"Good","comments":[{"body":"Here","inline":{"endLine":1,"path":"a.txt","side":"right","startLine":1}}],"verdict":"approve"}),
            ),
            ("/pulls/7/comments", json!({"body":"Because","threadId":"t1"})),
            ("/pulls/7/merge", json!({"mergeMethod":"squash"})),
            ("PATCH /v1/origin/repos/team/app/pulls/7", json!({"state":"closed"})),
        ],
    );
}

#[test]
fn a_pull_request_above_an_open_one_is_not_merged_with_it() {
    let rig = rig();
    let answers = [
        (
            "GET /pulls/7 ",
            r#"{"number": "7", "state": "open", "stack": {"parentPullRequest": {"number": "6"}}}"#,
        ),
        ("GET /pulls/6 ", r#"{"number": "6", "state": "open"}"#),
        ("GET /pulls/7/", "{}"),
        ("POST /", "{}"),
    ];
    let (project, asked) = open(&rig, "cursor", known(&answers, "/v1/origin/repos/team/app"));
    let refused = act(&rig, &project, "pull.merge", &[("how", "squash")]);
    assert!(refused.unwrap_err().contains("Merge #6 first"));
    assert!(!asked.lock().unwrap().iter().any(|l| l.starts_with("POST")));
}

fn at_datacenter() -> Known {
    let row = r#"{"id": 7, "version": 3, "title": "Fix login", "state": "OPEN", "createdDate": 1893456000000, "updatedDate": 1893456000000,
        "author": {"user": {"name": "sam"}}, "reviewers": [{"user": {"name": "kim"}, "status": "NEEDS_WORK"}],
        "fromRef": {"id": "refs/heads/fix", "displayId": "fix", "latestCommit": "abc", "repository": {"id": 1, "slug": "app", "project": {"key": "TEAM"}}},
        "toRef": {"id": "refs/heads/main", "displayId": "main", "repository": {"id": 1}}, "links": {"self": [{"href": "https://x/7"}]}}"#;
    let list = format!(r#"{{"values": [{row}], "isLastPage": true}}"#);
    let happened = r#"{"values": [{"action": "COMMENTED", "comment": {"id": 5, "text": "Why?", "author": {"name": "kim"}, "createdDate": 1893456000000,
        "anchor": {"path": "a.txt", "line": 1, "fileType": "TO"}}}], "isLastPage": false, "nextPageStart": 100}"#;
    let later = r#"{"values": [{"action": "COMMENTED", "comment": {"id": 6, "text": "Later", "author": {"name": "kim"},
        "comments": [{"id": 8, "text": "A reply", "author": {"name": "sam"}}]}}], "isLastPage": true}"#;
    let patch = "diff --git src://a.txt dst://a.txt\n--- src://a.txt\n+++ dst://a.txt\n@@ -1,1 +1,1 @@\n-old\n+new\n";
    let answers = [
        ("GET /pull-requests?state=OPEN&order", list.as_str()),
        ("GET /pull-requests/7/activities?limit=100&start=100", later),
        ("GET /pull-requests/7/activities", happened),
        (
            "GET /pull-requests/7/commits",
            r#"{"values": [{"id": "abc", "message": "Fix"}]}"#,
        ),
        (
            "GET /pull-requests/7/diff-stats-summary/",
            r#"{"filesChanged": 1, "totalInsertions": 4, "totalDeletions": 2}"#,
        ),
        ("GET /pull-requests/7/diff?", patch),
        ("GET /pull-requests/7/merge", r#"{"conflicted": false}"#),
        ("GET /pull-requests/7 ", row),
        (
            "GET /settings/pull-requests",
            r#"{"mergeConfig": {"strategies": [{"id": "no-ff"}, {"id": "squash-ff-only"}]}}"#,
        ),
        ("POST /", "{}"),
        ("PUT /", "{}"),
    ];
    let mut all = known(&answers, "/rest/api/latest/projects/team/repos/app");
    let builds = r#"{"values": [{"key": "ci", "state": "FAILED"}]}"#;
    all.push(("GET /rest/build-status/latest/commits/abc".into(), builds.into()));
    all.push(("GET /rest/api/latest/application-properties".into(), "{}".into()));
    all.push((
        "GET /rest/api/latest/users".into(),
        r#"{"values": [{"name": "Me", "slug": "me-2"}]}"#.into(),
    ));
    all.push((
        "DELETE /rest/branch-utils/latest/projects/TEAM/repos/app/branches".into(),
        String::new(),
    ));
    all
}

#[test]
fn a_pull_request_on_a_bitbucket_server_is_read_and_worked_on() {
    let rig = rig();
    let (project, asked) = open(&rig, "datacenter", at_datacenter());
    let place = rows(&rig.page("pulls"))[0].place.clone().unwrap();
    let page = rig.page(&place);
    let seen = tags(&page);
    for tag in ["Changes requested", "1 failing"] {
        assert!(seen.iter().any(|t| t == tag), "{tag}: {seen:?}");
    }
    let said = format!("{:?}", page.blocks);
    assert!(["Later", "A reply", "+4"].iter().all(|w| said.contains(w)), "{said}");
    assert_eq!(change(&rig.page(&format!("{place}/files"))), (PATCH.to_owned(), 1));
    worked(&rig, &project, "5");
    merged(&rig, &project, &[("how", "merge"), ("delete", "true")]);
    let refused = act(&rig, &project, "pull.merge", &[("how", "rebase")]);
    assert!(refused.unwrap_err().contains("It allows: no-ff, squash-ff-only"));
    act(&rig, &project, "pull.ask", &[("names", "lee")]).unwrap();
    let anchor = json!({"path": "a.txt", "line": 1, "lineType": "ADDED", "fileType": "TO", "diffType": "EFFECTIVE"});
    has(
        &asked,
        &[
            ("/pull-requests/7/comments", json!({"text": "Here", "anchor": anchor})),
            (
                "/pull-requests/7/comments",
                json!({"text": "Because", "parent": {"id": 5}}),
            ),
            ("/pull-requests/7/participants/me-2", json!({"status": "APPROVED"})),
            (
                "/pull-requests/7/merge",
                json!({"strategyId": "squash-ff-only", "version": 3}),
            ),
            ("/pull-requests/7/decline", json!({"version": 3})),
            (
                "PUT /rest/api/latest/projects/team/repos/app/pull-requests/7",
                json!({"version": 3, "reviewers": [{"user": {"name": "kim"}}, {"user": {"name": "lee"}}]}),
            ),
            (
                "/repos/app/branches",
                json!({"name": "refs/heads/fix", "dryRun": false, "endPoint": "abc"}),
            ),
        ],
    );
}

#[test]
fn issues_are_worked_on_at_tanstack_source_and_read_at_gitcafe() {
    let rig = rig();
    let issue = r#"{"number": 7, "title": "Slow", "state": "open", "stateType": "open", "author": null, "createdAt": 1893456000000,
        "body": "Very", "description": "Very", "timeline": [], "next": null}"#;
    let answers = [
        ("GET /issues/7 ", issue),
        ("POST /issues", r#"{"number": 8}"#),
        ("PATCH /", "{}"),
    ];
    let (project, asked) = open(&rig, "tanstack", known(&answers, "/api/v1/repos/team/app"));
    let place = format!("issue/{}/7", project.id);
    assert_eq!(
        names(&rig.page(&place)),
        ["Start a thread", "Comment", "Edit", "Close", "Open on TanStack Source"]
    );
    act(&rig, &project, "issue.comment", &[("text", "Yes")]).unwrap();
    act(&rig, &project, "issue.close", &[]).unwrap();
    has(
        &asked,
        &[
            ("/issues/7/comments", json!({"body":"Yes"})),
            ("/issues/7", json!({"state":"closed"})),
        ],
    );
    let rig = crate::rig::rig();
    let answers = [
        ("GET /issues/7 ", issue),
        ("GET /issues/7/comments/", r#"{"items": [{"body": "Here too"}]}"#),
    ];
    let (project, _) = open(&rig, "gitcafe", known(&answers, "/api/repos/team/app"));
    let page = rig.page(&format!("issue/{}/7", project.id));
    assert_eq!(names(&page), ["Start a thread", "Open on GitCafe"]);
    assert!(format!("{:?}", page.blocks).contains("Here too"));
}

const MADE: &[(&str, &str)] = &[
    ("POST /api/v1/repos ", r#"{"cloneUrl": "https://x/@team/app.git"}"#),
    (
        "POST /api/orgs/team/repos ",
        r#"{"repoId": "r", "state": "complete", "owner": "team", "name": "app"}"#,
    ),
    (
        "POST /v1/origin/repos/team ",
        r#"{"cloneUrl": "https://x/team/app.git"}"#,
    ),
    ("PATCH /v1/origin/repos/team/app ", "{}"),
    (
        "POST /rest/api/latest/projects/team/repos ",
        r#"{"links": {"clone": [{"name": "http", "href": "https://x/scm/team/app.git"}, {"name": "ssh", "href": "ssh://git@x:7999/team/app.git"}]}}"#,
    ),
];

#[test]
fn the_newer_sites_make_a_repository_in_their_own_words() {
    let rig = rig();
    let (web, asked) = site(&rig, MADE);
    let make = |kind: &str, private: bool, ssh: bool| {
        let site = shed_ui_forge::Site {
            id: String::new(),
            kind: kind.to_owned(),
            web: web.clone(),
            remote: web.clone(),
            token: Some("s3cret".into()),
        };
        create(
            &site,
            &Fresh {
                name: "team/app",
                private,
                ssh,
            },
            "main",
        )
        .ok()
    };
    assert_eq!(
        make("tanstack", true, false).as_deref(),
        Some("https://x/@team/app.git")
    );
    assert_eq!(make("tanstack", true, true), None);
    assert_eq!(make("gitcafe", true, false), Some(format!("{web}/team/app.git")));
    let over_ssh = make("gitcafe", false, true).unwrap();
    assert!(
        over_ssh.starts_with("ssh@127.0.0.1") && over_ssh.ends_with(":team/app.git"),
        "{over_ssh}"
    );
    assert_eq!(make("cursor", true, false).as_deref(), Some("https://x/team/app.git"));
    assert_eq!(make("cursor", false, false), None);
    let server = |ssh| make("datacenter", true, ssh);
    assert_eq!(server(false).as_deref(), Some("https://x/scm/team/app.git"));
    assert_eq!(server(true).as_deref(), Some("ssh://git@x:7999/team/app.git"));
    has(
        &asked,
        &[
            ("PATCH /v1/origin/repos/team/app", json!({"visibility": "private"})),
            ("/api/orgs/team/repos", json!({"visibility": "public"})),
            ("/api/v1/repos", json!({"owner": "team"})),
        ],
    );
}
