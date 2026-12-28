use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use gpui::{App, Global};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use shed_ui_core::timeline::Noise;
use shed_ui_kit::Appearance;

const FILE: &str = "desktop.json";

/// What this window remembers for itself; everything shared lives in the service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub appearance: String,
    pub sidebar: f32,
    pub panel: f32,
    pub sidebar_open: bool,
    pub details_open: bool,
    pub changes: Changes,
    pub noise: Noise,
    /// The shortcuts that were changed.
    pub keys: BTreeMap<String, String>,
    #[serde(flatten)]
    own: Map<String, Value>,
}

/// How changes look, in the panel and in pull requests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Changes {
    /// Those of white space are left out.
    pub calm: bool,
    /// Blue and orange, for eyes that take green for red.
    pub blue: bool,
}

/// An edge that can be dragged to change a width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Sidebar,
    Panel,
}

/// What was saved last, for every window. It holds also when the file could not be written.
#[derive(Clone)]
pub struct Saved {
    pub prefs: Prefs,
    /// Why the file does not say so yet.
    pub trouble: Option<String>,
    /// The person knows of the trouble.
    pub told: bool,
}

impl Global for Saved {}

impl Saved {
    fn after(before: Option<&Self>, prefs: Prefs, written: std::io::Result<()>) -> Self {
        let trouble = written.err().map(|e| e.to_string());
        let told = trouble.is_some() && before.is_some_and(|b| b.told);
        Self { prefs, trouble, told }
    }

    /// Why the settings are not on the disk, once until they are again.
    pub fn tell(&mut self) -> Option<String> {
        let why = self.trouble.clone().filter(|_| !self.told);
        self.told |= why.is_some();
        why
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            appearance: "system".into(),
            sidebar: 264.,
            panel: 520.,
            sidebar_open: true,
            details_open: true,
            changes: Changes::default(),
            noise: Noise::default(),
            keys: BTreeMap::new(),
            own: Map::new(),
        }
    }
}

/// The folder the service and the app keep their data in.
pub fn folder() -> PathBuf {
    let given = std::env::var_os("SHED_UI_DATA").map(PathBuf::from);
    given.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".shed-ui"))
}

impl Prefs {
    pub fn load() -> Self {
        Self::read(&folder())
    }

    /// What was saved last, also when it is not on the disk.
    pub fn current(cx: &App) -> Self {
        let saved = cx.try_global::<Saved>().map(|saved| saved.prefs.clone());
        saved.unwrap_or_else(Self::load)
    }

    fn read(folder: &Path) -> Self {
        let text = std::fs::read(folder.join(FILE)).unwrap_or_default();
        let mut prefs: Self = serde_json::from_slice(&text).unwrap_or_default();
        prefs.sidebar = prefs.sidebar.clamp(208., 420.);
        prefs.panel = prefs.panel.clamp(320., 1_200.);
        prefs
    }

    pub fn save(&self, cx: &mut App) {
        let before = cx.try_global::<Saved>();
        if before.is_some_and(|saved| saved.trouble.is_none() && saved.prefs == *self) {
            return;
        }
        let saved = Saved::after(before, self.clone(), self.write(&folder()));
        cx.set_global(saved);
    }

    fn write(&self, folder: &Path) -> std::io::Result<()> {
        let half = folder.join(format!("{FILE}.new"));
        let mut file = std::fs::File::create(&half)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.sync_all()?;
        std::fs::rename(half, folder.join(FILE))
    }

    /// What was saved last, by any window, with the widths of this one, which are saved when a drag ends.
    #[must_use]
    pub fn newest(&self, saved: Option<&Self>) -> Self {
        let mut newest = saved.unwrap_or(self).clone();
        (newest.sidebar, newest.panel) = (self.sidebar, self.panel);
        newest
    }

    /// These as another window saved them, but for the width that is dragged in this one.
    #[must_use]
    pub fn taking(&self, saved: &Self, dragged: Option<Edge>) -> Self {
        let mut taken = saved.clone();
        match dragged {
            Some(Edge::Sidebar) => taken.sidebar = self.sidebar,
            Some(Edge::Panel) => taken.panel = self.panel,
            None => {}
        }
        taken
    }

    pub fn appearance(&self) -> Appearance {
        match self.appearance.as_str() {
            "light" => Appearance::Light,
            "dark" => Appearance::Dark,
            _ => Appearance::System,
        }
    }

    /// A feature's own part. Files from before each feature had one keep everything at the top.
    pub fn own<T: DeserializeOwned + Default>(&self, id: &str) -> T {
        let part = self.own.get(id).filter(|v| v.is_object()).cloned();
        let part = part.unwrap_or_else(|| Value::Object(self.own.clone()));
        serde_json::from_value(part).unwrap_or_default()
    }

    pub fn keep(&mut self, id: &str, part: &impl Serialize) {
        if let Ok(part) = serde_json::to_value(part) {
            self.own.insert(id.to_owned(), part);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default, Serialize, Deserialize)]
    #[serde(default)]
    struct Voice {
        pace: f32,
        language: String,
    }

    #[test]
    fn a_change_never_starts_from_an_old_copy() {
        let mut old = Prefs::default();
        old.keep("composer", &["first"]);
        let mut saved = old.clone();
        saved.keep("composer", &["second", "first"]);
        saved.sidebar = 300.;
        old.sidebar = 240.;
        let newest = old.newest(Some(&saved));
        assert_eq!((newest.sidebar, &newest.own), (240., &saved.own));
        assert_eq!(old.newest(None), old);
    }

    #[test]
    fn a_width_that_is_dragged_stays_when_another_window_saves() {
        let own = Prefs {
            sidebar: 350.,
            panel: 700.,
            ..Prefs::default()
        };
        let mut saved = Prefs::default();
        saved.keep("composer", &["put aside"]);
        let widths = |dragged| {
            let taken = own.taking(&saved, dragged);
            assert_eq!(taken.own, saved.own);
            (taken.sidebar, taken.panel)
        };
        assert_eq!(widths(Some(Edge::Sidebar)), (350., 520.));
        assert_eq!(widths(Some(Edge::Panel)), (264., 700.));
        assert_eq!(widths(None), (264., 520.));
    }

    fn place(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("shed-ui-prefs-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_write_that_fails_leaves_the_file_whole() {
        let dir = place("whole");
        let mut prefs = Prefs {
            sidebar: 300.,
            ..Prefs::default()
        };
        prefs.write(&dir).unwrap();
        std::fs::create_dir(dir.join("desktop.json.new")).unwrap();
        prefs.sidebar = 400.;
        assert!(prefs.write(&dir).is_err());
        assert_eq!(Prefs::read(&dir).sidebar, 300.);
        std::fs::remove_dir(dir.join("desktop.json.new")).unwrap();
        prefs.write(&dir).unwrap();
        assert_eq!(Prefs::read(&dir), prefs);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_that_is_being_written_never_stands_in_for_the_whole_one() {
        let dir = place("half");
        let prefs = Prefs::default();
        prefs.write(&dir).unwrap();
        let old = std::fs::File::open(dir.join(FILE)).unwrap();
        let wide = Prefs {
            sidebar: 400.,
            ..Prefs::default()
        };
        wide.write(&dir).unwrap();
        let before: Prefs = serde_json::from_reader(old).unwrap();
        assert_eq!((before, Prefs::read(&dir)), (prefs, wide));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_disk_that_takes_nothing_is_told_once_until_it_does_again() {
        let full = || Err(std::io::Error::other("full"));
        let next = |before: &Saved, written| Saved::after(Some(before), Prefs::default(), written);
        let mut saved = Saved::after(None, Prefs::default(), full());
        assert_eq!((saved.tell().as_deref(), saved.tell()), (Some("full"), None));
        saved = next(&saved, full());
        assert_eq!((saved.trouble.is_some(), saved.tell()), (true, None));
        saved = next(&saved, Ok(()));
        assert_eq!(saved.tell(), None);
        assert!(next(&saved, full()).tell().is_some());
    }

    #[test]
    fn a_feature_reads_its_part_and_the_older_flat_file() {
        let mut prefs: Prefs = serde_json::from_str(r#"{"sidebar":300.0,"pace":1.5,"language":"th"}"#).unwrap();
        let mut voice: Voice = prefs.own("voice");
        assert_eq!((prefs.sidebar, voice.pace, voice.language.as_str()), (300., 1.5, "th"));
        voice.pace = 2.;
        prefs.keep("voice", &voice);
        let again: Prefs = serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(again.own::<Voice>("voice").pace, 2.);
        assert_eq!(again.sidebar, 300.);
    }
}
