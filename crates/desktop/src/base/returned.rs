use gpui::{App, Global};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::apart::main_window;
use super::prefs::Prefs;

const ID: &str = "returned";

/// A message that came back, because it was refused or taken back, with why.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Back {
    /// The thread it was written in; none: it is only put aside.
    pub thread: Option<String>,
    pub text: String,
    /// The name of each file and what the service calls it.
    pub files: Vec<(String, String)>,
    pub why: Option<String>,
}

/// The messages that came back and are not in a field yet, whatever window they came from.
#[derive(Default)]
pub struct Returned(pub Vec<Back>);

impl Global for Returned {}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    waiting: Vec<Back>,
}

pub(crate) fn give_back(back: Back, cx: &mut App) {
    if main_window(cx).is_some() {
        cx.default_global::<Returned>().0.push(back);
        return;
    }
    let mut prefs = Prefs::current(cx);
    lay_down(&mut prefs, back);
    prefs.save(cx);
}

fn lay_down(prefs: &mut Prefs, back: Back) {
    let mut kept: Kept = prefs.own(ID);
    kept.waiting.push(back);
    prefs.keep(ID, &kept);
}

/// The messages that came back while there was no main window, the oldest first.
pub fn waiting(prefs: &Prefs) -> Vec<Back> {
    prefs.own::<Kept>(ID).waiting
}

/// Put them into a feature's own part, all in this one change of the settings.
pub fn hand_over<T>(prefs: &mut Prefs, id: &str, put: impl Fn(&mut T, &Back)) -> Vec<Back>
where
    T: Serialize + DeserializeOwned + Default,
{
    let (all, mut own) = (waiting(prefs), prefs.own::<T>(id));
    for back in &all {
        put(&mut own, back);
    }
    prefs.keep(id, &own);
    prefs.keep(ID, &Kept::default());
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn back(text: &str) -> Back {
        Back {
            text: text.into(),
            files: vec![("plan.png".into(), "f1".into())],
            why: Some("offline".into()),
            ..Back::default()
        }
    }

    #[test]
    fn what_comes_back_without_a_main_window_outlives_the_app_and_is_taken_once() {
        #[derive(Default, Serialize, Deserialize)]
        #[serde(default)]
        struct Own {
            stash: Vec<String>,
        }
        let mut prefs = Prefs::default();
        let stash = vec!["Before".to_owned()];
        prefs.keep("composer", &Own { stash });
        lay_down(&mut prefs, back("One"));
        lay_down(&mut prefs, back("Two"));
        let file = serde_json::to_string(&prefs).unwrap();
        let mut again: Prefs = serde_json::from_str(&file).unwrap();
        assert_eq!(waiting(&again), [back("One"), back("Two")]);
        let put = |own: &mut Own, back: &Back| own.stash.insert(0, back.text.clone());
        assert_eq!(hand_over(&mut again, "composer", put), [back("One"), back("Two")]);
        assert_eq!(again.own::<Own>("composer").stash, ["Two", "One", "Before"]);
        assert_eq!(waiting(&again), []);
        assert_eq!(hand_over(&mut again, "composer", put), []);
        lay_down(&mut again, back("Three"));
        assert_eq!(waiting(&again), [back("Three")]);
    }

    #[test]
    fn a_file_from_before_has_nothing_that_waits() {
        let prefs: Prefs = serde_json::from_str(r#"{"sidebar":300.0,"stash":[{"text":"Old"}]}"#).unwrap();
        assert_eq!(waiting(&prefs), []);
    }
}
