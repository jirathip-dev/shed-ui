use std::collections::BTreeMap;

use shed_ui_core::said::{Hit, excerpt, wanted};
use shed_ui_core::shelf::{Shelf, put};
use shed_ui_core::{Body, Reply, ShelfCall, Thread};

use crate::db::{DATABASE, Db};
use crate::hub::Hub;
use crate::{Error, fail};

const LONGEST: usize = 60;
const MOST: usize = 30;

pub(super) fn named(group: Option<&str>) -> Result<Option<String>, Error> {
    match group.map(str::trim) {
        None => Ok(None),
        Some("") => fail("A group needs a name"),
        Some(name) => Ok(Some(name.chars().take(LONGEST).collect())),
    }
}

impl Hub {
    pub(super) fn shelf_call(&self, call: ShelfCall) -> Result<Reply, Error> {
        match call {
            ShelfCall::Put {
                threads,
                pinned,
                group,
                above,
            } => self.place(&threads, pinned, named(group.as_deref())?.as_deref(), above.as_deref()),
            ShelfCall::Join { threads, group } => self.group_up(&threads, group.as_deref()),
            ShelfCall::Regroup { group, name } => self.regroup(&group, named(name.as_deref())?.as_deref()),
            ShelfCall::Seek { query } => self.seek(&query),
            ShelfCall::Restore { shelves } => self.restore(shelves),
        }
    }

    fn seek(&self, query: &str) -> Result<Reply, Error> {
        let wanted = wanted(query);
        let Some(longest) = wanted.iter().max_by_key(|w| w.len()) else {
            return Ok(Reply::Hits { hits: Vec::new() });
        };
        let times: BTreeMap<String, u64> = {
            let world = self.world();
            let threads = world.threads.values().map(|l| &l.record.thread);
            let shown = threads.filter(|t| !t.archived && t.parent.is_none());
            shown.map(|t| (t.id.clone(), t.updated)).collect()
        };
        let mut hits: BTreeMap<String, Hit> = BTreeMap::new();
        Db::open(&self.config.data.join(DATABASE))?.said(longest, |thread, item| {
            let (Body::User { text, .. } | Body::Assistant { text }) = &item.body else {
                return;
            };
            if let (true, Some(text)) = (times.contains_key(thread), excerpt(text, &wanted)) {
                let (thread, item) = (thread.to_owned(), item.id);
                hits.insert(thread.clone(), Hit { thread, item, text });
            }
        })?;
        let mut hits: Vec<Hit> = hits.into_values().collect();
        hits.sort_by_key(|h| std::cmp::Reverse(times.get(&h.thread)));
        hits.truncate(MOST);
        Ok(Reply::Hits { hits })
    }

    fn place(&self, ids: &[String], pinned: bool, group: Option<&str>, above: Option<&str>) -> Result<Reply, Error> {
        let mut heights: BTreeMap<String, u64> = {
            let world = self.world();
            let moving: Vec<&Thread> = ids.iter().map(|id| world.thread(id)).collect::<Result<_, _>>()?;
            let all = world.threads.values().map(|l| &l.record.thread);
            let peers: Vec<&Thread> = all.filter(|t| t.is_shelved() && t.pinned == pinned).collect();
            put(&peers, &moving, group, above).into_iter().collect()
        };
        for id in ids {
            let rank = heights.remove(id);
            self.edit(id, |r| {
                (r.thread.pinned, r.thread.rank, r.thread.group) = (pinned, rank, group.map(str::to_owned));
                (r.thread.settled, r.thread.archived, r.thread.snoozed) = (false, false, None);
            })?;
        }
        for (id, rank) in heights {
            self.edit(&id, |r| r.thread.rank = Some(rank))?;
        }
        Ok(Reply::Done)
    }

    /// Put threads below the others of a group, or in no group.
    pub fn group_up(&self, ids: &[String], group: Option<&str>) -> Result<Reply, Error> {
        let group = named(group)?;
        for id in ids {
            let thread = self.world().thread(id)?.clone();
            if thread.parent.is_some() {
                return fail("A side chat stays with its thread");
            }
            if thread.group == group {
                continue;
            }
            if group.is_some() && thread.is_shelved() {
                self.place(std::slice::from_ref(id), thread.pinned, group.as_deref(), None)?;
            } else {
                self.edit(id, |r| (r.thread.group, r.thread.rank) = (group.clone(), None))?;
            }
        }
        Ok(Reply::Done)
    }

    fn regroup(&self, group: &str, name: Option<&str>) -> Result<Reply, Error> {
        let of = |t: &&Thread| t.group.as_deref() == Some(group);
        let world = self.world();
        let threads = world.threads.values().map(|l| &l.record.thread).filter(of);
        let ids: Vec<String> = threads.map(|t| t.id.clone()).collect();
        drop(world);
        for id in ids {
            self.edit(&id, |r| r.thread.group = name.map(str::to_owned))?;
        }
        Ok(Reply::Done)
    }

    fn restore(&self, shelves: Vec<Shelf>) -> Result<Reply, Error> {
        for shelf in shelves {
            if self.world().thread(&shelf.thread)?.archived && !shelf.archived {
                for aside in self.asides(&shelf.thread) {
                    self.archive(&aside, false)?;
                }
            }
            self.edit(&shelf.thread, |r| {
                (r.thread.pinned, r.thread.settled) = (shelf.pinned, shelf.settled);
                (r.thread.archived, r.thread.snoozed) = (shelf.archived, shelf.snoozed);
                (r.thread.group, r.thread.rank) = (shelf.group, shelf.rank);
            })?;
        }
        Ok(Reply::Done)
    }
}
