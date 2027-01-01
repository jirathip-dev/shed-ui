use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::{App, Global, Image, ImageFormat, ImageSource};
use shed_ui_core::Agent;
use shed_ui_core::applet::unfold;
use shed_ui_kit::Theme;

#[derive(Default)]
struct Faces {
    day_night_by_agent: BTreeMap<String, [Arc<Image>; 2]>,
    images: BTreeMap<String, Arc<Image>>,
}

impl Global for Faces {}

pub(crate) fn keep(agents: &[Agent], cx: &mut App) {
    let mut old = std::mem::take(&mut cx.default_global::<Faces>().images);
    let mut next = Faces::default();
    let mut read = |packed: &str| {
        if let Some(image) = next.images.get(packed) {
            return Some(Arc::clone(image));
        }
        let image = match old.remove(packed) {
            Some(kept) => kept,
            None => Arc::new(Image::from_bytes(ImageFormat::Png, unfold(packed)?)),
        };
        next.images.insert(packed.to_owned(), Arc::clone(&image));
        Some(image)
    };
    for agent in agents {
        if let Some(icon) = &agent.icon
            && let Some(day) = read(icon.on(false))
            && let Some(night) = read(icon.on(true))
        {
            next.day_night_by_agent.insert(agent.id.clone(), [day, night]);
        }
    }
    for image in old.into_values() {
        if !next.images.values().any(|kept| kept.id == image.id) {
            ImageSource::from(image).remove_asset(cx);
        }
    }
    cx.set_global(next);
}

pub(crate) fn face(agent: &str, cx: &App) -> Option<Arc<Image>> {
    let [day, night] = cx.try_global::<Faces>()?.day_night_by_agent.get(agent)?;
    Some(Arc::clone(if Theme::of(cx).dark { night } else { day }))
}
