use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, FontWeight, MouseButton, MouseUpEvent, SharedString, Window, div, img, list, px,
};
use shed_ui_core::diff::{self, Kind as Change};
use shed_ui_core::timeline::{Row, ended};
use shed_ui_core::{Status, Step, Tool, fmt};
use shed_ui_kit::{Icon, MONO, Passage, Theme, dots, icon, icon_button, spinner};

use super::Chat;
use super::rewind::Rewind;
use crate::base::charts::chart_card;
use crate::base::diffs::shade;
use crate::base::here::{News, Wish};
use crate::base::look::COLUMN;
use crate::base::part::{Asks, Drawn, Slot, fill};
use crate::base::text::{code_words, copy_button, message, now, plain, prompt};
use crate::base::uploads::picture;

fn tool_icon(kind: &str) -> Icon {
    match kind {
        "read" => Icon::File,
        "edit" | "move" => Icon::Edit,
        "delete" => Icon::Trash,
        "execute" => Icon::Terminal,
        "search" | "fetch" => Icon::Search,
        _ => Icon::Spark,
    }
}

impl Chat {
    fn drawn(&self, id: u64, drawn: Drawn, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let slot = Slot::Drawn(id, drawn, Some(self.list.clone()));
        div().children(fill(&self.here, &slot, window, cx)).into_any_element()
    }

    pub(super) fn body(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let rows = list(self.list.clone(), cx.processor(Self::line)).size_full();
        let away = self.list.is_scrolled_to_end() == Some(false) && !self.list.is_following_tail();
        let pulled = self.list.clone();
        let body = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(Passage::new("talk", rows).pulled(move |by, _, _| pulled.scroll_by(by)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.unpick(cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, _, cx| this.picked(event.position, cx)),
            )
            .on_scroll(cx.listener(|this, _, _, cx| {
                this.along = false;
                this.unpick(cx);
            }))
            .children(self.picked_bar(cx))
            .when(away, |s| s.child(Self::newest(cx)));
        let loading = self.here.read(cx).open.is_none();
        let prompt = fill(&self.here, &Slot::Prompt, window, cx);
        div()
            .flex()
            .flex_col()
            .size_full()
            .children(self.beside(cx))
            .children(self.find_view(cx))
            .when(loading, |s| {
                s.child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(dots("load", t.faint, cx)),
                )
            })
            .when(!loading, |s| s.child(body))
            .children(self.working(cx))
            .children(prompt)
    }

    fn newest(cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);

        div()
            .absolute()
            .bottom(px(8.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                icon_button("to-end", Icon::Down, "Newest", cx)
                    .rounded_full()
                    .border_1()
                    .border_color(t.border)
                    .bg(t.popover)
                    .shadow_md()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.list.scroll_to_end();
                        cx.notify();
                    })),
            )
    }

    fn working(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let t = Theme::of(cx);
        let thread = &self.here.read(cx).open.as_ref()?.thread;
        let text = match thread.status {
            Status::Starting => "Starting the agent".to_owned(),
            Status::Working => {
                format!(
                    "Working for {}",
                    fmt::duration(now().saturating_sub(thread.working_since.unwrap_or_else(now)))
                )
            }
            _ => return None,
        };
        Some(
            div().flex_none().w_full().px(px(24.)).pb(px(6.)).child(
                div()
                    .mx_auto()
                    .w_full()
                    .max_w(px(COLUMN))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .text_color(t.muted)
                    .child(spinner("working", t.info, cx))
                    .child(text),
            ),
        )
    }

    fn line(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let last = at + 1 == self.rows.len();
        let Some(row) = self.rows.get(at).cloned() else {
            return div().into_any_element();
        };
        let body = match row {
            Row::User { id, at, text, files } => self.said(id, at, &text, &files, cx),
            Row::Assistant { id, text } => {
                let blocks = self.parsed.blocks(id, &text);
                let more = fill(&self.here, &Slot::Message(id, text.clone()), window, cx);
                div()
                    .group("message")
                    .flex()
                    .flex_col()
                    .child(message(&format!("m{id}"), &blocks, cx))
                    .child(
                        div()
                            .h(px(24.))
                            .ml(px(-4.))
                            .opacity(0.)
                            .group_hover("message", |s| s.opacity(1.))
                            .flex()
                            .child(copy_button(format!("copy-{id}"), text, cx))
                            .children(more),
                    )
                    .into_any_element()
            }
            Row::Worked { id, label, open } => Self::worked(id, label, open, cx),
            Row::Tools {
                id,
                label,
                tools,
                open,
                running,
            } => self.group(id, label, &tools, open, running, cx),
            Row::Plan { id, steps } => Self::plan(id, &steps, cx),
            Row::Sketch { id, sketch } => self.drawn(id, Drawn::Sketch(sketch), window, cx),
            Row::Applet { id, applet } => self.drawn(id, Drawn::Applet(applet), window, cx),
            Row::Chart { id, chart } => chart_card(&id.to_string(), &chart, cx),
            Row::Board { id, board } => div()
                .children(fill(&self.here, &Slot::Board(id.to_string(), board), window, cx))
                .into_any_element(),
            Row::Note { text, .. } => {
                let t = Theme::of(cx);
                div()
                    .text_size(px(12.))
                    .text_color(t.muted)
                    .child(text)
                    .into_any_element()
            }
        };
        div()
            .w_full()
            .px(px(24.))
            .pt(px(if at == 0 { 20. } else { 8. }))
            .when(last, |s| s.pb(px(20.)))
            .child(div().mx_auto().w_full().max_w(px(COLUMN)).child(body))
            .into_any_element()
    }

    fn sent_file(&self, at: usize, id: u64, file: &str, cx: &App) -> AnyElement {
        let t = Theme::of(cx);
        let (here, upload) = (self.here.clone(), file.to_owned());
        let look = move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            here.update(cx, |_, cx| cx.emit(Wish::Tell(News::Look(upload.clone()))));
        };
        let name = SharedString::from(format!("sent-{id}-{at}"));
        if let Some(path) = picture(file) {
            return img(path)
                .id(name)
                .max_w(px(280.))
                .max_h(px(220.))
                .rounded(px(12.))
                .cursor_pointer()
                .on_click(look)
                .into_any_element();
        }
        div()
            .id(name)
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(10.))
            .border_1()
            .border_color(t.border)
            .text_size(px(12.))
            .text_color(t.muted)
            .cursor_pointer()
            .hover(move |s| s.bg(t.hover).text_color(t.fg))
            .on_click(look)
            .child(icon(Icon::File, 13., t.faint))
            .child(fmt::upload_name(file).to_owned())
            .into_any_element()
    }

    fn said_tools(&self, id: u64, at: u64, text: &str, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let repo = self.here.read(cx).git.as_ref().is_some_and(|g| g.repo);
        let idle = self
            .here
            .read(cx)
            .open
            .as_ref()
            .is_some_and(|o| !o.thread.status.busy());
        div()
            .flex()
            .items_center()
            .opacity(0.)
            .group_hover("said", |s| s.opacity(1.))
            .child(
                div()
                    .pr(px(4.))
                    .text_size(px(11.))
                    .text_color(t.faint)
                    .child(fmt::since(now(), at)),
            )
            .when(repo, |s| {
                s.child(
                    icon_button(("turn-diff", id), Icon::Diff, "What this message changed", cx)
                        .size(px(24.))
                        .on_click(cx.listener(move |this, _, _, cx| this.tell_all(News::Changes(id), cx))),
                )
            })
            .when(idle, |s| {
                s.child(
                    icon_button(("rewind", id), Icon::Undo, "Go back to before this", cx)
                        .size(px(24.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            Rewind::cover(&this.here, cx.entity(), id, cx);
                        })),
                )
            })
            .child(copy_button(format!("copy-{id}"), text.to_owned(), cx))
    }

    fn said(&self, id: u64, at: u64, text: &str, files: &[String], cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let tools = self.said_tools(id, at, text, cx);
        let shown = files.iter().enumerate().map(|(i, f)| self.sent_file(i, id, f, cx));
        div()
            .group("said")
            .flex()
            .flex_col()
            .items_end()
            .gap(px(4.))
            .pt(px(8.))
            .when(!files.is_empty(), |s| {
                s.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_end()
                        .justify_end()
                        .gap(px(6.))
                        .children(shown),
                )
            })
            .when(!text.is_empty(), |s| {
                s.child(
                    div()
                        .max_w(px(COLUMN * 0.8))
                        .min_w_0()
                        .px(px(14.))
                        .py(px(9.))
                        .rounded(px(16.))
                        .bg(t.message)
                        .text_size(px(14.))
                        .line_height(px(21.))
                        .child(prompt(&format!("said-{id}"), text, cx)),
                )
            })
            .child(tools)
            .into_any_element()
    }

    fn worked(id: u64, label: String, open: bool, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        div()
            .id(("worked", id))
            .flex()
            .items_center()
            .gap(px(5.))
            .pb(px(8.))
            .border_b_1()
            .border_color(t.border)
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(t.muted)
            .hover(move |s| s.text_color(t.fg))
            .child(label)
            .child(icon(if open { Icon::Down } else { Icon::Right }, 13., t.faint))
            .on_click(cx.listener(move |this, _, _, cx| this.fold(id, cx)))
            .into_any_element()
    }

    fn group(
        &self,
        id: u64,
        label: String,
        tools: &[Tool],
        open: bool,
        running: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let t = Theme::of(cx);
        let failed = tools.iter().any(|x| x.status == "failed");
        let head = div()
            .id(("tools", id))
            .flex()
            .items_center()
            .gap(px(7.))
            .py(px(2.))
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(t.muted)
            .hover(move |s| s.text_color(t.fg))
            .child(if running {
                spinner(format!("tools-{id}"), t.info, cx)
            } else {
                icon(tools.first().map_or(Icon::Spark, |x| tool_icon(&x.kind)), 14., t.faint).into_any_element()
            })
            .child(div().min_w_0().truncate().child(label))
            .when(failed, |s| s.child(div().text_color(t.bad).child("failed")))
            .child(icon(if open { Icon::Down } else { Icon::Right }, 12., t.faint))
            .on_click(cx.listener(move |this, _, _, cx| this.fold(id, cx)));
        let cwd = self
            .here
            .read(cx)
            .open
            .as_ref()
            .map_or_default(|o| o.thread.cwd.clone());
        div()
            .flex()
            .flex_col()
            .child(head)
            .when(open, |s| {
                let known = |call: &str| tools.iter().any(|x| x.call == call);
                let calls = tools.iter().enumerate().map(|(i, x)| {
                    let inner = x.parent.as_deref().is_some_and(known);
                    div()
                        .when(inner, |s| s.ml(px(7.)).pl(px(13.)).border_l_1().border_color(t.border))
                        .child(Self::tool(id, i, x, &cwd, cx))
                });
                s.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .mt(px(6.))
                        .pl(px(20.))
                        .children(calls),
                )
            })
            .into_any_element()
    }

    fn tool(id: u64, at: usize, tool: &Tool, cwd: &str, cx: &App) -> AnyElement {
        let t = Theme::of(cx);
        let color = match tool.status.as_str() {
            "failed" => t.bad,
            _ if ended(tool) => t.faint,
            _ => t.info,
        };
        let short = |p: &str| p.strip_prefix(cwd).map_or(p, |r| r.trim_start_matches('/')).to_owned();
        let title = if tool.title.is_empty() {
            tool.kind.clone()
        } else {
            tool.title.replace(&format!("{cwd}/"), "")
        };
        let head = div()
            .flex()
            .items_center()
            .gap(px(7.))
            .text_size(px(12.5))
            .text_color(t.muted)
            .child(icon(tool_icon(&tool.kind), 13., color))
            .child(div().min_w_0().truncate().child(title))
            .when_some(tool.exit.filter(|c| *c != 0), |s, c| {
                s.child(div().flex_none().text_color(t.bad).child(format!("exit {c}")))
            });
        let shows = tool.kind == "execute" && !tool.detail.is_empty() && tool.detail != tool.title;
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(head)
            .when(shows, |s| {
                s.child(
                    div()
                        .id(SharedString::from(format!("detail-{id}-{at}")))
                        .max_h(px(160.))
                        .overflow_y_scroll()
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(8.))
                        .bg(t.code)
                        .font_family(MONO)
                        .text_size(px(11.5))
                        .child(code_words(format!("detail-{id}-{at}"), "sh", &tool.detail, cx)),
                )
            })
            .when(!tool.output.is_empty(), |s| {
                s.child(output_block(&format!("output-{id}-{at}"), tool, cx))
            })
            .when_some(tool.edit.as_ref(), |s, edit| {
                let lines = diff::replaced(&edit.before, &edit.after);
                s.child(edit_block(&format!("edit-{id}-{at}"), &short(&edit.path), &lines, cx))
            })
            .into_any_element()
    }

    fn plan(id: u64, steps: &[Step], cx: &App) -> AnyElement {
        let t = Theme::of(cx);
        let done = steps.iter().filter(|s| s.status == "completed").count();
        let rows = steps.iter().enumerate().map(|(i, step)| {
            let mark = match step.status.as_str() {
                "completed" => icon(Icon::Check, 13., t.ok).into_any_element(),
                "in_progress" => div()
                    .size(px(7.))
                    .mx(px(3.))
                    .rounded_full()
                    .bg(t.info)
                    .into_any_element(),
                _ => div()
                    .size(px(7.))
                    .mx(px(3.))
                    .rounded_full()
                    .border_1()
                    .border_color(t.faint)
                    .into_any_element(),
            };
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .when(step.status == "completed", |s| s.text_color(t.muted))
                .child(div().flex_none().child(mark))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(plain(format!("plan-{id}-{i}"), step.text.clone())),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(t.border)
            .bg(t.card)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .font_weight(FontWeight::MEDIUM)
                    .child("Plan")
                    .child(div().text_color(t.faint).child(format!("{done}/{}", steps.len()))),
            )
            .children(rows)
            .into_any_element()
    }
}

fn output_block(id: &str, tool: &Tool, cx: &App) -> impl IntoElement + use<> {
    let t = Theme::of(cx);
    div()
        .id(SharedString::from(id.to_owned()))
        .max_h(px(220.))
        .overflow_y_scroll()
        .px(px(10.))
        .py(px(7.))
        .rounded(px(8.))
        .border_1()
        .border_color(t.border)
        .font_family(MONO)
        .text_size(px(11.5))
        .text_color(t.muted)
        .children(shed_ui_core::timeline::left_out(tool).map(|w| div().pb(px(4.)).text_color(t.faint).child(w)))
        .child(plain(format!("{id}-text"), tool.output.clone()))
}

fn edit_block(id: &str, path: &str, lines: &[diff::Line], cx: &App) -> impl IntoElement + use<> {
    let t = Theme::of(cx);
    let language = shed_ui_core::highlight::language(path);
    let rows = lines.iter().take(400).enumerate().map(|(i, line)| {
        let sign = match line.kind {
            Change::Added => "+",
            Change::Removed => "-",
            Change::Same | Change::Hunk => " ",
        };
        div()
            .flex()
            .w_full()
            .min_h(px(18.))
            .bg(shade(line.kind, &t))
            .px(px(8.))
            .gap(px(8.))
            .child(div().flex_none().text_color(t.faint).child(sign))
            .child(
                div()
                    .whitespace_nowrap()
                    .child(code_words(format!("{id}-{i}"), language, &line.text, cx)),
            )
    });
    div()
        .flex()
        .flex_col()
        .rounded(px(8.))
        .border_1()
        .border_color(t.border)
        .overflow_hidden()
        .child(
            div()
                .px(px(10.))
                .py(px(5.))
                .bg(t.hover)
                .text_size(px(11.5))
                .text_color(t.muted)
                .child(path.to_owned()),
        )
        .child(
            div()
                .id(SharedString::from(id.to_owned()))
                .max_h(px(280.))
                .overflow_y_scroll()
                .bg(t.code)
                .font_family(MONO)
                .text_size(px(11.5))
                .line_height(px(18.))
                .children(rows),
        )
}
