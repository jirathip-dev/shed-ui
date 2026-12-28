use shed_ui_core::{sketch, web};

/// The web address a person means by what they typed.
#[uniffi::export]
#[must_use]
pub fn web_address(typed: &str) -> Option<String> {
    web::address(typed)
}

/// The whole page to load for the HTML an agent made.
#[uniffi::export]
#[must_use]
pub fn sketch_document(html: &str, dark: bool) -> String {
    sketch::document(html, dark)
}

/// Script that gives how high that page is.
#[uniffi::export]
#[must_use]
pub fn sketch_high() -> String {
    sketch::HIGH.to_owned()
}

/// Script that lets a finger choose an element of a page.
#[uniffi::export]
#[must_use]
pub fn pick_script() -> String {
    web::PICK.to_owned()
}

/// Script that lets a finger mark a part of the page.
#[must_use]
#[uniffi::export]
pub fn mark_script() -> String {
    web::MARK.to_owned()
}

/// Left, top, width and height of a marked part, and what to say of it.
#[derive(uniffi::Record)]
pub struct MarkedPart {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub text: String,
}

/// What a marked part left.
#[must_use]
#[uniffi::export]
pub fn marked_part(said: &str) -> Option<MarkedPart> {
    let web::Marked { rect, text } = web::marked(said)?;
    let [left, top, width, height] = rect;
    Some(MarkedPart {
        left,
        top,
        width,
        height,
        text,
    })
}

/// Script that gives the chosen element's description, or nothing yet.
#[uniffi::export]
#[must_use]
pub fn picked_script() -> String {
    web::PICKED.to_owned()
}
