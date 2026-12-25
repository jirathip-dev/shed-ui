use shed_ui_core::graph::{Graph, GraphKind, Series, Spot};
use shed_ui_core::highlight::Token;
use shed_ui_core::markdown::{Block, Span};
use shed_ui_core::tex::{Math, Sign};
use shed_ui_core::timeline::{Noise, Row};
use shed_ui_core::{Applet, Board, Edit, Sketch, Step, Tool};

#[uniffi::remote(Enum)]
pub enum Noise {
    All,
    Failed,
    Quiet,
    Zen,
}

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
    Sketch {
        id: u64,
        sketch: Sketch,
    },
    Applet {
        id: u64,
        applet: Applet,
    },
    Chart {
        id: u64,
        chart: Graph,
    },
    Board {
        id: u64,
        board: Board,
    },
}

#[uniffi::remote(Record)]
pub struct Sketch {
    pub title: String,
    pub file: String,
    pub words: String,
}

#[uniffi::remote(Enum)]
pub enum GraphKind {
    Bars,
    Lines,
}

#[uniffi::remote(Record)]
pub struct Graph {
    pub title: String,
    pub shape: GraphKind,
    pub names: Vec<String>,
    pub named: Vec<u32>,
    pub series: Vec<Series>,
    pub marks: Vec<Spot>,
    pub zero: u32,
}

#[uniffi::remote(Record)]
pub struct Series {
    pub name: String,
    pub points: Vec<Spot>,
}

#[uniffi::remote(Record)]
pub struct Spot {
    pub at: u32,
    pub label: String,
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
    pub output: String,
    pub cut: u64,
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
    Formula {
        tex: String,
    },
    Picture {
        path: String,
        name: String,
    },
    Rule,
}

#[uniffi::remote(Enum)]
pub enum Sign {
    Letter,
    Plain,
    Name,
    Under,
    Between,
    Comma,
    Large,
}

#[uniffi::remote(Enum)]
pub enum Math {
    Symbol {
        text: String,
        sign: Sign,
    },
    Space {
        width: u8,
    },
    Row {
        items: Vec<Math>,
    },
    Fraction {
        over: Vec<Math>,
        under: Vec<Math>,
        bar: bool,
    },
    Root {
        index: Vec<Math>,
        body: Vec<Math>,
    },
    Script {
        base: Vec<Math>,
        up: Vec<Math>,
        under: Vec<Math>,
    },
    Stack {
        base: Vec<Math>,
        over: Vec<Math>,
        under: Vec<Math>,
    },
    Accent {
        mark: String,
        body: Vec<Math>,
    },
    Fence {
        open: String,
        body: Vec<Math>,
        close: String,
    },
    Grid {
        rows: Vec<Vec<Vec<Math>>>,
        equations: bool,
    },
}
