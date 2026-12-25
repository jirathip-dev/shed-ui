use serde::{Deserialize, Serialize};

/// A page an agent made and showed in its thread.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sketch {
    pub title: String,
    /// The upload that holds its HTML.
    pub file: String,
    /// What it says, for searching.
    pub words: String,
}

const WORDS: usize = 4_000;

const RULES: &str = "default-src 'none'; script-src 'unsafe-inline' https:; style-src 'unsafe-inline' https:; \
                     img-src data: blob: https:; media-src data: blob: https:; font-src data: https:; \
                     connect-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'";

const LIGHT: &str = "color-scheme:light;--bg:#ffffff;--card:#f7f7f8;--fg:#18181b;--muted:#63636c;--border:#e4e4e7;\
                     --accent:#3355d8;--good:#047857;--warn:#b45309;--bad:#c81e1e;\
                     --series-1:#3355d8;--series-2:#eb6834;--series-3:#199e70;--series-4:#8e44ad";

const DARK: &str = "color-scheme:dark;--bg:#0a0a0b;--card:#141416;--fg:#f4f4f5;--muted:#a1a1aa;--border:#27272a;\
                    --accent:#5b7cfa;--good:#34d399;--warn:#fbbf24;--bad:#f87171;\
                    --series-1:#5b7cfa;--series-2:#d95926;--series-3:#199e70;--series-4:#b05fd0";

const BASE: &str = "*{box-sizing:border-box}html,body{margin:0;background:var(--bg);color:var(--fg);\
                    font:14px/1.5 -apple-system,system-ui,sans-serif}a{color:var(--accent)}img,svg{max-width:100%}";

/// How high the page is, as text.
pub const HIGH: &str = "String(document.body ? Math.ceil(document.body.getBoundingClientRect().height) : 0)";

/// The whole page to load. It can take looks and code from public `https` pages, and has no way to call one.
#[must_use]
pub fn document(html: &str, dark: bool) -> String {
    let look = if dark { DARK } else { LIGHT };
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" \
         content=\"{RULES}\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <style>:root{{{look}}}{BASE}</style></head><body>{html}</body></html>"
    )
}

/// Bytes as text in base64.
#[must_use]
pub fn fold(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let byte = |at: usize| u32::from(chunk.get(at).copied().unwrap_or(0));
        let all = byte(0) << 16 | byte(1) << 8 | byte(2);
        for (at, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            let letter = usize::try_from(all >> shift & 63).ok().and_then(|n| LETTERS.get(n));
            let letter = letter.filter(|_| at <= chunk.len()).copied().unwrap_or(b'=');
            out.push(char::from(letter));
        }
    }
    out
}

/// A picture's bytes as an address that holds them; `name` tells the kind.
#[must_use]
pub fn inline(name: &str, bytes: &[u8]) -> String {
    let kind = match name.rsplit('.').next().map(str::to_ascii_lowercase).as_deref() {
        Some("jpg" | "jpeg") => "jpeg",
        Some("gif") => "gif",
        Some("webp") => "webp",
        Some("bmp") => "bmp",
        Some("svg") => "svg+xml",
        _ => "png",
    };
    format!("data:image/{kind};base64,{}", fold(bytes))
}

/// The text a reader sees, without tags, styles and scripts.
#[must_use]
pub fn words(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some((text, after)) = rest.split_once('<') {
        out.push_str(text);
        out.push(' ');
        let name: String = after.chars().take_while(char::is_ascii_alphanumeric).collect();
        let name = name.to_ascii_lowercase();
        let end = match name.as_str() {
            "script" | "style" => format!("</{name}"),
            _ if after.starts_with("!--") => "-->".to_owned(),
            _ => String::new(),
        };
        let at = after.to_ascii_lowercase().find(&end).unwrap_or(after.len());
        rest = after.get(at..).and_then(|r| r.split_once('>')).map_or("", |(_, r)| r);
    }
    out.push_str(rest);
    let plain = out
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&");
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    plain.chars().take(WORDS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rules_come_before_anything_the_agent_wrote() {
        let page = document(
            "<!doctype html><html><head><script>evil()</script></head><b>Hi</b>",
            true,
        );
        let rules = page.find("Content-Security-Policy").unwrap();
        assert!(rules < page.find("evil()").unwrap() && page.contains("color-scheme:dark"));
        assert!(page.contains("connect-src 'none'") && !page.contains("http:"));
        assert!(document("", false).contains("color-scheme:light"));
    }

    #[test]
    fn a_picture_becomes_an_address() {
        for (bytes, want) in [
            ("", ""),
            ("M", "TQ=="),
            ("Ma", "TWE="),
            ("Man", "TWFu"),
            ("Many", "TWFueQ=="),
        ] {
            assert_eq!(
                inline("a.JPG", bytes.as_bytes()),
                format!("data:image/jpeg;base64,{want}")
            );
        }
        assert!(inline("a.svg", &[255, 254]).ends_with("svg+xml;base64,//4="));
    }

    #[test]
    fn only_what_a_reader_sees_is_searched() {
        let html = "<style>a > b {}</style><h1>Two&nbsp;&amp; two</h1><!-- not > this --><p>is\n four</p>\
                    <SCRIPT>if (a < b) hide()</SCRIPT> 1 &lt; 2";
        assert_eq!(words(html), "Two & two is four 1 < 2");
        assert_eq!(words("open <b"), "open");
        assert_eq!(words(&"é ".repeat(9_000)).chars().count(), WORDS);
    }
}
