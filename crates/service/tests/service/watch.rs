use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::{GitCall, Limit, Linked, Status, Thread, ThreadCall, Tie};

use crate::answers::{Answer::Refused, given};
use crate::late::handed;
use crate::own::Agent;
use crate::rig::{Rig, allow, kept, plain, rig, rows, serve, until};
use crate::sites::{PULL, on_github};
use crate::stops::asks;
use crate::turns::Gate;

fn answers(from: &str, to: &str) -> String {
    let pull = PULL.replace(from, to);
    format!("case \"$1 $2\" in 'pr view') echo '{pull}';; 'api --paginate') echo '[]';; esac")
}

fn stands(rig: &Rig, from: &str, to: &str) {
    rig.gh(&answers(from, to));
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

fn news(rig: &Rig) -> usize {
    given(rig, "The check test failed.")
}

fn waiting(rig: &Rig, id: &str) -> usize {
    rig.hub.world().live(id).unwrap().record.held.len()
}

fn fails_its_check(rig: &Rig) -> String {
    let project = on_github(rig);
    let id = rig.start(&project, false).id;
    let link = serde_json::json!({"watch": true, "link": "https://github.com/o/r/pull/7"});
    assert!(Agent::of(rig, &id).call("watch_pull_request", &link).0);
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.finish(&id, "Fix the login page", "Done");
    stands(rig, "FAILURE", "");
    rig.hub.mind_pulls();
    stands(rig, "", "");
    id
}

#[test]
fn news_that_was_noted_as_the_service_stopped_arrives_once_after_all() {
    let rig = rig();
    let id = fails_its_check(&rig);
    let disk = rig.refuse("INSERT ON items");
    rig.hub.mind_pulls();
    allow(&disk);
    assert_eq!((news(&rig), waiting(&rig, &id)), (0, 1));
    let data = kept(&rig);
    rig.hub.edit(&id, |r| r.held.clear()).unwrap();
    let (hub, ..) = serve(&rig.shed, &data);
    until("the news", || (news(&rig) == 1).then_some(()));
    let heard = rig.prompts().last().cloned().unwrap();
    rig.turn(&id, &plain(&heard), "Seen");
    until("idle", || {
        (hub.world().thread(&id).unwrap().status == Status::Idle).then_some(())
    });
    hub.mind_pulls();
    hub.send_left();
    assert_eq!((news(&rig), hub.world().live(&id).unwrap().record.held.len()), (1, 0));
}

#[test]
fn news_that_the_disk_did_not_take_goes_out_later_without_a_restart() {
    let rig = rig();
    let id = fails_its_check(&rig);
    stands(&rig, "OPEN", "MERGED");
    let disk = rig.refuse("INSERT ON items");
    rig.hub.mind_pulls();
    rig.hub.send_kept();
    allow(&disk);
    let merged = || given(&rig, "It is merged");
    assert_eq!((merged(), waiting(&rig, &id)), (0, 1));
    rig.hub.send_kept();
    until("the news", || (merged() == 1).then_some(()));
    rig.hub.send_kept();
    assert_eq!((merged(), waiting(&rig, &id)), (1, 0));
}

#[test]
fn news_that_the_disk_did_not_take_wakes_no_thread_that_was_put_away_since() {
    let rig = rig();
    let id = fails_its_check(&rig);
    let disk = rig.refuse("INSERT ON items");
    rig.hub.mind_pulls();
    allow(&disk);
    let settle = |settled| {
        rig.call(ThreadCall::Settle {
            thread: id.clone(),
            settled,
        })
    };
    settle(true);
    rig.hub.send_kept();
    assert_eq!((news(&rig), thread(&rig, &id).settled), (0, true));
    settle(false);
    rig.hub.send_kept();
    until("the news", || (news(&rig) == 1).then_some(()));
}

#[test]
fn news_does_not_wake_a_thread_that_reached_its_limit_or_was_put_away_meanwhile() {
    for limit in [true, false] {
        let rig = rig();
        let id = fails_its_check(&rig);
        let at = |name: &str| rig.dir.path().join(name);
        let slow = format!(
            "touch '{}'; until [ -e '{}' ]; do sleep 0.02; done",
            at("asked").display(),
            at("go").display()
        );
        rig.gh(&format!("{slow}\n{}", answers("", "")));
        std::thread::scope(|scope| {
            scope.spawn(|| rig.hub.mind_pulls());
            let gate = Gate(at("go"));
            until("the question", || at("asked").exists().then_some(()));
            let reached = Limit::default();
            rig.hub
                .edit(&id, |r| {
                    r.thread.settled = !limit;
                    r.thread.limit = limit.then_some(reached);
                })
                .unwrap();
            gate.open();
        });
        let now = rig.detail(&id);
        assert_eq!((news(&rig), now.queued.len(), now.thread.status), (0, 0, Status::Idle));
        assert_eq!((now.thread.settled, now.thread.limit.is_some()), (!limit, limit));
    }
}

#[test]
fn news_that_shed_did_not_take_waits_in_the_queue_and_is_not_told_twice() {
    let rig = rig();
    let id = fails_its_check(&rig);
    let refused = RpcError::new(ErrorCode::SpawnFailed, "the agent is gone");
    rig.shed.fail(Method::Send, refused);
    stands(&rig, "OPEN", "MERGED");
    rig.hub.mind_pulls();
    until("the failure", || {
        (thread(&rig, &id).status == Status::Failed).then_some(())
    });
    let queued = rig.hub.world().live(&id).unwrap().record.queued();
    assert!(queued.len() == 1 && queued[0].contains("It is merged"));
    assert!(!thread(&rig, &id).watched);
    rig.hub.mind_pulls();
    assert_eq!(waiting(&rig, &id), 1);
    rig.shed.answer(Method::Send, serde_json::json!({}));
    let before = given(&rig, "It is merged");
    rig.call(ThreadCall::Resume { thread: id.clone() });
    until("the news", || (given(&rig, "It is merged") == before + 1).then_some(()));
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
