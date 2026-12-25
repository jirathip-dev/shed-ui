use shed_ui_core::{Board, BoardCall, Poke, Push, Slab, Tone};

#[uniffi::remote(Record)]
pub struct Board {
    pub id: String,
    pub title: String,
    pub thread: String,
    pub written: u64,
    pub parts: Vec<Slab>,
}

#[uniffi::remote(Enum)]
pub enum Slab {
    Text {
        text: String,
        big: bool,
        tone: Tone,
    },
    Fact {
        name: String,
        value: String,
        tone: Tone,
    },
    Gauge {
        name: String,
        percent: u32,
        about: String,
        tone: Tone,
    },
    Check {
        name: String,
        on: bool,
    },
    Count {
        name: String,
        count: i64,
    },
    Button {
        name: String,
        push: Push,
    },
}

#[uniffi::remote(Enum)]
pub enum Push {
    Open(String),
    Say(String),
    Run(String),
}

#[uniffi::remote(Enum)]
pub enum Poke {
    Tick(bool),
    Add(i32),
}

#[uniffi::remote(Enum)]
pub enum BoardCall {
    List,
    Poke {
        board: String,
        at: u32,
        name: String,
        poke: Poke,
    },
    Push {
        board: String,
        at: u32,
        name: String,
    },
    Remove {
        board: String,
    },
}
