use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, ScrollStrategy, Task, UniformListScrollHandle, Window, div, img, px, uniform_list,
};
use shed_ui_core::face::{Face, cells};
use shed_ui_core::fmt::upload_name;
use shed_ui_core::highlight::language;
use shed_ui_core::markdown::{self, Block};
use shed_ui_kit::{Icon, Kind, MONO, Passage, Theme, button, dots, icon_button};
use shed_ui_web::{Paper, Sheet};

use super::pack::{Taken, names};
use super::table::Table;
use crate::base::here::{Here, Wish};
use crate::base::part::{Asks, cover};
use crate::base::text::{code_words, copy_button, message};

const LOOKS: Duration = Duration::from_millis(300);
const MOST: u64 = 16 << 20;

enum Body {
    Coming,
    Gone(String),
    Picture,
    Prose(Vec<Block>),
    Table(Table),
    Page(Sheet),
    Paper(Paper),
    Pack(Rc<Vec<String>>),
    Lines(Rc<Vec<String>>),
}

enum Loaded {
    Prose(Vec<Block>),
    Table(Vec<Vec<String>>),
    Pack(Vec<String>),
    Lines(Vec<String>),
}

pub(super) struct Peek {
    here: Entity<Here>,
    path: PathBuf,
    body: Body,
    framed: bool,
    line: Option<usize>,
    scroll: UniformListScrollHandle,
    taken: Option<Taken>,
    _work: Task<()>,
}

impl Asks for Peek {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

fn text(path: &Path) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MOST {
        return Err("This file is too large to show here".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|_| "This file is not text".into())
}

fn read(path: &Path, face: Face) -> Result<Loaded, String> {
    match face {
        Face::Pack => names(path).map(Loaded::Pack),
        Face::Table => text(path).map(|t| Loaded::Table(cells(&path.display().to_string(), &t))),
        Face::Prose => text(path).map(|t| Loaded::Prose(markdown::parse(&t))),
        _ => text(path).map(|t| Loaded::Lines(t.lines().map(|l| l.replace('\t', "    ")).collect())),
    }
}

fn wide(window: &Window) -> f32 {
    (f32::from(window.viewport_size().width) - 96.).min(1_100.)
}

impl Peek {
    pub(super) fn new(
        here: Entity<Here>,
        path: PathBuf,
        within: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let face = Face::of(&path.display().to_string());
        let gone = || Body::Gone("This file cannot be shown here".into());
        let (body, work) = match face {
            _ if !path.is_file() => (Body::Gone("This file is no longer there".into()), Task::ready(())),
            Face::Picture => (Body::Picture, Task::ready(())),
            Face::Paper => (
                Paper::new(&path, window, cx).map_or_else(gone, Body::Paper),
                Task::ready(()),
            ),
            Face::Page => {
                let sheet = Sheet::open(&path, within, window, cx);
                (sheet.map_or_else(gone, Body::Page), Self::follow(cx))
            }
            _ => (Body::Coming, Self::load(path.clone(), face, cx)),
        };
        Self {
            here,
            path,
            body,
            framed: false,
            line: None,
            scroll: UniformListScrollHandle::new(),
            taken: None,
            _work: work,
        }
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn taken(here: &Entity<Here>, taken: Taken, window: &mut Window, cx: &mut Context<Self>) {
        let path = taken.file.clone();
        let view = cx.new(|cx| {
            let mut peek = Self::new(here.clone(), path.clone(), &path, window, cx);
            (peek.framed, peek.taken) = (true, Some(taken));
            peek
        });
        cover(here, wide(window), &view, None, cx);
    }

    pub(super) fn large<T: 'static>(
        here: &Entity<Here>,
        path: PathBuf,
        line: Option<u32>,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        let within = path.clone();
        let view = cx.new(|cx| {
            let mut peek = Self::new(here.clone(), path, &within, window, cx);
            peek.framed = true;
            peek.line = line.and_then(|l| usize::try_from(l).ok()?.checked_sub(1));
            if let Some(line) = peek.line {
                peek.scroll.scroll_to_item(line, ScrollStrategy::Center);
            }
            peek
        });
        cover(here, wide(window), &view, None, cx);
    }

    fn load(path: PathBuf, face: Face, cx: &Context<Self>) -> Task<()> {
        let work = cx.background_executor().spawn(async move { read(&path, face) });
        cx.spawn(async move |this, cx| {
            let body = match work.await {
                Ok(Loaded::Prose(blocks)) => Body::Prose(blocks),
                Ok(Loaded::Table(cells)) => Body::Table(Table::new(cells)),
                Ok(Loaded::Pack(names)) => Body::Pack(Rc::new(names)),
                Ok(Loaded::Lines(lines)) => Body::Lines(Rc::new(lines)),
                Err(why) => Body::Gone(why),
            };
            this.update(cx, |this, cx| {
                this.body = body;
                cx.notify();
            })
            .ok();
        })
    }

    fn follow(cx: &Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOKS).await;
                let looked = this.update(cx, |this, cx| {
                    if let Body::Page(sheet) = &this.body
                        && let Some(link) = sheet.pressed()
                    {
                        cx.open_url(&link);
                    }
                });
                if looked.is_err() {
                    return;
                }
            }
        })
    }
}

impl Peek {
    fn lines(&self, lines: &Rc<Vec<String>>, cx: &Context<Self>) -> AnyElement {
        let kind = language(&self.path.display().to_string()).to_owned();
        let (lines, marked) = (Rc::clone(lines), self.line);
        let count = lines.len();
        let shown = cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
            let t = Theme::of(cx);
            let from = range.start;
            let shown = lines.get(range).unwrap_or_default().iter().enumerate();
            shown
                .map(|(i, text)| {
                    let at = from + i;
                    let number = div()
                        .flex_none()
                        .w(px(46.))
                        .pr(px(12.))
                        .text_right()
                        .text_color(t.faint);
                    div()
                        .flex()
                        .w_full()
                        .h(px(19.))
                        .when(marked == Some(at), |s| s.bg(t.active))
                        .child(number.child((at + 1).to_string()))
                        .child(code_words(format!("peek-{at}"), &kind, text, cx))
                })
                .collect()
        });
        let list = uniform_list("peek-lines", count, shown)
            .track_scroll(&self.scroll)
            .size_full()
            .font_family(MONO)
            .text_size(px(12.))
            .line_height(px(19.));
        Passage::new("peek-text", list).into_any_element()
    }

    fn body(&self, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let middle = || div().size_full().flex().items_center().justify_center().p(px(16.));
        match &self.body {
            Body::Coming => middle().child(dots("peek-load", t.faint, cx)).into_any_element(),
            Body::Gone(why) => middle().text_color(t.muted).child(why.clone()).into_any_element(),
            Body::Picture => middle()
                .child(img(self.path.clone()).max_w_full().max_h_full())
                .into_any_element(),
            Body::Prose(blocks) => {
                let prose = div().id("peek-prose").size_full().overflow_y_scroll();
                let prose = prose.px(px(20.)).py(px(12.)).child(message("peek", blocks, cx));
                Passage::new("peek-words", prose).into_any_element()
            }
            Body::Table(table) => table.view(cx),
            Body::Page(sheet) => div()
                .size_full()
                .bg(gpui::white())
                .child(sheet.element())
                .into_any_element(),
            Body::Paper(paper) => div().size_full().child(paper.element()).into_any_element(),
            Body::Pack(names) => Self::packed(names, cx),
            Body::Lines(lines) => self.lines(lines, cx),
        }
    }

    fn head(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let whole = self.path.display().to_string();
        let (open, find) = (self.path.clone(), self.path.clone());
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .px(px(14.))
            .py(px(8.))
            .border_b_1()
            .border_color(t.border)
            .children(self.taken.as_ref().map(|taken| {
                let pack = taken.pack.clone();
                icon_button("peek-back", Icon::Back, "Back to the archive", cx).on_click(cx.listener(
                    move |this, _, window, cx| Self::large(&this.here.clone(), pack.clone(), None, window, cx),
                ))
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(upload_name(&whole).to_owned()),
            )
            .child(
                button("peek-find", "Show in Finder", Kind::Ghost, cx).on_click(move |_, _, cx| cx.reveal_path(&find)),
            )
            .child(
                button("peek-open", "Open in its app", Kind::Ghost, cx)
                    .on_click(move |_, _, cx| cx.open_with_system(&open)),
            )
            .child(copy_button("peek-path", whole, cx))
            .child(
                icon_button("peek-shut", Icon::Close, "Close", cx)
                    .on_click(cx.listener(|this, _, _, cx| this.wish(Wish::Dismiss, cx))),
            )
    }
}

impl Render for Peek {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.framed {
            return div().size_full().child(self.body(cx));
        }
        let room = window.viewport_size().height - px(230.);
        let body = div().relative().w_full().h(room).child(self.body(cx));
        div().flex().flex_col().child(self.head(cx)).child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cannot_be_read_says_why() {
        assert!(read(Path::new("/nowhere/a.txt"), Face::Code).is_err());
        assert!(read(Path::new("/nowhere/a.zip"), Face::Pack).is_err());
    }
}
