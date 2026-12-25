use std::ops::Range;

const STARTS: [&str; 24] = [
    "AIza",
    "AKIA",
    "SG.",
    "dckr_pat_",
    "gho_",
    "ghp_",
    "ghs_",
    "ghu_",
    "github_pat_",
    "glpat-",
    "gsk_",
    "hf_",
    "lin_api_",
    "npm_",
    "pypi-",
    "rk_live_",
    "sk-",
    "sk_live_",
    "sk_test_",
    "whsec_",
    "xai-",
    "xapp-",
    "xoxb-",
    "xoxp-",
];
const NAMES: [&str; 6] = ["APIKEY", "KEY", "PASSWORD", "PASSWD", "SECRET", "TOKEN"];
const PUBLIC: [&str; 4] = ["EXPO_PUBLIC_", "NEXT_PUBLIC_", "PUBLIC_", "VITE_"];
const SHORT: usize = 16;

/// A key, token or password that stands in a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Secret {
    /// What it was given as, or a name for its kind.
    pub name: String,
    pub value: String,
    /// The whole of it in the text, with its name.
    pub range: Range<usize>,
}

fn random(value: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || "-_.+/=~!@%^&*".contains(c);
    let has = |of: fn(&char) -> bool| value.chars().any(|c| of(&c));
    value.len() >= SHORT && value.chars().all(fits) && has(char::is_ascii_digit) && has(char::is_ascii_alphabetic)
}

fn named(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let value = value.trim_matches(['"', '\'']);
    let whole = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let upper = name.to_ascii_uppercase();
    let last = upper.rsplit('_').next().unwrap_or_default();
    let private = NAMES.contains(&last) && !PUBLIC.iter().any(|p| upper.starts_with(p));
    (whole && private && random(value)).then_some((name, value))
}

fn known(word: &str) -> bool {
    STARTS.iter().any(|s| word.starts_with(s)) && random(word)
}

fn read(word: &str, start: usize) -> Option<Secret> {
    let inner = word.trim_matches(['"', '\'', '`', '(', ')', '<', '>', ',', ';']);
    let inner = inner.trim_end_matches(['.', ':']);
    let at = start + word.find(inner)?;
    if let Some((name, value)) = named(inner.strip_suffix(['"', '\'']).unwrap_or(inner)) {
        return Some(Secret {
            name: name.to_owned(),
            value: value.to_owned(),
            range: at..at + inner.len(),
        });
    }
    known(inner).then(|| Secret {
        name: "KEY".into(),
        value: inner.to_owned(),
        range: at..at + inner.len(),
    })
}

/// The keys in a text that somebody may not want in a conversation.
#[must_use]
pub fn within(text: &str) -> Vec<Secret> {
    let mut out = Vec::new();
    let mut start = 0;
    for word in text.split(char::is_whitespace) {
        out.extend(read(word, start));
        start += word.len();
        start += text
            .get(start..)
            .and_then(|t| t.chars().next())
            .map_or(0, char::len_utf8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(String, String)> {
        let all = within(text).into_iter();
        all.map(|s| (s.name, text[s.range].to_owned())).collect()
    }

    #[test]
    fn keys_are_found_in_words_and_as_values() {
        let key = ["sk-", "ant-api03-aB3dE5gH7jK9"].concat();
        assert_eq!(found(&format!("é use `{key}`, please")), [("KEY".into(), key.clone())]);
        let line = format!("OPENAI_API_KEY=\"{key}\"");
        let all = found(&format!("a\n{line}\nVITE_{line}\n"));
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].0, "OPENAI_API_KEY");
        assert_eq!(within(&line)[0].value, key);
    }

    #[test]
    fn plain_words_and_code_are_no_keys() {
        for text in [
            "sk-learn is a library",
            "TOKEN=value",
            "let key = compute_something_long_enough1();",
            "monkey=abcdefghij1234567890",
            "https://example.com/?a=abcdefgh12345678",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }
}
