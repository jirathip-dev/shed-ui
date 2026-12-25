use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, DispatchPhase, ElementId, Global, GlobalElementId, InspectorElementId, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString, TextLayout, Window, px,
};

use crate::edit::{Edit, units};
use crate::span::{Line, Stretch};

type Pull = Rc<dyn Fn(Pixels, &mut Window, &mut App)>;

/// Some text as it was drawn.
#[derive(Clone)]
pub struct Drawn {
    pub id: GlobalElementId,
    pub name: ElementId,
    pub lead: SharedString,
    pub layout: TextLayout,
    pub bounds: Bounds<Pixels>,
}

/// The pieces of text one selection can go over.
#[derive(Clone)]
pub struct Area {
    pub id: GlobalElementId,
    drawn: Rc<RefCell<Vec<Drawn>>>,
}

#[derive(Default)]
struct Current(Option<Area>);

impl Global for Current {}

/// Add a piece to the passage that is being drawn; outside of one it is alone.
pub fn inside(drawn: Drawn, cx: &mut App) -> Area {
    let area = cx.default_global::<Current>().0.clone().unwrap_or_else(|| Area {
        id: drawn.id.clone(),
        drawn: Rc::default(),
    });
    let mut all = area.drawn.borrow_mut();
    if let Some(known) = all.iter_mut().find(|d| d.id == drawn.id) {
        *known = drawn;
    } else {
        all.push(drawn);
    }
    drop(all);
    area
}

impl Area {
    fn lines(&self) -> Vec<Line<GlobalElementId>> {
        let line = |d: &Drawn| Line {
            key: d.id.clone(),
            lead: d.lead.to_string(),
            text: d.layout.text(),
        };
        self.drawn.borrow().iter().map(line).collect()
    }

    fn near(&self, at: Point<Pixels>) -> Option<(GlobalElementId, usize)> {
        let all = self.drawn.borrow();
        let on = all.iter().find(|d| d.bounds.contains(&at));
        let started = |d: &&Drawn| d.bounds.top() <= at.y && (d.bounds.left() <= at.x || d.bounds.bottom() < at.y);
        let near = on.or_else(|| all.iter().rfind(started)).or_else(|| all.first())?;
        let index = near.layout.index_for_position(at).unwrap_or_else(|near| near);
        Some((near.id.clone(), index))
    }
}

/// What is selected, in whichever passage it is.
#[derive(Default)]
pub struct Held {
    area: Option<Area>,
    stretch: Option<Stretch<GlobalElementId>>,
    dragging: bool,
    fresh: bool,
}

impl Global for Held {}

impl Held {
    fn of(&self, area: &GlobalElementId) -> bool {
        self.area.as_ref().is_some_and(|a| a.id == *area)
    }

    pub fn within(&self, id: &GlobalElementId) -> Option<Range<usize>> {
        self.stretch.as_ref()?.within(id).filter(|r| !r.is_empty())
    }

    pub fn press(&mut self, area: &Area, id: &GlobalElementId, text: &str, at: usize, clicks: usize) {
        let mut edit = Edit::default();
        edit.set(text);
        edit.go(at, false);
        match clicks {
            0 | 1 => {}
            2 => edit.select_word(at),
            _ => edit.select_all(),
        }
        let range = edit.selection();
        let ends = ((id.clone(), range.start), (id.clone(), range.end));
        self.stretch = Some(Stretch::new(area.lines(), ends.0, ends.1));
        self.area = Some(area.clone());
        (self.dragging, self.fresh) = (clicks < 2, true);
    }

    /// Whether the button was pressed on this text and never moved.
    pub fn clicked(&self, id: &GlobalElementId) -> bool {
        let stretch = self.stretch.as_ref().filter(|_| self.dragging);
        stretch.is_some_and(|s| s.is_empty() && s.from().0 == *id)
    }

    fn reach(&mut self, at: Point<Pixels>, area: &Area) {
        if let (Some(stretch), Some(to)) = (&mut self.stretch, area.near(at)) {
            stretch.reach(to);
        }
    }
}

/// The shown text that is selected, if any.
pub fn selected(cx: &App) -> Option<String> {
    let text = cx.try_global::<Held>()?.stretch.as_ref()?.text();
    Some(text).filter(|t| !t.is_empty())
}

/// The name of the text the selection starts in, and where, counted in UTF-16.
pub fn selected_from(cx: &App) -> Option<(ElementId, usize)> {
    let held = cx.try_global::<Held>()?;
    let (id, at) = held.stretch.as_ref()?.start()?;
    let drawn = held.area.as_ref()?.drawn.borrow();
    let first = drawn.iter().find(|d| d.id == id)?;
    Some((first.name.clone(), units(&first.layout.text(), at)))
}

pub fn listen(area: &Area, window: &mut Window) {
    let id = area.id.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        let held = cx.default_global::<Held>();
        if phase == DispatchPhase::Bubble && event.button == MouseButton::Left && held.of(&id) {
            if !std::mem::take(&mut held.fresh) {
                *held = Held::default();
            }
            window.refresh();
        }
    });
    let here = area.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        let held = cx.default_global::<Held>();
        if phase == DispatchPhase::Bubble && held.dragging && held.of(&here.id) {
            held.reach(event.position, &here);
            window.refresh();
        }
    });
    let id = area.id.clone();
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        let held = cx.default_global::<Held>();
        if phase == DispatchPhase::Bubble && held.of(&id) {
            held.dragging = false;
        }
    });
}

/// Text in which one selection goes from piece to piece.
pub struct Passage {
    id: ElementId,
    child: AnyElement,
    pull: Option<Pull>,
}

impl Passage {
    pub fn new(id: impl Into<ElementId>, child: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            child: child.into_any_element(),
            pull: None,
        }
    }

    /// Call `pull` with how far to scroll while a selection is dragged past an edge.
    #[must_use]
    pub fn pulled(mut self, pull: impl Fn(Pixels, &mut Window, &mut App) + 'static) -> Self {
        self.pull = Some(Rc::new(pull));
        self
    }

    fn drag_on(&self, area: &Area, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let held = cx.default_global::<Held>();
        let Some(pull) = self.pull.as_ref().filter(|_| held.dragging && held.of(&area.id)) else {
            return;
        };
        let at = window.mouse_position();
        let past = (at.y - bounds.bottom()).max(px(0.)) + (at.y - bounds.top()).min(px(0.));
        if past != px(0.) {
            held.reach(at, area);
            pull(past / 4., window, cx);
            window.request_animation_frame();
        }
    }
}

impl Element for Passage {
    type RequestLayoutState = ();
    type PrepaintState = Option<Area>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Area> {
        let area = Area {
            id: id?.clone(),
            drawn: Rc::default(),
        };
        let around = cx.default_global::<Current>().0.replace(area.clone());
        self.child.prepaint(window, cx);
        cx.default_global::<Current>().0 = around;
        let held = cx.default_global::<Held>();
        if held.of(&area.id) {
            held.area = Some(area.clone());
            if let Some(stretch) = &mut held.stretch {
                stretch.learn(area.lines());
            }
        }
        Some(area)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        area: &mut Option<Area>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(area) = area {
            listen(area, window);
            self.drag_on(area, bounds, window, cx);
        }
        self.child.paint(window, cx);
    }
}
