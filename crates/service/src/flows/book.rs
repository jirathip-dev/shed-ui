use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{held, node};
use crate::auth::hash;
use crate::hub::Hub;
use crate::{Error, fail};

const KINDS: [&str; 4] = ["ts", "mts", "js", "mjs"];
const PATIENCE: Duration = Duration::from_secs(20);

/// Which projects a workflow looks at for something new: some by name, or every one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Reach {
    All(bool),
    Some(Vec<String>),
}

impl Reach {
    pub fn holds(this: Option<&Self>, name: &str) -> bool {
        match this {
            None => false,
            Some(Self::All(all)) => *all,
            Some(Self::Some(names)) => names.iter().any(|n| n.eq_ignore_ascii_case(name)),
        }
    }
}

/// A workflow file, as it describes itself.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Script {
    #[serde(skip)]
    pub name: String,
    #[serde(skip)]
    pub file: PathBuf,
    #[serde(skip)]
    pub error: Option<String>,
    #[serde(skip)]
    stamp: String,
    pub about: Option<String>,
    /// The JSON schema of what it is given.
    pub takes: Option<Value>,
    pub every: Option<u64>,
    pub daily: Option<String>,
    pub limit: Option<usize>,
    pub hook: Option<bool>,
    pub issues: Option<Reach>,
    pub pulls: Option<Reach>,
    pub retry: Option<Vec<u64>>,
    pub ends: bool,
}

fn stamp(folder: &Path, deep: usize) -> Vec<String> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = entry.metadata() else { continue };
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        if meta.is_dir() && deep > 0 {
            all.extend(stamp(&entry.path(), deep - 1));
        } else {
            let at = meta.modified().ok().and_then(|m| m.duration_since(UNIX_EPOCH).ok());
            all.push(format!("{name} {} {}", meta.len(), at.unwrap_or_default().as_nanos()));
        }
    }
    all.sort();
    all
}

/// Whether a name can be one of a workflow file.
pub fn sound(name: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    !name.is_empty() && name.len() <= 80 && !name.starts_with('.') && name.chars().all(fits)
}

impl Hub {
    pub fn flow_folder(&self) -> PathBuf {
        self.config.data.join("workflows")
    }

    fn flow_files(&self) -> Vec<(String, PathBuf)> {
        let found = std::fs::read_dir(self.flow_folder()).into_iter().flatten().flatten();
        let mut all: Vec<(String, PathBuf)> = found
            .filter_map(|f| {
                let path = f.path();
                let kind = path.extension()?.to_str()?;
                let name = path.file_stem()?.to_str()?.to_owned();
                (KINDS.contains(&kind) && sound(&name) && path.is_file()).then_some((name, path))
            })
            .collect();
        all.sort();
        all.dedup_by(|a, b| a.0 == b.0);
        all
    }

    fn describe(&self, name: String, file: PathBuf, stamp: String) -> Script {
        let mut told = Value::Null;
        let order = json!({"what": "about", "id": "", "given": null, "marks": {}, "store": {}});
        let hear = |said: Value| {
            if said.get("log").is_none() {
                told = said;
            }
        };
        let ran = node::run(&self.config.home, &file, order, PATIENCE, |_| (), hear);
        let about = ran.and_then(|()| match told.get("about") {
            Some(about) => Ok(serde_json::from_value::<Script>(about.clone())?),
            None => fail(crate::own::text(&told, "broke").to_owned()),
        });
        let mut script = about.unwrap_or_else(|e| Script {
            error: Some(e.0),
            ..Script::default()
        });
        (script.name, script.file, script.stamp) = (name, file, stamp);
        script
    }

    /// The workflow files, read again when one of them changed.
    pub fn scripts(&self) -> Vec<Script> {
        if !self.flows_on() {
            return Vec::new();
        }
        let stamp = stamp(&self.flow_folder(), 4).join("\n");
        let files = self.flow_files();
        let mut out = Vec::new();
        for (name, file) in files {
            let known = held(&self.runs.scripts).get(&name).cloned();
            let known = known.filter(|s| s.stamp == stamp && s.file == file);
            let script = known.unwrap_or_else(|| self.describe(name.clone(), file, stamp.clone()));
            held(&self.runs.scripts).insert(name, script.clone());
            out.push(script);
        }
        out
    }

    pub fn script(&self, name: &str) -> Result<Script, Error> {
        if !self.flows_on() {
            return fail("Workflow files are off. Turn them on under Workflows");
        }
        let found = self.scripts().into_iter().find(|s| s.name == name);
        let found = found.ok_or_else(|| Error(format!("There is no workflow file called {name}")))?;
        match &found.error {
            Some(why) => fail(format!("{name} cannot be read: {why}")),
            None => Ok(found),
        }
    }

    pub(super) fn copied(&self, script: &Script) -> Result<String, Error> {
        let text = std::fs::read_to_string(&script.file)?;
        let whole = hash(&text);
        let kind = script
            .file
            .extension()
            .map_or_default(|e| e.to_string_lossy().into_owned());
        let name = format!(".{}.{}.{kind}", script.name, whole.get(..12).unwrap_or(&whole));
        let to = self.flow_folder().join(&name);
        if !to.is_file() {
            std::fs::write(to, text)?;
        }
        Ok(name)
    }

    pub(super) fn drop_copies(&self, used: &[String]) {
        for entry in std::fs::read_dir(self.flow_folder()).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let mut parts = name.rsplit('.').skip(1);
            let ours = parts
                .next()
                .is_some_and(|h| h.len() == 12 && h.chars().all(|c| c.is_ascii_hexdigit()));
            if name.starts_with('.') && ours && !used.contains(&name) {
                std::fs::remove_file(entry.path()).ok();
            }
        }
    }
}
