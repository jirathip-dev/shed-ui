use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use shed_client::proto::{Color, ReadParams, RunParams, ScreenUpdate, SendParams};
use shed_client::{Calls as _, Streamed};
use shed_ui_core::{Cell, Event, Screen};

use crate::bridge::{SHELL, THREAD};
use crate::hub::{Hub, SOURCE, World};
use crate::{Error, fail};

/// The label that says which script a shell runs.
pub const SCRIPT: &str = "script";
const TICK: Duration = Duration::from_secs(1);

fn colour(c: Color) -> String {
    match c {
        Color::Index(i) => i.to_string(),
        Color::Rgb([r, g, b]) => format!("#{r:02x}{g:02x}{b:02x}"),
    }
}

fn usual(mac: bool, bash: bool) -> &'static str {
    match (mac, bash) {
        (true, _) => "/bin/zsh",
        (false, true) => "/bin/bash",
        (false, false) => "/bin/sh",
    }
}

/// Lay an update over the screen it follows.
pub fn merge(screen: &mut Screen, update: ScreenUpdate) {
    if update.full {
        screen.lines.clear();
    }
    (screen.rows, screen.cols) = (update.rows, update.cols);
    let [row, col] = update.cursor;
    screen.cursor = (row, col);
    screen.lines.resize(usize::from(update.rows), Vec::new());
    for line in update.lines {
        if let Some(slot) = screen.lines.get_mut(usize::from(line.row)) {
            *slot = line
                .runs
                .into_iter()
                .map(|r| Cell {
                    text: r.text,
                    fg: r.fg.map(colour),
                    bg: r.bg.map(colour),
                    bold: r.bold,
                    inverse: r.inverse,
                })
                .collect();
        }
    }
}

/// What the service knows of an app that listens.
#[derive(Default)]
pub struct App {
    streams: usize,
    turn: u64,
}

/// An app that listens. When its last connection is gone, nothing is watched for it any more.
pub struct Seat {
    hub: Arc<Hub>,
    app: String,
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut world = self.hub.world();
        let left = world.apps.get_mut(&self.app).map_or(0, |app| {
            app.streams = app.streams.saturating_sub(1);
            app.streams
        });
        if left == 0 {
            world.apps.remove(&self.app);
            world.leave_shells(&self.app);
        }
    }
}

impl World {
    fn leave_shells(&mut self, app: &str) {
        for watchers in self.watchers.values_mut() {
            watchers.remove(app);
        }
    }

    fn has_shell(&self, name: &str) -> bool {
        self.threads.values().any(|l| l.shells.iter().any(|s| s == name))
    }

    fn see_shell(&mut self, name: &str, by: &str) -> (Option<Screen>, bool) {
        let followed = self.watchers.contains_key(name);
        self.watchers.entry(name.to_owned()).or_default().insert(by.to_owned());
        (self.screens.get(name).cloned(), followed)
    }

    fn forget_shell(&mut self, name: &str) {
        self.watchers.remove(name);
        self.screens.remove(name);
    }
}

impl Hub {
    pub fn open_shell(&self, thread: &str, script: Option<&str>) -> Result<String, Error> {
        let world = self.world();
        let home = world.thread(thread)?;
        let (cwd, project) = (PathBuf::from(&home.cwd), home.project.clone());
        drop(world);
        let env = self.values_for(project.as_deref())?;
        let env = self.with_account(env, &cwd);
        let name = format!("ui-sh-{}", crate::auth::new_id()?);
        let shell = std::env::var("SHELL").unwrap_or_else(|_| {
            let bash = Path::new("/bin/bash").exists();
            usual(cfg!(target_os = "macos"), bash).into()
        });
        let labels = [("source", SOURCE), (THREAD, thread), (SHELL, "1")];
        let labels = labels.into_iter().chain(script.map(|s| (SCRIPT, s)));
        self.shed().run(&RunParams {
            name: Some(name.clone()),
            labels: labels
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect::<BTreeMap<_, _>>(),
            cwd,
            env,
            cmd: vec![shell, "-l".into()],
            rows: Some(24),
            cols: Some(100),
            ..RunParams::default()
        })?;
        self.world().live(thread)?.shells.push(name.clone());
        self.emit(Event::TerminalOpened {
            thread: thread.to_owned(),
            terminal: name.clone(),
        });
        Ok(name)
    }

    /// Open a shell that runs one of the project's scripts.
    pub fn run_script(&self, thread: &str, name: &str) -> Result<String, Error> {
        let world = self.world();
        let project = world.thread(thread)?.project.clone().unwrap_or_default();
        let scripts = world.project(&project)?.all_scripts();
        let Some(command) = scripts.iter().find(|s| s.name == name).map(|s| s.command.clone()) else {
            return fail("That script is gone");
        };
        drop(world);
        let terminal = self.open_shell(thread, Some(name))?;
        self.shed().send(&SendParams {
            name: terminal.clone(),
            text: command,
            ..SendParams::default()
        })?;
        Ok(terminal)
    }

    /// Only a thread's own shells can be driven from a client.
    pub fn own_shell(&self, terminal: &str) -> Result<(), Error> {
        if self.world().has_shell(terminal) {
            Ok(())
        } else {
            fail("That terminal is closed")
        }
    }

    pub fn watch_shell(self: &Arc<Self>, terminal: &str, by: &str) -> Result<(), Error> {
        self.own_shell(terminal)?;
        let mut world = self.world();
        if by.contains(' ') && !world.apps.contains_key(by) {
            return Ok(());
        }
        let seen = world.see_shell(terminal, by);
        drop(world);
        self.show_shell(terminal, seen);
        Ok(())
    }

    /// Send an app the screens of these terminals and no others, unless it said something newer.
    pub fn look_at_shells(self: &Arc<Self>, terminals: &[String], turn: u64, by: &str) {
        let mut world = self.world();
        let Some(app) = world.apps.get_mut(by).filter(|app| app.turn <= turn) else {
            return;
        };
        app.turn = turn;
        world.leave_shells(by);
        let own: Vec<&String> = terminals.iter().filter(|t| world.has_shell(t)).collect();
        let seen: Vec<_> = own.iter().map(|t| world.see_shell(t, by)).collect();
        drop(world);
        for (terminal, seen) in own.into_iter().zip(seen) {
            self.show_shell(terminal, seen);
        }
    }

    fn show_shell(self: &Arc<Self>, terminal: &str, (screen, followed): (Option<Screen>, bool)) {
        if let Some(screen) = screen {
            self.emit(Event::Screen {
                terminal: terminal.to_owned(),
                screen,
            });
        }
        if !followed {
            let (hub, name) = (Arc::clone(self), terminal.to_owned());
            std::thread::spawn(move || hub.follow_shell(&name));
        }
    }

    fn follow_shell(&self, name: &str) {
        let shed = self.shed().timeout(None);
        if let Ok(updates) = shed.watch(name, None) {
            for update in updates.tick(TICK) {
                let mut world = self.world();
                if world.watchers.get(name).is_none_or(BTreeSet::is_empty) {
                    world.forget_shell(name);
                    return;
                }
                let Streamed::Item(update) = update else { continue };
                let screen = world.screens.entry(name.to_owned()).or_default();
                merge(screen, update);
                let screen = screen.clone();
                drop(world);
                self.emit(Event::Screen {
                    terminal: name.to_owned(),
                    screen,
                });
            }
        }
        self.world().forget_shell(name);
    }

    /// Note that an app listens.
    pub fn sits(self: &Arc<Self>, app: String) -> Seat {
        self.world().apps.entry(app.clone()).or_default().streams += 1;
        Seat {
            hub: Arc::clone(self),
            app,
        }
    }

    pub fn type_text(&self, terminal: &str, text: String) -> Result<(), Error> {
        self.own_shell(terminal)?;
        let name = terminal.to_owned();
        Ok(self.shed().send(&SendParams {
            name,
            text,
            no_enter: true,
            no_paste: true,
            ..SendParams::default()
        })?)
    }

    /// What a terminal said, with the lines that left its screen.
    pub fn scrollback(&self, terminal: &str) -> Result<String, Error> {
        self.own_shell(terminal)?;
        let read = self.shed().read(&ReadParams {
            name: terminal.to_owned(),
            lines: Some(5_000),
            history: true,
            ..ReadParams::default()
        })?;
        Ok(read.text)
    }

    pub fn shell_closed(&self, terminal: &str) {
        for live in self.world().threads.values_mut() {
            live.shells.retain(|s| s != terminal);
        }
        self.emit(Event::TerminalClosed {
            terminal: terminal.to_owned(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_shell_is_there_although_none_is_named() {
        assert_eq!([true, false].map(|bash| usual(true, bash)), ["/bin/zsh"; 2]);
        assert_eq!([true, false].map(|bash| usual(false, bash)), ["/bin/bash", "/bin/sh"]);
    }

    #[test]
    fn updates_replace_only_the_lines_they_carry() {
        let update = |full, row: u16, text: &str| -> ScreenUpdate {
            serde_json::from_value(json!({"seq": 1, "full": full, "rows": 2, "cols": 9, "cursor": [1, 3],
                "scrollback": 0, "lines": [{"row": row, "runs": [{"text": text, "fg": 4, "bg": [1, 2, 3], "bold": false,
                    "italic": false, "underline": false, "inverse": false}]}]}))
            .unwrap()
        };
        let mut screen = Screen::default();
        merge(&mut screen, update(true, 0, "a"));
        merge(&mut screen, update(false, 1, "b"));
        merge(&mut screen, update(false, 9, "outside"));
        assert_eq!(
            screen.lines.iter().map(|l| l[0].text.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert_eq!(screen.cursor, (1, 3));
        assert_eq!(
            (screen.lines[0][0].fg.as_deref(), screen.lines[0][0].bg.as_deref()),
            (Some("4"), Some("#010203"))
        );
    }
}
