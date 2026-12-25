use std::ops::Range;

/// Where a place is, seen from the fenced code around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fence {
    Outside,
    Edge,
    Inside {
        body: usize,
        fence: String,
        close: Option<Range<usize>>,
    },
}

fn ticks(line: &str) -> Option<&str> {
    let line = line.trim();
    let sign = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let rest = line.trim_start_matches(sign);
    let run = line.get(..line.len() - rest.len())?;
    (run.len() >= 3 && !(sign == '`' && rest.contains('`'))).then_some(run)
}

fn closes(line: &str, fence: &str) -> bool {
    ticks(line).is_some_and(|t| t.starts_with(fence) && t.len() == line.trim().len())
}

impl Fence {
    #[must_use]
    pub fn around(text: &str, at: usize) -> Self {
        let mut open: Option<(String, usize)> = None;
        let mut found = Self::Outside;
        let mut from = 0;
        for line in text.split_inclusive('\n').chain(std::iter::once("")) {
            let words = line.trim_end_matches('\n');
            let (span, end) = (from..from + words.len(), from + line.len());
            let here = span.start <= at && at <= span.end;
            from = end;
            match &open {
                Some((fence, _)) if closes(words, fence) => {
                    if let Self::Inside { close, .. } = &mut found {
                        *close = Some(span);
                        return found;
                    }
                    open = None;
                    if here {
                        return Self::Edge;
                    }
                }
                Some((fence, body)) if here && found == Self::Outside => {
                    found = Self::Inside {
                        body: *body,
                        fence: fence.clone(),
                        close: None,
                    };
                }
                Some(_) => {}
                None => {
                    if let Some(run) = ticks(words) {
                        if here {
                            return Self::Edge;
                        }
                        open = Some((run.to_owned(), end));
                    }
                }
            }
            if span.start > at && found == Self::Outside {
                return found;
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::Fence;

    #[test]
    fn a_place_is_outside_on_the_edge_or_inside() {
        let text = "a\n```rs\nlet x;\n```\nb";
        let inside = Fence::Inside {
            body: 8,
            fence: "```".into(),
            close: Some(15..18),
        };
        assert_eq!(Fence::around(text, 0), Fence::Outside);
        assert_eq!(Fence::around(text, 7), Fence::Edge);
        assert_eq!(Fence::around(text, 9), inside);
        assert_eq!(Fence::around(text, 18), Fence::Edge);
        assert_eq!(Fence::around(text, 19), Fence::Outside);
        let open = Fence::Inside {
            body: 5,
            fence: "~~~~".into(),
            close: None,
        };
        assert_eq!(Fence::around("~~~~\n~~~\n", 9), open);
        assert_eq!(Fence::around("```a``` b", 4), Fence::Outside);
    }
}
