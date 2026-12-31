use std::cmp::Reverse;

use crate::crew::Hand;
use crate::deed::Stand;
use crate::needs::{Need, copy, shown};
use crate::{Status, Thread};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Row<'a> {
    pub thread: &'a Thread,
    pub over: Option<(Status, u64)>,
    pub seats: &'a [Seat<'a>],
    pub why: Option<Need<'a>>,
    pub left: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Seat<'a>(pub &'a str, pub Option<&'a str>);

impl Seat<'_> {
    pub fn hand(&self) -> Hand {
        Hand {
            agent: copy(self.0).to_owned(),
            model: self.1.map(str::to_owned),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    Open,
    Working,
    Settled,
    Snoozed,
}

impl Row<'_> {
    pub fn status(&self) -> Status {
        self.over.map_or(self.thread.status, |(status, _)| status)
    }

    fn at_work(&self) -> bool {
        let own = || self.thread.active() && !self.thread.settled;
        self.over.map_or_else(own, |(status, _)| status.busy())
    }

    pub fn section(&self) -> Section {
        let (thread, held) = (self.thread, self.status() == Status::Approval);
        if thread.snoozed.is_some() && !held {
            Section::Snoozed
        } else if self.at_work() && !held && !thread.pinned && thread.group.is_none() {
            Section::Working
        } else if (thread.settled || self.left) && !held {
            Section::Settled
        } else {
            Section::Open
        }
    }

    pub fn shown(&self) -> Thread {
        shown(self.thread, self.over, self.seats, self.why.as_ref())
    }

    pub fn works(&self) -> bool {
        self.at_work() && self.status() != Status::Approval
    }

    pub fn unseen(&self) -> bool {
        self.thread.unread && self.thread.finished.is_some()
    }

    pub fn urgent(&self) -> (bool, Reverse<u64>, &str) {
        let own = || {
            let (stand, since) = self.thread.stand();
            (stand == Stand::NeedsYou, since)
        };
        let over = self.over.map(|(status, since)| (status == Status::Approval, since));
        let (asks, since) = over.unwrap_or_else(own);
        (asks, Reverse(since), &self.thread.id)
    }
}
