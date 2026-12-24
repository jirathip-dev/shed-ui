mod attach;
mod follow;
mod menus;
mod offers;
mod pickers;
mod recall;
mod view;

use std::collections::BTreeMap;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Entity, Focusable as _, Subscription, Window, actions, px};
use serde::{Deserialize, Serialize};
use shed_ui_core::call::StartThread;
use shed_ui_core::fmt::quoted;
use shed_ui_core::mention::LONG_PASTE;
use shed_ui_core::{Defaults, GitCall, Glyph, Reply, Snapshot, ThreadCall};
use shed_ui_kit::{Field, FieldEvent};

use crate::base::feature::{Feature, Key, Page};
use crate::base::here::{Here, News, View, Wish};
use crate::base::part::{Asks, Part, Slot, on, open};
use attach::Attached;
use follow::Follow;
use offers::Offered;
use recall::Stashed;

const ID: &str = "composer";
const PLACE: &str = "app/chat";

actions!(composer, [Attach, StopTurn, SendOther, SendQueued, EditQueued]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[
        Key::new::<Attach>("attach", "Attach files", "cmd-shift-a", 13),
        Key::new::<StopTurn>("stop", "Stop the agent", "cmd-.", 20),
        Key::new::<SendOther>(
            "send-other",
            "Steer instead of queue, or queue instead of steer",
            "cmd-enter",
            21,
        ),
        Key::new::<SendQueued>(
            "send-queued",
            "Send the first waiting message now",
            "cmd-shift-enter",
            22,
        ),
        Key::new::<EditQueued>("edit-queued", "Edit the last waiting message", "alt-up", 23),
    ],
    pages: &[Page::new("Chat", Glyph::Chat, PLACE, 2)],
    ..Feature::new(open::<Composer>)
};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Own {
    stash: Vec<Stashed>,
    follow: Follow,
}

/// The prompt, everything around it, and the screen of a new thread.
pub struct Composer {
    here: Entity<Here>,
    own: Own,
    field: Entity<Field>,
    drafts: BTreeMap<String, (String, Vec<Attached>)>,
    attached: Vec<Attached>,
    offer: Offered,
    recalled: Option<usize>,
    base: Option<String>,
    branches: Vec<String>,
    starting: bool,
    _held: Subscription,
}

impl Asks for Composer {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Composer {
    fn new(here: Entity<Here>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| {
            let mut field =
                Field::new("Ask anything. @ files and threads, # pull requests, / commands", cx).many(px(220.));
            field.recalling = true;
            field.long = LONG_PASTE;
            field
        });
        let own = here.read(cx).prefs.own(ID);
        Self {
            here,
            own,
            _held: cx.subscribe_in(&field, window, |this, _, event, window, cx| {
                this.typed(*event, window, cx);
            }),
            field,
            drafts: BTreeMap::new(),
            attached: Vec::new(),
            offer: Offered::default(),
            recalled: None,
            base: None,
            branches: Vec::new(),
            starting: false,
        }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Main | Slot::Prompt) || matches!(slot, Slot::Page(place) if place == PLACE)
    }

    fn slot(&mut self, slot: &Slot, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if matches!(slot, Slot::Prompt) {
            return Some(self.area(window, cx).into_any_element());
        }
        if matches!(slot, Slot::Page(_)) {
            return Some(self.settings(cx).into_any_element());
        }
        let draft = matches!(self.here.read(cx).view, View::Draft(_));
        draft.then(|| self.draft(window, cx).into_any_element())
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Leaving => self.leave(cx),
            News::Entered => self.arrive(window, cx),
            News::Synced(synced) => {
                if let Some(before) = &synced.before {
                    self.follow_defaults(before, cx);
                    self.settle_project(window, cx);
                }
                self.pick_agent(cx);
            }
            News::Prompt => self.focus(window, cx),
            News::Words(text) => self.add_words(text, window, cx),
            News::Quote(text) => self.add_quote(text, window, cx),
            News::Unsaid(Some(text)) if self.field.read(cx).text().is_empty() => self.add_words(text, window, cx),
            News::Unsaid(_) => self.notice("The conversation is back to before that message", false, cx),
            News::Heard => self.keep_heard(cx),
            News::Send => self.send(false, window, cx),
            News::Attach(paths) => self.attach_paths(paths, window, cx),
            News::Picture(name, png) => self.attach_png(name, png.clone(), window, cx),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, Attach>(root, this, |this, window, cx| this.pick_files(window, cx));
        let root = on::<_, StopTurn>(root, this, |this, window, cx| this.stop(window, cx));
        let root = on::<_, SendOther>(root, this, |this, window, cx| this.send_other(window, cx));
        let root = on::<_, SendQueued>(root, this, |this, window, cx| this.hurry(0, window, cx));
        on::<_, EditQueued>(root, this, |this, window, cx| this.edit_last(window, cx))
    }
}

impl Composer {
    fn draft_key(&self, cx: &gpui::App) -> String {
        self.thread_id(cx).unwrap_or_else(|| "new".into())
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        self.keep_heard(cx);
        self.recalled = None;
        let typed = self.field.read(cx).text().to_owned();
        let attached = std::mem::take(&mut self.attached);
        self.drafts.insert(self.draft_key(cx), (typed, attached));
    }

    fn arrive(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.set_offer(Offered::default(), cx);
        let (text, attached) = self.drafts.remove(&self.draft_key(cx)).unwrap_or_default();
        self.attached = attached;
        self.field.update(cx, |c, cx| c.set(text, cx));
        if let View::Draft(project) = self.here.read(cx).view.clone() {
            self.enter_project(project, window, cx);
        }
    }

    fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.field.focus_handle(cx);
        window.focus(&handle, cx);
    }

    fn add_words(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |c, cx| {
            let end = c.text().len();
            let gap = if c.text().is_empty() || c.text().ends_with(char::is_whitespace) {
                ""
            } else {
                " "
            };
            c.replace(end..end, &format!("{gap}{text}"), cx);
        });
        self.focus(window, cx);
    }

    fn add_quote(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |c, cx| {
            let end = c.text().len();
            let gap = match c.text() {
                "" => "",
                text if text.ends_with("\n\n") => "",
                text if text.ends_with('\n') => "\n",
                _ => "\n\n",
            };
            c.replace(end..end, &format!("{gap}{}", quoted(text)), cx);
        });
        self.focus(window, cx);
    }

    fn keep_heard(&self, cx: &mut Context<Self>) {
        let heard = self.here.update(cx, |here, _| here.heard.take());
        let Some(heard) = heard.filter(|h| !h.is_empty()) else {
            return;
        };
        self.field.update(cx, |c, cx| {
            let at = c.cursor();
            let blank = |c: Option<char>| c.is_none_or(char::is_whitespace);
            let (front, back) = c.text().split_at_checked(at).unwrap_or((c.text(), ""));
            let before = if blank(front.chars().next_back()) { "" } else { " " };
            let after = if blank(back.chars().next()) { "" } else { " " };
            c.replace(at..at, &format!("{before}{heard}{after}"), cx);
        });
    }

    fn settle_project(&mut self, window: &Window, cx: &mut Context<Self>) {
        let here = self.here.read(cx);
        if here.view != View::Draft(None) {
            return;
        }
        if let Some(project) = here.snap.projects.last().map(|p| p.id.clone()) {
            self.enter(project, window, cx);
        }
    }

    fn enter(&mut self, project: String, window: &Window, cx: &mut Context<Self>) {
        let view = View::Draft(Some(project.clone()));
        self.here.update(cx, |here, _| here.view = view);
        self.enter_project(Some(project), window, cx);
    }

    fn follow_defaults(&self, before: &Snapshot, cx: &mut Context<Self>) {
        self.here.update(cx, |here, _| {
            if here.choice == Defaults::default() || here.choice == before.defaults {
                here.choice.clone_from(&here.snap.defaults);
            }
        });
    }

    fn pick_agent(&self, cx: &mut Context<Self>) {
        self.here.update(cx, |here, _| {
            let fits = |id: &String| here.snap.agents.iter().any(|a| a.installed && a.id == *id);
            if !here.choice.agent.as_ref().is_some_and(fits) {
                let ready = || here.snap.agents.iter().filter(|a| a.installed);
                let first = ready().find(|a| a.id == "claude-acp").or_else(|| ready().next());
                here.choice.agent = first.map(|a| a.id.clone());
                (here.choice.model, here.choice.effort) = (None, None);
            }
        });
    }

    fn enter_project(&mut self, project: Option<String>, window: &Window, cx: &mut Context<Self>) {
        self.here.update(cx, |here, _| {
            let known = project.as_deref().and_then(|id| here.project(id));
            let own = known.and_then(|p| p.defaults.clone());
            here.choice = own.unwrap_or_else(|| here.snap.defaults.clone());
        });
        self.pick_agent(cx);
        self.load_branches(project, window, cx);
    }

    fn load_branches(&mut self, project: Option<String>, window: &Window, cx: &mut Context<Self>) {
        (self.base, self.branches) = (None, Vec::new());
        let Some(project) = project else { return };
        self.ask_or(
            GitCall::Branches { project },
            window,
            cx,
            |this, reply, _, _| {
                if let Reply::Names { names } = reply {
                    this.branches = names;
                }
            },
            |this, _, _, cx| this.here.update(cx, |here, _| here.choice.worktree = false),
        );
    }

    fn typed(&mut self, event: FieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            FieldEvent::Changed => {
                self.check_recall(cx);
                self.look_up(window, cx);
            }
            FieldEvent::Submit if !self.offer.choices.is_empty() => self.accept(self.offer.at, window, cx),
            FieldEvent::Submit => self.submit(window, cx),
            FieldEvent::Move(down) if self.offer.choices.is_empty() => self.recall(down, cx),
            FieldEvent::Move(down) => {
                let count = self.offer.choices.len().max(1);
                self.offer.at = (self.offer.at + if down { 1 } else { count - 1 }) % count;
                cx.notify();
            }
            FieldEvent::Escape if !self.offer.choices.is_empty() => self.set_offer(Offered::default(), cx),
            FieldEvent::Escape if self.here.read(cx).heard.is_some() => self.tell_all(News::Forget, cx),
            FieldEvent::Escape => self.wish(Wish::Dismiss, cx),
            FieldEvent::Files => self.attach_clipboard(window, cx),
            FieldEvent::Focused => {}
        }
    }

    fn submit(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.here.read(cx).heard.is_some() {
            self.tell_all(News::Finish, cx);
        } else {
            self.send(false, window, cx);
        }
    }

    fn beginning(&self, project: String, text: String, files: Vec<String>, cx: &App) -> Option<StartThread> {
        let choice = self.here.read(cx).choice.clone();
        Some(StartThread {
            project,
            text,
            agent: choice.agent?,
            model: choice.model,
            effort: choice.effort,
            access: choice.access,
            worktree: choice.worktree,
            base: self.base.clone(),
            files,
            beside: None,
        })
    }

    fn send(&mut self, other: bool, window: &Window, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text().trim().to_owned();
        if text.is_empty() && self.attached.is_empty() || self.on_page(cx) || self.command(&text, cx) {
            return;
        }
        let now = self.steers(other);
        if self.attached.iter().any(|a| a.upload.is_none()) {
            self.notice("Wait until the attachments are ready", true, cx);
            return;
        }
        let files: Vec<String> = self.attached.iter().filter_map(|a| a.upload.clone()).collect();
        let (back, held) = (text.clone(), self.attached.clone());
        let restore = move |this: &mut Self, why: String, _: &mut Window, cx: &mut Context<Self>| {
            this.starting = false;
            this.notice(why, true, cx);
            if this.field.read(cx).text().is_empty() {
                this.field.update(cx, |c, cx| c.set(back, cx));
                this.attached = held;
            }
        };
        match self.here.read(cx).view.clone() {
            View::Thread(thread) => {
                self.tell_all(News::Sent, cx);
                self.ask_or(
                    ThreadCall::Send {
                        thread,
                        text,
                        files,
                        now,
                    },
                    window,
                    cx,
                    |_, _, _, _| (),
                    restore,
                );
            }
            View::Draft(project) => {
                let Some(start) = project.and_then(|p| self.beginning(p, text, files, cx)) else {
                    self.notice("Choose a project and an agent first", true, cx);
                    return;
                };
                if std::mem::replace(&mut self.starting, true) {
                    return;
                }
                let go = |this: &mut Self, reply, _: &mut Window, cx: &mut Context<Self>| {
                    this.starting = false;
                    if let Reply::Thread { thread } = reply {
                        this.show(View::Thread(thread.id), cx);
                    }
                };
                self.ask_or(ThreadCall::Start(start), window, cx, go, restore);
            }
            View::Page(_) => return,
        }
        self.attached.clear();
        self.field.update(cx, |c, cx| c.set("", cx));
    }

    fn stop(&self, window: &Window, cx: &Context<Self>) {
        if let Some(open) = self.here.read(cx).open.as_ref().filter(|o| o.thread.status.busy()) {
            let thread = open.thread.id.clone();
            self.tell(ThreadCall::Stop { thread }, window, cx);
        }
    }
}
