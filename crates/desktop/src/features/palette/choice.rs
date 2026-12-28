#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Choice {
    key: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Named<'a> {
    pub key: &'a str,
    pub open: bool,
    pub last: bool,
}

impl Choice {
    pub(super) fn at(&self, rows: &[Named<'_>]) -> Option<usize> {
        let kept = rows.iter().position(|row| Some(row.key) == self.key.as_deref());
        let best = || rows.iter().position(|row| row.open && !row.last);
        kept.or_else(best)
            .or_else(|| rows.iter().position(|row| row.open && row.last))
    }

    pub(super) fn anew(&mut self, rows: &[Named<'_>]) {
        *self = Self::default();
        self.key = self.at(rows).and_then(|at| rows.get(at)).map(|row| row.key.to_owned());
    }

    pub(super) fn step(&mut self, rows: &[Named<'_>], down: bool) {
        let count = rows.len().max(1);
        let next = match (self.at(rows), down) {
            (Some(at), true) => (at + 1) % count,
            (Some(at), false) => (at + count - 1) % count,
            (None, true) => 0,
            (None, false) => count - 1,
        };
        self.key = rows.get(next).map(|row| row.key.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn row(key: &str, open: bool, last: bool) -> Named<'_> {
        Named { key, open, last }
    }

    const STOP: Named<'_> = row("stop", false, false);
    const PAGE: Named<'_> = row("page", true, false);
    const START: Named<'_> = row("start", true, true);
    const SAID: Named<'_> = row("said", false, false);

    #[test]
    fn return_takes_what_opens_something_and_else_starts_a_thread() {
        let first = |rows: &[Named<'_>]| {
            let mut choice = Choice::default();
            choice.anew(rows);
            choice.at(rows)
        };
        assert_eq!(first(&[SAID, STOP, START, PAGE]), Some(3));
        assert_eq!(first(&[SAID, STOP, START]), Some(2));
        assert_eq!(first(&[STOP, SAID]), None);
        assert_eq!(first(&[]), None);
    }

    #[test]
    fn a_row_that_comes_late_does_not_move_the_choice() {
        let (before, after) = ([PAGE, STOP, START], [SAID, SAID, PAGE, STOP, START]);
        let mut choice = Choice::default();
        choice.anew(&before);
        assert_eq!((choice.at(&before), choice.at(&after)), (Some(0), Some(2)));
        choice.step(&before, true);
        assert_eq!((choice.at(&before), choice.at(&after)), (Some(1), Some(3)));
        assert_eq!(choice.at(&[START]), Some(0));
        choice.anew(&after);
        assert_eq!(choice.at(&after), Some(2));
    }

    #[test]
    fn the_arrows_reach_every_row_and_go_around() {
        let rows = [STOP, SAID];
        let mut choice = Choice::default();
        let mut seen = Vec::new();
        for down in [true, true, true, false, false] {
            choice.step(&rows, down);
            seen.push(choice.at(&rows));
        }
        assert_eq!(seen, [Some(0), Some(1), Some(0), Some(1), Some(0)]);
    }
}
