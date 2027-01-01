use crate::own::Agent;
use crate::rig::{Rig, rig, rows, told_first, until};
use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{Access, Block, Reply, Status};
use std::process::Command as Shell;

pub fn code(rig: &Rig) -> String {
    rig.act("outside.code", &[]).unwrap();
    rows(&rig.page("outside"))[0].title.clone()
}

pub fn link(here: &Rig, there: &Rig, level: &str) -> String {
    link_at(here, there, &there.url, level)
}

pub fn link_at(here: &Rig, there: &Rig, url: &str, level: &str) -> String {
    let code = code(there);
    let args = [("address", url), ("code", &code), ("level", level)];
    let place = here.act("computer.link", &args).unwrap().place.unwrap();
    place.strip_prefix("computer/").unwrap().to_owned()
}

pub fn project(rig: &Rig) -> shed_ui_core::Project {
    let project = rig.project(true);
    let add = ["remote", "add", "origin", "ssh://git@127.0.0.1:1/Team/App.git"];
    assert!(
        Shell::new("git")
            .args(add)
            .current_dir(&project.path)
            .status()
            .unwrap()
            .success()
    );
    project
}

pub fn begun(rig: &Rig, access: Access) -> String {
    let id = rig.start(&project(rig), false).id;
    rig.hub.edit(&id, |r| r.thread.access = access).unwrap();
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    until("the turn", || {
        rig.session
            .store()
            .thread(&id)
            .filter(|t| t.status == Status::Working)
            .map(|_| ())
    });
    id
}

#[test]
fn an_agent_hands_work_to_a_linked_computer_and_gets_the_answer() {
    let (here, there) = (rig(), rig());
    project(&there);
    let far = link(&here, &there, "full");
    let id = begun(&here, Access::Ask);
    let agent = Agent::of(&here, &id);
    let (fine, all) = agent.call("computers", &json!({}));
    assert!(
        fine && all.contains(&far) && all.contains("Full access, answers"),
        "{all}"
    );

    let work = json!({"computer": far, "prompt": "Find the slow test", "worktree": false, "title": "Slow tests"});
    let answer = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| agent.call("delegate", &work));
        let new = until("the far thread", || {
            there.session.store().snapshot.threads.first().cloned()
        });
        assert_eq!((new.title.as_str(), new.access), ("Slow tests", Access::Ask));
        until("the far agent", || {
            there.prompts().into_iter().find(|p| p.contains("Find the slow test"))
        });
        there.turn(&new.id, "Find the slow test", "It is the login test");
        waiting.join().unwrap()
    });
    assert!(answer.0 && answer.1.contains("It is the login test"), "{answer:?}");
    let link = answer.1.split("shed-ui://").nth(1).unwrap().split(')').next().unwrap();
    let place = here.follow(&format!("shed-ui://{link}")).unwrap();
    let page = here.page(&place);
    assert_eq!(page.title, "Slow tests");
    assert!(
        page.blocks
            .iter()
            .any(|b| matches!(b, Block::Markdown { text } if text == "It is the login test"))
    );

    here.act(
        "far.send",
        &[
            ("computer", &far),
            ("thread", place.rsplit('/').next().unwrap()),
            ("text", "And now fix it"),
        ],
    )
    .unwrap();
    until("the message", || {
        there.prompts().into_iter().find(|p| p.contains("And now fix it"))
    });
    let odd = agent.call(
        "thread_start",
        &json!({"computer": far, "prompt": "x", "project": "Nope"}),
    );
    assert!(!odd.0 && odd.1.contains("has no such project. It has: repo"), "{odd:?}");
}

#[test]
fn a_careful_link_changes_only_what_it_started() {
    let (here, there) = (rig(), rig());
    let own = there.start(&project(&there), false).id;
    let far = link(&here, &there, "ask");
    let send = |thread: &str| here.act("far.send", &[("computer", &far), ("thread", thread), ("text", "Hello")]);
    let no = send(&own).unwrap_err().to_string();
    assert!(no.contains("only changes threads it started itself"), "{no}");
    let begin = [
        ("computer", far.as_str()),
        ("text", "Look around"),
        ("project", ""),
        ("worktree", ""),
    ];
    let place = here.act("far.start", &begin).unwrap().place.unwrap();
    let new = place.rsplit('/').next().unwrap();
    until("the start", || {
        there
            .session
            .store()
            .thread(new)
            .filter(|t| t.access == Access::Ask)
            .map(|_| ())
    });
    send(new).unwrap();
    let listed = here.page(&format!("computer/{far}"));
    assert_eq!(rows(&told_first(&listed)).len(), 2);

    let again = link(&here, &there, "read");
    assert_eq!(again, far);
    assert_eq!(there.hub.outsiders().len(), 1);
    assert!(send(new).unwrap_err().to_string().contains("may not use it"));
    here.act("computer.forget", &[("id", &far)]).unwrap();
    assert!(there.hub.outsiders().is_empty() && here.hub.computers().is_empty());
}

#[test]
fn computers_link_both_ways_and_never_to_themselves() {
    let (here, there) = (rig(), rig());
    let (code_there, back) = (code(&there), here.url.clone());
    let args = [
        ("address", there.url.as_str()),
        ("code", &code_there),
        ("level", "ask"),
        ("back", &back),
    ];
    assert!(
        here.act("computer.link", &args)
            .unwrap()
            .text
            .unwrap()
            .ends_with("is linked. Its threads are in your list now.")
    );
    assert_eq!((here.hub.computers().len(), there.hub.computers().len()), (1, 1));
    let own = code(&here);
    let own = [("address", here.url.as_str()), ("code", &own), ("level", "ask")];
    let no = here.act("computer.link", &own).unwrap_err().to_string();
    assert!(no.contains("this computer itself"), "{no}");
    let wrong = [("address", there.url.as_str()), ("code", "AAAAAAAA"), ("level", "ask")];
    assert!(here.act("computer.link", &wrong).is_err());
    let plain = [
        ("address", "http://mac.example.com"),
        ("code", "AAAAAAAA"),
        ("level", "ask"),
    ];
    assert!(
        here.act("computer.link", &plain)
            .unwrap_err()
            .to_string()
            .contains("https")
    );
}

#[test]
fn a_terminal_links_a_computer() {
    let (here, there) = (rig(), rig());
    here.shed.answer(Method::MachineLs, json!([]));
    let run = |rig: &Rig, words: &[&str]| {
        let port = rig.url.rsplit(':').next().unwrap();
        let mut shell = Shell::new(env!("CARGO_BIN_EXE_shed-ui-service"));
        let shell = shell.args(words).args(["--port", port, "--data"]);
        let out = shell.arg(rig.dir.path().join("data")).output().unwrap();
        let text = |b: Vec<u8>| String::from_utf8(b).unwrap().trim().to_owned();
        if out.status.success() {
            text(out.stdout)
        } else {
            text(out.stderr)
        }
    };
    let code = run(&there, &["computer", "code"]);
    let said = run(&here, &["computer", "link", &there.url, &code, "--access", "read"]);
    assert!(said.ends_with("is linked. Its threads are in your list now."), "{said}");
    let id = here.hub.computers()[0].id.clone();
    let listed = run(&here, &["computer", "list"]);
    let computer = here.hub.computers()[0].clone();
    assert_eq!(listed, format!("{id} {} {}", computer.name, computer.url));
    let data: serde_json::Value = serde_json::from_str(&run(&here, &["computer", "list", "--json"])).unwrap();
    assert_eq!(
        data,
        json!([{"id": id, "name": computer.name, "address": computer.url}])
    );
    assert!(run(&here, &["computer", "forget", "Nobody"]).contains("No linked computer is called Nobody"));
    assert_eq!(run(&here, &["computer", "forget", &id]), "");
    assert_eq!(run(&here, &["computer", "list"]), "");
}

#[test]
fn an_agent_asks_for_a_link_and_hears_of_it() {
    let (here, there) = (rig(), rig());
    let id = begun(&here, Access::Ask);
    let agent = Agent::of(&here, &id);
    let odd = agent.call("threads", &json!({"computer": "Studio"}));
    assert!(
        !odd.0 && odd.1.contains("No linked computer is called Studio"),
        "{odd:?}"
    );
    here.hub.world().db.set("own.address", &here.url).unwrap();
    assert!(agent.call("computer_link", &json!({"name": "Studio"})).0);
    let card = until("the card", || here.detail(&id).approval);
    assert_eq!(card.tool, "Link Studio?");
    let Reply::Outcome { outcome } = here.hub.answer(&id, (&card.id, Some(card.asking)), "fill").unwrap() else {
        panic!()
    };
    let both = outcome
        .ask
        .unwrap()
        .inputs
        .into_iter()
        .find(|i| i.key == "both")
        .unwrap();
    assert_eq!(both.value, "false", "an agent's card starts with one way");
    here.emit(
        &id,
        json!({"event": "reply", "text": "I asked", "stop_reason": "end_turn"}),
    );
    until("idle", || {
        here.session
            .store()
            .thread(&id)
            .filter(|t| t.status == Status::Idle)
            .map(|t| assert_eq!(t.asks, None, "nobody waits for the answer"))
    });
    let code = code(&there);
    let args = [
        ("address", there.url.as_str()),
        ("code", &code),
        ("level", "ask"),
        ("thread", &id),
    ];
    here.act("computer.link", &args).unwrap();
    until("the news", || {
        here.prompts()
            .into_iter()
            .find(|p| p.contains("is linked now, as computer"))
    });
    until("no card", || here.detail(&id).approval.is_none().then_some(()));
}

pub(super) fn retry_after_sleep(here: &Rig, there: &Rig, road: &crate::astray::Road, page: &shed_ui_core::Page) {
    let other = rig();
    road.leads_to(&other.url);
    here.act(&page.actions[0].act, &[]).unwrap();
    let refused = here.page(&page.place);
    assert_eq!(refused.actions, page.actions);
    assert!(matches!(refused.blocks.as_slice(), [Block::Empty { text }] if text.contains("Link that computer again")));
    road.leads_to(&there.url);
    here.act(&refused.actions[0].act, &[]).unwrap();
}
