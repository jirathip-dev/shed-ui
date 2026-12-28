use crate::own::Agent;
use crate::rig::{Rig, rig, rows};
use crate::sites::{at_site, on_github, site};
use serde_json::{Value, json};
use shed_ui_core::{Page, Project};

const HEAD: &str = "aaa111";

fn pull(more: &Value) -> Value {
    let own = json!({"headRefOid": HEAD, "commits": [{"oid": HEAD}], "reviewRequests": [{"login": "kim"}],
                     "isCrossRepository": true});
    let known: Value = serde_json::from_str(crate::sites::PULL).unwrap();
    crate::rig::merge(crate::rig::merge(known, &own), more)
}

fn github(rig: &Rig, more: &Value) {
    let merged = json!({"data": {"repository": {"pullRequest": {"title": "Fix login (#7)",
        "body": "Why\n\nCo-authored-by: Claude <noreply@example.com>\nCo-authored-by: Kim <kim@example.com>"}}}});
    rig.gh(&format!(
        "case \"$*\" in *graphql*) cat <<'X'\n{merged}\nX\n;; *status=action_required*) echo '{{\"workflow_runs\": [{{\"id\": 5}}]}}';; \
         'pr view'*) cat <<'X'\n{}\nX\n;; 'pr revert'*) echo https://github.com/o/r/pull/8;; \
         'pr diff'*) echo 'diff --git a/a b/a';; 'api --paginate'*) echo '[]';; esac",
        pull(more)
    ));
}

fn act(rig: &Rig, project: &Project, verb: &str, more: &[(&str, &str)]) -> Result<shed_ui_core::Outcome, String> {
    let at = [("project", project.id.as_str()), ("number", "7")];
    rig.act(verb, &[&at[..], more].concat()).map_err(|e| e.to_string())
}

pub fn given(page: &Page, act: &str, key: &str) -> String {
    let found = page.actions.iter().find(|a| a.act == act).unwrap();
    found.args.iter().find(|a| a.key == key).unwrap().value.clone()
}

#[test]
fn a_pull_request_that_got_new_commits_is_not_merged_before_they_were_loaded() {
    let rig = rig();
    let project = on_github(&rig);
    let place = format!("pull/{}/7", project.id);
    github(&rig, &json!({}));
    let head = given(&rig.page(&place), "pull.merge", "head");
    assert_eq!(head, HEAD);
    github(
        &rig,
        &json!({"headRefOid": "bbb222", "commits": [{"oid": HEAD}, {"oid": "bbb222"}]}),
    );
    let page = rig.page(&place);
    assert!(rows(&page)[0].title.starts_with("A new commit was pushed"));
    assert_eq!(given(&page, "pull.merge", "head"), HEAD);
    for verb in ["pull.merge", "pull.review"] {
        let refused = act(&rig, &project, verb, &[("head", HEAD), ("how", "approve")]);
        assert!(refused.unwrap_err().contains("New commits were pushed"), "{verb}");
    }
    assert!(!rig.asked().contains("pr merge"));
    act(&rig, &project, "review.look", &[]).unwrap();
    let page = rig.page(&place);
    assert!(!rows(&page)[0].title.contains("commit"));
    rig.act("site.bare", &[("on", "true")]).unwrap();
    let head = given(&page, "pull.merge", "head");
    act(&rig, &project, "pull.merge", &[("head", &head), ("how", "squash")]).unwrap();
    let wanted =
        "pr merge 7 --squash --match-head-commit bbb222 --subject Fix login (#7) --body Why\n\nCo-authored-by: Kim";
    assert!(rig.asked().contains(wanted), "{}", rig.asked());
}

#[test]
fn a_review_is_for_the_commit_that_was_looked_at() {
    let rig = rig();
    let project = on_github(&rig);
    let push = rig.dir.path().join("push");
    let script = |pushes: &str| {
        let (one, two) = (pull(&json!({})), pull(&json!({"headRefOid": "bbb222"})));
        let push = push.display();
        rig.gh(&format!(
            "case \"$*\" in 'pr view'*) if [ -e '{push}' ]; then cat <<'X'\n{two}\nX\nelse cat <<'X'\n{one}\nX\nfi;; \
             'pr diff'*) {pushes} echo 'diff --git a/a b/a';; 'api --paginate'*) echo '[]';; esac"
        ));
    };
    let approve = || act(&rig, &project, "pull.review", &[("head", HEAD), ("how", "approve")]);
    script(&format!("touch '{}';", push.display()));
    assert!(approve().unwrap_err().contains("New commits were pushed"));
    assert!(!rig.asked().contains("pulls/7/reviews"));
    std::fs::remove_file(&push).unwrap();
    script("");
    approve().unwrap();
    let wanted = format!("pulls/7/reviews -f event=APPROVE -f body= -f commit_id={HEAD}");
    assert!(rig.asked().contains(&wanted), "{}", rig.asked());
}

#[test]
fn a_pull_request_is_edited_given_reviewers_and_taken_back() {
    let rig = rig();
    let project = on_github(&rig);
    github(&rig, &json!({}));
    let page = rig.page(&format!("pull/{}/7", project.id));
    let was = given(&page, "pull.edit", "was");
    let edit = |title: &str, text: &str| {
        let more = [("was", was.as_str()), ("title", title), ("text", text)];
        act(&rig, &project, "pull.edit", &more)
    };
    edit("Fix sign-in", "It was broken").unwrap();
    assert!(
        rig.asked().contains("pulls/7 -f title=Fix sign-in\n"),
        "{}",
        rig.asked()
    );
    edit("Fix sign-in", "Now it works").unwrap();
    assert!(
        rig.asked()
            .contains("pulls/7 -f title=Fix sign-in -f body=Now it works")
    );
    act(&rig, &project, "pull.ask", &[("names", "@sam, lee")]).unwrap();
    for sent in [
        "POST repos/{owner}/{repo}/pulls/7/requested_reviewers -f reviewers[]=sam -f reviewers[]=lee",
        "DELETE repos/{owner}/{repo}/pulls/7/requested_reviewers -f reviewers[]=kim",
    ] {
        assert!(rig.asked().contains(sent), "{sent}: {}", rig.asked());
    }
    act(&rig, &project, "pull.allow", &[]).unwrap();
    assert!(rig.asked().contains("actions/runs/5/approve"));
    github(&rig, &json!({"body": "Changed by Kim", "state": "MERGED"}));
    assert!(edit("Mine", "Mine").unwrap_err().contains("meanwhile"));
    let page = rig.page(&format!("pull/{}/7", project.id));
    assert!(page.actions.iter().any(|a| a.act == "pull.revert"));
    let made = act(&rig, &project, "pull.revert", &[]).unwrap();
    assert_eq!(made.place, Some(format!("pull/{}/8", project.id)));
}

fn sent(kind: &str, answers: &[(&str, &str)]) -> String {
    let rig = rig();
    let answers: Vec<(&'static str, &'static str)> = answers
        .iter()
        .map(|(at, said)| (&*(*at).to_owned().leak(), &*(*said).to_owned().leak()))
        .collect();
    let (web, asked) = site(&rig, answers.leak());
    let project = at_site(&rig, kind, &web);
    let page = rig.page(&format!("pull/{}/7", project.id));
    let was = given(&page, "pull.edit", "was");
    let more = [("was", was.as_str()), ("title", "New"), ("text", "Text")];
    act(&rig, &project, "pull.edit", &more).unwrap();
    if page.actions.iter().any(|a| a.act == "pull.ask") {
        act(&rig, &project, "pull.ask", &[("names", "lee")]).unwrap();
    }
    let head = given(&page, "pull.merge", "head");
    act(&rig, &project, "pull.merge", &[("head", &head), ("how", "squash")]).unwrap();
    let asked = asked.lock().unwrap();
    let writes = asked.iter().filter(|l| !l.starts_with("GET"));
    writes.cloned().collect::<Vec<_>>().join("\n")
}

fn has(sent: &str, parts: &[&str]) {
    for part in parts {
        assert!(sent.contains(part), "{part}: {sent}");
    }
}

#[test]
fn gitlab_and_forgejo_are_edited_and_asked_the_same_way() {
    let at = "/api/v4/projects/team%2Fapp/merge_requests/7";
    let mr = r#"{"iid": 7, "title": "Fix", "description": "", "state": "opened", "sha": "abc",
        "reviewers": [{"id": 3, "username": "kim"}]}"#;
    let gitlab = sent(
        "gitlab",
        &[
            (&format!("GET {at}/notes"), "[]"),
            (&format!("GET {at}/commits"), "[]"),
            (&format!("GET {at} "), mr),
            ("GET /api/v4/users?username=lee", r#"[{"id": 4}]"#),
            (&format!("PUT {at}"), "{}"),
        ],
    );
    has(
        &gitlab,
        &[r#""description":"Text""#, r#""reviewer_ids":[4]"#, r#""sha":"abc""#],
    );
    let at = "/api/v1/repos/team/app";
    let pull = r#"{"number": 7, "title": "Fix", "body": "", "state": "open", "head": {"ref": "fix", "sha": "abc"},
        "base": {"ref": "main"}, "requested_reviewers": [{"login": "kim"}]}"#;
    let forgejo = sent(
        "gitea",
        &[
            (&format!("GET {at}/pulls/7/"), "[]"),
            (&format!("GET {at}/pulls/7 "), pull),
            (&format!("GET {at}/issues/7/comments"), "[]"),
            (&format!("PATCH {at}/pulls/7 "), "{}"),
            (&format!("POST {at}/pulls/7/"), "{}"),
            (&format!("DELETE {at}/pulls/7/"), ""),
        ],
    );
    has(
        &forgejo,
        &[
            r#""body":"Text""#,
            r#"requested_reviewers {"reviewers":["lee"]}"#,
            r#"requested_reviewers {"reviewers":["kim"]}"#,
            r#""head_commit_id":"abc""#,
        ],
    );
}

#[test]
fn bitbucket_and_anvil_are_edited_as_far_as_they_go() {
    let at = "/2.0/repositories/team/app/pullrequests/7";
    let pull = r#"{"id": 7, "title": "Fix", "state": "OPEN", "source": {"branch": {"name": "fix"}, "commit": {"hash": "abc"}},
        "destination": {"branch": {"name": "main"}}, "reviewers": [{"nickname": "kim", "uuid": "{k}"}]}"#;
    let bitbucket = sent(
        "bitbucket",
        &[
            (&format!("GET {at}/"), r#"{"values": []}"#),
            (&format!("GET {at} "), pull),
            (
                "GET /2.0/workspaces/team/members",
                r#"{"values": [{"user": {"nickname": "Lee", "uuid": "{l}"}}]}"#,
            ),
            (&format!("PUT {at}"), "{}"),
            (&format!("POST {at}/merge"), "{}"),
        ],
    );
    has(
        &bitbucket,
        &[r#""description":"Text""#, r#""reviewers":[{"uuid":"{l}"}]"#, "/merge"],
    );
    let at = "/api/v1/repos/team%2Fapp/prs/7";
    let pull = r#"{"number": 7, "title": "Fix", "body": "", "state": "open", "head_branch": "fix", "base_branch": "staging",
        "head_sha": "abc"}"#;
    let anvil = sent(
        "anvil",
        &[
            (&format!("GET {at}/comments"), "[]"),
            (&format!("GET {at} "), pull),
            (&format!("PATCH {at} "), "{}"),
            (&format!("POST {at}/merge"), "{}"),
        ],
    );
    has(&anvil, &["PATCH", r#""title":"New""#, r#""actor":"shed-ui""#, "/merge"]);
}

#[test]
fn an_agent_reads_and_edits_a_pull_request_and_merges_only_what_it_read() {
    let rig = rig();
    let project = on_github(&rig);
    github(&rig, &json!({}));
    let id = rig.start(&project, false).id;
    let agent = Agent::of(&rig, &id);
    let (good, why) = agent.call("pull_read", &json!({}));
    assert!(!good && why.contains("Say which"), "{why}");
    let (good, read) = agent.call("pull_read", &json!({"pull": "https://github.com/o/r/pull/7"}));
    assert!(good && read.contains("Head: aaa111") && read.contains("Nice"), "{read}");
    assert!(
        read.contains("Check test: failure") && read.contains("Waits for: kim"),
        "{read}"
    );
    let change = agent.call("pull_read", &json!({"pull": "7", "change": true}));
    assert!(change.1.starts_with("diff --git"), "{}", change.1);
    let other = agent.call("pull_read", &json!({"pull": "https://github.com/x/y/pull/7"}));
    assert!(!other.0 && other.1.contains("no project here"), "{}", other.1);
    let edit = json!({"pull": "7", "body": "New text", "reviewers": ["lee"], "state": "ready"});
    let (good, said) = agent.call("pull_edit", &edit);
    assert!(
        good && said == "Changed the text and the reviewers and the state of #7",
        "{said}"
    );
    assert!(rig.asked().contains("-f title=Fix login -f body=New text"));
    let (good, why) = agent.call("pull_merge", &json!({"pull": "7", "head": "old"}));
    assert!(!good && why.contains("New commits"), "{why}");
    assert!(agent.call("pull_merge", &json!({"pull": "7", "head": HEAD})).0);
    assert!(rig.asked().contains("pr merge 7 --squash --match-head-commit aaa111"));
    let (good, why) = agent.call("pull_open", &json!({"title": "Mine"}));
    assert!(!good && why.contains("Make a branch"), "{why}");
}

#[test]
fn an_issue_is_edited_without_touching_a_text_that_stayed() {
    let rig = rig();
    let project = on_github(&rig);
    let issue = r#"{"number": 3, "title": "Slow", "state": "OPEN", "body": "It is", "comments": []}"#;
    rig.gh(&format!("case \"$*\" in 'issue view'*) echo '{issue}';; esac"));
    let page = rig.page(&format!("issue/{}/3", project.id));
    let was = given(&page, "issue.edit", "was");
    let edit = |text: &str| {
        let at = [("project", project.id.as_str()), ("number", "3"), ("was", was.as_str())];
        rig.act(
            "issue.edit",
            &[&at[..], &[("title", "Slower"), ("text", text)]].concat(),
        )
        .unwrap()
    };
    edit("It is");
    assert!(rig.asked().contains("issues/3 -f title=Slower\n"), "{}", rig.asked());
    edit("");
    assert!(
        rig.asked().contains("issues/3 -f title=Slower -f body=\n"),
        "{}",
        rig.asked()
    );
}
