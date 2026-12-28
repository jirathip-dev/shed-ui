use shed_ui_core::{GitCall, Linked, Status, Thread, ThreadCall, Tie};

use crate::answers::{Answer::Refused, given};
use crate::late::handed;
use crate::own::Agent;
use crate::rig::{Rig, rig, rows, until};
use crate::sites::{PULL, on_github};
use crate::stops::asks;

fn stands(rig: &Rig, from: &str, to: &str) {
    let pull = PULL.replace(from, to);
    rig.gh(&format!(
        "case \"$1 $2\" in 'pr view') echo '{pull}';; 'api --paginate') echo '[]';; esac"
    ));
}

fn thread(rig: &Rig, id: &str) -> Thread {
    rig.hub.snapshot().threads.into_iter().find(|t| t.id == id).unwrap()
}

#[test]
fn an_agent_that_watches_its_pull_request_hears_what_happens() {
    let rig = rig();
    let project = on_github(&rig);
    let id = rig.start(&project, false).id;
    let agent = Agent::of(&rig, &id);
    let watch = |link: &str| agent.call("watch_pull_request", &serde_json::json!({"watch": true, "link": link}));
    assert!(!watch("").0 && !watch("seven").0);
    assert!(watch("https://github.com/o/r/pull/7").0);
    stands(&rig, "FAILURE", "");
    rig.hub.mind_pulls();
    assert_eq!(rig.asked(), "");
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    handed(&rig, &id, "Fix the login page");
    rig.finish(&id, "Fix the login page", "Done");
    rig.hub.mind_pulls();
    assert_eq!(rig.prompts().len(), 1);
    stands(&rig, "", "");
    rig.hub.mind_pulls();
    let heard = until("the news", || rig.prompts().get(1).cloned());
    assert!(
        heard.contains("The check test failed.") && !heard.contains("Nice"),
        "{heard}"
    );
    handed(&rig, &id, &heard);
    rig.finish(&id, &heard, "Fixed");
    stands(&rig, "OPEN", "MERGED");
    rig.hub.mind_pulls();
    until("the end", || (rig.prompts().len() == 3).then_some(()));
    let after = thread(&rig, &id);
    assert_eq!((after.watched, after.pull_state.as_deref()), (false, Some("merged")));
    assert!(rig.session.call(GitCall::Watch { thread: id, on: true }).is_err());
}

#[test]
fn news_of_a_pull_request_waits_until_a_stop_is_settled() {
    let rig = rig();
    let project = on_github(&rig);
    let id = rig.start(&project, false).id;
    let link = serde_json::json!({"watch": true, "link": "https://github.com/o/r/pull/7"});
    assert!(Agent::of(&rig, &id).call("watch_pull_request", &link).0);
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.finish(&id, "Fix the login page", "Done");
    stands(&rig, "FAILURE", "");
    rig.hub.mind_pulls();
    stands(&rig, "", "");
    asks(&rig, &id, false, Refused, || {
        rig.hub.mind_pulls();
        assert_eq!(thread(&rig, &id).status, Status::Idle);
    });
    rig.hub.mind_pulls();
    until("the news", || {
        (given(&rig, "The check test failed.") == 1).then_some(())
    });
}

#[test]
fn a_watch_ends_when_it_cannot_look_and_when_the_person_stops() {
    let rig = rig();
    let project = on_github(&rig);
    let id = rig.start(&project, false).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.finish(&id, "Fix the login page", "Done");
    let on = |on| rig.session.call(GitCall::Watch { thread: id.clone(), on });
    assert!(on(true).is_err());
    let tie = |link: &str| {
        rig.hub
            .edit(&id, |r| r.thread.pull_request = Some(link.into()))
            .unwrap()
    };
    tie("https://github.com/another/repository/pull/7");
    on(true).unwrap();
    for _ in 0..8 {
        assert!(thread(&rig, &id).watched);
        rig.hub.mind_pulls();
    }
    assert!(!thread(&rig, &id).watched);
    on(true).unwrap();
    rig.call(ThreadCall::Send {
        thread: id.clone(),
        text: "Go on".into(),
        files: Vec::new(),
        now: false,
    });
    rig.call(ThreadCall::Stop { thread: id.clone() });
    assert!(!thread(&rig, &id).watched);
    until("the end", || {
        (thread(&rig, &id).status != Status::Starting).then_some(())
    });
}

#[test]
fn a_thread_is_linked_to_more_than_its_own_pull_request() {
    let rig = rig();
    let project = on_github(&rig);
    let issue = r#"{"number": 3, "title": "Slow", "state": "OPEN", "body": "", "url": "https://github.com/o/r/issues/3", "comments": []}"#;
    let site = |pull: &str| {
        rig.gh(&format!(
            "case \"$1 $2 $3\" in 'issue view 3') echo '{issue}';; 'pr view 7'|'issue view 7') echo '{pull}';; *) exit 1;; esac"
        ));
    };
    site(PULL);
    let id = rig.start(&project, false).id;
    let link = |item: &str| {
        let (thread, item) = (id.clone(), item.to_owned());
        rig.session.call(GitCall::Link { thread, item })
    };
    link("#7").unwrap();
    link("https://github.com/o/r/issues/3").unwrap();
    link("https://example.com/plan?x=1").unwrap();
    assert!(link("#3").is_err() && link("#99").is_err() && link("nonsense").is_err());
    let now = || thread(&rig, &id).linked;
    let called: Vec<String> = now().iter().map(Linked::called).collect();
    assert_eq!(called, ["#7 Fix login", "#3 Slow", "example.com/plan"]);
    assert_eq!((now()[0].kind, now()[0].open()), (Tie::Pull, true));
    let page = rig.page(now()[0].place.as_ref().unwrap());
    assert!(rows(&page).iter().any(|r| r.thread.as_ref() == Some(&id)));
    site(&PULL.replace("OPEN", "MERGED"));
    rig.hub.look_at_linked();
    assert_eq!(now()[0].state.as_deref(), Some("merged"));
    let agent = Agent::of(&rig, &id);
    let tool = |given: serde_json::Value| agent.call("link_item", &given).0;
    let plan = "https://example.com/plan?x=1";
    let other = "https://example.com/plan?x=2";
    link(other).unwrap();
    assert!(link("https://github.com/o/r/issues/3#note").is_err());
    assert!(tool(serde_json::json!({"item": plan, "remove": true})));
    assert_eq!(now().last().map(|l| l.link.clone()).as_deref(), Some(other));
    assert!(tool(serde_json::json!({"item": other, "remove": true})));
    assert!(!tool(serde_json::json!({"item": plan, "remove": true})));
    assert_eq!(now().len(), 2);
    let act = [("thread", id.as_str()), ("link", plan)];
    rig.act("linked.tie", &act).unwrap();
    rig.call(GitCall::Unlink {
        thread: id.clone(),
        link: plan.into(),
    });
    assert_eq!(now().len(), 2);
}
