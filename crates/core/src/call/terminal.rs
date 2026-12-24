use serde::{Deserialize, Serialize};

/// What to do with terminals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum TerminalCall {
    Open { thread: String },
    Run { thread: String, name: String },
    Watch { terminal: String },
    Write { terminal: String, text: String },
    Press { terminal: String, keys: Vec<String> },
    Resize { terminal: String, rows: u16, cols: u16 },
    Scrollback { terminal: String },
    Close { terminal: String },
}
