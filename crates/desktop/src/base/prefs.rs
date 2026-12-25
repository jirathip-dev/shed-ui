use std::collections::BTreeMap;
use std::path::PathBuf;

use gpui::{App, Global};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use shed_ui_core::timeline::Noise;
use shed_ui_kit::Appearance;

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

/// What the file says, for the other windows.
#[derive(Clone)]
pub struct Saved(pub Prefs);

impl Global for Saved {}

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
        let text = std::fs::read(folder().join("desktop.json")).unwrap_or_default();
        let mut prefs: Self = serde_json::from_slice(&text).unwrap_or_default();
        prefs.sidebar = prefs.sidebar.clamp(208., 420.);
        prefs.panel = prefs.panel.clamp(320., 1_200.);
        prefs
    }

    pub fn save(&self, cx: &mut App) {
        if cx.try_global::<Saved>().is_some_and(|saved| saved.0 == *self) {
            return;
        }
        cx.set_global(Saved(self.clone()));
        if let Ok(text) = serde_json::to_vec_pretty(self) {
            std::fs::write(folder().join("desktop.json"), text).ok();
        }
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
