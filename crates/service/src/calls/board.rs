use std::sync::Arc;

use shed_ui_core::home::{Who, Written};
use shed_ui_core::{Board, BoardCall, Body, Event, Item, Push, Reply, Slab};

use crate::auth::new_id;
use crate::fold::Change;
use crate::home::By;
use crate::hub::{Hub, World};
use crate::{Error, fail, now};

const KEY: &str = "boards";
const UNSHOWN: &str = "cards without an entry";
const MOST: usize = 50;

fn shows(item: &Item, id: &str) -> bool {
    matches!(&item.body, Body::Board(b) if b.id == id)
}

fn maker(board: &Board, written: &Written) -> Who {
    let app = written.cards.get(&board.id).cloned();
    app.unwrap_or_else(|| Who {
        thread: Some(board.thread.clone()),
        ..Who::default()
    })
}

impl World {
    pub fn boards(&self) -> Result<Vec<Board>, Error> {
        Ok(self.db.get(KEY)?.unwrap_or_default())
    }

    /// Bring the cards among the entries of a thread to what is saved of them. Returns those that changed.
    pub fn cards_anew(&self, items: &mut [Item]) -> Vec<Item> {
        let mut own = items.iter_mut().filter(|i| matches!(i.body, Body::Board(_))).peekable();
        let saved = own.peek().map_or_default(|_| self.boards().unwrap_or_default());
        let mut changed = Vec::new();
        for item in own {
            let new = saved.iter().find(|b| shows(item, &b.id)).cloned().map(Body::Board);
            if let Some(new) = new.filter(|new| *new != item.body) {
                item.body = new;
                changed.push(item.clone());
            }
        }
        changed
    }

    fn unshown(&self) -> Vec<String> {
        self.db.get(UNSHOWN).ok().flatten().unwrap_or_default()
    }

    /// Give each new card of a thread the entry it did not get.
    pub fn show_missed(&mut self, thread: &str) -> Result<(), Error> {
        let missed = self.unshown();
        if missed.is_empty() {
            return Ok(());
        }
        let of = |b: &Board| b.thread == thread && missed.contains(&b.id);
        for board in self.boards()?.into_iter().filter(of) {
            if !self.fold(thread)?.items.iter().any(|i| shows(i, &board.id)) {
                self.enter_card(&board)?;
            }
            self.shown(&board.id);
        }
        Ok(())
    }

    fn enter_card(&mut self, board: &Board) -> Result<Item, Error> {
        let Change::Item(item) = self.fold(&board.thread)?.add(now(), Body::Board(board.clone())) else {
            return fail("no item");
        };
        self.live(&board.thread)?.owe(vec![item.clone()]);
        self.note(&board.thread, |_| {})?;
        Ok(item)
    }

    fn shown(&mut self, id: &str) {
        let mut missed = self.unshown();
        if missed.iter().any(|m| m == id) && self.catch_up().is_ok() {
            missed.retain(|m| m != id);
            self.db.set(UNSHOWN, &missed).ok();
        }
    }

    fn redraw(&mut self, board: &Board, emit: &dyn Fn(Event)) -> Result<(), Error> {
        let mut changed = Vec::new();
        for item in &mut self.fold(&board.thread)?.items {
            if shows(item, &board.id) {
                item.body = Body::Board(board.clone());
                changed.push(item.clone());
            }
        }
        self.live(&board.thread)?.owe(changed.clone());
        self.note(&board.thread, |_| {})?;
        for item in changed {
            emit(Event::Item {
                thread: board.thread.clone(),
                item,
            });
        }
        Ok(())
    }
}

impl Hub {
    pub(super) fn board_call(self: &Arc<Self>, call: BoardCall) -> Result<Reply, Error> {
        match call {
            BoardCall::List => {
                let boards = self.world().boards()?;
                return Ok(Reply::Boards { boards });
            }
            BoardCall::Poke { board, at, name, poke } => self.change_board(&board, |b| {
                if b.poke(at, &name, poke) {
                    Ok(())
                } else {
                    fail("The agent changed that part of the card")
                }
            })?,
            BoardCall::Push { board, at, name } => self.push(&board, at, &name)?,
            BoardCall::Remove { board } => self.remove_board(&board, None)?,
        }
        Ok(Reply::Done)
    }

    fn change_board(&self, id: &str, change: impl FnOnce(&mut Board) -> Result<(), Error>) -> Result<(), Error> {
        let mut world = self.world();
        let mut all = world.boards()?;
        let Some(board) = all.iter_mut().find(|b| b.id == id) else {
            return fail("That card is gone");
        };
        change(board)?;
        let board = board.clone();
        world.db.set(KEY, &all)?;
        if world.thread(&board.thread).is_ok() {
            world.redraw(&board, &|e| self.emit(e)).ok();
        }
        drop(world);
        self.show_home(now());
        Ok(())
    }

    fn push(self: &Arc<Self>, id: &str, at: u32, name: &str) -> Result<(), Error> {
        let board = self.world().boards()?.into_iter().find(|b| b.id == id);
        let push = board.as_ref().and_then(|b| Some((b, b.push(at, name)?)));
        match push {
            Some((board, Push::Say(text))) => self.send(&board.thread, text, Vec::new()),
            Some((_, Push::Run(task))) => match self.run_task(task, now(), None)?.error {
                Some(why) => fail(why),
                None => Ok(()),
            },
            Some((_, Push::Open(_))) => fail("The app opens that page itself"),
            None => fail("The agent changed that part of the card"),
        }
    }

    fn sound(&self, board: &Board) -> Result<(), Error> {
        if let Some(why) = board.wrong() {
            return fail(why);
        }
        let tasks: Vec<String> = self.schedules().into_iter().map(|t| t.id).collect();
        for part in &board.parts {
            match part {
                Slab::Button { name, push } if board.thread.is_empty() && !matches!(push, Push::Open(_)) => {
                    return fail(format!(
                        "“{name}” can only open a web page, since this card has no thread"
                    ));
                }
                Slab::Button {
                    name,
                    push: Push::Run(task),
                } if !tasks.contains(task) => {
                    return fail(format!("“{name}” runs a scheduled task that does not exist"));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Keep a card an agent or an app wrote, in the place of the one with its id, and show it in its thread.
    pub fn save_board(&self, mut board: Board, by: By<'_>) -> Result<Board, Error> {
        self.sound(&board)?;
        let mut world = self.world();
        let writer = by.writer(&world)?;
        let mut all = world.boards()?;
        let mut written = world.written()?;
        board.written = now();
        if board.id.is_empty() {
            if all.len() >= MOST {
                return fail(format!("There are {MOST} cards already. Remove one first"));
            }
            board.id = new_id()?;
            all.push(board.clone());
            if !board.thread.is_empty() {
                let mut missed = world.unshown();
                missed.push(board.id.clone());
                missed.retain(|id| all.iter().any(|b| b.id == *id));
                world.db.set(UNSHOWN, &missed)?;
            }
        } else {
            let Some(old) = all.iter_mut().find(|b| b.id == board.id) else {
                return fail("That card is gone. Leave out the id to make a new one");
            };
            writer.may(&world, &maker(old, &written))?;
            let home = std::mem::take(&mut old.thread);
            if world.thread(&home).is_ok() {
                board.thread = home;
            }
            *old = board.clone();
        }
        written.cards.remove(&board.id);
        if board.thread.is_empty() {
            written.cards.insert(board.id.clone(), writer.who.clone());
        }
        world.write_down(&written)?;
        world.db.set(KEY, &all)?;
        if !board.thread.is_empty() {
            self.show_board(&mut world, &board).ok();
        }
        drop(world);
        self.show_home(now());
        Ok(board)
    }

    fn show_board(&self, world: &mut World, board: &Board) -> Result<(), Error> {
        world.redraw(board, &|e| self.emit(e))?;
        let items = &world.fold(&board.thread)?.items;
        let since = items.iter().rev().take_while(|i| !matches!(i.body, Body::User { .. }));
        if !since.into_iter().any(|i| shows(i, &board.id)) {
            let item = world.enter_card(board)?;
            self.emit(Event::Item {
                thread: board.thread.clone(),
                item,
            });
        }
        world.shown(&board.id);
        Ok(())
    }

    /// Delete a card. Without a writer the person does it.
    pub fn remove_board(&self, id: &str, by: Option<By<'_>>) -> Result<(), Error> {
        let world = self.world();
        let mut all = world.boards()?;
        let Some(at) = all.iter().position(|b| b.id == id) else {
            return fail("That card is gone");
        };
        let old = all.remove(at);
        if let Some(by) = by {
            by.writer(&world)?.may(&world, &maker(&old, &world.written()?))?;
        }
        world.db.set(KEY, &all)?;
        drop(world);
        self.show_home(now());
        Ok(())
    }
}
