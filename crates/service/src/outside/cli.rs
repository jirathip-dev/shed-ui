use std::io::{Read as _, Write as _};
use std::path::Path;

use reqwest::StatusCode;
use reqwest::blocking::Response;
use serde_json::{Value, json};

use super::{HAND, Level, MOST};
use crate::{Error, fail};

const FLAGS: [&str; 4] = ["--worktree", "--full", "--wait", "--json"];
const VALUES: [&str; 9] = [
    "--access", "--back", "--build", "--agent", "--model", "--title", "--base", "--port", "--data",
];

/// What was typed.
#[derive(Default)]
pub struct Line {
    pub words: Vec<String>,
    given: Vec<(String, String)>,
}

impl Line {
    fn read(mut words: impl Iterator<Item = String>) -> Result<Self, Error> {
        let mut line = Self::default();
        while let Some(word) = words.next() {
            if FLAGS.contains(&word.as_str()) {
                line.given.push((word, "true".into()));
            } else if VALUES.contains(&word.as_str()) {
                let value = words.next().ok_or_else(|| Error(format!("{word} needs a value")))?;
                line.given.push((word, value));
            } else if word.starts_with("--") {
                return fail(format!("unknown option {word}"));
            } else {
                line.words.push(word);
            }
        }
        Ok(line)
    }

    pub fn get(&self, name: &str) -> &str {
        let found = self.given.iter().rfind(|(n, _)| n == name);
        found.map_or("", |(_, value)| value)
    }

    pub fn on(&self, name: &str) -> bool {
        !self.get(name).is_empty()
    }

    pub fn word(&self, at: usize, what: &str) -> Result<&str, Error> {
        let word = self.words.get(at).map(String::as_str);
        word.ok_or_else(|| Error(format!("Name {what}. See shed-ui-service --help")))
    }

    fn prompt(&self, at: usize) -> Result<String, Error> {
        match self.word(at, "the message")? {
            "-" => {
                let mut text = String::new();
                std::io::stdin().read_to_string(&mut text)?;
                Ok(text)
            }
            text => Ok(text.to_owned()),
        }
    }
}

/// How the failure begins when nothing answers at an address.
pub const SILENT: &str = "shed-ui is not running at";
/// What a call says that got something else than an answer of shed-ui.
pub const UNANSWERED: &str = "The service did not answer. Is it another version?";
/// How the failure begins when a computer does not let this one in any more.
pub const ENDED: &str = "It does not know this link any more";

/// The way to a running service.
pub struct Door {
    pub url: String,
    pub token: String,
    pub client: reqwest::blocking::Client,
    /// The most it asks to be allowed.
    pub most: Option<Level>,
    /// Whether the person asks for it themselves, in an app.
    pub hand: bool,
}

impl Door {
    fn sent(&self, body: &Value) -> Result<Result<Response, Error>, Error> {
        let mut asked = self.client.post(&self.url).bearer_auth(&self.token).json(body);
        if let Some(most) = self.most {
            asked = asked.header(MOST, most.id());
        }
        if self.hand {
            asked = asked.header(HAND, "1");
        }
        let silent = || Error(format!("{SILENT} {}", self.url));
        let answer = match asked.send() {
            Err(e) if e.is_connect() => return Ok(Err(silent())),
            answer => answer.map_err(|_| silent())?,
        };
        if answer.status() == StatusCode::UNAUTHORIZED {
            return Ok(fail(format!("{ENDED}. Link that computer again")));
        }
        Ok(Ok(answer))
    }

    pub fn call(&self, tool: &str, given: &Value) -> Result<Value, Error> {
        self.reach(tool, given)?
    }

    /// The same, but the outer error means that nobody knows whether it was done.
    pub fn reach(&self, tool: &str, given: &Value) -> Result<Result<Value, Error>, Error> {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": tool, "arguments": given}});
        let told = match self.sent(&body)? {
            Ok(answer) => answer.text().map_err(|e| Error(e.to_string()))?,
            Err(no) => return Ok(Err(no)),
        };
        let lines = told.lines().filter_map(|l| l.strip_prefix("data: "));
        let told: Option<Value> = lines.filter_map(|l| serde_json::from_str(l).ok()).next_back();
        let result = told.and_then(|t| t.get("result").cloned());
        let result = result.ok_or_else(|| Error(UNANSWERED.into()))?;
        if result.get("isError") == Some(&json!(true)) {
            return Ok(fail(shed_ui_forge::text(&result, "/content/0/text")));
        }
        Ok(Ok(result))
    }

    fn wait(&self, thread: &str) -> Result<Value, Error> {
        loop {
            let told = self.call("thread_wait", &json!({"thread": thread, "seconds": 60}))?;
            if !matches!(status(&told).as_str(), "working" | "starting") {
                return Ok(told);
            }
        }
    }
}

fn status(told: &Value) -> String {
    shed_ui_forge::text(told, "/structuredContent/status")
}

pub fn say(line: &Line, told: &Value, words: &str) -> Result<(), Error> {
    let data = told.get("structuredContent").cloned().unwrap_or_default();
    let mut out = std::io::stdout();
    if line.on("--json") {
        writeln!(out, "{data:#}")?;
    } else if !words.is_empty() {
        writeln!(out, "{}", words.trim_end())?;
    }
    Ok(())
}

fn ended(door: &Door, line: &Line, thread: &str) -> Result<u8, Error> {
    let told = door.wait(thread)?;
    let words = shed_ui_forge::text(&told, "/structuredContent/messages/0/text");
    say(line, &told, &words)?;
    Ok(match status(&told).as_str() {
        "failed" => 1,
        "waits for the person" => 2,
        "stopped" => {
            writeln!(std::io::stderr(), "stopped")?;
            3
        }
        _ => 0,
    })
}

fn thread(door: &Door, line: &Line) -> Result<u8, Error> {
    let verb = line.word(1, "what to do")?;
    let whole = |told: &Value| shed_ui_forge::text(told, "/content/0/text");
    let id = || line.word(2, "the thread");
    match verb {
        "list" => {
            let query = line.words.get(2).map_or("", String::as_str);
            let told = door.call("threads", &json!({"query": query}))?;
            say(line, &told, &whole(&told))?;
        }
        "start" => {
            let place = line.word(2, "the project, or - for none")?;
            let folder = Path::new(place).canonicalize().ok().filter(|p| p.is_dir());
            let place = if place == "-" {
                String::new()
            } else {
                folder.map_or_else(|| place.to_owned(), |f| f.display().to_string())
            };
            let access = if line.on("--full") { "full" } else { "ask" };
            let mut given = json!({"project": place, "prompt": line.prompt(3)?, "agent": line.get("--agent"),
                "model": line.get("--model"), "title": line.get("--title"), "base": line.get("--base"),
                "access": access});
            if let (true, Some(given)) = (line.on("--worktree") || line.on("--base"), given.as_object_mut()) {
                given.insert("worktree".into(), json!(true));
            }
            let told = door.call("thread_start", &given)?;
            let new = shed_ui_forge::text(&told, "/structuredContent/thread");
            if line.on("--wait") {
                return ended(door, line, &new);
            }
            say(line, &told, &new)?;
        }
        "send" => {
            let told = door.call("thread_send", &json!({"thread": id()?, "text": line.prompt(3)?}))?;
            if line.on("--wait") {
                return ended(door, line, id()?);
            }
            say(line, &told, "")?;
        }
        "show" => {
            let told = door.call("thread_read", &json!({"thread": id()?, "messages": 200}))?;
            say(line, &told, &whole(&told))?;
        }
        "wait" => return ended(door, line, id()?),
        "stop" => say(line, &door.call("thread_stop", &json!({"thread": id()?}))?, "")?,
        "settle" | "unsettle" => {
            let given = json!({"thread": id()?, "settled": verb == "settle"});
            say(line, &door.call("thread_settle", &given)?, "")?;
        }
        _ => return fail(format!("There is no thread {verb}. See shed-ui-service --help")),
    }
    Ok(0)
}

/// Talk to the running service from a terminal. Returns the exit code.
pub fn run(words: impl Iterator<Item = String>, home: &Path) -> Result<u8, Error> {
    let line = Line::read(words)?;
    let port = Some(line.get("--port")).filter(|p| !p.is_empty()).unwrap_or("7795");
    let url = format!("http://127.0.0.1:{port}/mcp");
    if line.words == ["mcp", "url"] {
        writeln!(std::io::stdout(), "{url}")?;
        return Ok(0);
    }
    let data = Some(line.get("--data")).filter(|d| !d.is_empty());
    let data = data.map_or_else(|| home.join(".shed-ui"), Into::into);
    let token = std::fs::read_to_string(data.join("token"));
    let token = token.map_err(|_| Error("shed-ui has not run on this computer yet".into()))?;
    let door = Door {
        url,
        token: token.trim().to_owned(),
        client: crate::relay::client(true).map_err(Error)?,
        most: None,
        hand: false,
    };
    match line.word(0, "what to do")? {
        "thread" => thread(&door, &line),
        "computer" => super::machine::computer(&door, &line),
        other => fail(format!("There is no {other}. See shed-ui-service --help")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_stand_anywhere_and_unknown_ones_are_refused() {
        let read = |text: &str| Line::read(text.split(' ').map(str::to_owned));
        let line = read("thread start --model small . --wait Fix").unwrap();
        assert_eq!(line.words, ["thread", "start", ".", "Fix"]);
        assert!(line.on("--wait") && !line.on("--json") && line.get("--model") == "small");
        assert!(read("thread start --key x . Fix").is_err());
        assert!(read("thread list --what").is_err() && read("thread list --model").is_err());
    }
}
