use shed_ui_core::{Approval, Arg, PageCall, Query, Questions, Tool, question, timeline};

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

/// What is chosen in the questions of an agent before the person does anything.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn questions_begin(questions: Questions) -> Vec<Arg> {
    questions.begin()
}

/// Whether the answers can be sent.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn questions_ready(questions: Questions, given: &[Arg]) -> bool {
    questions.ready(given)
}

/// The filled in values after a tap on an answer.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn query_tap(query: Query, given: &[Arg], id: &str) -> Vec<Arg> {
    query.tap(given, id)
}

#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn query_picked(query: Query, given: &[Arg], id: &str) -> bool {
    query.picked(given, id)
}

/// What is said in small under a question.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn query_note(questions: Questions, query: Query) -> String {
    questions.note(&query)
}

/// The name of the answer in own words among the filled in values.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn query_words(query: Query) -> Option<String> {
    query.words().map(str::to_owned)
}

/// What stands in the empty field for own words.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn query_hint(query: Query) -> String {
    query.hint().to_owned()
}

/// Whether this line of the conversation holds the question of this card.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn approval_is_note(approval: Approval, text: &str) -> bool {
    approval.is_note(text)
}

/// Whether this answer refuses a question, which is asked once more before it is sent.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn approval_refuses(approval: Approval, choice: &str) -> bool {
    approval.refuses(choice)
}

/// What the card of a question says on its buttons, and the line above it.
#[derive(uniffi::Record)]
pub struct CardText {
    pub send: String,
    pub hide: String,
    pub hide_request: String,
    pub refuse: String,
    pub sure: String,
    pub back: String,
    pub above: String,
}

#[uniffi::export]
#[must_use]
pub fn card_text() -> CardText {
    CardText {
        send: question::CARD.send.to_owned(),
        hide: question::CARD.hide.to_owned(),
        hide_request: question::CARD.hide_request.to_owned(),
        refuse: question::CARD.refuse.to_owned(),
        sure: question::CARD.sure.to_owned(),
        back: question::CARD.back.to_owned(),
        above: question::ASKED_ABOVE.to_owned(),
    }
}

/// What the line says that stands for a hidden card.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn approval_waits(approval: Approval) -> String {
    approval.waits().to_owned()
}

/// What is filled in under a name.
#[uniffi::export]
#[must_use]
pub fn filled(given: &[Arg], key: &str) -> String {
    question::filled(given, key).to_owned()
}

/// The filled in values with another one under this name.
#[uniffi::export]
#[must_use]
pub fn written(given: &[Arg], key: &str, value: &str) -> Vec<Arg> {
    question::written(given, key, value)
}

/// Sends the answers to the questions of an agent.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn approval_reply(approval: Approval, thread: &str, given: &[Arg]) -> PageCall {
    approval.reply(thread, given)
}

/// What goes on on a computer, in a few words. `since` is how the app writes since when it is asleep.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn station_about(station: shed_ui_core::Station, since: Option<String>) -> String {
    station.about(since.as_deref())
}
