use std::sync::Arc;

use shed_ui_core::{Board, BoardCall, Body, Event, Item, Push, Reply};

use crate::auth::new_id;
use crate::hub::{Hub, World};
use crate::{Error, fail, now};

const KEY: &str = "boards";
const MOST: usize = 50;

fn shows(item: &Item, id: &str) -> bool {
    matches!(&item.body, Body::Board(b) if b.id == id)
}

impl World {
    pub fn boards(&self) -> Result<Vec<Board>, Error> {
        Ok(self.db.get(KEY)?.unwrap_or_default())
    }

    fn redraw(&mut self, board: &Board, emit: &dyn Fn(Event)) -> Result<(), Error> {
        let mut changed = Vec::new();
        for item in &mut self.fold(&board.thread)?.items {
            if shows(item, &board.id) {
                item.body = Body::Board(board.clone());
                changed.push(item.clone());
            }
        }
        let record = self.live(&board.thread)?.record.clone();
        self.store(&board.thread, record, &changed)?;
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
                    fail("The agent changed that part of the widget")
                }
            })?,
            BoardCall::Push { board, at, name } => self.push(&board, at, &name)?,
            BoardCall::Remove { board } => self.remove_board(&board)?,
        }
        Ok(Reply::Done)
    }

    fn change_board(&self, id: &str, change: impl FnOnce(&mut Board) -> Result<(), Error>) -> Result<(), Error> {
        let mut world = self.world();
        let mut all = world.boards()?;
        let Some(board) = all.iter_mut().find(|b| b.id == id) else {
            return fail("That widget is gone");
        };
        change(board)?;
        let board = board.clone();
        world.db.set(KEY, &all)?;
        if world.thread(&board.thread).is_ok() {
            world.redraw(&board, &|e| self.emit(e))?;
        }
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
            None => fail("The agent changed that part of the widget"),
        }
    }

    /// Keep a widget an agent wrote, in the place of the one with its name, and show it in the thread.
    pub fn save_board(&self, mut board: Board) -> Result<Board, Error> {
        if let Some(why) = board.wrong() {
            return fail(why);
        }
        let tasks: Vec<String> = self.schedules().into_iter().map(|t| t.id).collect();
        for part in &board.parts {
            if let shed_ui_core::Slab::Button {
                name,
                push: Push::Run(task),
                ..
            } = part
                && !tasks.contains(task)
            {
                return fail(format!("“{name}” runs a scheduled task that does not exist"));
            }
        }
        let mut world = self.world();
        let mut all = world.boards()?;
        board.written = now();
        if board.id.is_empty() {
            if all.len() >= MOST {
                return fail(format!("There are {MOST} widgets already. Remove one first"));
            }
            board.id = new_id()?;
            all.push(board.clone());
        } else {
            let Some(old) = all.iter_mut().find(|b| b.id == board.id) else {
                return fail("That widget is gone. Leave out the id to make a new one");
            };
            let home = std::mem::take(&mut old.thread);
            if world.thread(&home).is_ok() {
                board.thread = home;
            }
            *old = board.clone();
        }
        world.db.set(KEY, &all)?;
        world.redraw(&board, &|e| self.emit(e))?;
        let items = &world.fold(&board.thread)?.items;
        let since = items.iter().rev().take_while(|i| !matches!(i.body, Body::User { .. }));
        if !since.into_iter().any(|i| shows(i, &board.id)) {
            world.say(&board.thread, &|e| self.emit(e), Body::Board(board.clone()))?;
        }
        Ok(board)
    }

    pub fn remove_board(&self, id: &str) -> Result<(), Error> {
        let world = self.world();
        let mut all = world.boards()?;
        let count = all.len();
        all.retain(|b| b.id != id);
        if all.len() == count {
            return fail("That widget is gone");
        }
        world.db.set(KEY, &all)
    }
}
