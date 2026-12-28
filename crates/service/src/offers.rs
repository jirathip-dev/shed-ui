use shed_client::proto::AcpSession;
use shed_ui_core::{Event, Named};

use crate::hub::{Live, World};

impl World {
    /// Note that nothing is heard from shed, so nobody knows any more in which mode an agent runs.
    pub fn lose_touch(&mut self) {
        self.hears = false;
        self.threads.values_mut().for_each(|l| l.moded = false);
    }
}

impl Live {
    /// Forget what the agent offered, before another one takes its place.
    pub fn forget_offers(&mut self) {
        (self.modes, self.mode, self.commands) = (Vec::new(), None, Vec::new());
        self.moded = false;
    }

    pub fn offers(&self, id: &str) -> Event {
        Event::Offers {
            thread: id.to_owned(),
            modes: self.modes.clone(),
            mode: self.mode.clone(),
            commands: self.offered(),
        }
    }

    pub fn offered(&self) -> Vec<Named> {
        let hidden = |c: &Named| c.id.strip_prefix('$').is_some_and(|n| self.hidden.contains(n));
        self.commands.iter().filter(|c| !hidden(c)).cloned().collect()
    }

    /// Go on in the session that its agent told of.
    pub fn adopt(&mut self, s: &AcpSession) {
        let thread = &mut self.record.thread;
        thread.session = Some(s.id.clone()).filter(|i| !i.is_empty()).or(thread.session.take());
        thread.model = s.model.clone().or(thread.model.take());
        thread.effort = s.effort.clone().or(thread.effort.take());
        self.learn(s);
    }

    /// Take over what the agent of this session offers, and the mode it is in.
    pub fn learn(&mut self, s: &AcpSession) {
        let named = |[id, name, ..]: &[String; 3]| Named {
            id: id.clone(),
            name: name.clone(),
        };
        self.modes = s.modes.iter().map(named).collect();
        self.commands = s.commands.iter().map(named).collect();
        self.hear_mode(s.mode.as_deref());
    }

    /// Take over the mode that shed names. Without a name the last one stays for show, but nobody knows it any more.
    pub fn hear_mode(&mut self, mode: Option<&str>) {
        let named = mode.filter(|m| !m.is_empty()).map(str::to_owned);
        self.moded = named.is_some();
        self.mode = named.or(self.mode.take());
    }
}
