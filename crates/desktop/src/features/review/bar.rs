use gpui::prelude::*;
use gpui::{Context, Div, ScrollStrategy, Stateful, div, px};
use shed_ui_core::call::{Commit, DiffScope};
use shed_ui_core::{GitCall, Reply, Repo, diff, fmt};
use shed_ui_kit::{Icon, Side, Theme, icon, icon_button, item, menu, menu_label, popover, segment};

use super::rows::Spot;
use super::{Review, Source};
use crate::base::here::Wish;
use crate::base::part::Asks;
use crate::base::text::{now, repo_name};

impl Review {
    fn repo_picker(&self, cx: &Context<Self>) -> Option<Div> {
        let git = self.here.read(cx).git.as_ref().filter(|g| !g.repos.is_empty())?;
        let row = |r: &Repo| {
            let name = r.name.clone();
            let label = repo_name(name.as_deref());
            let label = match r.changed {
                0 => label,
                n => format!("{label} · {n}"),
            };
            item(format!("repo-{label}"), Some(Icon::Folder), label, r.name == git.at, cx).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.look_at(Source::default(), cx);
                    this.wish(Wish::Repo(name.clone()), cx);
                },
            ))
        };
        let there = git.repos.iter().filter(|r| !r.missing);
        let body = menu(240., cx)
            .child(menu_label("Repository", cx))
            .children(there.map(row));
        let open = self.menu("repo", cx);
        let label = if matches!(self.source, Source::Turn(_)) {
            "All".to_owned()
        } else {
            repo_name(git.at.as_deref())
        };
        let trigger = segment("pick-repo", format!("{label} ▾"), open, cx)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu("repo", cx)));
        Some(div().relative().flex_none().child(trigger).when(open, |s| {
            s.child(popover("repo-menu", Side::BelowLeft, body, self.closer("repo"), cx))
        }))
    }

    fn commit_picker(&self, cx: &Context<Self>) -> Div {
        let open = self.menu("commits", cx);
        let (label, on) = match &self.source {
            Source::Commit(c) => (c.id.get(..7).unwrap_or(&c.id).to_owned(), true),
            _ => ("Commits".to_owned(), false),
        };
        let trigger = segment("pick-commit", format!("{label} ▾"), open || on, cx).on_click(cx.listener(
            |this, _, window, cx| {
                this.toggle_menu("commits", cx);
                let Some(thread) = this.here.read(cx).repo_id() else {
                    return;
                };
                this.ask(GitCall::Commits { thread }, window, cx, |this, reply, _, _| {
                    if let Reply::Commits { commits } = reply {
                        this.commits = commits;
                    }
                });
            },
        ));
        let now = now();
        let row = |(i, c): (usize, &Commit)| {
            let (commit, t) = (c.clone(), Theme::of(cx));
            let on = matches!(&self.source, Source::Commit(at) if at.id == c.id);
            let when = fmt::ago(now, c.at);
            item(("commit", i), None, c.title.clone(), on, cx)
                .child(div().text_size(px(11.5)).text_color(t.faint).child(when))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.no_menu(cx);
                    this.look_at(Source::Commit(commit.clone()), cx);
                    this.load(window, cx);
                }))
        };
        let list = div()
            .id("commits")
            .flex()
            .flex_col()
            .max_h(px(380.))
            .overflow_y_scroll()
            .children(self.commits.iter().enumerate().map(row));
        let body = menu(360., cx).child(menu_label("Newest commits", cx)).child(list);
        div().relative().flex_none().child(trigger).when(open, |s| {
            s.child(popover(
                "commit-menu",
                Side::BelowLeft,
                body,
                self.closer("commits"),
                cx,
            ))
        })
    }

    fn sources(&self, cx: &Context<Self>) -> Div {
        let scope = |id, label: &'static str, to: DiffScope| {
            segment(id, label, self.source == Source::Scope(to), cx).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.look_at(Source::Scope(to), cx);
                    this.load(window, cx);
                },
            ))
        };
        div()
            .flex()
            .flex_none()
            .gap(px(4.))
            .children(self.repo_picker(cx))
            .child(scope("scope-working", "Uncommitted", DiffScope::Working))
            .child(scope("scope-branch", "Whole branch", DiffScope::Branch))
            .child(self.commit_picker(cx))
            .when(matches!(self.source, Source::Turn(_)), |s| {
                s.child(segment("scope-turn", "One message", true, cx))
            })
    }

    fn ways(&self, cx: &Context<Self>) -> Div {
        let calm = self.here.read(cx).prefs.changes.calm;
        let row = |id, name: &'static str, on: bool| {
            let t = Theme::of(cx);
            item(id, None, name, false, cx).when(on, |s| s.child(icon(Icon::Check, 13., t.primary)))
        };
        let split = row("split-diff", "Side by side", self.own.split).on_click(cx.listener(|this, _, _, cx| {
            this.own.split = !this.own.split;
            this.remember("review", &this.own, cx);
        }));
        let shut =
            row("shut-diff", "Start with files closed", self.own.shut).on_click(cx.listener(|this, _, _, cx| {
                this.own.shut = !this.own.shut;
                this.turned.clear();
                this.remember("review", &this.own, cx);
            }));
        let calm = row("calm-diff", "Hide changes of white space", calm)
            .on_click(cx.listener(move |this, _, _, cx| this.set_prefs(|p| p.changes.calm = !calm, cx)));
        let reload = row("reload-diff", "Reload", false).on_click(cx.listener(|this, _, window, cx| {
            this.no_menu(cx);
            this.load(window, cx);
        }));
        let open = self.menu("ways", cx);
        let more = icon_button("ways", Icon::More, "How changes are shown", cx)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu("ways", cx)));
        div().relative().flex_none().child(more).when(open, |s| {
            let body = menu(260., cx).children([split, calm, shut, reload]);
            s.child(popover("ways-menu", Side::BelowRight, body, self.closer("ways"), cx))
        })
    }

    pub(super) fn unshown(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let files = self.files.as_ref()?;
        let left: u32 = files.iter().map(|f| u32::from(f.left)).sum();
        let to_first = cx.listener(|this, _, _, cx| {
            let files = this.files.clone().unwrap_or_default();
            let left = |spot: &Spot| matches!(spot, Spot::File(i) if files.get(*i).is_some_and(|f| f.left));
            if let Some(row) = this.rows().iter().position(left) {
                this.scroll.scroll_to_item(row, ScrollStrategy::Top);
                cx.notify();
            }
        });
        let line = div()
            .id("unshown")
            .flex_none()
            .px(px(12.))
            .pb(px(6.))
            .text_size(px(12.));
        let line = line.text_color(Theme::of(cx).info).cursor_pointer().on_click(to_first);
        (left > 0).then(|| line.child(format!("{}. Click one to load it", diff::unshown(left))))
    }

    pub(super) fn review_bar(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let (added, removed) = self
            .files
            .iter()
            .flat_map(|f| f.iter())
            .fold((0, 0), |(a, d), f| (a + f.additions, d + f.deletions));
        let seek = icon_button("seek-diff", Icon::Search, "Find in the changes (⌥⌘F)", cx)
            .on_click(cx.listener(|this, _, window, cx| this.seek(window, cx)));
        let count = |color, text: String| div().text_size(px(12.)).text_color(color).child(text);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .px(px(10.))
            .py(px(6.))
            .child(self.sources(cx))
            .child(div().flex_1())
            .child(count(t.plus, format!("+{added}")))
            .child(count(t.minus, format!("-{removed}")))
            .child(seek)
            .child(self.ways(cx))
    }
}
