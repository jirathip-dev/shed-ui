mod choice;
mod picks;
mod view;

use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, Context, Div, Entity, Focusable as _, ScrollHandle, Subscription, Task, Window, actions};
use shed_ui_core::{Hit, Reply, ShelfCall};
use shed_ui_kit::{Field, FieldEvent};

use crate::base::feature::{Feature, Key};
use crate::base::here::{Here, News, View, Wish};
use crate::base::part::{Asks, Part, cover, on, open};
use choice::{Choice, Named};
use picks::{Pick, Row};

const PAUSE: Duration = Duration::from_millis(180);
const FEWEST: usize = 3;

actions!(palette, [OpenPalette]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[Key::new::<OpenPalette>("palette", "Search", "cmd-k", 2)
        .item("View", 10, "Search")
        .everywhere::<OpenPalette>()],
    ..Feature::new(open::<Palette>)
};

/// Opens the search for threads, messages, pages and commands.
pub struct Palette {
    here: Entity<Here>,
}

impl Asks for Palette {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Palette {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { here }
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(news, News::Palette) {
            Finder::cover(&self.here, window, cx);
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        on::<_, OpenPalette>(root, this, |this, window, cx| Finder::cover(&this.here, window, cx))
    }
}

fn named<T>(rows: &[Row], then: impl FnOnce(&[Named<'_>]) -> T) -> T {
    let keys: Vec<String> = rows.iter().map(Row::key).collect();
    let named = rows.iter().zip(&keys).map(|(row, key)| Named {
        key,
        open: row.open(),
        last: row.starts(),
    });
    then(&named.collect::<Vec<_>>())
}

struct Finder {
    here: Entity<Here>,
    field: Entity<Field>,
    choice: Choice,
    said: Vec<Hit>,
    look: Option<Task<()>>,
    scroll: ScrollHandle,
    _held: Subscription,
}

impl Asks for Finder {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Finder {
    fn cover(here: &Entity<Here>, window: &Window, cx: &mut App) {
        let field = cx.new(|cx| {
            let mut field = Field::new("Search threads, messages, pages and commands", cx);
            field.choosing = true;
            field
        });
        let focus = field.focus_handle(cx);
        let view = cx.new(|cx| Self {
            here: here.clone(),
            _held: cx.subscribe_in(&field, window, |this: &mut Self, _, event, window, cx| {
                this.typed(*event, window, cx);
            }),
            field,
            choice: Choice::default(),
            said: Vec::new(),
            look: None,
            scroll: ScrollHandle::new(),
        });
        cover(here, 600., &view, Some(focus), cx);
    }

    fn chosen(&self, rows: &[Row]) -> Option<usize> {
        named(rows, |rows| self.choice.at(rows))
    }

    fn reveal_choice(&self, rows: &[Row]) {
        if let Some(at) = self.chosen(rows) {
            self.reveal(rows, at);
        }
    }

    fn look(&mut self, query: String, window: &Window, cx: &Context<Self>) {
        self.look = None;
        if query.trim().chars().count() < FEWEST {
            return;
        }
        self.look = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            this.update_in(cx, |this, window, cx| {
                let asked = query.clone();
                this.ask(ShelfCall::Seek { query }, window, cx, move |this, reply, _, cx| {
                    if let Reply::Hits { hits } = reply
                        && this.field.read(cx).text() == asked
                    {
                        this.said = hits;
                        let rows = this.rows(&asked, cx);
                        this.reveal_choice(&rows);
                    }
                });
            })
            .ok();
        }));
    }

    fn typed(&mut self, event: FieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.field.read(cx).text().to_owned();
        if event == FieldEvent::Changed {
            self.said.clear();
        }
        let rows = self.rows(&query, cx);
        match event {
            FieldEvent::Changed => {
                named(&rows, |rows| self.choice.anew(rows));
                self.reveal_choice(&rows);
                self.look(query, window, cx);
            }
            FieldEvent::Move(down) => {
                named(&rows, |rows| self.choice.step(rows, down));
                self.reveal_choice(&rows);
            }
            FieldEvent::Submit => {
                let at = self.chosen(&rows);
                if let Some(row) = at.and_then(|at| rows.into_iter().nth(at)) {
                    self.pick(row.pick, window, cx);
                }
            }
            FieldEvent::Escape => self.wish(Wish::Dismiss, cx),
            FieldEvent::Focused | FieldEvent::Files | FieldEvent::Take => {}
        }
        cx.notify();
    }

    fn pick(&self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        self.wish(Wish::Dismiss, cx);
        match pick {
            Pick::Do(action) => window.dispatch_action(action(), cx),
            Pick::Panel(id) if self.here.read(cx).tab == Some(id) => {}
            Pick::Panel(id) => self.wish(Wish::Panel(id), cx),
            Pick::Show(view) => self.show(view, cx),
            Pick::Run(name) => self.tell_all(News::Run(name), cx),
            Pick::Said(thread, item) => {
                let news = News::Reach(thread.clone(), item);
                self.wish(Wish::Into(View::Thread(thread), news), cx);
            }
            Pick::Start(words) => {
                let project = self.here.read(cx).next_project();
                self.wish(Wish::Into(View::Draft(project), News::Begin(words)), cx);
            }
        }
    }
}
