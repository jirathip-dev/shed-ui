use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Window, div, px};
use shed_ui_core::Port;
use shed_ui_kit::{
    Icon, Kind, Side, Theme, alpha, button, icon_button, item, menu, menu_label, popover, rule, segment, spinner,
};
use shed_ui_web::Web;

use super::mark::Aim;
use super::profiles::Profiles;
use super::{Browser, Leaf};
use crate::base::look::search_bar;
use crate::base::part::Asks;
use crate::base::text::safe;

impl Browser {
    fn leaf_menu(&self, leaf: &Leaf, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.menu("browser", cx) {
            return None;
        }
        let url = leaf.seen.url.clone();
        let zoom = |id: &'static str, name: String, by: f64, cx: &Context<Self>| {
            item(id, None, name, false, cx).on_click(cx.listener(move |this, _, _, cx| this.zoom_leaf(by, cx)))
        };
        let choice = |id: &'static str, glyph, name: String, go: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            item(id, Some(glyph), name, false, cx).on_click(cx.listener(move |this, _, window, cx| {
                this.no_menu(cx);
                go(this, window, cx);
            }))
        };
        let film = if self.film.is_some() {
            "End the recording"
        } else {
            "Record the page"
        };
        let profile = format!("Profile: {}", self.kept(cx).name());
        let body = menu(230., cx)
            .child(menu_label(format!("Zoom {:.0}%", leaf.zoom * 100.), cx))
            .child(zoom("leaf-larger", "Larger".into(), 0.1, cx))
            .child(zoom("leaf-smaller", "Smaller".into(), -0.1, cx))
            .child(zoom("leaf-usual", "Usual size".into(), 0., cx))
            .child(rule(cx))
            .child(choice(
                "leaf-frame",
                Icon::Phone,
                "Sizes and look".into(),
                |this, window, cx| this.turn_frame_bar(window, cx),
            ))
            .child(choice("leaf-film", Icon::Play, film.into(), |this, window, cx| {
                this.record(window, cx);
            }))
            .child(choice("leaf-profile", Icon::Person, profile, |this, window, cx| {
                Profiles::cover(&cx.entity(), &this.here, window, cx);
            }))
            .child(choice(
                "leaf-find",
                Icon::Search,
                "Find on the page".into(),
                Self::find_in_leaf,
            ))
            .child(
                item("leaf-out", Some(Icon::Out), "Open in your browser", false, cx).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.no_menu(cx);
                        if safe(&url) {
                            cx.open_url(&url);
                        }
                    },
                )),
            );
        Some(popover("leaf-menu", Side::BelowRight, body, self.closer("browser"), cx))
    }

    fn leaf_tabs(&self, cx: &Context<Self>) -> Div {
        let thread = self.thread_id(cx).unwrap_or_default();
        let shown = self.leaf(cx).map(|l| l.id);
        let mut tabs = Vec::new();
        for leaf in self.leaves.iter().filter(|l| l.thread == thread) {
            let id = leaf.id;
            let name = [&leaf.seen.title, &leaf.seen.url]
                .into_iter()
                .find(|n| !n.is_empty())
                .map_or_else(|| "New page".to_owned(), |n| n.chars().take(24).collect());
            let go = cx.listener(move |this, _, _, cx| {
                if let Some(thread) = this.thread_id(cx) {
                    this.at.insert(thread, id);
                }
                this.show_address(cx);
                cx.notify();
            });
            let close = icon_button(("leaf-close", id), Icon::Close, "Close page", cx)
                .size(px(18.))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_leaf(id, window, cx);
                }));
            tabs.push(
                segment(("leaf", id), name, Some(id) == shown, cx)
                    .on_click(go)
                    .child(close),
            );
        }
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .h(px(38.))
            .px(px(10.))
            .overflow_hidden()
            .children(tabs)
            .child(
                icon_button("leaf-new", Icon::Plus, "New page", cx)
                    .on_click(cx.listener(|this, _, window, cx| this.new_leaf(window, cx))),
            )
    }

    fn leaf_tools(&self, leaf: &Leaf, cx: &Context<Self>) -> Vec<AnyElement> {
        let t = Theme::of(cx);
        let aim = |id, glyph, tip: &'static str, aim: Aim| {
            icon_button(id, glyph, tip, cx)
                .when(self.picking == Some((leaf.id, aim)), move |s| s.bg(t.active))
                .on_click(cx.listener(move |this, _, _, cx| this.point(aim, cx)))
        };
        let pick = aim(
            "leaf-pick",
            Icon::Target,
            "Point at an element for the prompt",
            Aim::Element,
        );
        let mark = aim(
            "leaf-mark",
            Icon::Edit,
            "Mark a part of the page for the prompt",
            Aim::Part,
        );
        let recording = self.film.is_some().then(|| {
            icon_button("leaf-cut", Icon::Stop, "End the recording", cx)
                .bg(alpha(t.bad, 0.25))
                .on_click(cx.listener(|this, _, window, cx| this.record(window, cx)))
                .into_any_element()
        });
        let picture = icon_button("leaf-picture", Icon::Image, "Attach a picture of the page", cx)
            .on_click(cx.listener(|this, _, window, cx| this.picture_leaf(window, cx)));
        let more = div()
            .relative()
            .child(
                icon_button("leaf-more", Icon::More, "More", cx)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_menu("browser", cx))),
            )
            .children(self.leaf_menu(leaf, cx));
        let tools = [pick, mark, picture].map(IntoElement::into_any_element);
        recording
            .into_iter()
            .chain(tools)
            .chain([more.into_any_element()])
            .collect()
    }

    fn leaf_bar(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let leaf = self.leaf(cx);
        let seen = leaf.map_or_default(|l| l.seen.clone());
        let step = |id: &'static str, glyph, name: &'static str, on: bool, go: fn(&Web), cx: &Context<Self>| {
            icon_button(id, glyph, name, cx)
                .when(!on, |s| s.opacity(0.35))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(leaf) = this.leaf(cx) {
                        go(&leaf.web);
                    }
                }))
        };
        let again = if seen.loading {
            step("leaf-stop", Icon::Close, "Stop", true, Web::stop, cx)
        } else {
            step("leaf-again", Icon::Refresh, "Reload", leaf.is_some(), Web::reload, cx)
        };
        let tools = leaf.map_or_default(|leaf| self.leaf_tools(leaf, cx));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .px(px(10.))
            .pb(px(8.))
            .child(step("leaf-back", Icon::Back, "Back", seen.back, Web::back, cx))
            .child(step("leaf-on", Icon::Right, "Forward", seen.forward, Web::forward, cx))
            .child(again)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .h(px(30.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.hover)
                    .child(div().flex_1().min_w_0().children(self.address.clone()))
                    .when(seen.loading, |s| s.child(spinner("leaf-load", t.faint, cx))),
            )
            .children(tools)
    }

    fn port_row(port: &Port, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let number = port.port;
        item(("port", usize::from(number)), Some(Icon::Globe), "", false, cx)
            .h(px(40.))
            .child(div().child(format!("localhost:{number}")))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(t.faint)
                    .child(format!("{} in {}", port.program, port.folder)),
            )
            .child(
                icon_button(("port-stop", usize::from(number)), Icon::Stop, "Stop this server", cx)
                    .size(px(24.))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.stop_port(number, window, cx);
                    })),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.browse(&number.to_string(), window, cx)))
            .into_any_element()
    }

    fn no_leaf(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let (here, other): (Vec<_>, Vec<_>) = self.ports.iter().partition(|p| p.here);
        let mut rows = Vec::new();
        for (name, ports) in [("This thread's servers", here), ("Other servers", other)] {
            if !ports.is_empty() {
                rows.push(menu_label(name, cx).into_any_element());
                rows.extend(ports.into_iter().map(|p| Self::port_row(p, cx)));
            }
        }
        let none = rows.is_empty();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(px(12.))
            .gap(px(2.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(div().flex_1().child("Running on this computer"))
                    .child(
                        icon_button("ports-again", Icon::Refresh, "Look again", cx)
                            .on_click(cx.listener(|this, _, window, cx| this.load_ports(window, cx))),
                    ),
            )
            .children(rows)
            .when(none, |s| {
                s.child(
                    div()
                        .py(px(12.))
                        .text_color(t.faint)
                        .child("No server is running. Start one in the terminal, or type an address above."),
                )
            })
    }

    fn find_bar(&self, cx: &Context<Self>) -> Option<Div> {
        let field = self.find.clone()?;
        let next = |back: bool, cx: &Context<Self>| {
            let glyph = if back { Icon::Up } else { Icon::Down };
            let name = if back { "Previous" } else { "Next" };
            icon_button(name, glyph, name, cx).on_click(cx.listener(move |this, _, _, cx| {
                let text = this.find.as_ref().map_or_default(|f| f.read(cx).text().to_owned());
                if let Some(leaf) = this.leaf(cx).filter(|_| !text.is_empty()) {
                    leaf.web.find(&text, back, |_| ());
                }
            }))
        };
        let (up, down) = (next(true, cx), next(false, cx));
        let done = button("find-done", "Done", Kind::Ghost, cx).on_click(cx.listener(|this, _, _, cx| {
            this.find = None;
            cx.notify();
        }));
        Some(search_bar(&field, String::new(), [up, down, done], cx))
    }

    pub(super) fn pane(&self, cx: &Context<Self>) -> Div {
        let page = match self.leaf(cx) {
            Some(leaf) => self.framed(leaf, cx),
            None => self.no_leaf(cx),
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(self.leaf_tabs(cx))
            .child(self.leaf_bar(cx))
            .children(self.frame_bar(cx))
            .children(self.find_bar(cx))
            .child(page)
    }
}
