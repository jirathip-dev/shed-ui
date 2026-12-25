use crate::markdown::Span;
use crate::mention::{FAR_LINK, THREAD_LINK};
use crate::web::escaped;

const FILE_LINK: &str = "shed-ui://file/";

/// A file a message names, and a line of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aimed {
    pub path: String,
    pub line: Option<u32>,
}

fn unescaped(text: &str) -> String {
    let mut out = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        let code = after.get(..2).filter(|_| *first == b'%');
        let code = code.and_then(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok());
        out.push(code.unwrap_or(*first));
        rest = after.get(if code.is_some() { 2 } else { 0 }..).unwrap_or_default();
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

fn numbered(said: &str) -> Option<(&str, &str)> {
    let (path, rest) = said.split_once(':')?;
    let line = rest.split(':').next()?;
    let digits = !line.is_empty() && line.chars().all(|c| c.is_ascii_digit());
    digits.then_some((path, line))
}

fn cut(said: &str) -> Aimed {
    let (path, line) = said.split_once('#').or_else(|| numbered(said)).unwrap_or((said, ""));
    let digits = line.trim_start_matches('L').split(|c: char| !c.is_ascii_digit()).next();
    Aimed {
        path: path.trim_start_matches("./").to_owned(),
        line: digits.and_then(|d| d.parse().ok()).filter(|n| *n > 0),
    }
}

fn linked(link: &str) -> Option<Aimed> {
    let bare = link.strip_prefix("file://").unwrap_or(link);
    let outside = bare.contains("://") || bare.starts_with(['#', '?', '~']) || bare.starts_with("mailto:");
    if outside || bare.is_empty() {
        return None;
    }
    let spot = cut(&unescaped(bare));
    (spot.path.contains(['.', '/']) && !spot.path.ends_with('/')).then_some(spot)
}

/// The picture on this computer that a link leads to.
#[must_use]
pub fn picture(link: &str) -> Option<String> {
    let path = linked(link)?.path;
    crate::fmt::is_picture(&path).then_some(path)
}

fn coded(text: &str) -> Option<Aimed> {
    let spot = cut(text);
    let (folder, name) = spot.path.rsplit_once('/')?;
    let (stem, kind) = name.rsplit_once('.')?;
    let fine = |c: char| c.is_alphanumeric() || "/._-+@".contains(c);
    let known = !stem.is_empty()
        && (1..=8).contains(&kind.len())
        && kind.starts_with(|c: char| c.is_ascii_alphabetic())
        && kind.chars().all(|c| c.is_ascii_alphanumeric());
    (known && !folder.contains("//") && spot.path.chars().all(fine)).then_some(spot)
}

fn to(spot: &Aimed) -> String {
    let line = spot.line.map_or_else(String::new, |l| format!("?{l}"));
    format!("{FILE_LINK}{}{line}", escaped(&spot.path))
}

/// Where a run of text leads: a web page, a thread, or a file of the thread's folder.
#[must_use]
pub fn of(span: &Span) -> Option<String> {
    match &span.link {
        Some(link)
            if ["https://", "http://", THREAD_LINK, FAR_LINK]
                .iter()
                .any(|s| link.starts_with(s)) =>
        {
            Some(link.clone())
        }
        Some(link) => linked(link).as_ref().map(to),
        None if span.code => coded(&span.text).as_ref().map(to),
        None => None,
    }
}

/// The file that a link made here leads to.
#[must_use]
pub fn file(link: &str) -> Option<Aimed> {
    let told = link.strip_prefix(FILE_LINK)?;
    let (path, at) = told.split_once('?').unwrap_or((told, ""));
    Some(Aimed {
        path: unescaped(path),
        line: at.parse().ok(),
    })
}

/// Whether a link could be a pull request, an issue or a thread on another computer, which the service can tell for sure.
#[must_use]
pub fn may_be_ours(link: &str) -> bool {
    let digits = |s: &str| s.ends_with(|c: char| c.is_ascii_digit()) && !s.contains('.');
    let web = link.starts_with("https://") || link.starts_with("http://");
    let path = link.split(['?', '#']).next().unwrap_or_default();
    link.starts_with(FAR_LINK) || web && path.split('/').skip(4).any(digits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leads(link: Option<&str>, text: &str, code: bool) -> Option<(String, Option<u32>)> {
        let span = Span {
            text: text.into(),
            code,
            link: link.map(str::to_owned),
            ..Span::default()
        };
        of(&span)
            .and_then(|l| file(&l))
            .map(|Aimed { path, line }| (path, line))
    }

    #[test]
    fn a_file_is_known_by_its_link_or_its_path_in_code() {
        let is = |path: &str, line| Some((path.to_owned(), line));
        assert_eq!(
            leads(Some("src/a%20b.rs#L12-L20"), "x", false),
            is("src/a b.rs", Some(12))
        );
        assert_eq!(leads(Some("/tmp/a/b.rs:7:3"), "x", false), is("/tmp/a/b.rs", Some(7)));
        assert_eq!(leads(Some("file:///tmp/ก.md"), "x", false), is("/tmp/ก.md", None));
        assert_eq!(
            leads(None, "crates/core/src/aim.rs:40", true),
            is("crates/core/src/aim.rs", Some(40))
        );
        for (link, text, code) in [
            (None, "crates/core/src/aim.rs", false),
            (None, "aim.rs", true),
            (None, "a/b", true),
            (None, "and/or.", true),
            (None, "https://example.com/a.html", true),
            (None, "cat a/b.txt", true),
            (None, "1/2.5", true),
            (Some("#title"), "x", false),
            (Some("mailto:a@example.com"), "x", false),
            (Some("javascript:alert(1)"), "x", false),
            (Some("ftp://example.com/a.txt"), "x", false),
        ] {
            assert_eq!(leads(link, text, code), None, "{link:?} {text}");
        }
    }

    #[test]
    fn only_numbered_pages_are_asked_about() {
        assert!(may_be_ours("shed-ui://far/a1/b2") && !may_be_ours("shed-ui://thread/b2"));
        assert!(may_be_ours("https://github.com/o/r/pull/7/files"));
        assert!(may_be_ours("https://linear.app/acme/issue/ENG-12"));
        assert!(may_be_ours("https://acme.atlassian.net/browse/WEB-3"));
        assert!(!may_be_ours("https://example.com/docs/v1.2") && !may_be_ours("https://example.com"));
    }
}
