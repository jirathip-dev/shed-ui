/// What a piece of code is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Token {
    Plain,
    Keyword,
    Text,
    Comment,
    Number,
    Type,
}

const WORDS: &[&str] = &[
    "abstract",
    "actor",
    "and",
    "as",
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "crate",
    "def",
    "default",
    "defer",
    "del",
    "do",
    "done",
    "elif",
    "else",
    "end",
    "enum",
    "esac",
    "except",
    "export",
    "extends",
    "extension",
    "extern",
    "false",
    "fi",
    "final",
    "finally",
    "fn",
    "for",
    "from",
    "func",
    "function",
    "go",
    "guard",
    "if",
    "impl",
    "implements",
    "import",
    "in",
    "init",
    "interface",
    "is",
    "lambda",
    "let",
    "loop",
    "match",
    "mod",
    "module",
    "move",
    "mut",
    "namespace",
    "new",
    "nil",
    "none",
    "not",
    "null",
    "or",
    "override",
    "package",
    "pass",
    "private",
    "protected",
    "protocol",
    "pub",
    "public",
    "raise",
    "ref",
    "return",
    "self",
    "static",
    "struct",
    "super",
    "switch",
    "then",
    "this",
    "throw",
    "trait",
    "true",
    "try",
    "type",
    "typeof",
    "undefined",
    "unsafe",
    "use",
    "using",
    "var",
    "void",
    "where",
    "while",
    "with",
    "yield",
    "None",
    "True",
    "False",
    "Self",
];

const SQL: &[&str] = &[
    "alter", "and", "as", "by", "create", "delete", "drop", "from", "group", "index", "insert", "into", "join", "key",
    "left", "limit", "not", "null", "on", "or", "order", "primary", "select", "set", "table", "update", "values",
    "where",
];

/// The language of a path or a code fence, by its extension.
#[must_use]
pub fn language(name: &str) -> &str {
    let last = name.rsplit('/').next().unwrap_or(name);
    last.rsplit('.').next().unwrap_or(last)
}

fn line_comment(lang: &str) -> Option<&'static str> {
    match lang {
        "py" | "python" | "rb" | "ruby" | "sh" | "bash" | "zsh" | "shell" | "toml" | "yaml" | "yml" | "justfile"
        | "Makefile" | "Dockerfile" | "conf" => Some("#"),
        "sql" | "lua" => Some("--"),
        "md" | "markdown" | "txt" | "text" | "" | "json" | "html" | "xml" | "svg" | "css" | "lock" => None,
        _ => Some("//"),
    }
}

/// Split one line of code into coloured pieces that join back into the line.
#[must_use]
pub fn line<'a>(lang: &str, code: &'a str) -> Vec<(Token, &'a str)> {
    if matches!(lang, "md" | "markdown" | "txt" | "text" | "" | "lock") {
        return vec![(Token::Plain, code)];
    }
    let comment = line_comment(lang);
    let mut out: Vec<(Token, &str)> = Vec::new();
    let mut rest = code;
    let mut after_word = false;
    while let Some(first) = rest.chars().next() {
        let (token, len) = if comment.is_some_and(|c| rest.starts_with(c)) || rest.starts_with("/*") {
            (Token::Comment, rest.len())
        } else if matches!(first, '"' | '`') || (first == '\'' && !after_word && quoted(rest)) {
            (Token::Text, string_len(rest, first))
        } else if first.is_ascii_digit() && !after_word {
            (
                Token::Number,
                run(rest, |c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_')),
            )
        } else if first.is_alphanumeric() || first == '_' {
            let len = run(rest, |c| c.is_alphanumeric() || c == '_');
            (word(lang, rest.get(..len).unwrap_or_default()), len)
        } else {
            (Token::Plain, first.len_utf8())
        };
        let (piece, next) = rest.split_at_checked(len.max(1)).unwrap_or((rest, ""));
        after_word = first.is_alphanumeric();
        out.push((token, piece));
        rest = next;
    }
    merge(code, &out)
}

fn merge<'a>(code: &'a str, pieces: &[(Token, &str)]) -> Vec<(Token, &'a str)> {
    let mut out: Vec<(Token, &'a str)> = Vec::new();
    let (mut from, mut at) = (0, 0);
    let mut kind = None;
    for (token, piece) in pieces {
        if kind.is_some_and(|k| k != *token) {
            out.push((kind.unwrap_or(Token::Plain), code.get(from..at).unwrap_or_default()));
            from = at;
        }
        kind = Some(*token);
        at += piece.len();
    }
    if let Some(kind) = kind {
        out.push((kind, code.get(from..).unwrap_or_default()));
    }
    out
}

fn run(text: &str, keep: impl Fn(char) -> bool) -> usize {
    text.find(|c| !keep(c)).unwrap_or(text.len())
}

fn quoted(text: &str) -> bool {
    text.get(1..).is_some_and(|t| t.contains('\''))
}

fn string_len(text: &str, quote: char) -> usize {
    let mut escaped = false;
    for (i, c) in text.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote {
            return i + c.len_utf8();
        }
    }
    text.len()
}

fn word(lang: &str, text: &str) -> Token {
    let known = if lang == "sql" {
        SQL.iter().any(|w| w.eq_ignore_ascii_case(text))
    } else {
        WORDS.contains(&text)
    };
    if known {
        Token::Keyword
    } else if text.starts_with(|c: char| c.is_ascii_uppercase()) && text.contains(|c: char| c.is_ascii_lowercase()) {
        Token::Type
    } else {
        Token::Plain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_join_back_into_the_line() {
        for code in [
            "let x: Vec<'a> = \"a\\\"b\"; // hi",
            "it's 3.5 ไทย",
            "",
            "'unterminated",
            "a_1 = 0xff",
        ] {
            let joined: String = line("rs", code).iter().map(|(_, t)| *t).collect();
            assert_eq!(joined, code);
        }
    }

    #[test]
    fn kinds_are_told_apart() {
        let pieces = line("rs", "let n = 42; // note");
        assert!(pieces.contains(&(Token::Keyword, "let")));
        assert!(pieces.contains(&(Token::Number, "42")));
        assert!(pieces.contains(&(Token::Comment, "// note")));
        assert_eq!(language("a/b.test.ts"), "ts");
        assert_eq!(line("md", "let it be"), [(Token::Plain, "let it be")]);
    }
}
