use shed_ui_core::highlight::Token;
use shed_ui_core::markdown::{Block, Span};
use shed_ui_core::timeline::Row;
use shed_ui_core::{Edit, Step, Tool};

#[uniffi::remote(Enum)]
pub enum Row {
    User {
        id: u64,
        at: u64,
        text: String,
        files: Vec<String>,
    },
    Assistant {
        id: u64,
        text: String,
    },
    Worked {
        id: u64,
        label: String,
        open: bool,
    },
    Tools {
        id: u64,
        label: String,
        tools: Vec<Tool>,
        open: bool,
        running: bool,
    },
    Plan {
        id: u64,
        steps: Vec<Step>,
    },
    Note {
        id: u64,
        text: String,
    },
}

#[uniffi::remote(Record)]
pub struct Tool {
    pub call: String,
    pub title: String,
    pub kind: String,
    pub status: String,
    pub paths: Vec<String>,
    pub detail: String,
    pub edit: Option<Edit>,
    pub exit: Option<i32>,
    pub parent: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Edit {
    pub path: String,
    pub before: String,
    pub after: String,
}

#[uniffi::remote(Record)]
pub struct Step {
    pub text: String,
    pub status: String,
}

#[uniffi::remote(Enum)]
pub enum Token {
    Plain,
    Keyword,
    Text,
    Comment,
    Number,
    Type,
}

#[uniffi::remote(Record)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum Block {
    Heading {
        level: u8,
        spans: Vec<Span>,
    },
    Text {
        spans: Vec<Span>,
        quote: bool,
    },
    Item {
        depth: u8,
        marker: String,
        spans: Vec<Span>,
    },
    Code {
        language: String,
        text: String,
    },
    Table {
        head: Vec<Vec<Span>>,
        rows: Vec<Vec<Vec<Span>>>,
    },
    Rule,
}
