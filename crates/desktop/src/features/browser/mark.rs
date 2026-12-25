use gpui::{Context, Window};
use shed_ui_core::web::{MARK, PICK, PICKED, marked};
use shed_ui_web::Shot;

use super::Browser;
use crate::base::here::News;
use crate::base::part::Asks;

/// What the pointer chooses on a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aim {
    Element,
    Part,
}

impl Browser {
    pub(super) fn point(&mut self, aim: Aim, cx: &mut Context<Self>) {
        let Some(leaf) = self.leaf(cx) else { return };
        leaf.web.run(if aim == Aim::Part { MARK } else { PICK }, |_| ());
        self.picking = Some((leaf.id, aim));
        cx.notify();
    }

    pub(super) fn look_for_pick(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some((id, aim)) = self.picking else { return };
        let this = cx.weak_entity();
        let mut cx = window.to_async(cx);
        let Some(leaf) = self.leaf_mut(id) else {
            self.picking = None;
            return;
        };
        leaf.web.run(PICKED, move |said| {
            let Some(said) = said.ok().filter(|s| !s.is_empty()) else {
                return;
            };
            this.update_in(&mut cx, |this, window, cx| {
                this.picking = None;
                match aim {
                    Aim::Element => this.tell_all(News::Words(said), cx),
                    Aim::Part => this.take_part(id, &said, window, cx),
                }
                cx.notify();
            })
            .ok();
        });
    }

    fn take_part(&mut self, id: u64, said: &str, window: &Window, cx: &mut Context<Self>) {
        let room = self.room;
        let (Some(found), Some(leaf)) = (marked(said), self.leaf_mut(id)) else {
            return;
        };
        let scale = leaf.zoom * f64::from(leaf.scale(room));
        let part = found.rect.map(|side| side * scale);
        let this = cx.weak_entity();
        let mut cx = window.to_async(cx);
        leaf.web.picture(Shot::Part(part), move |png| {
            this.update_in(&mut cx, |this, _, cx| {
                match png {
                    Some(png) => this.tell_all(News::Picture("Part of the page.png".into(), png), cx),
                    None => this.notice("The page gave no picture", true, cx),
                }
                this.tell_all(News::Words(found.text), cx);
            })
            .ok();
        });
    }
}
