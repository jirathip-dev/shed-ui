use std::ops::Range;

use super::fence::Fence;
use super::lead::Lead;

const STEP: &str = "  ";

/// A key that does more in Markdown than typing itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Enter,
    Line,
    In,
    Out,
    Type(char),
}

/// What a key does to the text: a stretch replaced, and what is selected afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub range: Range<usize>,
    pub text: String,
    pub select: Range<usize>,
}

impl Change {
    fn put(range: Range<usize>, text: String) -> Self {
        let end = range.start + text.len();
        Self {
            range,
            text,
            select: end..end,
        }
    }
}

fn lines(text: &str, select: &Range<usize>) -> Range<usize> {
    let start = text
        .get(..select.start)
        .and_then(|t| t.rfind('\n'))
        .map_or(0, |i| i + 1);
    let end = text
        .get(select.end..)
        .and_then(|t| t.find('\n'))
        .map_or(text.len(), |i| select.end + i);
    start..end
}

fn wrap(text: &str, select: &Range<usize>, sign: char) -> Option<Change> {
    let close = match sign {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        '“' => '”',
        '«' => '»',
        '\'' | '"' | '`' | '*' | '_' => sign,
        _ => return None,
    };
    let held = text.get(select.clone()).filter(|t| !t.is_empty())?;
    let start = select.start + sign.len_utf8();
    Some(Change {
        range: select.clone(),
        text: format!("{sign}{held}{close}"),
        select: start..start + held.len(),
    })
}

fn code_line(text: &str, select: &Range<usize>, body: usize, fence: &str, close: Option<Range<usize>>) -> Change {
    let line = lines(text, select);
    let before = text.get(line.start..select.start).unwrap_or_default();
    let written = text.get(body..select.start).unwrap_or_default();
    let code = written.trim_end();
    let blank = written.get(code.len()..).unwrap_or_default().matches('\n').count();
    let rest = text.get(select.end..close.as_ref().map_or(text.len(), |c| c.start));
    let leaves = select.is_empty() && blank >= 3 && rest.is_some_and(|r| r.trim().is_empty());
    if !leaves {
        let indent = before.len() - before.trim_start().len();
        let indent = before.get(..indent).unwrap_or_default();
        return Change::put(select.clone(), format!("\n{indent}"));
    }
    let end = close.map_or(text.len(), |c| c.end);
    let end = if text.get(end..).is_some_and(|t| t.starts_with('\n')) {
        end + 1
    } else {
        end
    };
    Change::put(body + code.len()..end, format!("\n{fence}\n"))
}

fn next_line(text: &str, select: &Range<usize>) -> Option<Change> {
    let place = lines(text, &(select.start..select.start));
    let line = text.get(place.clone())?;
    let lead = Lead::of(line);
    if lead.len() == 0 || select.start < place.start + lead.len() {
        return None;
    }
    if !line.get(lead.len()..)?.trim().is_empty() || !select.is_empty() {
        return Some(Change::put(select.clone(), format!("\n{}", lead.next())));
    }
    if !lead.indent.is_empty() {
        return Some(Change::put(place, lead.moved(line, true)?));
    }
    let kept = if lead.mark.is_empty() { "" } else { lead.quote };
    Some(Change::put(place, format!("{}\n{kept}", kept.trim_end())))
}

fn moved(text: &str, select: &Range<usize>, out: bool, code: bool) -> Option<Change> {
    if code && !out && select.is_empty() {
        return Some(Change::put(select.clone(), STEP.to_owned()));
    }
    let place = lines(text, select);
    let block = text.get(place.clone())?;
    let step = |line: &str| match (code, out) {
        (false, _) => Lead::of(line).moved(line, out),
        (true, false) => Some(format!("{STEP}{line}")),
        (true, true) => {
            let line = line.strip_prefix(STEP).unwrap_or_else(|| line.trim_start_matches(' '));
            Some(line.to_owned())
        }
    };
    let new: Vec<Option<String>> = block.split('\n').map(step).collect();
    if new.iter().all(Option::is_none) {
        return None;
    }
    let new: Vec<String> = block
        .split('\n')
        .zip(new)
        .map(|(old, new)| new.unwrap_or_else(|| old.to_owned()))
        .collect();
    let new = new.join("\n");
    let select = if select.is_empty() {
        let after = place.end - select.end;
        let at = place.start + new.len().saturating_sub(after);
        at..at
    } else {
        place.start..place.start + new.len()
    };
    Some(Change {
        range: place,
        text: new,
        select,
    })
}

/// What `press` does to Markdown `text` with `select` selected, when it does more than usual.
#[must_use]
pub fn press(text: &str, select: &Range<usize>, press: Press) -> Option<Change> {
    if let Press::Type(sign) = press {
        return wrap(text, select, sign);
    }
    let fence = Fence::around(text, select.start);
    match (press, fence) {
        (Press::Enter | Press::Line, Fence::Inside { body, fence, close }) => {
            Some(code_line(text, select, body, &fence, close))
        }
        (Press::Enter | Press::Line, Fence::Edge) => Some(Change::put(select.clone(), "\n".to_owned())),
        (Press::Line, Fence::Outside) => next_line(text, select),
        (Press::In | Press::Out, Fence::Inside { .. }) => moved(text, select, press == Press::Out, true),
        (Press::In | Press::Out, Fence::Outside) => moved(text, select, press == Press::Out, false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(marked: &str, key: Press) -> String {
        let mut parts = marked.split('|');
        let (a, b, c) = (parts.next().unwrap(), parts.next().unwrap(), parts.next());
        let text = format!("{a}{b}{}", c.unwrap_or_default());
        let select = a.len()..a.len() + if c.is_some() { b.len() } else { 0 };
        let Some(change) = press(&text, &select, key) else {
            return "nothing".into();
        };
        let mut text = text;
        text.replace_range(change.range, &change.text);
        text.insert(change.select.end, '|');
        if !change.select.is_empty() {
            text.insert(change.select.start, '|');
        }
        text
    }

    #[test]
    fn a_list_goes_on_until_an_empty_line() {
        assert_eq!(after("- a|", Press::Line), "- a\n- |");
        assert_eq!(after("1. a|b", Press::Line), "1. a\n2. |b");
        assert_eq!(after("- a\n- |", Press::Line), "- a\n\n|");
        assert_eq!(after("- a\n  - |", Press::Line), "- a\n- |");
        assert_eq!(after("> a\n> |", Press::Line), "> a\n\n|");
        assert_eq!(after("> - |", Press::Line), ">\n> |");
        assert_eq!(after("|- a", Press::Line), "nothing");
        assert_eq!(after("a|", Press::Line), "nothing");
        assert_eq!(after("- a|", Press::Enter), "nothing");
    }

    #[test]
    fn enter_writes_code_until_the_fence_closes() {
        assert_eq!(after("```rs|", Press::Enter), "```rs\n|");
        assert_eq!(after("```\n  a|", Press::Enter), "```\n  a\n  |");
        assert_eq!(after("```\na\n```|", Press::Enter), "```\na\n```\n|");
        assert_eq!(after("```\na\n```\n|", Press::Enter), "nothing");
        assert_eq!(after("```\na\n\n|", Press::Enter), "```\na\n\n\n|");
        assert_eq!(after("```\na\n\n\n|", Press::Enter), "```\na\n```\n|");
        assert_eq!(after("```\na\n\n\n|\n```\nb", Press::Enter), "```\na\n```\n|b");
    }

    #[test]
    fn tab_moves_lines_in_lists_and_code() {
        assert_eq!(after("- a\n- b|", Press::In), "- a\n  - b|");
        assert_eq!(after("- a\n  - b|c", Press::Out), "- a\n- b|c");
        assert_eq!(after("|- a\n- b|", Press::In), "|  - a\n  - b|");
        assert_eq!(after("```\na|b", Press::In), "```\na  |b");
        assert_eq!(after("```\n|a\nb|", Press::In), "```\n|  a\n  b|");
        assert_eq!(after("```\n    a|", Press::Out), "```\n  a|");
        assert_eq!(after("words|", Press::In), "nothing");
    }

    #[test]
    fn a_sign_typed_over_words_goes_around_them() {
        assert_eq!(after("so |much|", Press::Type('*')), "so *|much|*");
        assert_eq!(after("|é|", Press::Type('“')), "“|é|”");
        assert_eq!(after("|a|", Press::Type('b')), "nothing");
        assert_eq!(after("a|", Press::Type('*')), "nothing");
    }
}
