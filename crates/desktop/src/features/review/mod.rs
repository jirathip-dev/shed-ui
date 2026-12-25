mod bar;
mod rows;
mod view;

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Entity, ScrollStrategy, Subscription, UniformListScrollHandle, Window, actions};
use serde::{Deserialize, Serialize};
use shed_ui_core::call::{Commit, DiffScope};
use shed_ui_core::diff::{self, File};
use shed_ui_core::{GitCall, Reply};
use shed_ui_kit::{Icon, matches};

use crate::base::feature::{Feature, Key, Panel};
use crate::base::here::{Here, News, Wish};
use crate::base::noting::{Noted, Noting};
use crate::base::part::{Asks, Part, on, open};
use crate::base::seeking::{Seeking, Sought};
use rows::Spot;

const ID: &str = "diff";

actions!(review, [ToggleDiff, SeekBeside]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[
        Key::new::<ToggleDiff>("diff", "Changes", "cmd-d", 9)
            .item("View", 21, "Changes")
            .everywhere::<ToggleDiff>(),
        Key::new::<SeekBeside>("seek", "Find in the changes or the open file", "cmd-alt-f", 71).item(
            "View",
            12,
            "Find in Panel",
        ),
    ],
    panel: Some(Panel {
        id: ID,
        name: "Changes",
        tip: "Changes (⌘D)",
        icon: Icon::Diff,
        rank: 1,
        needs_thread: true,
        needs_git: true,
    }),
    ..Feature::new(open::<Review>)
};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Own {
    split: bool,
    shut: bool,
}

#[derive(Clone, PartialEq, Eq)]
enum Source {
    Scope(DiffScope),
    Turn(u64),
    Commit(Commit),
}

impl Default for Source {
    fn default() -> Self {
        Self::Scope(DiffScope::Working)
    }
}

/// The changes panel.
pub struct Review {
    here: Entity<Here>,
    own: Own,
    source: Source,
    raw: Option<Vec<File>>,
    files: Option<Rc<Vec<File>>>,
    turned: BTreeSet<String>,
    sought: BTreeSet<String>,
    commits: Vec<Commit>,
    picked: Option<(usize, usize, usize)>,
    note: Entity<Noting>,
    seeking: Option<(Entity<Seeking>, Subscription)>,
    scroll: UniformListScrollHandle,
    calm: bool,
    _held: Subscription,
}

impl Asks for Review {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Review {
    const PANEL: &'static str = ID;

    fn new(here: Entity<Here>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let own = here.read(cx).prefs.own("review");
        let note = cx.new(|cx| Noting::new(&here, window, cx));
        Self {
            here,
            own,
            source: Source::default(),
            raw: None,
            files: None,
            turned: BTreeSet::new(),
            sought: BTreeSet::new(),
            commits: Vec::new(),
            picked: None,
            _held: cx.subscribe(&note, |this, _, _: &Noted, cx| {
                this.picked = None;
                cx.notify();
            }),
            note,
            seeking: None,
            scroll: UniformListScrollHandle::new(),
            calm: false,
        }
    }

    fn panel(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.calm != self.here.read(cx).prefs.changes.calm {
            self.settle(cx);
        }
        self.pane(cx).into_any_element()
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Leaving => {
                self.look_at(Source::default(), cx);
                self.turned.clear();
                self.seeking = None;
            }
            News::Prefs => self.own = self.here.read(cx).prefs.own("review"),
            News::Shown(ID) | News::Stale(ID) => self.load(window, cx),
            News::Changes(item) => self.show_turn(*item, window, cx),
            News::Beside if self.here.read(cx).tab == Some(ID) => self.seek(window, cx),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, SeekBeside>(root, this, |this, _, cx| this.tell_all(News::Beside, cx));
        on::<_, ToggleDiff>(root, this, |this, _, cx| this.wish(Wish::Panel(ID), cx))
    }
}

impl Review {
    fn look_at(&mut self, source: Source, cx: &mut Context<Self>) {
        self.source = source;
        (self.raw, self.files) = (None, None);
        self.sought.clear();
        self.note.update(cx, Noting::drop);
        cx.notify();
    }

    fn load(&self, window: &Window, cx: &Context<Self>) {
        let Some(thread) = self.thread_id(cx) else {
            return;
        };
        let repo = self.here.read(cx).repo_id().unwrap_or_else(|| thread.clone());
        let (asked, source) = (repo.clone(), self.source.clone());
        let command = match &source {
            Source::Turn(item) => GitCall::TurnDiff { thread, item: *item },
            Source::Scope(scope) => GitCall::Diff {
                thread: repo,
                scope: *scope,
            },
            Source::Commit(commit) => GitCall::CommitDiff {
                thread: repo,
                commit: commit.id.clone(),
            },
        };
        self.ask(command, window, cx, move |this, reply, _, cx| {
            if let Reply::Text { text } = reply
                && this.here.read(cx).repo_id().is_none_or(|now| now == asked)
                && this.source == source
            {
                this.raw = Some(diff::parse(&text));
                this.settle(cx);
            }
        });
    }

    fn settle(&mut self, cx: &mut Context<Self>) {
        self.calm = self.here.read(cx).prefs.changes.calm;
        let raw = self.raw.clone();
        let next = raw.map(|f| Rc::new(if self.calm { diff::calm(f) } else { f }));
        if self.files != next {
            self.files = next;
            self.note.update(cx, Noting::drop);
            self.find_again(false, cx);
        }
    }

    fn show_turn(&mut self, item: u64, window: &Window, cx: &mut Context<Self>) {
        self.look_at(Source::Turn(item), cx);
        if self.here.read(cx).tab == Some(ID) {
            self.load(window, cx);
        } else {
            self.wish(Wish::Panel(ID), cx);
        }
    }

    fn seek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.seeking.is_none() {
            let seeking = cx.new(|cx| Seeking::new(window, cx));
            let held = cx.subscribe(&seeking, |this, _, event, cx| match event {
                Sought::Word => this.find_again(true, cx),
                Sought::Row => this.reveal(cx),
                Sought::Closed => {
                    this.sought.clear();
                    this.seeking = None;
                    cx.notify();
                }
            });
            self.seeking = Some((seeking, held));
        }
        if let Some((seeking, _)) = &self.seeking {
            seeking.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    fn find_again(&mut self, show: bool, cx: &mut Context<Self>) {
        let Some((seeking, _)) = self.seeking.as_ref() else {
            return;
        };
        let (seeking, word) = (seeking.clone(), seeking.read(cx).word(cx));
        let files = self.files.clone().unwrap_or_default();
        let count = |text: &str| matches(text, &word).len();
        let has = |f: &&File| f.lines.iter().any(|l| count(&l.text) > 0);
        self.sought = files.iter().filter(has).map(|f| f.path.clone()).collect();
        let times = |spot: &Spot| {
            let line = |file: usize, at: Option<usize>| {
                let line = at.and_then(|at| files.get(file)?.lines.get(at));
                line.map_or(0, |l| count(&l.text))
            };
            match *spot {
                Spot::File(_) => 0,
                Spot::Line(file, at) => line(file, Some(at)),
                Spot::Pair(file, old, new) if old == new => line(file, old),
                Spot::Pair(file, old, new) => line(file, old) + line(file, new),
            }
        };
        let rows = self.rows();
        let hits = rows.iter().enumerate();
        let hits = hits.flat_map(|(i, spot)| std::iter::repeat_n(i, times(spot))).collect();
        seeking.update(cx, |s, cx| s.found(hits, cx));
        if show {
            self.reveal(cx);
        }
        cx.notify();
    }

    fn reveal(&self, cx: &mut Context<Self>) {
        let row = self.seeking.as_ref().and_then(|(s, _)| s.read(cx).row());
        if let Some(row) = row {
            self.scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
        cx.notify();
    }
}
