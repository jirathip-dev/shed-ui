use shed_ui_core::{Glass, GlassCall, Touch};

#[uniffi::remote(Enum)]
pub enum GlassCall {
    List { thread: String },
    Touch { id: String, how: Touch },
    Close { id: String },
}

#[uniffi::remote(Enum)]
pub enum Touch {
    Tap { x: u32, y: u32 },
    Drag { x: u32, y: u32, to_x: u32, to_y: u32 },
    Write { text: String },
    Press { key: String },
}

#[uniffi::remote(Record)]
pub struct Glass {
    pub id: String,
    pub name: String,
    pub about: String,
    pub buttons: Vec<String>,
    pub place: Option<String>,
}
