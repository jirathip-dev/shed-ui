use gpui::prelude::*;
use gpui::{Context, Div, Entity, Focusable as _, Subscription, Window, actions, div, px};
use shed_ui_core::{GitCall, Reply};
use shed_ui_kit::{Field, FieldEvent, Icon, Kind, Theme, button};

use crate::base::feature::{Feature, Offer};
use crate::base::here::{Here, News, Wish};
use crate::base::look::{boxed, feet, field, titled};
use crate::base::part::{Asks, Part, cover, on, open};

actions!(ship, [ShipIt, PullIt]);

pub(crate) const FEATURE: Feature = Feature {
    offers: &[
        Offer::new::<ShipIt>("Commit, push & open PR", Icon::Pull, 3).in_thread(),
        Offer::new::<PullIt>("Pull new commits", Icon::Down, 9).in_thread(),
    ],
    ..Feature::new(open::<Ship>)
};

/// Committing, pushing and opening a pull request. It goes on when its dialog is closed.
pub struct Ship {
    here: Entity<Here>,
    busy: bool,
}

impl Asks for Ship {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Ship {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { here, busy: false }
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Ship => Shipping::cover(&self.here, cx.entity(), window, cx),
            News::Pull => self.pull(window, cx),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, PullIt>(root, this, |this, _, cx| this.tell_all(News::Pull, cx));
        on::<_, ShipIt>(root, this, |this, _, cx| this.tell_all(News::Ship, cx))
    }
}

impl Ship {
    fn pull(&self, window: &Window, cx: &Context<Self>) {
        let Some(thread) = self.here.read(cx).repo_id() else {
            return;
        };
        self.ask(GitCall::Pull { thread }, window, cx, |this, reply, _, cx| {
            if let Reply::Text { text } = reply {
                this.notice(text, false, cx);
            }
            this.wish(Wish::Git, cx);
        });
    }

    fn next_step(&mut self, mut steps: Vec<GitCall>, window: &Window, cx: &mut Context<Self>) {
        let Some(step) = steps.pop() else {
            self.busy = false;
            self.wish(Wish::Dismiss, cx);
            self.notice("Done", false, cx);
            return;
        };
        self.ask_or(
            step,
            window,
            cx,
            move |this, reply, window, cx| {
                if let Reply::Git { git } = reply {
                    this.here.update(cx, |here, _| here.git = Some(git));
                }
                this.wish(Wish::Again, cx);
                this.next_step(steps, window, cx);
            },
            |this, why, _, cx| {
                this.busy = false;
                this.notice(why, true, cx);
            },
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    Commit,
    Push,
    PullRequest,
}

struct Shipping {
    here: Entity<Here>,
    ship: Entity<Ship>,
    message: Entity<Field>,
    writing: bool,
    _held: Subscription,
}

impl Asks for Shipping {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Shipping {
    fn cover(here: &Entity<Here>, ship: Entity<Ship>, window: &Window, cx: &mut gpui::App) {
        let title = here.read(cx).open.as_ref().map_or_default(|o| o.thread.title.clone());
        let message = field("What changed", title.trim_end_matches('…'), true, cx);
        let focus = message.focus_handle(cx);
        let view = cx.new(|cx| Self {
            here: here.clone(),
            ship,
            _held: cx.subscribe_in(&message, window, |this: &mut Self, _, event, window, cx| match event {
                FieldEvent::Submit => this.ship(Reach::Commit, window, cx),
                FieldEvent::Escape => this.wish(Wish::Dismiss, cx),
                _ => {}
            }),
            message,
            writing: false,
        });
        cover(here, 500., &view, Some(focus), cx);
    }

    fn write(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(thread) = self.here.read(cx).repo_id() else {
            return;
        };
        self.writing = true;
        cx.notify();
        self.ask_or(
            GitCall::Draft { thread },
            window,
            cx,
            |this, reply, _, cx| {
                this.writing = false;
                if let Reply::Text { text } = reply {
                    this.message.update(cx, |field, cx| field.set(&text, cx));
                }
            },
            |this, why, _, cx| {
                this.writing = false;
                this.notice(why, true, cx);
            },
        );
    }

    fn writer(&self, cx: &Context<Self>) -> Div {
        let label = if self.writing { "Writing…" } else { "Write it for me" };
        let write = button("ship-write", label, Kind::Ghost, cx)
            .when(self.writing, |s| s.opacity(0.5))
            .when(!self.writing, |s| {
                s.on_click(cx.listener(|this, _, window, cx| this.write(window, cx)))
            });
        div().flex().ml(px(-12.)).child(write)
    }

    fn ship(&self, reach: Reach, window: &Window, cx: &mut Context<Self>) {
        let Some(thread) = self.here.read(cx).repo_id() else {
            return;
        };
        let message = self.message.read(cx).text().to_owned();
        let changed = self.here.read(cx).git.as_ref().is_some_and(|g| !g.files.is_empty());
        if changed && message.trim().is_empty() {
            self.notice("Say what changed first", true, cx);
            return;
        }
        if self.ship.read(cx).busy {
            return;
        }
        let mut steps = Vec::new();
        if changed {
            steps.push(GitCall::Commit {
                thread: thread.clone(),
                message: message.clone(),
            });
        }
        if reach != Reach::Commit {
            steps.push(GitCall::Push { thread: thread.clone() });
        }
        if reach == Reach::PullRequest {
            let (title, body) = message.split_once('\n').unwrap_or((&message, ""));
            steps.push(GitCall::PullRequest {
                thread,
                title: title.trim().into(),
                body: body.trim().into(),
            });
        }
        steps.reverse();
        self.ship.update(cx, |ship, cx| {
            ship.busy = true;
            ship.next_step(steps, window, cx);
            cx.notify();
        });
    }

    fn buttons(&self, dirty: bool, remote: bool, cx: &Context<Self>) -> Div {
        let busy = self.ship.read(cx).busy;
        let act = |id, label: &'static str, kind, reach: Reach| {
            button(id, label, kind, cx)
                .when(busy, |s| s.opacity(0.5))
                .when(!busy, |s| {
                    s.on_click(cx.listener(move |this, _, window, cx| this.ship(reach, window, cx)))
                })
        };
        feet()
            .when(dirty, |s| {
                s.child(act("ship-commit", "Commit", Kind::Outline, Reach::Commit))
            })
            .when(remote, |s| {
                s.child(act(
                    "ship-push",
                    if dirty { "Commit & push" } else { "Push" },
                    Kind::Outline,
                    Reach::Push,
                ))
                .child(act(
                    "ship-pr",
                    if busy { "Working…" } else { "Push & open PR" },
                    Kind::Primary,
                    Reach::PullRequest,
                ))
            })
    }
}

impl Render for Shipping {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let git = self.here.read(cx).git.clone().unwrap_or_default();
        let count = git.files.len();
        let place = match &git.at {
            Some(name) => format!("{} in {name}", git.branch),
            None => git.branch.clone(),
        };
        let line = match count {
            0 => format!("Everything on {place} is committed."),
            1 => format!("1 file on {place}"),
            n => format!("{n} files on {place}"),
        };
        let remote = git.remote.is_some();
        let files = git.files.iter().take(50).map(|f| {
            div()
                .flex()
                .gap(px(8.))
                .text_size(px(12.))
                .child(div().flex_none().w(px(18.)).text_color(t.faint).child(f.code.clone()))
                .child(div().flex_1().min_w_0().truncate().child(f.path.clone()))
                .child(div().text_color(t.plus).child(format!("+{}", f.additions)))
                .child(div().text_color(t.minus).child(format!("-{}", f.deletions)))
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(18.))
            .child(div().text_color(t.muted).child(line))
            .when(count > 0, |s| {
                s.child(
                    div()
                        .id("ship-files")
                        .max_h(px(150.))
                        .overflow_y_scroll()
                        .children(files),
                )
            })
            .child(boxed(&self.message, cx))
            .child(self.writer(cx))
            .when(!remote, |s| {
                s.child(
                    div()
                        .text_color(t.faint)
                        .child("This repository has no remote, so it can only commit."),
                )
            });
        let feet = self.buttons(count > 0, remote, cx);
        titled("Commit changes", &self.here, cx).child(body).child(feet)
    }
}
