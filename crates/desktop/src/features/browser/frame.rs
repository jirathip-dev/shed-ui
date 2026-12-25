use gpui::prelude::*;
use gpui::{Context, Div, Entity, Pixels, Size, Window, canvas, div, px};
use shed_ui_kit::{Field, FieldEvent, Icon, Side, Theme, icon_button, item, menu, popover, segment};

use super::{Browser, Leaf};
use crate::base::part::Asks;

const PHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) \
                     Version/18.5 Mobile/15E148 Safari/604.1";
const WIDEST_PHONE: u16 = 500;
const SIDES: std::ops::RangeInclusive<u16> = 200..=4000;

/// A size a page is shown in: across and down.
pub type Frame = (u16, u16);

const SIZES: &[(&str, Frame)] = &[
    ("Small phone", (375, 667)),
    ("iPhone", (393, 852)),
    ("Large iPhone", (430, 932)),
    ("Android phone", (412, 915)),
    ("iPad mini", (744, 1133)),
    ("iPad", (820, 1180)),
    ("Large iPad", (1024, 1366)),
    ("Laptop", (1280, 800)),
    ("Desktop", (1920, 1080)),
];

fn like((across, down): Frame) -> Option<&'static str> {
    let same = |of: &&(&str, Frame)| of.1 == (across, down) || of.1 == (down, across);
    SIZES.iter().find(same).map(|(name, _)| *name)
}

fn fitted((across, down): Frame, room: Size<Pixels>) -> f32 {
    let (across, down) = (f32::from(across), f32::from(down));
    let fits = (f32::from(room.width) / across).min(f32::from(room.height) / down);
    if fits > 0.05 { fits.min(1.) } else { 1. }
}

fn side(typed: &str) -> Option<u16> {
    typed.trim().parse().ok().filter(|n| SIDES.contains(n))
}

impl Leaf {
    pub(super) fn scale(&self, room: Size<Pixels>) -> f32 {
        self.frame.map_or(1., |frame| fitted(frame, room))
    }

    pub(super) fn fit(&self, room: Size<Pixels>) {
        self.web.zoom(self.zoom * f64::from(self.scale(room)));
    }

    fn poses(&self) -> bool {
        self.frame
            .is_some_and(|(across, down)| across.min(down) <= WIDEST_PHONE)
    }
}

impl Browser {
    pub(super) fn set_frame(&mut self, frame: Option<Frame>, cx: &mut Context<Self>) {
        let room = self.room;
        let Some(leaf) = self.current(cx) else { return };
        let before = leaf.poses();
        leaf.frame = frame;
        leaf.fit(room);
        if leaf.poses() != before {
            leaf.web.pose(leaf.poses().then_some(PHONE));
            leaf.web.reload();
        }
        self.show_sides(cx);
        cx.notify();
    }

    fn show_sides(&self, cx: &mut Context<Self>) {
        let frame = self.leaf(cx).and_then(|l| l.frame);
        let texts = frame.map_or_default(|(across, down)| [across.to_string(), down.to_string()]);
        for (field, text) in self.sides.iter().flatten().zip(texts) {
            field.update(cx, |f, cx| f.set(text, cx));
        }
    }

    pub(super) fn turn_frame_bar(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.framing = !self.framing;
        if self.framing && self.sides.is_none() {
            let sides = ["Width", "Height"].map(|hint| cx.new(|cx| Field::new(hint, cx)));
            for field in &sides {
                let held = cx.subscribe_in(field, window, |this, _, event, _, cx| {
                    if *event == FieldEvent::Submit {
                        this.take_sides(cx);
                    }
                });
                self.held.push(held);
            }
            self.sides = Some(sides);
        }
        if !self.framing {
            self.set_frame(None, cx);
            self.shade(None, cx);
        }
        self.show_sides(cx);
        cx.notify();
    }

    fn take_sides(&mut self, cx: &mut Context<Self>) {
        let typed = self
            .sides
            .as_ref()
            .map(|s| s.each_ref().map(|f| side(f.read(cx).text())));
        if let Some([Some(across), Some(down)]) = typed {
            self.set_frame(Some((across, down)), cx);
        } else {
            self.notice("Give both sides, between 200 and 4000", true, cx);
        }
    }

    fn shade(&mut self, dark: Option<bool>, cx: &mut Context<Self>) {
        if let Some(leaf) = self.current(cx) {
            leaf.dark = dark;
            leaf.web.shade(dark);
        }
        cx.notify();
    }

    fn sizes(&self, now: Option<Frame>, cx: &Context<Self>) -> Div {
        let choose = |id: usize, name: String, frame: Option<Frame>, on: bool, cx: &Context<Self>| {
            item(("size", id), None, name, on, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.no_menu(cx);
                this.set_frame(frame, cx);
            }))
        };
        let fill = choose(0, "Fill the panel".into(), None, now.is_none(), cx);
        let sizes = SIZES.iter().enumerate().map(|(i, (name, frame))| {
            let on = now.and_then(like) == Some(*name);
            choose(
                i + 1,
                format!("{name}  {} × {}", frame.0, frame.1),
                Some(*frame),
                on,
                cx,
            )
        });
        let name = match now {
            None => "Fill the panel",
            Some(frame) => like(frame).unwrap_or("Own size"),
        };
        let list = menu(240., cx).child(fill).children(sizes);
        let open = self.menu("browser-size", cx);
        div()
            .relative()
            .child(
                segment("frame-size", name, true, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_menu("browser-size", cx))),
            )
            .children(open.then(|| popover("frame-sizes", Side::BelowLeft, list, self.closer("browser-size"), cx)))
    }

    pub(super) fn frame_bar(&self, cx: &Context<Self>) -> Option<Div> {
        let leaf = self.leaf(cx).filter(|_| self.framing)?;
        let t = Theme::of(cx);
        let turned = leaf.frame.map(|(across, down)| (down, across));
        let turn = icon_button("frame-turn", Icon::Refresh, "Turn it", cx)
            .when(turned.is_none(), |s| s.opacity(0.35))
            .on_click(cx.listener(move |this, _, _, cx| {
                if turned.is_some() {
                    this.set_frame(turned, cx);
                }
            }));
        let small = |field: &Entity<Field>| {
            div()
                .w(px(64.))
                .px(px(8.))
                .py(px(3.))
                .rounded(px(6.))
                .border_1()
                .border_color(t.border)
                .child(field.clone())
        };
        let mut sides = self.sides.iter().flatten().map(small);
        let (across, down) = (sides.next(), sides.next());
        let shades = [("System", None), ("Light", Some(false)), ("Dark", Some(true))].map(|(name, dark)| {
            segment(name, name, leaf.dark == dark, cx).on_click(cx.listener(move |this, _, _, cx| this.shade(dark, cx)))
        });
        let shown = leaf.scale(self.room) * 100.;
        Some(
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .pb(px(8.))
                .text_size(px(12.5))
                .child(self.sizes(leaf.frame, cx))
                .children(across)
                .child(div().text_color(t.faint).child("×"))
                .children(down)
                .child(turn)
                .when(shown < 99.5, |s| {
                    s.child(div().text_color(t.faint).child(format!("{shown:.0}%")))
                })
                .child(div().flex_1())
                .children(shades),
        )
    }

    pub(super) fn framed(&self, leaf: &Leaf, cx: &Context<Self>) -> Div {
        let this = cx.weak_entity();
        let measure = canvas(
            move |bounds, _, cx| {
                let room = bounds.size;
                cx.defer(move |cx| {
                    this.update(cx, |this, cx| {
                        if this.room != room {
                            this.room = room;
                            this.leaves.iter().for_each(|l| l.fit(room));
                            cx.notify();
                        }
                    })
                    .ok();
                });
            },
            |_, (), _, _| (),
        );
        let scale = leaf.scale(self.room);
        let page = div().child(leaf.web.element());
        let page = match leaf.frame {
            Some((across, down)) => page
                .w(px(f32::from(across) * scale))
                .h(px(f32::from(down) * scale))
                .border_color(Theme::of(cx).border),
            None => page.size_full(),
        };
        div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .justify_center()
            .bg(Theme::of(cx).hover)
            .child(measure.absolute().size_full())
            .child(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    #[test]
    fn a_large_page_is_made_smaller_and_a_small_one_is_left() {
        let room = size(px(500.), px(900.));
        assert!((fitted((1000, 800), room) - 0.5).abs() < 0.001);
        assert!((fitted((393, 852), room) - 1.).abs() < 0.001);
        assert!((fitted((393, 1800), room) - 0.5).abs() < 0.001);
        assert!((fitted((393, 852), Size::default()) - 1.).abs() < 0.001);
    }

    #[test]
    fn a_turned_device_is_still_itself() {
        assert_eq!(like((393, 852)), Some("iPhone"));
        assert_eq!(like((852, 393)), Some("iPhone"));
        assert_eq!(like((400, 400)), None);
        assert_eq!([side(" 390 "), side("20"), side("x")], [Some(390), None, None]);
    }
}
