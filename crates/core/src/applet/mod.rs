mod look;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const HOST: &str = include_str!("host.js");
const TALLEST: u32 = 2_400;

/// A view a server gave for one call of its tool, shown in the thread.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Applet {
    pub title: String,
    pub server: String,
    /// The upload that holds it, as [`Kept`].
    pub file: String,
}

/// The places on the web that a view may use.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Csp {
    pub connect_domains: Vec<String>,
    pub resource_domains: Vec<String>,
    pub frame_domains: Vec<String>,
    pub base_uri_domains: Vec<String>,
}

/// A tool of the view's server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offered {
    pub name: String,
    pub title: String,
    /// The server says it changes nothing.
    pub reads: bool,
    /// The view may call it.
    pub open: bool,
}

/// All that a view needs, also when its server is gone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub html: String,
    pub csp: Csp,
    /// The tool that was called, as the server describes it.
    pub tool: Value,
    pub input: Value,
    pub result: Value,
    pub tools: Vec<Offered>,
}

/// Something a view wants from the app around it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Wanted {
    pub id: u64,
    pub method: String,
    /// `fullscreen` or `inline`, when it wants another size.
    pub mode: Option<String>,
    /// The request, for the service.
    pub body: String,
}

/// What a view did since the last look.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Taken {
    pub high: u32,
    pub asks: Vec<Wanted>,
}

/// What the service says to a view's request. At most one is there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    /// The rest of the JSON-RPC answer.
    pub answer: Option<String>,
    /// What to ask the person before the service does it.
    pub question: Option<String>,
    /// A link for the app to open.
    pub link: Option<String>,
}

/// The bytes behind text in base64.
#[must_use]
pub fn unfold(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut held, mut bits) = (0_u32, 0_u32);
    for byte in text.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=') {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        (held, bits) = ((held << 6 | u32::from(value)) & 0xffff, bits + 6);
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from(held >> bits & 0xff).ok()?);
        }
    }
    Some(out)
}

fn place(word: &str) -> bool {
    let Some(rest) = word.strip_prefix("https://").or_else(|| word.strip_prefix("wss://")) else {
        return false;
    };
    let host = rest.strip_prefix("*.").unwrap_or(rest);
    let fits = |c: char| c.is_ascii_alphanumeric() || ".-:/_~%".contains(c);
    host.starts_with(|c: char| c.is_ascii_alphanumeric()) && host.chars().all(fits)
}

fn places(words: &[String]) -> String {
    let good = words.iter().filter(|w| place(w)).map(String::as_str);
    good.collect::<Vec<_>>().join(" ")
}

fn rules(csp: &Csp) -> String {
    let or_none = |words: &[String]| Some(places(words)).filter(|p| !p.is_empty()).unwrap_or("'none'".into());
    let from = places(&csp.resource_domains);
    format!(
        "default-src 'none'; script-src 'unsafe-inline' {from}; style-src 'unsafe-inline' {from}; \
         img-src data: blob: {from}; font-src data: {from}; media-src data: blob: {from}; connect-src {}; \
         frame-src {}; base-uri {}; object-src 'none'; form-action 'none'",
        or_none(&csp.connect_domains),
        or_none(&csp.frame_domains),
        or_none(&csp.base_uri_domains),
    )
}

/// The whole page to load for a kept view, or none when the file is damaged.
#[must_use]
pub fn page(kept: &str, dark: bool, touch: bool) -> Option<String> {
    let kept: Kept = serde_json::from_str(kept).ok()?;
    let framed = Some(places(&kept.csp.frame_domains)).filter(|p| !p.is_empty());
    let framed = framed.unwrap_or("'none'".into());
    let given = json!({
        "dark": dark, "touch": touch, "looks": [look::variables(false), look::variables(true)],
        "rules": rules(&kept.csp), "tallest": TALLEST, "kept": kept,
    });
    let given = given.to_string().replace('<', "\\u003c");
    let script = HOST.replacen("GIVEN", &given, 1);
    Some(format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"frame-src {framed}\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"></head>\
         <body><script>{script}</script></body></html>"
    ))
}

/// Script that gives what [`taken`] reads.
pub const TAKE: &str = "window.shedUi ? shedUi.take() : ''";

/// What the view did, from what [`TAKE`] gave.
#[must_use]
pub fn taken(text: &str) -> Option<Taken> {
    serde_json::from_str(text).ok()
}

/// Script that answers a request with the rest of a JSON-RPC answer.
#[must_use]
pub fn give(id: u64, answer: &str) -> String {
    let answer: Value = serde_json::from_str(answer).unwrap_or_default();
    format!("shedUi.give({id}, {answer}); ''")
}

/// The answer to a request that failed or was declined.
#[must_use]
pub fn refusal(why: &str) -> String {
    json!({"error": {"code": -32000, "message": why}}).to_string()
}

/// The answer to a request for another size.
#[must_use]
pub fn sized(whole: bool) -> String {
    json!({"result": {"mode": if whole { "fullscreen" } else { "inline" }}}).to_string()
}

/// Script that shows the view dark or light.
#[must_use]
pub fn look(dark: bool) -> String {
    format!("window.shedUi?.look({dark}); ''")
}

/// Script that lets the view fill its place, or be as high as it likes.
#[must_use]
pub fn fill(whole: bool) -> String {
    format!("window.shedUi?.fill({whole}); ''")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_uses_only_the_places_its_server_names() {
        let words = |all: &[&str]| all.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        assert_eq!(rules(&Csp::default()).matches("'none'").count(), 6);
        let rules = rules(&Csp {
            connect_domains: words(&["https://api.test", "http://plain.test", "wss://live.test:8443"]),
            resource_domains: words(&[
                "https://*.cdn.test/lib",
                "https://x.test; script-src *",
                "'unsafe-eval'",
                "*",
            ]),
            ..Csp::default()
        });
        assert!(
            rules.contains("connect-src https://api.test wss://live.test:8443;"),
            "{rules}"
        );
        assert!(
            rules.contains("script-src 'unsafe-inline' https://*.cdn.test/lib;"),
            "{rules}"
        );
        assert!(rules.contains("frame-src 'none'") && !rules.contains("x.test"));
    }

    #[test]
    fn nothing_a_server_sent_can_end_the_script_around_it() {
        let kept = Kept {
            html: "</script><script>evil()</script>GIVEN".into(),
            result: json!({"content": [{"type": "text", "text": "<!--"}]}),
            ..Kept::default()
        };
        let page = page(&serde_json::to_string(&kept).unwrap(), true, false).unwrap();
        assert_eq!(
            (page.matches("<script>").count(), page.matches("</script>").count()),
            (1, 1)
        );
        assert!(!page.contains("<!--") && page.contains("\\u003cscript>evil()"));
        assert_eq!(super::page("{", true, false), None);
    }

    #[test]
    fn a_page_can_come_in_letters() {
        for text in ["", "a", "ab", "abc", "<!doctype html>é"] {
            let there = crate::sketch::inline("a.png", text.as_bytes());
            let letters = there.split_once(',').unwrap().1;
            assert_eq!(unfold(letters).as_deref(), Some(text.as_bytes()));
        }
        assert_eq!(unfold("a*"), None);
    }

    #[test]
    fn requests_and_answers_cross_as_text() {
        let text = r#"{"high": 320, "asks": [{"id": 1, "method": "ui/request-display-mode", "mode": "fullscreen",
            "body": "{}"}]}"#;
        let found = taken(text).unwrap();
        assert_eq!((found.high, found.asks[0].mode.as_deref()), (320, Some("fullscreen")));
        assert_eq!(taken(""), None);
        assert_eq!(give(1, r#"{"result": {}}"#), r#"shedUi.give(1, {"result":{}}); ''"#);
        assert_eq!(give(1, "evil()"), "shedUi.give(1, null); ''");
    }
}
