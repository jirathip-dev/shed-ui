use shed_ui_core::{Limit, LimitCall};

#[uniffi::remote(Enum)]
pub enum LimitCall {
    Resume { thread: String },
    AtReset { thread: String, resume: bool },
}

#[uniffi::remote(Record)]
pub struct Limit {
    pub since: u64,
    pub resets: Option<u64>,
    pub resume: Option<u64>,
}
