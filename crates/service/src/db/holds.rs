use std::sync::atomic::Ordering;

use super::{Carry, Held, Joining, LAST, Out, Record, Tip};

impl Record {
    /// Have everything that is queued now wait until the person goes on.
    pub fn hold_all(&mut self) {
        self.held.iter_mut().for_each(|h| h.rests = true);
    }

    fn knows(&mut self, brings: bool) {
        if brings {
            (self.carry, self.tip, self.untold) = (None, None, false);
        }
    }

    /// Note the whole text of a message right before it goes. It brings what the agent has to hear first.
    pub fn sends(&mut self, item: u64, text: &str) {
        if let Some(out) = self.out.as_mut().filter(|o| o.item == item) {
            (out.text, out.brings) = (Some(text.to_owned()), true);
        }
        for passed in self.joining.iter_mut().filter(|j| j.item == item) {
            (passed.text, passed.brings) = (text.to_owned(), true);
        }
    }

    /// The agent has this message. What came with it is not told again.
    pub fn has(&mut self, item: u64) {
        let out = self.out.iter_mut().filter(|o| o.item == item);
        let out = out.map(|o| (&mut o.handed, o.brings));
        let joining = self.joining.iter_mut().filter(|j| j.item == item);
        let mut brings = false;
        for (handed, with) in out.chain(joining.map(|j| (&mut j.handed, j.brings))) {
            *handed = true;
            brings |= with;
        }
        self.knows(brings);
    }

    /// Nobody knows whether this message arrived, if there is one. An older one in doubt gives way to it, but may still come.
    pub fn doubts(&mut self, out: Option<Out>) {
        let Some(out) = out else { return };
        self.told.late.extend(Some(&out).filter(|o| o.text.is_some()).cloned());
        self.doubt = Some(out);
    }

    fn settle_late(&mut self, prompt: &str) -> Option<Out> {
        let at = self.told.late.iter().position(|o| o.says(prompt))?;
        self.guest |= self.told.awaits(prompt);
        self.told.late.drain(..=at).next_back()
    }

    /// The oldest message in doubt with these words, when the agent begins with them. What was sent before it is settled then. When another one has the same words and other files, nobody can tell which it is, so both go on waiting for the person.
    pub fn comes_late(&mut self, prompt: &str) -> Option<Out> {
        let mut out = self.settle_late(prompt)?;
        let same = self.told.late.iter().filter(|o| o.says(prompt));
        let same: Vec<Held> = same.map(|o| o.prompt.clone()).collect();
        if same.iter().any(|s| s.files != out.prompt.files) {
            (out.unsure, out.from) = (true, None);
            let copies = self.held.iter_mut();
            let copies = copies.filter(|h| h.is(&out.prompt) || same.iter().any(|s| h.is(s)));
            copies.for_each(|h| h.by_hand = true);
        }
        let old = self.doubt.take_if(|o| o.prompt.is(&out.prompt));
        self.knows(old.is_some_and(|o| o.brings));
        Some(out)
    }

    /// The agent speaks of the message in doubt, so it has that.
    pub fn got(&mut self, is: impl Fn(&Out) -> bool) -> Option<Out> {
        let old = self.doubt.take_if(|o| is(o))?;
        self.knows(old.brings);
        if self.out.is_none() && !self.joining.iter().any(|j| j.next) {
            self.settle_late(old.text.as_deref().unwrap_or_default());
        }
        self.guest |= old.prompt.asks();
        Some(old)
    }

    /// An older message begins its turn, so the one that is on its way comes after it, and so does one that was to begin the next.
    pub fn passes(&mut self) {
        for later in self.joining.iter_mut().filter(|j| j.next) {
            (later.next, later.passed) = (false, true);
        }
        let passed = self.out.take().map(|out| Joining {
            item: out.item,
            prompt: out.prompt,
            text: out.text.unwrap_or_default(),
            from: out.from,
            handed: out.handed,
            brings: out.brings,
            passed: true,
            ..Joining::default()
        });
        self.joining.extend(passed);
    }

    /// A turn began with the message that was on its way, or with the one that came too late for the turn before.
    pub fn begins(&mut self) {
        let late = self.joining.iter().position(|j| j.next);
        let late = late.map(|at| self.joining.remove(at));
        let late = late.map(|j| (j.prompt, j.brings, j.text));
        let sent = self.out.take();
        let sent = sent.map(|o| {
            let text = o.text.unwrap_or_else(|| o.prompt.text.clone());
            (o.prompt, o.brings, text)
        });
        let ours = late.or(sent);
        self.knows(ours.as_ref().is_some_and(|(_, brings, _)| *brings));
        self.doubt.take_if(|o| o.past && ours.is_some());
        if let Some((prompt, _, text)) = &ours {
            let mut joined = self.joining.iter().filter(|j| j.handed);
            let unclear = self.told.late.iter().any(|o| o.says(text));
            self.guest = prompt.asks() || self.told.awaits(text) || joined.any(|j| j.prompt.asks());
            self.told.late.retain(|_| unclear);
        }
        for passed in self.joining.iter_mut().filter(|j| j.passed) {
            (passed.next, passed.passed) = (true, false);
        }
        (self.end, self.resets, self.why) = (None, None, None);
    }

    /// Have a message wait again that did not go while an older one began its turn: the one of this entry, or any.
    pub fn turned_back(&mut self, item: Option<u64>) -> Option<Out> {
        let ours = |j: &mut Joining| (j.next || j.passed) && !j.handed && item.is_none_or(|i| i == j.item);
        let back = self.joining.extract_if(.., ours).next()?;
        let out = Out {
            prompt: back.prompt,
            item: back.item,
            from: Some(0),
            text: Some(back.text).filter(|t| !t.is_empty()),
            brings: back.brings,
            ..Out::default()
        };
        self.doubts(Some(out.clone()).filter(|o| o.text.is_some()));
        if out.prompt.news.is_none() {
            self.held.insert(0, out.prompt.clone());
            self.hold_all();
        }
        Some(out)
    }

    /// Have messages wait again that the agent may not have got, until the person sends them. Whoever asked to send one before does not find it any more. News for the control thread is told anew by itself, and a report goes only to the control thread.
    pub fn wait_again(&mut self, lost: Vec<Joining>) {
        let by_hand = |j: Joining| Held {
            key: super::new_key(),
            first: Some(j.prompt.first_key()),
            by_hand: true,
            ..j.prompt
        };
        let lost = lost.into_iter().filter(|j| j.prompt.news.is_none());
        self.held.splice(0..0, lost.map(by_hand));
        if !self.thread.control {
            self.drop_reports();
        }
    }

    /// Whether the next message brings something that its agent has to hear first.
    pub const fn owing(&self) -> bool {
        self.carry.is_some() || self.tip.is_some() || self.untold
    }

    /// Have the next message bring this. One that was sent before did not bring it.
    pub fn owes(&mut self, carry: Option<Carry>, tip: Option<Tip>) {
        (self.carry, self.tip) = (carry, tip);
        self.doubt.iter_mut().for_each(|o| o.brings = false);
    }

    /// The person goes on, which alone takes away what a stop held.
    pub fn go_on(&mut self) {
        self.held.iter_mut().for_each(|h| h.rests = false);
        self.thread.helpers.iter_mut().for_each(|h| h.left = false);
        self.words.iter_mut().for_each(|w| w.rests = false);
        (self.parked, self.ties.rested) = (false, 0);
    }

    /// The same for a message that the person sends into the turn or first, so the thread stays here too. Unless shed's answer is still awaited, no stop is asked any more.
    pub fn go_on_with(&mut self, awaits: bool) {
        if !awaits {
            self.asked.clear();
        }
        self.going = None;
        self.go_on();
    }

    /// Note that a message goes into the running turn. With one of the person, the person goes on.
    pub fn lets_in(&mut self, prompt: &Held, by_person: bool, awaits: bool) -> Held {
        let prompt = if by_person {
            self.lets_go(prompt)
        } else {
            prompt.clone()
        };
        self.take(&prompt);
        if by_person {
            self.go_on_with(awaits);
        } else {
            self.urge(&prompt);
        }
        prompt
    }

    /// Give the prompts of an older service what tells them apart, and note the one in doubt. Returns whether there were any.
    pub fn name_prompts(&mut self) -> bool {
        let words = |h: &Held| (h.text.clone(), h.files.clone(), h.once.clone());
        let sent = self.out.iter().chain(&self.doubt).map(|o| &o.prompt);
        let all = sent.chain(self.joining.iter().map(|j| &j.prompt)).chain(&self.held);
        let marks = self.asked.iter().map(|a| a.n);
        let told = self.log.last().map(|e| e.n);
        let own = marks
            .chain(told)
            .chain([self.began, self.ties.rested, self.ties.handed]);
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
        if self.told.late.is_empty() {
            let doubt = self.doubt.take();
            self.doubts(doubt);
        }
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
        let stopped = self.parked && self.ties.rested == 0;
        if stopped {
            self.ties.rested = super::new_key();
        }
        changes || stopped
    }

    /// Settle the thread like a stop, since the turn was stopped or nobody knows whether it was.
    pub fn rest(&mut self) {
        self.hold_all();
        self.thread.helpers.iter_mut().for_each(|h| h.left = true);
        self.words.iter_mut().for_each(|w| w.rests = true);
        (self.due, self.parked, self.thread.watched) = (false, true, false);
        self.ties.rested = super::new_key();
        if let Some(limit) = &mut self.thread.limit {
            limit.resume = None;
        }
    }

    /// Have the words wait here that its agent was to go on with elsewhere, until the person sends them.
    pub fn stay_with(&mut self, next: Option<Held>) {
        self.held.extend(next.map(|words| Held { by_hand: true, ..words }));
    }

    /// Which held prompt may go by itself.
    pub fn goes_on(&self) -> Option<usize> {
        self.first_free().filter(|_| self.due)
    }

    /// Whether a message lies here that goes out only when the person sends it, and none goes by itself first. So does one that waits because less access was refused.
    pub fn waits_for_person(&self) -> bool {
        let stays = !self.held.is_empty() && self.thread.limit.is_none();
        let open = self.thread.kept.iter().any(|k| k.refused);
        (stays && open) || self.goes_on().is_none() && (stays || self.held.iter().any(|h| h.by_hand))
    }

    pub fn queued(&self) -> Vec<String> {
        self.held.iter().map(|h| h.text.clone()).collect()
    }

    pub fn keys(&self) -> Vec<u64> {
        self.held.iter().map(|h| h.key).collect()
    }

    /// Whether any held prompt goes when its turn comes, even when something of its sender or full access is in its way now.
    pub fn is_free(&self) -> bool {
        self.held.iter().any(|h| (!h.by_hand || h.barred) && !h.rests)
    }

    /// The first held prompt that does not wait for the person, and before which nothing of its sender waits.
    pub fn first_free(&self) -> Option<usize> {
        let mut all = self.held.iter().enumerate();
        let free = all.find(|(at, h)| !h.by_hand && !h.rests && !self.held.iter().take(*at).any(|e| h.follows(e)));
        free.map(|(at, _)| at)
    }

    /// Whether something of the same sender waits already, so that this has to go after it.
    pub fn comes_after(&self, prompt: &Held) -> bool {
        self.held.iter().any(|h| prompt.follows(h))
    }

    /// Have a prompt wait before all others, but after what waits of its sender.
    pub fn put_first(&mut self, prompt: Held) {
        let last = self.held.iter().rposition(|h| prompt.follows(h));
        self.held.insert(last.map_or(0, |at| at + 1), prompt);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_waits_of_one_sender_keeps_its_order() {
        let from = |by: &str, text: &str| Held::new(text.into(), Vec::new()).sent_by(by.into());
        let held = |rests| Held {
            rests,
            ..from("agent a", "one")
        };
        let mut record = Record {
            held: vec![held(true), from("agent a", "two"), from("agent b", "three")],
            due: true,
            ..Record::default()
        };
        assert_eq!((record.goes_on(), record.is_free()), (Some(2), true));
        record.put_first(from("agent a", "four"));
        record.put_first(from("agent c", "five"));
        record.put_first(Held::new("six".into(), Vec::new()));
        assert_eq!(record.queued(), ["six", "five", "one", "two", "four", "three"]);
        record.held.truncate(5);
        record.held.drain(..2);
        assert_eq!((record.goes_on(), record.waits_for_person()), (None, true));
    }

    #[test]
    fn a_message_that_waits_again_is_as_old_as_before() {
        let [older, newer] = ["one", "two"].map(|text| Held::new(text.into(), Vec::new()));
        let mut record = Record {
            held: vec![newer.clone()],
            ..Record::default()
        };
        for _ in 0..2 {
            let prompt = record
                .held
                .pop()
                .filter(|h| h.text == "one")
                .unwrap_or_else(|| older.clone());
            record.wait_again(vec![Joining {
                prompt,
                ..Joining::default()
            }]);
            let back = record.held.remove(0);
            assert!(back.key > newer.key && back.first_key() == older.key);
            record.held = vec![back];
        }
    }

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
    fn a_thread_that_an_older_service_stopped_hears_only_of_work_it_gives_after_that() {
        let read_as = |thread: &str, own: &str| {
            let text = format!(r#"{{"thread": {{{thread}}}, {own}}}"#);
            let mut record: Record = serde_json::from_str(&text).unwrap();
            let changed = record.older_holds();
            assert!(!record.older_holds(), "once");
            (changed, record.ties.rested > 0)
        };
        let read = |own: &str| read_as("", own);
        assert_eq!(read(r#""parked": true"#), (true, true));
        assert_eq!(read(r#""parked": true, "due": true"#), (true, true));
        assert_eq!(read_as(r#""status": "working""#, r#""parked": true"#), (true, true));
        assert_eq!(read(r#""parked": false"#), (false, false));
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
    #[test]
    fn what_comes_later_is_owed_also_when_an_older_message_turns_out_to_have_arrived() {
        let sent = || Out {
            brings: true,
            ..Out::default()
        };
        let mut record = Record {
            carry: Some(Carry::Talk),
            untold: true,
            doubt: Some(sent()),
            ..Record::default()
        };
        assert!(record.got(|_| true).is_some());
        assert_eq!((record.carry.take(), record.untold), (None, false));
        record.doubt = Some(sent());
        record.owes(Some(Carry::Talk), None);
        assert!(record.got(|_| true).is_some());
        assert_eq!(record.carry, Some(Carry::Talk));
    }
}
