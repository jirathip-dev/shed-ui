use crate::own::Agent;
use crate::rig::{Rig, allow, kept, rig, serve, until};
use serde_json::json;
use shed_ui_core::{Board, BoardCall, Body, GitCall, Poke, Reply, Slab};

fn boards(rig: &Rig) -> Vec<Board> {
    let Reply::Boards { boards } = rig.call(BoardCall::List) else {
        panic!()
    };
    boards
}

fn shown(rig: &Rig, id: &str) -> Vec<Board> {
    let items = rig.detail(id).items.into_iter();
    let board = |body| match body {
        Body::Board(board) => Some(board),
        _ => None,
    };
    items.filter_map(|i| board(i.body)).collect()
}

fn poke(board: &Board, at: u32, name: &str, poke: Poke) -> BoardCall {
    BoardCall::Poke {
        board: board.id.clone(),
        at,
        name: name.into(),
        poke,
    }
}

#[test]
fn a_widget_is_written_ticked_pushed_and_removed() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    rig.turn(&id, "Make me a widget", "Sure");
    let agent = Agent::of(&rig, &id);
    let mut wants = json!({"title": "Trip", "parts": [
        {"part": "check", "name": "Passport"},
        {"part": "count", "name": "Bags", "count": 2},
        {"part": "button", "name": "Refresh", "push": {"say": "Look again"}},
    ]});
    let (fine, said) = agent.call("widget_save", &wants);
    assert!(fine, "{said}");
    let board = boards(&rig).remove(0);
    assert_eq!(board.thread, id);
    until("the card", || (shown(&rig, &id).len() == 1).then_some(()));

    rig.call(poke(&board, 0, "Passport", Poke::Tick(true)));
    rig.call(poke(&board, 1, "Bags", Poke::Add(3)));
    assert!(rig.session.call(poke(&board, 0, "Visa", Poke::Tick(true))).is_err());
    until("the count", || {
        matches!(shown(&rig, &id)[0].parts[1], Slab::Count { count: 5, .. }).then_some(())
    });
    let (_, seen) = agent.call("widgets", &json!({}));
    assert!(seen.contains(r#""on":true"#) && seen.contains(r#""count":5"#), "{seen}");

    rig.call(BoardCall::Push {
        board: board.id.clone(),
        at: 2,
        name: "Refresh".into(),
    });
    until("the message", || {
        rig.prompts().iter().any(|p| p.contains("Look again")).then_some(())
    });

    wants["id"] = json!(board.id);
    wants["parts"] = json!([{"part": "gauge", "name": "Packed", "percent": 75, "tone": "good"}]);
    assert!(agent.call("widget_save", &wants).0);
    until("both cards", || {
        let cards = shown(&rig, &id);
        (cards.len() == 2 && cards[0] == cards[1]).then_some(())
    });

    wants["parts"] = json!([{"part": "button", "name": "Go", "push": {"run": "nothing"}}]);
    assert!(!agent.call("widget_save", &wants).0);
    wants["parts"] = json!([{"part": "clock"}]);
    assert!(!agent.call("widget_save", &wants).0);

    let home = until("the card on Home", || {
        rig.session
            .store()
            .snapshot
            .home
            .clone()
            .filter(|h| !h.cards.is_empty())
    });
    assert_eq!(
        (home.cards[0].board.id.as_str(), home.cards[0].about.as_str()),
        (board.id.as_str(), "repo")
    );
    rig.act("home.card", &[("id", &board.id)]).unwrap();
    assert!(boards(&rig).is_empty() && !agent.call("widget_remove", &json!({"id": board.id})).0);
}

fn count(board: &Board) -> i64 {
    let count = |part: &Slab| match part {
        Slab::Count { count, .. } => Some(*count),
        _ => None,
    };
    board.parts.iter().find_map(count).unwrap()
}

#[test]
fn a_count_counts_once_when_the_disk_takes_only_the_card() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    rig.finish(&id, "Make me a widget", "Sure");
    let wants = json!({"title": "Trip", "parts": [{"part": "count", "name": "Bags", "count": 2}]});
    assert!(Agent::of(&rig, &id).call("widget_save", &wants).0);
    until("the card", || (shown(&rig, &id).len() == 1).then_some(()));
    let board = boards(&rig).remove(0);
    let disk = rig.refuse("INSERT ON items");
    let more = || {
        rig.hub
            .call_once(poke(&board, 0, "Bags", Poke::Add(1)).into(), "phone", "tap")
    };
    more().unwrap();
    more().unwrap();
    assert_eq!(count(&boards(&rig)[0]), 3);
    until("the count", || (count(&shown(&rig, &id)[0]) == 3).then_some(()));
    let there = |data: &std::path::Path| {
        let (hub, ..) = serve(&rig.shed, data);
        let items = hub.world().detail(&id).unwrap().items;
        let card = items.into_iter().find_map(|i| match i.body {
            Body::Board(board) => Some(count(&board)),
            _ => None,
        });
        card.unwrap()
    };
    let killed = kept(&rig);
    allow(&rusqlite::Connection::open(killed.join("shed-ui.sqlite")).unwrap());
    assert_eq!(there(&killed), 3);
    allow(&disk);
    rig.hub.world().catch_up().unwrap();
    let saved = rig.hub.world().db.items(&id).unwrap();
    let cards = saved
        .iter()
        .filter(|i| matches!(&i.body, Body::Board(b) if count(b) == 3));
    assert_eq!(cards.count(), 1);
}

#[test]
fn a_new_card_gets_the_entry_that_the_disk_did_not_take_and_stays_away_after_going_back() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    rig.finish(&id, "Make me a widget", "Sure");
    let disk = rig.refuse("INSERT ON items");
    let wants = json!({"title": "Trip", "parts": [{"part": "count", "name": "Bags", "count": 2}]});
    assert!(Agent::of(&rig, &id).call("widget_save", &wants).0);
    until("the card", || (shown(&rig, &id).len() == 1).then_some(()));
    let killed = kept(&rig);
    allow(&rusqlite::Connection::open(killed.join("shed-ui.sqlite")).unwrap());
    allow(&disk);
    let cards = |hub: &shed_ui_service::Hub| {
        let items = hub.world().detail(&id).unwrap().items;
        items.iter().filter(|i| matches!(i.body, Body::Board(_))).count()
    };
    for _ in 0..2 {
        let (hub, ..) = serve(&rig.shed, &killed);
        assert_eq!(cards(&hub), 1);
        let shown = hub.world().detail(&id).unwrap().items;
        assert_eq!(hub.world().db.items(&id).unwrap(), shown);
    }
    let (thread, item) = (id.clone(), rig.detail(&id).items[0].id);
    let forget = true;
    rig.call(GitCall::Rewind { thread, item, forget });
    assert_eq!((cards(&rig.hub), boards(&rig).len()), (0, 1));
}
