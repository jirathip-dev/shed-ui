use gpui::prelude::*;
use gpui::{Div, StyleRefinement};

/// Change the look of `base` while a `T` is dragged over the group it stands in.
#[must_use]
pub fn over_group<T: 'static>(
    base: Div,
    group: &'static str,
    look: impl FnOnce(StyleRefinement) -> StyleRefinement,
) -> Div {
    base.group("over").group_drag_over::<T>(group, look)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::{Context, Empty, Modifiers, MouseButton, Styled, TestAppContext, Window, canvas, div, point, px};

    use super::*;

    struct Load;

    impl Render for Load {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            Empty
        }
    }

    struct Page {
        helped: bool,
        shown: Rc<Cell<bool>>,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let shown = Rc::clone(&self.shown);
            shown.set(false);
            let sign = canvas(|_, _, _| (), move |_, (), _, _| shown.set(true)).size_full();
            let hint = div().absolute().size_full().invisible();
            let hint = if self.helped {
                over_group::<Load>(hint, "field", Styled::visible)
            } else {
                hint.group_drag_over::<Load>("field", Styled::visible)
            };
            let from = div().id("from").size(px(50.));
            div()
                .size_full()
                .child(from.on_drag(Load, |_, _, _, cx| cx.new(|_| Load)))
                .child(div().group("field").relative().size(px(100.)).child(hint.child(sign)))
        }
    }

    fn shown_while_dragged_over(cx: &mut TestAppContext, helped: bool) -> [bool; 3] {
        let shown = Rc::new(Cell::new(false));
        let own = Rc::clone(&shown);
        let (_, cx) = cx.add_window_view(move |_, _| Page { helped, shown: own });
        let mut go = |x: f32, y: f32| {
            for _ in 0..2 {
                cx.simulate_mouse_move(point(px(x), px(y)), MouseButton::Left, Modifiers::default());
            }
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            shown.get()
        };
        let before = go(20., 90.);
        cx.simulate_mouse_down(point(px(20.), px(20.)), MouseButton::Left, Modifiers::default());
        let mut go = |x: f32, y: f32| {
            for _ in 0..2 {
                cx.simulate_mouse_move(point(px(x), px(y)), MouseButton::Left, Modifiers::default());
            }
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            shown.get()
        };
        [before, go(30., 30.), go(20., 90.)]
    }

    #[gpui::test]
    fn the_look_changes_only_while_something_is_dragged_there(cx: &mut TestAppContext) {
        assert_eq!(shown_while_dragged_over(cx, true), [false, false, true]);
    }

    #[gpui::test]
    fn without_the_help_nothing_would_change(cx: &mut TestAppContext) {
        assert_eq!(shown_while_dragged_over(cx, false), [false; 3]);
    }
}
