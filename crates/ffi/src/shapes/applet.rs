use shed_ui_core::applet::{Taken, Told, Wanted};
use shed_ui_core::{Applet, AppletCall};

#[uniffi::remote(Record)]
pub struct Applet {
    pub title: String,
    pub server: String,
    pub file: String,
}

#[uniffi::remote(Enum)]
pub enum AppletCall {
    Ask {
        thread: String,
        file: String,
        body: String,
        sure: bool,
    },
}

#[uniffi::remote(Record)]
pub struct Told {
    pub answer: Option<String>,
    pub question: Option<String>,
    pub link: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Wanted {
    pub id: u64,
    pub method: String,
    pub mode: Option<String>,
    pub body: String,
}

#[uniffi::remote(Record)]
pub struct Taken {
    pub high: u32,
    pub asks: Vec<Wanted>,
}

/// The whole page to load for a view that a server gave.
#[uniffi::export]
#[must_use]
pub fn applet_page(kept: &str, dark: bool) -> Option<String> {
    shed_ui_core::applet::page(kept, dark, true)
}

/// Script that gives what [`applet_taken`] reads.
#[uniffi::export]
#[must_use]
pub fn applet_take() -> String {
    shed_ui_core::applet::TAKE.to_owned()
}

/// What a view did since the last look.
#[uniffi::export]
#[must_use]
pub fn applet_taken(text: &str) -> Option<Taken> {
    shed_ui_core::applet::taken(text)
}

/// Script that answers a view's request.
#[uniffi::export]
#[must_use]
pub fn applet_give(id: u64, answer: &str) -> String {
    shed_ui_core::applet::give(id, answer)
}

/// The answer to a request that failed or was declined.
#[uniffi::export]
#[must_use]
pub fn applet_refusal(why: &str) -> String {
    shed_ui_core::applet::refusal(why)
}

/// The answer to a request for another size.
#[uniffi::export]
#[must_use]
pub fn applet_sized(whole: bool) -> String {
    shed_ui_core::applet::sized(whole)
}

/// Script that shows a view dark or light.
#[uniffi::export]
#[must_use]
pub fn applet_look(dark: bool) -> String {
    shed_ui_core::applet::look(dark)
}

/// Script that lets a view fill its place, or be as high as it likes.
#[uniffi::export]
#[must_use]
pub fn applet_fill(whole: bool) -> String {
    shed_ui_core::applet::fill(whole)
}
