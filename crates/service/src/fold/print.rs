use std::iter::Peekable;
use std::str::Chars;

fn skip(rest: &mut Peekable<Chars<'_>>) {
    match rest.next() {
        Some('[') => {
            rest.find(|c| ('@'..='~').contains(c));
        }
        Some(']' | 'P' | '_' | '^' | 'X') => {
            while let Some(c) = rest.next() {
                if c == '\u{7}' || (c == '\u{1b}' && rest.next_if_eq(&'\\').is_some()) {
                    break;
                }
            }
        }
        Some(' '..='/') => {
            rest.next();
        }
        _ => {}
    }
}

/// What a command printed as a terminal would leave it: without colours, and each line as it was last written.
pub fn printed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut line = 0;
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        match c {
            '\u{1b}' => skip(&mut rest),
            '\r' if matches!(rest.peek(), None | Some('\n')) => {}
            '\r' => out.truncate(line),
            '\u{8}' if out.len() > line => drop(out.pop()),
            '\n' => {
                out.push(c);
                line = out.len();
            }
            '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::printed;

    #[test]
    fn colours_links_and_overwritten_lines_go_and_words_stay() {
        for (given, left) in [
            ("a\u{1b}[1;31mb\u{1b}[0mc", "abc"),
            ("\u{1b}]8;;http://x\u{7}link\u{1b}]8;;\u{1b}\\ end", "link end"),
            ("10%\r50%\r100%\ndone\r\n", "100%\ndone\n"),
            ("\u{1b}(Bplain\tx", "plain\tx"),
            ("ab\u{8}c\u{0}", "ac"),
            ("cut\u{1b}[3", "cut"),
        ] {
            assert_eq!(printed(given), left, "{given:?}");
        }
    }
}
