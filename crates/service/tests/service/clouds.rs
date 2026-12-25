use crate::rig::{rig, rows};
use crate::sites::{at_site, merged, site, tags};
use shed_ui_core::Project;
use std::path::Path;
use std::process::Command as Shell;

#[test]
fn a_bitbucket_pull_request_shows_its_reviews_and_files() {
    let rig = rig();
    let pull = r#"{"id": 7, "title": "Fix login", "description": "", "state": "OPEN", "draft": false,
        "source": {"branch": {"name": "fix"}}, "destination": {"branch": {"name": "main"}}, "author": {"nickname": "sam"},
        "participants": [{"user": {"nickname": "kim"}, "approved": true, "state": "approved"}]}"#;
    let at = "GET /2.0/repositories/team/app/pullrequests";
    let known = |rest: &str, said: &str| (format!("{at}{rest}"), said.to_owned());
    let answers = [
        known(
            "?pagelen=50&sort=-updated_on&state=OPEN",
            &format!(r#"{{"values": [{pull}]}}"#),
        ),
        known("/7/statuses", r#"{"values": [{"name": "ci", "state": "FAILED"}]}"#),
        known("/7/diffstat", r#"{"values": [{"lines_added": 4, "lines_removed": 2}]}"#),
        known(
            "/7/comments",
            r#"{"values": [{"id": 1, "content": {"raw": "Nice"}, "user": {"nickname": "kim"}},
            {"id": 2, "content": {"raw": "Here"}, "inline": {"path": "a.txt", "to": 3}}]}"#,
        ),
        known("/7/commits", r#"{"values": []}"#),
        known("/7/diff ", "diff --git a/a.txt b/a.txt"),
        known("/7 ", pull),
        ("POST /2.0/repositories/team/app/pullrequests/7/".into(), "{}".into()),
    ];
    let answers = answers.map(|(at, said)| (&*at.leak(), &*said.leak()));
    let (web, asked) = site(&rig, answers.to_vec().leak());
    let project = at_site(&rig, "bitbucket", &web);
    let place = rows(&rig.page("pulls"))[0].place.clone().unwrap();
    let page = rig.page(&place);
    let seen = tags(&page);
    for tag in ["Approved", "1 failing"] {
        assert!(seen.iter().any(|t| t == tag), "{tag}: {seen:?}");
    }
    let names: Vec<&str> = page.actions.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Start a thread",
            "Review",
            "Merge",
            "Reviewers",
            "Close",
            "Edit",
            "Comment",
            "Open on Bitbucket"
        ]
    );
    assert!(page.actions[2].inputs.iter().all(|i| i.key != "auto"));
    let review = [
        ("project", project.id.as_str()),
        ("number", "7"),
        ("how", "request-changes"),
        ("text", "No"),
    ];
    rig.act("pull.review", &review).unwrap();
    merged(&rig, &project, &[("how", "rebase"), ("delete", "true")]);
    let asked = asked.lock().unwrap().join("\n");
    assert!(asked.contains("/7/request-changes ") && asked.contains(r#"/7/comments {"content":{"raw":"No"}}"#));
    assert!(asked.contains(r#""merge_strategy":"rebase_fast_forward""#), "{asked}");
    assert!(asked.lines().all(|l| l.ends_with("Bearer s3cret")), "{asked}");
}

fn branched(project: &Project) -> [String; 2] {
    let git = |args: &[&str]| {
        let out = Shell::new("git")
            .args(args)
            .current_dir(&project.path)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let base = git(&["rev-parse", "HEAD"]);
    git(&["checkout", "-qb", "fix"]);
    git(&["commit", "-qm", "two", "--allow-empty"]);
    std::fs::write(Path::new(&project.path).join("b.txt"), "two\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "three"]);
    let head = git(&["rev-parse", "HEAD"]);
    git(&["checkout", "-q", "main"]);
    git(&[
        "remote",
        "add",
        "origin",
        "git@ssh.dev.azure.com:v3/team/Web%20App/site",
    ]);
    [base, head]
}

fn answers([base, head]: &[String; 2]) -> &'static [(&'static str, &'static str)] {
    let pull = format!(
        r#"{{"pullRequestId": 7, "title": "Fix login", "status": "active", "sourceRefName": "refs/heads/fix",
        "targetRefName": "refs/heads/main", "mergeStatus": "conflicts", "createdBy": {{"displayName": "Sam"}},
        "reviewers": [{{"displayName": "Kim", "vote": -5}}], "repository": {{"project": {{"id": "p1"}}}},
        "lastMergeSourceCommit": {{"commitId": "{head}"}}, "lastMergeTargetCommit": {{"commitId": "{base}"}}}}"#
    );
    let at = "GET /team/Web%20App/_apis";
    let one =
        r#"{"id": 12, "fields": {"System.Title": "Slow", "System.State": "Active", "System.WorkItemType": "Bug"}}"#;
    let known = |rest: &str, said: &str| (format!("{at}{rest}"), said.to_owned());
    let answers = [
        known(
            "/git/repositories/site/pullrequests?$top=50&searchCriteria.status=active",
            &format!(r#"{{"value": [{pull}]}}"#),
        ),
        known("/git/repositories/site/pullRequests/7?", &pull),
        known(
            "/git/repositories/site/pullRequests/7/threads",
            r#"{"value": [{"id": 1, "comments": [
            {"content": "Nice", "author": {"displayName": "Kim"}}, {"content": "moved", "commentType": "system"}]}]}"#,
        ),
        known("/git/repositories/site/pullRequests/7/commits", r#"{"value": []}"#),
        known(
            "/policy/evaluations?artifactId=vstfs%3A%2F%2F%2FCodeReview%2FCodeReviewId%2Fp1%2F7",
            r#"{"value": [{"status": "running", "configuration": {"isBlocking": true, "type": {"displayName": "Build"}}}]}"#,
        ),
        known("/wit/workitems?ids=12", &format!(r#"{{"value": [{one}]}}"#)),
        known("/wit/workitems/12", one),
        known(
            "/wit/workitemtypes/Bug/states",
            r#"{"value": [{"name": "New", "category": "Proposed"}, {"name": "Closed", "category": "Completed"}]}"#,
        ),
        (
            "POST /team/Web%20App/_apis/wit/wiql".into(),
            r#"{"workItems": [{"id": 12}]}"#.into(),
        ),
        ("PATCH /team/Web%20App/_apis/".into(), "{}".into()),
    ];
    Vec::from(answers.map(|(at, said)| (&*at.leak(), &*said.leak()))).leak()
}

#[test]
fn azure_devops_shows_pull_requests_policies_and_work_items() {
    let rig = rig();
    let project = rig.project(true);
    let ends = branched(&project);
    let answers = answers(&ends);
    let (web, asked) = site(&rig, answers);
    let save = [
        ("kind", "azure"),
        ("web", web.as_str()),
        ("remote", "https://dev.azure.com"),
        ("token", "s3cret"),
    ];
    rig.act("site.save", &save).unwrap();
    let place = rows(&rig.page("pulls"))[0].place.clone().unwrap();
    let seen = tags(&rig.page(&place));
    for tag in ["Changes requested", "1 running", "Conflicts"] {
        assert!(seen.iter().any(|t| t == tag), "{tag}: {seen:?}");
    }
    let files = format!("{:?}", rig.page(&format!("{place}/files")));
    assert!(files.contains("b.txt") && !files.contains("a.txt"), "{files}");
    merged(&rig, &project, &[("how", "squash")]);
    let issues = rig.page("issues");
    assert_eq!(
        (rows(&issues)[0].title.as_str(), rows(&issues)[0].tags[0].text.as_str()),
        ("Slow", "Bug")
    );
    rig.act("issue.close", &[("project", project.id.as_str()), ("number", "12")])
        .unwrap();
    let asked = asked.lock().unwrap().join("\n");
    assert!(
        asked.contains(r#""status":"completed""#) && asked.contains(&format!(r#""commitId":"{}""#, ends[1])),
        "{asked}"
    );
    assert!(asked.contains(r#""value":"Closed""#), "{asked}");
    assert!(asked.lines().all(|l| l.ends_with("Basic OnMzY3JldA==")), "{asked}");
}
