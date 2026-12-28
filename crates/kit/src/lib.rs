mod breadth;
mod edit;
mod field;
mod icon;
mod logo;
mod over;
mod overlay;
mod parts;
mod passage;
mod picture;
mod reel;
mod span;
mod theme;
mod ties;
mod words;

pub use breadth::breadth;
pub use edit::Edit;
pub use field::{Change, Chip, Copy, Field, FieldEvent, Hold, Ink, Manner, Press, Touch};
pub use icon::{Icon, icon};
pub use logo::logo;
pub use over::over_group;
pub use overlay::{Side, beside, dialog, item, menu, menu_label, popover, toast};
pub use parts::{Kind, badge, button, dots, icon_button, meter, rule, segment, spinner, switch, tag, tip};
pub use passage::{Passage, selected, selected_from};
pub use picture::whole;
pub use reel::Reel;
pub use theme::{Appearance, MONO, ROUND, Relief, Theme, UI, alpha};
pub use ties::{ends_with, hand_on};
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
