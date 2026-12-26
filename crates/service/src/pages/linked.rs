use shed_ui_core::{Action, Block, Glyph, Outcome, Row, Thread};

use super::{Args, Doors, done, pick, unknown};
use crate::Error;
use crate::hub::Hub;
use crate::linked::concerns;

pub(super) const ENTRY: Doors = Doors {
    shows: &[],
    acts: &[("linked", |hub, verb, args| hub.linked_act(verb, args))],
};

const OFFERED: usize = 50;

impl Hub {
    fn threads_to_link(&self, link: &str) -> Vec<(String, String)> {
        let world = self.world();
        let all = world.threads.values().map(|l| &l.record.thread);
        let mut all: Vec<&Thread> = all
            .filter(|t| !t.archived && t.parent.is_none() && !concerns(t, link))
            .collect();
        all.sort_by_key(|t| std::cmp::Reverse(t.updated));
        let named = all.into_iter().take(OFFERED);
        named.map(|t| (t.id.clone(), t.title.clone())).collect()
    }

    pub(super) fn linked_rows(&self, link: &str) -> Vec<Block> {
        let world = self.world();
        let all = world.threads.values().map(|l| &l.record.thread);
        let row = |thread: &Thread| {
            let mut row = Row::new(Glyph::Chat, &thread.title).about("Thread on this");
            row.thread = Some(thread.id.clone());
            row.into()
        };
        all.filter(|t| concerns(t, link)).map(row).collect()
    }

    pub(super) fn link_action(&self, link: &str) -> Option<Action> {
        let threads = self.threads_to_link(link);
        let some = !threads.is_empty() && !link.is_empty();
        some.then(|| {
            Action::new("Link to a thread", "linked.tie")
                .arg("link", link)
                .input(pick("thread", "Thread", None, threads, None))
        })
    }

    pub(super) fn linked_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        if verb != "tie" {
            return unknown();
        }
        self.tie(args.need("thread")?, args.need("link")?)?;
        Ok(done("Linked"))
    }
}
