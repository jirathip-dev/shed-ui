use gpui::prelude::*;
use gpui::{AnyElement, App, Context, FontWeight, Window, div, px};
use shed_ui_core::place::{pull_place, within};
use shed_ui_core::{Git, GitCall, Reply, Repo, Thread, fmt};
use shed_ui_kit::{Icon, Kind, Theme, button, icon, icon_button, rule};

use super::workspace::Workspace;
use crate::base::here::{News, Wish};
use crate::base::look::pull_color;
use crate::base::part::{Asks, Slot, fill};
use crate::base::text::repo_name;

impl Workspace {
    pub(super) fn details_shown(&self, cx: &App) -> bool {
        self.here.read(cx).prefs.details_open && self.here.read(cx).tab.is_none()
    }

    pub(super) fn details(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = Theme::of(cx);
        if !self.details_shown(cx) {
            return None;
        }
        let more = fill(&self.here, &Slot::Details, window, cx);
        let open = self.here.read(cx).open.as_ref()?;
        let thread = &open.thread;
        let row = |glyph, text: String| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .min_h(px(26.))
                .child(icon(glyph, 14., t.faint))
                .child(div().flex_1().min_w_0().truncate().child(text))
        };
        let path = std::path::PathBuf::from(&thread.cwd);
        let folder = thread.cwd.rsplit('/').next().unwrap_or_default().to_owned();
        let shown = path.clone();
        let context = (thread.window > 0).then(|| {
            let share = thread.used.saturating_mul(100) / thread.window;
            row(
                Icon::Spark,
                format!("{} · {share}% of context used", fmt::agent_name(&thread.agent)),
            )
        });
        Some(
            div()
                .absolute()
                .top(px(4.))
                .right(px(14.))
                .w(px(272.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .p(px(12.))
                .rounded(px(14.))
                .border_1()
                .border_color(t.border)
                .bg(t.popover)
                .text_size(px(12.5))
                .shadow_md()
                .occlude()
                .child(row(Icon::Terminal, self.here.read(cx).snap.host.clone()))
                .child(
                    row(Icon::Folder, folder).child(
                        icon_button("reveal", Icon::Right, "Show in Finder", cx)
                            .size(px(22.))
                            .on_click(move |_, _, cx| {
                                cx.reveal_path(&shown);
                            }),
                    ),
                )
                .children(context)
                .children(self.git_rows(cx))
                .children(more),
        )
    }

    fn changes(git: &Git, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let count = git.files.len();
        div()
            .id("changes")
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(28.))
            .px(px(6.))
            .mx(px(-6.))
            .rounded(px(7.))
            .cursor_pointer()
            .hover(move |s| s.bg(t.hover))
            .child(icon(Icon::Diff, 14., t.faint))
            .child(div().flex_1().child(match count {
                0 => "No changes".to_owned(),
                1 => "1 changed file".to_owned(),
                n => format!("{n} changed files"),
            }))
            .when(count > 0, |s| {
                s.child(div().text_color(t.plus).child(format!("+{}", git.additions)))
                    .child(div().text_color(t.minus).child(format!("-{}", git.deletions)))
            })
            .on_click(cx.listener(|this, _, window, cx| this.toggle("diff", window, cx)))
    }

    fn pull_row(thread: &Thread, git: Option<&Git>, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = Theme::of(cx);
        let link = thread.pull_request.clone()?;
        let number = link.rsplit('/').next().unwrap_or_default().to_owned();
        let place = pull_place(thread, git);
        let word = thread.pull_state.clone().unwrap_or_else(|| "open".into());
        let color = pull_color(&word, &t);
        let (id, on) = (thread.id.clone(), !thread.watched);
        let hint = if on {
            "Watch: the agent hears of checks, comments and conflicts"
        } else {
            "Stop watching"
        };
        let eye = icon(Icon::Eye, 14., if on { t.faint } else { t.primary });
        let watch = div()
            .id("watch-pr")
            .role(gpui::accesskit::Role::Button)
            .aria_label(hint)
            .tooltip(shed_ui_kit::tip(hint))
            .p(px(4.))
            .rounded(px(5.))
            .hover(move |s| s.bg(t.active))
            .child(eye)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                let thread = id.clone();
                this.tell(GitCall::Watch { thread, on }, window, cx);
            }));
        let watch = (word == "open" && thread.parent.is_none()).then_some(watch);
        Some(
            div()
                .id("open-pr")
                .flex()
                .items_center()
                .gap(px(8.))
                .min_h(px(28.))
                .px(px(6.))
                .mx(px(-6.))
                .rounded(px(7.))
                .cursor_pointer()
                .hover(move |s| s.bg(t.hover))
                .child(icon(Icon::Pull, 14., color))
                .child(div().flex_1().child(format!("Pull request #{number}")))
                .children(watch)
                .child(shed_ui_kit::tag(word.to_lowercase(), color))
                .on_click(cx.listener(move |this, _, _, cx| match &place {
                    Some(place) => this.go(place.clone(), cx),
                    None if link.starts_with("https://") => cx.open_url(&link),
                    None => {}
                })),
        )
    }

    fn repo_rows(git: &Git, cx: &Context<Self>) -> Vec<AnyElement> {
        let t = Theme::of(cx);
        let row = |(i, r): (usize, &Repo)| {
            let (name, on) = (r.name.clone(), r.name == git.at);
            let side = match (r.missing, r.changed) {
                (true, _) => "Add".to_owned(),
                (false, 0) => String::new(),
                (false, n) => n.to_string(),
            };
            let missing = r.missing;
            div()
                .id(("repo", i))
                .role(gpui::accesskit::Role::Button)
                .flex()
                .items_center()
                .gap(px(8.))
                .min_h(px(26.))
                .px(px(6.))
                .mx(px(-6.))
                .rounded(px(7.))
                .cursor_pointer()
                .when(on, |s| s.bg(t.active))
                .when(missing, |s| s.text_color(t.muted))
                .hover(move |s| s.bg(t.hover))
                .child(icon(if missing { Icon::Plus } else { Icon::Folder }, 14., t.faint))
                .child(div().flex_1().min_w_0().truncate().child(repo_name(name.as_deref())))
                .child(div().text_color(t.muted).child(side))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if missing {
                        this.add_repo(name.as_deref(), window, cx);
                    } else {
                        this.wish(Wish::Repo(name.clone()), cx);
                    }
                }))
                .into_any_element()
        };
        git.repos.iter().enumerate().map(row).collect()
    }

    fn add_repo(&self, name: Option<&str>, window: &Window, cx: &Context<Self>) {
        let Some(id) = self.thread_id(cx) else { return };
        let thread = within(&id, name);
        self.ask(GitCall::Join { thread }, window, cx, |this, reply, _, cx| {
            if let Reply::Git { git } = reply {
                this.here.update(cx, |here, _| here.git = Some(git));
            }
        });
    }

    fn pull_button(git: &Git, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let label = format!("Pull {} new", git.behind);
        let pull = button("pull", label, Kind::Outline, cx).mt(px(4.));
        let behind = git.upstream && git.behind > 0;
        behind.then(|| pull.on_click(cx.listener(|this, _, _, cx| this.tell_all(News::Pull, cx))))
    }

    fn git_rows(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = Theme::of(cx);
        let here = self.here.read(cx);
        let git = here.git.as_ref().filter(|g| g.repo)?;
        let thread = &here.open.as_ref()?.thread;
        let count = git.files.len();
        let track = match (git.ahead, git.behind) {
            (0, 0) => String::new(),
            (a, 0) => format!("↑{a}"),
            (0, b) => format!("↓{b}"),
            (a, b) => format!("↑{a} ↓{b}"),
        };
        let pull = git.repos.iter().find(|r| r.name == git.at);
        let pull = pull.map_or(thread.pull_request.is_some(), |r| r.pull_request.is_some());
        let ship = git.unfinished(pull);
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(div().py(px(4.)).child(rule(cx)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .min_h(px(26.))
                        .child(icon(
                            if thread.worktree { Icon::Tree } else { Icon::Branch },
                            14.,
                            t.faint,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(git.branch.clone()),
                        )
                        .child(div().text_color(t.muted).child(track)),
                )
                .children(Self::repo_rows(git, cx))
                .child(Self::changes(git, cx))
                .children(Self::pull_row(thread, Some(git), cx))
                .children(Self::pull_button(git, cx))
                .when(ship, |s| {
                    let label = if count > 0 { "Commit, push & PR" } else { "Push & PR" };
                    s.child(
                        button("ship", label, Kind::Outline, cx)
                            .mt(px(4.))
                            .on_click(cx.listener(|this, _, _, cx| this.tell_all(News::Ship, cx))),
                    )
                }),
        )
    }
}
