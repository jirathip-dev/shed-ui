use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{App, Div, FontWeight, SharedString, Stateful, div, px};
use shed_ui_core::sketch::document;
use shed_ui_kit::{Icon, Theme, icon, icon_button};

use crate::base::part::Drawn;
use crate::base::uploads::kept;

pub(super) fn card(id: u64, drawn: &Drawn, large: Option<Stateful<Div>>, body: Option<Div>, cx: &App) -> Div {
    let t = Theme::of(cx);
    let (sign, title, about) = match drawn {
        Drawn::Sketch(sketch) => (Icon::Image, &sketch.title, None),
        Drawn::Applet(applet) => (Icon::Terminal, &applet.title, Some(applet.server.clone())),
    };
    let whole = body.is_some();
    let out = match drawn {
        Drawn::Applet(_) => large,
        Drawn::Sketch(sketch) => {
            let file = sketch.file.clone();
            let out = icon_button(("sketch-out", id), Icon::Out, "Open in your browser", cx).size(px(24.));
            Some(out.on_click(move |_, _, cx| open_outside(file.clone(), cx)))
        }
    };
    let head = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .py(px(6.))
        .child(icon(sign, 14., t.faint))
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(SharedString::from(title.clone())),
        )
        .children(about.map(|about| div().text_size(px(12.)).text_color(t.muted).child(about)))
        .child(div().flex_1())
        .children(out);
    div()
        .flex()
        .flex_col()
        .my(px(6.))
        .rounded(px(12.))
        .border_1()
        .border_color(t.border)
        .bg(t.card)
        .child(head)
        .children(body.map(|b| b.border_t_1().border_color(t.border)))
        .when(whole, |s| s.pb(px(10.)))
}

fn open_outside(file: String, cx: &mut App) {
    let dark = Theme::of(cx).dark;
    let wrote = cx.background_executor().spawn(async move {
        let html = std::fs::read_to_string(kept(&file)?).ok()?;
        let to: PathBuf = std::env::temp_dir().join(file.replace('/', "-"));
        std::fs::write(&to, document(&html, dark)).ok()?;
        Some(to)
    });
    cx.spawn(async move |cx| {
        if let Some(path) = wrote.await {
            cx.update(|cx| cx.open_with_system(&path));
        }
    })
    .detach();
}
