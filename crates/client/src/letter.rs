use serde::{Deserialize, Serialize};
use shed_ui_core::{BoardCall, Command, ThreadCall};

/// A file that goes with a message: already sent, or its bytes.
#[derive(Debug, Clone)]
pub struct Packed {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Something asked for while the service was away, sent once it is back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Letter {
    pub id: String,
    pub command: Command,
    /// The names of the files that still have to be sent.
    pub files: Vec<String>,
    /// Why the service refused it.
    pub refused: Option<String>,
}

impl Letter {
    /// The thread it is for; none: a new one.
    #[must_use]
    pub fn thread(&self) -> Option<&str> {
        match &self.command {
            Command::Thread(
                ThreadCall::Send { thread, .. }
                | ThreadCall::Settle { thread, .. }
                | ThreadCall::Snooze { thread, .. }
                | ThreadCall::SnoozeTill { thread, .. },
            ) => Some(thread),
            _ => None,
        }
    }

    /// The message in it, when it holds one.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match &self.command {
            Command::Thread(ThreadCall::Send { text, .. }) => Some(text),
            Command::Thread(ThreadCall::Start(start)) => Some(&start.text),
            _ => None,
        }
    }

    pub(crate) fn touches(&self) -> Touches<'_> {
        match &self.command {
            Command::Thread(ThreadCall::Start(start)) => start.beside.as_deref().map_or(Touches::New, Touches::Thread),
            Command::Board(BoardCall::Poke { board, .. }) => Touches::Card(board),
            _ => self.thread().map_or(Touches::Anything, Touches::Thread),
        }
    }

    pub(crate) fn enclose(&mut self, upload: String) {
        match &mut self.command {
            Command::Thread(ThreadCall::Send { files, .. }) => files.push(upload),
            Command::Thread(ThreadCall::Start(start)) => start.files.push(upload),
            _ => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Touches<'a> {
    New,
    Thread(&'a str),
    Card(&'a str),
    Anything,
}

impl Touches<'_> {
    pub(crate) fn meets(self, other: Self) -> bool {
        match (self, other) {
            (Self::Anything, _) | (_, Self::Anything) => true,
            (Self::New, _) | (_, Self::New) => false,
            _ => self == other,
        }
    }
}
