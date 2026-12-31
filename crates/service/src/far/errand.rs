use serde::{Deserialize, Serialize};
use shed_ui_core::{Helper, Stand, Status, Thread};

use super::seen::Found;
use crate::calls::free;
use crate::control::Kind;
use crate::db::{Record, new_key};

/// For how long something may be on its way there before it counts as lost.
pub const LATE: u64 = 5 * 60;
const KEPT: usize = 200;

/// What happened to a thread that another computer started. The last three are found out here: it was deleted there, or what was sent in these words never arrived, or nobody can say whether it did. A start has no words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Asks,
    Failed,
    Done,
    Stopped,
    Gone,
    Never(String),
    Unknown(String),
}

/// One event of a thread, under a number that no other one has. A later one has a higher number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub n: u64,
    /// The turn it was in.
    pub turn: u64,
    pub what: What,
}

/// Something that was sent there and of which nobody said yet that it arrived. It is saved under its name before it goes, and never sent again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    pub name: String,
    pub words: String,
    pub at: u64,
}

/// What the service knows of a helper on another computer that the apps need not.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Errand {
    pub open: Vec<Sent>,
    /// How its computer said last that it stands.
    pub seen: Stand,
    /// The last event of its log that was taken in.
    pub heard: u64,
    /// The first event that the agent here has not read itself.
    pub unread: u64,
    /// The turn that was stopped from here.
    pub halted: Option<u64>,
}

impl Entry {
    fn new(what: What, turn: u64) -> Self {
        let n = new_key();
        Self { n, turn, what }
    }

    fn of(stand: Stand, turn: u64) -> Option<Self> {
        let what = match stand {
            Stand::NeedsYou => What::Asks,
            Stand::Failed => What::Failed,
            Stand::Done => What::Done,
            Stand::Stopped => What::Stopped,
            _ => return None,
        };
        Some(Self::new(what, turn))
    }

    /// Whether it was found out here and is in no log.
    pub const fn found_out(&self) -> bool {
        matches!(self.what, What::Gone | What::Never(_) | What::Unknown(_))
    }
}

impl What {
    /// What the control thread hears of it, if anything. That a helper is done is told to nobody else, as with those here.
    pub const fn kind(&self) -> Option<Kind> {
        match self {
            Self::Asks => Some(Kind::Asks),
            Self::Failed | Self::Never(_) => Some(Kind::Fails),
            Self::Done | Self::Stopped | Self::Gone | Self::Unknown(_) => None,
        }
    }
}

impl Errand {
    /// Whether the agent here still has to be told of an event.
    pub fn untold(&self, entry: &Entry) -> bool {
        let ours = entry.what == What::Stopped && self.halted == Some(entry.turn);
        !ours && (entry.found_out() || entry.n >= self.unread)
    }

    fn late(&mut self, old: bool, now: u64) -> Vec<Entry> {
        let late = self.open.extract_if(.., |s| now.saturating_sub(s.at) > LATE);
        let what = if old { What::Unknown } else { What::Never };
        late.map(|s| Entry::new(what(s.words), 0)).collect()
    }

    fn stands_now(&mut self, stand: Stand, n: u64) -> Vec<Entry> {
        let new = Entry::of(stand, 0).filter(|_| self.seen != stand);
        (self.heard, self.unread) = (n, 0);
        new.map(|e| Entry { n, ..e }).into_iter().collect()
    }

    /// Take in what its computer says of it, or that it has nothing under that name. Returns what is new. An `old` computer has no log and can't say what arrived. One whose numbers went back is taken as it stands now.
    pub fn learn(&mut self, helper: &mut Helper, found: Option<Found>, old: bool, now: u64) -> Vec<Entry> {
        let unknown = |out: &[Entry]| out.iter().any(|e| matches!(e.what, What::Unknown(_)));
        let Some(Found {
            sight,
            secs,
            log,
            last,
            took,
        }) = found
        else {
            let out = if helper.thread.take().is_some() {
                self.open.clear();
                vec![Entry::new(What::Gone, 0)]
            } else {
                self.late(old, now)
            };
            if !out.is_empty() {
                (helper.stand, helper.since) = (Stand::Failed, now);
                helper.unknown = unknown(&out);
            }
            return out;
        };
        self.open.retain(|s| !took.contains(&s.name));
        let mut out = if old && self.seen == sight.stand {
            Vec::new()
        } else if old || last < self.heard {
            self.stands_now(sight.stand, if old { new_key() } else { last })
        } else {
            let new = log.into_iter().filter(|e| e.n > self.heard).collect();
            self.heard = last;
            new
        };
        out.extend(self.late(old, now));
        self.seen = sight.stand;
        let waits = sight.stand.over() && !self.open.is_empty();
        let stand = if waits { Stand::Starting } else { sight.stand };
        if helper.thread.is_none() || helper.stand != stand {
            helper.since = now.saturating_sub(secs);
        } else if out.iter().any(|e| e.what == What::Asks) {
            helper.since = now;
        }
        (helper.thread, helper.turn, helper.stand) = (Some(sight.thread), sight.turn, stand);
        (helper.title, helper.agent, helper.model) = (sight.title, sight.agent, sight.model);
        helper.unknown = stand.over() && (helper.unknown || unknown(&out));
        out
    }
}

impl Record {
    /// How the thread stands for the computer that started it. It is over only when it rests: nothing runs or is queued, and it does not go on by itself later.
    pub fn outlook(&self) -> Stand {
        let (stand, limit) = (self.thread.outcome().0, self.thread.limit.as_ref());
        let limit = limit.filter(|_| free(self));
        if !stand.over() {
            stand
        } else if self.goes_on().is_some() || limit.is_some_and(|l| l.resume.is_some()) {
            Stand::Working
        } else if limit.is_some() {
            Stand::NeedsYou
        } else if self.began == 0 && stand == Stand::Stopped {
            Stand::Done
        } else {
            stand
        }
    }

    /// Note for the thread or the computer that started it when it stands another way than it did as `was`, or when it asks something new.
    pub fn logs(&mut self, was: &Thread, asks: bool) {
        let hand = self.is_hand();
        if !hand && (self.by.is_none() || self.thread.parent.is_some()) {
            return;
        }
        let stand = self.outlook();
        if hand {
            let before = Some(was.outcome().0).filter(|s| self.began != 0 || *s != Stand::Stopped);
            self.shown.get_or_insert(before.unwrap_or(Stand::Done));
        }
        let named = self.began != 0 && self.ties.hushed == self.began;
        let hushed = hand && named && self.thread.status != Status::Approval;
        let turned = self.shown.replace(stand) != Some(stand);
        let new = Entry::of(stand, self.began).filter(|e| turned || asks && e.what == What::Asks);
        let new = new.filter(|e| !(hushed && matches!(e.what, What::Stopped | What::Asks)));
        self.log.extend(new);
        let old = self.log.len().saturating_sub(KEPT);
        self.log.drain(..old);
    }
}
