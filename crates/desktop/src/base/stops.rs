use shed_ui_core::Glyph;
use shed_ui_core::menu::{self, Found, MAIN, SETTINGS};
use shed_ui_core::page::Stop;
use shed_ui_kit::Icon;

use crate::base::feature::{Feature, pages};

pub(crate) const OVERVIEW: &str = "app/settings";
pub(crate) const NOTICES: &str = "app/notifications";

pub(crate) fn of_machines(place: &str) -> bool {
    SETTINGS.iter().any(|s| s.place == "machines" && s.covers(place))
}

/// Whether a page belongs to the settings. The machines are listed there too, but have a place of their own.
pub fn inside(place: &str) -> bool {
    !of_machines(place) && (place.starts_with("app/") || SETTINGS.iter().any(|s| s.covers(place)))
}

pub(crate) fn up(place: &str) -> Option<&'static str> {
    (inside(place) && place != OVERVIEW).then_some(OVERVIEW)
}

pub(crate) fn listed(features: &'static [Feature], group: &str) -> Vec<&'static Stop> {
    let all = SETTINGS.iter().chain(pages(features));
    all.filter(|s| s.group == group && s.place != NOTICES).collect()
}

pub(crate) fn find(features: &'static [Feature], query: &str) -> Vec<Found> {
    let own = pages(features).filter(|s| s.hears(query)).map(|s| Found {
        name: s.name,
        within: "Settings",
        about: s.about,
        glyph: s.glyph,
        place: s.place,
    });
    menu::find(query).into_iter().chain(own).collect()
}

pub(crate) fn name(features: &'static [Feature], place: &str) -> Option<&'static str> {
    if place == OVERVIEW {
        return Some("Settings");
    }
    let exact = find(features, "").into_iter().find(|f| f.place == place);
    let mut all = MAIN.iter().chain(SETTINGS.iter());
    exact
        .map(|f| f.name)
        .or_else(|| all.find(|s| s.covers(place)).map(|s| s.name))
}

pub(crate) const fn glyph_icon(glyph: Glyph) -> Option<Icon> {
    Some(match glyph {
        Glyph::None => return None,
        Glyph::Agent => Icon::Spark,
        Glyph::Alert => Icon::Alert,
        Glyph::Archive => Icon::Archive,
        Glyph::Branch => Icon::Branch,
        Glyph::Chart => Icon::Chart,
        Glyph::Chat => Icon::Chat,
        Glyph::Check => Icon::Check,
        Glyph::Clock => Icon::Clock,
        Glyph::Flow => Icon::Flow,
        Glyph::Folder => Icon::Folder,
        Glyph::Gear => Icon::Gear,
        Glyph::Issue => Icon::Issue,
        Glyph::Key => Icon::Key,
        Glyph::Machine => Icon::Machine,
        Glyph::Person => Icon::Person,
        Glyph::Phone => Icon::Phone,
        Glyph::Pull => Icon::Pull,
        Glyph::Terminal => Icon::Terminal,
        Glyph::Tree => Icon::Tree,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_hold_their_detail_pages() {
        for place in [
            OVERVIEW,
            "app/devices",
            "speech",
            "writing",
            "threads",
            "account/claude",
            "project/shop",
            "more",
        ] {
            assert!(inside(place), "{place}");
        }
        for place in ["pulls", "pull/shop/4", "usage", "schedule/2"] {
            assert!(!inside(place), "{place}");
        }
    }

    #[test]
    fn the_machines_and_the_pages_below_them_keep_a_place_of_their_own() {
        for place in ["machines", "machine/m1", "computer/c1", "far/c1/t1"] {
            assert!(of_machines(place) && !inside(place), "{place}");
        }
        assert!(!of_machines("account/claude"));
    }

    #[test]
    fn every_setting_leads_back_to_the_overview() {
        assert_eq!((up("agents"), up("app/chat")), (Some(OVERVIEW), Some(OVERVIEW)));
        assert_eq!((up(OVERVIEW), up("machines"), up("pulls")), (None, None, None));
    }
}
