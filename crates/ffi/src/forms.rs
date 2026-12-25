use shed_ui_core::{Tool, timeline};

#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn tool_ended(tool: Tool) -> bool {
    timeline::ended(&tool)
}

/// What is said above the output of a command when its beginning is not there.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn tool_left_out(tool: Tool) -> Option<String> {
    timeline::left_out(&tool)
}

/// The value of a field that takes several options, after a tap on `id`.
#[uniffi::export]
#[must_use]
pub fn toggled(value: &str, id: &str) -> String {
    shed_ui_core::page::toggled(value, id)
}

/// Whether a form asks for this field, seen from what is filled in so far.
#[uniffi::export]
#[must_use]
pub fn is_asked(input: &shed_ui_core::Input, filled: &[shed_ui_core::Arg]) -> bool {
    input.asked(filled)
}
