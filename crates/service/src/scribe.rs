use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shed_ui_core::fmt::upload_name;
use shed_ui_forge::safe_for_token;

use crate::hub::Hub;
use crate::pen::told;
use crate::{Error, fail};

const PLACE: &str = "scribe";
const PATIENCE: Duration = Duration::from_secs(180);
const WORDS: usize = 100;

/// The services whose form is known: id, name, address and the model to start with.
pub const SCRIBES: [(&str, &str, &str, &str); 5] = [
    ("openai", "OpenAI", "https://api.openai.com/v1", "gpt-4o-transcribe"),
    ("elevenlabs", "ElevenLabs", "https://api.elevenlabs.io/v1", "scribe_v1"),
    (
        "groq",
        "Groq",
        "https://api.groq.com/openai/v1",
        "whisper-large-v3-turbo",
    ),
    ("mistral", "Mistral", "https://api.mistral.ai/v1", "voxtral-mini-latest"),
    ("own", "Your own server", "", "whisper-1"),
];

/// Who writes down recordings, and what is done with dictated words.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scribe {
    pub kind: String,
    pub address: String,
    pub model: String,
    pub key: String,
}

/// The names and words a person listed, on lines or between commas.
pub fn spellings(text: &str) -> Vec<String> {
    let all = text.split(['\n', ',', ';']).map(str::trim).filter(|w| !w.is_empty());
    all.take(WORDS).map(str::to_owned).collect()
}

fn form(line: &str, name: &str, bytes: &[u8], fields: &[(&str, &str)]) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 1_000);
    for (key, value) in fields {
        let head = format!("--{line}\r\ncontent-disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n");
        body.extend(head.into_bytes());
    }
    let name = name.replace(['"', '\r', '\n'], "-");
    let head = format!(
        "--{line}\r\ncontent-disposition: form-data; name=\"file\"; filename=\"{name}\"\r\ncontent-type: \
         audio/wav\r\n\r\n"
    );
    body.extend(head.into_bytes());
    body.extend(bytes);
    body.extend(format!("\r\n--{line}--\r\n").into_bytes());
    body
}

impl Scribe {
    pub fn check(&self) -> Result<(), Error> {
        if !safe_for_token(&self.address) {
            return fail("A recording is only sent over https, or to this computer");
        }
        Ok(())
    }

    /// What was said in a recording.
    pub fn write_down(&self, name: &str, bytes: &[u8], language: &str, words: &[String]) -> Result<String, Error> {
        self.check()?;
        let eleven = self.kind == "elevenlabs";
        let language = language.split(['-', '_']).next().unwrap_or_default();
        let words = words.join(", ");
        let mut fields = vec![(if eleven { "model_id" } else { "model" }, self.model.as_str())];
        if !language.is_empty() {
            fields.push((if eleven { "language_code" } else { "language" }, language));
        }
        if !words.is_empty() && matches!(self.kind.as_str(), "openai" | "groq" | "own") {
            fields.push(("prompt", &words));
        }
        let line = format!("shed-ui-{}", crate::auth::new_id()?);
        let body = form(&line, name, bytes, &fields);
        let place = if eleven {
            "speech-to-text"
        } else {
            "audio/transcriptions"
        };
        let url = format!("{}/{place}", self.address.trim_end_matches('/'));
        let client = crate::relay::client(url.starts_with("http://")).map_err(Error)?;
        let mut asked = client
            .post(url)
            .timeout(PATIENCE)
            .header("content-type", format!("multipart/form-data; boundary={line}"));
        if !self.key.is_empty() {
            asked = if eleven {
                asked.header("xi-api-key", &self.key)
            } else {
                asked.bearer_auth(&self.key)
            };
        }
        let told = told("The speech service", asked.body(body))?;
        match told.pointer("/text").and_then(Value::as_str) {
            Some(text) => Ok(text.trim().to_owned()),
            None => fail("The speech service answered without a text"),
        }
    }
}

impl Hub {
    pub fn scribe(&self) -> Option<Scribe> {
        self.world().db.get(PLACE).ok().flatten()
    }

    pub fn set_scribe(&self, scribe: Option<&Scribe>) -> Result<(), Error> {
        let world = self.world();
        match scribe {
            Some(scribe) => world.db.set(PLACE, scribe),
            None => world.db.remove(PLACE),
        }
    }

    /// Have the chosen service write down a kept recording, and forget the recording.
    pub fn transcribed(&self, upload: &str, language: &str) -> Result<String, Error> {
        let bytes = self.read_upload(upload);
        self.drop_upload(upload);
        let Some(scribe) = self.scribe() else {
            return fail("Choose a speech service first, under Settings, More, Voice");
        };
        let key = self.opened(&scribe.key)?;
        let words = spellings(&self.writer().words);
        Scribe { key, ..scribe }.write_down(upload_name(upload), &bytes?, language, &words)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_read_from_lines_and_commas() {
        assert_eq!(spellings("Shed, Drover\n\n Anvil ;"), ["Shed", "Drover", "Anvil"]);
        assert_eq!(spellings(&"a,".repeat(300)).len(), WORDS);
    }

    #[test]
    fn a_form_holds_the_fields_and_the_sound() {
        let body = String::from_utf8(form("x", "a\"b.wav", b"sound", &[("model", "m")])).unwrap();
        assert!(body.starts_with("--x\r\ncontent-disposition: form-data; name=\"model\"\r\n\r\nm\r\n--x\r\n"));
        assert!(body.contains("filename=\"a-b.wav\"") && body.ends_with("\r\n\r\nsound\r\n--x--\r\n"));
    }

    #[test]
    fn a_recording_never_leaves_unencrypted() {
        let scribe = |address: &str| Scribe {
            address: address.into(),
            ..Scribe::default()
        };
        assert!(scribe("http://speech.example.com/v1").check().is_err());
        assert!(scribe("https://speech.example.com/v1").check().is_ok());
        assert!(scribe("http://127.0.0.1:8080/v1").check().is_ok());
    }
}
