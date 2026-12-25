use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shed_client::proto::tools::{Ref, Refs, Server, Source, Tools};

use crate::{Error, fail};

/// Where shed keeps the values of these servers.
pub const KEYS: &str = "shed-ui";

/// An MCP server that agents get.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub server: Server,
    pub on: bool,
    /// The only project that has it.
    pub project: Option<String>,
    /// The projects that do without it.
    pub without: Vec<String>,
    /// The id of a client that the person registered with the server.
    #[serde(default)]
    pub client: Option<String>,
}

/// Values that shed keeps, by the name it keeps them under.
pub type Values = Vec<(String, String)>;

impl Kept {
    /// What shed calls the value of `key`.
    pub fn secret(&self, key: &str) -> String {
        let project = self.project.as_ref().map(|p| format!("{p}."));
        format!("{}{}.{key}", project.unwrap_or_default(), self.server.name)
    }

    pub fn is(&self, name: &str, project: Option<&str>) -> bool {
        self.server.name == name && self.project.as_deref() == project
    }

    /// Hold `value` for `key`: the name of a variable when it is `${NAME}`, or a value for shed to keep.
    pub fn put(&mut self, key: &str, value: &str) -> Result<Option<(String, String)>, Error> {
        let variable = value.strip_prefix("${").and_then(|v| v.strip_suffix('}'));
        let variable = variable.map(|v| v.strip_prefix("env:").unwrap_or(v));
        let word = |v: &&str| v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if let Some(name) = variable.filter(word) {
            self.server
                .source
                .refs_mut()
                .insert(key.to_owned(), Ref::Env(name.to_owned()));
            return Ok(None);
        }
        if value.contains("${") {
            return fail(format!(
                "Type the whole value of {key}; it cannot be put together from parts"
            ));
        }
        let name = self.secret(key);
        self.server
            .source
            .refs_mut()
            .insert(key.to_owned(), Ref::Secret(name.clone()));
        Ok((!value.is_empty()).then(|| (name, value.to_owned())))
    }
}

/// A name that agents and shed take.
pub fn checked(name: &str) -> Result<&str, Error> {
    let fits = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_';
    if name.len() > 48 || !name.starts_with(|c: char| c.is_ascii_lowercase()) || !name.chars().all(fits) {
        return fail("A name starts with a small letter and has small letters, digits, - and _ only");
    }
    if name == crate::own::OWN {
        return fail("That name is taken by the service's own tools");
    }
    Ok(name)
}

/// A command line in words; quotes keep spaces.
pub fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    for c in line.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            None if c.is_whitespace() => out.extend(word.take()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    out
}

/// Where a server is, from the one line a person types.
pub fn source(line: &str) -> Result<Source, Error> {
    if line.starts_with("https://") || line.starts_with("http://") {
        return Ok(Source::Http {
            url: line.to_owned(),
            headers: Refs::new(),
        });
    }
    let mut words = words(line).into_iter();
    let Some(command) = words.next() else {
        return fail("Fill in the command or the address first");
    };
    Ok(Source::Stdio {
        command,
        args: words.collect(),
        env: Refs::new(),
    })
}

/// The line that [`source`] reads.
pub fn shown(source: &Source) -> String {
    match source {
        Source::Http { url, .. } | Source::Sse { url, .. } => url.clone(),
        Source::Stdio { command, args, .. } => {
            let quoted = |word: &String| {
                if word.is_empty() || word.contains(char::is_whitespace) {
                    format!("\"{word}\"")
                } else {
                    word.clone()
                }
            };
            let all: Vec<String> = std::iter::once(command).chain(args).map(quoted).collect();
            all.join(" ")
        }
    }
}

#[derive(Deserialize)]
struct Written {
    #[serde(rename = "type")]
    kind: Option<String>,
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(alias = "serverUrl")]
    url: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    oauth: Option<Registered>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Registered {
    client_id: Option<String>,
}

/// The servers in JSON as their docs write it, with the values that are for shed to keep.
pub fn read(json: &str, project: Option<&str>) -> Result<Vec<(Kept, Values)>, Error> {
    let whole: Value = serde_json::from_str(json).map_err(|e| Error(format!("That is not JSON: {e}")))?;
    let servers = whole.get("mcpServers").cloned().unwrap_or(whole);
    let servers: BTreeMap<String, Value> =
        serde_json::from_value(servers).map_err(|_| Error("There are no servers in that JSON".into()))?;
    let one = |(name, value): (String, Value)| {
        checked(&name)?;
        let written: Written = serde_json::from_value(value).map_err(|e| Error(format!("{name}: {e}")))?;
        let sse = written.kind.as_deref() == Some("sse");
        let source = match (written.command, written.url) {
            (Some(command), None) => Source::Stdio {
                command,
                args: written.args,
                env: Refs::new(),
            },
            (None, Some(url)) if sse => Source::Sse {
                url,
                headers: Refs::new(),
            },
            (None, Some(url)) => Source::Http {
                url,
                headers: Refs::new(),
            },
            _ => return fail(format!("{name} needs a command or a url")),
        };
        let mut kept = Kept {
            server: Server {
                name,
                source,
                tools: None,
                keys: None,
            },
            on: true,
            project: project.map(str::to_owned),
            without: Vec::new(),
            client: written.oauth.and_then(|o| o.client_id),
        };
        let mut values = Values::new();
        for (key, value) in written.env.iter().chain(&written.headers) {
            values.extend(kept.put(key, value)?);
        }
        Ok((kept, values))
    };
    servers.into_iter().map(one).collect()
}

/// What an agent in `project` gets. A project's own server wins over one of the same name.
pub fn given(all: &[Kept], project: Option<&str>) -> Tools {
    let own = |k: &&Kept| k.project.is_some() && k.project.as_deref() == project;
    let hidden = |k: &Kept| {
        let named = |o: &Kept| o.server.name == k.server.name;
        project.is_some_and(|p| k.without.iter().any(|w| w == p)) || all.iter().filter(own).any(named)
    };
    let shared = all.iter().filter(|k| k.project.is_none() && !hidden(k));
    let servers = all.iter().filter(own).chain(shared).filter(|k| k.on);
    Tools {
        servers: servers.map(|k| k.server.clone()).collect(),
        keys: Some(KEYS.to_owned()),
        ..Tools::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOCS: &str = r#"{"mcpServers": {
        "play": {"command": "npx", "args": ["a b", "x"], "env": {"TOKEN": "t0p", "HOME_DIR": "${HOME}"}},
        "web": {"url": "https://mcp.test/", "headers": {"Authorization": "Bearer k"}}}}"#;

    #[test]
    fn a_line_and_its_words_are_the_same_server() {
        let read = source("npx -y 'a b' \"\" c").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(shown(&read), "npx -y \"a b\" \"\" c");
        assert!(matches!(source("https://mcp.test/"), Ok(Source::Http { .. })));
        assert!(source("  ").is_err());
    }

    #[test]
    fn values_from_the_docs_go_to_shed_and_never_into_the_list() {
        let found = read(DOCS, None).unwrap_or_else(|e| panic!("{e}"));
        let values: Values = found.iter().flat_map(|(_, v)| v.clone()).collect();
        let kept = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        assert_eq!(
            values,
            [kept("play.TOKEN", "t0p"), kept("web.Authorization", "Bearer k")]
        );
        let json = serde_json::to_string(&found[0].0).unwrap_or_default();
        assert!(
            !json.contains("t0p") && json.contains(r#""HOME_DIR":{"env":"HOME"}"#),
            "{json}"
        );
        for bad in [
            "[",
            r#"{"Big": {"command": "x"}}"#,
            r#"{"a": {}}"#,
            r#"{"a": {"url": "https://x", "headers": {"A": "Bearer ${K}"}}}"#,
        ] {
            assert!(read(bad, None).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_project_adds_replaces_and_leaves_out_servers() {
        let mut all: Vec<Kept> = [None, Some("p")]
            .into_iter()
            .flat_map(|p| read(DOCS, p).unwrap_or_default())
            .map(|(kept, _)| kept)
            .collect();
        all.truncate(3);
        let names = |all: &[Kept], project| -> Vec<String> {
            let tools = given(all, project).servers.into_iter();
            tools.map(|s| s.name).collect()
        };
        assert_eq!(names(&all, None), ["play", "web"]);
        assert_eq!(given(&all, Some("p")).servers[0], all[2].server);
        all[1].without.push("p".into());
        assert_eq!(names(&all, Some("p")), ["play"]);
        all[2].on = false;
        assert_eq!(names(&all, Some("p")), [""; 0]);
    }
}
