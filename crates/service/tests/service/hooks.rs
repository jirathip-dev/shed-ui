use crate::computers::link;
use crate::rig::{Rig, rig, rows, until};
use serde_json::{Value, json};
use shed_ui_core::{Block, Page, ThreadCall};

fn save(rig: &Rig, more: &[(&str, &str)]) -> String {
    let form = [
        ("name", "Triage"),
        ("prompt", "Look at {{body.title}}"),
        ("when", "hook"),
    ];
    let place = rig.act("schedule.save", &[&form[..], more].concat()).unwrap().place;
    place.unwrap()
}

fn address(rig: &Rig, place: &str) -> String {
    let code = |b: Block| if let Block::Code { text } = b { Some(text) } else { None };
    let page = rig.page(place);
    page.blocks.into_iter().filter_map(code).next_back().unwrap()
}

fn call(at: &str, body: &Value) -> (u16, String) {
    let sent = reqwest::blocking::Client::new().post(at).json(body).send().unwrap();
    let status = sent.status().as_u16();
    let said: Value = sent.json().unwrap();
    let said = said["status"].as_str().or_else(|| said["error"].as_str());
    (status, said.unwrap().to_owned())
}

fn tags(page: &Page) -> Vec<String> {
    rows(page).iter().map(|r| r.tags[0].text.clone()).collect()
}

#[test]
fn another_program_starts_a_task_with_what_it_sends() {
    let rig = rig();
    let place = save(&rig, &[("filters", "body.action = opened"), ("once", "{{body.id}}")]);
    let at = address(&rig, &place);
    let event = json!({"action": "opened", "id": 7, "title": "@kim Login"});
    assert_eq!(call(&at, &event), (202, "started".into()));
    let sent = until("the prompt", || rig.prompts().pop());
    assert!(sent.contains("@\u{2060}kim Login</webhook-data-"), "{sent}");
    assert_eq!(call(&at, &event).1, "repeated");
    assert_eq!(call(&at, &json!({"action": "closed"})).1, "filtered");
    let calls = rig.page(&format!("{place}/calls"));
    assert_eq!(tags(&calls), ["Left out", "Repeated", "Started"]);
    let one = rig.page(rows(&calls)[2].place.as_ref().unwrap());
    assert!(format!("{:?}", one.blocks).contains("Login"));
    assert_eq!(rig.hub.snapshot().threads.len(), 1);
}

#[test]
fn an_address_stops_when_it_is_replaced_or_its_task_is_off() {
    let rig = rig();
    let place = save(&rig, &[]);
    let id = place.strip_prefix("schedule/").unwrap();
    let old = address(&rig, &place);
    rig.act("schedule.rotate", &[("id", id)]).unwrap();
    assert_eq!(call(&old, &json!({})).0, 404);
    let new = address(&rig, &place);
    save(&rig, &[("id", id), ("signed", "true"), ("secret", "key")]);
    assert_eq!(address(&rig, &place), new);
    assert_eq!(call(&new, &json!({})).0, 401);
    save(&rig, &[("id", id), ("signed", "true")]);
    assert_eq!(call(&new, &json!({})).0, 401);
    save(&rig, &[("id", id)]);
    rig.act("schedule.toggle", &[("id", id)]).unwrap();
    assert_eq!(call(&new, &json!({})).0, 404);
    rig.act("schedule.toggle", &[("id", id)]).unwrap();
    assert_eq!(call(&new, &json!({})).0, 202);
    rig.act("schedule.delete", &[("id", id)]).unwrap();
    assert_eq!(call(&new, &json!({})).0, 404);
}

#[test]
fn events_of_one_thing_make_one_run_with_the_last_of_them() {
    let rig = rig();
    let place = save(&rig, &[("merge", "{{body.pull}}"), ("window", "60"), ("to", "one")]);
    let at = address(&rig, &place);
    for title in ["First", "Second"] {
        assert_eq!(call(&at, &json!({"pull": 4, "title": title})).1, "waiting");
    }
    let now = shed_ui_service::now();
    rig.hub.run_due(now);
    assert_eq!(rig.hub.snapshot().threads.len(), 0);
    rig.hub.run_due(now + 61);
    rig.hub.run_due(now + 62);
    let sent = until("the prompt", || rig.prompts().pop());
    assert!(sent.contains("Second") && !sent.contains("First"), "{sent}");
    let threads = rig.hub.snapshot().threads;
    assert_eq!(threads.len(), 1);
    rig.call(ThreadCall::Stop {
        thread: threads[0].id.clone(),
    });
    assert!(
        rig.act(
            "schedule.save",
            &[("name", "x"), ("prompt", "x"), ("when", "hook"), ("filters", "x")]
        )
        .is_err()
    );
}

fn held(here: &Rig, there: &Rig, more: &[(&str, &str)]) -> (String, String) {
    let far = link(here, there, "ask");
    let place = save(here, more);
    let page = here.page(&place);
    assert!(rows(&page).iter().any(|r| r.title.contains("are lost")));
    here.act("hooks.hold", &[("computer", &far)]).unwrap();
    let at = address(here, &place);
    assert!(at.starts_with(&there.url), "{at}");
    (place, at)
}

#[test]
fn a_linked_computer_keeps_calls_until_this_one_is_back() {
    let (here, there) = (rig(), rig());
    let (place, at) = held(&here, &there, &[("signed", "true"), ("secret", "key"), ("to", "one")]);
    assert_eq!(call(&at, &json!({"title": "Forged"})), (202, "held".into()));
    save(
        &here,
        &[("id", place.strip_prefix("schedule/").unwrap()), ("to", "one")],
    );
    for new in [1, 0] {
        assert_eq!(here.hub.fetch_held(0).unwrap(), new);
    }
    for title in ["First", "Second"] {
        assert_eq!(call(&at, &json!({"title": title})).0, 202);
    }
    let told = format!("{:?}", rows(&there.page("outside")));
    assert!(told.contains("2 calls held for it"), "{told}");
    assert_eq!(here.hub.fetch_held(0).unwrap(), 2);
    assert_eq!(here.hub.fetch_held(0).unwrap(), 0);
    let calls = here.page(&format!("{place}/calls"));
    assert_eq!(calls.blocks.len(), 3);
    let first = here.page(rows(&calls)[1].place.as_ref().unwrap());
    assert!(format!("{:?}", first.blocks).contains("First"));
    assert_eq!(there.hub.snapshot().threads.len(), 0);
}

#[test]
fn held_calls_end_with_the_link_or_when_stopped() {
    let (here, there) = (rig(), rig());
    let (_, at) = held(&here, &there, &[]);
    let wrong = at.replacen("/hook/", "/hook/x", 1);
    assert_eq!(call(&wrong, &json!({})).0, 404);
    here.act("hooks.release", &[]).unwrap();
    assert_eq!(call(&at, &json!({})).0, 404);
    assert_eq!(here.hub.fetch_held(0).unwrap(), 0);

    let far = here.hub.computers()[0].id.clone();
    let new = here
        .hub
        .hold_hooks(&far, Some("https://hooks.example.com:8443"))
        .unwrap();
    assert!(new.at("k").starts_with("https://hooks.example.com:8443/hook/"));
    let near = new.at("k").replace("https://hooks.example.com:8443", &there.url);
    assert_eq!(call(&near, &json!({})).0, 202);
    there.hub.drop_outsider(&there.hub.outsiders()[0].id).unwrap();
    assert_eq!(call(&near, &json!({})).0, 404);
    there.hub.air_held(shed_ui_service::now());
    let gone = there.hub.held_for(&here.hub.own_id());
    assert!(gone.is_empty() && here.hub.fetch_held(0).is_err());
    assert!(here.hub.holder().unwrap().trouble.is_some());
}

#[test]
fn a_held_call_is_dropped_after_a_day_or_dealt_with_once() {
    let (here, there) = (rig(), rig());
    let (place, at) = held(&here, &there, &[("late", "5")]);
    let owner = here.hub.own_id();
    assert_eq!(call(&at, &json!({})).0, 202);
    for left in [1, 0] {
        assert_eq!(here.hub.fetch_held(0).unwrap(), left);
        assert_eq!(there.hub.held_for(&owner).len(), left);
    }
    assert_eq!(call(&at, &json!({})).0, 202);
    let now = shed_ui_service::now();
    there.hub.air_held(now + 86_000);
    assert_eq!(there.hub.held_for(&owner).len(), 1);
    there.hub.air_held(now + 86_500);
    assert_eq!(there.hub.held_for(&owner).len(), 0);
    assert_eq!(here.hub.fetch_held(0).unwrap(), 0);
    assert_eq!(rows(&here.page(&format!("{place}/calls"))).len(), 1);
}

#[test]
fn a_link_that_may_only_read_holds_nothing() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "read");
    let said = here.act("hooks.hold", &[("computer", &far)]).unwrap_err().to_string();
    assert!(said.contains("may only read"), "{said}");
}
