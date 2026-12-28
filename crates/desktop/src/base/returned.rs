use gpui::{App, Global};

use super::apart::main_window;
use super::stash::{Stashed, put_aside};

/// A message that came back, because it was refused or taken back, with why.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Back {
    /// The thread it was written in; none: it is only put aside.
    pub thread: Option<String>,
    pub text: String,
    /// The name of each file and what the service calls it.
    pub files: Vec<(String, String)>,
    /// The name and the path of each file that did not get there.
    pub lost: Vec<(String, String)>,
    pub why: Option<String>,
    /// It is in the stash already, and only has to be told.
    pub aside: bool,
}

/// The messages that came back and are not in a field yet, whatever window they came from.
#[derive(Default)]
pub struct Returned(pub Vec<Back>);

impl Global for Returned {}

pub(crate) fn give_back(mut back: Back, cx: &mut App) {
    if main_window(cx).is_none() {
        let one = Stashed {
            text: std::mem::take(&mut back.text),
            files: std::mem::take(&mut back.files),
            lost: std::mem::take(&mut back.lost),
        };
        put_aside(one, cx);
        (back.thread, back.aside) = (None, true);
    }
    cx.default_global::<Returned>().0.push(back);
}
