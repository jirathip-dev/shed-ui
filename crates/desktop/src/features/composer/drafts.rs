use std::collections::{BTreeMap, BTreeSet};

/// A file on its way to the service.
pub trait Sent {
    fn id(&self) -> u64;
    fn waits(&self) -> bool;
    fn arrive(&mut self, name: &str);
    fn fail(&mut self, why: &str);
}

pub type Draft<T> = (String, Vec<T>);

/// A message that came back while a field shows its thread.
pub struct Back<T> {
    pub draft: Draft<T>,
    pub why: Option<String>,
}

/// Every message that was begun and is not shown now, and every file that was sent, for all windows of the app.
pub struct Desk<T> {
    drafts: BTreeMap<String, Draft<T>>,
    sent: BTreeMap<u64, Result<String, String>>,
    unsaid: Vec<String>,
    shown: BTreeSet<String>,
    back: Vec<(String, Back<T>)>,
    aside: Vec<(Draft<T>, bool)>,
}

impl<T> Default for Desk<T> {
    fn default() -> Self {
        Self {
            drafts: BTreeMap::new(),
            sent: BTreeMap::new(),
            unsaid: Vec::new(),
            shown: BTreeSet::new(),
            back: Vec::new(),
            aside: Vec::new(),
        }
    }
}

const NEW: &str = "new/";

pub(crate) fn new_in(project: Option<&str>) -> String {
    format!("{NEW}{}", project.unwrap_or_default())
}

/// The project of such a draft; none: it is the draft of a thread.
pub fn project_of(key: &str) -> Option<&str> {
    key.strip_prefix(NEW)
}

pub fn is_empty<T>((text, files): &Draft<T>) -> bool {
    text.trim().is_empty() && files.is_empty()
}

fn settle<T: Sent>(sent: &BTreeMap<u64, Result<String, String>>, files: &mut [T]) -> Vec<String> {
    let mut lost = Vec::new();
    for file in files.iter_mut().filter(|file| file.waits()) {
        match sent.get(&file.id()) {
            Some(Ok(name)) => file.arrive(name),
            Some(Err(why)) => {
                file.fail(why);
                lost.push(why.clone());
            }
            None => {}
        }
    }
    lost
}

impl<T: Sent> Desk<T> {
    /// Keep a draft. One that is there already stays, before this one.
    pub fn keep(&mut self, key: &str, draft: Draft<T>) {
        if is_empty(&draft) {
            return;
        }
        let (text, files) = self.drafts.entry(key.to_owned()).or_default();
        if !text.trim().is_empty() && !draft.0.trim().is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(&draft.0);
        files.extend(draft.1);
        self.unsaid.extend(settle(&self.sent, files));
    }

    pub fn take(&mut self, key: &str) -> Draft<T> {
        self.drafts.remove(key).unwrap_or_default()
    }

    pub fn has(&self, key: &str) -> bool {
        self.drafts.contains_key(key)
    }

    /// A field shows this message from now on, so nothing is laid down beside it.
    pub fn show(&mut self, key: &str) -> Draft<T> {
        self.shown.insert(key.to_owned());
        self.take(key)
    }

    /// The field lets go of it. What came back meanwhile finds its place.
    pub fn hide(&mut self, key: &str, now: Draft<T>) {
        self.shown.remove(key);
        self.keep(key, now);
        for back in self.back(key) {
            self.lay_back(key, back);
        }
    }

    fn lay_back(&mut self, key: &str, back: Back<T>) {
        let taken = back.why.is_none();
        self.unsaid.extend(back.why);
        if self.has(key) {
            self.aside.push((back.draft, taken));
        } else {
            self.keep(key, back.draft);
        }
    }

    /// A message came back: to the field that shows its thread, else to the draft there, or aside when there is one.
    pub fn refused(&mut self, key: &str, draft: Draft<T>, why: Option<String>) {
        let back = Back { draft, why };
        if self.shown.contains(key) {
            self.back.push((key.to_owned(), back));
        } else {
            self.lay_back(key, back);
        }
    }

    pub fn waits(&self, key: &str) -> bool {
        self.back.iter().any(|(of, _)| of == key)
    }

    pub fn back(&mut self, key: &str) -> Vec<Back<T>> {
        let own = self.back.extract_if(.., |(of, _)| of == key);
        own.map(|(_, back)| back).collect()
    }

    /// The messages that have no place left but aside, and whether the person took each back.
    pub fn aside(&mut self) -> Vec<(Draft<T>, bool)> {
        std::mem::take(&mut self.aside)
    }

    /// Choose another project: what was typed goes along, unless a draft waits there. Then each keeps its own.
    pub fn turn(&mut self, from: &str, to: &str, now: Draft<T>) {
        let waits = from != to && self.has(to);
        self.keep(if waits { from } else { to }, now);
    }

    /// A file is there, or could not be sent. Its message is wherever it is by now.
    pub fn done(&mut self, id: u64, result: Result<String, String>) {
        self.sent.insert(id, result);
        for (_, files) in self.drafts.values_mut() {
            self.unsaid.extend(settle(&self.sent, files));
        }
    }

    /// The drafts that no field shows.
    pub fn drafts(&self) -> impl Iterator<Item = (&String, &Draft<T>)> {
        self.drafts.iter()
    }

    pub fn shows(&self, key: &str) -> bool {
        self.shown.contains(key)
    }

    /// Bring the files of a shown message up to date. The answer says why some are not there.
    pub fn settle(&self, files: &mut [T]) -> Vec<String> {
        settle(&self.sent, files)
    }

    pub(crate) fn is_quiet(&self) -> bool {
        self.unsaid.is_empty() && self.aside.is_empty()
    }

    pub(crate) fn unsaid(&mut self) -> Vec<String> {
        std::mem::take(&mut self.unsaid)
    }

    /// The drafts that nobody can open any more. One that still gets a file waits for it.
    pub fn adrift(&self, gone: impl Fn(&str) -> bool) -> Vec<String> {
        let lost = self.drafts.iter().filter(|(key, (_, files))| {
            let ready = !files.iter().any(Sent::waits);
            ready && gone(key)
        });
        lost.map(|(key, _)| key.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct File(u64, Option<Result<String, String>>);

    impl Sent for File {
        fn id(&self) -> u64 {
            self.0
        }

        fn waits(&self) -> bool {
            self.1.is_none()
        }

        fn arrive(&mut self, name: &str) {
            self.1 = Some(Ok(name.to_owned()));
        }

        fn fail(&mut self, why: &str) {
            self.1 = Some(Err(why.to_owned()));
        }
    }

    fn draft(text: &str, files: &[u64]) -> Draft<File> {
        (text.to_owned(), files.iter().map(|id| File(*id, None)).collect())
    }

    fn failed(id: u64, why: &str) -> File {
        File(id, Some(Err(why.to_owned())))
    }

    fn there(id: u64) -> File {
        File(id, Some(Ok(format!("f{id}"))))
    }

    #[test]
    fn a_draft_that_still_gets_a_file_stays_with_its_project() {
        let (a, b) = (new_in(Some("a")), new_in(Some("b")));
        let mut all = Desk::default();
        all.keep(&a, draft("Fix the page", &[7]));
        assert_eq!(all.take(&b), draft("", &[]));
        all.keep(&b, draft("other words", &[]));
        all.done(7, Ok("f7".into()));
        assert_eq!(all.take(&a), ("Fix the page".into(), vec![there(7)]));
        assert_eq!(all.take(&a), draft("", &[]));
        assert_eq!(
            (project_of(&a), project_of(&new_in(None)), project_of("t1")),
            (Some("a"), Some(""), None)
        );
    }

    #[test]
    fn a_file_finds_its_message_in_the_window_it_went_to() {
        let mut all = Desk::default();
        all.keep("t1", draft("See", &[1, 2]));
        let (_, mut shown) = all.take("t1");
        all.done(1, Ok("f1".into()));
        assert_eq!(all.settle(&mut shown), Vec::<String>::new());
        assert_eq!(shown, [there(1), File(2, None)]);
        all.done(2, Err("too large".into()));
        assert_eq!(all.settle(&mut shown), ["too large"]);
        assert_eq!(all.settle(&mut shown), Vec::<String>::new());
        assert_eq!(
            (shown.as_slice(), all.is_quiet()),
            (&[there(1), failed(2, "too large")][..], true)
        );
        all.done(3, Ok("f3".into()));
        all.keep("t2", draft("Late", &[3]));
        assert_eq!(all.take("t2").1, [there(3)]);
    }

    #[test]
    fn a_file_that_fails_out_of_sight_is_told_once_and_stays_with_its_message() {
        let mut all = Desk::default();
        all.keep("t1", draft("See", &[1]));
        all.keep("t2", draft("", &[2]));
        all.done(1, Err("no room".into()));
        all.done(2, Err("too large".into()));
        assert_eq!(all.unsaid(), ["no room", "too large"]);
        assert!(all.is_quiet());
        assert_eq!(all.take("t1"), ("See".into(), vec![failed(1, "no room")]));
        assert_eq!(all.take("t2"), (String::new(), vec![failed(2, "too large")]));
    }

    #[test]
    fn what_was_typed_goes_along_to_another_project_and_never_over_its_draft() {
        let mut all = Desk::default();
        all.turn("a", "b", draft("One", &[1]));
        assert_eq!((all.has("a"), all.take("b")), (false, draft("One", &[1])));
        all.keep("c", draft("Two", &[2]));
        all.turn("b", "c", draft("One", &[1]));
        assert_eq!((all.take("b"), all.take("c")), (draft("One", &[1]), draft("Two", &[2])));
        all.keep("d", draft("Kept", &[]));
        all.turn("d", "d", draft("Typed", &[]));
        assert_eq!(all.take("d"), draft("Kept\n\nTyped", &[]));
    }

    #[test]
    fn a_reply_to_a_deleted_thread_never_joins_the_draft_of_a_new_one() {
        let mut all = Desk::default();
        let new = new_in(Some("a"));
        all.keep(&new, draft("A new thread", &[]));
        all.keep("t1", draft("A reply", &[1]));
        let gone = |key: &str| key == "t1";
        assert_eq!(all.adrift(gone), Vec::<String>::new());
        all.done(1, Ok("f1".into()));
        assert_eq!(all.adrift(gone), ["t1"]);
        assert_eq!(all.take("t1"), ("A reply".into(), vec![there(1)]));
        assert_eq!(all.take(&new), draft("A new thread", &[]));
    }

    #[test]
    fn a_refused_message_goes_to_the_draft_of_its_thread_or_aside() {
        let mut all: Desk<File> = Desk::default();
        let why = || Some("offline".to_owned());
        all.refused("t1", draft("One", &[1]), why());
        assert_eq!((all.unsaid(), all.aside().len()), (vec!["offline".to_owned()], 0));
        all.refused("t1", draft("Two", &[]), why());
        all.refused("t1", draft("Three", &[]), None);
        assert_eq!(all.aside(), [(draft("Two", &[]), false), (draft("Three", &[]), true)]);
        assert_eq!(all.take("t1"), draft("One", &[1]));
    }

    #[test]
    fn while_its_thread_is_shown_a_refused_message_waits_for_that_field() {
        let mut all: Desk<File> = Desk::default();
        assert_eq!(all.show("t1"), draft("", &[]));
        all.refused("t1", draft("One", &[]), Some("offline".into()));
        assert!(all.waits("t1") && !all.has("t1") && all.is_quiet());
        let back = all.back("t1");
        assert_eq!(
            (back.len(), &back[0].draft, back[0].why.as_deref()),
            (1, &draft("One", &[]), Some("offline"))
        );
        assert!(!all.waits("t1"));
    }

    #[test]
    fn a_window_that_closes_leaves_two_messages_as_two() {
        let mut all: Desk<File> = Desk::default();
        all.show("t1");
        all.refused("t1", draft("Sent", &[1]), Some("offline".into()));
        all.hide("t1", draft("Typed since", &[]));
        assert_eq!(all.take("t1"), draft("Typed since", &[]));
        assert_eq!(all.aside(), [(draft("Sent", &[1]), false)]);
        all.show("t2");
        all.hide("t2", draft("", &[]));
        all.refused("t2", draft("Sent", &[]), None);
        assert_eq!((all.show("t2"), all.aside().len()), (draft("Sent", &[]), 0));
    }

    #[test]
    fn the_draft_of_a_removed_project_is_nobody_elses() {
        let mut all: Desk<File> = Desk::default();
        let (a, b) = (new_in(Some("a")), new_in(Some("b")));
        all.show(&a);
        all.hide(&a, draft("For a", &[1]));
        assert_eq!(all.show(&b), draft("", &[]));
        let gone = |key: &str| project_of(key) == Some("a");
        assert_eq!(all.adrift(gone), Vec::<String>::new());
        all.done(1, Ok("f1".into()));
        assert_eq!(all.adrift(gone), [a]);
    }
}
