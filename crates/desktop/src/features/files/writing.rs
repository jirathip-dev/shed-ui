use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Focusable as _, Window, div, px};
use shed_ui_core::{FilesCall, Reply};
use shed_ui_kit::{Field, FieldEvent, Kind, Theme, button};

use super::Files;
use super::reading::Reading;
use crate::base::here::Wish;
use crate::base::part::Asks as _;

const PAUSE: Duration = Duration::from_millis(800);

#[derive(Clone)]
pub(super) struct Unsaved {
    was: String,
    mine: String,
    sending: bool,
}

pub(super) type Spot = (String, String);

impl Files {
    pub(super) fn edit_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.file.as_ref().map(|f| f.text.clone()) else {
            return;
        };
        self.edit_text(text, window, cx);
    }

    fn edit_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let tall = window.viewport_size().height - px(120.);
        let Some(file) = &mut self.file else { return };
        let field = cx.new(|cx| {
            let mut field = Field::new("", cx).many(tall);
            field.indents = true;
            field.set(text, cx);
            field
        });
        cx.subscribe_in(&field, window, |this, field, event, window, cx| match event {
            FieldEvent::Submit => {
                let at = field.read(cx).cursor();
                field.update(cx, |f, cx| {
                    let line = f
                        .text()
                        .get(..at)
                        .and_then(|t| t.rsplit('\n').next())
                        .unwrap_or_default();
                    let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
                    f.replace(at..at, &format!("\n{indent}"), cx);
                });
            }
            FieldEvent::Changed => {
                this.save_later(window, cx);
                cx.notify();
            }
            _ => {}
        })
        .detach();
        let handle = field.focus_handle(cx);
        file.editor = Some(field);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(super) fn done_editing(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.file.as_ref().is_some_and(|f| f.theirs.is_some()) {
            self.notice("Choose which text to keep first", true, cx);
            return;
        }
        self.save(window, cx);
        if let Some(file) = &mut self.file
            && let Some(editor) = &file.editor
        {
            let text = editor.read(cx).text().to_owned();
            *file = Reading::new(file.place.clone(), file.path.clone(), text, None);
        }
        cx.notify();
    }

    fn save_later(&mut self, window: &Window, cx: &Context<Self>) {
        self.later = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            this.update_in(cx, |this, window, cx| this.save(window, cx)).ok();
        }));
    }

    pub(super) fn save(&mut self, window: &Window, cx: &Context<Self>) {
        let Some(file) = &self.file else { return };
        let Some(mine) = file.editor.as_ref().map(|e| e.read(cx).text().to_owned()) else {
            return;
        };
        let key = (file.place.clone(), file.path.clone());
        if let Some(kept) = self.kept.get_mut(&key).filter(|k| k.sending || file.theirs.is_some()) {
            kept.mine = mine;
        } else if mine != file.text {
            let was = file.text.clone();
            let sending = true;
            self.kept.insert(key.clone(), Unsaved { was, mine, sending });
            self.send(key, window, cx);
        }
    }

    fn send(&self, key: Spot, window: &Window, cx: &Context<Self>) {
        let Some(kept) = self.kept.get(&key) else { return };
        let (failed, text) = (key.clone(), kept.mine.clone());
        let save = FilesCall::Save {
            thread: key.0.clone(),
            path: key.1.clone(),
            was: kept.was.clone(),
            text: text.clone(),
        };
        self.ask_or(
            save,
            window,
            cx,
            move |this, _, window, cx| this.saved(key, text, window, cx),
            move |this, why, window, cx| this.not_saved(failed, why, window, cx),
        );
    }

    fn saved(&mut self, key: Spot, text: String, window: &Window, cx: &mut Context<Self>) {
        if let Some(file) = self.file.as_mut().filter(|f| f.is(&key) && f.editor.is_some()) {
            file.text.clone_from(&text);
        }
        if self.kept.get(&key).is_some_and(|k| k.mine == text) {
            self.kept.remove(&key);
        } else if let Some(kept) = self.kept.get_mut(&key) {
            kept.was = text;
            self.send(key, window, cx);
        }
        self.wish(Wish::Git, cx);
    }

    fn not_saved(&mut self, key: Spot, why: String, window: &Window, cx: &mut Context<Self>) {
        if let Some(kept) = self.kept.get_mut(&key) {
            kept.sending = false;
        }
        let read = FilesCall::Read {
            thread: key.0.clone(),
            path: key.1.clone(),
        };
        self.ask(read, window, cx, move |this, reply, window, cx| {
            let Reply::Text { text } = reply else { return };
            if this.file.as_ref().is_some_and(|f| f.is(&key)) {
                this.compare(text, window, cx);
            }
            if this.file.as_ref().is_none_or(|f| f.theirs.is_none()) {
                this.notice(why, true, cx);
            }
        });
    }

    fn compare(&mut self, theirs: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = &mut self.file else { return };
        let key = (file.place.clone(), file.path.clone());
        let Some(kept) = self.kept.get(&key).cloned() else {
            return;
        };
        if theirs == kept.mine {
            file.text = theirs;
            self.kept.remove(&key);
        } else if theirs == kept.was {
            file.text = theirs;
        } else {
            file.theirs = Some(theirs);
        }
        if self.kept.contains_key(&key) && file.editor.is_none() {
            self.edit_text(kept.mine, window, cx);
        }
        cx.notify();
    }

    pub(super) fn take_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.file.as_ref().map(|f| f.text.clone()) {
            self.compare(text, window, cx);
        }
    }

    fn settle(&mut self, mine: bool, window: &Window, cx: &mut Context<Self>) {
        let Some(file) = &mut self.file else { return };
        let Some(theirs) = file.theirs.take() else { return };
        file.text.clone_from(&theirs);
        if !mine {
            self.kept.remove(&(file.place.clone(), file.path.clone()));
            if let Some(editor) = &file.editor {
                editor.update(cx, |e, cx| e.set(theirs, cx));
            }
        }
        self.save(window, cx);
        cx.notify();
    }

    pub(super) fn clash(file: &Reading, cx: &Context<Self>) -> Option<AnyElement> {
        file.theirs.as_ref()?;
        let t = Theme::of(cx);
        let choice = |id, label, mine| {
            button(id, label, Kind::Outline, cx)
                .on_click(cx.listener(move |this, _, window, cx| this.settle(mine, window, cx)))
        };
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .mx(px(10.))
            .mb(px(8.))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(10.))
            .border_1()
            .border_color(t.border)
            .bg(t.card)
            .text_size(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child("This file changed on disk while you were editing it. Which text should stay?"),
            )
            .child(choice("take-theirs", "The one on disk", false))
            .child(choice("keep-mine", "Mine", true));
        Some(bar.into_any_element())
    }
}
