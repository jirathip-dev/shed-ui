use crate::own::Agent;
use crate::rig::{Rig, rig, rows};
use crate::sites::{site, tags};
use serde_json::json;
use shed_ui_core::Project;

type Answers = &'static [(&'static str, &'static str)];

const ISSUE: &str = r#""identifier": "ENG-12", "title": "Slow login", "url": "https://linear.app/acme/issue/ENG-12",
    "createdAt": "2030-01-01T00:00:00Z", "updatedAt": "2030-01-02T00:00:00Z", "creator": {"displayName": "sam"},
    "state": {"id": "s1", "name": "Todo", "type": "unstarted"}, "labels": {"nodes": [{"name": "Bug"}]}"#;

fn linear() -> Answers {
    let one = format!(
        r#"{{"data": {{"issue": {{{ISSUE}, "id": "i12", "description": "It takes a minute",
        "team": {{"states": {{"nodes": [{{"id": "s3", "name": "Done", "position": 3}}, {{"id": "s1", "name": "Todo", "position": 1}},
        {{"id": "s2", "name": "Doing", "position": 2}}]}}}},
        "comments": {{"nodes": [{{"body": "Same here", "createdAt": "2030-01-01T10:00:00Z", "user": {{"displayName": "kim"}}}}]}}}}}}}}"#
    );
    let list = format!(r#"{{"data": {{"issues": {{"nodes": [{{{ISSUE}}}]}}}}}}"#);
    let known = |query: &str, said: &str| (format!(r#"POST /graphql {{"query":"{query}"#), said.to_owned());
    let done = |name: &str, more: &str| format!(r#"{{"data": {{"{name}": {{"success": true{more}}}}}}}"#);
    let all = [
        known("query { org", r#"{"data": {"organization": {"urlKey": "acme"}}}"#),
        known(
            "query { teams",
            r#"{"data": {"teams": {"nodes": [{"key": "ENG", "name": "Engineers"}]}}}"#,
        ),
        known("query($filter", &list),
        known("query($id", &one),
        known("query($key", r#"{"data": {"teams": {"nodes": [{"id": "t1"}]}}}"#),
        known(
            "mutation($input: IssueCreateInput",
            &done("issueCreate", r#", "issue": {"identifier": "ENG-12"}"#),
        ),
        known("mutation($input: CommentCreateInput", &done("commentCreate", "")),
        known("mutation($id", &done("issueUpdate", "")),
    ];
    Vec::from(all.map(|(at, said)| (&*at.leak(), &*said.leak()))).leak()
}

fn follow(rig: &Rig, project: &Project, save: &[(&str, &str)], group: &str) {
    let place = rig.act("tracker.save", save).unwrap().place.unwrap();
    let page = rig.page(&place);
    assert_eq!(rows(&page)[0].about, group);
    let tracker = place.strip_prefix("tracker/").unwrap();
    let ask = [("tracker", tracker), ("group", group), ("project", project.id.as_str())];
    rig.act("tracker.follow", &ask).unwrap();
    assert_eq!(tags(&rig.page(&place)), [project.name.as_str()]);
    assert!(rig.act("tracker.follow", &ask).is_ok());
}

#[test]
fn linear_issues_are_listed_read_moved_and_opened() {
    let rig = rig();
    let project = rig.project(true);
    let (web, asked) = site(&rig, linear());
    follow(
        &rig,
        &project,
        &[("kind", "linear"), ("web", &web), ("token", "lin_1")],
        "ENG",
    );
    let place = rows(&rig.page("issues"))[0].place.clone().unwrap();
    assert_eq!(place, format!("issue/{}/ENG-12", project.id));
    let page = rig.page(&place);
    assert_eq!(page.about, format!("{} ENG-12", project.name));
    assert!(format!("{page:?}").contains("Same here"));
    let to = page.actions.iter().find(|a| a.act == "issue.move").unwrap();
    let names: Vec<&str> = to.inputs[0].options.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Doing", "Done"]);
    let at = [("project", project.id.as_str()), ("number", "ENG-12")];
    rig.act("issue.move", &[&at[..], &[("state", "s2")]].concat()).unwrap();
    rig.act("issue.comment", &[&at[..], &[("text", "Fixed")]].concat())
        .unwrap();
    let was = crate::moves::given(&page, "issue.edit", "was");
    let edit = [("was", was.as_str()), ("title", "Slower"), ("text", "Two minutes")];
    rig.act("issue.edit", &[&at[..], &edit].concat()).unwrap();
    let link = |key: &str| rig.follow(&format!("https://linear.app/acme/issue/{key}/slow-login"));
    assert_eq!((link("eng-12"), link("OPS-12")), (Some(place.clone()), None));
    let new = format!("{}//ENG", project.id);
    let made = rig.act("issue.new", &[("project", new.as_str()), ("title", "New")]);
    assert_eq!(made.unwrap().place, Some(place));
    let asked = asked.lock().unwrap().join("\n");
    for part in [
        r#""input":{"stateId":"s2"}"#,
        r#""issueId":"i12""#,
        r#""teamId":"t1""#,
        r#""description":"Two minutes""#,
    ] {
        assert!(asked.contains(part), "{part}: {asked}");
    }
    assert!(asked.lines().all(|l| l.ends_with(" lin_1")), "{asked}");
}

#[test]
fn an_agent_uses_the_issues_of_its_project_and_a_link_needs_no_binding() {
    let rig = rig();
    let (web, asked) = site(&rig, linear());
    let project = rig.project(true);
    let save = [("kind", "linear"), ("web", web.as_str()), ("token", "lin_1")];
    let place = rig.act("tracker.save", &save).unwrap().place.unwrap();
    rig.start(&project, false);
    let agent = Agent::of(&rig, 0);
    let (good, none) = agent.call("issues", &json!({}));
    assert!(!good && none.contains("follows no tracker"), "{none}");
    let by_key = agent.call("issue_read", &json!({"issue": "ENG-12"}));
    assert!(!by_key.0 && by_key.1.contains("does not follow ENG"), "{}", by_key.1);
    let link = "https://linear.app/acme/issue/ENG-12/slow-login";
    let (good, read) = agent.call("issue_read", &json!({"issue": link}));
    assert!(
        good && read.contains("Same here") && read.contains("Doing, Done"),
        "{read}"
    );
    let tracker = place.strip_prefix("tracker/").unwrap();
    let ask = [("tracker", tracker), ("group", "ENG"), ("project", project.id.as_str())];
    rig.act("tracker.follow", &ask).unwrap();
    assert!(
        agent
            .call("issues", &json!({}))
            .1
            .contains("ENG-12 Slow login [Todo, Bug]")
    );
    let (good, wrong) = agent.call("issue_move", &json!({"issue": "eng-12", "state": "Later"}));
    assert!(!good && wrong.contains("Doing, Done"), "{wrong}");
    assert!(agent.call("issue_move", &json!({"issue": "eng-12", "state": "done"})).0);
    let (good, made) = agent.call("issue_new", &json!({"title": "New"}));
    assert!(good && made.contains("https://linear.app/acme/issue/ENG-12"), "{made}");
    assert!(asked.lock().unwrap().iter().any(|l| l.contains(r#""stateId":"s3""#)));
}

const TICKET: &str = r#"{"key": "WEB-3", "fields": {"summary": "Refund", "created": "2030-01-01T00:00:00.000+0000",
    "updated": "2030-01-01T00:00:00.000+0000", "status": {"name": "Open", "statusCategory": {"key": "new"}},
    "project": {"projectTypeKey": "service_desk"}, "reporter": {"displayName": "Sam"}, "description": {"type": "doc",
    "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Please", "marks": [{"type": "strong"}]}]}]}},
    "transitions": [{"id": "31", "name": "Resolve"}]}"#;

const JIRA: Answers = &[
    ("GET /rest/api/3/myself", "{}"),
    (
        "GET /rest/api/3/project/search",
        r#"{"values": [{"key": "WEB", "name": "Website"}]}"#,
    ),
    (
        "GET /rest/api/3/issue/WEB-3/comment",
        r#"{"comments": [{"jsdPublic": false, "body": null}]}"#,
    ),
    ("GET /rest/api/3/issue/WEB-3", TICKET),
    ("POST /rest/api/3/issue/WEB-3/", ""),
    ("PUT /rest/api/3/issue/WEB-3 ", ""),
];

#[test]
fn a_comment_on_a_service_desk_stays_inside_unless_the_customer_should_see_it() {
    let rig = rig();
    let project = rig.project(true);
    let (web, asked) = site(&rig, JIRA);
    let save = [
        ("kind", "jira"),
        ("web", web.as_str()),
        ("email", "sam@example.com"),
        ("token", "t0k"),
    ];
    follow(&rig, &project, &save, "WEB");
    let page = rig.page(&format!("issue/{}/WEB-3", project.id));
    let seen = format!("{page:?}");
    assert!(seen.contains("**Please**") && seen.contains("Internal note"), "{seen}");
    let at = [("project", project.id.as_str()), ("number", "WEB-3")];
    let say = |more: &[(&str, &str)]| {
        rig.act("issue.comment", &[&at[..], &[("text", "Hi")], more].concat())
            .unwrap()
    };
    say(&[]);
    say(&[("open", "true")]);
    rig.act("issue.move", &[&at[..], &[("state", "31")]].concat()).unwrap();
    let was = crate::moves::given(&page, "issue.edit", "was");
    let edit = [("was", was.as_str()), ("title", "Refund them"), ("text", "**Please**")];
    rig.act("issue.edit", &[&at[..], &edit].concat()).unwrap();
    let asked = asked.lock().unwrap().clone();
    let said: Vec<&String> = asked.iter().filter(|l| l.contains("sd.public.comment")).collect();
    assert!(
        said[0].contains(r#""internal":true"#) && said[1].contains(r#""internal":false"#),
        "{said:?}"
    );
    assert!(
        asked
            .iter()
            .any(|l| l.contains(r#"/transitions {"transition":{"id":"31"}}"#))
    );
    let edited = r#"/WEB-3 {"fields":{"summary":"Refund them"}}"#;
    assert!(asked.iter().any(|l| l.contains(edited)), "{asked:?}");
    assert!(
        asked.iter().all(|l| l.ends_with("Basic c2FtQGV4YW1wbGUuY29tOnQwaw==")),
        "{asked:?}"
    );
}

#[test]
fn a_tracker_is_kept_only_when_its_key_works_and_never_shown() {
    let rig = rig();
    let (web, _) = site(&rig, &[]);
    let save = |web: &str| rig.act("tracker.save", &[("kind", "linear"), ("web", web), ("token", "lin_1")]);
    assert!(save(&web).is_err() && save("http://example.com").is_err());
    let page = format!("{:?}", rig.page("source"));
    assert!(page.contains("Connect Linear or Jira") && !page.contains("lin_1"));
}
