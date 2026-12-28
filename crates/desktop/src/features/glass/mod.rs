mod view;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, App, AsyncWindowContext, Bounds, Context, Div, Entity, FocusHandle, Image, ImageFormat, KeyDownEvent,
    Pixels, Point, RenderImage, ScrollEvent, Task, WeakEntity, Window, actions, px, size,
};
use shed_ui_core::glass::{KEYS, part};
use shed_ui_core::{Glass, GlassCall, Reply, Touch};
use shed_ui_kit::Icon;

use crate::base::feature::{Feature, Offer, Panel};
use crate::base::here::{Here, News, Wish};
use crate::base::part::{Asks, Part, Slot, on, open};

const ID: &str = "glass";
const AGAIN: Duration = Duration::from_secs(1);
const STILL: u32 = 120;
const NEW: &str = "new";

actions!(glass, [ToggleGlass, ShowDevices]);

pub(crate) const FEATURE: Feature = Feature {
    offers: &[
        Offer::new::<ToggleGlass>("Live screens", Icon::Eye, 44).in_thread(),
        Offer::new::<ShowDevices>("Open a simulator or phone", Icon::Phone, 45).in_thread(),
    ],
    panel: Some(Panel {
        id: ID,
        name: "Live",
        tip: "Simulators, phones, and pages without a window",
        icon: Icon::Eye,
        rank: 6,
        needs_thread: true,
        needs_git: false,
        tab: false,
    }),
    ..Feature::new(open::<Glasses>)
};

/// The live pictures of a thread, which a person can touch.
pub struct Glasses {
    here: Entity<Here>,
    all: Vec<Glass>,
    at: Option<String>,
    picture: Option<Arc<RenderImage>>,
    area: Rc<Cell<Bounds<Pixels>>>,
    held: Option<(u32, u32)>,
    waits: Vec<Touch>,
    busy: bool,
    focus: FocusHandle,
    work: Option<Task<()>>,
}

impl Asks for Glasses {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Glasses {
    const PANEL: &'static str = ID;

    fn new(here: Entity<Here>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            here,
            all: Vec::new(),
            at: None,
            picture: None,
            area: Rc::default(),
            held: None,
            waits: Vec::new(),
            busy: false,
            focus: cx.focus_handle(),
            work: None,
        }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Panel(ID) | Slot::AbovePrompt)
    }

    fn slot(&mut self, slot: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        match slot {
            Slot::AbovePrompt => self.banner(cx),
            _ => Some(self.pane(cx)),
        }
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Leaving => self.forget(window),
            News::Shown(ID) | News::Stale(ID) => self.watch(window, cx),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, ToggleGlass>(root, this, |this, _, cx| this.wish(Wish::Panel(ID), cx));
        on::<_, ShowDevices>(root, this, |this, _, cx| this.devices(cx))
    }
}

fn fitted(area: Bounds<Pixels>, wide: i32, high: i32) -> Bounds<Pixels> {
    let side = |n: i32| f32::from(u16::try_from(n.max(1)).unwrap_or(u16::MAX));
    let (wide, high) = (side(wide), side(high));
    let scale = (area.size.width / px(wide)).min(area.size.height / px(high));
    Bounds::centered_at(area.center(), size(px(wide * scale), px(high * scale)))
}

fn shown(at: Option<String>, before: &[Glass], now: &[Glass]) -> Option<String> {
    let new = now.iter().find(|g| before.iter().all(|b| b.id != g.id));
    let kept = at.filter(|at| now.iter().any(|g| g.id == *at));
    let new = new.map(|g| g.id.clone());
    new.or(kept).or_else(|| now.first().map(|g| g.id.clone()))
}

fn named(key: &str) -> bool {
    KEYS.contains(&key)
}

impl Glasses {
    fn forget(&mut self, window: &mut Window) {
        self.work = None;
        self.all.clear();
        self.waits.clear();
        (self.at, self.held) = (None, None);
        self.put(None, window);
    }

    fn put(&mut self, new: Option<Arc<RenderImage>>, window: &mut Window) {
        if let Some(old) = std::mem::replace(&mut self.picture, new) {
            window.drop_image(old).ok();
        }
    }

    fn watched(&self, cx: &App) -> bool {
        self.here.read(cx).tab == Some(ID)
    }

    fn watch(&mut self, window: &Window, cx: &Context<Self>) {
        self.work = Some(cx.spawn_in(window, async move |this, cx| {
            let mut mark = String::new();
            while let Some(found) = Self::look(&this, &mut mark, cx).await {
                if !found {
                    cx.background_executor().timer(AGAIN).await;
                }
            }
        }));
    }

    async fn look(this: &WeakEntity<Self>, mark: &mut String, cx: &mut AsyncWindowContext) -> Option<bool> {
        let (session, thread, render) = this
            .read_with(cx, |this, cx| {
                let here = this.here.read(cx);
                let thread = here.thread_id()?.to_owned();
                this.watched(cx)
                    .then(|| (here.session.clone(), thread, cx.svg_renderer()))
            })
            .ok()??;
        let session = session?;
        let at = this.read_with(cx, |this, _| this.at.clone()).ok()?;
        let Some(at) = at.filter(|_| !mark.is_empty()) else {
            let listed = session.ask(GlassCall::List { thread }.into()).await;
            let all = match listed {
                Ok(Reply::Glasses { glasses }) => glasses,
                _ => Vec::new(),
            };
            NEW.clone_into(mark);
            return this
                .update(cx, |this, cx| {
                    this.at = shown(this.at.take(), &this.all, &all);
                    this.all = all;
                    cx.notify();
                    this.at.is_some()
                })
                .ok();
        };
        let new = match session.glass(&at, mark).await {
            Ok(None) => return Some(true),
            Ok(Some(new)) => Some(new),
            Err(_) => None,
        };
        let Some(new) = new else {
            this.update_in(cx, |this, window, cx| {
                this.at = None;
                this.put(None, window);
                cx.notify();
            })
            .ok()?;
            return Some(false);
        };
        *mark = new.mark;
        let made = cx.background_executor().spawn(async move {
            let png = new.bytes.starts_with(b"\x89PNG");
            let format = if png { ImageFormat::Png } else { ImageFormat::Jpeg };
            Image::from_bytes(format, new.bytes).to_image_data(render).ok()
        });
        let made = made.await;
        this.update_in(cx, |this, window, cx| {
            this.put(made, window);
            cx.notify();
        })
        .ok()?;
        Some(true)
    }

    fn devices(&mut self, cx: &mut Context<Self>) {
        let thread = self.here.read(cx).thread_id().map(str::to_owned);
        if let Some(thread) = thread {
            self.go(format!("phones/{thread}"), cx);
        }
    }

    fn pick(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.at = Some(id);
        self.put(None, window);
        self.watch(window, cx);
        cx.notify();
    }

    fn shut(&mut self, id: String, window: &Window, cx: &mut Context<Self>) {
        self.at = None;
        self.tell(GlassCall::Close { id }, window, cx);
    }

    fn spot(&self, at: Point<Pixels>) -> (u32, u32) {
        let shape = self.picture.as_ref().map_or_default(|p| p.size(0));
        let area = fitted(self.area.get(), i32::from(shape.width), i32::from(shape.height));
        let on = |at: Pixels, from: Pixels, size: Pixels| part((at - from).into(), size.into());
        (
            on(at.x, area.origin.x, area.size.width),
            on(at.y, area.origin.y, area.size.height),
        )
    }

    fn touch(&mut self, how: Touch, window: &Window, cx: &Context<Self>) {
        let joined = self.waits.last_mut().is_some_and(|last| last.join(&how));
        if !joined {
            self.waits.push(how);
        }
        self.next(window, cx);
    }

    fn next(&mut self, window: &Window, cx: &Context<Self>) {
        let Some(id) = self.at.clone().filter(|_| !self.busy && !self.waits.is_empty()) else {
            return;
        };
        self.busy = true;
        let how = self.waits.remove(0);
        self.ask_or(
            GlassCall::Touch { id, how },
            window,
            cx,
            |this, _, window, cx| {
                this.busy = false;
                this.next(window, cx);
            },
            |this, why, _, cx| {
                this.busy = false;
                this.waits.clear();
                this.notice(why, true, cx);
            },
        );
    }

    fn lift(&mut self, at: Point<Pixels>, window: &Window, cx: &Context<Self>) {
        let Some((x, y)) = self.held.take() else {
            return;
        };
        let (to_x, to_y) = self.spot(at);
        let still = x.abs_diff(to_x) < STILL && y.abs_diff(to_y) < STILL;
        let how = if still {
            Touch::Tap { x, y }
        } else {
            Touch::Drag { x, y, to_x, to_y }
        };
        self.touch(how, window, cx);
    }

    fn wheel(&mut self, event: &ScrollEvent, window: &Window, cx: &Context<Self>) {
        let by = event.delta.pixel_delta(window.line_height());
        let ((x, y), (to_x, to_y)) = (self.spot(event.position), self.spot(event.position + by));
        if (x, y) != (to_x, to_y) {
            self.touch(Touch::Drag { x, y, to_x, to_y }, window, cx);
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let press = &event.keystroke;
        let how = if press.modifiers.platform {
            let text = cx
                .read_from_clipboard()
                .filter(|_| press.key == "v")
                .and_then(|c| c.text());
            text.map(|text| Touch::Write { text })
        } else if named(&press.key) {
            Some(Touch::Press { key: press.key.clone() })
        } else {
            press.key_char.clone().map(|text| Touch::Write { text })
        };
        if let Some(how) = how {
            cx.stop_propagation();
            self.touch(how, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::point;

    #[test]
    fn what_was_opened_last_is_shown() {
        let glass = |id: &str| Glass {
            id: id.into(),
            ..Glass::default()
        };
        let (old, both) = ([glass("a")], [glass("b"), glass("a")]);
        let at = |at: &str, before: &[Glass], now: &[Glass]| shown(Some(at.into()), before, now).unwrap_or_default();
        assert_eq!(shown(None, &[], &both).as_deref(), Some("b"));
        assert_eq!(at("a", &old, &both), "b");
        assert_eq!(at("a", &both, &both), "a");
        assert_eq!(at("b", &both, &old), "a");
        assert_eq!(at("a", &old, &[]), "");
    }

    #[test]
    fn a_picture_sits_in_the_middle_of_its_area() {
        let area = Bounds::new(point(px(10.), px(20.)), size(px(400.), px(600.)));
        let wide = fitted(area, 1_280, 800);
        assert_eq!((wide.origin.x, wide.origin.y), (px(10.), px(195.)));
        assert_eq!(wide.size, size(px(400.), px(250.)));
        let tall = fitted(area, 100, 300);
        assert_eq!((tall.origin.x, tall.size.width), (px(110.), px(200.)));
    }
}
