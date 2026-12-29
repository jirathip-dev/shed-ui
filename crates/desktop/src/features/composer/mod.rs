mod agent;
mod attach;
mod chooser;
mod desk;
mod drafts;
mod fleet;
mod follow;
mod menus;
mod offers;
mod pickers;
mod recall;
mod repos;
mod secret;
mod start;
mod typing;
mod view;
mod written;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyWindowHandle, Context, Div, Entity, Focusable as _, Global, Subscription, Window, actions, px,
};
use serde::{Deserialize, Serialize};
use shed_ui_client::Link;
use shed_ui_core::call::Picked;
use shed_ui_core::fmt::quoted;
use shed_ui_core::mention::{LONG_PASTE, links_to};
use shed_ui_core::{Defaults, GitCall, Glyph, Reply, Snapshot, Thread, ThreadCall};
use shed_ui_kit::{Field, FieldEvent};

use crate::base::feature::{Feature, Key, Page};
use crate::base::here::{Here, News, View, Wish};
use crate::base::paper::Paper;
use crate::base::part::{Asks, Part, Slot, on, open};
use crate::base::posts::Posts;
use crate::base::returned::Returned;
use crate::base::stash::Stashed;
use attach::Attached;
use chooser::Which;
use desk::{file_drafts, open_desk};
use drafts::{Desk, Draft, new_in};
use follow::Follow;
use offers::Offered;
use secret::Secret;
use typing::{Sends, chips};

const ID: &str = "composer";
const PLACE: &str = "app/chat";
const HINT: &str = "Say what you want";

actions!(
    composer,
    [
        Attach, StopTurn, SendOther, SendQueued, EditQueued, PickModel, PickEffort, PickAccess, PickBranch
    ]
);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[
        Key::new::<Attach>("attach", "Attach files", "cmd-shift-a", 13),
        Key::new::<StopTurn>("stop", "Stop the agent", "cmd-.", 20),
        Key::new::<SendOther>(
            "send-other",
            "Send and go on, or the other of steer and queue",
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
        Key::new::<PickModel>("pick-model", "Choose the model", "cmd-shift-m", 66),
        Key::new::<PickEffort>("pick-effort", "Choose the effort", "cmd-alt-e", 67),
        Key::new::<PickAccess>("pick-access", "Choose what the agent may do", "cmd-alt-a", 68),
        Key::new::<PickBranch>("pick-branch", "Choose the branch of a new thread", "cmd-shift-g", 72),
    ],
    pages: &[Page::new("Chat", Glyph::Chat, PLACE, 2)
        .about("How you write and send, and what a chat shows")
        .words("messages steer queue return send tool calls zen markdown file links")],
    ..Feature::new(open::<Composer>)
};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Own {
    follow: Follow,
    sends: Sends,
    plain: bool,
    #[serde(rename = "stash", skip_serializing_if = "Vec::is_empty")]
    unmoved: Vec<Stashed>,
}

type Begun = Desk<Attached>;

impl Global for Begun {}

/// The prompt, everything around it, and the screen of a new thread.
pub struct Composer {
    here: Entity<Here>,
    own: Own,
    field: Entity<Field>,
    attached: Vec<Attached>,
    offer: Offered,
    recalled: Option<usize>,
    base: Option<String>,
    branches: Vec<String>,
    more: Vec<String>,
    repos: Option<Vec<String>>,
    starting: bool,
    held: Option<String>,
    window: AnyWindowHandle,
    joining: Option<String>,
    home: Option<View>,
    also: Vec<Picked>,
    on: Option<String>,
    moded: Option<(String, String)>,
    secret: Secret,
    checked: (String, bool),
    _held: [Subscription; 5],
}

impl Asks for Composer {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Composer {
    fn new(here: Entity<Here>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| {
            let mut field = Field::new(HINT, cx).many(px(220.));
            field.recalling = true;
            field.long = LONG_PASTE;
            field.finds = Some(chips);
            field
        });
        let prompt = Some(field.entity_id());
        here.update(cx, |here, _| here.prompt = prompt);
        open_desk(cx);
        let own = here.read(cx).prefs.own(ID);
        let this = Self {
            here,
            own,
            _held: [
                cx.subscribe_in(&field, window, |this, _, event, window, cx| {
                    this.typed(*event, window, cx);
                }),
                cx.observe_global::<Begun>(Self::hear_desk),
                cx.observe_global::<Returned>(Self::hear_returned),
                cx.observe_global::<Paper>(Self::hear_paper),
                cx.observe_global::<Posts>(|_, cx| cx.notify()),
            ],
            field,
            attached: Vec::new(),
            offer: Offered::default(),
            recalled: None,
            base: None,
            branches: Vec::new(),
            more: Vec::new(),
            repos: None,
            starting: false,
            held: None,
            window: window.window_handle(),
            joining: None,
            home: None,
            also: Vec::new(),
            on: None,
            moded: None,
            secret: Secret::default(),
            checked: (String::new(), false),
        };
        this.wear(cx);
        cx.defer_in(window, |this, _, cx| this.collect(cx));
        this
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
        let draft = matches!(self.here.read(cx).view(), View::Draft(_));
        draft.then(|| self.draft(window, cx).into_any_element())
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Leaving => self.leave(cx),
            News::Prefs => {
                self.own_now(cx);
                self.wear(cx);
            }
            News::Entered => self.arrive(window, cx),
            News::Synced(synced) => {
                if let Some(before) = &synced.before {
                    self.follow_defaults(before, cx);
                    self.settle_project(window, cx);
                }
                self.pick_agent(cx);
                self.show_next(cx);
                self.put_moved(cx);
                self.sweep(cx);
                self.clear_doubts(cx);
            }
            News::Prompt if self.writes(cx) => self.focus(window, cx),
            News::Words(text) => self.add_words(text, window, cx),
            News::Begin(words) => self.begin(words, window, cx),
            News::Use(threads) => self.use_threads(threads, window, cx),
            News::Join(group) => self.joining = Some(group.clone()),
            News::Quote(text) => self.add_quote(text, window, cx),
            News::Heard => {
                if let Some((before, heard)) = self.keep_heard(cx) {
                    self.tidy(before, heard, window, cx);
                }
            }
            News::Send => self.send(false, window, cx),
            News::Attach(paths) => self.attach_paths(paths, window, cx),
            News::Kept(name, upload) => self.attach_kept(name, upload, cx),
            News::Picture(name, png) => self.attach_png(name, png.clone(), window, cx),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, Attach>(root, this, |this, window, cx| this.pick_files(window, cx));
        let root = on::<_, StopTurn>(root, this, |this, window, cx| this.stop(window, cx));
        let root = on::<_, SendOther>(root, this, |this, window, cx| this.command_enter(window, cx));
        let root = on::<_, SendQueued>(root, this, |this, window, cx| this.hurry_first(window, cx));
        let root = on::<_, PickModel>(root, this, |this, window, cx| {
            this.open_chooser(Which::Model, window, cx);
        });
        let root = on::<_, PickEffort>(root, this, |this, window, cx| {
            this.open_chooser(Which::Effort, window, cx);
        });
        let root = on::<_, PickAccess>(root, this, |this, window, cx| {
            this.open_chooser(Which::Access, window, cx);
        });
        let root = on::<_, PickBranch>(root, this, |this, window, cx| {
            if this.branches.is_empty() || this.here.read(cx).open.is_some() {
                this.notice(
                    "Only a new thread in a project with git has a branch to choose",
                    false,
                    cx,
                );
            } else {
                this.open_chooser(Which::Branch, window, cx);
            }
        });
        on::<_, EditQueued>(root, this, |this, window, cx| this.edit_last(window, cx))
    }
}

impl Composer {
    fn draft_key(&self, cx: &gpui::App) -> Option<String> {
        match self.here.read(cx).view() {
            View::Thread(id) => Some(id.clone()),
            View::Draft(project) => Some(new_in(project.as_deref())),
            View::Home | View::Page(_) => None,
        }
    }

    fn lay_down(&mut self, cx: &mut Context<Self>) -> Draft<Attached> {
        let text = self.field.read(cx).text().to_owned();
        self.field.update(cx, |c, cx| c.set("", cx));
        (text, std::mem::take(&mut self.attached))
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        drop(self.keep_heard(cx));
        (self.recalled, self.joining) = (None, None);
        if let Some(key) = self.held.take() {
            let now = self.lay_down(cx);
            cx.default_global::<Begun>().hide(&key, now);
            self.sweep(cx);
            file_drafts(cx);
        }
    }

    fn arrive(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.leave(cx);
        self.set_offer(Offered::default(), cx);
        self.held = self.draft_key(cx);
        let held = self.held.clone();
        let (text, attached) = held.map_or_default(|key| cx.default_global::<Begun>().show(&key));
        self.attached = attached;
        self.field.update(cx, |c, cx| c.set(text, cx));
        self.secret = Secret::default();
        self.check_secret(cx);
        self.show_next(cx);
        if let View::Draft(project) = self.here.read(cx).view().clone() {
            self.enter_project(project, window, cx);
        }
    }

    fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.field.focus_handle(cx);
        window.focus(&handle, cx);
    }

    fn add_words(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.put_words(text, cx);
        self.focus(window, cx);
    }

    fn put_words(&self, text: &str, cx: &mut Context<Self>) {
        self.field.update(cx, |c, cx| {
            let end = c.text().len();
            let gap = if c.text().is_empty() || c.text().ends_with(char::is_whitespace) {
                ""
            } else {
                " "
            };
            c.replace(end..end, &format!("{gap}{text}"), cx);
        });
    }

    fn use_threads(&self, threads: &[Thread], window: &mut Window, cx: &mut Context<Self>) {
        let here = self.here.read(cx);
        let moved = here.open.as_ref().is_some_and(|o| o.thread.moved.is_some());
        if moved || !here.writes() {
            self.notice("Nothing can be written here", false, cx);
            return;
        }
        let words = links_to(threads, here.thread_id());
        if words.is_empty() {
            self.notice("That is this thread itself", false, cx);
            return;
        }
        self.field.update(cx, |field, cx| {
            let last = field.cursor() == field.text().len();
            field.put(&if last { words + " " } else { words }, cx);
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

    fn settle_project(&mut self, window: &Window, cx: &mut Context<Self>) {
        let here = self.here.read(cx);
        let View::Draft(project) = here.view().clone() else {
            return;
        };
        let last = here.snap.newest().map(|p| p.id.clone());
        let known = here.link == Link::Online && !here.snap.host.is_empty();
        let gone = project.as_deref().is_some_and(|id| here.project(id).is_none());
        if gone {
            if known {
                self.show(View::Draft(last), cx);
            }
        } else if project.is_some() && self.home.as_ref() != Some(here.view()) {
            self.enter_project(project, window, cx);
        }
    }

    fn enter(&mut self, project: Option<String>, cx: &mut Context<Self>) {
        let to = new_in(project.as_deref());
        if let Some(from) = self.held.take() {
            let now = self.lay_down(cx);
            let desk = cx.default_global::<Begun>();
            desk.hide(&from, <Draft<Attached>>::default());
            desk.turn(&from, &to, now);
        }
        let view = View::Draft(project);
        match self.joining.clone() {
            Some(group) => self.wish(Wish::Into(view, News::Join(group)), cx),
            None => self.show(view, cx),
        }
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
        self.home = Some(View::Draft(project.clone()));
        self.also.clear();
        (self.moded, self.on) = (None, None);
        self.here.update(cx, |here, _| {
            let known = project.as_deref().and_then(|id| here.project(id));
            let usual = &here.snap.defaults;
            here.choice = known.map_or_else(|| usual.clone(), |p| p.starts(usual));
        });
        self.pick_agent(cx);
        self.load_branches(project, window, cx);
    }

    fn load_branches(&mut self, project: Option<String>, window: &Window, cx: &mut Context<Self>) {
        (self.base, self.branches) = (None, Vec::new());
        (self.more, self.repos) = (Vec::new(), None);
        let Some(project) = project else { return };
        let of = project.clone();
        let keep = |this: &mut Self, reply, _: &mut Window, _: &mut Context<Self>| {
            if let Reply::Names { names } = reply {
                this.more = names;
            }
        };
        self.ask_or(GitCall::Repos { project: of }, window, cx, keep, |_, _, _, _| ());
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
                self.write_down(cx);
                self.tell_writing(cx);
                self.check_recall(cx);
                self.check_secret(cx);
                self.look_up(window, cx);
            }
            FieldEvent::Submit if !self.offer.choices.is_empty() => self.accept(self.offer.at, window, cx),
            FieldEvent::Submit if self.breaks(cx) => {}
            FieldEvent::Submit => self.submit(window, cx),
            FieldEvent::Move(down) if self.offer.choices.is_empty() => self.recall(down, cx),
            FieldEvent::Move(down) => {
                let count = self.offer.choices.len().max(1);
                self.offer.at = (self.offer.at + if down { 1 } else { count - 1 }) % count;
                cx.notify();
            }
            FieldEvent::Escape if !self.offer.choices.is_empty() => self.set_offer(Offered::default(), cx),
            FieldEvent::Escape if self.here.read(cx).heard.is_some() => self.tell_all(News::Forget, cx),
            FieldEvent::Escape if self.next(cx).is_some() => self.drop_next(window, cx),
            FieldEvent::Escape => self.wish(Wish::Dismiss, cx),
            FieldEvent::Files => self.attach_clipboard(window, cx),
            FieldEvent::Take => self.take_next(cx),
            FieldEvent::Focused => {}
        }
    }

    fn tell_writing(&self, cx: &gpui::App) {
        let here = self.here.read(cx);
        if let (Some(thread), Some(session)) = (here.thread_id(), &here.session) {
            session.writes(thread, self.field.read(cx).text());
        }
    }

    fn submit(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.here.read(cx).heard.is_some() {
            self.tell_all(News::Finish, cx);
        } else {
            self.send(false, window, cx);
        }
    }

    fn stop(&self, window: &Window, cx: &Context<Self>) {
        if let Some(open) = self.here.read(cx).open.as_ref().filter(|o| o.thread.status.busy()) {
            let thread = open.thread.id.clone();
            self.tell(ThreadCall::Stop { thread }, window, cx);
        }
    }
}
