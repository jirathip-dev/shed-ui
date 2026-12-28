use shed_ui_core::{Cell, TerminalCall};

#[uniffi::remote(Enum)]
pub enum TerminalCall {
    Open { thread: String },
    Run { thread: String, name: String },
    Watch { terminal: String },
    Look { terminals: Vec<String>, turn: u64 },
    Write { terminal: String, text: String },
    Press { terminal: String, keys: Vec<String> },
    Resize { terminal: String, rows: u16, cols: u16 },
    Scrollback { terminal: String },
    Close { terminal: String },
}

#[uniffi::remote(Record)]
pub struct Cell {
    pub text: String,
    pub fg: Option<String>,
    pub bg: Option<String>,
    pub bold: bool,
    pub inverse: bool,
}
