use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Hsla, SharedString, Styled, div, px};
use shed_ui_core::tex::{self, Math, Sign};
use shed_ui_kit::Theme;

use crate::base::text::copy_button;

const FACE: &str = "STIX Two Text";
const LINE: f32 = 1.3;
const SMALL: f32 = 0.7;

#[derive(Clone, Copy)]
struct Pen {
    size: f32,
    ink: Hsla,
    tight: bool,
}

fn high(items: &[Math]) -> f32 {
    f32::from(u16::try_from(tex::most(items)).unwrap_or(u16::MAX))
}

impl Pen {
    const fn smaller(self) -> Self {
        let size = (self.size * SMALL).max(9.);
        Self {
            size,
            tight: true,
            ..self
        }
    }

    fn sign(self, text: &str, tall: f32) -> Div {
        div()
            .flex_none()
            .text_size(px(self.size * tall))
            .line_height(px(self.size * tall * LINE))
            .child(text.to_owned())
    }

    fn symbol(self, text: &str, sign: Sign) -> Div {
        let room = |em: f32| px(self.size * em);
        match sign {
            Sign::Letter => self.sign(text, 1.).italic(),
            Sign::Plain | Sign::Under => self.sign(text, 1.),
            Sign::Name => self.sign(text, 1.).mr(room(0.17)),
            Sign::Between if self.tight => self.sign(text, 1.),
            Sign::Between => self.sign(text, 1.).mx(room(0.24)),
            Sign::Comma => self.sign(text, 1.).mr(room(0.2)),
            Sign::Large => self.sign(text, 1.6).mx(room(0.08)),
        }
    }

    fn row(self, items: &[Math]) -> Div {
        let row = div().flex().flex_none().items_center();
        row.children(items.iter().map(|m| self.part(m)))
    }

    fn fraction(self, over: &[Math], under: &[Math], bar: bool) -> Div {
        let line = div().w_full().h(px(1.)).when(bar, |s| s.bg(self.ink));
        let stack = div().flex().flex_none().flex_col().items_center();
        let stack = stack.mx(px(self.size * 0.12)).child(self.row(over).px(px(3.)));
        stack.child(line).child(self.row(under).px(px(3.)))
    }

    fn root(self, index: &[Math], body: &[Math]) -> Div {
        let tall = high(body);
        let inner = self.row(body).pt(px(1.)).px(px(2.));
        let inner = inner.border_t_1().border_color(self.ink);
        let small = self.smaller().smaller().row(index);
        let small = small.mb(px(self.size * tall * 0.6)).mr(px(self.size * -0.25));
        let row = div().flex().flex_none().items_center();
        row.children((!index.is_empty()).then_some(small))
            .child(self.sign("√", tall * 1.2).relative().top(px(self.size * tall * -0.03)))
            .child(inner)
    }

    fn script(self, base: &[Math], up: &[Math], under: &[Math]) -> Div {
        let small = self.smaller();
        let away = self.size * high(base).mul_add(LINE, -0.45);
        let marks = div().flex().flex_none().flex_col().ml(px(1.));
        let marks = match (up.is_empty(), under.is_empty()) {
            (false, true) => marks.child(small.row(up)).pb(px(away)),
            (true, _) => marks.child(small.row(under)).pt(px(away)),
            (false, false) => {
                let gap = away.mul_add(1., -(small.size * LINE)).max(0.);
                marks.gap(px(gap)).child(small.row(up)).child(small.row(under))
            }
        };
        self.row(base).child(marks)
    }

    fn stack(self, base: &[Math], over: &[Math], under: &[Math]) -> Div {
        let small = self.smaller();
        let limit = |items: &[Math]| small.row(items).justify_center().min_h(px(small.size * LINE));
        let both = !over.is_empty() || !under.is_empty();
        let stack = div().flex().flex_none().flex_col().items_center().mx(px(2.));
        let stack = stack.children(both.then(|| limit(over)));
        stack.child(self.row(base)).children(both.then(|| limit(under)))
    }

    fn accent(self, mark: &str, body: &[Math]) -> Div {
        let mark = self.sign(mark, 1.).absolute().left_0().right_0().text_center();
        let mark = mark.top(px(self.size * -0.2));
        self.row(body).relative().child(mark)
    }

    fn fence(self, open: &str, body: &[Math], close: &str) -> Div {
        let tall = high(body);
        let tall = if tall > 1. { tall * 1.15 } else { tall };
        let side = |text: &str| (!text.is_empty()).then(|| self.sign(text, tall));
        let row = div().flex().flex_none().items_center().children(side(open));
        row.child(self.row(body)).children(side(close))
    }

    fn grid(self, rows: &[Vec<Vec<Math>>], equations: bool) -> Div {
        let wide = rows.iter().map(Vec::len).max().unwrap_or_default();
        let columns = (0..wide).map(|at| {
            let column = div().flex().flex_none().flex_col().gap(px(self.size * 0.3));
            column.children(rows.iter().map(|cells| {
                let cell = cells.get(at).map_or(&[][..], Vec::as_slice);
                let tall = cells.iter().map(|c| high(c)).fold(1., f32::max);
                let row = self.row(cell).h(px(self.size * tall * LINE));
                match (equations, at % 2) {
                    (true, 0) => row.justify_end(),
                    (true, _) => row,
                    (false, _) => row.justify_center(),
                }
            }))
        });
        let gap = if equations { 0.1 } else { 0.9 };
        div().flex().flex_none().gap(px(self.size * gap)).children(columns)
    }

    fn part(self, part: &Math) -> Div {
        match part {
            Math::Symbol { text, sign } => self.symbol(text, *sign),
            Math::Space { width } => div().flex_none().w(px(self.size * f32::from(*width) / 18.)),
            Math::Row { items } => self.row(items),
            Math::Fraction { over, under, bar } => self.fraction(over, under, *bar),
            Math::Root { index, body } => self.root(index, body),
            Math::Script { base, up, under } => self.script(base, up, under),
            Math::Stack { base, over, under } => self.stack(base, over, under),
            Math::Accent { mark, body } => self.accent(mark, body),
            Math::Fence { open, body, close } => self.fence(open, body, close),
            Math::Grid { rows, equations } => self.grid(rows, *equations),
        }
    }
}

pub(super) fn formula(id: &str, tex: &str, cx: &App) -> AnyElement {
    let t = Theme::of(cx);
    let pen = Pen {
        size: 18.,
        ink: t.fg,
        tight: false,
    };
    let copy = copy_button(format!("{id}-copy"), tex.to_owned(), cx);
    let shown = div()
        .id(SharedString::from(format!("{id}-formula")))
        .flex_1()
        .min_w_0()
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .py(px(6.))
        .font_family(FACE)
        .whitespace_nowrap();
    let group = SharedString::from(format!("{id}-group"));
    div()
        .group(group.clone())
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .child(
            shown.child(
                div()
                    .flex()
                    .min_w_full()
                    .justify_center()
                    .child(pen.row(&tex::read(tex))),
            ),
        )
        .child(copy.invisible().group_hover(group, Styled::visible))
        .into_any_element()
}
