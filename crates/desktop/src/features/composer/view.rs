use gpui::prelude::*;
use gpui::{App, Context, Div, FontWeight, Window, div, px};
use shed_ui_core::Project;
use shed_ui_kit::{Icon, Kind, Relief, Theme, alpha, button, icon, icon_button, logo};

use super::Composer;
use crate::base::asks::approval;
use crate::base::carried::{takes, target};
use crate::base::here::News;
use crate::base::keys::Save;
use crate::base::look::COLUMN;
use crate::base::part::{Asks, Slot, fill};

const ROUND: f32 = 22.;
const LEAST: f32 = 200.;
const BUTTON: f32 = 32.;
const AROUND: f32 = 48.;

impl Composer {
    pub(super) fn project(&self, cx: &gpui::App) -> Option<Project> {
        let here = self.here.read(cx);
        here.project(&here.place()?).cloned()
    }

    pub(super) fn draft(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let area = self.area(window, cx);
        takes(div(), &self.here)
            .flex()
            .flex_col()
            .size_full()
            .child(self.question(cx))
            .child(area)
    }

    fn question(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let here = self.here.read(cx);
        let (alone, none) = (here.place().is_none(), here.snap.newest().is_none());
        let title = if alone { "What next?" } else { "What next for" };
        let folder = "The thread gets a new folder of its own, which you can turn into a project later.";
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .px(px(24.))
            .child(logo(40., cx).mb(px(8.)))
            .child(
                div()
                    .text_size(px(24.))
                    .line_height(px(30.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(self.project_picker(cx))
            .children(self.fleet_picker(cx))
            .children(self.joins(cx))
            .when(alone, |s| {
                s.child(div().text_center().text_color(t.muted).child(folder))
            })
            .when(none, |s| {
                s.child(
                    button("first-project", "Add project", Kind::Outline, cx)
                        .on_click(cx.listener(|this, _, _, cx| this.tell_all(News::AddProject, cx))),
                )
            })
    }

    fn joins(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let group = self.joining.as_ref()?;
        let leave = icon_button("leave-group", Icon::Close, "Start in no group", cx).size(px(20.));
        let row = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_color(Theme::of(cx).muted)
            .child(format!("In the group {group}"))
            .child(leave.on_click(cx.listener(|this, _, _, cx| {
                this.joining = None;
                cx.notify();
            })));
        Some(row)
    }

    fn failure(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let t = Theme::of(cx);
        let why = self.here.read(cx).open.as_ref()?.thread.error.clone()?;
        Some(
            div()
                .flex()
                .gap(px(8.))
                .px(px(12.))
                .py(px(9.))
                .rounded(px(10.))
                .bg(alpha(t.bad, 0.09))
                .text_color(t.bad)
                .child(icon(Icon::Alert, 15., t.bad))
                .child(div().flex_1().min_w_0().child(why)),
        )
    }

    pub(super) fn area(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let above = fill(&self.here, &Slot::AbovePrompt, window, cx);
        let gone = self
            .here
            .read(cx)
            .open
            .as_ref()
            .is_some_and(|o| o.thread.moved.is_some());
        let card = (!gone).then(|| self.card(window, cx));
        let open = self.here.read(cx).open.as_ref();
        let asked = open.and_then(|o| Some((o.thread.id.clone(), o.approval.clone()?)));
        let asked = asked.map(|(id, asked)| approval(&self.here, &id, &asked, window, cx));
        let column = div()
            .mx_auto()
            .w_full()
            .max_w(px(COLUMN + 24.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(self.failure(cx))
            .children(self.queue(cx))
            .children(self.waiting_letters(cx))
            .children(asked)
            .children(above)
            .children(self.secret_bar(cx))
            .children(self.copy_row(cx))
            .children(card);
        div().flex_none().w_full().px(px(12.)).pb(px(14.)).child(column)
    }

    fn send_button(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let (busy, paused) = (self.busy(cx), self.paused(cx));
        let empty = self.field.read(cx).text().trim().is_empty()
            && self.attached.is_empty()
            && self.here.read(cx).heard.is_none();
        let go = if self.thread_id(cx).is_some() { "Send" } else { "Start" };
        let (glyph, name, bg, fg) = match (busy, empty) {
            (true, true) => (Icon::Stop, "Stop (⌘.)", alpha(t.bad, 0.16), t.bad),
            (false, true) if paused => (Icon::Play, "Go on with what waits", t.primary, t.on_primary),
            (false, true) => (Icon::Up, go, t.active, t.faint),
            (true, false) if self.steers(false) => (Icon::Up, "Send now (⌘↩ to queue)", t.primary, t.on_primary),
            (true, false) => (Icon::Up, "Send after this turn (⌘↩ for now)", t.primary, t.on_primary),
            (false, false) => (Icon::Up, go, t.primary, t.on_primary),
        };
        div()
            .id("send")
            .role(gpui::accesskit::Role::Button)
            .aria_label(name)
            .tooltip(shed_ui_kit::tip(name))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(30.))
            .rounded_full()
            .bg(bg)
            .cursor_pointer()
            .hover(|s| s.opacity(0.85))
            .child(icon(glyph, 16., fg))
            .on_click(cx.listener(move |this, _, window, cx| {
                if busy && empty {
                    this.stop(window, cx);
                } else if paused && empty {
                    this.resume(window, cx);
                } else {
                    this.submit(window, cx);
                }
            }))
    }

    fn card(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let top = fill(&self.here, &Slot::PromptTop, window, cx);
        let tools = fill(&self.here, &Slot::PromptTool, window, cx);
        let stash = self.stash_button(cx);
        let small = 2 + usize::from(stash.is_some()) + tools.len();
        let small = f32::from(u16::try_from(small).unwrap_or_default()) * BUTTON;
        let room = self.here.read(cx).main.min(COLUMN + 48.) - AROUND;
        let agent = [true, false].map(|words| self.agent_width(words, cx));
        let Slim { below, words } = slim(room, small, agent);
        let attach = icon_button("attach", Icon::Plus, "Attach files (⇧⌘A)", cx)
            .size(px(30.))
            .rounded_full()
            .on_click(cx.listener(|this, _, window, cx| this.pick_files(window, cx)));
        let field = div()
            .flex_1()
            .min_w_0()
            .px(px(6.))
            .py(px(4.5))
            .text_size(px(14.))
            .line_height(px(21.))
            .child(self.field.clone());
        let line = || div().flex().items_end().gap(px(2.));
        let (above, field) = if below {
            (Some(line().child(field)), div())
        } else {
            (None, field)
        };
        let row = line()
            .child(attach)
            .children(stash)
            .child(field.flex_1())
            .child(self.agent_button(words, cx))
            .children(tools)
            .child(div().flex_none().pl(px(4.)).child(self.send_button(cx)));
        div()
            .on_action(cx.listener(|this, _: &Save, window, cx| {
                this.stash(window, cx);
            }))
            .relative()
            .flex()
            .flex_col()
            .rounded(px(ROUND))
            .raised(cx)
            .children(self.offers(cx))
            .children(top)
            .children(self.attached_view(cx))
            .child(div().p(px(7.)).children(above).child(row))
            .child(target(ROUND, cx))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Slim {
    below: bool,
    words: bool,
}

fn slim(room: f32, small: f32, [long, short]: [f32; 2]) -> Slim {
    let field = |agent: f32| room - small - agent;
    if field(short) < LEAST {
        return Slim {
            below: true,
            words: field(long) >= 0.,
        };
    }
    Slim {
        below: false,
        words: field(long) >= LEAST,
    }
}

#[cfg(test)]
mod tests {
    use super::{Slim, slim};

    #[test]
    fn the_field_keeps_its_least_width_and_else_stands_above_the_controls() {
        let of = |room| {
            let Slim { below, words } = slim(room, 128., [120., 45.]);
            (below, words)
        };
        assert_eq!(of(752.), (false, true));
        assert_eq!(of(448.), (false, true));
        assert_eq!(of(447.), (false, false));
        assert_eq!(of(373.), (false, false));
        assert_eq!(of(372.), (true, true));
        assert_eq!(of(248.), (true, true));
        assert_eq!(of(180.), (true, false));
    }
}
