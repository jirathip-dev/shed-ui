mod team;
mod view;

use std::collections::BTreeSet;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Entity, Focusable as _, ScrollHandle, Subscription, Window, actions, px};
use shed_ui_core::call::StartThread;
use shed_ui_core::fmt::quoted;
use shed_ui_core::timeline::{self, Row};
use shed_ui_core::{Detail, Reply, Thread, ThreadCall, keys};
use shed_ui_kit::{Field, FieldEvent, Icon};

use crate::base::asks::shorten;
use crate::base::feature::{Feature, Key, Offer, Panel, Slash};
use crate::base::here::{Here, News, View, Wish};
use crate::base::paper::{self, Kept, Paper, SIDE as SIDE_KEY, leaves};
use crate::base::part::{Asks, Part, Slot, on, open};
use crate::base::posts::{Posts, settled, take_back};
use crate::base::returned::{Back, give_back};
use crate::base::text::Parsed;

const ID: &str = "aside";
const SIDE: &str = "side";
const BTW: &str = "btw";

actions!(aside, [ToggleAside, NewAside]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[Key::new::<ToggleAside>("aside", "Side chats", "cmd-;", 24).item("View", 24, "Side Chats")],
    offers: &[Offer::new::<NewAside>("New side chat", Icon::Chat, 12).in_thread()],
    panel: Some(Panel {
        id: ID,
        name: "Side chat",
        tip: "Side chat (⌘;)",
        icon: Icon::Chat,
        rank: 5,
        needs_thread: true,
        needs_git: false,
        tab: false,
    }),
    slashes: &[
        Slash {
            name: SIDE,
            about: "Ask beside this thread, without adding to it",
        },
        Slash {
            name: BTW,
            about: "The same as /side",
        },
    ],
    ..Feature::new(open::<Aside>)
};

/// The side chats of the open thread: questions that do not add to it.
pub struct Aside {
    here: Entity<Here>,
    shown: Option<String>,
    held: Option<String>,
    field: Entity<Field>,
    parsed: Parsed,
    folds: BTreeSet<u64>,
    starting: bool,
    empty: bool,
    earlier: bool,
    scroll: ScrollHandle,
    _held: [Subscription; 2],
}

impl Asks for Aside {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Aside {
    const PANEL: &'static str = ID;

    fn new(here: Entity<Here>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| Field::new("Ask a side question", cx).many(px(160.)));
        Self {
            here,
            shown: None,
            held: None,
            _held: [
                cx.subscribe_in(&field, window, |this: &mut Self, _, event, window, cx| match event {
                    FieldEvent::Changed => this.write_down(cx),
                    FieldEvent::Submit => this.submit(window, cx),
                    FieldEvent::Escape => this.wish(Wish::Dismiss, cx),
                    _ => {}
                }),
                cx.observe_global::<Posts>(|_, cx| cx.notify()),
            ],
            field,
            parsed: Parsed::default(),
            folds: BTreeSet::new(),
            starting: false,
            empty: false,
            earlier: false,
            scroll: ScrollHandle::new(),
        }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Panel(ID) | Slot::Details)
    }

    fn slot(&mut self, slot: &Slot, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if matches!(slot, Slot::Details) {
            return self.listed(cx).map(IntoElement::into_any_element);
        }
        Some(self.pane(window, cx).into_any_element())
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Leaving => {
                self.pick(None, window, cx);
                (self.starting, self.held) = (false, None);
                self.field.update(cx, |c, cx| c.set("", cx));
            }
            News::Entered => self.hold(cx),
            News::Card => cx.notify(),
            News::Shown(ID) => {
                if !std::mem::take(&mut self.empty) && self.shown.is_none() && !self.starting {
                    let newest = self.all(cx).first().map(|t| t.id.clone());
                    self.pick(newest, window, cx);
                }
            }
            News::Opened(ID) => self.focus(window, cx),
            News::Synced(_) => {
                self.follow(window, cx);
                if self.field.read(cx).text().is_empty() {
                    self.show_draft(cx);
                }
            }
            News::Aside(text) => self.open_with(&quoted(text), window, cx),
            News::Slash(SIDE | BTW, text) if text.is_empty() => self.open_with("", window, cx),
            News::Slash(SIDE | BTW, text) => {
                self.open_with("", window, cx);
                self.start(text.clone(), window, cx);
            }
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, ToggleAside>(root, this, |this, _, cx| this.wish(Wish::Panel(ID), cx));
        on::<_, NewAside>(root, this, |this, window, cx| this.open_with("", window, cx))
    }
}

fn new_in(thread: &str) -> String {
    format!("{SIDE_KEY}new/{thread}")
}

fn put_aside(text: String, why: Option<String>, cx: &mut App) {
    let back = Back {
        text,
        why,
        ..Back::default()
    };
    give_back(back, cx);
}

impl Aside {
    fn hold(&mut self, cx: &mut Context<Self>) {
        let new = self.thread_id(cx).map(|id| new_in(&id));
        let own = self.shown.as_ref().map(|id| format!("{SIDE_KEY}{id}"));
        self.held = new.map(|new| own.unwrap_or(new));
        self.field.update(cx, |c, cx| c.set("", cx));
        self.show_draft(cx);
    }

    fn show_draft(&self, cx: &mut Context<Self>) {
        let draft = self.held.as_ref().zip(cx.try_global::<Paper>());
        let draft = draft
            .and_then(|(key, paper)| paper.get(key))
            .map(|kept| kept.text.clone());
        if let Some(text) = draft {
            self.field.update(cx, |c, cx| c.set(text, cx));
        }
    }

    fn write_down(&self, cx: &mut Context<Self>) {
        if let Some(key) = self.held.clone() {
            let text = self.field.read(cx).text().to_owned();
            let holds = !keys::within(&text).is_empty();
            paper::put(
                Kept {
                    key,
                    text,
                    ..Kept::default()
                },
                holds,
                cx,
            );
        }
    }

    fn all(&self, cx: &App) -> Vec<Thread> {
        let here = self.here.read(cx);
        let parts = here.thread_id().zip(here.session.as_ref());
        parts.map_or_default(|(id, session)| session.store().asides(id))
    }

    fn detail<T>(&self, cx: &App, read: impl FnOnce(&Detail) -> T) -> Option<T> {
        let session = self.here.read(cx).session.as_ref()?;
        session.store().details.get(self.shown.as_ref()?).map(read)
    }

    fn rows(&self, cx: &App) -> Vec<Row> {
        let noise = self.here.read(cx).prefs.noise;
        self.detail(cx, |d| {
            let mut rows = timeline::rows(&d.items, &self.folds, noise);
            if let Some(asked) = &d.approval {
                shorten(self.here.read(cx), &d.thread.id, asked, &mut rows, cx);
            }
            rows
        })
        .unwrap_or_default()
    }

    fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.field.focus_handle(cx);
        window.focus(&handle, cx);
    }

    fn pick(&mut self, id: Option<String>, window: &Window, cx: &mut Context<Self>) {
        if self.shown == id {
            return;
        }
        if let (Some(old), Some(session)) = (&self.shown, &self.here.read(cx).session) {
            session.close(old);
        }
        self.parsed.clear();
        self.folds.clear();
        self.shown.clone_from(&id);
        self.hold(cx);
        cx.notify();
        if let Some(thread) = id {
            self.ask(ThreadCall::Open { thread }, window, cx, |this, _, _, _| {
                this.scroll.scroll_to_bottom();
            });
        }
    }

    fn follow(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(id) = self.shown.clone() else { return };
        let thread = self.all(cx).into_iter().find(|t| t.id == id);
        let Some(thread) = thread else {
            self.pick(None, window, cx);
            return;
        };
        let seen = window.is_window_active() && self.here.read(cx).tab == Some(ID);
        if thread.unread && seen {
            self.tell(ThreadCall::Seen { thread: id }, window, cx);
        }
        if self.at_end() {
            self.scroll.scroll_to_bottom();
        }
    }

    fn at_end(&self) -> bool {
        self.scroll.offset().y + self.scroll.max_offset().y < px(40.)
    }

    fn open_with(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(None, window, cx);
        self.field.update(cx, |c, cx| {
            if !text.is_empty() {
                let end = c.text().len();
                let gap = if end == 0 { "" } else { "\n\n" };
                c.replace(end..end, &format!("{gap}{text}"), cx);
            }
        });
        if self.here.read(cx).tab == Some(ID) {
            self.focus(window, cx);
        } else {
            self.empty = true;
            self.wish(Wish::Panel(ID), cx);
        }
    }

    fn leaves(&self, text: &str, cx: &mut Context<Self>) -> String {
        let to = self.held.clone().unwrap_or_default();
        leaves(&to, text, Vec::new(), !keys::within(text).is_empty(), cx)
    }

    fn submit(&mut self, window: &Window, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        let Some(thread) = self.shown.clone() else {
            self.start(text, window, cx);
            self.field.update(cx, |c, cx| c.set("", cx));
            return;
        };
        self.field.update(cx, |c, cx| c.set("", cx));
        self.scroll.scroll_to_bottom();
        let (files, now) = (Vec::new(), false);
        let call = ThreadCall::Send {
            thread,
            text: text.clone(),
            files,
            now,
        };
        let (gone, shown) = (text.clone(), self.shown.clone());
        let then = move |this: &mut Self, result, _: &mut Window, cx: &mut Context<Self>| {
            if let Err(why) = result {
                this.refused(text, shown.as_ref(), why, cx);
            }
        };
        let sending = (self.leaves(&gone, cx), call.into());
        self.send_safely(sending, window, cx, then, |result, cx| {
            if let Err(why) = result {
                put_aside(gone, Some(why), cx);
            }
        });
    }

    fn refused(&mut self, text: String, shown: Option<&String>, why: String, cx: &mut Context<Self>) {
        if self.shown.as_ref() == shown && self.field.read(cx).text().is_empty() {
            self.notice(why, true, cx);
            self.field.update(cx, |c, cx| c.set(text, cx));
        } else {
            put_aside(text, Some(why), cx);
        }
    }

    fn start(&mut self, text: String, window: &Window, cx: &mut Context<Self>) {
        let Some(parent) = self.thread_id(cx) else { return };
        self.starting = true;
        let (gone, from) = (text.clone(), parent.clone());
        let start = StartThread {
            text: text.clone(),
            beside: Some(parent),
            ..StartThread::default()
        };
        let then = move |this: &mut Self, result, window: &mut Window, cx: &mut Context<Self>| {
            let here = this.thread_id(cx) == Some(from);
            if here {
                this.starting = false;
            }
            match result {
                Ok(Some(Reply::Thread { thread })) if here => this.pick(Some(thread.id), window, cx),
                Ok(_) => {}
                Err(why) if here => this.refused(text, None, why, cx),
                Err(why) => put_aside(text, Some(why), cx),
            }
        };
        let sending = (self.leaves(&gone, cx), ThreadCall::Start(start).into());
        self.send_safely(sending, window, cx, then, |result, cx| {
            if let Err(why) = result {
                put_aside(gone, Some(why), cx);
            }
        });
    }

    fn take_letter(&mut self, once: &str, edit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let kept = match take_back(once, cx) {
            Ok((kept, _)) => kept,
            Err(why) => return self.notice(why, false, cx),
        };
        let empty = self.field.read(cx).text().trim().is_empty();
        if edit && empty && self.held.as_ref() == Some(&kept.to) {
            self.field.update(cx, |c, cx| c.set(kept.text.clone(), cx));
            self.write_down(cx);
            self.focus(window, cx);
        } else if edit {
            put_aside(kept.text.clone(), None, cx);
        }
        settled(&kept, cx);
        cx.notify();
    }

    fn put_away(&mut self, thread: String, window: &Window, cx: &mut Context<Self>) {
        let archived = true;
        self.tell(ThreadCall::Archive { thread, archived }, window, cx);
        self.pick(None, window, cx);
    }

    fn promote(&self, thread: String, cx: &mut Context<Self>) {
        self.show(View::Thread(thread), cx);
    }
}
