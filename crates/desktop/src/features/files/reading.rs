use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Entity, ScrollStrategy, SharedString, UniformListScrollHandle, Window, div, px,
    uniform_list,
};
use shed_ui_core::face::{Face, is_text};
use shed_ui_core::fmt::is_prose;
use shed_ui_core::highlight::language;
use shed_ui_core::markdown::{self, Block};
use shed_ui_kit::{Field, Icon, Kind, MONO, Passage, Theme, button, icon_button, segment, tip};

use super::Files;
use super::peek::Peek;
use super::writing::Spot;
use crate::base::text::{code_words, copy_button, message};

pub(super) struct Reading {
    pub(super) place: String,
    pub(super) path: String,
    pub(super) text: String,
    pub(super) lines: Rc<Vec<String>>,
    pub(super) prose: Option<Rc<Vec<Block>>>,
    pub(super) editor: Option<Entity<Field>>,
    pub(super) peek: Option<Entity<Peek>>,
    pub(super) theirs: Option<String>,
    line: Option<usize>,
    scroll: UniformListScrollHandle,
}

impl Reading {
    pub(super) fn new(place: String, path: String, text: String, line: Option<u32>) -> Self {
        let lines = text.lines().map(|l| l.replace('\t', "    ")).collect();
        let prose = (line.is_none() && is_prose(&path)).then(|| Rc::new(markdown::parse(&text)));
        let line = line.and_then(|l| usize::try_from(l).ok()?.checked_sub(1));
        let mut this = Self {
            place,
            path,
            text,
            lines: Rc::new(lines),
            prose,
            editor: None,
            peek: None,
            theirs: None,
            line,
            scroll: UniformListScrollHandle::new(),
        };
        if let Some(line) = line {
            this.show(line);
        }
        this
    }

    pub(super) fn show(&mut self, line: usize) {
        self.line = Some(line);
        self.scroll.scroll_to_item(line, ScrollStrategy::Center);
    }

    pub(super) fn is(&self, key: &Spot) -> bool {
        (&self.place, &self.path) == (&key.0, &key.1)
    }

    pub(super) fn dirty(&self, cx: &gpui::App) -> bool {
        self.editor.as_ref().is_some_and(|e| e.read(cx).text() != self.text)
    }
}

impl Files {
    pub(super) fn preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = self.folder(cx).unwrap_or_default();
        let Some(file) = self.file.as_mut().filter(|f| f.editor.is_none()) else {
            return;
        };
        if matches!(Face::of(&file.path), Face::Prose | Face::Code) {
            return;
        }
        let (here, path) = (self.here.clone(), folder.join(&file.path));
        file.peek = Some(cx.new(|cx| Peek::new(here, path, &folder, window, cx)));
        cx.notify();
    }

    fn turn_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = &mut self.file else { return };
        if is_prose(&file.path) {
            let shown = file.prose.is_some();
            file.prose = (!shown).then(|| Rc::new(markdown::parse(&file.text)));
        } else if file.peek.take().is_none() {
            self.preview(window, cx);
        }
        cx.notify();
    }

    fn file_tools(file: &Reading, cx: &Context<Self>) -> Vec<AnyElement> {
        let t = Theme::of(cx);
        if file.editor.is_some() {
            let state = match (&file.theirs, file.dirty(cx)) {
                (Some(_), _) => "Not saved",
                (None, true) => "Saving",
                (None, false) => "Saved",
            };
            let done = button("done-editing", "Done", Kind::Outline, cx)
                .on_click(cx.listener(|this, _, window, cx| this.done_editing(window, cx)));
            let state = div().text_size(px(12.)).text_color(t.faint).child(state);
            return vec![state.into_any_element(), done.into_any_element()];
        }
        if !is_text(&file.path) {
            return Vec::new();
        }
        let mut out = Vec::new();
        if Face::of(&file.path) != Face::Code {
            let shown = file.prose.is_some() || file.peek.is_some();
            let preview = segment("prose", "Preview", shown, cx)
                .on_click(cx.listener(|this, _, window, cx| this.turn_over(window, cx)));
            out.push(preview.into_any_element());
        }
        let find = icon_button("seek-file", Icon::Search, "Find in the file (⌥⌘F)", cx)
            .on_click(cx.listener(|this, _, window, cx| this.seek_word(window, cx)));
        let edit = icon_button("edit-file", Icon::Edit, "Edit", cx)
            .on_click(cx.listener(|this, _, window, cx| this.edit_file(window, cx)));
        out.extend([find.into_any_element(), edit.into_any_element()]);
        out
    }

    pub(super) fn file_bar(file: &Reading, cx: &Context<Self>) -> gpui::Div {
        let t = Theme::of(cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .h(px(38.))
            .child(
                icon_button("up", Icon::Back, "All files", cx).on_click(cx.listener(|this, _, window, cx| {
                    this.save(window, cx);
                    this.close_file(cx);
                })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(t.muted)
                    .child(file.path.clone()),
            )
            .children(Self::file_tools(file, cx))
            .child(
                icon_button("file-large", Icon::Window, "Show it over the thread", cx).on_click(cx.listener(
                    |this, _, window, cx| {
                        let file = this.file.as_ref().map(|f| f.path.clone());
                        let path = this.folder(cx).zip(file).map(|(folder, file)| folder.join(file));
                        if let Some(path) = path.filter(|p| p.is_file()) {
                            this.save(window, cx);
                            Peek::large(&this.here.clone(), path, None, window, cx);
                        }
                    },
                )),
            )
            .child(copy_button("copy-path", file.path.clone(), cx))
    }

    pub(super) fn file_body(&self, file: &Reading, cx: &Context<Self>) -> AnyElement {
        if let Some(editor) = &file.editor {
            return div()
                .flex_1()
                .min_h_0()
                .px(px(14.))
                .py(px(6.))
                .font_family(MONO)
                .text_size(px(12.))
                .line_height(px(19.))
                .child(editor.clone())
                .into_any_element();
        }
        if let Some(peek) = &file.peek {
            return div().flex_1().min_h_0().child(peek.clone()).into_any_element();
        }
        match &file.prose {
            Some(blocks) => {
                let prose = div()
                    .id(SharedString::from(format!("prose-{}", file.path)))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(20.))
                    .py(px(12.))
                    .child(message("prose", blocks, cx));
                Passage::new("prose-text", prose).into_any_element()
            }
            None => self.lines(file, cx),
        }
    }

    fn lines(&self, file: &Reading, cx: &Context<Self>) -> AnyElement {
        let kind = language(&file.path).to_owned();
        let (lines, marked, picked) = (Rc::clone(&file.lines), file.line, self.picked);
        let line = move |i: usize, text: &str, cx: &mut Context<Self>| {
            let t = Theme::of(cx);
            let chosen = picked.is_some_and(|(a, b)| (a.min(b)..=a.max(b)).contains(&i));
            let number = div()
                .id(("line", i))
                .flex_none()
                .w(px(46.))
                .pr(px(12.))
                .text_right()
                .text_color(t.faint)
                .cursor_pointer()
                .hover(move |s| s.text_color(t.fg).bg(t.hover))
                .tooltip(tip("Write about this line"))
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    this.pick_line(i, event.modifiers().shift, window, cx);
                }))
                .child((i + 1).to_string());
            let words = code_words(format!("line-{i}"), &kind, text, cx);
            div()
                .flex()
                .w_full()
                .h(px(19.))
                .when(marked == Some(i), |s| s.bg(t.active))
                .when(chosen, |s| s.bg(t.selection))
                .child(number)
                .child(div().whitespace_nowrap().child(words))
        };
        let count = lines.len();
        let shown = cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
            let first = range.start;
            let shown = lines.get(range).unwrap_or_default().iter().enumerate();
            shown.map(|(i, text)| line(first + i, text, cx)).collect()
        });
        let list = uniform_list("file-lines", count, shown)
            .track_scroll(&file.scroll)
            .flex_1()
            .min_h_0()
            .font_family(MONO)
            .text_size(px(12.))
            .line_height(px(19.));
        Passage::new("file-text", list).into_any_element()
    }
}
