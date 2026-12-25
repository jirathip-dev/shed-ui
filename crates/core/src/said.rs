use serde::{Deserialize, Serialize};

const AROUND: usize = 40;
const LONG: usize = 140;

/// A message that holds what was looked for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    pub thread: String,
    pub item: u64,
    /// The words around it, on one line.
    pub text: String,
}

/// What has to be in a message: every word, and what is in quotes as a whole.
#[must_use]
pub fn wanted(query: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, part) in query.split('"').enumerate() {
        let part = part.to_lowercase();
        if i % 2 == 1 {
            out.push(part.split_whitespace().collect::<Vec<_>>().join(" "));
        } else {
            out.extend(part.split_whitespace().map(str::to_owned));
        }
    }
    out.retain(|w| !w.is_empty());
    out
}

/// The words around the first thing that was wanted, when the message holds all of it.
#[must_use]
pub fn excerpt(text: &str, wanted: &[String]) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let low: Vec<char> = text.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect();
    let flat: String = low.iter().collect();
    if !wanted.iter().all(|w| flat.contains(w.as_str())) {
        return None;
    }
    let first = wanted.iter().filter_map(|w| flat.find(w.as_str())).min()?;
    let at = flat.get(..first)?.chars().count();
    let mut from = at.saturating_sub(AROUND);
    while from > 0 && low.get(from - 1).is_some_and(|c| *c != ' ') && at - from < AROUND * 2 {
        from -= 1;
    }
    let mut out: String = text.chars().skip(from).take(LONG).collect();
    if low.len() > from + LONG {
        out.push('…');
    }
    if from > 0 {
        out.insert(0, '…');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_may_be_anywhere_and_quotes_keep_them_together() {
        assert_eq!(wanted("Fix \"The  Login\" now "), ["fix", "the login", "now"]);
        assert_eq!(wanted("say \"open"), ["say", "open"]);
        assert_eq!(wanted(" \"\" "), Vec::<String>::new());
        let text = "First the page.\nThen the LOGIN button.";
        assert_eq!(
            excerpt(text, &wanted("login page")).as_deref(),
            Some("First the page. Then the LOGIN button.")
        );
        assert_eq!(excerpt(text, &wanted("\"login page\"")), None);
        assert_eq!(
            excerpt(text, &wanted("\"page. then\"")).as_deref(),
            Some("First the page. Then the LOGIN button.")
        );
    }

    #[test]
    fn a_long_message_is_cut_around_the_words() {
        let text = format!("{} needle {}", "hay ".repeat(80), "straw ".repeat(80));
        let cut = excerpt(&text, &wanted("NEEDLE")).unwrap();
        assert!(
            cut.starts_with("…hay") && cut.ends_with('…') && cut.contains(" needle straw"),
            "{cut}"
        );
        assert!(cut.chars().count() <= LONG + 2);
        assert!(excerpt("Ça va très bien", &wanted("TRÈS")).is_some());
    }
}
