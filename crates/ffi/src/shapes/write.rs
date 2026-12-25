use shed_ui_core::WriteCall;

#[uniffi::remote(Enum)]
pub enum WriteCall {
    Tidy { text: String, before: String },
    Words,
    Hear { upload: String, language: String },
    Dismiss { thread: String },
    Hide { thread: Option<String>, text: String },
}
