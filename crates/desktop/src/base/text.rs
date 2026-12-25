use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClipboardItem, Entity, FontStyle, FontWeight, Global, HighlightStyle, Hsla, SharedString,
    StrikethroughStyle, StyledText, UnderlineStyle, WeakEntity, Window, WindowId, div, px,
};
use shed_ui_core::aim;
use shed_ui_core::highlight::{self, Token};
use shed_ui_core::markdown::{self, Block, Span};
use shed_ui_core::mention::{THREAD_LINK, said};
use shed_ui_kit::{Icon, MONO, Theme, Words, icon_button, pointed};

use crate::base::formula::formula;
use crate::base::here::{Here, News, View, Wish};
use crate::base::picture::Picture;

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn token(kind: Token, t: &Theme) -> Option<Hsla> {
    match kind {
        Token::Plain => None,
        Token::Keyword => Some(t.keyword),
        Token::Text => Some(t.string),
        Token::Comment => Some(t.faint),
        Token::Number => Some(t.number),
        Token::Type => Some(t.kind),
    }
}

const APART: &str = "\n\n";

const fn between(row: usize, cell: usize) -> &'static str {
    match (row, cell) {
        (0, 0) => APART,
        (_, 0) => "\n",
        _ => "\t",
    }
}

fn bullet(depth: u8, marker: &str) -> String {
    format!("\n{}{marker} ", "  ".repeat(usize::from(depth)))
}

pub(crate) fn code_words(id: impl Into<SharedString>, language: &str, text: &str, cx: &App) -> Words {
    Words::new(id.into(), code(language, text, cx))
}

/// Code of any number of lines, coloured by its language.
pub fn code(language: &str, text: &str, cx: &App) -> StyledText {
    let t = Theme::of(cx);
    let mut at = 0;
    let mut marks: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for line in text.split('\n') {
        let mut from = at;
        for (kind, piece) in highlight::line(language, line) {
            if let Some(color) = token(kind, &t) {
                marks.push((
                    from..from + piece.len(),
                    HighlightStyle {
                        color: Some(color),
                        ..HighlightStyle::default()
                    },
                ));
            }
            from += piece.len();
        }
        at += line.len() + 1;
    }
    StyledText::new(SharedString::from(text.to_owned())).with_highlights(marks)
}

#[derive(Default)]
struct Around(HashMap<WindowId, WeakEntity<Here>>);

impl Global for Around {}

pub(crate) fn lead(here: &Entity<Here>, window: &Window, cx: &mut App) {
    let around = cx.default_global::<Around>();
    around.0.retain(|_, here| here.upgrade().is_some());
    around.0.insert(window.window_handle().window_id(), here.downgrade());
}

/// The answer a shown piece of text is in, and its place there.
pub fn answer(name: &str) -> Option<(u64, &str)> {
    let (item, place) = name.strip_prefix('m')?.split_once('-')?;
    Some((item.parse().ok()?, place))
}

pub(super) fn around(window: &Window, cx: &App) -> Option<Entity<Here>> {
    let around = cx.try_global::<Around>()?;
    around.0.get(&window.window_handle().window_id())?.upgrade()
}

fn press(id: &str, at: usize, window: &Window, cx: &mut App) {
    if pointed(window.window_handle().window_id(), cx).is_none() {
        return;
    }
    if let Some(here) = around(window, cx) {
        let news = News::Pressed(id.to_owned(), at);
        here.update(cx, |_, cx| cx.emit(Wish::Tell(news)));
    }
}

fn go(link: &str, window: &Window, cx: &mut App) {
    let Some(here) = around(window, cx) else {
        return;
    };
    let news = aim::file(link).map(|spot| News::File(spot.path, spot.line));
    let asks = !window.modifiers().platform && aim::may_be_ours(link);
    if let Some(news) = news.or_else(|| asks.then(|| News::Follow(link.to_owned()))) {
        here.update(cx, |_, cx| cx.emit(Wish::Tell(news)));
        return;
    }
    let Some(id) = link.strip_prefix(THREAD_LINK) else {
        cx.open_url(link);
        return;
    };
    here.update(cx, |here, cx| {
        let known = here.snap.threads.iter().any(|t| t.id == id);
        cx.emit(if known {
            Wish::Show(View::Thread(id.to_owned()))
        } else {
            Wish::Notice("That thread is gone".into(), true)
        });
    });
}

pub(crate) fn safe(link: &str) -> bool {
    link.starts_with("https://") || link.starts_with("http://")
}

fn spans(id: &str, lead: &str, spans: &[Span], cx: &App) -> AnyElement {
    let t = Theme::of(cx);
    let mut text = String::new();
    let (mut marks, mut mono, mut links) = (Vec::new(), Vec::new(), Vec::new());
    for span in spans {
        let range = text.len()..text.len() + span.text.len();
        text.push_str(&span.text);
        let link = aim::of(span);
        let marked = link.as_ref().filter(|_| span.link.is_some());
        let style = HighlightStyle {
            color: marked.map(|_| t.info),
            font_weight: span.bold.then_some(FontWeight::SEMIBOLD),
            font_style: span.italic.then_some(FontStyle::Italic),
            background_color: span.code.then_some(t.active),
            underline: marked.map(|_| UnderlineStyle {
                thickness: px(1.),
                color: Some(t.info),
                wavy: false,
            }),
            strikethrough: span.strike.then_some(StrikethroughStyle {
                thickness: px(1.),
                color: None,
            }),
            ..HighlightStyle::default()
        };
        if style != HighlightStyle::default() {
            marks.push((range.clone(), style));
        }
        if span.code {
            mono.push((range.clone(), SharedString::from(MONO)));
        }
        if let Some(link) = link {
            links.push((range, link));
        }
    }
    let styled = StyledText::new(SharedString::from(text))
        .with_highlights(marks)
        .with_font_family_overrides(mono);
    let (ranges, urls): (Vec<_>, Vec<_>) = links.into_iter().unzip();
    let name = id.to_owned();
    Words::new(SharedString::from(id.to_owned()), styled)
        .lead(lead.to_owned())
        .pressed(move |at, window, cx| press(&name, at, window, cx))
        .links(ranges, move |i, window, cx| {
            if let Some(url) = urls.get(i) {
                go(url, window, cx);
            }
        })
        .into_any_element()
}

pub fn plain(id: impl Into<SharedString>, text: impl Into<SharedString>) -> Words {
    Words::new(id.into(), StyledText::new(text))
}

/// A sent prompt, with its links shown by their names.
pub fn prompt(id: &str, text: &str, cx: &App) -> AnyElement {
    let pieces = said(text).into_iter().map(|s| Span {
        text: s.text,
        link: s.link,
        ..Span::default()
    });
    spans(id, APART, &pieces.collect::<Vec<_>>(), cx)
}

pub(crate) fn copy_button(id: impl Into<SharedString>, text: String, cx: &App) -> gpui::Stateful<gpui::Div> {
    icon_button(id.into(), Icon::Copy, "Copy", cx)
        .size(px(24.))
        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone())))
}

fn code_block(id: &str, language: &str, text: &str, cx: &App) -> AnyElement {
    let t = Theme::of(cx);
    let bar = div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(30.))
        .pl(px(12.))
        .pr(px(4.))
        .text_size(px(11.))
        .text_color(t.faint)
        .child(if language.is_empty() {
            "code".to_owned()
        } else {
            language.to_owned()
        })
        .child(copy_button(format!("{id}-copy"), text.to_owned(), cx));
    div()
        .flex()
        .flex_col()
        .w_full()
        .min_w_0()
        .rounded(px(10.))
        .border_1()
        .border_color(t.border)
        .bg(t.code)
        .child(bar)
        .child(
            div()
                .id(SharedString::from(format!("{id}-code")))
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .px(px(12.))
                .pb(px(10.))
                .font_family(MONO)
                .text_size(px(12.))
                .line_height(px(18.))
                .whitespace_nowrap()
                .child(
                    code_words(
                        SharedString::from(format!("{id}-words")),
                        highlight::language(language),
                        text,
                        cx,
                    )
                    .lead(APART),
                ),
        )
        .into_any_element()
}

fn table(id: &str, head: &[Vec<Span>], rows: &[Vec<Vec<Span>>], cx: &App) -> AnyElement {
    let t = Theme::of(cx);
    let cell = |at: String, lead: &str, content: &[Span], bold: bool| {
        div()
            .flex_1()
            .min_w(px(90.))
            .px(px(10.))
            .py(px(6.))
            .when(bold, |s| s.font_weight(FontWeight::SEMIBOLD))
            .child(spans(&at, lead, content, cx))
    };
    let line = |r: usize, cells: &[Vec<Span>], bold: bool| {
        let cells = cells
            .iter()
            .enumerate()
            .map(|(c, s)| cell(format!("{id}-{r}-{c}"), between(r, c), s, bold));
        div().flex().w_full().children(cells)
    };
    div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(10.))
        .border_1()
        .border_color(t.border)
        .text_size(px(13.))
        .child(line(0, head, true).bg(t.hover))
        .children(
            rows.iter()
                .enumerate()
                .map(|(r, cells)| line(r + 1, cells, false).border_t_1().border_color(t.border)),
        )
        .into_any_element()
}

/// The messages that were parsed, so that drawing them again is cheap.
#[derive(Default)]
pub struct Parsed(HashMap<u64, (usize, Rc<Vec<Block>>)>);

impl Parsed {
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    pub fn blocks(&mut self, id: u64, text: &str) -> Rc<Vec<Block>> {
        if let Some((len, blocks)) = self.0.get(&id)
            && *len == text.len()
        {
            return Rc::clone(blocks);
        }
        let blocks = Rc::new(markdown::parse(text));
        self.0.insert(id, (text.len(), Rc::clone(&blocks)));
        blocks
    }
}

fn item(id: &str, depth: u8, marker: &str, words: &[Span], cx: &App) -> AnyElement {
    let mark = div().flex_none().min_w(px(12.)).text_color(Theme::of(cx).faint);
    let body = div().flex_1().min_w_0();
    div()
        .flex()
        .gap(px(8.))
        .mt(px(-4.))
        .pl(px(18.0f32.mul_add(f32::from(depth), 4.)))
        .child(mark.child(marker.to_owned()))
        .child(body.child(spans(id, &bullet(depth, marker), words, cx)))
        .into_any_element()
}

/// A message's blocks, spaced like a document.
pub fn message(id: &str, blocks: &[Block], cx: &App) -> gpui::Div {
    let t = Theme::of(cx);
    let body = div()
        .flex()
        .flex_col()
        .w_full()
        .min_w_0()
        .gap(px(10.))
        .text_size(px(14.))
        .line_height(px(22.));
    body.children(blocks.iter().enumerate().map(|(i, block)| {
        let at = format!("{id}-{i}");
        match block {
            Block::Heading { level, spans: s } => div()
                .pt(px(4.))
                .text_size(px(match level {
                    1 => 20.,
                    2 => 17.,
                    _ => 15.,
                }))
                .font_weight(FontWeight::SEMIBOLD)
                .child(spans(&at, APART, s, cx))
                .into_any_element(),
            Block::Text { spans: s, quote } => div()
                .min_w_0()
                .when(*quote, |d| {
                    d.pl(px(12.)).border_l_2().border_color(t.input).text_color(t.muted)
                })
                .child(spans(&at, APART, s, cx))
                .into_any_element(),
            Block::Item {
                depth,
                marker,
                spans: s,
            } => item(&at, *depth, marker, s, cx),
            Block::Code { language, text } => code_block(&at, language, text, cx),
            Block::Table { head, rows } => table(&at, head, rows, cx),
            Block::Formula { tex } => formula(&at, tex, cx),
            Block::Picture { path, name } => Picture {
                id: at,
                path: path.clone(),
                name: name.clone(),
            }
            .into_any_element(),
            Block::Rule => div().my(px(4.)).h(px(1.)).bg(t.border).into_any_element(),
        }
    }))
}

pub(crate) fn repo_name(name: Option<&str>) -> String {
    name.unwrap_or("This folder").to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_piece_says_which_answer_it_is_in() {
        assert_eq!(answer("m12-3-1-0"), Some((12, "3-1-0")));
        assert!(answer("said-12").is_none() && answer("mark-1-2").is_none());
    }

    #[test]
    fn only_web_links_open() {
        assert!(safe("https://example.com") && safe("http://localhost:3000"));
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ssh://host",
            "x-apple.systempreferences:",
        ] {
            assert!(!safe(bad), "{bad}");
        }
    }
}
