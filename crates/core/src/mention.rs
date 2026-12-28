use serde::{Deserialize, Serialize};

use crate::model::Thread;

/// How a link to a thread starts; its id follows.
pub const THREAD_LINK: &str = "shed-ui://thread/";
/// What a link to a thread on another computer begins with: the computer and the thread follow.
pub const FAR_LINK: &str = "shed-ui://far/";

/// Pasted text of this many bytes is attached as a file.
pub const LONG_PASTE: usize = 32 << 10;

/// What an [`Offer`] stands for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfferKind {
    #[default]
    File,
    Command,
    Thread,
    Project,
    Model,
    Pull,
}

/// One way to complete the word being typed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub kind: OfferKind,
    pub name: String,
    pub about: String,
    /// What takes the word's place in the prompt.
    pub text: String,
}

/// A piece of a prompt, and where it leads when it is a link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub text: String,
    pub link: Option<String>,
}

/// A link as a prompt holds it.
#[must_use]
pub fn link(label: &str, to: &str) -> String {
    let label = label.replace('[', "(").replace([']', '\n'], ")");
    format!("[{label}]({to})")
}

/// The links to threads that a prompt gets when they are put into it, without the thread it is written in.
#[must_use]
pub fn links_to(threads: &[Thread], own: Option<&str>) -> String {
    let others = threads.iter().filter(|t| Some(t.id.as_str()) != own);
    others.map(Thread::link).collect::<Vec<_>>().join(" ")
}

fn first_link(text: &str) -> Option<(std::ops::Range<usize>, Said)> {
    let mut from = 0;
    while let Some(found) = text.get(from..)?.find('[') {
        let start = from + found;
        from = start + 1;
        let (label, rest) = text.get(from..)?.split_once("](")?;
        let (to, _) = rest.split_once(')')?;
        let leads = to.starts_with(THREAD_LINK) || to.starts_with("https://");
        if leads && !to.contains(char::is_whitespace) && !label.is_empty() && !label.contains(['[', ']', '\n']) {
            let said = Said {
                text: label.to_owned(),
                link: Some(to.to_owned()),
            };
            return Some((start..from + label.len() + 2 + to.len() + 1, said));
        }
    }
    None
}

/// A prompt in pieces, so that its links read as their names.
#[must_use]
pub fn said(text: &str) -> Vec<Said> {
    let mut out = Vec::new();
    let mut rest = text;
    let plain = |text: &str| Said {
        text: text.to_owned(),
        link: None,
    };
    while let Some((range, link)) = first_link(rest) {
        out.extend(rest.get(..range.start).filter(|t| !t.is_empty()).map(plain));
        out.push(link);
        rest = rest.get(range.end..).unwrap_or_default();
    }
    if !rest.is_empty() {
        out.push(plain(rest));
    }
    out
}

/// Where a prompt links to threads, and the name that each link says.
#[must_use]
pub fn thread_links(text: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some((range, link)) = text.get(from..).and_then(first_link) {
        if link.link.is_some_and(|to| to.starts_with(THREAD_LINK)) {
            out.push((from + range.start..from + range.end, link.text));
        }
        from += range.end;
    }
    out
}

/// A name for a pasted text that is not among those attached already.
#[must_use]
pub fn pasted_name(taken: &[String]) -> String {
    let mut name = "pasted-text.txt".to_owned();
    let mut next = 2;
    while taken.contains(&name) {
        name = format!("pasted-text-{next}.txt");
        next += 1;
    }
    name
}

/// The threads a prompt names, each once.
#[must_use]
pub fn threads_in(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for link in said(text).into_iter().filter_map(|s| s.link) {
        if let Some(id) = link.strip_prefix(THREAD_LINK)
            && !out.iter().any(|have| have == id)
        {
            out.push(id.to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threads_put_into_a_prompt_are_the_links_that_a_mention_writes() {
        let thread = |id: &str| Thread {
            id: id.into(),
            title: format!("Fix [{id}]"),
            ..Thread::default()
        };
        let all = ["a1", "b2", "c3"].map(thread);
        let text = links_to(&all, Some("b2"));
        assert_eq!(text, format!("{} {}", all[0].link(), all[2].link()));
        assert_eq!(threads_in(&text), ["a1", "c3"]);
        assert_eq!(links_to(&all[1..2], Some("b2")), "");
    }

    #[test]
    fn only_the_links_to_threads_are_found_with_their_places() {
        let one = link("Fix é", &format!("{THREAD_LINK}a1"));
        let text = format!("é {one} [site](https://example.com) {one}");
        let found = thread_links(&text);
        assert!(
            found
                .iter()
                .all(|(range, name)| text[range.clone()] == one && name == "Fix é")
        );
        assert_eq!(
            found.iter().map(|(range, _)| range.start).collect::<Vec<_>>(),
            [3, text.len() - one.len()]
        );
    }

    #[test]
    fn every_pasted_text_gets_its_own_name() {
        let first = pasted_name(&[]);
        assert_eq!(first, "pasted-text.txt");
        assert_eq!(pasted_name(&[first]), "pasted-text-2.txt");
    }

    #[test]
    fn links_read_as_their_names_and_other_brackets_stay() {
        let to = format!("{THREAD_LINK}ab12");
        let text = format!("a[0] like {} and [x](y) é", link("Fix [the] login", &to));
        let pieces = said(&text);
        let shown: String = pieces.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(shown, "a[0] like Fix (the) login and [x](y) é");
        assert_eq!(pieces[1].link.as_ref(), Some(&to));
        assert_eq!(threads_in(&format!("{text} {text}")), ["ab12"]);
        assert_eq!(said("").len(), 0);
        assert_eq!(said("[a](https://x y)").len(), 1);
    }
}
