use gpui::App;
use serde::{Deserialize, Serialize};
use shed_ui_core::keys;

use super::paper::{Paper, flush, paper};
use super::prefs::Prefs;

/// A prompt put aside for later.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stashed {
    pub text: String,
    /// The name of each file and what the service calls it.
    pub files: Vec<(String, String)>,
    /// The name and the path of each file that did not get there.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<(String, String)>,
}

impl Stashed {
    pub fn title(&self) -> String {
        let line = self.text.lines().find(|l| !l.trim().is_empty());
        let named = || {
            self.files
                .iter()
                .chain(&self.lost)
                .next()
                .map(|(name, _)| name.as_str())
        };
        line.or_else(named).unwrap_or("Empty").to_owned()
    }

    pub fn holds_key(&self) -> bool {
        !keys::within(&self.text).is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.files.is_empty() && self.lost.is_empty()
    }
}

pub(crate) fn take_one(stash: &mut Vec<Stashed>, wanted: &Stashed) -> Option<Stashed> {
    let at = stash.iter().position(|kept| kept == wanted)?;
    Some(stash.remove(at))
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Before {
    stash: Vec<Stashed>,
    waiting: Vec<Stashed>,
}

/// What the settings held before the stash had a file of its own.
pub fn before(prefs: &Prefs) -> Vec<Stashed> {
    let waiting = prefs.own::<Before>("returned").waiting.into_iter().rev();
    let all = waiting.chain(prefs.own::<Before>("composer").stash);
    all.filter(|one| !one.is_empty()).collect()
}

pub(crate) fn stashed(cx: &App) -> &[Stashed] {
    cx.try_global::<Paper>().map_or(&[], Paper::stash)
}

pub(crate) fn stash_moved(cx: &App) -> bool {
    cx.try_global::<Paper>().is_some_and(Paper::has_stash_file)
}

pub(crate) fn change_stash<T>(cx: &mut App, change: impl FnOnce(&mut Vec<Stashed>) -> T) -> T {
    let out = paper(cx).change_stash(change);
    flush(cx);
    out
}

pub(crate) fn put_aside(one: Stashed, cx: &mut App) {
    if !one.is_empty() {
        change_stash(cx, |stash| stash.insert(0, one));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_settings_held_is_found() {
        let text = r#"{"composer":{"stash":[{"text":"Old","files":[["a.png","u/a.png"]]}]},"returned":{"waiting":[{"thread":"t","text":"Back","why":"x"}]}}"#;
        let prefs: Prefs = serde_json::from_str(text).unwrap();
        let titles: Vec<String> = before(&prefs).iter().map(Stashed::title).collect();
        assert_eq!(titles, ["Back", "Old"]);
    }

    #[test]
    fn a_prompt_of_only_a_file_that_did_not_get_there_has_its_name() {
        let lost = Stashed {
            lost: vec![("film.mov".into(), "/film.mov".into())],
            ..Stashed::default()
        };
        assert_eq!((lost.title().as_str(), lost.is_empty()), ("film.mov", false));
        let mut stash = vec![lost.clone(), lost.clone()];
        assert_eq!((take_one(&mut stash, &lost), stash.len()), (Some(lost), 1));
    }
}
