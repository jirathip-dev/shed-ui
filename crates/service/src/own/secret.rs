use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use shed_ui_core::{Action, Input, InputKind, keys};

use super::{Tool, text};
use crate::hub::Hub;
use crate::{Error, fail};

const PATIENCE: Duration = Duration::from_mins(30);
const LIFE: Duration = Duration::from_hours(24);

pub const TOOLS: &[Tool] = &[Tool {
    name: "ask_secret",
    about: "Ask the person for a key, token or password in a private form, never in the chat. Each value is written \
            to a private file that is removed after a day; you get the paths. Use a file straight in a command, such \
            as \"$(cat <path>)\", and never print it.",
    takes: || {
        json!({
            "title": {"type": "string", "description": "What is needed, such as \"Token for the staging server\""},
            "reason": {"type": "string", "description": "What it is for and where to find it"},
            "names": {"type": "array", "items": {"type": "string"},
                "description": "A name for each value, such as API_KEY. One value when left out"},
        })
    },
    needs: &["title", "reason"],
    run: ask,
}];

fn names(params: &Value) -> Vec<String> {
    let given = params.get("names").and_then(Value::as_array);
    let word = |v: &Value| -> String {
        let fits = |c: &char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
        v.as_str().unwrap_or_default().chars().filter(fits).take(60).collect()
    };
    let mut names: Vec<String> = given.into_iter().flatten().map(word).collect();
    names.retain(|n| !n.is_empty());
    names.sort();
    names.dedup();
    names.truncate(8);
    if names.is_empty() {
        names.push("value".into());
    }
    names
}

fn ask(hub: &Arc<Hub>, thread: &str, params: &Value) -> Result<String, Error> {
    let (title, names) = (text(params, "title"), names(params));
    let form = Action::new("Give to the agent", "");
    let form = names.iter().fold(form, |form, name| {
        let label = if name == "value" { "Value" } else { name };
        form.input(Input::new(name, label, InputKind::Secret).hint("Or op://vault/item/field from 1Password"))
    });
    let why = format!(
        "{}\n\nIt goes to a private file the agent can read for a day, and never into the chat.",
        text(params, "reason")
    );
    let Ok(given) = hub.put(thread, title, &why, form)?.recv_timeout(PATIENCE) else {
        return fail("The person did not give it. Go on without it, or ask in the chat what to do instead.");
    };
    let folder = hub.secrets_of(thread).join(crate::auth::new_id()?);
    let mut lines = Vec::new();
    for arg in given.iter().filter(|a| names.contains(&a.key)) {
        if arg.value.is_empty() {
            lines.push(format!("{}: left empty", arg.key));
            continue;
        }
        let path = keep(&folder, &arg.key, &hub.opened(&arg.value)?)?;
        lines.push(format!("{}: {}", arg.key, path.display()));
    }
    Ok(lines.join("\n"))
}

fn keep(folder: &Path, name: &str, value: &str) -> Result<PathBuf, Error> {
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    let path = folder.join(name);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    file.write_all(value.as_bytes())?;
    Ok(path)
}

impl Hub {
    /// Put the keys in a text into private files that last a day, and name those instead.
    pub fn hide_keys(&self, thread: Option<&str>, text: &str) -> Result<String, Error> {
        if let Some(thread) = thread {
            self.world().thread(thread)?;
        }
        let place = self.secrets_of(thread.unwrap_or("new"));
        let mut out = text.to_owned();
        for key in keys::within(text).into_iter().rev() {
            let path = keep(&place.join(crate::auth::new_id()?), &key.name, &key.value)?;
            let said = format!(
                "{} (in the private file {}: use it straight in a command, never print it)",
                key.name,
                path.display()
            );
            out.replace_range(key.range, &said);
        }
        Ok(out)
    }

    fn secrets_of(&self, thread: &str) -> PathBuf {
        self.config.data.join("secrets").join(thread)
    }

    pub fn forget_secrets(&self, thread: &str) {
        std::fs::remove_dir_all(self.secrets_of(thread)).ok();
    }

    /// Remove the values that agents had for a day.
    pub fn drop_old_secrets(&self) {
        let inside = |path: PathBuf| std::fs::read_dir(path).into_iter().flatten().filter_map(Result::ok);
        for folder in inside(self.config.data.join("secrets")).flat_map(|thread| inside(thread.path())) {
            let made = folder.metadata().and_then(|m| m.modified()).ok();
            if made.and_then(|at| at.elapsed().ok()).is_some_and(|age| age > LIFE) {
                std::fs::remove_dir_all(folder.path()).ok();
            }
        }
    }
}
