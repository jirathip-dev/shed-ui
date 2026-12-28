use std::sync::{Arc, LazyLock};

use gpui::prelude::*;
use gpui::{App, Image, ImageFormat, Img, img, px};

use crate::Theme;

fn read(svg: &[u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg.to_vec()))
}

static DARK: LazyLock<Arc<Image>> = LazyLock::new(|| read(include_bytes!("../../../apple/icon-small.svg")));
static LIGHT: LazyLock<Arc<Image>> = LazyLock::new(|| read(include_bytes!("../../../apple/icon-small-light.svg")));

/// The shed with the kookaburra, drawn for less than 48 points.
#[must_use]
pub fn logo(size: f32, cx: &App) -> Img {
    let art = if Theme::of(cx).dark { &DARK } else { &LIGHT };
    img(Arc::clone(art)).size(px(size)).flex_none().rounded(px(size * 0.24))
}
