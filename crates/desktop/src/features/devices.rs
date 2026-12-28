use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Entity, FontWeight, SharedString, Window, div, px};
use shed_ui_core::{Device, DeviceCall, Glyph, Reply, fmt};
use shed_ui_kit::{Icon, Kind, Theme, button, icon};

use crate::base::feature::{Feature, Page};
use crate::base::here::{Here, News};
use crate::base::look::card;
use crate::base::part::{Asks, Part, Slot, open};
use crate::base::service;
use crate::base::text::{now, plain};

const PLACE: &str = "app/devices";

pub(crate) const FEATURE: Feature = Feature {
    pages: &[Page::new("Pair a phone", Glyph::Phone, PLACE, 6)
        .within("Computers")
        .about("Use your threads from your phone")
        .words("devices pairing code iphone ipad connect revoke tailscale address")],
    ..Feature::new(open::<Devices>)
};

/// The phones that may connect.
pub struct Devices {
    here: Entity<Here>,
    code: Option<(String, u64)>,
    list: Vec<Device>,
    details: bool,
}

impl Asks for Devices {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Devices {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self {
            here,
            code: None,
            list: Vec::new(),
            details: false,
        }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Page(place) if place == PLACE)
    }

    fn slot(&mut self, _: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(self.page(cx).into_any_element())
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(news, News::Entered) && self.here.read(cx).page_place() == Some(PLACE) {
            (self.code, self.list, self.details) = (None, Vec::new(), false);
            self.load(DeviceCall::List, window, cx);
        }
    }
}

impl Devices {
    fn load(&self, command: DeviceCall, window: &Window, cx: &Context<Self>) {
        self.ask(command, window, cx, |this, reply, _, _| {
            if let Reply::Devices { devices } = reply {
                this.list = devices;
            }
        });
    }

    fn pairing_card(code: &str, until: u64, cx: &gpui::App) -> Div {
        let t = Theme::of(cx);
        let (a, b) = code.split_at_checked(4).unwrap_or((code, ""));
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .my(px(12.))
            .py(px(16.))
            .rounded(px(12.))
            .bg(t.hover)
            .child(
                div()
                    .font_family(shed_ui_kit::MONO)
                    .text_size(px(28.))
                    .line_height(px(36.))
                    .font_weight(FontWeight::BOLD)
                    .child(format!("{a} {b}")),
            )
            .child(div().text_color(t.muted).child(format!(
                "Works once, for {}",
                fmt::duration(until.saturating_sub(now()))
            )))
    }

    fn device_row(d: &Device, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let device = d.id.clone();
        div()
            .flex()
            .items_center()
            .gap(px(11.))
            .px(px(14.))
            .py(px(10.))
            .border_b_1()
            .border_color(t.border)
            .child(icon(Icon::Phone, 16., t.muted))
            .child(
                div()
                    .flex_1()
                    .child(div().font_weight(FontWeight::MEDIUM).child(d.name.clone()))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(t.muted)
                            .child(format!("Seen {}", fmt::since(now(), d.seen))),
                    ),
            )
            .child(
                button(
                    SharedString::from(format!("revoke-{device}")),
                    "Revoke",
                    Kind::Danger,
                    cx,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.load(DeviceCall::Revoke { device: device.clone() }, window, cx);
                })),
            )
    }

    fn page(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let live = self.code.as_ref().filter(|(_, until)| *until > now());
        let code = live.map(|(code, until)| Self::pairing_card(code, *until, cx));
        let rows: Vec<Div> = self.list.iter().map(|d| Self::device_row(d, &*cx)).collect();
        let none = rows.is_empty();
        let about = "Use your threads from your phone. Make a pairing code here, and enter it in the app together with \
                     the address of this Mac.";
        div()
            .child(div().pb(px(12.)).text_color(t.muted).child(about))
            .child(div().flex().child(
                button("pair", "New pairing code", Kind::Primary, cx).on_click(cx.listener(|this, _, window, cx| {
                    this.ask(DeviceCall::PairingCode, window, cx, |this, reply, _, _| {
                        if let Reply::Code { code, expires } = reply {
                            this.code = Some((code, expires));
                        }
                    });
                })),
            ))
            .children(code)
            .child(div().mt(px(12.)).child(card(cx).children(rows).when(none, |s| {
                s.child(
                    div()
                        .p(px(18.))
                        .text_center()
                        .text_color(t.faint)
                        .child("No phone is paired"),
                )
            })))
            .child(self.address(cx))
    }

    fn address(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let open = self.details;
        let glyph = if open { Icon::Down } else { Icon::Right };
        let head = button("pair-details", "Details", Kind::Ghost, cx)
            .child(icon(glyph, 12., t.muted))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.details = !open;
                cx.notify();
            }));
        let text = open.then(|| {
            let text = format!(
                "The address of this Mac comes from Tailscale. Run `tailscale serve --bg --https={port} \
                 http://127.0.0.1:{port}` here once. It prints the https:// address that the app asks for.",
                port = service::port()
            );
            div().px(px(10.)).text_color(t.muted).child(plain("pair-address", text))
        });
        div().mt(px(12.)).child(div().flex().child(head)).children(text)
    }
}
