use crate::own::Agent;
use crate::rig::{Rig, rig, rows, until};
use serde_json::json;
use shed_ui_core::{Board, BoardCall, Body, Poke, Reply, Slab};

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
    let agent = Agent::of(&rig, 0);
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

    let page = rig.page("widgets");
    assert_eq!(rows(&page)[0].thread.as_deref(), Some(id.as_str()));
    rig.act("widgets.remove", &[("id", &board.id)]).unwrap();
    assert!(boards(&rig).is_empty() && !agent.call("widget_remove", &json!({"id": board.id})).0);
}
