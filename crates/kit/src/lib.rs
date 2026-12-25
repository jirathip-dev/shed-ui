mod edit;
mod field;
mod icon;
mod overlay;
mod parts;
mod passage;
mod picture;
mod span;
mod theme;
mod words;

pub use edit::Edit;
pub use field::{Change, Copy, Field, FieldEvent, Hold, Ink, Manner, Press, Touch};
pub use icon::{Icon, icon};
pub use overlay::{Side, dialog, item, menu, menu_label, popover, toast};
pub use parts::{Kind, badge, button, dots, icon_button, meter, rule, segment, spinner, switch, tag, tip};
pub use passage::{Passage, selected, selected_from};
pub use picture::whole;
pub use theme::{Appearance, MONO, Theme, UI, alpha};
pub use words::{Words, matches, point_away, point_out, pointed, seek};

/// Bind the text field's keys. Call again after clearing the app's keys.
pub fn bind(cx: &mut gpui::App) {
    field::bind(cx);
}

/// Bind the text field's keys and set the first theme. Call once before opening a window.
pub fn init(cx: &mut gpui::App) {
    field::bind(cx);
    cx.set_global(Theme::dark());
}
