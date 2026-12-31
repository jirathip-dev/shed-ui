mod ask;
mod bars;
mod patch;
mod view;

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::{AnyElement, Context, Div, Entity, ListAlignment, ListState, WeakEntity, Window, actions, px};
use shed_ui_core::markdown;
use shed_ui_core::page::{Arg, Outcome};
use shed_ui_core::{Action, Block, Page, PageCall, Reply};

use crate::base::feature::{Feature, Key};
use crate::base::here::{Here, News, View, Wish};
use crate::base::part::{Asks, Part, Slot, on, open};
use crate::base::text::safe;
use ask::Ask;
use patch::Patches;

actions!(pages, [OpenPulls, OpenUsage]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[
        Key::new::<OpenPulls>("pulls", "Pull requests", "cmd-shift-p", 15).item("View", 30, "Pull Requests"),
        Key::new::<OpenUsage>("usage", "Usage", "cmd-shift-u", 16).item("View", 31, "Usage"),
    ],
    ..Feature::new(open::<Pages>)
};

/// The page the service described last, cut into rows that scroll well.
pub struct Pages {
    here: Entity<Here>,
    place: String,
    page: Option<Rc<Page>>,
    trouble: Option<String>,
    spots: Rc<Vec<Spot>>,
    texts: BTreeMap<usize, Rc<Vec<markdown::Block>>>,
    patches: Patches,
    list: ListState,
    turn: u64,
    loading: bool,
    busy: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    Block(usize),
    File(usize, usize),
    Line(usize, usize, usize),
    Mark(usize, usize),
}

impl Asks for Pages {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Pages {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self {
            here,
            place: String::new(),
            page: None,
            trouble: None,
            spots: Rc::default(),
            texts: BTreeMap::new(),
            patches: Patches::default(),
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            turn: 0,
            loading: false,
            busy: false,
        }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Main)
    }

    fn slot(&mut self, _: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let place = self.here.read(cx).page_place()?;
        (!place.starts_with("app/")).then(|| self.view(cx))
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Entered => {
                let place = self.here.read(cx).page_place().map(str::to_owned);
                if let Some(place) = place {
                    self.enter(place, window, cx);
                }
            }
            News::Fill(form, note) => Ask::cover(&self.here, cx.entity(), form.clone(), note.clone(), window, cx),
            News::Active if self.on_page(cx) => self.load(window, cx),
            News::Synced(synced) if synced.before.is_some() => self.changed(window, cx),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, OpenPulls>(root, this, |this, _, cx| this.go("pulls", cx));
        on::<_, OpenUsage>(root, this, |this, _, cx| this.go("usage", cx))
    }
}

impl Pages {
    fn enter(&mut self, place: String, window: &Window, cx: &mut Context<Self>) {
        let same = self.place.split('/').take(3).eq(place.split('/').take(3));
        self.page = self.page.take().filter(|_| same);
        self.place = place;
        self.turn += 1;
        (self.trouble, self.loading) = (None, false);
        self.list = ListState::new(0, ListAlignment::Top, px(400.));
        self.patches.clear();
        self.respot();
        self.entitle(cx);
        self.load(window, cx);
    }

    fn entitle(&self, cx: &mut Context<Self>) {
        let head = self.page.as_ref().map(|p| (p.title.clone(), p.back.clone()));
        self.here.update(cx, |here, cx| {
            here.page = head;
            cx.notify();
        });
    }

    fn load(&mut self, window: &Window, cx: &mut Context<Self>) {
        let place = self.place.clone();
        if place.is_empty() || place.starts_with("app/") {
            return;
        }
        self.turn += 1;
        self.loading = true;
        let turn = self.turn;
        self.ask_or(
            PageCall::Show { place },
            window,
            cx,
            move |this, reply, window, cx| {
                if let Reply::Page { page } = reply
                    && this.turn == turn
                {
                    this.take(*page, window, cx);
                }
            },
            move |this, why, window, cx| {
                if this.turn == turn {
                    (this.trouble, this.loading) = (Some(why), false);
                    this.later(window, cx);
                }
            },
        );
    }

    fn take(&mut self, page: Page, window: &Window, cx: &mut Context<Self>) {
        (self.trouble, self.loading) = (None, false);
        self.patches.calm = self.here.read(cx).prefs.changes.calm;
        if self.page.as_deref() != Some(&page) {
            self.patches.turn(self.page.as_deref(), &page);
            self.page = Some(Rc::new(page));
            self.respot();
            self.entitle(cx);
        }
        self.later(window, cx);
    }

    fn later(&self, window: &Window, cx: &Context<Self>) {
        let (turn, refresh) = (self.turn, self.page.as_ref().map_or(0, |page| page.refresh));
        if refresh == 0 {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let pause = Duration::from_secs(refresh.into());
            let mut waits = true;
            while waits {
                cx.background_executor().timer(pause).await;
                let looked = this.update_in(cx, |this, window, cx| {
                    let here = this.turn == turn && this.on_page(cx);
                    let front = window.is_window_active();
                    if here && front {
                        this.load(window, cx);
                    }
                    here && !front
                });
                waits = looked.unwrap_or(false);
            }
        })
        .detach();
    }

    fn changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        let head = self.place.split('/').next().unwrap_or_default();
        let ours = matches!(head, "threads" | "projects" | "project" | "worktrees");
        if ours && !self.loading && self.on_page(cx) {
            self.load(window, cx);
        }
    }

    fn respot(&mut self) {
        let leaf = self;
        let mut spots = Vec::new();
        leaf.texts.clear();
        let blocks = leaf.page.as_ref().map_or(&[][..], |p| &p.blocks);
        for (i, block) in blocks.iter().enumerate() {
            match block {
                Block::Markdown { text } => {
                    leaf.texts.insert(i, Rc::new(markdown::parse(text)));
                }
                Block::Diff(patch) => {
                    spots.extend(leaf.patches.spots(i, patch));
                    continue;
                }
                _ => {}
            }
            spots.push(Spot::Block(i));
        }
        let top = leaf.list.logical_scroll_top();
        leaf.list.reset(spots.len());
        leaf.list.scroll_to(top);
        leaf.spots = Rc::new(spots);
    }

    fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if action.inputs.is_empty() && action.confirm.is_none() {
            self.send(action.act, action.args, None, window, cx);
        } else {
            Ask::cover(&self.here, cx.entity(), action, None, window, cx);
        }
    }

    fn send(
        &mut self,
        act: String,
        args: Vec<Arg>,
        from: Option<WeakEntity<Ask>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        let dialog = from.clone();
        self.ask_or(
            PageCall::Act { act, args },
            window,
            cx,
            move |this, reply, window, cx| {
                this.busy = false;
                if dialog.is_some_and(|d| d.upgrade().is_some()) {
                    this.wish(Wish::Dismiss, cx);
                }
                if let Reply::Outcome { outcome } = reply {
                    this.take_outcome(outcome, window, cx);
                }
            },
            move |this, why, _, cx| {
                this.busy = false;
                let ask = from.and_then(|d| d.upgrade());
                match ask {
                    Some(ask) => ask.update(cx, |ask, cx| ask.fail(why, cx)),
                    None => this.notice(why, true, cx),
                }
            },
        );
        cx.notify();
    }

    fn take_outcome(&mut self, outcome: Outcome, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(link) = outcome.link.filter(|l| safe(l)) {
            cx.open_url(&link);
        }
        if let Some(text) = outcome.copy {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        }
        if let Some(thread) = outcome.thread {
            self.show(View::Thread(thread), cx);
        } else if outcome.place.as_deref() == Some("new") {
            self.show(View::Draft(None), cx);
        } else if let Some(place) = outcome.place {
            self.go(place, cx);
        } else if self.on_page(cx) {
            self.load(window, cx);
        } else {
            self.wish(Wish::Git, cx);
        }
        if let Some(ask) = outcome.ask {
            Ask::cover(&self.here, cx.entity(), ask, outcome.text, window, cx);
        } else if let Some(text) = outcome.text {
            self.notice(text, false, cx);
        }
    }
}
