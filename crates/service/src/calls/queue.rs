use std::sync::Arc;

use shed_client::Calls as _;
use shed_ui_core::{Body, Event, Reply, Status};

use crate::db::Held;
use crate::hub::Hub;
use crate::{Error, fail, now};

const STEERED: [&str; 1] = ["claude-acp"];

impl Hub {
    fn change_queue<T>(&self, id: &str, change: impl FnOnce(&mut Vec<Held>) -> T) -> Result<T, Error> {
        let mut world = self.world();
        let live = world.live(id)?;
        let out = change(&mut live.record.held);
        let record = live.record.clone();
        world.db.save(&record, &[])?;
        self.emit(Event::Queue {
            thread: id.to_owned(),
            queued: record.queued(),
        });
        Ok(out)
    }

    fn pull(&self, id: &str, index: u32) -> Result<Held, Error> {
        let index = usize::try_from(index).unwrap_or(usize::MAX);
        self.change_queue(id, |held| (index < held.len()).then(|| held.remove(index)))?
            .ok_or_else(|| Error("That message is no longer waiting".into()))
    }

    pub(super) fn unqueue(&self, id: &str, index: u32) -> Result<Reply, Error> {
        let Held { text, files } = self.pull(id, index)?;
        Ok(Reply::Prompt { text, files })
    }

    pub(super) fn hold(&self, id: &str, prompt: Held) -> Result<(), Error> {
        self.world().live(id)?.record.going = None;
        self.change_queue(id, |held| held.push(prompt))
    }

    pub(super) fn hurry(self: &Arc<Self>, id: &str, index: u32) -> Result<Reply, Error> {
        let prompt = self.pull(id, index)?;
        if !self.world().thread(id)?.status.busy() {
            return self.send(id, &prompt.text, prompt.files).map(|()| Reply::Done);
        }
        if self.joins(id, &prompt)? {
            return Ok(Reply::Done);
        }
        let command = prompt.text.starts_with('/');
        self.change_queue(id, |held| held.insert(0, prompt))?;
        if let Some(name) = self.running(id)?.filter(|_| !command) {
            self.shed().cancel(&name)?;
        }
        Ok(Reply::Done)
    }

    pub(super) fn resume(self: &Arc<Self>, id: &str) -> Result<Reply, Error> {
        if self.world().thread(id)?.status.busy() {
            return Ok(Reply::Done);
        }
        let Held { text, files } = self.pull(id, 0)?;
        self.send(id, &text, files).map(|()| Reply::Done)
    }

    fn joins(self: &Arc<Self>, id: &str, prompt: &Held) -> Result<bool, Error> {
        let Some(name) = self.running(id)? else {
            return Ok(false);
        };
        let agent = self.world().thread(id)?.agent.clone();
        let session = self.shed().get(&name)?.session;
        let stated = session.map(|s| s.capabilities.steer);
        let steers = stated.is_some_and(|s| s.unwrap_or_else(|| STEERED.contains(&agent.as_str())));
        if !steers || prompt.text.starts_with('/') {
            return Ok(false);
        }
        let whole = self.brief(prompt)?;
        self.join(id, prompt, &whole.text)?;
        self.hand_over(&name, &whole, stated == Some(Some(true)))?;
        Ok(true)
    }

    fn join(&self, id: &str, prompt: &Held, sent: &str) -> Result<(), Error> {
        let mut world = self.world();
        let fold = world.fold(id)?;
        fold.sent = Some(sent.to_owned());
        let grown = fold.pause();
        let record = world.live(id)?.record.clone();
        world.db.save(&record, grown.as_slice())?;
        let said = Body::User {
            text: prompt.text.clone(),
            files: prompt.files.clone(),
        };
        world.say(id, &|e| self.emit(e), said)?;
        world.edit(id, &|e| self.emit(e), |r| (r.thread.updated, r.quiet) = (now(), false))?;
        Ok(())
    }

    /// Stop the running turn. What waits stays until the user goes on.
    pub fn stop(self: &Arc<Self>, id: &str) -> Result<Reply, Error> {
        for task in self.tasks(id).iter().filter(|t| t.status.busy()) {
            self.stop(&task.id)?;
        }
        let running = self.running(id)?;
        let mut world = self.world();
        let live = world.live(id)?;
        live.record.thread.watched = false;
        live.halted = !live.record.held.is_empty();
        let starting = live.record.thread.status == Status::Starting;
        drop(world);
        match running {
            Some(name) if starting => drop(self.shed().kill(&name)?),
            Some(name) => self.shed().cancel(&name)?,
            None => self.failed(id, &Error("Stopped before the agent started".into())),
        }
        Ok(Reply::Done)
    }

    pub fn send_call(self: &Arc<Self>, id: &str, text: String, files: Vec<String>, now: bool) -> Result<Reply, Error> {
        if text.trim().is_empty() && files.is_empty() {
            return fail("Write a message first");
        }
        let prompt = Held { text, files };
        if now && self.world().thread(id)?.status.busy() && self.joins(id, &prompt)? {
            return Ok(Reply::Done);
        }
        self.send(id, &prompt.text, prompt.files).map(|()| Reply::Done)
    }
}
