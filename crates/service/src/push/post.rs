use std::io::Write as _;
use std::process::{Command, Stdio};

use serde_json::Value;

use super::Phone;
use crate::{Error, fail};

/// One alert on its way to one phone.
pub struct Letter<'a> {
    pub phone: &'a Phone,
    pub address: &'a str,
    pub bearer: &'a str,
    /// A later alert with the same name takes the place of this one.
    pub name: &'a str,
    pub body: &'a Value,
}

/// What became of an alert.
#[derive(Debug, PartialEq, Eq)]
pub enum Fate {
    Taken,
    Gone,
    Refused(String),
}

fn fate(answer: &str) -> Fate {
    let (said, code) = answer.rsplit_once('\n').unwrap_or(("", answer));
    let said: Value = serde_json::from_str(said).unwrap_or_default();
    let why = said.get("reason").and_then(Value::as_str).unwrap_or_default();
    match (code.trim(), why) {
        ("200", _) => Fate::Taken,
        ("410", _) | (_, "BadDeviceToken" | "Unregistered") => Fate::Gone,
        (code, why) => Fate::Refused(format!("Apple answered {code} {}", crate::writer::cut(why, 80))),
    }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

impl Letter<'_> {
    fn lines(&self) -> String {
        let server = match (self.address, self.phone.sandbox) {
            ("", true) => "https://api.sandbox.push.apple.com",
            ("", false) => "https://api.push.apple.com",
            (own, _) => own.trim_end_matches('/'),
        };
        let set = |key: &str, value: &str| format!("{key} = {}\n", quoted(value));
        let head = |name: &str, value: &str| set("header", &format!("{name}: {value}"));
        [
            set("url", &format!("{server}/3/device/{}", self.phone.token)),
            head("authorization", &format!("bearer {}", self.bearer)),
            head("apns-topic", &self.phone.topic),
            head("apns-push-type", "alert"),
            head("apns-priority", "10"),
            head("apns-collapse-id", self.name),
            head("content-type", "application/json"),
            set("data-binary", &self.body.to_string()),
        ]
        .concat()
    }

    /// Hand it over. Apple only speaks HTTP/2, which curl does and the service's own client does not.
    pub fn send(&self) -> Result<Fate, Error> {
        let mut asked = Command::new("curl");
        asked.args([
            "-q",
            "-sS",
            "--max-time",
            "15",
            "--proto",
            "=https,http",
            "-w",
            "\n%{http_code}",
        ]);
        if self.address.starts_with("http://") {
            asked.args(["--noproxy", "*"]);
        }
        let asked = asked.args(["--config", "-"]).stdin(Stdio::piped());
        let mut asked = asked.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        if let Some(mut way) = asked.stdin.take() {
            way.write_all(self.lines().as_bytes()).ok();
        }
        let answer = asked.wait_with_output()?;
        if !answer.status.success() {
            let why = String::from_utf8_lossy(&answer.stderr);
            return fail(format!(
                "The push server cannot be reached: {}",
                crate::writer::cut(why.trim(), 200)
            ));
        }
        Ok(fate(&String::from_utf8_lossy(&answer.stdout)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_without_the_app_is_told_apart_from_a_refusal() {
        assert_eq!(fate("\n200"), Fate::Taken);
        assert_eq!(fate("{\"reason\":\"Unregistered\"}\n410"), Fate::Gone);
        assert_eq!(fate("{\"reason\":\"BadDeviceToken\"}\n400"), Fate::Gone);
        let why = "Apple answered 403 InvalidProviderToken".to_owned();
        assert_eq!(fate("{\"reason\":\"InvalidProviderToken\"}\n403"), Fate::Refused(why));
    }

    #[test]
    fn what_goes_to_curl_stays_inside_its_quotes() {
        assert_eq!(quoted(r#"{"a":"\n"}"#), r#""{\"a\":\"\\n\"}""#);
    }
}
