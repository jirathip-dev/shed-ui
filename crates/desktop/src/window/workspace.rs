use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, Context, Entity, FocusHandle, Focusable, Subscription, Window};
use shed_ui_client::{Link, Session};
use shed_ui_core::{GitCall, Reply, Status, ThreadCall};
use shed_ui_kit::{Theme, ends_with};

use super::apart::{into, show_in, tell_in};
use crate::base::apart::main_window;
use crate::base::faces::keep;
use crate::base::here::{Dialog, Here, News, Open, Synced, View, Wish, fresh};
use crate::base::paper::Paper;
use crate::base::part::Asks;
use crate::base::posts::{Line, has_line, hurry, keep_line};
use crate::base::prefs::{Edge, Prefs};
use crate::base::service;
use crate::base::stops::{inside, up};
use crate::base::text::lead;
use crate::features::FEATURES;

pub struct Notice {
    pub id: u64,
    pub text: String,
    pub bad: bool,
    pub undo: bool,
}

/// The window: it connects, decides what is shown and passes news on to the features.
pub struct Workspace {
    pub here: Entity<Here>,
    pub trouble: Option<String>,
    pub dialog: Option<Dialog>,
    pub notices: Vec<Notice>,
    pub focus: FocusHandle,
    pub dragged: Option<Edge>,
    pub unkept: Option<String>,
    _held: Vec<Subscription>,
}

impl Asks for Workspace {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Workspace {
    fn watch(here: &Entity<Here>, window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
        let [arranged, saved] = Self::listen(window, cx);
        vec![
            arranged,
            saved,
            cx.observe_global_in::<Paper>(window, |this, _, cx| this.look_kept(cx)),
            ends_with(here, Here::end, cx),
            cx.subscribe_in(here, window, |this, _, wish, window, cx| this.grant(wish, window, cx)),
            cx.on_focus_lost(window, Self::focus_again),
            cx.observe_window_appearance(window, |this, window, cx| {
                let prefs = &this.here.read(cx).prefs;
                Theme::apply(prefs.appearance(), window.appearance(), prefs.changes.blue, cx);
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.seen(window, cx);
                    this.read_git(window, cx);
                    this.spread(&News::Active, window, cx);
                }
            }),
        ]
    }

    pub fn new(alone: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let here = cx.new(|cx| Here::new(alone, FEATURES, Prefs::current(cx)));
        lead(&here, window, cx);
        let prefs = &here.read(cx).prefs;
        Theme::apply(prefs.appearance(), window.appearance(), prefs.changes.blue, cx);
        let parts: Vec<_> = FEATURES.iter().map(|f| (f.open)(&here, window, cx)).collect();
        here.update(cx, |here, _| here.parts = parts.into());
        let held = Self::watch(&here, window, cx);
        let mut this = Self {
            here,
            trouble: None,
            dialog: None,
            notices: Vec::new(),
            focus: cx.focus_handle(),
            dragged: None,
            unkept: None,
            _held: held,
        };
        window.on_window_should_close(cx, Self::closing(cx));
        this.look_kept(cx);
        this.connect(window, cx);
        this.spread(&News::Entered, window, cx);
        #[cfg(feature = "shots")]
        if this.here.read(cx).alone.is_none() {
            super::shots::run(window, cx);
        }
        this.focus_again(window, cx);
        this
    }

    fn look_kept(&mut self, cx: &mut Context<Self>) {
        let now = cx.try_global::<Paper>().and_then(Paper::unkept);
        if self.unkept.as_ref() != now {
            self.unkept = now.cloned();
            cx.notify();
        }
    }

    pub fn connect(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.trouble = None;
        let notify = Arc::new(tokio::sync::Notify::new());
        let wake = Arc::clone(&notify);
        let first = !has_line(cx);
        let opening = cx.background_executor().spawn(async move {
            let (url, token) = (service::url(), service::ensure()?);
            let line = first.then(|| Line::open(&url, &token)).transpose();
            let session = Session::open(&url, &token, move || wake.notify_one());
            let both = session.and_then(|session| Ok((Arc::new(session), line?)));
            both.map_err(|e| e.to_string())
        });
        cx.spawn_in(window, async move |this, cx| {
            let opened = opening.await;
            let online = this.update_in(cx, |this, window, cx| {
                cx.notify();
                match opened {
                    Ok((session, line)) => {
                        if let Some(line) = line {
                            keep_line(line, cx);
                        }
                        this.here.update(cx, |here, _| here.session = Some(session));
                        this.fetch(window, cx);
                        true
                    }
                    Err(why) => {
                        this.trouble = Some(why);
                        false
                    }
                }
            });
            if !matches!(online, Ok(true)) {
                return;
            }
            loop {
                notify.notified().await;
                if this.update_in(cx, Self::sync).is_err() {
                    return;
                }
                cx.background_executor().timer(Duration::from_millis(30)).await;
            }
        })
        .detach();
    }

    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let status = |here: &Here| here.open.as_ref().map(|o| o.thread.status);
        let was = status(self.here.read(cx));
        let Some(synced) = self.here.update(cx, |here, _| take(here)) else {
            return;
        };
        let agents = &self.here.read(cx).snap.agents;
        if synced.before.as_ref().is_some_and(|before| before.agents != *agents) {
            let agents = agents.clone();
            keep(&agents, cx);
        }
        if synced.relinked && self.here.read(cx).link == Link::Online {
            hurry(cx);
        }
        if let Some(view) = self.here.update(cx, |here, _| here.instead()) {
            if self.here.read(cx).alone.is_some() {
                self.close(window, cx);
                return;
            }
            self.enter(view, window, cx);
        }
        self.spread(&News::Synced(Rc::new(synced)), window, cx);
        let here = self.here.read(cx);
        let (now, tab) = (status(here), here.tab);
        if was.is_some_and(Status::busy) && now.is_some_and(|s| !s.busy()) {
            self.read_git(window, cx);
            self.again(tab, window, cx);
        }
        if window.is_window_active() {
            self.seen(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn spread(&self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        let parts = Rc::clone(&self.here.read(cx).parts);
        for part in parts.iter() {
            part.hear(news, window, cx);
        }
    }

    fn grant(&mut self, wish: &Wish, window: &mut Window, cx: &mut Context<Self>) {
        match wish {
            Wish::Show(view) => match self.elsewhere(view, cx) {
                Some(other) => {
                    let view = view.clone();
                    cx.defer(move |cx| show_in(Some(other), view, cx));
                }
                None => self.enter(view.clone(), window, cx),
            },
            Wish::Into(view, news) => {
                if let Some(other) = self.elsewhere(view, cx) {
                    let (view, news) = (view.clone(), news.clone());
                    cx.defer(move |cx| into(other, view, news, cx));
                } else {
                    self.enter(view.clone(), window, cx);
                    self.spread(news, window, cx);
                }
            }
            Wish::Apart(thread) => self.part(thread, window, cx),
            Wish::Notice(text, bad) => self.say(text.clone(), *bad, false, cx),
            Wish::Offer(text) => self.say(text.clone(), false, true, cx),
            Wish::Open(dialog) => self.cover(dialog.clone(), window, cx),
            Wish::Dismiss => {
                self.uncover(window, cx);
            }
            Wish::Panel(id) => self.toggle(id, window, cx),
            Wish::Git => self.read_git(window, cx),
            Wish::Repo(name) => self.look_in(name.clone(), window, cx),
            Wish::Again => self.again(self.here.read(cx).tab, window, cx),
            Wish::Tell(news) => {
                if matches!(news, News::Undo) {
                    self.notices.retain(|n| !n.undo);
                }
                match (news, main_window(cx).filter(|_| self.here.read(cx).alone.is_some())) {
                    (News::Next, Some(_)) => {}
                    (News::Search, Some(main)) => cx.defer(move |cx| tell_in(main, News::Search, cx)),
                    _ => self.spread(news, window, cx),
                }
            }
        }
    }

    fn again(&self, tab: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = tab {
            self.spread(&News::Stale(tab), window, cx);
        }
    }

    fn cover(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) {
        self.no_menu(cx);
        window.focus(dialog.focus.as_ref().unwrap_or(&self.focus), cx);
        self.dialog = Some(dialog);
        cx.notify();
    }

    fn focus_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.writes(cx) {
            self.spread(&News::Prompt, window, cx);
        } else {
            window.focus(&self.focus, cx);
        }
    }

    fn uncover(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let open = self.dialog.take().is_some() || self.here.update(cx, |here, _| here.no_menu());
        if open {
            self.focus_again(window, cx);
            cx.notify();
        }
        open
    }

    pub(crate) fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.uncover(window, cx) && self.on_page(cx) {
            self.leave_page(cx);
        }
    }

    pub(super) fn back(&self, cx: &App) -> Option<String> {
        let here = self.here.read(cx);
        let own = here.page.as_ref().and_then(|(_, back)| back.clone());
        own.or_else(|| here.page_place().and_then(up).map(str::to_owned))
    }

    pub(crate) fn leave_page(&self, cx: &mut Context<Self>) {
        let here = self.here.read(cx);
        if let Some(back) = self.back(cx) {
            self.go(back, cx);
        } else if here.page_place().is_some_and(inside) {
            let before = here.before.clone();
            self.show(before, cx);
        }
    }

    pub(super) fn say(&mut self, text: String, bad: bool, undo: bool, cx: &mut Context<Self>) {
        let id = fresh();
        self.notices.retain(|n| n.text != text);
        self.notices.push(Notice { id, text, bad, undo });
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(if bad { 9 } else { 5 }))
                .await;
            this.update(cx, |this, cx| {
                this.notices.retain(|n| n.id != id);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn enter(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        self.no_menu(cx);
        self.dialog = None;
        cx.notify();
        let here = self.here.read(cx);
        if view == *here.view() && here.open.is_some() {
            self.spread(&News::Prompt, window, cx);
            return;
        }
        self.spread(&News::Leaving, window, cx);
        self.here.update(cx, |here, _| here.enter(view));
        self.keep_last(cx);
        self.spread(&News::Entered, window, cx);
        self.focus_again(window, cx);
        self.fetch(window, cx);
    }

    fn keep_last(&self, cx: &mut Context<Self>) {
        let here = self.here.read(cx);
        let last = here.thread_id().filter(|_| here.alone.is_none()).map(str::to_owned);
        if last.is_some() && last != here.prefs.last {
            self.set_prefs(|p| p.last = last, cx);
        }
    }

    fn fetch(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(thread) = self.thread_id(cx) {
            self.ask(ThreadCall::Open { thread }, window, cx, |this, _, window, cx| {
                this.read_git(window, cx);
                this.shown(window, cx);
            });
        } else if self.writes(cx) {
            self.shown(window, cx);
        }
    }

    fn shown(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.here.read(cx).tab {
            self.spread(&News::Shown(tab), window, cx);
        }
    }

    fn seen(&self, window: &Window, cx: &mut Context<Self>) {
        let unread = self.here.update(cx, |here, _| {
            let open = here.open.as_mut().filter(|o| o.thread.unread)?;
            open.thread.unread = false;
            Some(open.thread.id.clone())
        });
        if let Some(thread) = unread {
            self.tell(ThreadCall::Seen { thread }, window, cx);
        }
    }

    fn look_in(&self, name: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.no_menu(cx);
        self.here.update(cx, |here, _| {
            if let Some(git) = &mut here.git {
                git.at = name;
            }
        });
        self.read_git(window, cx);
        self.again(self.here.read(cx).tab, window, cx);
    }

    fn read_git(&self, window: &Window, cx: &Context<Self>) {
        let Some(thread) = self.here.read(cx).repo_id() else {
            return;
        };
        let asked = thread.clone();
        self.ask_or(
            GitCall::Status { thread },
            window,
            cx,
            move |this, reply, _, cx| {
                if let Reply::Git { git } = reply
                    && this.here.read(cx).repo_id().as_ref() == Some(&asked)
                {
                    this.here.update(cx, |here, _| here.git = Some(git));
                }
            },
            |_, _, _, _| (),
        );
    }

    pub fn toggle(&self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.here.read(cx);
        let panel = FEATURES.iter().filter_map(|f| f.panel).find(|p| p.id == id);
        if panel.is_none_or(|p| p.needs_thread) && here.thread_id().is_none() {
            return;
        }
        let tab = (here.tab != Some(id)).then_some(id);
        self.here
            .update(cx, |here, _| (here.tab, here.last_tab) = (tab, Some(id)));
        if let Some(tab) = tab {
            self.shown(window, cx);
            self.spread(&News::Opened(tab), window, cx);
        } else {
            self.spread(&News::Prompt, window, cx);
        }
        cx.notify();
    }
}

fn take(here: &mut Here) -> Option<Synced> {
    let session = here.session.clone()?;
    let link = session.link();
    let relinked = link != here.link;
    here.link = link;
    let store = session.store();
    let changed = here.snap != store.snapshot;
    let before = changed.then(|| std::mem::replace(&mut here.snap, store.snapshot.clone()));
    let current = here.thread_id().and_then(|id| store.thread(id));
    let detail = current.and_then(|t| store.details.get(&t.id));
    here.cards.retain(|(thread, _), _| {
        if current.is_some_and(|t| t.id == *thread) {
            return detail.is_none_or(|d| d.approval.is_some());
        }
        !changed || store.thread(thread).is_some_and(|t| t.status == Status::Approval)
    });
    if let Some(d) = detail {
        here.open = Some(Open {
            thread: d.thread.clone(),
            approval: d.approval.clone(),
            modes: d.modes.clone(),
            mode: d.mode.clone(),
            commands: d.commands.clone(),
            terminals: d.terminals.clone(),
            queued: d.queued.clone(),
            keys: d.keys.clone(),
        });
    }
    Some(Synced { before, relinked })
}
