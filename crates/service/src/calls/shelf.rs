use std::collections::BTreeMap;

use shed_ui_core::needs::standing;
use shed_ui_core::said::{Hit, excerpt, wanted};
use shed_ui_core::shelf::{Shelf, group_name, put, put_group};
use shed_ui_core::{Body, Event, Reply, ShelfCall, Thread};

use crate::db::{DATABASE, Db};
use crate::hub::{Hub, World};
use crate::{Error, fail};

const MOST: usize = 30;

pub(super) fn named(group: Option<&str>) -> Result<Option<String>, Error> {
    match group.map(group_name) {
        Some(None) => fail("A group needs a name"),
        name => Ok(name.flatten()),
    }
}

impl World {
    fn place(
        &mut self,
        ids: &[String],
        (pinned, group): (bool, Option<&str>),
        above: Option<&str>,
        emit: &dyn Fn(Event),
    ) -> Result<(), Error> {
        let mut heights: BTreeMap<String, u64> = {
            let moving: Vec<&Thread> = ids.iter().map(|id| self.thread(id)).collect::<Result<_, _>>()?;
            let all: Vec<&Thread> = self.threads.values().map(|l| &l.record.thread).collect();
            let mut peers = standing(&all);
            peers.retain(|t| t.pinned == pinned);
            put(&peers, &moving, group, above).into_iter().collect()
        };
        for id in ids {
            let rank = heights.remove(id);
            self.edit(id, emit, |r| {
                (r.thread.pinned, r.thread.rank, r.thread.group) = (pinned, rank, group.map(str::to_owned));
            })?;
        }
        for (id, rank) in heights {
            self.edit(&id, emit, |r| r.thread.rank = Some(rank))?;
        }
        Ok(())
    }

    fn arrange_group(&mut self, group: &str, above: Option<&str>, emit: &dyn Fn(Event)) -> Result<(), Error> {
        let (group, above) = (named(Some(group))?.unwrap_or_default(), named(above)?);
        let heights = {
            let all: Vec<&Thread> = self.threads.values().map(|l| &l.record.thread).collect();
            put_group(&all, &group, above.as_deref())
        };
        for (id, rank) in heights {
            self.edit(&id, emit, |r| r.thread.rank = Some(rank))?;
        }
        Ok(())
    }

    /// Put threads below the others of a group, or in no group.
    pub fn group_up(&mut self, ids: &[String], group: Option<&str>, emit: &dyn Fn(Event)) -> Result<(), Error> {
        let group = named(group)?;
        for id in ids {
            if self.thread(id)?.parent.is_some() {
                return fail("A side chat stays with its thread");
            }
        }
        for id in ids {
            let thread = self.thread(id)?;
            if thread.group == group {
                continue;
            }
            if group.is_some() && thread.is_shelved() {
                let place = (thread.pinned, group.as_deref());
                self.place(std::slice::from_ref(id), place, None, emit)?;
            } else {
                self.edit(id, emit, |r| (r.thread.group, r.thread.rank) = (group.clone(), None))?;
            }
        }
        Ok(())
    }

    /// Give every thread of a group another one, or none, when `may` allows it for all of them.
    pub fn regroup(
        &mut self,
        group: &str,
        name: Option<&str>,
        may: impl FnOnce(&Self, &[String]) -> Result<(), Error>,
        emit: &dyn Fn(Event),
    ) -> Result<(), Error> {
        let name = named(name)?;
        let threads = self.threads.values().map(|l| &l.record.thread);
        let of = threads.filter(|t| t.group.as_deref() == Some(group));
        let ids: Vec<String> = of.map(|t| t.id.clone()).collect();
        may(self, &ids)?;
        for id in ids {
            self.edit(&id, emit, |r| r.thread.group.clone_from(&name))?;
        }
        Ok(())
    }
}

impl Hub {
    pub(super) fn shelf_call(&self, call: ShelfCall) -> Result<Reply, Error> {
        let emit = |e| self.emit(e);
        match call {
            ShelfCall::Put {
                threads,
                pinned,
                group,
                above,
            } => {
                let group = named(group.as_deref())?;
                let place = (pinned, group.as_deref());
                self.world().place(&threads, place, above.as_deref(), &emit)?;
            }
            ShelfCall::Join { threads, group } => self.world().group_up(&threads, group.as_deref(), &emit)?,
            ShelfCall::Regroup { group, name } => {
                let any = |_: &World, _: &[String]| Ok(());
                self.world().regroup(&group, name.as_deref(), any, &emit)?;
            }
            ShelfCall::Arrange { group, above } => self.world().arrange_group(&group, above.as_deref(), &emit)?,
            ShelfCall::Seek { query } => return self.seek(&query),
            ShelfCall::Restore { shelves } => return self.restore(shelves),
        }
        Ok(Reply::Done)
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

    /// Put threads below the others of a group, or in no group.
    pub fn group_up(&self, ids: &[String], group: Option<&str>) -> Result<Reply, Error> {
        self.world()
            .group_up(ids, group, &|e| self.emit(e))
            .map(|()| Reply::Done)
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
                (r.thread.group, r.thread.rank) = (shelf.group.as_deref().and_then(group_name), shelf.rank);
            })?;
        }
        Ok(Reply::Done)
    }
}
