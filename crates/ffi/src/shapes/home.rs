use shed_ui_core::home::{Card, Happening, Headline, Tally};
use shed_ui_core::{Action, Board, Home, Stand};

#[uniffi::remote(Record)]
pub struct Home {
    pub headline: Headline,
    pub wrong: Vec<Happening>,
    pub now: Vec<Happening>,
    pub cards: Vec<Card>,
    pub done: Vec<Happening>,
    pub count: Tally,
    pub more: Tally,
}

#[uniffi::remote(Record)]
pub struct Headline {
    pub text: String,
    pub still: Option<String>,
    pub by: Option<String>,
    pub thread: Option<String>,
    pub at: Option<u64>,
    pub actions: Vec<Action>,
}

#[uniffi::remote(Record)]
pub struct Happening {
    pub id: String,
    pub stand: Stand,
    pub word: String,
    pub project: String,
    pub title: String,
    pub line: String,
    pub why: String,
    pub since: u64,
    pub thread: Option<String>,
    pub place: Option<String>,
    pub link: Option<String>,
    pub by: Option<String>,
    pub actions: Vec<Action>,
}

#[uniffi::remote(Record)]
pub struct Card {
    pub board: Board,
    pub about: String,
    pub actions: Vec<Action>,
}

#[uniffi::remote(Record)]
pub struct Tally {
    pub failed: u32,
    pub asking: u32,
    pub now: u32,
    pub done: u32,
}
