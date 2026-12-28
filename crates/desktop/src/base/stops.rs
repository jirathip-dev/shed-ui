use shed_ui_core::Glyph;
use shed_ui_core::menu::SETTINGS;
use shed_ui_core::page::Stop;
use shed_ui_kit::Icon;

fn head(place: &str) -> &str {
    match place.split('/').next().unwrap_or(place) {
        "speech" => "app/voice",
        "computer" | "far" => "machines",
        "tasks" | "log" => "diagnostics",
        "writing" => "source",
        head => head,
    }
}

pub(crate) fn covers(stop: &Stop, place: &str) -> bool {
    let head = head(place);
    stop.place == place || stop.place == head || stop.place.strip_suffix('s') == Some(head)
}

pub(crate) fn of_machines(place: &str) -> bool {
    matches!(head(place), "machines" | "machine")
}

/// Whether a page belongs to the settings. The machines are listed there too, but have a place of their own.
pub fn inside(place: &str) -> bool {
    !of_machines(place) && (matches!(head(place), "app" | "app/voice") || SETTINGS.iter().any(|s| covers(s, place)))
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
    use shed_ui_core::menu::MAIN;

    #[test]
    fn a_detail_page_belongs_to_its_list() {
        let owner = |place: &str| {
            let all = MAIN.iter().chain(SETTINGS.iter());
            all.filter(|s| covers(s, place)).map(|s| s.place).collect::<Vec<_>>()
        };
        assert_eq!(owner("pull/shop/4/files"), ["pulls"]);
        assert_eq!(owner("account/claude"), ["accounts"]);
        assert_eq!(owner("usage/week"), ["usage"]);
        assert_eq!(owner("source"), ["source"]);
        assert_eq!(owner("log/warnings"), ["diagnostics"]);
    }

    #[test]
    fn settings_hold_their_detail_pages() {
        for place in [
            "app/devices",
            "speech",
            "writing",
            "threads",
            "account/claude",
            "project/shop",
        ] {
            assert!(inside(place), "{place}");
        }
        for place in ["pulls", "pull/shop/4", "usage", "schedule/2"] {
            assert!(!inside(place), "{place}");
        }
    }

    #[test]
    fn the_machines_and_the_pages_below_them_keep_the_threads_beside_them() {
        for place in ["machines", "machine/m1", "computer/c1", "far/c1/t1"] {
            assert!(of_machines(place) && !inside(place), "{place}");
        }
        assert!(!of_machines("account/claude"));
    }
}
