use serde::{Deserialize, Serialize};
use shed_ui_core::{Access, Change};

use super::{Held, Out, Record};

/// The modes in which an agent asks before it acts. Every other one counts as full access, also one that nobody here knows.
pub const CALM: [&str; 3] = ["default", "plan", "read-only"];

/// Whether an agent asks before it acts in this mode.
pub fn is_calm(mode: &str) -> bool {
    CALM.contains(&mode)
}

/// What a message may do at an agent that acts without asking. It is written down when the message comes in, and only the person raises it later. What nobody wrote down has to ask first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Right {
    Person,
    Full,
    #[default]
    Asks,
}

impl Right {
    /// What is left of it over a link that allows only this much. Nobody is the person over there.
    pub fn min_of(self, link: Self) -> Self {
        if self == Self::Full && link == Self::Full {
            Self::Full
        } else {
            Self::Asks
        }
    }
}

impl From<Access> for Right {
    fn from(access: Access) -> Self {
        match access {
            Access::Ask => Self::Asks,
            Access::Full => Self::Full,
        }
    }
}

/// Who sends a prompt by itself.
#[derive(Debug, Clone)]
pub struct Sender {
    pub name: String,
    pub right: Right,
}

/// What is known of the agent of a thread beyond what the thread says.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Told {
    /// The access it was told and that shed did not report yet. Until then nobody knows what it may do.
    pub access: Option<Access>,
    /// The same for a mode.
    pub mode: Option<String>,
    /// The mode in which it was found to act without asking although nobody chose that here, until it reports another one. Empty when it names none, so that nobody knows.
    pub found: Option<String>,
    /// Earlier messages that it may still begin with, the oldest first, since nobody knows whether they arrived.
    pub late: Vec<Out>,
}

impl Told {
    /// Whether a message with these words may still come whose sender has to ask first.
    pub fn awaits(&self, words: &str) -> bool {
        self.late.iter().any(|o| o.prompt.asks() && o.says(words))
    }

    /// The same for any words.
    pub fn awaits_any(&self) -> bool {
        self.late.iter().any(|o| o.prompt.asks())
    }

    /// Its access is known now. A message that may still come has nothing to do with that.
    pub fn settle(&mut self) {
        *self = Self {
            late: std::mem::take(&mut self.late),
            ..Self::default()
        };
    }
}

impl Held {
    /// The same, from somebody who sends it by itself.
    pub fn sent_from(self, sender: Sender) -> Self {
        Self {
            right: sender.right,
            ..self.sent_by(sender.name)
        }
    }

    /// Whether its sender has to ask first.
    pub fn asks(&self) -> bool {
        self.right == Right::Asks
    }
}

impl Record {
    /// Whether nobody knows for sure what its agent may do now. It counts as the worse then: as full access for what it gets, as "ask first" for what it sends.
    pub fn unsure(&self) -> bool {
        self.may_full || self.told.access.is_some() || self.told.mode.is_some()
    }

    /// Whether its agent acts without asking, or may do so as far as is known here.
    pub fn goes_full(&self) -> bool {
        let mode = self.mode.as_deref().map(str::trim).filter(|m| !m.is_empty());
        let known = self.thread.most_access() == Access::Full || mode.is_some_and(|m| !is_calm(m));
        known || self.unsure() || self.told.found.is_some()
    }

    /// What its agent may do as a sender. It has full access only while nothing less was chosen, also when that is not set yet.
    pub fn sends_as(&self) -> Right {
        let full = self.thread.access == Access::Full && self.thread.next_access() == Access::Full;
        if full && !self.unsure() {
            Right::Full
        } else {
            Right::Asks
        }
    }

    /// Whether a prompt may not go by itself, since its sender has to ask first and the agent would not.
    pub fn bars(&self, prompt: &Held) -> bool {
        prompt.asks() && self.goes_full()
    }

    pub(super) fn bars_all(&mut self) {
        let full = self.goes_full();
        for held in &mut self.held {
            if held.barred {
                (held.by_hand, held.barred) = (full, full);
            } else if full && held.asks() && !held.by_hand {
                (held.by_hand, held.barred) = (true, true);
            }
        }
    }

    /// A prompt that the person sends now. One that waited for them, or that goes to an agent that acts without asking, is theirs from then on, since its sender may have to ask first by now.
    pub fn lets_go(&self, prompt: &Held) -> Held {
        let mut prompt = prompt.clone();
        prompt.link = None;
        if prompt.by_hand || self.goes_full() {
            prompt.by_hand &= !prompt.barred;
            (prompt.barred, prompt.right) = (false, Right::Person);
        }
        prompt
    }

    /// The same for one that waits, whatever held it.
    pub fn sent_by_hand(&self, prompt: &Held) -> Held {
        Held {
            by_hand: false,
            rests: false,
            ..self.lets_go(prompt)
        }
    }

    /// Note that a prompt begins a turn. One that waited goes as the person when they send it now, and then an earlier copy of it that may still come has their yes too.
    pub fn takes_in(&mut self, prompt: &Held, by_person: bool) -> Held {
        self.doubt.take_if(|o| o.prompt.is(prompt));
        let prompt = if by_person {
            self.lets_go(prompt)
        } else {
            prompt.clone()
        };
        self.guest = prompt.asks();
        self.told.late.retain(|o| prompt.asks() || !o.prompt.is(&prompt));
        self.take(&prompt);
        prompt
    }

    /// The message of this entry that is on its way to the agent.
    pub fn on_its_way(&self, item: u64) -> Option<&Held> {
        let out = self.out.iter().filter(|o| o.item == item).map(|o| &o.prompt);
        let joining = self.joining.iter().filter(|j| j.item == item).map(|j| &j.prompt);
        out.chain(joining).next()
    }

    /// Whether the agent may be given this access now. Full access waits for the end of a turn with a prompt whose sender has to ask first, also when that may still come.
    pub fn may_get(&self, change: &Change) -> bool {
        !self.guest && !self.told.awaits_any() || *change != Change::Access { access: Access::Full }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(right: Right) -> Held {
        Held::new("Delete it".into(), Vec::new()).sent_from(Sender {
            name: "agent a".into(),
            right,
        })
    }

    #[test]
    fn what_waits_from_who_asks_first_goes_by_itself_only_to_an_agent_that_asks() {
        let unsure = Held {
            by_hand: true,
            ..sent(Right::Asks)
        };
        let mut record = Record {
            held: vec![sent(Right::Asks), sent(Right::Full), unsure],
            ..Record::default()
        };
        let by_hand = |r: &Record| r.held.iter().map(|h| h.by_hand).collect::<Vec<_>>();
        record.thread.access = Access::Full;
        for _ in 0..2 {
            record.bars_all();
            assert_eq!(by_hand(&record), [true, false, true]);
        }
        let sent = record.lets_go(&record.held[0]);
        assert!(sent.right == Right::Person && !sent.by_hand);
        record.thread.access = Access::Ask;
        record.bars_all();
        assert_eq!(by_hand(&record), [false, false, true]);
        record.may_full = true;
        record.bars_all();
        assert_eq!(by_hand(&record), [true, false, true]);
    }

    #[test]
    fn what_is_not_known_for_sure_counts_as_full_access_for_what_comes_in() {
        let told = |access, mode: Option<&str>| Told {
            access,
            mode: mode.map(str::to_owned),
            ..Told::default()
        };
        let with = |told: Told, mode: Option<&str>| Record {
            told,
            mode: mode.map(str::to_owned),
            ..Record::default()
        };
        let asks = sent(Right::Asks);
        for free in [
            with(told(Some(Access::Ask), None), None),
            with(told(None, Some("default")), None),
            with(
                Told {
                    found: Some("auto".into()),
                    ..Told::default()
                },
                None,
            ),
            with(Told::default(), Some("acceptEdits")),
            with(Told::default(), Some("a mode of tomorrow")),
        ] {
            assert!(free.bars(&asks) && !free.bars(&sent(Right::Full)), "{free:?}");
        }
        for calm in [None, Some(""), Some("default"), Some("plan"), Some("read-only")] {
            assert!(!with(Told::default(), calm).bars(&asks), "{calm:?}");
        }
    }

    #[test]
    fn a_message_without_a_right_has_to_ask_first() {
        let old: Held = serde_json::from_str(r#"{"text": "later", "files": []}"#).unwrap();
        assert!(old.asks() && Held::default().asks());
        for right in [Right::Person, Right::Full, Right::Asks] {
            let text = serde_json::to_string(&sent(right)).unwrap();
            assert_eq!(serde_json::from_str::<Held>(&text).unwrap().right, right);
        }
    }

    #[test]
    fn one_tap_is_enough_also_when_the_sender_has_to_ask_first_by_now() {
        let record = Record {
            may_full: true,
            ..Record::default()
        };
        assert_eq!(record.lets_go(&sent(Right::Full)).right, Right::Person);
        assert_eq!(Record::default().lets_go(&sent(Right::Asks)).right, Right::Asks);
    }

    fn out(right: Right, text: &str) -> Out {
        Out {
            prompt: sent(right),
            text: Some(text.into()),
            ..Out::default()
        }
    }

    fn free(record: &Record) -> (bool, bool) {
        (record.may_get(&Change::Access { access: Access::Full }), record.guest)
    }

    #[test]
    fn sending_by_hand_ends_only_the_check_of_the_link() {
        let link = serde_json::from_str(r#"{"id":"1","level":"ask","by_hand":false}"#).ok();
        assert!(link.is_some());
        let prompt = Held {
            link,
            ..sent(Right::Asks)
        };
        let gone = Record::default().lets_go(&prompt);
        assert_eq!(gone, Held { link: None, ..prompt });
    }

    #[test]
    fn full_access_waits_until_an_earlier_message_that_may_still_come_is_settled() {
        for begins in ["the first", "the last", "a later one"] {
            let mut record = Record::default();
            record.doubts(Some(out(Right::Full, "zero")));
            assert_eq!(free(&record), (true, false));
            record.doubts(Some(out(Right::Asks, "one")));
            record.doubts(None);
            assert!(record.doubt.is_some(), "one that never went hides nothing");
            record.doubts(Some(out(Right::Full, "two")));
            record.told.settle();
            assert_eq!(free(&record), (false, false));
            match begins {
                "the first" => assert!(record.comes_late(" one\n").is_some()),
                "the last" => assert!(record.got(|_| true).is_some()),
                _ => {
                    record.out = Some(out(Right::Person, "three"));
                    record.begins();
                }
            }
            let first = begins == "the first";
            assert_eq!(free(&record), (!first, first), "{begins}");
            assert!(!record.told.awaits_any());
        }
    }

    #[test]
    fn the_same_words_of_somebody_else_do_not_hide_a_message_that_may_still_come() {
        let begins = |record: &mut Record, text: &str| {
            record.out = Some(out(Right::Full, text));
            record.begins();
            free(record)
        };
        for older in [Right::Asks, Right::Full] {
            let newer = if older == Right::Asks { Right::Full } else { Right::Asks };
            let mut record = Record::default();
            for right in [older, newer] {
                record.doubts(Some(out(right, "Continue")));
            }
            assert_eq!(record.comes_late("Continue").unwrap().prompt.right, older);
            assert_eq!(free(&record), (false, true));
            assert_eq!(record.told.awaits_any(), newer == Right::Asks, "the second may come");
            assert_eq!(begins(&mut record, "Else"), (true, false));
        }
        for known in [true, false] {
            let mut record = Record::default();
            record.doubts(Some(out(Right::Asks, "Continue")));
            record.out = Some(out(Right::Full, "Continue"));
            if !known {
                record.out = Some(Out {
                    prompt: Held {
                        text: "Continue".into(),
                        ..sent(Right::Full)
                    },
                    ..Out::default()
                });
            }
            assert!(!known || record.got(|_| true).is_some());
            record.begins();
            assert_eq!(free(&record), (false, true), "either of the two");
            assert_eq!(begins(&mut record, "Else"), (true, false));
        }
    }

    #[test]
    fn a_repeated_message_settles_nothing_that_was_sent_before_it() {
        let mut record = Record::default();
        record.doubts(Some(out(Right::Full, "Continue")));
        record.doubts(Some(out(Right::Asks, "Delete it")));
        record.out = Some(out(Right::Full, "Continue"));
        record.begins();
        assert_eq!(free(&record), (false, false), "it may have been the first");
    }

    #[test]
    fn of_two_with_the_same_words_and_other_files_both_go_on_waiting() {
        for (file, stays) in [("a.png", false), ("b.png", true)] {
            let mut record = Record::default();
            for file in ["a.png", file] {
                let mut one = out(Right::Person, "Review this");
                one.prompt.files = vec![file.into()];
                one.from = Some(0);
                record.held.push(one.prompt.clone());
                record.doubts(Some(one));
            }
            assert_eq!(record.comes_late("Review this").unwrap().stays(), stays);
            record.go_on();
            assert_eq!(record.first_free().is_none(), stays, "none goes again by itself");
        }
    }

    #[test]
    fn earlier_messages_that_come_one_after_the_other_each_count_for_their_turn() {
        let mut record = Record::default();
        for text in ["one", "two"] {
            record.doubts(Some(out(Right::Asks, text)));
        }
        record.out = Some(out(Right::Person, "three"));
        for text in ["one", "two"] {
            assert!(record.comes_late(text).is_some());
            record.passes();
            record.begins();
            assert_eq!(free(&record), (false, true), "{text}");
        }
        record.begins();
        assert_eq!(free(&record), (true, false), "the turn of the person");
        assert_eq!(record.joining, []);
    }

    #[test]
    fn a_message_in_doubt_of_an_older_service_counts_too() {
        let mut record = Record {
            doubt: Some(out(Right::Asks, "one")),
            ..Record::default()
        };
        for _ in 0..2 {
            record.name_prompts();
            assert_eq!(record.told.late.len(), 1);
        }
    }

    #[test]
    fn only_the_person_raises_the_right_of_a_message_that_begins_a_turn() {
        for by_person in [true, false] {
            let mut record = Record {
                may_full: true,
                ..Record::default()
            };
            let went = record.takes_in(&sent(Right::Asks), by_person);
            assert_eq!((went.asks(), record.guest), (!by_person, !by_person));
        }
    }
}
