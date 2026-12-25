use std::io::Read as _;
use std::time::Duration;

use reqwest::blocking::{RequestBuilder, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shed_ui_forge::safe_for_token;

use crate::hub::Hub;
use crate::{Error, fail};

const PLACE: &str = "pen";
const PATIENCE: Duration = Duration::from_mins(2);
const LONGEST: u64 = 8 << 20;
const MOST: u32 = 4_000;
const CLAUDE: &str = "anthropic";

/// The services that write without an agent: id, name and address.
pub const PENS: [(&str, &str, &str); 4] = [
    (CLAUDE, "Anthropic", "https://api.anthropic.com/v1"),
    ("openai", "OpenAI", "https://api.openai.com/v1"),
    ("openrouter", "OpenRouter", "https://openrouter.ai/api/v1"),
    ("own", "Your own server", ""),
];

/// A model behind a key that writes titles and other short texts, faster than an agent does.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pen {
    pub kind: String,
    pub address: String,
    pub key: String,
    /// Empty until one was chosen; the agent writes until then.
    pub model: String,
}

/// The answer of a service that speaks JSON, or what it says went wrong.
pub fn told(who: &str, asked: RequestBuilder) -> Result<Value, Error> {
    let answer: Response = asked
        .send()
        .map_err(|e| Error(format!("{who} cannot be reached: {}", e.without_url())))?;
    let status = answer.status();
    let mut told = String::new();
    answer.take(LONGEST).read_to_string(&mut told)?;
    let told: Value = serde_json::from_str(&told).unwrap_or_default();
    if status.is_success() {
        return Ok(told);
    }
    let why = ["/error/message", "/detail/message", "/error", "/message"];
    let why = why.iter().find_map(|at| told.pointer(at)?.as_str());
    let why = crate::writer::cut(why.unwrap_or("nothing useful"), 300);
    fail(format!("{who} said {}: {why}", status.as_u16()))
}

impl Pen {
    pub fn name(&self) -> &str {
        let known = PENS.iter().find(|(id, ..)| *id == self.kind);
        known.map_or("Your own server", |(_, name, _)| name)
    }

    pub fn check(&self) -> Result<(), Error> {
        if !safe_for_token(&self.address) {
            return fail("What you write is only sent over https, or to this computer");
        }
        Ok(())
    }

    fn ask(&self, place: &str, body: Option<&Value>) -> Result<Value, Error> {
        self.check()?;
        let url = format!("{}/{place}", self.address.trim_end_matches('/'));
        let client = crate::relay::client(url.starts_with("http://")).map_err(Error)?;
        let mut asked = match body {
            Some(body) => client.post(url).json(body),
            None => client.get(url),
        }
        .timeout(PATIENCE);
        if self.kind == CLAUDE {
            asked = asked
                .header("x-api-key", &self.key)
                .header("anthropic-version", "2023-06-01");
        } else if !self.key.is_empty() {
            asked = asked.bearer_auth(&self.key);
        }
        told(self.name(), asked)
    }

    /// The models behind the key.
    pub fn models(&self) -> Result<Vec<String>, Error> {
        let place = if self.kind == CLAUDE {
            "models?limit=200"
        } else {
            "models"
        };
        let told = self.ask(place, None)?;
        let all = told.pointer("/data").and_then(Value::as_array);
        let ids = all.into_iter().flatten().filter_map(|m| m.get("id")?.as_str());
        let mut ids: Vec<String> = ids.map(str::to_owned).collect();
        ids.sort();
        ids.dedup();
        Ok(ids)
    }

    /// What the model answers to one question.
    pub fn write(&self, question: &str) -> Result<String, Error> {
        let messages = json!([{"role": "user", "content": question}]);
        let text = if self.kind == CLAUDE {
            let body = json!({"model": self.model, "max_tokens": MOST, "messages": messages});
            let told = self.ask("messages", Some(&body))?;
            let parts = told.pointer("/content").and_then(Value::as_array);
            let parts = parts.into_iter().flatten().filter_map(|p| p.get("text")?.as_str());
            parts.collect::<Vec<_>>().join("")
        } else {
            let body = json!({"model": self.model, "messages": messages});
            let told = self.ask("chat/completions", Some(&body))?;
            shed_ui_forge::text(&told, "/choices/0/message/content")
        };
        if text.trim().is_empty() {
            return fail(format!("{} answered with nothing. Try another model", self.name()));
        }
        Ok(text)
    }
}

impl Hub {
    pub fn pen(&self) -> Option<Pen> {
        self.world().db.get(PLACE).ok().flatten()
    }

    pub fn set_pen(&self, pen: Option<&Pen>) -> Result<(), Error> {
        let world = self.world();
        match pen {
            Some(pen) => world.db.set(PLACE, pen),
            None => world.db.remove(PLACE),
        }
    }

    /// The pen with its real key, ready to write.
    pub fn open_pen(&self, pen: Pen) -> Result<Pen, Error> {
        let key = self.opened(&pen.key)?;
        Ok(Pen { key, ..pen })
    }
}
