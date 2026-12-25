use std::sync::Arc;

use gpui::prelude::*;
use gpui::{ImageSource, Img, ObjectFit, RenderImage, img};

/// A picture that is seen whole in the middle of its parent, which has to be `relative`.
#[must_use]
pub fn whole(picture: Arc<RenderImage>) -> Img {
    img(ImageSource::Render(picture))
        .object_fit(ObjectFit::Contain)
        .absolute()
        .inset_0()
        .size_full()
}

#[cfg(test)]
mod tests {
    use gpui::{Image, ImageFormat, TestAppContext, div, point, px, size};

    use super::*;

    #[gpui::test]
    fn a_tall_picture_stays_inside_its_parent(cx: &mut TestAppContext) {
        let cx = cx.add_empty_window();
        let tall =
            b"<svg xmlns='http://www.w3.org/2000/svg' width='54' height='120'><rect width='9' height='9'/></svg>";
        let render = cx.update(|_, cx| cx.svg_renderer());
        let picture = Image::from_bytes(ImageFormat::Svg, tall.to_vec())
            .to_image_data(render)
            .unwrap();
        let room = size(px(400.), px(600.));
        cx.draw(point(px(0.), px(0.)), room, |_, _| {
            let shown = whole(picture).debug_selector(|| "picture".into());
            let parent = div().relative().size_full().child(shown);
            let area = div().flex().flex_1().min_h_0().p(px(10.)).child(parent);
            div().flex().flex_col().size_full().child(div().h(px(40.))).child(area)
        });
        let found = cx.debug_bounds("picture").unwrap();
        assert_eq!(found.origin, point(px(10.), px(50.)));
        assert_eq!(found.size, size(px(380.), px(540.)));
    }
}
