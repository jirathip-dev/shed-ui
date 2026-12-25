use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Bounds, CursorStyle, DispatchPhase, ElementId, Global, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, LayoutId, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, SharedString, StyledText,
    TextLayout, Window, WindowId, fill, point, px,
};

use crate::edit::{bytes, units};
use crate::passage::{Area, Drawn, Held, inside, listen};
use crate::theme::{Theme, alpha};

type Press = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type Follow = Rc<dyn Fn(usize, &mut Window, &mut App)>;

struct Sought {
    word: String,
    window: WindowId,
}

impl Global for Sought {}

/// Mark a word wherever a window shows text; an empty one marks nothing.
pub fn seek(word: &str, window: WindowId, cx: &mut App) {
    let word = word.to_owned();
    cx.set_global(Sought { word, window });
}

struct Pointed {
    id: ElementId,
    range: Range<usize>,
    window: WindowId,
    seen: Option<Bounds<Pixels>>,
}

impl Global for Pointed {}

/// Mark one stretch, counted in UTF-16, of the text with this name.
pub fn point_out(id: impl Into<ElementId>, range: Range<usize>, window: WindowId, cx: &mut App) {
    cx.set_global(Pointed {
        id: id.into(),
        range,
        window,
        seen: None,
    });
}

/// Mark nothing again.
pub fn point_away(cx: &mut App) {
    if cx.has_global::<Pointed>() {
        cx.remove_global::<Pointed>();
    }
}

/// Whether something is marked in this window, and where it was drawn.
pub fn pointed(window: WindowId, cx: &App) -> Option<Option<Bounds<Pixels>>> {
    let pointed = cx.try_global::<Pointed>()?;
    (pointed.window == window).then_some(pointed.seen)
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

/// Shown text that can be selected with the mouse, with stretches that lead somewhere.
pub struct Words {
    id: ElementId,
    text: StyledText,
    ranges: Vec<Range<usize>>,
    lead: SharedString,
    follow: Option<Follow>,
    press: Option<Press>,
}

impl Words {
    pub fn new(id: impl Into<ElementId>, text: StyledText) -> Self {
        Self {
            id: id.into(),
            text,
            ranges: Vec::new(),
            lead: "\n".into(),
            follow: None,
            press: None,
        }
    }

    /// Call `follow` with the index of the pressed range.
    #[must_use]
    pub fn links(mut self, ranges: Vec<Range<usize>>, follow: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.ranges = ranges;
        self.follow = Some(Rc::new(follow));
        self
    }

    /// What a copy has between this and the text before it.
    #[must_use]
    pub fn lead(mut self, lead: impl Into<SharedString>) -> Self {
        self.lead = lead.into();
        self
    }

    /// Call `press` with where the other text was pressed, counted in UTF-16.
    #[must_use]
    pub fn pressed(mut self, press: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.press = Some(Rc::new(press));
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

impl Element for Words {
    type RequestLayoutState = ();
    type PrepaintState = (Hitbox, Option<Area>);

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
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> (Hitbox, Option<Area>) {
        self.text.prepaint(None, inspector, bounds, state, window, cx);
        let area = id.map(|id| {
            let drawn = Drawn {
                id: id.clone(),
                name: self.id.clone(),
                lead: self.lead.clone(),
                layout: self.text.layout().clone(),
                bounds,
            };
            inside(drawn, cx)
        });
        (window.insert_hitbox(bounds, HitboxBehavior::Normal), area)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        (hitbox, area): &mut (Hitbox, Option<Area>),
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some((id, area)) = id.cloned().zip(area.take()) else {
            return;
        };
        let layout = self.text.layout().clone();
        if let Some(range) = cx
            .default_global::<Held>()
            .within(&id)
            .filter(|r| r.end <= layout.len())
        {
            mark(&layout, &range, bounds.right(), Theme::of(cx).selection, window);
        }
        let sought = cx.try_global::<Sought>();
        let sought = sought.filter(|s| !s.word.is_empty() && s.window == window.window_handle().window_id());
        for range in sought.map_or_default(|s| matches(&layout.text(), &s.word)) {
            mark(&layout, &range, bounds.right(), alpha(Theme::of(cx).warn, 0.35), window);
        }
        self.point(&layout, bounds.right(), window, cx);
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
        if area.id == id {
            listen(&area, window);
        }
        self.listen((id, area), &layout, hitbox, link, window);
    }
}

impl Words {
    fn point(&self, layout: &TextLayout, right: Pixels, window: &mut Window, cx: &mut App) {
        let here = window.window_handle().window_id();
        let ours = cx
            .try_global::<Pointed>()
            .filter(|p| p.window == here && p.id == self.id);
        let Some(range) = ours.map(|p| p.range.clone()) else {
            return;
        };
        let text = layout.text();
        let range = bytes(&text, range.start)..bytes(&text, range.end);
        mark(layout, &range, right, alpha(Theme::of(cx).primary, 0.35), window);
        if let Some(at) = layout.position_for_index(range.start) {
            let seen = Bounds::from_corners(at, at + point(px(1.), layout.line_height()));
            cx.global_mut::<Pointed>().seen = Some(seen);
        }
    }

    fn listen(
        &self,
        (id, area): (GlobalElementId, Area),
        layout: &TextLayout,
        hitbox: &Hitbox,
        link: impl Fn(usize) -> Option<usize> + 'static,
        window: &mut Window,
    ) {
        window.on_mouse_event({
            let (id, layout, hitbox) = (id.clone(), layout.clone(), hitbox.clone());
            move |event: &MouseDownEvent, phase, window, cx| {
                let left = phase == DispatchPhase::Bubble && event.button == MouseButton::Left;
                if left && hitbox.is_hovered(window) {
                    let at = layout.index_for_position(event.position).unwrap_or_else(|near| near);
                    let clicks = event.click_count;
                    cx.default_global::<Held>()
                        .press(&area, &id, &layout.text(), at, clicks);
                    window.refresh();
                }
            }
        });
        let (layout, hitbox) = (layout.clone(), hitbox.clone());
        let (follow, press) = (self.follow.clone(), self.press.clone());
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let clicked = cx.default_global::<Held>().clicked(&id);
            let at = layout.index_for_position(event.position).ok();
            let Some(at) = at.filter(|_| clicked && hitbox.is_hovered(window)) else {
                return;
            };
            if let Some((follow, at)) = follow.as_ref().zip(link(at)) {
                follow(at, window, cx);
            } else if let Some(press) = &press {
                press(units(&layout.text(), at), window, cx);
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
