use std::borrow::Cow;

fn fence(line: &str) -> Option<&str> {
    let line = line.trim_start();
    ["```", "~~~"].into_iter().find(|f| line.starts_with(f))
}

fn formula(text: &str) -> bool {
    let sign = |c: char| c.is_ascii_digit() || "\\^_=+-<>|".contains(c);
    !text.is_empty() && (text.contains(sign) || text.chars().count() <= 3)
}

fn inline(line: &str, out: &mut String) {
    let mut rest = line;
    while let Some(at) = rest.find(['`', '\\']) {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        if from.starts_with('`') {
            let ticks = from.len() - from.trim_start_matches('`').len();
            let (mark, inner) = from.split_at(ticks);
            let end = inner.find(mark).map_or(from.len(), |e| e + 2 * ticks);
            let (code, after) = from.split_at(end);
            out.push_str(code);
            rest = after;
            continue;
        }
        let inside = from.strip_prefix("\\(").and_then(|f| f.split_once("\\)"));
        if let Some((tex, after)) = inside.filter(|(tex, _)| formula(tex.trim())) {
            out.push('$');
            out.push_str(tex.trim());
            out.push('$');
            rest = after;
            continue;
        }
        let long = from.chars().take(2).map(char::len_utf8).sum();
        let (kept, after) = from.split_at(long);
        out.push_str(kept);
        rest = after;
    }
    out.push_str(rest);
}

/// Text with `\(…\)` and `\[…\]` written with dollar signs, outside of code.
#[must_use]
pub fn dollars(text: &str) -> Cow<'_, str> {
    if !text.contains("\\(") && !text.contains("\\[") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut open: Option<&str> = None;
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find('\n').map_or(rest.len(), |n| n + 1);
        let (line, after) = rest.split_at(end);
        if let Some(mark) = open {
            open = Some(mark).filter(|m| !line.trim_start().starts_with(m));
            out.push_str(line);
            rest = after;
            continue;
        }
        open = fence(line);
        let lead = line.len() - line.trim_start().len();
        let (blank, body) = rest.split_at(lead);
        if let Some((tex, after)) = body.strip_prefix("\\[").and_then(|b| b.split_once("\\]"))
            && !tex.contains("\n\n")
            && formula(tex.trim())
        {
            out.push_str(blank);
            out.push_str("$$");
            out.push_str(tex);
            out.push_str("$$");
            rest = after;
            continue;
        }
        if open.is_some() {
            out.push_str(line);
        } else {
            inline(line, &mut out);
        }
        rest = after;
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::dollars;

    #[test]
    fn brackets_become_dollars_outside_of_code() {
        for (from, to) in [
            (r"So \( x^2 \) and \(a\).", "So $x^2$ and $a$."),
            (r"Not \(like this\) or `\(x\)`.", r"Not \(like this\) or `\(x\)`."),
            ("A\n\\[\nx = 1\n\\]\nB", "A\n$$\nx = 1\n$$\nB"),
            ("- \\[ \\] todo", "- \\[ \\] todo"),
            ("```\n\\(x\\)\n```\n\\(y\\)", "```\n\\(x\\)\n```\n$y$"),
            ("\\(x", "\\(x"),
            ("`a \\(", "`a \\("),
            ("é\\", "é\\"),
        ] {
            assert_eq!(dollars(from), to);
        }
    }
}
