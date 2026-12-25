use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, Window, div, px};
use serde::{Deserialize, Serialize};
use shed_ui_core::{Strain, strain};
use shed_ui_kit::{Icon, Side, Theme, alpha, icon, icon_button, item, menu, popover};

use crate::base::feature::Feature;
use crate::base::here::{Here, News};
use crate::base::part::{Asks, Part, Slot, open};
use crate::base::text::now;

pub(crate) const FEATURE: Feature = Feature::new(open::<Strains>);

const ID: &str = "strains";
const HOUR: u64 = 3_600;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Own {
    quiet: String,
}

/// Says in the sidebar what the computer runs short of.
pub struct Strains {
    here: Entity<Here>,
}

impl Asks for Strains {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Strains {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { here }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::SidebarFoot)
    }

    fn hear(&mut self, news: &News, _: &mut Window, cx: &mut Context<Self>) {
        if matches!(news, News::Synced(_)) {
            let quiet = self.quiet(cx);
            let kept = strain::still(&quiet, &self.here.read(cx).snap.strains, now());
            if kept != quiet {
                self.remember(ID, &Own { quiet: kept }, cx);
            }
        }
    }

    fn slot(&mut self, _: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let strains = strain::shown(&self.quiet(cx), &self.here.read(cx).snap.strains, now());
        let rows: Vec<_> = strains.iter().map(|s| self.row(s, cx)).collect();
        (!rows.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(4.))
                .p(px(8.))
                .children(rows)
                .into_any_element()
        })
    }
}

impl Strains {
    fn quiet(&self, cx: &Context<Self>) -> String {
        self.here.read(cx).prefs.own::<Own>(ID).quiet
    }

    fn hide(&self, id: &str, until: u64, cx: &mut Context<Self>) {
        let quiet = strain::hide(&self.quiet(cx), id, until);
        self.no_menu(cx);
        self.remember(ID, &Own { quiet }, cx);
    }

    fn menu_of(&self, id: &str, name: &str, cx: &Context<Self>) -> AnyElement {
        let choices = [
            ("Hide until it is over", 0),
            ("Hide for an hour", HOUR),
            ("Hide for a day", 24 * HOUR),
        ];
        let rows = choices.map(|(label, secs)| {
            let id = id.to_owned();
            item(label, None, label, false, cx).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                let until = if secs == 0 { 0 } else { now().saturating_add(secs) };
                this.hide(&id, until, cx);
            }))
        });
        let body = menu(190., cx).children(rows);
        popover("strain-menu", Side::AboveRight, body, self.closer(name), cx)
    }

    fn row(&self, strain: &Strain, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let own = format!("strain-{}", strain.id);
        let opens = own.clone();
        let hide = icon_button(format!("hide-{own}"), Icon::Close, "Hide", cx)
            .size(px(22.))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_menu(opens.clone(), cx);
            }));
        div()
            .id(own.clone())
            .relative()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(10.))
            .pr(px(5.))
            .py(px(6.))
            .rounded(px(9.))
            .bg(alpha(t.warn, 0.09))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.go("diagnostics", cx)))
            .child(icon(Icon::Alert, 14., t.warn))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(12.5)).text_color(t.warn).child(strain.text.clone()))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.muted)
                            .child(strain.about.clone()),
                    ),
            )
            .child(hide)
            .when(self.menu(&own, cx), |s| s.child(self.menu_of(&strain.id, &own, cx)))
    }
}
