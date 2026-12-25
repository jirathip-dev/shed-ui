use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{AnyElement, App, SharedString, Window, div, img, px};
use shed_ui_core::fmt;
use shed_ui_kit::{Icon, Theme, icon};

use crate::base::here::{News, Wish};
use crate::base::text::around;

#[derive(IntoElement)]
pub(super) struct Picture {
    pub id: String,
    pub path: String,
    pub name: String,
}

fn within(folder: Option<PathBuf>, path: &str) -> Option<PathBuf> {
    let whole = folder.map_or_else(|| PathBuf::from(path), |f| f.join(path));
    (whole.is_absolute() && whole.is_file()).then_some(whole)
}

impl RenderOnce for Picture {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = Theme::of(cx);
        let folder = around(window, cx).and_then(|here| here.read(cx).folder());
        let name = if self.name.is_empty() {
            fmt::upload_name(&self.path).to_owned()
        } else {
            self.name
        };
        let shown: AnyElement = match within(folder, &self.path) {
            Some(file) => img(file)
                .max_w_full()
                .max_h(px(420.))
                .rounded(px(10.))
                .into_any_element(),
            None => div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(t.muted)
                .child(icon(Icon::File, 13., t.faint))
                .child(name)
                .into_any_element(),
        };
        let path = self.path;
        div()
            .id(SharedString::from(self.id))
            .flex()
            .max_w_full()
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                if let Some(here) = around(window, cx) {
                    let news = News::File(path.clone(), None);
                    here.update(cx, |_, cx| cx.emit(Wish::Tell(news)));
                }
            })
            .child(shown)
    }
}
