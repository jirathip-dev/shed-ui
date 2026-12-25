use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, MouseButton, StyledText, Window, div, px, uniform_list};
use shed_ui_core::TerminalCall;
use shed_ui_kit::{
    Icon, MONO, Passage, Side, Theme, Words, dots, icon_button, item, menu, menu_label, popover, segment,
};

use super::screen::line;
use super::{LINE, Past, SIZE, Shell, Terminal};
use crate::base::part::Asks;

impl Terminal {
    fn shell_tab(&self, i: usize, name: &str, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (go, close) = (name.to_owned(), name.to_owned());
        let on = self.shells.iter().any(|s| s.name.as_deref() == Some(name));
        segment(("shell", i), format!("Shell {}", i + 1), on, cx)
            .on_click(cx.listener(move |this, _, window, cx| this.bring(go.clone(), window, cx)))
            .child(
                icon_button(("close-shell", i), Icon::Close, "Close shell", cx)
                    .size(px(18.))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        let terminal = close.clone();
                        this.tell(TerminalCall::Close { terminal }, window, cx);
                    })),
            )
    }

    fn script_picker(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let here = self.here.read(cx);
        let id = here.open.as_ref()?.thread.project.as_ref()?;
        let project = here.project(id)?;
        let body = (self.menu("scripts", cx)).then(|| {
            let rows = project.all_scripts().into_iter().map(|script| {
                let name = script.name.clone();
                item(
                    format!("script-{name}"),
                    Some(Icon::Play),
                    script.name.clone(),
                    false,
                    cx,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.no_menu(cx);
                    this.run(&name, window, cx);
                }))
            });
            let place = format!("project/{id}");
            let edit = item("script-edit", Some(Icon::Gear), "Project settings…", false, cx)
                .on_click(cx.listener(move |this, _, _, cx| this.go(place.clone(), cx)));
            let body = menu(240., cx)
                .child(menu_label("Scripts", cx))
                .children(rows)
                .child(edit);
            popover("scripts", Side::BelowLeft, body, self.closer("scripts"), cx)
        });
        Some(
            div()
                .relative()
                .child(
                    icon_button("run-script", Icon::Play, "Run a script", cx)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_menu("scripts", cx))),
                )
                .children(body),
        )
    }

    fn shell_tabs(&self, cx: &Context<Self>) -> Div {
        let names = self.names(cx);
        let mut tabs = Vec::new();
        for (i, name) in names.iter().enumerate() {
            tabs.push(self.shell_tab(i, name, cx));
        }
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .h(px(38.))
            .px(px(10.))
            .children(tabs)
            .child(
                icon_button("new-shell", Icon::Plus, "New shell", cx)
                    .on_click(cx.listener(|this, _, window, cx| this.start(None, window, cx))),
            )
            .child(div().flex_1())
            .children(self.script_picker(cx))
            .child(
                icon_button("split-shell", Icon::Split, "Split (⌘\\)", cx)
                    .on_click(cx.listener(|this, _, window, cx| this.split(window, cx))),
            )
    }

    fn past_lines(at: usize, past: &Past) -> AnyElement {
        let lines = Rc::clone(&past.lines);
        uniform_list(("past", at), lines.len(), move |range, _, _| {
            range
                .filter_map(|i| Some((i, lines.get(i)?.clone())))
                .map(|(i, text)| {
                    let text = if text.is_empty() { " ".into() } else { text };
                    div()
                        .h(px(LINE))
                        .whitespace_nowrap()
                        .child(Words::new(("past-line", at * 100_000 + i), StyledText::new(text)))
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&past.scroll)
        .size_full()
        .into_any_element()
    }

    fn shell_body(&self, at: usize, shell: &Shell, focused: bool, cx: &Context<Self>) -> AnyElement {
        if let Some(past) = &shell.past {
            return Self::past_lines(at, past);
        }
        let t = Theme::of(cx);
        match &shell.screen {
            Some(screen) => {
                let (row, col) = (usize::from(screen.cursor.0), usize::from(screen.cursor.1));
                let lines = screen.lines.iter().enumerate().map(|(i, cells)| {
                    let cursor = (focused && i == row).then_some(col);
                    let text = line(cells, cursor, &t);
                    div()
                        .h(px(LINE))
                        .whitespace_nowrap()
                        .child(Words::new(("screen-line", at * 1_000 + i), text))
                });
                div().children(lines)
            }
            None if shell.name.is_some() || self.opening => div().child(dots(format!("shell-{at}"), t.faint, cx)),
            None => div().text_color(t.faint).child("No shell is open"),
        }
        .into_any_element()
    }

    fn shell_view(&self, at: usize, shell: &Shell, window: &Window, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let focused = shell.focus.is_focused(window);
        let many = self.shells.len() > 1;
        let body = self.shell_body(at, shell, focused, cx);
        div()
            .id(("screen", at))
            .key_context("Terminal")
            .track_focus(&shell.focus)
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .when(at > 0, |s| s.border_t_1().border_color(t.border))
            .when(many && !focused, |s| s.opacity(0.6))
            .px(px(12.))
            .py(px(6.))
            .font_family(MONO)
            .text_size(px(SIZE))
            .line_height(px(LINE))
            .on_key_down(cx.listener(Self::key))
            .on_scroll(cx.listener(move |this, event, window, cx| this.wheel(at, event, window, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.at = at;
                    this.focus_shell(window, cx);
                    cx.notify();
                }),
            )
            .child(Passage::new(("screen-text", at), body))
            .into_any_element()
    }

    pub(super) fn pane(&mut self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        self.fit(self.here.read(cx).prefs.panel, window);
        let bar = self.shell_tabs(cx);
        let mut views = Vec::new();
        for (at, shell) in self.shells.iter().enumerate() {
            views.push(self.shell_view(at, shell, window, cx));
        }
        div().flex().flex_col().size_full().child(bar).children(views)
    }
}
