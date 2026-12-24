use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, Command, Stdio};

use serde::Deserialize;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

/// One line the voice program prints.
#[derive(Debug, Default, Deserialize)]
pub struct Said {
    pub kind: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub amount: f32,
}

/// A language that can be written down.
#[derive(Debug, Clone, Deserialize)]
pub struct Language {
    pub id: String,
    pub name: String,
}

/// The running voice program. It stops when this is dropped.
pub struct Helper {
    child: Child,
    orders: Option<ChildStdin>,
}

pub fn helper(words: &[&str]) -> Result<Command, String> {
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    let given = std::env::var_os("SHED_UI_VOICE").map(std::path::PathBuf::from);
    let path = given.unwrap_or_else(|| own.with_file_name("shed-ui-voice"));
    if !path.is_file() {
        return Err("This build of the app has no voice".into());
    }
    let mut command = Command::new(path);
    command.args(words).stderr(Stdio::null());
    Ok(command)
}

impl Helper {
    pub fn start(words: &[&str]) -> Result<(Self, UnboundedReceiver<Said>), String> {
        let mut child = helper(words)?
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
}

impl Helper {
    /// Say that no more input comes.
    pub fn finish(&mut self) {
        self.orders = None;
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}
