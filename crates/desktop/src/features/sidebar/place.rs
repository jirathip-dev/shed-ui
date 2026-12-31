use gpui::prelude::*;
use gpui::{Context, Entity, Focusable as _, KeyDownEvent, Stateful, Subscription, WeakEntity, Window, div, px};
use shed_ui_core::{Action, ListKind, Thread, ThreadCall};
use shed_ui_kit::{Field, FieldEvent, Icon, Theme, hand_on, icon, item, menu_label, rule};

use super::Sidebar;
use super::lines::{Spot, What, beside, leaving, next, placeable};
use crate::base::choosing::{Pressed, hits, pressed};
use crate::base::here::{Here, News, Wish};
use crate::base::keys::Dismiss;
use crate::base::part::{Asks, cover};

#[derive(Clone, PartialEq, Eq)]
enum Step {
    New,
    Named(String),
    Join(String),
    Leave,
    Beside(Spot),
    Pin(bool),
    Settle,
    Use,
    Act(Action),
}

/// Choosing where threads go, by typing or with the arrow keys.
pub struct Place {
    here: Entity<Here>,
    sidebar: WeakEntity<Sidebar>,
    threads: Vec<Thread>,
    steps: Vec<(Icon, String, Step)>,
    field: Entity<Field>,
    at: usize,
    _held: Subscription,
}

impl Asks for Place {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Sidebar {
    fn steps(&self, threads: &[Thread], cx: &gpui::App) -> Vec<(Icon, String, Step)> {
        let step = |icon, name: &str, step| (icon, name.to_owned(), step);
        let (free, mut out) = (!placeable(threads).is_empty(), Vec::new());
        if free {
            out.push(step(Icon::Plus, "New group", Step::New));
        }
        let own = |name: &String| threads.iter().all(|t| t.group.as_ref() == Some(name));
        let groups = self.groups(cx).into_iter().filter(|name| free && !own(name));
        out.extend(groups.map(|name| step(Icon::Folder, &format!("Put in {name}"), Step::Join(name.clone()))));
        if free && threads.iter().any(|t| t.group.is_some()) {
            out.push(step(Icon::Close, "Remove from group", Step::Leave));
        }
        if let [one] = threads {
            let part = self.parts.iter().find(|p| p.threads.iter().any(|t| t.id == one.id));
            let part = part.filter(|p| matches!(p.kind, ListKind::Pinned | ListKind::Group));
            let moves = |down| part.and_then(|part| beside(part, &one.id, down)).map(Step::Beside);
            out.extend(moves(false).map(|to| step(Icon::Up, "Move up", to)));
            out.extend(moves(true).map(|to| step(Icon::Down, "Move down", to)));
        }
        let pins = !threads.iter().all(|t| t.pinned);
        out.push(step(Icon::Pin, if pins { "Pin" } else { "Unpin" }, Step::Pin(pins)));
        if leaving(threads).iter().any(|t| !t.settled) {
            out.push(step(Icon::Check, "Settle", Step::Settle));
        }
        if let [one] = threads {
            let acts = self.control_acts(one, cx).into_iter();
            out.extend(acts.map(|act| (Icon::Binoculars, act.name.clone(), Step::Act(act))));
        }
        if self.writes(cx) {
            out.push(step(Icon::Chat, "Use in this message", Step::Use));
        }
        out
    }

    fn meant(&self, cx: &gpui::App) -> Vec<Thread> {
        let all = |ids: &dyn Fn(&Thread) -> bool| self.listed().filter(|t| ids(t)).cloned().collect();
        if !self.picked.is_empty() {
            return all(&|t| self.picked.contains(&t.id));
        }
        let cursor = self.cursor.as_deref().filter(|_| self.in_list);
        let cursor = cursor.and_then(|key| key.strip_prefix("thread/"));
        let here = self.here.read(cx).thread_id();
        let one = cursor.or(here);
        all(&|t| t.elsewhere.is_none() && one == Some(t.id.as_str()))
    }

    pub(super) fn choose_place(&self, window: &Window, cx: &mut Context<Self>) {
        let threads = self.meant(cx);
        if threads.is_empty() {
            self.notice("Choose a thread first", false, cx);
            return;
        }
        let steps = self.steps(&threads, cx);
        let field = cx.new(|cx| {
            let mut field = Field::new("Where it goes, or the name of a new group", cx);
            field.choosing = true;
            field
        });
        let focus = field.focus_handle(cx);
        let (here, sidebar) = (self.here.clone(), cx.weak_entity());
        let view = cx.new(|cx| Place {
            here,
            sidebar,
            threads,
            steps,
            _held: cx.subscribe_in(&field, window, |this: &mut Place, _, event, window, cx| {
                this.typed(*event, window, cx);
            }),
            field,
            at: 0,
        });
        cover(&self.here, 420., &view, Some(focus), cx);
    }

    fn go_step(&mut self, step: Step, threads: &[Thread], window: &mut Window, cx: &mut Context<Self>) {
        self.picked.clear();
        match step {
            Step::New => self.new_group(threads, window, cx),
            Step::Named(name) | Step::Join(name) => self.join(threads, Some(name), window, cx),
            Step::Leave => self.join(threads, None, window, cx),
            Step::Beside(spot) => {
                let above = match spot {
                    Spot::Above(id) => Some(id),
                    Spot::Last => None,
                };
                let first = threads.first();
                let (pinned, group) = first.map_or((false, None), |t| (t.pinned, t.group.clone()));
                self.put(threads, (pinned, group, above), window, cx);
            }
            Step::Pin(pinned) => {
                let calls = threads.iter().map(|t| t.id.clone());
                let calls = calls.map(|thread| ThreadCall::Pin { thread, pinned }.into()).collect();
                self.shelve(threads, "", calls, window, cx);
            }
            Step::Settle => self.settle(threads, window, cx),
            Step::Act(action) => self.act(&action, window, cx),
            Step::Use => self.tell_all(News::Use(threads.to_vec()), cx),
        }
    }

    pub(super) fn show_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_prefs(|p| p.sidebar_open = true, cx);
        let here = self.here.read(cx).thread_id().map(|id| format!("thread/{id}"));
        let known = |key: &String| self.lines.iter().any(|line| line.key == *key);
        let kept = self.cursor.take().filter(known);
        self.cursor = kept
            .or_else(|| here.filter(known))
            .or_else(|| next(&self.parts, &self.lines, None, true));
        if let Some(key) = &self.cursor {
            self.reel.reveal(key);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn keys(list: Stateful<gpui::Div>, cx: &Context<Self>) -> Stateful<gpui::Div> {
        list.on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| {
                if this.in_list {
                    window.blur(cx);
                } else {
                    cx.propagate();
                }
            }))
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        if !self.focus.is_focused(window) || held.platform || held.control || held.alt {
            return;
        }
        if self.renaming.is_some() {
            cx.stop_propagation();
            return;
        }
        let at = self.cursor.clone();
        let line = self.lines.iter().find(|line| Some(&line.key) == at.as_ref());
        let what = line.map(|line| (line.key.clone(), line.what));
        match (event.keystroke.key.as_str(), what) {
            ("down" | "up", _) => {
                let down = event.keystroke.key == "down";
                self.cursor = next(&self.parts, &self.lines, at.as_deref(), down);
                if let Some(key) = &self.cursor {
                    self.reel.reveal(key);
                }
            }
            ("enter", Some((key, What::Row(..)))) => {
                let view = self.view_for(key.strip_prefix("thread/").unwrap_or_default());
                self.show(view, cx);
            }
            ("space", Some((key, What::Row(..)))) => {
                let id = key.strip_prefix("thread/").unwrap_or_default().to_owned();
                if !self.far(&id) && !self.picked.remove(&id) {
                    self.picked.insert(id);
                }
            }
            ("enter" | "space", Some((key, What::Head(_)))) => self.turn(&key, cx),
            ("right", Some((key, What::Head(at)))) => self.open_part(at, &key, true, cx),
            ("left", Some((key, What::Head(at)))) => self.open_part(at, &key, false, cx),
            ("left", Some((_, What::Row(at, _)))) => {
                self.cursor = self.parts.get(at).map(super::lines::key);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn open_part(&mut self, at: usize, key: &str, open: bool, cx: &mut Context<Self>) {
        let part = self.parts.get(at);
        if part.is_some_and(|part| super::lines::is_open(part, &self.own.folds) != open) {
            self.turn(key, cx);
        }
    }
}

impl Place {
    fn shown(&self, cx: &gpui::App) -> Vec<(Icon, String, Step)> {
        let query = self.field.read(cx).text().trim().to_owned();
        let mut out: Vec<_> = self
            .steps
            .iter()
            .filter(|(_, name, _)| hits(&query, name))
            .cloned()
            .collect();
        let known = |(_, _, step): &(Icon, String, Step)| *step == Step::Join(query.clone());
        let free = self.steps.iter().any(|(_, _, step)| *step == Step::New);
        if free && !query.is_empty() && !self.steps.iter().any(known) {
            out.push((Icon::Plus, format!("New group “{query}”"), Step::Named(query)));
        }
        out
    }

    fn typed(&mut self, event: FieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        let all = self.shown(cx);
        match pressed(event, &mut self.at, all.len()) {
            Pressed::Take => {
                if let Some((_, _, step)) = all.into_iter().nth(self.at) {
                    self.take(step, window, cx);
                }
            }
            Pressed::Leave => self.wish(Wish::Dismiss, cx),
            Pressed::Stay => {}
        }
        cx.notify();
    }

    fn take(&self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.wish(Wish::Dismiss, cx);
        let threads = self.threads.clone();
        hand_on(self.sidebar.clone(), window, cx, move |this, window, cx| {
            this.go_step(step, &threads, window, cx);
        });
    }
}

impl Render for Place {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let title = match self.threads.as_slice() {
            [one] => one.title.clone(),
            all => format!("{} threads", all.len()),
        };
        let rows = self.shown(cx).into_iter().enumerate().map(|(i, (glyph, name, step))| {
            item(("step", i), Some(glyph), name, i == self.at, cx)
                .on_click(cx.listener(move |this, _, window, cx| this.take(step.clone(), window, cx)))
        });
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(46.))
            .px(px(16.))
            .child(icon(Icon::Search, 15., t.faint))
            .child(div().flex_1().min_w_0().child(self.field.clone()));
        let list = div()
            .id("steps")
            .flex()
            .flex_col()
            .max_h(px(380.))
            .overflow_y_scroll()
            .p(px(6.))
            .child(menu_label(title, cx))
            .children(rows);
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .child(head)
            .child(rule(cx))
            .child(list)
    }
}
