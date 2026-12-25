/// What stands before the words of a line in a quote or a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lead<'a> {
    pub quote: &'a str,
    pub indent: &'a str,
    pub mark: &'a str,
    pub task: &'a str,
}

fn cut(text: &str, at: usize) -> (&str, &str) {
    text.split_at_checked(at).unwrap_or((text, ""))
}

fn quote(line: &str) -> usize {
    let mut rest = line;
    while let Some(next) = rest.trim_start_matches(' ').strip_prefix('>') {
        rest = next.strip_prefix(' ').unwrap_or(next);
    }
    line.len() - rest.len()
}

fn mark(text: &str) -> usize {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let signs = if digits == 0 {
        ["-", "*", "+"].as_slice()
    } else {
        &[".", ")"]
    };
    let rest = cut(text, digits).1;
    let known = signs.iter().find_map(|s| rest.strip_prefix(s));
    match known {
        Some(rest) if digits < 10 && rest.starts_with(' ') => digits + 2,
        _ => 0,
    }
}

impl<'a> Lead<'a> {
    #[must_use]
    pub fn of(line: &'a str) -> Self {
        let (quote, rest) = cut(line, quote(line));
        let (indent, rest) = cut(rest, rest.len() - rest.trim_start_matches(' ').len());
        let (mark, rest) = cut(rest, mark(rest));
        let task = ["[ ] ", "[x] ", "[X] "]
            .iter()
            .any(|t| !mark.is_empty() && rest.starts_with(t));
        let (task, _) = cut(rest, if task { 4 } else { 0 });
        let indent = if mark.is_empty() { "" } else { indent };
        Self {
            quote,
            indent,
            mark,
            task,
        }
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.quote.len() + self.indent.len() + self.mark.len() + self.task.len()
    }

    /// What starts the line after this one.
    #[must_use]
    pub fn next(&self) -> String {
        let mark = match self.mark.split_once(['.', ')']) {
            Some((digits, _)) => {
                let sign = self.mark.trim_start_matches(|c: char| c.is_ascii_digit());
                let number = digits.parse::<u32>().unwrap_or(0).saturating_add(1);
                format!("{number}{sign}")
            }
            None => self.mark.to_owned(),
        };
        let task = if self.task.is_empty() { "" } else { "[ ] " };
        format!("{}{}{mark}{task}", self.quote, self.indent)
    }

    /// The line one step further in, or out; none for a line of no quote or list.
    #[must_use]
    pub fn moved(&self, line: &str, out: bool) -> Option<String> {
        let rest = cut(line, self.quote.len()).1;
        let step = self.mark.len();
        match (self.mark.is_empty(), out) {
            (true, _) if self.quote.is_empty() => None,
            (true, false) => Some(format!("> {line}")),
            (true, true) => line
                .split_once('>')
                .map(|(_, rest)| rest.strip_prefix(' ').unwrap_or(rest).to_owned()),
            (false, false) => Some(format!("{}{}{rest}", self.quote, " ".repeat(step))),
            (false, true) => {
                let rest = cut(rest, self.indent.len().min(step)).1;
                Some(format!("{}{rest}", self.quote))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Lead;

    #[test]
    fn the_next_line_goes_on_with_the_list_or_quote() {
        let next = |line| Lead::of(line).next();
        assert_eq!(next("- a"), "- ");
        assert_eq!(next("  9. a"), "  10. ");
        assert_eq!(next("> - [x] a"), "> - [ ] ");
        assert_eq!(next("> > a"), "> > ");
        assert_eq!(next("a - b"), "");
        assert_eq!(next("-a"), "");
        assert_eq!(next("1234567890. a"), "");
    }

    #[test]
    fn lines_move_in_and_out_by_the_width_of_their_mark() {
        let moved = |line, out| Lead::of(line).moved(line, out);
        assert_eq!(moved("1. a", false).as_deref(), Some("   1. a"));
        assert_eq!(moved("   1. a", true).as_deref(), Some("1. a"));
        assert_eq!(moved("> - a", false).as_deref(), Some(">   - a"));
        assert_eq!(moved("> a", false).as_deref(), Some("> > a"));
        assert_eq!(moved("> > a", true).as_deref(), Some("> a"));
        assert_eq!(moved("a", false), None);
    }
}
