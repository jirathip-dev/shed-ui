use std::sync::Arc;

use shed_client::Calls as _;
use shed_client::proto::AcpSession;
use shed_ui_core::{Access, Body, Change, Kept, Reply};

use super::turn::policy;
use crate::db::{Record, Told};
use crate::hub::{Hub, World};
use crate::{Error, fail, now};

const OLDER: &str = "With full access the agent acts without asking, also on what was said here before. That can be messages \
                     of agents and links that have to ask first, and answers of helpers. New messages of those wait for you";
pub(super) const LATE: &str = "An earlier message may still reach the agent, and its sender has to ask first. Write to the agent, \
                               then change this";
pub(super) const FULL: Change = Change::Access { access: Access::Full };

pub(super) const fn named(access: Access) -> &'static str {
    match access {
        Access::Ask => "Ask first",
        Access::Full => "Full access",
    }
}

fn of_access(access: Access) -> Kept {
    Kept {
        name: named(access).to_owned(),
        change: Change::Access { access },
        at: now(),
        ..Kept::default()
    }
}

impl Record {
    /// Have the access of the thread wait for the agent for as long as nobody knows what the agent has and nothing else was chosen.
    pub fn settles_access(&mut self) {
        self.may_full &= self.thread.access == Access::Ask;
        if self.unsure() && self.kept_access().is_none() {
            self.thread.keep(Kept {
                keeps_mode: true,
                ..of_access(self.thread.access)
            });
        }
    }

    pub(super) fn settles(&self, change: &Change, runs: bool) -> Result<(), Error> {
        if self.thread.active() {
            return fail("Wait for the turn to end, then change this");
        }
        if runs && *change == FULL && self.thread.access == Access::Ask && self.told.awaits_any() {
            return fail(LATE);
        }
        Ok(())
    }

    pub(super) fn tells(&mut self, access: Access, keeps_mode: bool) {
        self.told.access = Some(access);
        let change = Change::Access { access };
        if self.kept_access().is_none_or(|k| k.change != change) {
            self.thread.keep(Kept {
                keeps_mode,
                ..of_access(access)
            });
        }
    }

    pub(super) fn never_told(&mut self, was: &Self) {
        self.may_full = was.may_full;
        self.told = Told {
            late: std::mem::take(&mut self.told.late),
            ..was.told.clone()
        };
        self.keeps_access_of(was);
    }

    fn keeps_access_of(&mut self, was: &Self) {
        if self.kept_access() == was.kept_access() {
            return;
        }
        self.thread.take_back("access");
        if let Some(kept) = was.kept_access() {
            self.thread.keep(kept.clone());
        }
    }

    /// Whether the agent on this computer turns out to have full access, although its thread does not say so.
    pub fn has_more(&self, session: &AcpSession) -> bool {
        let asks = self.thread.access == Access::Ask && self.thread.cloud.is_none() && !self.may_full;
        asks && session.policy == Some(policy(Access::Full))
    }

    fn kept_access(&self) -> Option<&Kept> {
        self.thread.kept.iter().find(|k| k.change.kind() == "access")
    }

    pub(super) fn had_access(&mut self, was: &Self) {
        if self.told == was.told {
            self.keeps_access_of(was);
        }
    }
}

impl World {
    /// The most access that a message can meet that is sent now, also when nobody knows what the agent has.
    pub fn most_access(&self, id: &str) -> Result<Access, Error> {
        let most = self.thread(id)?.most_access();
        let unsure = self.threads.get(id).is_some_and(|l| l.record.unsure());
        Ok(if unsure { Access::Full } else { most })
    }
}

impl Hub {
    /// Change a thread now, or when its turn is over. The thread that comes back names what is kept.
    pub fn change(self: &Arc<Self>, id: &str, change: Change) -> Result<Reply, Error> {
        let more = change == FULL && self.world().thread(id)?.most_access() == Access::Ask;
        let reply = self.changes(id, change)?;
        if more {
            let text = OLDER.to_owned();
            self.world().say(id, &|e| self.emit(e), Body::Note { text }).ok();
        }
        Ok(reply)
    }

    pub(super) fn owns_up(&self, id: &str, name: &str) -> Result<(), Error> {
        let asks = |r: &Record| r.thread.cloud.is_some() && r.thread.access == Access::Ask;
        if !asks(&self.world().live(id)?.record) {
            return Ok(());
        }
        let session = self.shed().get(name)?.session;
        if session.and_then(|s| s.policy) != Some(policy(Access::Full)) {
            return Ok(());
        }
        self.edit(id, |r| {
            r.may_full = true;
            r.settles_access();
            r.thread.access = Access::Full;
        })
        .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Right;

    #[test]
    fn the_choice_that_was_made_takes_the_one_before_it_along_in_the_same_save() {
        let mut record = Record::default();
        record.tells(Access::Full, false);
        assert!(record.unsure() && record.kept_access().unwrap().change == FULL);
        record.becomes(&of_access(Access::Ask));
        assert!(!record.unsure() && record.kept_access().is_none());
        record.tells(Access::Full, false);
        record.thread.take_back("access");
        record.settles_access();
        assert_eq!(record.kept_access().unwrap().name, "Ask first");
        assert!(record.unsure(), "the agent may have it still");
    }

    #[test]
    fn a_choice_that_failed_leaves_what_was_kept_unless_nobody_knows_whether_it_failed() {
        let was = Record::default();
        let mut record = was.clone();
        for access in [Access::Full, Access::Ask] {
            record.tells(access, false);
            record.had_access(&was);
            assert_eq!(record.kept_access().unwrap().change, Change::Access { access });
            record.never_told(&was);
            record.had_access(&was);
            assert!(record.kept_access().is_none() && !record.unsure());
        }
    }

    #[test]
    fn an_agent_that_was_told_less_counts_as_the_worse_on_both_sides_until_it_has_that() {
        let mut record = Record::default();
        record.thread.access = Access::Full;
        assert_eq!(record.sends_as(), Right::Full);
        record.tells(Access::Ask, false);
        assert!(record.sends_as() == Right::Asks && record.goes_full());
        record.becomes(&of_access(Access::Ask));
        assert!(record.sends_as() == Right::Asks && !record.goes_full());
    }
}
