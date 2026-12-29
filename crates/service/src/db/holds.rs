use std::sync::atomic::Ordering;

use super::{Held, LAST, Record};

impl Record {
    /// Have everything that is queued now wait until the person goes on.
    pub fn hold_all(&mut self) {
        self.held.iter_mut().for_each(|h| h.rests = true);
    }

    /// The person goes on, which alone takes away what a stop held.
    pub fn go_on(&mut self) {
        self.held.iter_mut().for_each(|h| h.rests = false);
        self.thread.helpers.iter_mut().for_each(|h| h.left = false);
        self.words.iter_mut().for_each(|w| w.rests = false);
        self.parked = false;
    }

    /// The same for a message that the person sends into the turn or first, so the thread stays here too. Unless shed's answer is still awaited, no stop is asked any more.
    pub fn go_on_with(&mut self, awaits: bool) {
        if !awaits {
            self.asked.clear();
        }
        self.going = None;
        self.go_on();
    }

    /// Give the prompts of an older service what tells them apart. Returns whether there were any.
    pub fn name_prompts(&mut self) -> bool {
        let words = |h: &Held| (h.text.clone(), h.files.clone(), h.once.clone());
        let sent = self.out.iter().chain(&self.doubt).map(|o| &o.prompt);
        let all = sent.chain(self.joining.iter().map(|j| &j.prompt)).chain(&self.held);
        let marks = self.asked.iter().map(|a| a.n);
        let told = self.log.last().map(|e| e.n);
        let own = marks.chain(told).chain([self.began]);
        LAST.fetch_max(all.map(|p| p.key).chain(own).max().unwrap_or(0), Ordering::SeqCst);
        let held = self.held.iter_mut();
        let new = held.filter(|h| h.key == 0).map(|h| h.key = super::new_key()).count() > 0;
        if let Some(doubt) = self.doubt.as_mut().filter(|o| o.prompt.key == 0) {
            let same = self.held.iter().find(|h| words(h) == words(&doubt.prompt));
            doubt.prompt.key = same.map_or_else(super::new_key, |h| h.key);
        }
        let out = self.out.iter_mut().map(|o| &mut o.prompt);
        let open = out.chain(self.joining.iter_mut().map(|j| &mut j.prompt));
        open.filter(|p| p.key == 0).for_each(|p| p.key = super::new_key());
        new
    }

    /// Read the holds of an older service, which stood on the thread. Returns whether there were any.
    pub fn older_holds(&mut self) -> bool {
        let limit = self.thread.limit.as_ref();
        if self.parked && limit.is_some_and(|l| l.resume.is_some()) {
            self.halted = false;
            self.go_on();
            return true;
        }
        let rested = !self.due && !self.thread.status.busy() && (self.parked || limit.is_none());
        let stood = self.halted || rested;
        self.halted = false;
        let changes = stood && self.held.iter().any(|h| !h.rests);
        if changes {
            self.hold_all();
        }
        changes
    }

    /// Settle the thread like a stop, since the turn was stopped or nobody knows whether it was.
    pub fn rest(&mut self) {
        self.hold_all();
        self.thread.helpers.iter_mut().for_each(|h| h.left = true);
        self.words.iter_mut().for_each(|w| w.rests = true);
        (self.due, self.parked, self.thread.watched) = (false, true, false);
        if let Some(limit) = &mut self.thread.limit {
            limit.resume = None;
        }
    }

    /// Have the words wait here that its agent was to go on with elsewhere, until the person sends them.
    pub fn stay_with(&mut self, next: Option<String>) {
        self.held.extend(next.map(|text| Held {
            text,
            by_hand: true,
            ..Held::default()
        }));
    }

    /// Which held prompt may go by itself.
    pub fn goes_on(&self) -> Option<usize> {
        self.first_free().filter(|_| self.due)
    }

    /// Whether a message lies here that goes out only when the person sends it, and none goes by itself first.
    pub fn waits_for_person(&self) -> bool {
        let stays = !self.held.is_empty() && self.thread.limit.is_none();
        self.goes_on().is_none() && (stays || self.held.iter().any(|h| h.by_hand))
    }

    /// The first held prompt that does not wait for the person.
    pub fn first_free(&self) -> Option<usize> {
        self.held.iter().position(|h| !h.by_hand && !h.rests)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_older_service_held_waits_for_the_person_still() {
        let read = |own: &str| {
            let text = format!(r#"{{"thread": {{}}, "held": [{{"text": "later", "files": []}}], {own}}}"#);
            let mut record: Record = serde_json::from_str(&text).unwrap();
            record.older_holds();
            (record.goes_on(), record.held[0].rests, record.halted)
        };
        assert_eq!(read(r#""halted": true, "due": true"#), (None, true, false));
        assert_eq!(read(r#""parked": true"#), (None, true, false));
        assert_eq!(read(r#""parked": true, "due": true"#), (Some(0), false, false));
        assert_eq!(read(r#""due": true"#), (Some(0), false, false));
        assert_eq!(read(r#""halted": false"#), (None, true, false));
    }

    #[test]
    fn older_prompts_get_a_key_each_and_the_one_in_doubt_keeps_its_own() {
        let one = r#"{"text": "later", "files": []}"#;
        let text = format!(
            r#"{{"thread": {{}}, "held": [{one}, {one}], "doubt": {{"prompt": {one}, "item": 1, "text": "later"}}}}"#
        );
        let mut record: Record = serde_json::from_str(&text).unwrap();
        assert!(record.name_prompts() && !record.name_prompts());
        let keys: Vec<u64> = record.held.iter().map(|h| h.key).collect();
        assert!(keys[0] != keys[1] && !keys.contains(&0));
        assert_eq!(record.doubt.as_ref().map(|o| o.prompt.key), Some(keys[0]));
        let again: Record = serde_json::from_str(&serde_json::to_string(&record).unwrap()).unwrap();
        assert_eq!(again, record);
    }

    #[test]
    fn a_key_is_new_also_when_the_clock_was_set_back() {
        let ahead = crate::moment() + 1_000_000_000_000;
        let text = format!(r#"{{"thread": {{}}, "held": [{{"key": {ahead}, "text": "later", "files": []}}]}}"#);
        let mut record: Record = serde_json::from_str(&text).unwrap();
        assert!(!record.name_prompts());
        assert!(Held::default().key > ahead);
    }
}
