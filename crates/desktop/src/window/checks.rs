use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use gpui::Keystroke;

use crate::base::feature::{keys, offers, pages, panels, slashes};
use crate::base::letting::{Letting, letting, named};
use crate::features::FEATURES;

#[test]
fn every_shortcut_is_valid_and_used_once() {
    let (mut ids, mut used) = (BTreeSet::new(), BTreeSet::new());
    for key in keys(FEATURES) {
        assert!(Keystroke::parse(key.usual).is_ok(), "{}", key.id);
        assert!(ids.insert(key.id), "{}", key.id);
        assert!(used.insert(key.usual), "{} is used twice", key.usual);
    }
}

#[test]
fn return_in_search_only_opens_something_and_a_new_command_waits_to_be_let_in() {
    let shortcuts = keys(FEATURES).into_iter().map(|k| (k.action)().name());
    let offered = offers(FEATURES).into_iter().map(|o| (o.action)().name());
    let all: BTreeSet<&str> = shortcuts.chain(offered).collect();
    for name in named() {
        assert!(all.contains(name), "{name} is let in and does not exist");
    }
    let opens = [
        "Add", "Attach", "Back", "Find", "Forward", "Last", "Link", "Move", "New", "Next", "Open", "Pick", "Previous",
        "Prompt", "Search", "Seek", "Show",
    ];
    for name in all {
        let own = name.rsplit("::").next().unwrap();
        let known = opens.iter().any(|word| own.starts_with(word)) && name != "palette::OpenPalette";
        let lets = letting(name) == Letting::Return;
        assert!(!lets || known, "Return may not run {name}");
    }
    for panel in panels(FEATURES) {
        let toggles = keys(FEATURES).into_iter().filter(|k| k.id == panel.id);
        for key in toggles {
            assert_eq!(
                letting((key.action)().name()),
                Letting::Never,
                "{} is listed as a panel",
                key.id
            );
        }
    }
}

#[test]
fn pages_and_panels_have_their_own_names() {
    let places: Vec<_> = pages(FEATURES).map(|s| s.place).collect();
    assert_eq!(places.iter().collect::<BTreeSet<_>>().len(), places.len());
    assert!(places.iter().all(|p| p.starts_with("app/")));
    let panels: Vec<_> = panels(FEATURES).iter().map(|p| p.id).collect();
    assert_eq!(panels.iter().collect::<BTreeSet<_>>().len(), panels.len());
}

#[test]
fn a_command_belongs_to_one_feature() {
    let mut names = BTreeSet::new();
    assert!(slashes(FEATURES).all(|s| names.insert(s.name)));
}

fn inside(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).unwrap();
    entries.map(|e| e.unwrap().path()).collect()
}

#[test]
fn no_feature_uses_another_one() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/features");
    let entries = inside(&root);
    let names: Vec<_> = entries
        .iter()
        .map(|p| p.file_stem().unwrap().to_str().unwrap())
        .collect();
    let tops = entries.iter().filter(|p| !p.ends_with("mod.rs"));
    for top in tops.map(|p| if p.is_dir() { p.join("mod.rs") } else { p.clone() }) {
        let text = std::fs::read_to_string(&top).unwrap();
        for name in &names {
            assert!(
                !text.contains(&format!("super::{name}")),
                "{} uses {name}",
                top.display()
            );
        }
        assert!(!text.contains("super::{"), "{} hides what it uses", top.display());
    }
    assert_eq!(names.len(), FEATURES.len() + 1);
}
