use gpui::{Context, Entity, Subscription};

/// Let go of what `shared` holds when the root of its window is gone, so that nothing in it lives on or listens.
pub fn ends_with<R: 'static, S: 'static>(shared: &Entity<S>, cut: fn(&mut S), cx: &Context<R>) -> Subscription {
    let shared = shared.clone();
    cx.on_release(move |_, cx| shared.update(cx, |shared, _| cut(shared)))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::prelude::*;
    use gpui::{Empty, Global, TestAppContext, Window};

    use super::*;

    #[derive(Default)]
    struct Desk;

    impl Global for Desk {}

    #[derive(Default)]
    struct Shared {
        parts: Vec<Entity<Listens>>,
    }

    struct Listens {
        _shared: Entity<Shared>,
        _held: Subscription,
    }

    struct Root {
        _held: Option<Subscription>,
    }

    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            Empty
        }
    }

    fn heard_after_the_window_closed(cx: &mut TestAppContext, cut: fn(&mut Shared)) -> usize {
        let heard = Rc::new(Cell::new(0));
        let count = Rc::clone(&heard);
        let window = cx.add_window(move |_, cx| {
            let shared = cx.new(|_| Shared::default());
            let part = cx.new(|cx| Listens {
                _shared: shared.clone(),
                _held: cx.observe_global::<Desk>(move |_, _| count.set(count.get() + 1)),
            });
            shared.update(cx, |shared, _| shared.parts.push(part));
            Root {
                _held: Some(ends_with(&shared, cut, cx)),
            }
        });
        cx.update(|cx| cx.set_global(Desk));
        assert_eq!(heard.get(), 1);
        window.update(cx, |_, window, _| window.remove_window()).unwrap();
        cx.run_until_parked();
        cx.update(|cx| cx.set_global(Desk));
        heard.get() - 1
    }

    #[gpui::test]
    fn a_closed_window_no_longer_listens(cx: &mut TestAppContext) {
        assert_eq!(heard_after_the_window_closed(cx, |shared| shared.parts.clear()), 0);
    }

    #[gpui::test]
    fn without_the_cut_it_would(cx: &mut TestAppContext) {
        assert_eq!(heard_after_the_window_closed(cx, |_| ()), 1);
    }
}
