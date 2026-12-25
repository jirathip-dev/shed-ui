mod find;

pub use find::{Skill, within};

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use shed_client::proto::RunParams;

use crate::Error;
use crate::hub::{Hub, World};

const KEY: &str = "skills";
const CODEX: &str = "CODEX_CONFIG";

/// The skills that agents do without.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hidden {
    pub every: BTreeSet<String>,
    /// By project, whether it hides a skill, whatever holds elsewhere.
    pub projects: BTreeMap<String, BTreeMap<String, bool>>,
}

impl Hidden {
    /// What an agent of `project` does without.
    pub fn within(&self, project: Option<&str>) -> BTreeSet<String> {
        let mut all = self.every.clone();
        for (name, off) in project.and_then(|p| self.projects.get(p)).into_iter().flatten() {
            if *off {
                all.insert(name.clone());
            } else {
                all.remove(name);
            }
        }
        all
    }

    /// Say what one project does with a skill; nothing for what holds everywhere.
    pub fn put(&mut self, project: &str, name: &str, off: Option<bool>) {
        let own = self.projects.entry(project.to_owned()).or_default();
        match off {
            Some(off) => own.insert(name.to_owned(), off),
            None => own.remove(name),
        };
        self.projects.retain(|_, own| !own.is_empty());
    }
}

fn codex(before: Option<&String>, names: &BTreeSet<String>) -> Result<String, Error> {
    let mut whole: Map<String, Value> = match before {
        Some(text) => serde_json::from_str(text).map_err(|e| Error(format!("{CODEX} is not a JSON object: {e}")))?,
        None => Map::new(),
    };
    let skills = whole.entry("skills").or_insert_with(|| json!({}));
    let mut rules = skills
        .get("config")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    rules.extend(names.iter().map(|name| json!({"name": name, "enabled": false})));
    match skills.as_object_mut() {
        Some(skills) => drop(skills.insert("config".into(), rules.into())),
        None => *skills = json!({"config": rules}),
    }
    Ok(Value::Object(whole).to_string())
}

fn leave_out(run: &mut RunParams, names: &BTreeSet<String>, known: &BTreeSet<Skill>) -> Result<(), Error> {
    if names.is_empty() {
        return Ok(());
    }
    match run.acp.as_deref() {
        Some("claude-acp") => {
            let folders = known.iter().filter(|s| names.contains(&s.name)).map(|s| &s.folder);
            let off: BTreeMap<&String, &str> = names.iter().chain(folders).map(|n| (n, "off")).collect();
            let settings = json!({"claudeCode": {"options": {"settings": {"skillOverrides": off}}}});
            run.meta = settings.as_object().cloned();
        }
        Some("codex-acp") => {
            let config = codex(run.env.get(CODEX), names)?;
            run.env.insert(CODEX.to_owned(), config);
        }
        _ => {}
    }
    Ok(())
}

impl World {
    pub fn hidden(&self) -> Hidden {
        self.db.get(KEY).ok().flatten().unwrap_or_default()
    }

    /// Take the hidden skills out of what the threads offer.
    pub fn hide_skills(&mut self) {
        let hidden = self.hidden();
        for live in self.threads.values_mut() {
            live.hidden = hidden.within(live.record.thread.project.as_deref());
        }
    }
}

impl Hub {
    pub fn hide(&self, hidden: &Hidden) -> Result<(), Error> {
        let mut world = self.world();
        world.db.set(KEY, hidden)?;
        world.hide_skills();
        for (id, live) in &world.threads {
            self.emit(live.offers(id));
        }
        Ok(())
    }

    /// Start `run` without what its project hides.
    pub fn without_skills(&self, run: &mut RunParams, project: Option<&str>) -> Result<(), Error> {
        let mut world = self.world();
        world.hide_skills();
        let names = world.hidden().within(project);
        drop(world);
        let mut known = within(&self.config.home);
        known.extend(within(&run.cwd));
        leave_out(run, &names, &known)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_hides_more_and_brings_back() {
        let mut hidden = Hidden {
            every: ["a".to_owned(), "b".to_owned()].into(),
            ..Hidden::default()
        };
        hidden.put("p", "a", Some(false));
        hidden.put("p", "c", Some(true));
        assert_eq!(hidden.within(Some("p")), ["b".to_owned(), "c".to_owned()].into());
        assert_eq!(hidden.within(Some("other")), hidden.every);
        hidden.put("p", "a", None);
        hidden.put("p", "c", None);
        assert!(hidden.projects.is_empty());
    }

    #[test]
    fn codex_keeps_the_settings_it_was_given() {
        let names = ["tidy".to_owned()].into();
        let given =
            r#"{"model": "x", "skills": {"bundled": {"enabled": false}, "config": [{"name": "a", "enabled": false}]}}"#;
        let now: Value = serde_json::from_str(&codex(Some(&given.to_owned()), &names).unwrap()).unwrap();
        let rules = json!([{"name": "a", "enabled": false}, {"name": "tidy", "enabled": false}]);
        assert_eq!(
            now,
            json!({"model": "x", "skills": {"bundled": {"enabled": false}, "config": rules}})
        );
        assert!(codex(Some(&"no".to_owned()), &names).is_err());
    }
}
