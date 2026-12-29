use shed_ui_core::{Warning, warning};

/// The warnings this app did not show yet, where `seen` is what [`warnings_remember`] answered last, or nothing.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn warnings_fresh(seen: &str, warnings: Vec<Warning>) -> Vec<Warning> {
    warning::fresh(seen, &warnings)
}

/// `seen` with the warnings that were shown, for the app to keep; `all` are those that last now.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn warnings_remember(seen: &str, shown: Vec<Warning>, all: Vec<Warning>) -> String {
    warning::remember(seen, &shown, &all)
}

/// What the row of the settings says in amber that leads to this page, as long as something is wrong there.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn warning_below(place: &str, warnings: Vec<Warning>) -> Option<String> {
    warning::below(place, &warnings)
}
