use serde::Deserialize;

/// Outlines what the pointer is on, until a press leaves the element's description in `window.__shedPicked`.
pub const PICK: &str = include_str!("pick.js");

/// Ends the picking and gives what it left, or nothing.
pub const PICKED: &str = "(() => { const said = window.__shedPicked || ''; window.__shedPicked = ''; return said; })()";

/// Lets the pointer mark a part of the page, which then waits for `PICKED` as text for `marked`.
pub const MARK: &str = include_str!("mark.js");

/// Shows presses and keys on the page, for a recording.
pub const TRACE: &str = include_str!("trace.js");

/// Ends what `TRACE` began.
pub const UNTRACE: &str = "(() => { if (window.__shedTraced) window.__shedTraced(); return ''; })()";

/// A marked part of a page: left, top, width and height, and what to say of it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Marked {
    pub rect: [f64; 4],
    pub text: String,
}

/// What `PICKED` gave after `MARK`.
#[must_use]
pub fn marked(said: &str) -> Option<Marked> {
    let found: Marked = serde_json::from_str(said).ok()?;
    let [left, top, width, height] = found.rect;
    let sound = left >= 0. && top >= 0. && width >= 1. && height >= 1.;
    sound.then_some(found)
}

const SEARCH: &str = "https://duckduckgo.com/?q=";

/// Text made safe for one part of an address.
#[must_use]
pub fn escaped(text: &str) -> String {
    let one = |byte: u8| match char::from(byte) {
        c if c.is_ascii_alphanumeric() || "-_.~".contains(c) => c.to_string(),
        _ => format!("%{byte:02X}"),
    };
    text.bytes().map(one).collect()
}

fn local(host: &str) -> bool {
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    matches!(name, "localhost" | "127.0.0.1" | "0.0.0.0" | "[::1]") || name.ends_with(".localhost")
}

/// The web address a person means: a port, a host, a whole address, or words to search for.
#[must_use]
pub fn address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return None;
    }
    if typed.starts_with("http://") || typed.starts_with("https://") {
        return Some(typed.to_owned());
    }
    let port = typed.strip_prefix(':').unwrap_or(typed);
    if port.parse::<u16>().is_ok_and(|p| p > 0) {
        return Some(format!("http://localhost:{port}"));
    }
    let host = typed.split(['/', '?', '#']).next().unwrap_or(typed);
    if local(host) {
        return Some(format!("http://{typed}"));
    }
    let dotted = host.split('.').count() > 1 && !host.split('.').any(str::is_empty);
    if dotted && !typed.contains(char::is_whitespace) {
        return Some(format!("https://{typed}"));
    }
    Some(format!("{SEARCH}{}", escaped(typed)))
}

/// The port of an address on the service's computer.
#[must_use]
pub fn local_port(address: &str) -> Option<u16> {
    let rest = address.strip_prefix("http://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    if !local(host) {
        return None;
    }
    match host.rsplit_once(':') {
        Some((_, port)) => port.parse().ok(),
        None => Some(80),
    }
}

/// The same address on another local port.
#[must_use]
pub fn with_port(address: &str, port: u16) -> String {
    let rest = address.strip_prefix("http://").unwrap_or(address);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    format!("http://localhost:{port}{}", rest.get(end..).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_becomes_the_address_a_person_means() {
        let is = |typed: &str, want: &str| assert_eq!(address(typed).as_deref(), Some(want), "{typed}");
        is("5173", "http://localhost:5173");
        is(":3000", "http://localhost:3000");
        is("localhost:3000/a?b", "http://localhost:3000/a?b");
        is("example.com/x", "https://example.com/x");
        is(" https://example.com ", "https://example.com");
        is("what is 1.5", "https://duckduckgo.com/?q=what%20is%201.5");
        is(
            "javascript:alert(1)",
            "https://duckduckgo.com/?q=javascript%3Aalert%281%29",
        );
        assert_eq!(address("  "), None);
    }

    #[test]
    fn a_marked_part_has_a_place_and_words() {
        let found = marked(r#"{"rect": [1, 2, 30, 40], "text": "On x: "}"#).unwrap();
        assert_eq!((found.rect, found.text.as_str()), ([1., 2., 30., 40.], "On x: "));
        assert_eq!(marked(r#"{"rect": [-1, 2, 30, 40], "text": ""}"#), None);
        assert_eq!(marked(""), None);
    }

    #[test]
    fn only_local_addresses_go_through_the_tunnel() {
        assert_eq!(local_port("http://localhost:5173/a"), Some(5173));
        assert_eq!(local_port("http://127.0.0.1"), Some(80));
        assert_eq!(local_port("https://example.com:5173"), None);
        assert_eq!(local_port("http://localhost.example.com:5173"), None);
        assert_eq!(with_port("http://localhost:5173/a?b", 9), "http://localhost:9/a?b");
    }
}
