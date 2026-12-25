use shed_ui_core::{BrowserCall, Did, Port};

#[uniffi::remote(Enum)]
pub enum BrowserCall {
    Ports { thread: String },
    Stop { thread: String, port: u16 },
    Take { id: String },
    Did { id: String, did: Did },
}

#[uniffi::remote(Record)]
pub struct Did {
    pub url: String,
    pub text: String,
    pub upload: Option<String>,
    pub error: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Port {
    pub port: u16,
    pub program: String,
    pub folder: String,
    pub here: bool,
}
