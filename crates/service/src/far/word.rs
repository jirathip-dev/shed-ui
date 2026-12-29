use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use shed_ui_core::helpers::not_known;
use shed_ui_core::{Helper, Stand, mention};

use super::errand::{Entry, What};
use crate::db::Record;

/// Something that happened to a helper on another computer. It says that by itself, also when the helper left the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Word {
    pub helper: String,
    pub title: String,
    pub computer: String,
    pub on: String,
    pub thread: Option<String>,
    pub entry: Entry,
    /// The thread was stopped, so its agent is told when the person goes on.
    pub rests: bool,
}

impl Word {
    pub fn new(helper: &Helper, entry: Entry) -> Self {
        Self {
            helper: helper.id.clone(),
            title: helper.title.clone(),
            computer: helper.computer.clone(),
            on: helper.on.clone(),
            thread: helper.thread.clone(),
            entry,
            rests: helper.left,
        }
    }

    fn stands(&self, record: &Record) -> bool {
        let same = |h: &&Helper| h.id == self.helper && matches!(h.stand, Stand::NeedsYou | Stand::Failed);
        let errand = record.errands.get(&self.helper);
        record.thread.helpers.iter().any(|h| same(&h)) && errand.is_some_and(|e| e.heard == self.entry.n)
    }

    fn for_agent(&self, record: &Record) -> String {
        let (on, who) = (&self.on, format!("\u{201c}{}\u{201d} on {}", self.title, self.on));
        let thread = self.thread.as_deref().unwrap_or_default();
        let at = format!("(computer {}, thread {thread})", self.computer);
        let look = || format!("The tool threads with computer {} shows what is there", self.computer);
        match &self.entry.what {
            What::Asks if self.stands(record) => format!("{who} needs the person, who answers it there {at}"),
            What::Asks => format!("{who} needed the person, but that is over {at}"),
            What::Failed => format!("{who} failed. Read why with thread_read {at}"),
            What::Done => format!("{who} is done. Read its answer with thread_read {at}"),
            What::Stopped => format!("{who} was stopped there before it was done {at}"),
            What::Gone => format!("{who} is not there any more. It was deleted"),
            What::Never(words) if words.is_empty() => format!("{who} never started there, since nothing arrived"),
            What::Never(words) => {
                format!("{who} did not get your message \u{201c}{words}\u{201d}. It never arrived {at}")
            }
            What::Unknown(words) if words.is_empty() => format!("{who}: {}. {}", not_known(on), look()),
            What::Unknown(words) => {
                format!("{who}: not known whether your message \u{201c}{words}\u{201d} arrived {at}")
            }
        }
    }

    /// The same for the control thread, which cannot answer it from here either.
    pub fn for_control(&self, record: &Record) -> String {
        let on = &self.on;
        let to =
            |thread: &String| mention::link(&self.title, &format!("{}{}/{thread}", mention::FAR_LINK, self.computer));
        let who = self.thread.as_ref().map_or_else(|| self.title.clone(), to);
        let how = match (&self.entry.what, self.stands(record)) {
            (What::Asks, true) => format!("needs the person, who can answer it only on {on}"),
            (What::Asks, false) => "needed the person, but that is over".into(),
            (What::Never(words), _) if words.is_empty() => "never started there".into(),
            (What::Never(_), _) => "did not get a message that was sent to it".into(),
            (_, true) => "failed".into(),
            (_, false) => "failed, but that is over".into(),
        };
        format!("its agent {who} on {on} {how}")
    }
}

/// The message with this news for the agent that the helpers work for.
pub fn message(words: &[Word], record: &Record) -> String {
    let mut out = String::from("News of the agents that work for you on other computers:\n");
    for word in words {
        write!(out, "\n- {}", word.for_agent(record)).ok();
    }
    out.push_str(
        "\n\nGo on with what this thread's work needs because of it, or say in one line that nothing is needed.",
    );
    out
}
