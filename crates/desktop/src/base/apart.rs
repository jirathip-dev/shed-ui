use std::collections::BTreeMap;

use gpui::{AnyWindowHandle, App, BorrowAppContext as _, Global};

/// Which threads have a window of their own, and which window has the list.
#[derive(Default)]
pub struct Apart {
    pub main: Option<AnyWindowHandle>,
    pub alone: BTreeMap<String, AnyWindowHandle>,
}

impl Global for Apart {}

pub(crate) fn own_window(thread: &str, cx: &App) -> Option<AnyWindowHandle> {
    cx.try_global::<Apart>()?.alone.get(thread).copied()
}

pub(crate) fn main_window(cx: &App) -> Option<AnyWindowHandle> {
    cx.try_global::<Apart>()?.main
}

pub(crate) fn arrange<R>(change: impl FnOnce(&mut Apart) -> R, cx: &mut App) -> R {
    cx.default_global::<Apart>();
    cx.update_global(|apart: &mut Apart, _| change(apart))
}
