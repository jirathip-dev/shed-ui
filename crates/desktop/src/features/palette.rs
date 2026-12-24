use gpui::prelude::*;
use gpui::{Action, App, Context, Div, Entity, Focusable as _, Subscription, Window, actions, div, px};
use shed_ui_core::page::{MAIN, SETTINGS};
use shed_ui_kit::{Field, FieldEvent, Icon, Theme, icon, item, menu_label, rule};

use crate::base::feature::{Feature, Key, offers, pages, panels};
use crate::base::here::{Here, View, Wish};
use crate::base::part::{Asks, Part, cover, on, open};
use crate::base::stops::glyph_icon;

actions!(palette, [OpenPalette]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[Key::new::<OpenPalette>("palette", "Command palette", "cmd-k", 2)
        .item("View", 10, "Command Palette")
        .everywhere::<OpenPalette>()],
    ..Feature::new(open::<Palette>)
};

/// Opens the command palette.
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

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        on::<_, OpenPalette>(root, this, |this, window, cx| Finder::cover(&this.here, window, cx))
    }
}

struct Finder {
    here: Entity<Here>,
    field: Entity<Field>,
    at: usize,
    _held: Subscription,
}

#[derive(Clone)]
enum Pick {
    Do(fn() -> Box<dyn Action>),
    Panel(&'static str),
    Show(View),
}

fn hit(query: &str, text: &str) -> bool {
    let text = text.to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| text.contains(w))
}

impl Asks for Finder {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Finder {
    fn cover(here: &Entity<Here>, window: &Window, cx: &mut App) {
        let field = cx.new(|cx| {
            let mut field = Field::new("Search threads, projects and actions", cx);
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
            at: 0,
        });
        cover(here, 560., &view, Some(focus), cx);
    }

    fn actions(here: &Here) -> Vec<(String, Icon, Pick)> {
        let thread = here.thread_id().is_some();
        let own = offers(here.features).into_iter().filter(|o| thread || !o.needs_thread);
        let mut all: Vec<_> = own
            .map(|o| (o.rank, (o.name.to_owned(), o.icon, Pick::Do(o.action))))
            .collect();
        for panel in panels(here.features).into_iter().filter(|_| thread) {
            let name = format!("Show {}", panel.name.to_lowercase());
            all.push((2, (name, panel.icon, Pick::Panel(panel.id))));
        }
        all.sort_by_key(|(rank, _)| *rank);
        all.into_iter().map(|(_, pick)| pick).collect()
    }

    fn picks(&self, query: &str, cx: &App) -> Vec<(String, Icon, Pick)> {
        let here = self.here.read(cx);
        let actions = Self::actions(here).into_iter().filter(|(name, _, _)| hit(query, name));
        let s = &here.sections;
        let all = s.open.iter().chain(&s.working).chain(&s.settled);
        let limit = if query.is_empty() { 6 } else { 20 };
        let threads = all
            .filter(|x| hit(query, &x.title))
            .take(limit)
            .map(|x| (x.title.clone(), Icon::Chat, Pick::Show(View::Thread(x.id.clone()))));
        let projects = here.snap.projects.iter().filter(|p| hit(query, &p.name)).take(limit);
        let projects = projects.map(|p| {
            (
                format!("New thread in {}", p.name),
                Icon::Folder,
                Pick::Show(View::Draft(Some(p.id.clone()))),
            )
        });
        let more = SETTINGS
            .iter()
            .chain(pages(here.features))
            .filter(|_| !query.is_empty());
        let pages = MAIN
            .iter()
            .chain(more)
            .filter(|s| hit(query, s.name) || hit(query, &format!("{} {}", s.group, s.name)));
        let pages = pages.map(|s| {
            let name = if s.group.is_empty() {
                s.name.to_owned()
            } else {
                format!("Settings: {}", s.name)
            };
            (
                name,
                glyph_icon(s.glyph).unwrap_or(Icon::File),
                Pick::Show(View::Page(s.place.into())),
            )
        });
        if query.is_empty() {
            actions.chain(pages).chain(threads).chain(projects).collect()
        } else {
            threads.chain(actions).chain(pages).chain(projects).collect()
        }
    }

    fn typed(&mut self, event: FieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.field.read(cx).text().to_owned();
        let picks = self.picks(&query, cx);
        match event {
            FieldEvent::Changed => self.at = 0,
            FieldEvent::Move(down) => {
                let count = picks.len().max(1);
                self.at = (self.at + if down { 1 } else { count - 1 }) % count;
            }
            FieldEvent::Submit => {
                if let Some((_, _, pick)) = picks.into_iter().nth(self.at) {
                    self.pick(pick, window, cx);
                }
            }
            FieldEvent::Escape => self.wish(Wish::Dismiss, cx),
            FieldEvent::Focused | FieldEvent::Files => {}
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
        }
    }
}

impl Render for Finder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let query = self.field.read(cx).text().to_owned();
        let picks = self.picks(&query, cx);
        let none = picks.is_empty();
        let rows = picks.into_iter().enumerate().map(|(i, (name, glyph, pick))| {
            item(("pick", i), Some(glyph), name, i == self.at, cx)
                .on_click(cx.listener(move |this, _, window, cx| this.pick(pick.clone(), window, cx)))
        });
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.))
                    .h(px(48.))
                    .px(px(16.))
                    .text_size(px(15.))
                    .line_height(px(24.))
                    .child(icon(Icon::Search, 16., t.faint))
                    .child(div().flex_1().min_w_0().child(self.field.clone())),
            )
            .child(rule(cx))
            .child(
                div()
                    .id("picks")
                    .flex()
                    .flex_col()
                    .max_h(px(420.))
                    .overflow_y_scroll()
                    .p(px(6.))
                    .children(rows)
                    .when(none, |s| s.child(menu_label("Nothing matches", cx))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::hit;

    #[test]
    fn words_match_in_any_order() {
        assert!(hit("page fix", "Fix the login page"));
        assert!(hit("", "anything"));
        assert!(!hit("fix logout", "Fix the login page"));
    }
}
