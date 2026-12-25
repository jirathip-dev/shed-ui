use serde::{Deserialize, Serialize};

use crate::graph::whole;

/// What a picture's sides are divided into, so a touch fits every size it is shown in.
pub const PARTS: u32 = 10_000;

/// The keys that do something other than write.
pub const KEYS: [&str; 9] = [
    "enter",
    "backspace",
    "delete",
    "tab",
    "escape",
    "up",
    "down",
    "left",
    "right",
];

/// A live picture a person can touch, such as the page an agent has open.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Glass {
    pub id: String,
    pub name: String,
    pub about: String,
    /// The buttons it has, such as `back`.
    pub buttons: Vec<String>,
    /// The page with its settings.
    pub place: Option<String>,
}

/// What a person does to a [`Glass`]. Places are in ten thousandths of its picture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "touch", rename_all = "snake_case")]
pub enum Touch {
    Tap { x: u32, y: u32 },
    Drag { x: u32, y: u32, to_x: u32, to_y: u32 },
    Write { text: String },
    Press { key: String },
}

impl Touch {
    /// Take in what comes right after this, when both can be done at once.
    pub fn join(&mut self, next: &Self) -> bool {
        match (self, next) {
            (Self::Write { text }, Self::Write { text: more }) => {
                text.push_str(more);
                true
            }
            (Self::Drag { to_x, to_y, .. }, Self::Drag { x, y, to_x: a, to_y: b }) => {
                let on = |now: &mut u32, from: u32, to: u32| *now = (*now + to).saturating_sub(from).min(PARTS);
                on(to_x, *x, *a);
                on(to_y, *y, *b);
                true
            }
            _ => false,
        }
    }
}

/// Where a point is on a picture, in [`PARTS`].
#[must_use]
pub fn part(at: f32, size: f32) -> u32 {
    let share = if size > 0. { (at / size).clamp(0., 1.) } else { 0. };
    whole(f64::from(share) * f64::from(PARTS))
}

#[cfg(test)]
mod tests {
    use super::{Touch, part};

    #[test]
    fn quick_touches_become_one() {
        let drag = |y, to_y| Touch::Drag { x: 5, y, to_x: 5, to_y };
        let mut all = drag(5_000, 4_000);
        assert!(all.join(&drag(5_000, 4_500)));
        assert_eq!(all, drag(5_000, 3_500));
        let mut text = Touch::Write { text: "a".into() };
        assert!(text.join(&Touch::Write { text: "b".into() }));
        assert_eq!(text, Touch::Write { text: "ab".into() });
        assert!(!text.join(&all));
    }

    #[test]
    fn a_touch_stays_on_the_picture() {
        assert_eq!(part(50., 200.), 2_500);
        assert_eq!((part(-3., 200.), part(900., 200.), part(1., 0.)), (0, 10_000, 0));
    }
}
