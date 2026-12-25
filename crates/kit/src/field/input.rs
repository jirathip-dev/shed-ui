use std::ops::Range;

use gpui::{Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window, px, size};

use super::{Field, Press};

impl EntityInputHandler for Field {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.edit.from_utf16(&range);
        actual.replace(self.edit.to_utf16(&range));
        self.edit.text().get(range).map(str::to_owned)
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.edit.to_utf16(&self.edit.selection()),
            reversed: self.edit.reversed(),
        })
    }

    fn set_selected_text_range(&mut self, range: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        let range = self.edit.from_utf16(&range);
        self.edit.select(&range);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.edit.text().encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.edit.marked.as_ref().map(|r| self.edit.to_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.edit.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range.map(|r| self.edit.from_utf16(&r));
        let mut signs = text.chars();
        let over = self.edit.marked.is_none() && range.as_ref().is_none_or(|r| *r == self.edit.selection());
        if let (true, Some(sign), None) = (over, signs.next(), signs.next())
            && self.press(Press::Type(sign), cx)
        {
            return;
        }
        self.edit.replace(range, text);
        self.changed(cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range.map(|r| self.edit.from_utf16(&r));
        self.edit.compose(range, text, selected);
        self.changed(cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.edit.from_utf16(&range);
        let (start, end) = (self.spot(range.start)?, self.spot(range.end)?);
        let height = self.laid.as_ref()?.line_height;
        let width = if start.y == end.y { end.x - start.x } else { px(2.) };
        Some(Bounds::new(bounds.origin + start, size(width, height)))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let at = self.at_mouse(position);
        Some(self.edit.to_utf16(&(0..at)).end)
    }
}
