use std::sync::Arc;

use shed_client::Calls as _;
use shed_client::proto::Account;
use shed_ui_core::{Limit, LimitCall, Reply, Status, Thread};

use crate::db::{Held, Record};
use crate::hub::Hub;
use crate::rules::Limits;
use crate::{Error, fail, now};

const GO_ON: &str = "Continue where you left off.";
const AGAIN: [u64; 3] = [120, 300, 900];
const LEARNING: u64 = 120;

fn free_at(account: &Account, now: u64) -> Option<u64> {
    let windows = account.usage.iter().flat_map(|u| &u.windows);
    let full = windows.filter(|w| w.used_pct >= 100).filter_map(|w| w.resets_at);
    account.limited_until.or(full.max()).filter(|at| *at > now)
}

fn planned(record: &mut Record, wishes: &Limits, resets: Option<u64>, now: u64) {
    let parked = record.parked;
    let Some(limit) = &mut record.thread.limit else { return };
    let tried = usize::try_from(record.resumed).unwrap_or(usize::MAX);
    limit.resets = resets.or(limit.resets);
    if !parked && limit.resume.is_none() && (tried > 0 || wishes.resume) {
        let soon = tried.checked_sub(1).and_then(|n| AGAIN.get(n)).map(|wait| now + wait);
        limit.resume = limit.resets.or(soon);
    }
    if wishes.snooze && record.thread.snoozed.is_none() {
        record.thread.snoozed = resets.filter(|at| *at > now);
    }
}

/// Whether a thread that stands at a usage limit may go on by itself.
pub fn free(record: &Record) -> bool {
    let thread = &record.thread;
    thread.status == Status::Idle && !thread.archived && !thread.settled && !record.parked
}

impl Hub {
    pub(super) fn limit_call(self: &Arc<Self>, call: LimitCall) -> Result<Reply, Error> {
        match call {
            LimitCall::Resume { thread } => self.go_on(&thread).map(|()| Reply::Done),
            LimitCall::AtReset { thread, resume } => {
                let resets = self.world().thread(&thread)?.limit.as_ref().and_then(|l| l.resets);
                if resume && resets.is_none() {
                    return fail("The agent did not say when its limit resets");
                }
                self.edit(&thread, |r| {
                    r.resumed = 0;
                    if resume {
                        r.go_on();
                    }
                    if let Some(limit) = &mut r.thread.limit {
                        limit.resume = resets.filter(|_| resume);
                    }
                })
            }
        }
    }

    fn go_on(self: &Arc<Self>, id: &str) -> Result<(), Error> {
        if self.world().thread(id)?.limit.is_none() {
            return fail("This thread is not waiting for a usage limit");
        }
        self.send(id, GO_ON, Vec::new())
    }

    fn go_on_itself(self: &Arc<Self>, id: &str, now: u64) -> Result<(), Error> {
        let mut tried = 0;
        self.accept_itself(id, Held::of_service(GO_ON.to_owned()), |world| {
            let waits = world.stays(id);
            let live = world.live(id)?;
            let resume = live.record.thread.limit.as_ref().and_then(|l| l.resume);
            tried = live.record.resumed;
            if waits || live.held_back() || !free(&live.record) || resume.is_none_or(|at| at > now) {
                return fail("It does not go on by itself now");
            }
            Ok(())
        })?;
        self.edit(id, |r| r.resumed = tried + 1).map(drop)
    }

    fn resets(&self, thread: &Thread) -> Result<Option<u64>, Error> {
        let shed = self.shed();
        let agents = shed.agents()?;
        let provider = agents
            .into_iter()
            .find(|a| a.id == thread.agent)
            .and_then(|a| a.provider);
        let Some(provider) = provider else { return Ok(None) };
        let on = shed.get(&self.terminal(&thread.id)?).ok().and_then(|t| t.account);
        let on = on.unwrap_or_else(|| "default".into());
        let accounts = shed.accounts(Some(&provider.agent))?;
        let mut own = accounts.iter().filter(|a| a.provider == provider.agent);
        Ok(own.find(|a| a.name == on).and_then(|a| free_at(a, now())))
    }

    /// Learn when the limit a thread ran into ends, and plan what comes then.
    pub fn learn_limit(&self, id: &str) {
        let Ok(record) = self.world().live(id).map(|l| l.record.clone()) else {
            return;
        };
        let (thread, known) = (&record.thread, record.resets);
        let open = record.end.is_some_and(|e| e.limited);
        let new = thread
            .limit
            .as_ref()
            .is_some_and(|l| l.resets.is_none() || known.is_some());
        if !(new || open && known.is_none()) {
            return;
        }
        let resets = known.or_else(|| self.resets(thread).ok().flatten());
        let wishes = self.rules().limits;
        let mut world = self.world();
        let still = world.live(id).is_ok_and(|l| l.record.end.is_some_and(|e| e.limited));
        if still {
            world.keep(id, |r| r.resets = r.resets.or(resets)).ok();
            return;
        }
        let plan = |r: &mut Record| {
            let found = r.resets.or(resets);
            planned(r, &wishes, found, now());
            r.resets = found.filter(|_| r.parked && r.thread.limit.is_some());
        };
        world.edit(id, &|e| self.emit(e), plan).ok();
    }

    /// Go on with the threads whose limit is over, and look again for the ones that do not know when that is.
    pub fn mind_limits(self: &Arc<Self>, now: u64) {
        let (mut due, mut unknown) = (Vec::new(), Vec::new());
        for (id, live) in &self.world().threads {
            if live.held_back() {
                continue;
            }
            let thread = &live.record.thread;
            let known = live.record.resets.is_some();
            let open = live.record.end.is_some_and(|e| e.limited);
            if (open && !known) || (thread.limit.is_some() && known && !live.record.parked) {
                unknown.push(id.clone());
                continue;
            }
            let Some(limit) = &thread.limit else { continue };
            if !free(&live.record) {
                continue;
            }
            match limit {
                Limit { resume: Some(at), .. } if *at <= now => due.push(id.clone()),
                Limit {
                    since, resets: None, ..
                } if now.saturating_sub(*since) < LEARNING => unknown.push(id.clone()),
                Limit { .. } => {}
            }
        }
        for id in unknown {
            self.learn_limit(&id);
        }
        for id in due {
            self.go_on_itself(&id, now).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limited(resumed: u32) -> Record {
        Record {
            thread: Thread {
                limit: Some(Limit::default()),
                ..Thread::default()
            },
            resumed,
            ..Record::default()
        }
    }

    fn resume(resumed: u32, wishes: &Limits, resets: Option<u64>) -> Option<u64> {
        let mut record = limited(resumed);
        planned(&mut record, wishes, resets, 1_000);
        record.thread.limit.unwrap().resume
    }

    #[test]
    fn a_thread_goes_on_by_itself_only_when_wanted() {
        let wanted = Limits {
            resume: true,
            snooze: false,
        };
        assert_eq!(resume(0, &Limits::default(), Some(5_000)), None);
        assert_eq!(resume(0, &wanted, Some(5_000)), Some(5_000));
        assert_eq!(resume(0, &wanted, None), None);
    }

    #[test]
    fn a_refused_attempt_is_made_again_three_times() {
        let off = Limits::default();
        let again: Vec<_> = (1..=4).map(|n| resume(n, &off, None)).collect();
        assert_eq!(again, [Some(1_120), Some(1_300), Some(1_900), None]);
        assert_eq!(resume(1, &off, Some(9_000)), Some(9_000));
    }

    #[test]
    fn a_full_window_tells_when_it_resets() {
        let account = |usage: serde_json::Value| -> Account {
            let mut whole = serde_json::json!({"provider": "claude", "name": "default"});
            whole["usage"] = usage;
            serde_json::from_value(whole).unwrap()
        };
        let windows = |pct: u32| {
            account(serde_json::json!({"read_at": 1, "windows": [
                {"id": "5h", "used_pct": pct, "resets_at": 500}, {"id": "7d", "used_pct": 40, "resets_at": 900}]}))
        };
        assert_eq!(free_at(&windows(100), 100), Some(500));
        assert_eq!(free_at(&windows(99), 100), None);
        assert_eq!(free_at(&windows(100), 500), None);
    }
}
