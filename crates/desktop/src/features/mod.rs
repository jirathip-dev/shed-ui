mod alerts;
mod apart;
mod around;
mod aside;
mod boards;
mod browser;
mod chat;
mod composer;
mod devices;
mod far;
mod files;
mod fork;
mod glass;
mod guests;
mod limits;
mod linked;
mod pages;
mod palette;
mod projects;
mod publish;
mod review;
mod settings;
mod ship;
mod sidebar;
mod sketches;
mod snaps;
mod strains;
mod terminal;
mod voice;
mod welcome;

use crate::base::feature::Feature;

pub(crate) static FEATURES: &[Feature] = &[
    alerts::FEATURE,
    apart::FEATURE,
    around::FEATURE,
    aside::FEATURE,
    boards::FEATURE,
    browser::FEATURE,
    chat::FEATURE,
    composer::FEATURE,
    devices::FEATURE,
    far::FEATURE,
    files::FEATURE,
    fork::FEATURE,
    glass::FEATURE,
    guests::FEATURE,
    limits::FEATURE,
    linked::FEATURE,
    pages::FEATURE,
    palette::FEATURE,
    projects::FEATURE,
    publish::FEATURE,
    review::FEATURE,
    settings::FEATURE,
    ship::FEATURE,
    sidebar::FEATURE,
    sketches::FEATURE,
    snaps::FEATURE,
    strains::FEATURE,
    terminal::FEATURE,
    voice::FEATURE,
    welcome::FEATURE,
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    use gpui::Keystroke;

    use super::FEATURES;
    use crate::base::feature::{keys, pages, panels, slashes};

    #[test]
    fn every_shortcut_is_valid_and_used_once() {
        let (mut ids, mut used, mut ranks) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        for key in keys(FEATURES) {
            assert!(Keystroke::parse(key.usual).is_ok(), "{}", key.id);
            assert!(ids.insert(key.id), "{}", key.id);
            assert!(used.insert(key.usual), "{} is used twice", key.usual);
            assert!(ranks.insert(key.rank), "{} has another shortcut's rank", key.id);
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
}
