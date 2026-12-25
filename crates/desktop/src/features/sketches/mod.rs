mod applet;
mod card;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, ListState, MouseButton, MouseMoveEvent, ScrollEvent, Task, Window, canvas,
    div, px,
};
use shed_ui_core::applet::{look, page};
use shed_ui_core::sketch::{HIGH, document};
use shed_ui_kit::Theme;
use shed_ui_web::Sheet;

use crate::base::feature::Feature;
use crate::base::here::{Here, News};
use crate::base::part::{Asks, Drawn, Part, Slot, open};
use crate::base::uploads::kept;
use applet::Question;
use card::card;

const LOOKS: Duration = Duration::from_millis(400);
const HEARS: Duration = Duration::from_millis(120);
const UNSEEN: Duration = Duration::from_secs(2);
const HELD: usize = 4;
const FIRST: f32 = 240.;
const TALLEST: f32 = 2_400.;

pub(crate) const FEATURE: Feature = Feature::new(open::<Sketches>);

enum Paper {
    Coming,
    Here(Sheet, String),
    Gone,
}

struct Page {
    drawn: Drawn,
    paper: Paper,
    asks: Vec<Question>,
    high: f32,
    dark: bool,
    seen: Instant,
    _work: Task<()>,
}

/// The pages of agents and their servers, shown in the thread.
pub struct Sketches {
    here: Entity<Here>,
    pages: BTreeMap<u64, Page>,
    highs: BTreeMap<u64, f32>,
    live: Option<u64>,
    whole: Option<u64>,
}

impl Asks for Sketches {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Sketches {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self {
            here,
            pages: BTreeMap::new(),
            highs: BTreeMap::new(),
            live: None,
            whole: None,
        }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Drawn(..))
    }

    fn slot(&mut self, slot: &Slot, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Slot::Drawn(id, drawn, list) = slot else {
            return None;
        };
        let body = list.as_ref().map(|list| self.body(*id, drawn, list, window, cx));
        let large = body.is_some().then(|| Self::larger(*id, cx));
        Some(card(*id, drawn, large, body, cx).into_any_element())
    }

    fn hear(&mut self, news: &News, _: &mut Window, _: &mut Context<Self>) {
        if matches!(news, News::Leaving) {
            self.pages.clear();
            self.highs.clear();
            self.live = None;
        }
    }
}

fn document_of(drawn: &Drawn, text: &str, dark: bool) -> Option<String> {
    match drawn {
        Drawn::Sketch(_) => Some(document(text, dark)),
        Drawn::Applet(_) => page(text, dark, false),
    }
}

impl Drawn {
    fn file(&self) -> &str {
        match self {
            Self::Sketch(sketch) => &sketch.file,
            Self::Applet(applet) => &applet.file,
        }
    }

    fn title(&self) -> &str {
        match self {
            Self::Sketch(sketch) => &sketch.title,
            Self::Applet(applet) => &applet.title,
        }
    }
}

impl Sketches {
    fn body(&mut self, id: u64, drawn: &Drawn, list: &ListState, window: &Window, cx: &mut Context<Self>) -> Div {
        let t = Theme::of(cx);
        let high = self.highs.get(&id).copied().unwrap_or(FIRST);
        let asking = self.question(id, cx).filter(|_| self.whole != Some(id));
        let page = self.pages.entry(id).or_insert_with(|| Page {
            drawn: drawn.clone(),
            paper: Paper::Coming,
            asks: Vec::new(),
            high,
            dark: t.dark,
            seen: Instant::now(),
            _work: Self::load(id, drawn.file().to_owned(), window, cx),
        });
        page.seen = Instant::now();
        let place = div().relative().w_full().h(px(page.high)).bg(t.bg);
        let say = |text: &'static str| {
            div()
                .px(px(12.))
                .pt(px(10.))
                .text_size(px(12.))
                .text_color(t.muted)
                .child(text)
        };
        match &page.paper {
            Paper::Coming => place,
            Paper::Gone => say("This page is no longer on this computer"),
            Paper::Here(sheet, html) => {
                if page.dark != t.dark {
                    page.dark = t.dark;
                    sheet.element().set_background(t.bg, cx);
                    match drawn {
                        Drawn::Sketch(_) => sheet.show(&document(html, t.dark)),
                        Drawn::Applet(_) => sheet.run(&look(t.dark), |_| ()),
                    }
                }
                if self.whole == Some(id) {
                    return say("Shown in full size");
                }
                let over = if self.live == Some(id) {
                    Self::leave(id, cx).into_any_element()
                } else {
                    Self::cover(id, list.clone(), cx).into_any_element()
                };
                div()
                    .flex()
                    .flex_col()
                    .child(place.child(sheet.element()).child(over))
                    .children(asking)
            }
        }
    }

    fn cover(id: u64, list: ListState, cx: &Context<Self>) -> impl IntoElement + use<> {
        div()
            .id(("sketch", id))
            .absolute()
            .inset_0()
            .cursor_pointer()
            .block_mouse_except_scroll()
            .on_scroll(move |event: &ScrollEvent, window, _| {
                list.scroll_by(-event.delta.pixel_delta(window.line_height()).y);
                window.refresh();
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.live = Some(id);
                    cx.stop_propagation();
                    window.refresh();
                }),
            )
    }

    fn leave(id: u64, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, _, window, cx| {
                    if bounds.contains(&event.position) {
                        return;
                    }
                    let left = this.update(cx, |this, cx| {
                        this.follow(id, cx);
                        this.live = this.live.filter(|live| *live != id);
                    });
                    if left.is_ok() {
                        window.refresh();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    fn load(id: u64, file: String, window: &Window, cx: &Context<Self>) -> Task<()> {
        let read = cx
            .background_executor()
            .spawn(async move { std::fs::read_to_string(kept(&file)?).ok() });
        cx.spawn_in(window, async move |this, cx| {
            let html = read.await;
            let mut on = this
                .update_in(cx, |this, window, cx| this.put(id, html, window, cx))
                .unwrap_or_default();
            while on {
                let pause = this.update(cx, |this, _| this.pause(id)).unwrap_or(LOOKS);
                cx.background_executor().timer(pause).await;
                on = this
                    .update_in(cx, |this, window, cx| this.look(id, window, cx))
                    .unwrap_or_default();
            }
        })
    }

    fn put(&mut self, id: u64, html: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.let_go();
        let t = Theme::of(cx);
        let Some(page) = self.pages.get_mut(&id) else {
            return false;
        };
        let made = html.and_then(|html| {
            let whole = document_of(&page.drawn, &html, t.dark)?;
            Some((Sheet::new(&whole, window, cx)?, html))
        });
        page.dark = t.dark;
        page.paper = made.map_or(Paper::Gone, |(sheet, html)| {
            sheet.element().set_background(t.bg, cx);
            Paper::Here(sheet, html)
        });
        window.refresh();
        matches!(page.paper, Paper::Here(..))
    }

    fn pause(&self, id: u64) -> Duration {
        match self.pages.get(&id).map(|p| &p.drawn) {
            Some(Drawn::Applet(_)) => HEARS,
            _ => LOOKS,
        }
    }

    fn let_go(&mut self) {
        let mut old: Vec<_> = self
            .pages
            .iter()
            .filter(|(id, p)| matches!(p.paper, Paper::Here(..)) && self.whole != Some(**id))
            .map(|(id, p)| (p.seen, *id))
            .collect();
        old.sort_unstable();
        let many = (old.len() + 1).saturating_sub(HELD);
        for (seen, id) in old.into_iter().take(many) {
            if seen.elapsed() > UNSEEN {
                self.pages.remove(&id);
            }
        }
    }

    fn look(&mut self, id: u64, window: &Window, cx: &mut Context<Self>) -> bool {
        self.follow(id, cx);
        let Some(sheet) = self.sheet(id) else { return false };
        if matches!(self.pages.get(&id).map(|p| &p.drawn), Some(Drawn::Applet(_))) {
            self.listen(id, window, cx);
            return true;
        }
        let (this, mut cx) = (cx.weak_entity(), window.to_async(cx));
        sheet.run(HIGH, move |high| {
            let high = high.ok().and_then(|h| h.parse::<f32>().ok()).filter(|h| *h > 0.);
            if let Some(high) = high {
                this.update_in(&mut cx, |this, window, _| this.grow(id, high.min(TALLEST), window))
                    .ok();
            }
        });
        true
    }

    fn grow(&mut self, id: u64, high: f32, window: &mut Window) {
        self.highs.insert(id, high);
        if let Some(page) = self.pages.get_mut(&id).filter(|p| (p.high - high).abs() > 0.5) {
            page.high = high;
            window.refresh();
        }
    }

    fn follow(&self, id: u64, cx: &App) {
        let Some(sheet) = self.sheet(id) else { return };
        if let Some(link) = sheet.pressed().filter(|_| self.live == Some(id)) {
            cx.open_url(&link);
        }
    }
}
