use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{App, FontWeight, px};

use crate::theme::UI;

const KEPT: usize = 2_000;

#[derive(Default)]
struct Widths(HashMap<(u32, u32), HashMap<String, f32>>);

impl Widths {
    fn of(&mut self, text: &str, size: f32, weight: f32, measure: impl FnOnce() -> f32) -> f32 {
        let known = self.0.entry((size.to_bits(), weight.to_bits())).or_default();
        if let Some(width) = known.get(text) {
            return *width;
        }
        if known.len() >= KEPT {
            known.clear();
        }
        let width = measure();
        known.insert(text.to_owned(), width);
        width
    }
}

thread_local! {
    static WIDTHS: RefCell<Widths> = RefCell::default();
}

/// How wide one line of the interface font is. Each text is measured once.
pub fn breadth(text: &str, size: f32, weight: FontWeight, cx: &App) -> f32 {
    let measure = || {
        let system = cx.text_system();
        let mut face = gpui::font(UI);
        face.weight = weight;
        let id = system.resolve_font(&face);
        let chars = text.chars().map(|c| f32::from(system.layout_width(id, px(size), c)));
        chars.sum()
    };
    WIDTHS.with_borrow_mut(|widths| widths.of(text, size, weight.0, measure))
}

#[cfg(test)]
mod tests {
    use super::{KEPT, Widths};

    #[test]
    fn a_text_is_measured_once_for_each_size_and_weight() {
        let mut widths = Widths::default();
        let mut count = 0;
        let mut of = |text: &str, size, weight| {
            widths.of(text, size, weight, || {
                count += 1;
                size
            })
        };
        assert_eq!(
            [of("a", 11., 400.), of("a", 11., 400.), of("a", 12., 400.)],
            [11., 11., 12.]
        );
        of("a", 11., 500.);
        for n in 0..=KEPT {
            of(&n.to_string(), 11., 400.);
        }
        assert_eq!(count, 3 + KEPT + 1);
        assert!(widths.0.values().all(|known| known.len() <= KEPT));
    }
}
