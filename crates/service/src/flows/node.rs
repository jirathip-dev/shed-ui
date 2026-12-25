use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use serde_json::Value;

use super::held;
use crate::auth::new_id;
use crate::{Error, fail};

const HOST: &str = include_str!("host.mjs");
const SAID: u64 = 4_000;

/// Holds a process, so that somebody else can end it.
#[derive(Clone)]
pub struct Leash(Arc<Mutex<Child>>);

impl Leash {
    pub fn end(&self) {
        held(&self.0).kill().ok();
    }

    fn within(self, limit: Duration) -> mpsc::Sender<()> {
        let (over, waits) = mpsc::channel();
        std::thread::spawn(move || {
            if waits.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout) {
                self.end();
            }
        });
        over
    }
}

fn folders(home: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::env::var_os("PATH").map_or_default(|p| std::env::split_paths(&p).collect());
    let near = [".local/bin", ".volta/bin", ".local/share/mise/shims", ".asdf/shims"];
    all.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    all.extend(near.map(|n| home.join(n)));
    for place in [".nvm/versions/node", ".config/nvm/versions/node"] {
        let found = std::fs::read_dir(home.join(place)).into_iter().flatten().flatten();
        let version = |p: &PathBuf| {
            let name = p.file_name().map_or_default(|n| n.to_string_lossy().into_owned());
            let parts = name.trim_start_matches('v').split('.');
            parts.map(|n| n.parse().unwrap_or(0)).collect::<Vec<u32>>()
        };
        let mut found: Vec<PathBuf> = found.map(|f| f.path()).collect();
        found.sort_by_key(|p| std::cmp::Reverse(version(p)));
        all.extend(found.into_iter().map(|p| p.join("bin")));
    }
    all
}

fn begun(node: &Path, folders: &[PathBuf], at: &Path) -> Result<Child, Error> {
    let child = Command::new(node)
        .args(["--input-type=module", "--eval", HOST])
        .current_dir(at)
        .env("PATH", std::env::join_paths(folders).unwrap_or_default())
        .env("NODE_NO_WARNINGS", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    child.map_err(|e| Error(format!("{}: {e}", node.display())))
}

/// Run a workflow file for a while. `hear` gets what it says; `kept` gets the way to end it.
pub fn run(
    home: &Path,
    file: &Path,
    mut order: Value,
    limit: Duration,
    kept: impl FnOnce(Leash),
    mut hear: impl FnMut(Value),
) -> Result<(), Error> {
    let folders = folders(home);
    let Some(node) = folders.iter().map(|f| f.join("node")).find(|p| p.is_file()) else {
        return fail("Workflow files need Node 22.18 or newer. Install it from nodejs.org");
    };
    let sign = new_id()?;
    if let Some(order) = order.as_object_mut() {
        order.insert("sign".into(), sign.clone().into());
        order.insert("file".into(), file.display().to_string().into());
    }
    let mut child = begun(&node, &folders, file.parent().unwrap_or(home))?;
    let (input, output, trouble) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let leash = Leash(Arc::new(Mutex::new(child)));
    kept(leash.clone());
    let over = leash.clone().within(limit);
    let trouble = std::thread::spawn(move || {
        let mut said = String::new();
        if let Some(mut trouble) = trouble {
            trouble.by_ref().take(SAID).read_to_string(&mut said).ok();
            std::io::copy(&mut trouble, &mut std::io::sink()).ok();
        }
        said
    });
    if let Some(mut input) = input {
        input.write_all(order.to_string().as_bytes()).ok();
    }
    let mut last = false;
    for line in output
        .into_iter()
        .flat_map(|o| BufReader::new(o).lines())
        .map_while(Result::ok)
    {
        if let Some(said) = line
            .strip_prefix(&sign)
            .and_then(|l| serde_json::from_str::<Value>(l).ok())
        {
            last = ["end", "stop", "broke", "waits", "about"]
                .iter()
                .any(|k| said.get(k).is_some());
            hear(said);
        } else if !line.trim().is_empty() {
            hear(serde_json::json!({"log": line}));
        }
    }
    held(&leash.0).wait()?;
    drop(over);
    let trouble = trouble.join().unwrap_or_default();
    if last {
        return Ok(());
    }
    let why = trouble.trim();
    fail(if why.is_empty() {
        "The code was ended before it was done"
    } else {
        why
    })
}
