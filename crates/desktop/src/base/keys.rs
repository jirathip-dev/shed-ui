use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::{App, KeyBinding, KeyBindingContextPredicate, Keystroke, OperatingSystem, actions};

use crate::base::feature::{Feature, Key, keys};
use crate::base::here::Here;

actions!(shed_ui, [Quit, CloseWindow, Dismiss, Save]);

const HERE: &str = "Workspace";

/// The keys in use for a shortcut.
pub fn current<'a>(key: &'a Key, own: &'a BTreeMap<String, String>) -> &'a str {
    let valid = |k: &&String| Keystroke::parse_with_os(k, OperatingSystem::Mac).is_ok();
    let given = own.get(key.id).filter(valid);
    given.map_or(key.usual, String::as_str)
}

pub(crate) fn keyed(here: &Here, id: &str) -> String {
    let key = keys(here.features).into_iter().find(|k| k.id == id);
    key.map_or_default(|k| shown(current(k, &here.prefs.keys)))
}

pub(crate) fn taken<'a>(all: &[&'a Key], keys: &str, own: &BTreeMap<String, String>, except: &str) -> Option<&'a Key> {
    let mut others = all.iter().filter(|k| k.id != except);
    others.find(|k| current(k, own) == keys).copied()
}

/// Set every shortcut again.
pub fn bind(features: &'static [Feature], own: &BTreeMap<String, String>, cx: &mut App) {
    cx.clear_key_bindings();
    shed_ui_kit::bind(cx);
    let here = KeyBindingContextPredicate::parse(HERE).ok().map(Rc::new);
    let keys = keys(features).into_iter().filter_map(|k| {
        let action = (k.action)();
        KeyBinding::load(current(k, own), action, here.clone(), false, None, cx).ok()
    });
    let keys: Vec<KeyBinding> = keys.collect();
    cx.bind_keys(keys);
    cx.bind_keys([
        KeyBinding::new("escape", Dismiss, Some("Workspace && !Terminal")),
        KeyBinding::new("cmd-c", shed_ui_kit::Copy, Some("Workspace && !Terminal && !Field")),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-q", Quit, None),
    ]);
}

/// `cmd-shift-e` as people see it on a Mac.
pub fn shown(keys: &str) -> String {
    let (held, last) = match keys.strip_suffix("--") {
        Some(held) => (held, "-"),
        None => keys.rsplit_once('-').unwrap_or(("", keys)),
    };
    let mut out = String::new();
    for (name, mark) in [("ctrl", '⌃'), ("alt", '⌥'), ("shift", '⇧'), ("cmd", '⌘')] {
        if held.split('-').any(|h| h == name) {
            out.push(mark);
        }
    }
    out + &match last {
        "enter" => "↩".to_owned(),
        "escape" => "esc".to_owned(),
        "up" => "↑".to_owned(),
        "down" => "↓".to_owned(),
        "left" => "←".to_owned(),
        "right" => "→".to_owned(),
        letter => letter.to_uppercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Key; 2] = [
        Key::new::<Save>("save", "Save", "cmd-s", 1),
        Key::new::<Dismiss>("diff", "Changes", "cmd-d", 2),
    ];

    #[test]
    fn own_keys_win_unless_they_are_nonsense() {
        let own = BTreeMap::from([
            ("save".to_owned(), "cmd-t".to_owned()),
            ("diff".to_owned(), "cmd-x-y-z".to_owned()),
        ]);
        let all: Vec<&Key> = ALL.iter().collect();
        assert_eq!(ALL.each_ref().map(|k| current(k, &own)), ["cmd-t", "cmd-d"]);
        assert_eq!(taken(&all, "cmd-t", &own, "diff").map(|k| k.id), Some("save"));
        assert!(taken(&all, "cmd-t", &own, "save").is_none());
    }

    #[test]
    fn keys_read_like_a_menu() {
        assert_eq!(shown("cmd-shift-e"), "⇧⌘E");
        assert_eq!(shown("ctrl--"), "⌃-");
        assert_eq!(shown("f5"), "F5");
    }
}
