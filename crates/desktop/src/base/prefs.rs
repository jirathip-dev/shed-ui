use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use gpui::{App, Global};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use shed_ui_core::timeline::Noise;
use shed_ui_kit::Appearance;

use super::disk::write_whole;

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
    /// The thread that was open last in the main window, where the app opens.
    pub last: Option<String>,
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

/// What was saved last, for every window. It counts more than the file only while the file could not be written.
#[derive(Clone)]
pub struct Saved {
    pub prefs: Prefs,
    base: Option<Prefs>,
    /// Why the file does not say so yet.
    pub trouble: Option<String>,
    /// The person knows of the trouble.
    pub told: bool,
}

impl Global for Saved {}

impl Saved {
    fn after(before: Option<&Self>, prefs: Prefs, base: Option<Prefs>, written: std::io::Result<()>) -> Self {
        let trouble = written.err().map(|e| e.to_string());
        let told = trouble.is_some() && before.is_some_and(|b| b.told);
        Self {
            prefs,
            base,
            trouble,
            told,
        }
    }

    fn is_owed(&self) -> bool {
        self.trouble.is_some()
    }

    /// Why the settings are not on the disk, once until they are again.
    pub fn tell(&mut self) -> Option<String> {
        let why = self.trouble.clone().filter(|_| !self.told);
        self.told |= why.is_some();
        why
    }
}

fn merged(base: &Value, mine: &Value, theirs: &Value) -> Value {
    match (base, mine, theirs) {
        _ if mine == base => theirs.clone(),
        _ if theirs == base => mine.clone(),
        (Value::Object(base), Value::Object(mine), Value::Object(theirs)) => {
            let part = |of: &Map<String, Value>, key: &String| of.get(key).cloned().unwrap_or_default();
            let keys: BTreeSet<&String> = mine.keys().chain(theirs.keys()).collect();
            let all = keys.into_iter().map(|key| {
                let one = merged(&part(base, key), &part(mine, key), &part(theirs, key));
                (key.clone(), one)
            });
            Value::Object(all.filter(|(_, one)| !one.is_null()).collect())
        }
        (Value::Array(base), Value::Array(mine), Value::Array(theirs)) => {
            let new = theirs.iter().filter(|one| !base.contains(one) && !mine.contains(one));
            let kept = mine.iter().filter(|one| !base.contains(one) || theirs.contains(one));
            Value::Array(new.chain(kept).cloned().collect())
        }
        _ => mine.clone(),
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
            last: None,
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
        Self::read(&folder()).unwrap_or_default()
    }

    /// The newest settings, which another copy of the app may have written.
    pub fn current(cx: &App) -> Self {
        Self::newer(cx.try_global::<Saved>(), || Self::read(&folder()))
    }

    fn newer(saved: Option<&Saved>, file: impl FnOnce() -> Option<Self>) -> Self {
        let kept = || saved.map(|saved| saved.prefs.clone());
        let owed = saved.is_some_and(Saved::is_owed);
        let file = if owed { None } else { file() };
        file.or_else(kept).unwrap_or_default()
    }

    fn read(folder: &Path) -> Option<Self> {
        let text = std::fs::read(folder.join(FILE)).ok()?;
        let mut prefs: Self = serde_json::from_slice(&text).ok()?;
        prefs.sidebar = prefs.sidebar.clamp(208., 420.);
        prefs.panel = prefs.panel.clamp(320., 1_200.);
        Some(prefs)
    }

    pub fn save(&self, cx: &mut App) {
        let before = cx.try_global::<Saved>();
        if before.is_some_and(|saved| saved.trouble.is_none() && saved.prefs == *self) {
            return;
        }
        let (prefs, base) = self.over(before, Self::read(&folder()));
        let written = prefs.write(&folder());
        let saved = Saved::after(before, prefs, base, written);
        cx.set_global(saved);
    }

    fn over(&self, before: Option<&Saved>, file: Option<Self>) -> (Self, Option<Self>) {
        let owed = before
            .filter(|saved| saved.is_owed())
            .and_then(|saved| saved.base.as_ref());
        let (Some(base), Some(file)) = (owed, &file) else {
            return (self.clone(), file);
        };
        let value = |prefs: &Self| serde_json::to_value(prefs).unwrap_or_default();
        let all = merged(&value(base), &value(self), &value(file));
        let prefs = serde_json::from_value(all).unwrap_or_else(|_| self.clone());
        (prefs, Some(file.clone()))
    }

    fn write(&self, folder: &Path) -> std::io::Result<()> {
        write_whole(folder, FILE, &serde_json::to_vec_pretty(self)?)
    }

    /// The newest settings with the widths of this window, which are saved when a drag ends.
    #[must_use]
    pub fn newest(&self, current: Self) -> Self {
        let mut newest = current;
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
    use super::super::disk::place;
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
        let newest = old.newest(saved.clone());
        assert_eq!((newest.sidebar, &newest.own), (240., &saved.own));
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

    #[test]
    fn the_file_counts_unless_a_write_is_still_owed() {
        let dir = place("prefs");
        let wide = |sidebar| Prefs {
            sidebar,
            ..Prefs::default()
        };
        let file = || Prefs::read(&dir);
        wide(300.).write(&dir).unwrap();
        let good = Saved::after(None, wide(400.), None, Ok(()));
        let owed = Saved::after(None, wide(400.), None, Err(std::io::Error::other("full")));
        let width = |saved| Prefs::newer(saved, file).sidebar;
        assert_eq!(
            [width(None), width(Some(&good)), width(Some(&owed))],
            [300., 300., 400.]
        );
        std::fs::write(dir.join(FILE), "{ broken").unwrap();
        assert_eq!([width(None), width(Some(&good))], [264., 400.]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_change_that_was_owed_goes_over_what_another_copy_saved_meanwhile() {
        #[derive(Default, Serialize, Deserialize)]
        #[serde(default)]
        struct Own {
            stash: Vec<String>,
            plain: bool,
        }
        let with = |stash: &[&str], plain, sidebar| {
            let mut prefs = Prefs {
                sidebar,
                ..Prefs::default()
            };
            let stash = stash.iter().map(|one| (*one).to_owned()).collect();
            prefs.keep("composer", &Own { stash, plain });
            prefs
        };
        let base = with(&["old", "taken"], false, 264.);
        let mine = with(&["mine", "old"], false, 300.);
        let theirs = with(&["theirs", "old", "taken"], true, 264.);
        let owed = Saved::after(None, mine.clone(), Some(base), Err(std::io::Error::other("full")));
        let (both, next) = mine.over(Some(&owed), Some(theirs.clone()));
        let own: Own = both.own("composer");
        assert_eq!(
            (own.stash, own.plain, both.sidebar),
            (vec!["theirs".into(), "mine".into(), "old".into()], true, 300.)
        );
        assert_eq!(next, Some(theirs.clone()));
        let good = Saved::after(None, mine.clone(), None, Ok(()));
        assert_eq!(mine.over(Some(&good), Some(theirs)).0, mine);
        assert_eq!(mine.over(Some(&owed), None).0, mine);
    }

    #[test]
    fn a_disk_that_takes_nothing_is_told_once_until_it_does_again() {
        let full = || Err(std::io::Error::other("full"));
        let next = |before: &Saved, written| Saved::after(Some(before), Prefs::default(), None, written);
        let mut saved = Saved::after(None, Prefs::default(), None, full());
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
