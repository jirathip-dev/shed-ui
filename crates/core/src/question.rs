use serde::{Deserialize, Serialize};

use crate::page::toggled;
use crate::timeline::Row;
use crate::{Approval, Arg, PageCall};

/// How the line in the conversation starts that holds the question of an agent.
pub const ASKED: &str = "The agent asked: ";

/// What that line says while the card with the whole question is open.
pub const ASKED_ABOVE: &str = "The agent asked a question";

/// What the card of a question says on its buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardWords {
    pub send: &'static str,
    pub hide: &'static str,
    pub hide_request: &'static str,
    pub refuse: &'static str,
    /// Asked before an answer is refused.
    pub sure: &'static str,
    pub back: &'static str,
}

/// The words of every card of a question.
pub const CARD: CardWords = CardWords {
    send: "Send answer",
    hide: "Hide the question",
    hide_request: "Hide the request",
    refuse: "Do not answer",
    sure: "Do not answer?",
    back: "Back",
};

/// What an agent asks the person, in parts that a screen can lay out. The same as in the text and options of its [`Approval`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Questions {
    /// What is said before the questions. Often empty.
    pub intro: String,
    /// What the conversation says was asked, when that is not the text of the card.
    pub line: String,
    pub all: Vec<Query>,
}

/// One question, with the answers it offers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Query {
    /// The name of what was chosen among the filled in values.
    pub key: String,
    pub text: String,
    /// A word or two for what it is about.
    pub label: String,
    pub picks: Vec<Pick>,
    /// Whether several of them can be chosen.
    pub several: bool,
    /// Whether the agent needs an answer to this one.
    pub needed: bool,
    /// What is chosen before the person does anything.
    pub chosen: String,
    /// The name of an answer in own words among the filled in values.
    pub own: Option<String>,
}

/// An answer that is offered, and what it means.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pick {
    pub id: String,
    pub name: String,
    pub about: String,
}

/// What is filled in under a name.
#[must_use]
pub fn filled<'a>(given: &'a [Arg], key: &str) -> &'a str {
    given.iter().rfind(|a| a.key == key).map_or("", |a| a.value.as_str())
}

/// The filled in values with another one under this name.
#[must_use]
pub fn written(given: &[Arg], key: &str, value: impl Into<String>) -> Vec<Arg> {
    let others = given.iter().filter(|a| a.key != key).cloned();
    let new = Arg {
        key: key.to_owned(),
        value: value.into(),
    };
    others.chain([new]).collect()
}

impl Query {
    #[must_use]
    pub fn picked(&self, given: &[Arg], id: &str) -> bool {
        filled(given, &self.key).split(',').any(|v| v == id)
    }

    /// The values after a tap on an answer. A second tap takes it back.
    #[must_use]
    pub fn tap(&self, given: &[Arg], id: &str) -> Vec<Arg> {
        let value = if self.several {
            toggled(filled(given, &self.key), id)
        } else if self.picked(given, id) {
            String::new()
        } else {
            id.to_owned()
        };
        written(given, &self.key, value)
    }

    /// The name of the answer in own words among the filled in values.
    #[must_use]
    pub fn words(&self) -> Option<&str> {
        if self.picks.is_empty() {
            Some(&self.key)
        } else {
            self.own.as_deref()
        }
    }

    /// What stands in the empty field for own words.
    #[must_use]
    pub const fn hint(&self) -> &'static str {
        if self.picks.is_empty() {
            "Your answer"
        } else {
            "Your own answer, or a note"
        }
    }

    fn answered(&self, given: &[Arg]) -> bool {
        let written = |key: &str| !filled(given, key).trim().is_empty();
        written(&self.key) || (!self.needed && self.own.as_deref().is_some_and(written))
    }
}

impl Questions {
    /// What is said in small under a question.
    #[must_use]
    pub fn note(&self, query: &Query) -> String {
        let label = Some(query.label.as_str()).filter(|l| !l.is_empty());
        let several = query.several.then_some("You can choose several");
        let needed = match (
            query.needed && (self.all.len() > 1 || query.own.is_some()),
            query.picks.is_empty(),
        ) {
            (false, _) => None,
            (true, true) => Some("Needs an answer"),
            (true, false) => Some("Needs a choice"),
        };
        let all: Vec<&str> = label.into_iter().chain(several).chain(needed).collect();
        all.join(" · ")
    }

    #[must_use]
    pub fn begin(&self) -> Vec<Arg> {
        let chosen = self.all.iter().filter(|q| !q.chosen.is_empty());
        chosen.fold(Vec::new(), |given, q| written(&given, &q.key, q.chosen.clone()))
    }

    /// Whether this can be sent: every question that needs an answer has one, and there is at least one.
    #[must_use]
    pub fn ready(&self, given: &[Arg]) -> bool {
        let mut needed = self.all.iter().filter(|q| q.needed);
        needed.all(|q| q.answered(given)) && self.all.iter().any(|q| q.answered(given))
    }
}

impl Approval {
    /// What the line says that stands for a hidden card.
    #[must_use]
    pub const fn waits(&self) -> &'static str {
        if self.questions.is_some() {
            "A question waits"
        } else {
            "The agent waits for your approval"
        }
    }

    /// Whether this line of the conversation holds the question of this card.
    #[must_use]
    pub fn is_note(&self, text: &str) -> bool {
        let Some((said, questions)) = text.strip_prefix(ASKED).zip(self.questions.as_ref()) else {
            return false;
        };
        said == if questions.line.is_empty() {
            self.tool.trim()
        } else {
            &questions.line
        }
    }

    /// Whether this answer refuses a question, which is asked once more before it is sent.
    #[must_use]
    pub fn refuses(&self, choice: &str) -> bool {
        self.options
            .iter()
            .any(|o| o.id == choice && o.id == "decline" && o.name == CARD.refuse)
    }

    /// Shortens that line while the card is open, so that the question is not there twice.
    pub fn shorten(&self, rows: &mut [Row]) {
        let noted = |row: &&mut Row| matches!(row, Row::Note { text, .. } if self.is_note(text));
        if let Some(Row::Note { text, .. }) = rows.iter_mut().rfind(noted) {
            ASKED_ABOVE.clone_into(text);
        }
    }

    /// Sends the answers to the questions of an agent.
    #[must_use]
    pub fn reply(&self, thread: &str, given: &[Arg]) -> PageCall {
        let args = written(given, "thread", thread);
        let args = written(&args, "asking", self.asking.to_string());
        PageCall::Act {
            act: "ask.fill".into(),
            args: written(&args, "ask", self.id.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colour() -> Query {
        let pick = |id: &str| Pick {
            id: id.into(),
            name: id.into(),
            ..Pick::default()
        };
        Query {
            key: "colour".into(),
            picks: vec![pick("0"), pick("1")],
            own: Some("other".into()),
            ..Query::default()
        }
    }

    #[test]
    fn a_tap_changes_the_choice_or_takes_it_back() {
        let one = colour();
        let given = one.tap(&one.tap(&[], "0"), "1");
        assert!(one.picked(&given, "1") && !one.picked(&given, "0"));
        assert_eq!(filled(&one.tap(&given, "1"), "colour"), "");
        let several = Query {
            several: true,
            ..colour()
        };
        let both = several.tap(&several.tap(&[], "0"), "1");
        assert_eq!(filled(&both, "colour"), "0,1");
        assert_eq!(filled(&several.tap(&both, "0"), "colour"), "1");
    }

    #[test]
    fn it_is_ready_with_one_answer_and_all_that_are_needed() {
        let size = Query {
            key: "size".into(),
            needed: true,
            chosen: "0".into(),
            own: None,
            ..colour()
        };
        let free = Questions {
            all: vec![colour()],
            ..Questions::default()
        };
        assert!(!free.ready(&free.begin()) && !free.ready(&written(&[], "other", " ")));
        assert!(free.ready(&written(&[], "other", "Green")));
        let both = Questions {
            all: vec![colour(), size.clone()],
            ..Questions::default()
        };
        assert!(both.ready(&both.begin()) && !both.ready(&colour().tap(&[], "1")));
    }

    #[test]
    fn a_needed_choice_is_not_replaced_by_own_words() {
        let ask = |needed| Questions {
            all: vec![Query { needed, ..colour() }],
            ..Questions::default()
        };
        let words = written(&[], "other", "Green");
        assert!(ask(false).ready(&words) && !ask(true).ready(&words));
        assert!(ask(true).ready(&colour().tap(&words, "0")));
        let text = Questions {
            all: vec![Query {
                key: "why".into(),
                ..Query::default()
            }],
            ..Questions::default()
        };
        assert!(!text.ready(&written(&[], "why", "  ")) && text.ready(&written(&[], "why", "So")));
    }

    #[test]
    fn a_note_says_what_is_expected() {
        let one = Query {
            label: "Colour".into(),
            several: true,
            needed: true,
            ..colour()
        };
        let two = Query {
            own: None,
            ..one.clone()
        };
        let alone = Questions {
            all: vec![two.clone()],
            ..Questions::default()
        };
        assert_eq!(alone.note(&two), "Colour · You can choose several");
        assert!(alone.note(&one).ends_with("Needs a choice"));
        let both = Questions {
            all: vec![one.clone(), colour()],
            ..Questions::default()
        };
        assert_eq!(both.note(&one), "Colour · You can choose several · Needs a choice");
        assert_eq!(both.note(&colour()), "");
    }

    #[test]
    fn the_line_of_an_open_question_is_short_and_older_ones_stay() {
        let note = |id, text: &str| Row::Note { id, text: text.into() };
        let same = format!("{ASKED}Which colour?");
        let mut rows = [note(1, &same), note(2, &same), note(3, "You answered")];
        let card = Approval {
            tool: "Which colour?".into(),
            questions: Some(Questions::default()),
            ..Approval::default()
        };
        card.shorten(&mut rows);
        assert_eq!(rows, [note(1, &same), note(2, ASKED_ABOVE), note(3, "You answered")]);
        let several = Approval {
            tool: "Before I go on".into(),
            questions: Some(Questions {
                line: "Which size? Which colour? Where?".into(),
                ..Questions::default()
            }),
            ..Approval::default()
        };
        assert!(several.is_note(&format!("{ASKED}Which size? Which colour? Where?")));
        assert!(!several.is_note(&format!("{ASKED}Which size? Where?")));
        assert!(
            !several.is_note(&format!("{ASKED}Before I go on")) && !several.is_note("Which size? Which colour? Where?")
        );
        assert!(!Approval::default().is_note(ASKED));
    }

    #[test]
    fn only_not_answering_a_question_is_asked_again() {
        let choice = |id: &str, name: &str| crate::Choice {
            id: id.into(),
            name: name.into(),
            ..crate::Choice::default()
        };
        let with = |id, name| Approval {
            options: vec![choice(id, name)],
            ..Approval::default()
        };
        assert!(with("decline", CARD.refuse).refuses("decline"));
        assert!(!with("decline", "Decline").refuses("decline") && !with("no", "No").refuses("no"));
    }

    #[test]
    fn an_older_app_reads_a_card_with_the_parts() {
        #[derive(Deserialize)]
        struct Old {
            tool: String,
            options: Vec<crate::Choice>,
        }
        let card = Approval {
            tool: "Which?".into(),
            asking: 1,
            options: vec![crate::Choice::default()],
            questions: Some(Questions {
                all: vec![colour()],
                ..Questions::default()
            }),
            ..Approval::default()
        };
        let old: Old = serde_json::from_str(&serde_json::to_string(&card).unwrap()).unwrap();
        assert_eq!((old.tool.as_str(), old.options.len()), ("Which?", 1));
    }

    #[test]
    fn a_card_without_the_parts_is_still_read() {
        let old = r#"{"id":"a1","tool":"Which?","detail":"","options":[]}"#;
        let card: Approval = serde_json::from_str(old).unwrap();
        assert_eq!(card.questions, None);
        assert_eq!(card.asking, 0);
        assert_eq!(serde_json::to_string(&card).unwrap(), old);
    }

    #[test]
    fn the_answers_go_out_with_the_thread_and_the_card() {
        let card = Approval {
            id: "a1".into(),
            asking: 7,
            ..Approval::default()
        };
        let PageCall::Act { act, args } = card.reply("t1", &colour().tap(&[], "1")) else {
            panic!("not an act")
        };
        let of = |key| filled(&args, key);
        assert_eq!(
            (act.as_str(), of("thread"), of("ask"), of("asking"), of("colour")),
            ("ask.fill", "t1", "a1", "7", "1")
        );
    }
}
