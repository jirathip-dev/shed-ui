use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Bounds, CursorStyle, DispatchPhase, ElementId, Global, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, StyledText,
    TextLayout, Window, fill, point, px,
};

use crate::edit::Edit;
use crate::theme::{Theme, alpha};

type Follow = Rc<dyn Fn(usize, &mut App)>;

#[derive(Default)]
struct Held {
    owner: Option<GlobalElementId>,
    edit: Edit,
    dragging: bool,
}

impl Global for Held {}

struct Sought(String);

impl Global for Sought {}

/// Mark a word wherever text is shown; an empty one marks nothing.
pub fn seek(word: &str, cx: &mut App) {
    cx.set_global(Sought(word.to_owned()));
}

/// Where `word` is in `text`, whatever its capitals.
#[must_use]
pub fn matches(text: &str, word: &str) -> Vec<Range<usize>> {
    let sought: Vec<char> = word.chars().flat_map(char::to_lowercase).collect();
    let mut found = Vec::new();
    let mut free = 0;
    for (start, _) in text.char_indices() {
        if start < free || sought.is_empty() {
            continue;
        }
        let rest = text.get(start..).unwrap_or_default();
        let mut left = sought.iter();
        for (at, c) in rest.char_indices() {
            if !c.to_lowercase().all(|l| left.next() == Some(&l)) {
                break;
            }
            if left.len() == 0 {
                free = start + at + c.len_utf8();
                found.push(start..free);
                break;
            }
        }
    }
    found
}

/// The shown text that is selected, if any.
pub fn selected(cx: &App) -> Option<String> {
    let held = cx.try_global::<Held>()?;
    Some(held.edit.selected().to_owned()).filter(|t| !t.is_empty())
}

/// Shown text that can be selected with the mouse, with stretches that lead somewhere.
pub struct Words {
    id: ElementId,
    text: StyledText,
    ranges: Vec<Range<usize>>,
    follow: Option<Follow>,
}

impl Words {
    pub fn new(id: impl Into<ElementId>, text: StyledText) -> Self {
        Self {
            id: id.into(),
            text,
            ranges: Vec::new(),
            follow: None,
        }
    }

    /// Call `follow` with the index of the pressed range.
    #[must_use]
    pub fn links(mut self, ranges: Vec<Range<usize>>, follow: impl Fn(usize, &mut App) + 'static) -> Self {
        self.ranges = ranges;
        self.follow = Some(Rc::new(follow));
        self
    }
}

fn mark(layout: &TextLayout, range: &Range<usize>, right: Pixels, color: Hsla, window: &mut Window) {
    let Some((start, end)) = layout
        .position_for_index(range.start)
        .zip(layout.position_for_index(range.end))
    else {
        return;
    };
    let (left, tall) = (layout.bounds().left(), layout.line_height());
    let mut y = start.y;
    while y <= end.y + px(0.5) {
        let from = if y == start.y { start.x } else { left };
        let to = if (y - end.y).abs() < px(1.) { end.x } else { right };
        let area = Bounds::from_corners(point(from, y), point(to.max(from + px(2.)), y + tall));
        window.paint_quad(fill(area, color));
        y += tall;
    }
}

fn press(event: &MouseDownEvent, owner: GlobalElementId, layout: &TextLayout, cx: &mut App) {
    let at = layout.index_for_position(event.position).unwrap_or_else(|near| near);
    let held = cx.default_global::<Held>();
    held.owner = Some(owner);
    held.edit.set(layout.text());
    match event.click_count {
        2 => held.edit.select_word(at),
        3.. => held.edit.select_all(),
        _ => {
            held.edit.go(at, false);
            held.dragging = true;
        }
    }
}

impl Element for Words {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.text.request_layout(None, inspector, window, cx)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        self.text.prepaint(None, inspector, bounds, state, window, cx);
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(id) = id.cloned() else { return };
        let layout = self.text.layout().clone();
        let held = cx.default_global::<Held>();
        let range = (held.owner.as_ref() == Some(&id)).then(|| held.edit.selection());
        if let Some(range) = range.filter(|r| !r.is_empty() && r.end <= layout.len()) {
            mark(&layout, &range, bounds.right(), Theme::of(cx).selection, window);
        }
        let sought = cx.try_global::<Sought>().filter(|s| !s.0.is_empty());
        for range in sought.map_or_default(|s| matches(&layout.text(), &s.0)) {
            mark(&layout, &range, bounds.right(), alpha(Theme::of(cx).warn, 0.35), window);
        }
        self.text.paint(None, inspector, bounds, state, &mut (), window, cx);
        let ranges = std::mem::take(&mut self.ranges);
        let link = move |at: usize| ranges.iter().position(|r| r.contains(&at));
        let over = layout.index_for_position(window.mouse_position()).ok().and_then(&link);
        window.set_cursor_style(
            if over.is_some() {
                CursorStyle::PointingHand
            } else {
                CursorStyle::IBeam
            },
            hitbox,
        );
        self.listen(id, &layout, hitbox, link, window);
    }
}

impl Words {
    fn listen(
        &self,
        id: GlobalElementId,
        layout: &TextLayout,
        hitbox: &Hitbox,
        link: impl Fn(usize) -> Option<usize> + 'static,
        window: &mut Window,
    ) {
        window.on_mouse_event({
            let (id, layout, hitbox) = (id.clone(), layout.clone(), hitbox.clone());
            move |event: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                    return;
                }
                if hitbox.is_hovered(window) {
                    press(event, id.clone(), &layout, cx);
                    window.refresh();
                } else if cx.default_global::<Held>().owner.as_ref() == Some(&id) {
                    *cx.default_global::<Held>() = Held::default();
                    window.refresh();
                }
            }
        });
        window.on_mouse_event({
            let (id, layout) = (id.clone(), layout.clone());
            move |event: &MouseMoveEvent, phase, window, cx| {
                let held = cx.default_global::<Held>();
                if phase == DispatchPhase::Bubble && held.dragging && held.owner.as_ref() == Some(&id) {
                    let at = layout.index_for_position(event.position).unwrap_or_else(|near| near);
                    held.edit.go(at, true);
                    window.refresh();
                }
            }
        });
        let (layout, hitbox, follow) = (layout.clone(), hitbox.clone(), self.follow.clone());
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            let held = cx.default_global::<Held>();
            if phase != DispatchPhase::Bubble || held.owner.as_ref() != Some(&id) {
                return;
            }
            let clicked = std::mem::take(&mut held.dragging) && held.edit.selection().is_empty();
            if let Some(follow) = &follow
                && clicked
                && hitbox.is_hovered(window)
                && let Ok(at) = layout.index_for_position(event.position)
                && let Some(at) = link(at)
            {
                follow(at, cx);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn a_word_is_found_whatever_its_capitals() {
        assert_eq!(matches("Hello hello", "hELLo"), [0..5, 6..11]);
        assert_eq!(matches("aaaa", "aa"), [0..2, 2..4]);
        assert_eq!(matches("Älter älter", "ä"), [0..2, 7..9]);
        assert!(matches("abc", "").is_empty() && matches("ab", "abc").is_empty());
    }
}
