use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    App, Bounds, ElementId, ElementInputHandler, Entity, GlobalElementId, InspectorElementId, LayoutId, Pixels, Point,
    SharedString, Size, Style, TextAlign, TextRun, UnderlineStyle, Window, WrappedLine, fill, point, px, relative,
    size,
};

use super::{Field, Laid};
use crate::theme::Theme;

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

fn shape(field: &Field, width: Option<Pixels>, window: &Window, cx: &App) -> Vec<WrappedLine> {
    let style = window.text_style();
    let empty = field.edit.text().is_empty();
    let text: SharedString = if empty {
        field.placeholder.clone()
    } else if field.secret {
        "*".repeat(field.edit.text().len()).into()
    } else {
        field.edit.text().to_owned().into()
    };
    let color = if empty { Theme::of(cx).faint } else { style.color };
    let run = |len| TextRun {
        len,
        font: style.font(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let runs = match field.edit.marked.as_ref().filter(|_| !empty) {
        Some(m) => vec![
            run(m.start),
            TextRun {
                underline: Some(UnderlineStyle {
                    color: Some(color),
                    thickness: px(1.),
                    wavy: false,
                }),
                ..run(m.len())
            },
            run(text.len().saturating_sub(m.end)),
        ],
        None => vec![run(text.len())],
    };
    let font_size = style.font_size.to_pixels(window.rem_size());
    let width = width.filter(|_| field.many);
    window
        .text_system()
        .shape_text(text, font_size, &runs, width, None)
        .map_or_default(|lines| lines.into_iter().collect())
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
    type PrepaintState = Vec<WrappedLine>;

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
            let lines = shape(field.read(cx), width, window, cx);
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
        lines: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let theme = Theme::of(cx);
        let line_height = *line_height;
        let field = self.0.read(cx);
        let focus = field.focus.clone();
        let (selection, head, empty) = (field.edit.selection(), field.edit.head(), field.edit.text().is_empty());
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        let mut top = bounds.top();
        let mut from = 0;
        for line in lines.iter() {
            let tall = line.size(line_height).height;
            if !selection.is_empty() && selection.start <= from + line.len() && selection.end > from {
                let start = selection.start.saturating_sub(from);
                let end = (selection.end - from).min(line.len());
                paint_selection(
                    line,
                    start..end,
                    point(bounds.left(), top),
                    bounds.right(),
                    line_height,
                    window,
                    &theme,
                );
            }
            let origin = point(bounds.left(), top);
            line.paint(origin, line_height, TextAlign::Left, None, window, cx).ok();
            top += tall;
            from += line.len() + 1;
        }
        if focus.is_focused(window) && selection.is_empty() {
            let at = if empty {
                Some(Point::default())
            } else {
                spot(lines, head, line_height)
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

fn paint_selection(
    line: &WrappedLine,
    range: Range<usize>,
    origin: Point<Pixels>,
    right: Pixels,
    line_height: Pixels,
    window: &mut Window,
    theme: &Theme,
) {
    let Some((start, end)) = line
        .position_for_index(range.start, line_height)
        .zip(line.position_for_index(range.end, line_height))
    else {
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
