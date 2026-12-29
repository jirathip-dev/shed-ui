pub(crate) const LEAST: f32 = 440.;
const NARROW: f32 = 320.;

/// How the panel and the conversation share the width beside the sidebar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Split {
    pub panel: f32,
    pub covers: bool,
}

impl Split {
    pub(crate) const fn hides(self, open: bool) -> bool {
        open && self.covers
    }
}

pub fn split(room: f32, wanted: f32) -> Split {
    let most = room - LEAST;
    let covers = most < NARROW;
    let most = if covers { room } else { most };
    Split {
        panel: wanted.clamp(NARROW, most.max(NARROW)),
        covers,
    }
}

#[cfg(test)]
mod tests {
    use super::{LEAST, split};

    #[test]
    fn the_conversation_keeps_its_least_width_or_the_panel_lies_over_it() {
        let of = |window: f32, side: f32, wanted| {
            let split = split(window - side, wanted);
            (split.panel, split.covers)
        };
        assert_eq!(of(1_280., 300., 850.), (540., false));
        assert_eq!(of(1_280., 264., 520.), (520., false));
        assert_eq!(of(1_060., 300., 520.), (320., false));
        assert_eq!(of(1_059., 300., 520.), (520., true));
        assert_eq!(of(640., 208., 900.), (432., true));
        let (narrow, wide) = (split(759., 520.), split(760., 520.));
        assert!(narrow.hides(true) && !narrow.hides(false) && !wide.hides(true));
        for room in 760..2_000_u16 {
            let split = split(f32::from(room), 1_200.);
            assert!(!split.covers && f32::from(room) - split.panel >= LEAST, "{room}");
        }
    }
}
