use std::collections::BTreeMap;

use shed_ui_core::crew::{TOOK_OVER, told};
use shed_ui_core::{Body, Hand, Item};

use crate::Error;
use crate::db::{Db, Record};

const LEARNED: &str = "crews";
const USUAL: [&str; 2] = ["claude-acp", "codex-acp"];
const LONGEST: usize = 200;

fn note(item: &Item) -> Option<&str> {
    match &item.body {
        Body::Note { text } => Some(text),
        _ => None,
    }
}

/// The agents that took over in these entries, in order.
pub fn within(items: &[Item]) -> Vec<Hand> {
    told(items.iter().filter_map(note), &USUAL.map(str::to_owned))
}

/// The agents that another computer names, or that the entries it sent tell of.
pub fn from_afar(agents: &[Hand], items: &[Item]) -> Vec<Hand> {
    let short = |text: &str| -> String { text.chars().filter(|c| !c.is_control()).take(LONGEST).collect() };
    let hand = |h: &Hand| Hand {
        agent: short(&h.agent),
        model: h.model.as_deref().map(short),
    };
    let named: Vec<Hand> = agents.iter().map(hand).filter(|h| !h.agent.is_empty()).collect();
    if named.is_empty() { within(items) } else { named }
}

impl Db {
    /// Learn once from the notes of older threads which agents they had.
    pub fn learn_crews(&mut self, records: &mut [Record]) -> Result<(), Error> {
        if self.get::<bool>(LEARNED)?.is_some() {
            return Ok(());
        }
        let mut notes: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (thread, item) in self.notes(TOOK_OVER)? {
            let text = note(&item).unwrap_or_default().to_owned();
            notes.entry(thread).or_default().push(text);
        }
        let mut known: Vec<String> = records.iter().map(|r| r.thread.agent.clone()).collect();
        known.extend(USUAL.map(str::to_owned));
        for record in records.iter_mut().filter(|r| r.thread.agents.is_empty()) {
            if let Some(notes) = notes.get(&record.thread.id) {
                record.thread.agents = told(notes.iter().map(String::as_str), &known);
                record.thread.sign_on();
                self.save(record, &[])?;
            }
        }
        self.set(LEARNED, &true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_from_an_older_computer_has_the_agents_its_notes_name() {
        let note = |text: &str| Item {
            id: 1,
            at: 1,
            body: Body::Note { text: text.into() },
        };
        let items = [note("Now with Codex"), note("Stopped"), note("Now with Claude")];
        let names = |hands: Vec<Hand>| hands.into_iter().map(|h| h.agent).collect::<Vec<_>>();
        assert_eq!(names(from_afar(&[], &items)), ["codex-acp", "claude-acp"]);
        let sent = Hand {
            agent: "codex\n-acp".into(),
            model: Some("m".repeat(900)),
        };
        let taken = from_afar(&[sent, Hand::default()], &items);
        assert_eq!((taken.len(), taken[0].agent.as_str()), (1, "codex-acp"));
        assert_eq!(taken[0].model.as_ref().map(String::len), Some(LONGEST));
    }
}
