use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    App, BorderStyle, Bounds, ElementId, ElementInputHandler, Entity, GlobalElementId, InspectorElementId, LayoutId,
    Pixels, Point, SharedString, Size, Style, TextAlign, Window, WrappedLine, fill, point, px, quad, relative, size,
};

use super::dress::{Hidden, Wardrobe};
use super::{Field, Laid};
use crate::theme::{Theme, alpha};

pub fn spot(lines: &[WrappedLine], index: usize, line_height: Pixels) -> Option<Point<Pixels>> {
    let (mut from, mut top) = (0, px(0.));
    for line in lines {
        if index <= from + line.len() {
            let at = line.position_for_index(index - from, line_height)?;
            return Some(point(at.x, at.y + top));
        }
        from += line.len() + 1;
        top += line.size(line_height).height;
    }
    None
}

pub fn index_at(lines: &[WrappedLine], position: Point<Pixels>, line_height: Pixels) -> usize {
    let (mut from, mut top) = (0, px(0.));
    for line in lines {
        let height = line.size(line_height).height;
        if position.y < top + height {
            let local = point(position.x, position.y - top);
            let at = line
                .closest_index_for_position(local, line_height)
                .unwrap_or_else(|near| near);
            return from + at;
        }
        from += line.len() + 1;
        top += height;
    }
    from.saturating_sub(1)
}

pub struct Body(pub Entity<Field>);

pub struct Shaped {
    lines: Vec<WrappedLine>,
    hidden: Hidden,
}

fn shape(field: &Field, width: Option<Pixels>, window: &Window, cx: &App) -> Shaped {
    let style = window.text_style();
    let theme = Theme::of(cx);
    let empty = field.edit.text().is_empty();
    let text: SharedString = if empty {
        field.placeholder.clone()
    } else if field.secret {
        "*".repeat(field.edit.text().len()).into()
    } else {
        field.edit.text().to_owned().into()
    };
    let touches = if empty { [].as_slice() } else { &field.touches };
    let chips = if empty || field.secret {
        [].as_slice()
    } else {
        &field.chips
    };
    let held = field.focus.is_focused(window).then(|| field.edit.selection());
    let hidden = Hidden::of(touches, chips, held.as_ref());
    let wardrobe = Wardrobe {
        touches,
        hidden: &hidden,
        marked: field.edit.marked.as_ref().filter(|_| !empty),
        style: &style,
        color: if empty { theme.faint } else { style.color },
        theme,
    };
    let size = style.font_size.to_pixels(window.rem_size());
    let width = width.filter(|_| field.many);
    let mut from = 0;
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let place = from..from + line.len();
        from = place.end + 1;
        let line = wardrobe.line(&text, &place);
        let shaped = window
            .text_system()
            .shape_text(line.text.into(), size * line.scale, &line.runs, width, None);
        lines.extend(shaped.into_iter().flatten());
    }
    Shaped { lines, hidden }
}

fn height(lines: &[WrappedLine], line_height: Pixels) -> Pixels {
    let total = lines
        .iter()
        .map(|l| l.size(line_height).height)
        .fold(px(0.), |a, b| a + b);
    total.max(line_height)
}

impl Element for Body {
    type RequestLayoutState = Pixels;
    type PrepaintState = Shaped;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, Pixels) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let field = self.0.clone();
        let line_height = window.line_height();
        let id = window.request_measured_layout(style, move |known, space, window, cx| {
            let width = known.width.or(match space.width {
                gpui::AvailableSpace::Definite(w) => Some(w),
                _ => None,
            });
            let lines = shape(field.read(cx), width, window, cx).lines;
            Size {
                width: width.unwrap_or_default(),
                height: height(&lines, line_height),
            }
        });
        (id, line_height)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        shape(self.0.read(cx), Some(bounds.size.width), window, cx)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        line_height: &mut Pixels,
        shaped: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let theme = Theme::of(cx);
        let line_height = *line_height;
        let field = self.0.read(cx);
        let focus = field.focus.clone();
        let (hidden, lines) = (&shaped.hidden, &mut shaped.lines);
        let (selection, empty) = (field.edit.selection(), field.edit.text().is_empty());
        let still = selection.is_empty();
        let selection = hidden.shown(selection.start)..hidden.shown(selection.end);
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        let mut top = bounds.top();
        let mut from = 0;
        for line in lines.iter() {
            let tall = line.size(line_height).height;
            let origin = point(bounds.left(), top);
            paint_chips(hidden, line, from, origin, line_height, window, &theme);
            line.paint_background(origin, line_height, TextAlign::Left, None, window, cx)
                .ok();
            if !selection.is_empty() && selection.start <= from + line.len() && selection.end > from {
                let start = selection.start.saturating_sub(from);
                let end = (selection.end - from).min(line.len());
                paint_selection(line, start..end, origin, bounds.right(), line_height, window, &theme);
            }
            line.paint(origin, line_height, TextAlign::Left, None, window, cx).ok();
            top += tall;
            from += line.len() + 1;
        }
        if focus.is_focused(window) && still {
            let at = if empty {
                Some(Point::default())
            } else {
                spot(lines, selection.start, line_height)
            };
            if let Some(at) = at {
                let caret = Bounds::new(
                    bounds.origin + at + point(px(0.), px(2.)),
                    size(px(1.5), line_height - px(4.)),
                );
                window.paint_quad(fill(caret, theme.primary));
            }
        }
        let laid = Laid {
            lines: std::mem::take(lines),
            hidden: std::mem::take(&mut shaped.hidden),
            bounds,
            line_height,
        };
        self.0.update(cx, |field, _| {
            field.laid = Some(laid);
            field.follow_cursor(window);
        });
    }
}

impl Field {
    fn follow_cursor(&mut self, window: &mut Window) {
        if !std::mem::take(&mut self.reveal) || !self.many {
            return;
        }
        let Some((at, laid)) = self.spot(self.edit.head()).zip(self.laid.as_ref()) else {
            return;
        };
        let (view, offset) = (self.scroll.bounds().size.height, self.scroll.offset());
        let (top, bottom) = (at.y + offset.y, at.y + laid.line_height + offset.y);
        let y = if top < px(0.) {
            -at.y
        } else if bottom > view {
            view - at.y - laid.line_height
        } else {
            return;
        };
        self.scroll.set_offset(point(offset.x, y));
        window.refresh();
    }
}

fn paint_chips(
    hidden: &Hidden,
    line: &WrappedLine,
    from: usize,
    origin: Point<Pixels>,
    line_height: Pixels,
    window: &mut Window,
    theme: &Theme,
) {
    let here = from..=from + line.len();
    for chip in hidden
        .boxes()
        .filter(|c| here.contains(&c.start) && here.contains(&c.end))
    {
        paint_chip(
            line,
            chip.start - from..chip.end - from,
            origin,
            line_height,
            window,
            theme,
        );
    }
}

fn paint_chip(
    line: &WrappedLine,
    range: Range<usize>,
    origin: Point<Pixels>,
    line_height: Pixels,
    window: &mut Window,
    theme: &Theme,
) {
    let Some((start, end)) = ends(line, &range, line_height) else {
        return;
    };
    let mut y = start.y;
    while y <= end.y {
        let left = if y == start.y { start.x } else { px(0.) };
        let right = if y == end.y {
            end.x
        } else {
            line.size(line_height).width
        };
        let corner = point(origin.x + left, origin.y + y + px(1.));
        let area = Bounds::from_corners(corner, point(origin.x + right, corner.y + line_height - px(2.)));
        let (inside, edge) = (alpha(theme.info, 0.12), alpha(theme.info, 0.35));
        window.paint_quad(quad(area, px(6.), inside, px(1.), edge, BorderStyle::Solid));
        y += line_height;
    }
}

fn ends(line: &WrappedLine, range: &Range<usize>, line_height: Pixels) -> Option<(Point<Pixels>, Point<Pixels>)> {
    let place = |at| line.position_for_index(at, line_height);
    place(range.start).zip(place(range.end))
}

fn paint_selection(
    line: &WrappedLine,
    range: Range<usize>,
    origin: Point<Pixels>,
    right: Pixels,
    line_height: Pixels,
    window: &mut Window,
    theme: &Theme,
) {
    let Some((start, end)) = ends(line, &range, line_height) else {
        return;
    };
    let mut y = start.y;
    while y <= end.y {
        let left = if y == start.y { start.x } else { px(0.) };
        let stop = if y == end.y {
            origin.x + end.x.max(left + px(3.))
        } else {
            right
        };
        let corner = point(origin.x + left, origin.y + y);
        let area = Bounds::from_corners(corner, point(stop, corner.y + line_height));
        window.paint_quad(fill(area, theme.selection));
        y += line_height;
    }
}
