use axum::extract::rejection::JsonRejection;
use serde::Serialize;
use serde_json::{Value, json};
use shed_ui_core::{Body, Item, Snapshot};

const HOME: &str = "Home is gone. Update this app.";
const LISTS: &str = "What works and what needs you stands in the list of threads";
const CARDS: &str = "Cards are gone. Update this app";

/// The snapshot with a line for the apps that still have Home. Those would call this service too old otherwise, or say that nothing runs and nothing waits.
#[derive(Debug, Serialize)]
pub struct WithHome {
    #[serde(flatten)]
    snapshot: Snapshot,
    home: Value,
}

impl From<Snapshot> for WithHome {
    fn from(snapshot: Snapshot) -> Self {
        let lists = json!({"id": "lists", "title": LISTS, "word": "Update"});
        let home = json!({"headline": {"text": HOME, "by": "shed-ui"}, "wrong": [lists]});
        Self { snapshot, home }
    }
}

/// An entry as every app can show it: a card has no buttons any more.
pub fn readable(item: Item) -> Item {
    match item.body {
        Body::Card(card) => Item {
            body: Body::Card(card.only_text()),
            ..item
        },
        _ => item,
    }
}

/// An entry for another computer, which may have cards or not: a card is a plain note there.
pub fn as_text(item: Item) -> Item {
    match item.body {
        Body::Card(card) => Item {
            body: Body::Note { text: card.text() },
            ..item
        },
        _ => item,
    }
}

/// What to say to a command that cannot be read, when it is one for a card.
pub fn refusal(why: &JsonRejection) -> Option<&'static str> {
    why.body_text().contains("unknown variant `board`").then_some(CARDS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_goes_to_another_computer_as_a_note() {
        let card = r#"{"id":7,"at":1,"type":"board","board":"b1","title":"Trip","thread":"t","written":5,"parts":[
            {"part":"count","name":"Bags","count":2},{"part":"button","name":"Go","push":{"say":"Look"}}]}"#;
        let sent = as_text(serde_json::from_str(card).unwrap());
        let text = "Trip\nBags: 2".to_owned();
        assert_eq!((sent.id, &sent.body), (7, &Body::Note { text }));
        assert_eq!(as_text(sent.clone()), sent);
    }
}
