use std::sync::Arc;

use gpui::{App, Context, Window};
use shed_ui_client::Link;
use shed_ui_core::{Command, ThreadCall, keys};

use super::attach::Attached;
use super::drafts::{Draft, Sent as _, is_empty, project_of};
use super::{Begun, Composer, ID};
use crate::base::apart::main_window;
use crate::base::here::{Here, fresh};
use crate::base::paper::{self, Kept, Paper, SENT, SIDE};
use crate::base::part::Asks;
use crate::base::posts::{bring_home, settled, take_back};
use crate::base::prefs::Prefs;
use crate::base::returned::{Back, Returned, give_back};
use crate::base::stash::{Stashed, put_aside};

const GONE: &str = "A message that can no longer be sent there is put aside. ⌘S brings it back.";
const REFUSED: &str = "The message that did not go out is put aside. ⌘S brings it back.";
const TAKEN: &str = "The message you took back is in the stash. ⌘S brings it back.";
const LEFT: &str = "A message had not gone out when the app was closed";
const KEY: &str = "It holds a key, so it is not kept after quitting.";
const SWAPPED: &str = "What you had typed is put aside. ⌘S brings it back.";

const fn said(taken: bool) -> &'static str {
    if taken { TAKEN } else { REFUSED }
}

fn is_draft(key: &str) -> bool {
    !key.starts_with(SIDE) && !key.starts_with(SENT)
}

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

pub(super) fn uploaded(files: Vec<Attached>) -> Vec<(String, String)> {
    files.into_iter().filter_map(|a| Some((a.name, a.upload?))).collect()
}

fn kept(key: &str, (text, files): &Draft<Attached>) -> Kept {
    let lost = files.iter().filter_map(Attached::owed);
    let files = files.iter().filter_map(|a| Some((a.name.clone(), a.upload.clone()?)));
    Kept {
        key: key.to_owned(),
        text: text.clone(),
        files: files.collect(),
        lost: lost.collect(),
        ..Kept::default()
    }
}

fn draft(kept: Kept) -> Draft<Attached> {
    let mut files = attached(kept.files);
    let lost = kept.lost.into_iter();
    files.extend(lost.map(|(name, path)| Attached::lost(fresh(), name, &path)));
    (kept.text, files)
}

pub(super) fn open_desk(cx: &mut App) {
    if cx.has_global::<Begun>() {
        return;
    }
    let mut desk = Begun::default();
    let all = paper::paper(cx).all().filter(|kept| is_draft(&kept.key));
    for kept in all.cloned().collect::<Vec<_>>() {
        desk.keep(&kept.key.clone(), draft(kept));
    }
    cx.set_global(desk);
}

pub(super) fn file_drafts(cx: &mut App) {
    let (Some(desk), Some(paper)) = (cx.try_global::<Begun>(), cx.try_global::<Paper>()) else {
        return;
    };
    let own = |key: &&String| is_draft(key) && !desk.has(key) && !desk.shows(key);
    let gone = paper.all().map(|kept| &kept.key).filter(own).map(|key| Kept {
        key: key.clone(),
        ..Kept::default()
    });
    let all: Vec<Kept> = desk.drafts().map(|(key, draft)| kept(key, draft)).chain(gone).collect();
    for kept in all {
        let holds = !keys::within(&kept.text).is_empty();
        paper::put(kept, holds, cx);
    }
}

fn found_out(kept: Kept, arrived: Option<bool>, cx: &mut App) {
    match arrived {
        Some(true) => paper::answered(kept.key.strip_prefix(SENT).unwrap_or_default(), cx),
        Some(false) => bring_home(kept, Some(LEFT.to_owned()), cx),
        None => paper::paper(cx).doubt_again(kept),
    }
}

pub(super) fn came_back(key: &str, draft: Draft<Attached>, why: Option<String>, cx: &mut App) {
    if main_window(cx).is_some() || draft.1.iter().any(Attached::waits) {
        cx.default_global::<Begun>().refused(key, draft, why);
        file_drafts(cx);
        return;
    }
    let back = Back {
        thread: Some(key.to_owned()),
        text: draft.0,
        files: uploaded(draft.1),
        why,
        ..Back::default()
    };
    give_back(back, cx);
}

impl Composer {
    fn cleans(&self, cx: &App) -> bool {
        main_window(cx) == Some(self.window)
    }

    pub(super) fn own_now(&mut self, cx: &App) {
        let prefs = &self.here.read(cx).prefs;
        self.own = prefs.newest(Prefs::current(cx)).own(ID);
    }

    pub(super) fn say_aside(&self, said: &str, holds_key: bool, cx: &mut Context<Self>) {
        let text = if holds_key {
            format!("{said} {KEY}")
        } else {
            said.to_owned()
        };
        self.notice(text, holds_key, cx);
    }

    pub(super) fn clear_doubts(&self, cx: &mut Context<Self>) {
        let here = self.here.read(cx);
        let doubts = cx.try_global::<Paper>().is_some_and(Paper::has_doubts);
        let session = here.session.clone().filter(|_| here.link == Link::Online);
        let Some(session) = session.filter(|_| doubts && self.cleans(cx)) else {
            return;
        };
        for kept in paper::paper(cx).doubts() {
            let session = Arc::clone(&session);
            let once = kept.key.strip_prefix(SENT).unwrap_or_default().to_owned();
            let asked = cx.background_executor().spawn(async move { session.arrived(&once) });
            cx.spawn(async move |_, cx| {
                let arrived = asked.await;
                cx.update(|cx| found_out(kept, arrived.ok(), cx));
            })
            .detach();
        }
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
            for (draft, taken) in desk.aside() {
                self.put_aside(draft, said(taken), cx);
            }
        }
        for why in lost {
            self.notice(why, true, cx);
        }
        self.put_moved(cx);
        self.sweep(cx);
        self.write_down(cx);
        file_drafts(cx);
        cx.notify();
    }

    pub(super) fn write_down(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.held.clone() {
            let text = self.field.read(cx).text().to_owned();
            let holds = self.holds_key(&text);
            paper::put(kept(&key, &(text, self.attached.clone())), holds, cx);
        }
    }

    pub(super) fn hear_paper(&mut self, cx: &mut Context<Self>) {
        if self.cleans(cx)
            && cx.try_global::<Paper>().is_some_and(Paper::has_news)
            && let Some(why) = paper::paper(cx).tell()
        {
            self.notice(why, true, cx);
        }
    }

    fn take_in(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.held.clone() else { return };
        for back in cx.default_global::<Begun>().back(&key) {
            let taken = back.why.is_none();
            if let Some(why) = back.why {
                self.notice(why, true, cx);
            }
            let empty = self.field.read(cx).text().trim().is_empty() && self.attached.is_empty();
            let ready = self.attached.iter().all(Attached::is_there);
            if empty || taken && ready {
                let now = self.lay_down(cx);
                self.put_aside(now, SWAPPED, cx);
                let (text, files) = back.draft;
                self.attached = files;
                self.field.update(cx, |c, cx| c.set(text, cx));
            } else {
                self.put_aside(back.draft, said(taken), cx);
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
        let taken = back.why.is_none();
        if let Some(why) = back.why {
            self.notice(why, true, cx);
        }
        if back.aside {
            self.notice(said(taken), false, cx);
        }
        self.put_aside((back.text, attached(back.files)), said(taken), cx);
    }

    pub(super) fn collect(&mut self, cx: &mut Context<Self>) {
        if self.cleans(cx) {
            self.hear_returned(cx);
            self.hear_desk(cx);
        }
    }

    pub(super) fn take_letter(&mut self, once: &str, edit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (kept, asked) = match take_back(once, cx) {
            Ok(both) => both,
            Err(why) => return self.notice(why, false, cx),
        };
        let empty = self.field.read(cx).text().trim().is_empty() && self.attached.is_empty();
        let sent = kept.clone();
        if edit && empty && self.held.as_ref() == Some(&kept.to) {
            if let Command::Thread(ThreadCall::Start(start)) = asked {
                self.choose_again(start, cx);
            }
            let (text, files) = draft(kept);
            self.attached = files;
            self.field.update(cx, |c, cx| c.set(text, cx));
            self.write_down(cx);
            self.focus(window, cx);
        } else if edit {
            self.put_aside(draft(kept), TAKEN, cx);
        }
        settled(&sent, cx);
        cx.notify();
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
        self.sweep_sides(cx);
    }

    fn sweep_sides(&mut self, cx: &mut Context<Self>) {
        let here = self.here.read(cx);
        let away = |id: &str| here.snap.threads.iter().any(|t| t.id == id && t.archived);
        let gone = |kept: &&Kept| {
            let chat = kept.key.strip_prefix(SIDE);
            let chat = chat.map(|id| project_of(id).unwrap_or(id));
            chat.is_some_and(|id| away(id) || is_gone(here, id))
        };
        let Some(paper) = cx.try_global::<Paper>() else { return };
        let lost: Vec<Kept> = paper.all().filter(gone).cloned().collect();
        for Kept { key, text, .. } in lost {
            self.put_aside((text, Vec::new()), GONE, cx);
            paper::put(Kept { key, ..Kept::default() }, false, cx);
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
        let lost = files.iter().filter_map(Attached::owed).collect();
        let files = uploaded(files);
        let new = Stashed { text, files, lost };
        let holds = new.holds_key();
        put_aside(new, cx);
        self.say_aside(said, holds, cx);
    }
}
