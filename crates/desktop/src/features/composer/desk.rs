use gpui::{App, Context};
use shed_ui_client::Link;

use super::attach::Attached;
use super::drafts::{Draft, Sent as _, is_empty, project_of};
use super::recall::Stashed;
use super::{Begun, Composer, ID, Own};
use crate::base::apart::main_window;
use crate::base::here::{Here, fresh};
use crate::base::part::Asks;
use crate::base::prefs::{Prefs, Saved};
use crate::base::returned::{Back, Returned, give_back, hand_over, waiting};

const GONE: &str = "A message that can no longer be sent there is put aside. ⌘S brings it back.";
const REFUSED: &str = "The message that did not go out is put aside. ⌘S brings it back.";
const SWAPPED: &str = "What you had typed is put aside. ⌘S brings it back.";

fn is_gone(here: &Here, key: &str) -> bool {
    if let Some(project) = project_of(key) {
        return !project.is_empty() && here.project(project).is_none();
    }
    let thread = here.snap.threads.iter().find(|t| t.id == key);
    thread.is_none_or(|t| t.moved.is_some())
}

fn attached(files: Vec<(String, String)>) -> Vec<Attached> {
    let known = |(name, upload)| Attached::known(fresh(), name, upload);
    files.into_iter().map(known).collect()
}

fn uploaded(files: Vec<Attached>) -> Vec<(String, String)> {
    files.into_iter().filter_map(|a| Some((a.name, a.upload?))).collect()
}

pub(super) fn came_back(key: &str, draft: Draft<Attached>, why: Option<String>, cx: &mut App) {
    if main_window(cx).is_some() || draft.1.iter().any(Attached::waits) {
        cx.default_global::<Begun>().refused(key, draft, why);
        return;
    }
    let back = Back {
        thread: Some(key.to_owned()),
        text: draft.0,
        files: uploaded(draft.1),
        why,
    };
    give_back(back, cx);
}

impl Composer {
    fn cleans(&self, cx: &App) -> bool {
        main_window(cx) == Some(self.window)
    }

    pub(super) fn own_now(&mut self, cx: &App) {
        let prefs = &self.here.read(cx).prefs;
        self.own = prefs.newest(cx.try_global::<Saved>().map(|saved| &saved.prefs)).own(ID);
    }

    pub(super) fn change_stash<T>(&mut self, change: impl FnOnce(&mut Vec<Stashed>) -> T, cx: &mut Context<Self>) -> T {
        self.own_now(cx);
        let out = change(&mut self.own.stash);
        self.remember(ID, &self.own, cx);
        out
    }

    pub(super) fn hear_desk(&mut self, cx: &mut Context<Self>) {
        let mut lost = Vec::new();
        let (mut waits, mut quiet) = (false, true);
        if let Some(desk) = cx.try_global::<Begun>() {
            lost = desk.settle(&mut self.attached);
            waits = self.held.as_ref().is_some_and(|key| desk.waits(key));
            quiet = desk.is_quiet();
        }
        if waits {
            self.take_in(cx);
        }
        if !quiet && self.cleans(cx) {
            let desk = cx.default_global::<Begun>();
            lost.extend(desk.unsaid());
            for draft in desk.aside() {
                self.put_aside(draft, REFUSED, cx);
            }
        }
        for why in lost {
            self.notice(why, true, cx);
        }
        self.put_moved(cx);
        self.sweep(cx);
        cx.notify();
    }

    fn take_in(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.held.clone() else { return };
        for back in cx.default_global::<Begun>().back(&key) {
            let taken = back.why.is_none();
            if let Some(why) = back.why {
                self.notice(why, true, cx);
            }
            let empty = self.field.read(cx).text().trim().is_empty() && self.attached.is_empty();
            let ready = !self.attached.iter().any(Attached::waits);
            if empty || taken && ready {
                let now = self.lay_down(cx);
                self.put_aside(now, SWAPPED, cx);
                let (text, files) = back.draft;
                self.attached = files;
                self.field.update(cx, |c, cx| c.set(text, cx));
            } else {
                self.put_aside(back.draft, REFUSED, cx);
            }
        }
    }

    pub(super) fn hear_returned(&mut self, cx: &mut Context<Self>) {
        if !self.cleans(cx) || cx.try_global::<Returned>().is_none_or(|r| r.0.is_empty()) {
            return;
        }
        for mut back in std::mem::take(&mut cx.default_global::<Returned>().0) {
            if let Some(thread) = back.thread.take() {
                let draft = (back.text, attached(back.files));
                cx.default_global::<Begun>().refused(&thread, draft, back.why);
            } else {
                self.lay_aside(back, cx);
            }
        }
    }

    fn lay_aside(&mut self, back: Back, cx: &mut Context<Self>) {
        if let Some(why) = back.why {
            self.notice(why, true, cx);
        }
        self.put_aside((back.text, attached(back.files)), REFUSED, cx);
    }

    pub(super) fn collect(&mut self, cx: &mut Context<Self>) {
        if !self.cleans(cx) {
            return;
        }
        if !waiting(&Prefs::current(cx)).is_empty() {
            let put = |own: &mut Own, back: &Back| {
                let (text, files) = (back.text.clone(), back.files.clone());
                own.stash.insert(0, Stashed { text, files });
            };
            let mut all = Vec::new();
            self.set_prefs(|prefs| all = hand_over(prefs, ID, put), cx);
            self.own_now(cx);
            for why in all.into_iter().filter_map(|back| back.why) {
                self.notice(why, true, cx);
            }
            self.notice(REFUSED, false, cx);
        }
        self.hear_returned(cx);
        self.hear_desk(cx);
    }

    pub(super) fn sweep(&mut self, cx: &mut Context<Self>) {
        let here = self.here.read(cx);
        if !self.cleans(cx) || here.link != Link::Online || here.snap.host.is_empty() {
            return;
        }
        let lost = cx.try_global::<Begun>();
        let lost = lost.map_or_default(|desk| desk.adrift(|key| is_gone(here, key)));
        for key in lost {
            let draft = cx.default_global::<Begun>().take(&key);
            self.put_aside(draft, GONE, cx);
        }
    }

    pub(super) fn put_moved(&mut self, cx: &mut Context<Self>) {
        let open = self.here.read(cx).open.as_ref();
        let moved = open.is_some_and(|o| o.thread.moved.is_some());
        if moved && !self.attached.iter().any(Attached::waits) {
            let draft = self.lay_down(cx);
            self.put_aside(draft, GONE, cx);
        }
    }

    fn put_aside(&mut self, draft: Draft<Attached>, said: &'static str, cx: &mut Context<Self>) {
        if is_empty(&draft) {
            return;
        }
        let (text, files) = draft;
        let files = uploaded(files);
        self.change_stash(|stash| stash.insert(0, Stashed { text, files }), cx);
        self.notice(said, false, cx);
    }
}
