use shed_ui_kit::FieldEvent;

/// What to do after a key in the field above a list of choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pressed {
    Take,
    Leave,
    Stay,
}

/// Move the marked place `at` in a list of `count` choices, round at both ends.
pub fn pressed(event: FieldEvent, at: &mut usize, count: usize) -> Pressed {
    let count = count.max(1);
    match event {
        FieldEvent::Changed => *at = 0,
        FieldEvent::Move(true) => *at = (*at + 1) % count,
        FieldEvent::Move(false) => *at = (*at + count - 1) % count,
        FieldEvent::Submit => return Pressed::Take,
        FieldEvent::Escape => return Pressed::Leave,
        FieldEvent::Focused | FieldEvent::Files | FieldEvent::Take => {}
    }
    Pressed::Stay
}

/// Whether a name holds every word of `query`.
pub fn hits(query: &str, name: &str) -> bool {
    let name = name.to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| name.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_goes_round_and_starts_again_with_other_words() {
        let mut at = 0;
        let mut go = |event, count| (pressed(event, &mut at, count), at);
        assert_eq!(go(FieldEvent::Move(false), 3), (Pressed::Stay, 2));
        assert_eq!(go(FieldEvent::Move(true), 3), (Pressed::Stay, 0));
        assert_eq!(go(FieldEvent::Move(true), 3), (Pressed::Stay, 1));
        assert_eq!(go(FieldEvent::Submit, 3), (Pressed::Take, 1));
        assert_eq!(go(FieldEvent::Changed, 0), (Pressed::Stay, 0));
        assert_eq!(go(FieldEvent::Move(false), 0), (Pressed::Stay, 0));
        assert_eq!(go(FieldEvent::Escape, 0), (Pressed::Leave, 0));
    }

    #[test]
    fn every_word_has_to_be_in_the_name() {
        assert!(hits("laun PUT", "Put in Launch") && hits("", "Settle"));
        assert!(!hits("put away", "Put in Launch"));
    }
}
