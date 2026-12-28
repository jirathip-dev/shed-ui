use shed_ui_core::deed::{Step, doing};
use shed_ui_core::{Body, Deed, Doing, Event, Item, Status, Thread, Tool};

use crate::hub::{Hub, Live, World};

/// The tool calls of a running turn, for telling what its agent does.
#[derive(Default)]
pub struct Trail {
    was: Option<Doing>,
    steps: Vec<Step>,
    held: bool,
}

fn reviews(live: &Live) -> bool {
    live.record.review && live.record.thread.status == Status::Working
}

const fn ran(tool: &Tool) -> bool {
    matches!(tool.status.as_bytes(), b"completed" | b"failed")
}

impl Trail {
    fn note(&mut self, tool: &Tool, own: &[String], now: u64) {
        let until = ran(tool).then_some(now);
        let deed = Deed::of(tool, own);
        if let Some(step) = self.steps.iter_mut().rfind(|s| s.call == tool.call) {
            step.deed = deed.unwrap_or(step.deed);
            step.until = step.until.or(until);
        } else if let Some(deed) = deed {
            self.steps.push(Step {
                call: tool.call.clone(),
                deed,
                at: now,
                until,
            });
        }
    }

    fn keep(&mut self, is: Doing) {
        if self.was.replace(is) != Some(is) {
            self.steps.retain(|s| s.until.is_none() || s.at >= is.since);
        }
    }

    fn hold(&mut self) {
        self.held = true;
        self.steps.retain(|s| s.until.is_none());
    }

    fn go_on(&mut self, now: u64) {
        if std::mem::take(&mut self.held) {
            self.was = self.was.map(|w| Doing { since: now, ..w });
            for step in &mut self.steps {
                step.at = now;
            }
        }
    }

    fn tell(&self, was: Doing, review: bool, now: u64) -> Doing {
        if !review {
            return doing(was, &self.steps, now);
        }
        let mut steps = self.steps.clone();
        for step in &mut steps {
            step.deed = step.deed.in_review();
        }
        let deed = was.deed.in_review();
        doing(Doing { deed, ..was }, &steps, now)
    }
}

impl Live {
    fn note_tools(&mut self, items: &[Item], own: &[String], now: u64) {
        for item in items {
            if let Body::Tool(tool) = &item.body {
                self.trail.note(tool, own, now);
                self.record.wrote |= Deed::of(tool, own) == Some(Deed::Writing);
            }
        }
    }

    fn does(&mut self, now: u64) -> Option<Doing> {
        let thread = &self.record.thread;
        match thread.status {
            Status::Working => {}
            Status::Approval => {
                self.trail.hold();
                return None;
            }
            _ => {
                self.trail = Trail::default();
                self.ground.clear();
                return None;
            }
        }
        let begun = Doing {
            since: thread.working_since.unwrap_or(now),
            ..Doing::default()
        };
        self.trail.go_on(now);
        let own = |d: &Doing| d.deed != Deed::Reviewing || self.record.review;
        let before = thread.doing.filter(own).unwrap_or(begun);
        let was = *self.trail.was.get_or_insert(before);
        let is = self.trail.tell(was, self.record.review, now);
        self.record.review &= is.deed != Deed::Writing;
        self.trail.keep(is);
        Some(is)
    }
}

impl World {
    fn tests_of(&self, id: &str) -> Vec<String> {
        let project = self.thread(id).ok().and_then(|t| t.project.as_deref());
        let project = project.and_then(|p| self.project(p).ok());
        project
            .and_then(|p| p.shared.as_ref())
            .map_or_default(|s| s.tests.clone())
    }

    fn reads_work(&self, id: &str) -> bool {
        let Some(own) = self.threads.get(id).map(|l| &l.record) else {
            return false;
        };
        let of = own.thread.parent.as_ref().and_then(|p| self.threads.get(p));
        let beside = of.is_some_and(|p| p.record.wrote && p.record.thread.cwd == own.thread.cwd);
        beside && own.thread.task && !own.wrote
    }

    fn reviewed_since(&self, id: &str) -> Option<u64> {
        let helpers = self.threads.get(id)?.reviewers.iter();
        let known = helpers.filter_map(|h| self.threads.get(h)).filter(|l| reviews(l));
        known.filter_map(|l| l.record.thread.working_since).min()
    }

    fn enlist(&mut self, id: &str) {
        let Some(own) = self.threads.get(id).filter(|l| l.record.thread.task) else {
            return;
        };
        let (reads, above) = (reviews(own), own.record.thread.parent.clone());
        if let Some(above) = above.and_then(|p| self.threads.get_mut(&p)) {
            if reads {
                above.reviewers.insert(id.to_owned());
            } else {
                above.reviewers.remove(id);
            }
        }
    }

    /// Find out what a thread is doing. Returns whether that changed.
    pub fn look(&mut self, id: &str, now: u64) -> bool {
        let Some(live) = self.threads.get_mut(id) else {
            return false;
        };
        let mut is = live.does(now);
        if is.is_some_and(|d| d.deed == Deed::Reading) && self.reads_work(id) {
            let live = self.threads.get_mut(id);
            is = live.and_then(|live| {
                live.record.review = true;
                live.does(now)
            });
        }
        self.enlist(id);
        if let Some(own) = is.filter(|d| d.deed == Deed::Working)
            && let Some(since) = self.reviewed_since(id)
        {
            is = Some(Doing {
                deed: Deed::Reviewing,
                since: since.max(own.since),
                ..own
            });
        }
        let doing = self.threads.get_mut(id).map(|l| &mut l.record.thread.doing);
        doing.is_some_and(|doing| std::mem::replace(doing, is) != is)
    }

    /// Follow what an event of its agent says about the work of a thread. `turn`: the event begins a turn.
    pub fn follow(
        &mut self,
        id: &str,
        items: &[Item],
        (before, turn): (&Thread, bool),
        now: u64,
        emit: &mut dyn FnMut(Event),
    ) {
        let step = items.iter().any(|i| matches!(i.body, Body::Tool(_)));
        let own = if step { self.tests_of(id) } else { Vec::new() };
        self.tread(id, items, emit);
        let Some(live) = self.threads.get_mut(id) else { return };
        let anew = turn && live.fold.as_ref().is_some_and(|f| f.turns() == 1);
        if anew {
            (live.trail, live.record.thread.doing) = (Trail::default(), None);
        }
        live.note_tools(items, &own, now);
        live.record.line_up(before, now);
        let rests = before.status.busy() && !live.record.thread.status.busy();
        self.notice_on(id, before);
        let Some(live) = self.threads.get_mut(id) else { return };
        if step || anew || live.record.thread.status != before.status {
            self.looks += 1;
            self.look(id, now);
        }
        if rests {
            self.work_in(id, &[], emit);
        }
    }

    /// Look again at the thread that a helper works for, when the helper does something else than `before`.
    pub fn look_above(&mut self, before: &Thread, now: u64, emit: &mut dyn FnMut(Event)) {
        let new = |t: &&Thread| t.task && (t.status, t.doing) != (before.status, before.doing);
        let thread = self.thread(&before.id).ok().filter(new);
        if let Some(above) = thread.and_then(|t| t.parent.clone()) {
            self.looks += 1;
            self.look_and_tell(&above, now, emit);
        }
    }

    fn look_and_tell(&mut self, id: &str, now: u64, emit: &mut dyn FnMut(Event)) {
        if self.look(id, now)
            && self.note(id, |_| {}).is_ok()
            && let Ok(thread) = self.thread(id)
        {
            emit(Event::Thread {
                thread: Box::new(thread.clone()),
            });
        }
    }
}

impl Hub {
    /// See which threads do something else by now, though no word came from their agents.
    pub fn mind_deeds(&self, now: u64) {
        let mut world = self.world();
        let busy = world.threads.values().map(|l| &l.record.thread);
        let mut busy: Vec<(bool, String)> = busy
            .filter(|t| t.status == Status::Working)
            .map(|t| (!t.task, t.id.clone()))
            .collect();
        busy.sort();
        for (_, id) in busy {
            world.look_and_tell(&id, now, &mut |e| self.emit(e));
        }
    }
}
