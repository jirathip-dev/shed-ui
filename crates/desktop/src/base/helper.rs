use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, Command, Stdio};

use gpui::{Context, Window};
use serde::de::DeserializeOwned;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

/// A small program beside the app that prints one JSON line for everything it says. It stops when this is dropped.
pub struct Helper {
    child: Child,
    orders: Option<ChildStdin>,
}

/// The program `shed-ui-{name}`, or the one that `SHED_UI_{NAME}` names.
pub fn helper(name: &str, words: &[&str]) -> Result<Command, String> {
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    let given = std::env::var_os(format!("SHED_UI_{}", name.to_uppercase())).map(std::path::PathBuf::from);
    let path = given.unwrap_or_else(|| own.with_file_name(format!("shed-ui-{name}")));
    if !path.is_file() {
        return Err(format!("This build of the app has no shed-ui-{name}"));
    }
    let mut command = Command::new(path);
    command.args(words).stderr(Stdio::null());
    Ok(command)
}

/// All that a program says before it ends by itself.
pub fn once<T: DeserializeOwned>(name: &str, words: &[&str]) -> Result<T, String> {
    let out = helper(name, words)?.output().map_err(|e| e.to_string())?;
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}

impl Helper {
    pub fn start<T: DeserializeOwned + Default + Send + 'static>(
        name: &str,
        words: &[&str],
    ) -> Result<(Self, UnboundedReceiver<T>), String> {
        let mut child = helper(name, words)?
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let (send, receive) = unbounded_channel();
        let (orders, out) = (child.stdin.take(), child.stdout.take());
        std::thread::spawn(move || {
            let lines = out.into_iter().flat_map(|out| BufReader::new(out).lines());
            for line in lines.map_while(Result::ok) {
                let said = serde_json::from_str(&line).unwrap_or_default();
                if send.send(said).is_err() {
                    return;
                }
            }
        });
        Ok((Self { child, orders }, receive))
    }

    pub fn order(&mut self, line: &str) {
        if let Some(orders) = &mut self.orders {
            writeln!(orders, "{line}").and_then(|()| orders.flush()).ok();
        }
    }

    /// Say that no more input comes.
    pub fn finish(&mut self) {
        self.orders = None;
    }
}

/// Take what a program says until it ends, which is `None`.
pub fn follow<V: 'static, T: 'static>(
    mut said: UnboundedReceiver<T>,
    window: &Window,
    cx: &Context<V>,
    mut take: impl FnMut(&mut V, Option<T>, &mut Window, &mut Context<V>) + 'static,
) {
    cx.spawn_in(window, async move |this, cx| {
        loop {
            let next = said.recv().await;
            let last = next.is_none();
            let kept = this.update_in(cx, |this, window, cx| {
                take(this, next, window, cx);
                cx.notify();
            });
            if last || kept.is_err() {
                return;
            }
        }
    })
    .detach();
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}
