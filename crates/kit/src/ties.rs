use gpui::{App, Context, Entity, Subscription, WeakEntity, Window};

/// Let go of what `shared` holds when the root of its window is gone, so that nothing in it lives on or listens.
pub fn ends_with<R: 'static, S: 'static>(shared: &Entity<S>, cut: fn(&mut S), cx: &Context<R>) -> Subscription {
    let shared = shared.clone();
    cx.on_release(move |_, cx| shared.update(cx, |shared, _| cut(shared)))
}

/// Let `target` do something once this step is over. It does not depend on who asks, such as a dialog that closes with it.
pub fn hand_on<T: 'static>(
    target: WeakEntity<T>,
    window: &Window,
    cx: &mut App,
    run: impl FnOnce(&mut T, &mut Window, &mut Context<T>) + 'static,
) {
    window.defer(cx, move |window, cx| {
        target.update(cx, |target, cx| run(target, window, cx)).ok();
    });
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

    struct Dialog;

    #[derive(Default)]
    struct Asker {
        dialog: Option<Entity<Dialog>>,
        done: usize,
    }

    impl Render for Asker {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            Empty
        }
    }

    type Ask = fn(WeakEntity<Asker>, &Window, &mut Context<Dialog>);

    fn done_by_a_dialog_that_closes(cx: &mut TestAppContext, ask: Ask) -> usize {
        let window = cx.add_window(|_, cx| Asker {
            dialog: Some(cx.new(|_| Dialog)),
            done: 0,
        });
        let own = window.root(cx).unwrap();
        window
            .update(cx, |this, window, cx| {
                let target = cx.weak_entity();
                if let Some(dialog) = this.dialog.take() {
                    dialog.update(cx, |_, cx| ask(target, window, cx));
                }
            })
            .unwrap();
        cx.run_until_parked();
        own.read_with(cx, |this, _| this.done)
    }

    #[gpui::test]
    fn what_a_dialog_hands_on_is_done_after_it_closed(cx: &mut TestAppContext) {
        let ask: Ask = |target, window, cx| hand_on(target, window, cx, |this, _, _| this.done += 1);
        assert_eq!(done_by_a_dialog_that_closes(cx, ask), 1);
    }

    #[gpui::test]
    fn what_hangs_on_the_dialog_itself_is_lost(cx: &mut TestAppContext) {
        let ask: Ask = |target, window, cx| {
            cx.defer_in(window, move |_, _, cx| {
                target.update(cx, |this, _| this.done += 1).ok();
            });
        };
        assert_eq!(done_by_a_dialog_that_closes(cx, ask), 0);
    }
}
