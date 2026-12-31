use std::path::Path;

use reqwest::StatusCode;
use reqwest::blocking::Client;
use rusqlite::Connection;
use serde_json::{Value, json};
use shed_ui_core::timeline::{Noise, Row, rows};
use shed_ui_core::{Body, Reach, Slab, ThreadCall};

use crate::rig::{WAIT, kept, rig, serve};

const CARD: &str = r#"{"board":"b1","title":"Trip","thread":"T","written":5,"parts":[
    {"part":"check","name":"Passport","on":true},{"part":"count","name":"Bags","count":2},
    {"part":"button","name":"Refresh","push":{"say":"Look again"}}]}"#;
const TEXT: &str = "Trip\nPassport: done\nBags: 2";

fn open(data: &Path) -> Connection {
    let disk = Connection::open(data.join("shed-ui.sqlite")).unwrap();
    disk.busy_timeout(WAIT).unwrap();
    disk
}

fn saved(data: &Path) -> Vec<(String, String)> {
    let disk = open(data);
    let all = "SELECT key, json FROM kv WHERE key IN ('home', 'boards', 'cards without an entry')
               UNION ALL SELECT 'item', json FROM items WHERE json LIKE '%\"type\":\"board\"%' ORDER BY key";
    let mut query = disk.prepare(all).unwrap();
    let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
    rows.map(Result::unwrap).collect()
}

#[test]
fn what_was_saved_for_home_and_the_cards_stays_and_an_old_conversation_reads_as_text() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    rig.finish(&id, "Fix the login page", "Done");
    let data = kept(&rig);
    let card = CARD.replace("\"T\"", &format!("\"{id}\""));
    let mut item: Value = serde_json::from_str(&card).unwrap();
    (item["type"], item["id"], item["at"]) = (json!("board"), json!(900), json!(5));
    let home = json!({"headline": {"text": "Calm", "by": {"name": "Control"}, "at": 5, "until": u32::MAX, "knew": []},
        "lines": {}, "entries": [{"id": "e", "wrong": true, "title": "Release", "until": u32::MAX}], "cards": {}});
    let entries = [
        ("home", home.to_string()),
        ("boards", format!("[{card}]")),
        ("cards without an entry", json!(["b1"]).to_string()),
    ];
    let disk = open(&data);
    for (key, json) in &entries {
        disk.execute("INSERT INTO kv (key, json) VALUES (?1, ?2)", [key, json.as_str()])
            .unwrap();
    }
    disk.execute(
        "INSERT INTO items (thread, id, json) VALUES (?1, 900, ?2)",
        [&id, &item.to_string()],
    )
    .unwrap();
    drop(disk);
    let before = saved(&data);
    assert_eq!(before.len(), 4);

    for _ in 0..2 {
        let (hub, _url, session, _runtime) = serve(&rig.shed, &data);
        session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
        let detail = session.store().details[&id].clone();
        let cards: Vec<_> = detail
            .items
            .iter()
            .filter_map(|i| {
                if let Body::Card(card) = &i.body {
                    Some(card)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(cards.len(), 1);
        assert!(cards[0].parts.iter().all(|p| matches!(p, Slab::Text { .. })));
        let shown = rows(&detail.items, &std::collections::BTreeSet::new(), Noise::All);
        let note = Row::Note {
            id: 900,
            text: TEXT.into(),
        };
        assert!(shown.contains(&note), "{shown:?}");
        assert_eq!(session.store().snapshot.warnings, []);
        assert_eq!(session.store().need_you(&Reach::Here).count, 0);
        hub.edit(&id, |r| r.thread.title = "Trip".into()).unwrap();
        hub.world().catch_up().unwrap();
        assert_eq!(saved(&data), before);
    }
}

#[test]
fn a_card_that_was_saved_but_not_yet_in_its_conversation_is_not_lost() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    rig.finish(&id, "Fix the login page", "Done");
    let data = kept(&rig);
    let card = CARD.replace("\"T\"", &format!("\"{id}\""));
    let mut item: Value = serde_json::from_str(&card).unwrap();
    (item["type"], item["id"], item["at"]) = (json!("board"), json!(900), json!(5));
    let later = card.replace("\"count\":2", "\"count\":3");
    let missed = card.replace("\"b1\"", "\"b2\"").replace("Trip", "Way back");
    let gone = card.replace("\"b1\"", "\"b3\"");
    let disk = open(&data);
    for (key, json) in [
        ("boards", format!("[{later},{missed},{gone},7]")),
        ("cards without an entry", json!(["b2"]).to_string()),
    ] {
        disk.execute("INSERT INTO kv (key, json) VALUES (?1, ?2)", [key, json.as_str()])
            .unwrap();
    }
    disk.execute(
        "INSERT INTO items (thread, id, json) VALUES (?1, 900, ?2)",
        [&id, &item.to_string()],
    )
    .unwrap();
    drop(disk);
    let want = [TEXT.replace('2', "3"), TEXT.replace("Trip", "Way back")];
    for _ in 0..2 {
        let (hub, ..) = serve(&rig.shed, &data);
        let cards = hub
            .world()
            .db
            .items(&id)
            .unwrap()
            .into_iter()
            .filter_map(|i| match i.body {
                Body::Card(card) => Some((i.id, card.text())),
                _ => None,
            });
        let cards: Vec<_> = cards.collect();
        assert_eq!(cards, [(900, want[0].clone()), (901, want[1].clone())]);
        let shown = hub.world().detail(&id).unwrap().items;
        assert_eq!(shown.iter().filter(|i| matches!(i.body, Body::Card(_))).count(), 2);
    }
}

#[test]
fn an_app_that_still_has_home_and_cards_is_told_to_update() {
    let rig = rig();
    let token = std::fs::read_to_string(rig.dir.path().join("data/token")).unwrap();
    let web = Client::builder().no_proxy().build().unwrap();
    let at = |path: &str| format!("{}/api/v1/{path}", rig.url);
    let sent = web.get(at("snapshot")).bearer_auth(&token).send().unwrap();
    let snapshot: Value = sent.json().unwrap();
    assert_eq!(snapshot["home"]["headline"]["text"], "Home is gone. Update this app.");
    let wrong = &snapshot["home"]["wrong"][0];
    assert_eq!(
        wrong["title"],
        "What works and what needs you stands in the list of threads"
    );
    assert!(snapshot["threads"].is_array() && snapshot["host"].is_string());

    let ask = |body: Value| {
        let sent = web.post(at("call")).bearer_auth(&token).json(&body).send().unwrap();
        (sent.status(), sent.text().unwrap())
    };
    let poke = json!({"area": "board", "do": "poke", "board": "b1", "at": 0, "name": "Visa", "poke": {"tick": true}});
    for body in [poke, json!({"area": "board", "do": "list"})] {
        let (status, said) = ask(body);
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(said, json!({"error": "Cards are gone. Update this app"}).to_string());
    }
    let (status, said) = ask(json!({"area": "tomorrow", "do": "list"}));
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(said.starts_with("Failed to deserialize"), "{said}");
}
