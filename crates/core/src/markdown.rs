use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

/// A run of text with one style.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "text styles are independent")]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
}

/// A block of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        spans: Vec<Span>,
    },
    Text {
        spans: Vec<Span>,
        quote: bool,
    },
    Item {
        depth: u8,
        marker: String,
        spans: Vec<Span>,
    },
    Code {
        language: String,
        text: String,
    },
    Table {
        head: Vec<Vec<Span>>,
        rows: Vec<Vec<Vec<Span>>>,
    },
    Rule,
}

#[derive(Default)]
struct Reader {
    out: Vec<Block>,
    spans: Vec<Span>,
    style: Span,
    lists: Vec<Option<u64>>,
    marker: Option<String>,
    quotes: u32,
    code: Option<(String, String)>,
    row: Vec<Vec<Span>>,
    head: Vec<Vec<Span>>,
    rows: Vec<Vec<Vec<Span>>>,
}

impl Reader {
    fn push(&mut self, text: &str) {
        if let Some((_, code)) = &mut self.code {
            code.push_str(text);
            return;
        }
        let next = Span {
            text: text.to_owned(),
            ..self.style.clone()
        };
        match self.spans.last_mut() {
            Some(last)
                if Span {
                    text: String::new(),
                    ..last.clone()
                } == Span {
                    text: String::new(),
                    ..next.clone()
                } =>
            {
                last.text.push_str(text);
            }
            _ => self.spans.push(next),
        }
    }

    fn html(&mut self, text: &str) {
        let mut rest = text;
        while let Some((before, tail)) = rest.split_once('<') {
            self.words(before);
            if let Some(comment) = tail.strip_prefix("!--") {
                rest = comment.split_once("-->").map_or("", |(_, after)| after);
                continue;
            }
            let Some((tag, after)) = tail.split_once('>') else {
                self.push("<");
                rest = tail;
                break;
            };
            if !self.tag(tag) {
                self.push(&format!("<{tag}>"));
            }
            rest = after;
        }
        self.words(rest);
    }

    fn words(&mut self, text: &str) {
        if !text.contains('\n') {
            if !text.is_empty() {
                self.push(text);
            }
            return;
        }
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            self.push(line);
            self.push(" ");
        }
    }

    fn tag(&mut self, tag: &str) -> bool {
        let (opens, body) = tag.strip_prefix('/').map_or((true, tag), |body| (false, body));
        let name = body
            .split([' ', '/', '\n'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match name.as_str() {
            "b" | "strong" => self.style.bold = opens,
            "i" | "em" => self.style.italic = opens,
            "s" | "del" => self.style.strike = opens,
            "code" | "kbd" | "samp" => self.style.code = opens,
            "a" => self.style.link = attribute(body, "href").filter(|_| opens),
            "br" => self.push("\n"),
            "img" => {
                let kept = self.style.link.clone();
                self.style.link = attribute(body, "src").or_else(|| kept.clone());
                self.push(
                    &attribute(body, "alt")
                        .filter(|a| !a.is_empty())
                        .unwrap_or_else(|| "Picture".into()),
                );
                self.style.link = kept;
            }
            "summary" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                self.style.bold = opens;
            }
            "p" | "div" | "details" | "ul" | "ol" | "li" | "hr" | "table" | "tr" | "blockquote" | "pre" | "center" => {
                self.flush();
            }
            "span" | "sub" | "sup" | "u" | "small" | "td" | "th" | "tbody" | "thead" | "picture" | "source"
            | "font" => {}
            _ => return false,
        }
        true
    }

    fn flush(&mut self) {
        let spans = std::mem::take(&mut self.spans);
        if spans.iter().all(|s| s.text.trim().is_empty()) && self.marker.is_none() {
            return;
        }
        if self.lists.is_empty() {
            self.out.push(Block::Text {
                spans,
                quote: self.quotes > 0,
            });
        } else {
            let depth = u8::try_from(self.lists.len().saturating_sub(1)).unwrap_or(u8::MAX);
            let marker = self.marker.take().unwrap_or_default();
            self.out.push(Block::Item { depth, marker, spans });
        }
    }

    fn open(&mut self, tag: Tag) {
        match tag {
            Tag::Strong => self.style.bold = true,
            Tag::Emphasis => self.style.italic = true,
            Tag::Strikethrough => self.style.strike = true,
            Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => self.style.link = Some(dest_url.to_string()),
            Tag::BlockQuote(_) => self.quotes += 1,
            Tag::List(first) => {
                if self.marker.is_some() {
                    self.flush();
                }
                self.lists.push(first);
            }
            Tag::Item => {
                self.marker = Some(match self.lists.last_mut() {
                    Some(Some(n)) => {
                        let marker = format!("{n}.");
                        *n = n.saturating_add(1);
                        marker
                    }
                    _ => "•".to_owned(),
                });
            }
            Tag::CodeBlock(kind) => {
                if self.marker.is_some() {
                    self.flush();
                }
                let language = match kind {
                    CodeBlockKind::Fenced(info) => info.split([' ', ',']).next().unwrap_or_default().to_owned(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((language, String::new()));
            }
            _ => {}
        }
    }

    fn close(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Strong => self.style.bold = false,
            TagEnd::Emphasis => self.style.italic = false,
            TagEnd::Strikethrough => self.style.strike = false,
            TagEnd::Link | TagEnd::Image => self.style.link = None,
            TagEnd::BlockQuote(_) => self.quotes = self.quotes.saturating_sub(1),
            TagEnd::Paragraph | TagEnd::HtmlBlock => self.flush(),
            TagEnd::Heading(level) => {
                let level = u8::from(level > pulldown_cmark::HeadingLevel::H1)
                    + u8::from(level > pulldown_cmark::HeadingLevel::H2)
                    + 1;
                let spans = std::mem::take(&mut self.spans);
                self.out.push(Block::Heading { level, spans });
            }
            TagEnd::Item => {
                if self.marker.is_some() || !self.spans.is_empty() {
                    self.flush();
                }
            }
            TagEnd::List(_) => drop(self.lists.pop()),
            TagEnd::CodeBlock => {
                if let Some((language, text)) = self.code.take() {
                    self.out.push(Block::Code {
                        language,
                        text: text.trim_end_matches('\n').to_owned(),
                    });
                }
            }
            TagEnd::TableCell => {
                let cell = std::mem::take(&mut self.spans);
                self.row.push(cell);
            }
            TagEnd::TableHead => self.head = std::mem::take(&mut self.row),
            TagEnd::TableRow => {
                let row = std::mem::take(&mut self.row);
                self.rows.push(row);
            }
            TagEnd::Table => {
                let (head, rows) = (std::mem::take(&mut self.head), std::mem::take(&mut self.rows));
                self.out.push(Block::Table { head, rows });
            }
            _ => {}
        }
    }
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let (_, rest) = tag.split_once(&format!("{name}="))?;
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    rest.split(quote).nth(1).map(str::to_owned)
}

/// A message as someone would read it out; code blocks are left out.
#[must_use]
pub fn spoken(text: &str) -> String {
    let flat = |spans: &[Span]| spans.iter().map(|s| s.text.as_str()).collect::<String>();
    let said = parse(text).into_iter().filter_map(|block| match block {
        Block::Heading { spans, .. } | Block::Text { spans, .. } | Block::Item { spans, .. } => Some(flat(&spans)),
        Block::Table { head, rows } => {
            let lines = std::iter::once(&head).chain(&rows);
            let lines = lines.map(|cells| cells.iter().map(|c| flat(c)).collect::<Vec<_>>().join(", "));
            Some(lines.collect::<Vec<_>>().join(".\n"))
        }
        Block::Code { .. } | Block::Rule => None,
    });
    let ended = |line: String| {
        let line = line.trim().to_owned();
        if line.is_empty() || line.ends_with(['.', '!', '?', ':', ';', ',']) {
            line
        } else {
            line + "."
        }
    };
    let lines: Vec<String> = said.map(ended).filter(|l| !l.is_empty()).collect();
    lines.join("\n")
}

/// Read a message's Markdown; common HTML becomes styles, and other tags stay as text.
#[must_use]
pub fn parse(text: &str) -> Vec<Block> {
    let mut reader = Reader::default();
    for event in Parser::new_ext(
        text,
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS,
    ) {
        match event {
            Event::Start(tag) => reader.open(tag),
            Event::End(tag) => reader.close(tag),
            Event::Text(t) => reader.push(&t),
            Event::Html(t) | Event::InlineHtml(t) => reader.html(&t),
            Event::Code(t) => {
                reader.style.code = true;
                reader.push(&t);
                reader.style.code = false;
            }
            Event::SoftBreak => reader.push(" "),
            Event::HardBreak => reader.push("\n"),
            Event::Rule => reader.out.push(Block::Rule),
            Event::TaskListMarker(done) => reader.marker = Some(if done { "☑" } else { "☐" }.to_owned()),
            _ => {}
        }
    }
    reader.flush();
    reader.out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(spans: &[Span]) -> String {
        spans.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn reading_aloud_skips_code_and_marks() {
        let text = "# Done\n\nThe **greeting** is in `main.rs`\n\n```rust\nfn main() {}\n```\n\n- It builds!\n\n|File|Lines|\n|-|-|\n|a|2|";
        assert_eq!(
            spoken(text),
            "Done.\nThe greeting is in main.rs.\nIt builds!\nFile, Lines.\na, 2."
        );
        assert_eq!(spoken("```\nx\n```"), "");
    }

    #[test]
    fn lists_nest_and_number() {
        let blocks = parse("1. one\n2. two\n   - deep **b**\n\n- [x] done");
        let items: Vec<(u8, String, String)> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Item { depth, marker, spans } => Some((*depth, marker.clone(), plain(spans))),
                _ => None,
            })
            .collect();
        assert_eq!(items[0], (0, "1.".into(), "one".into()));
        assert_eq!(items[1], (0, "2.".into(), "two".into()));
        assert_eq!(items[2], (1, "•".into(), "deep b".into()));
        assert_eq!(items[3], (0, "☑".into(), "done".into()));
    }

    #[test]
    fn code_tables_and_links_survive() {
        let blocks = parse("## T\n\n```rs\nlet x;\n```\n\n| a | b |\n|-|-|\n| 1 | [2](u) |\n\n<b>raw</b> <T>");
        assert!(matches!(&blocks[0], Block::Heading { level: 2, .. }));
        assert_eq!(
            blocks[1],
            Block::Code {
                language: "rs".into(),
                text: "let x;".into()
            }
        );
        let Block::Table { head, rows } = &blocks[2] else {
            panic!("no table")
        };
        assert_eq!((head.len(), rows[0][1][0].link.as_deref()), (2, Some("u")));
        assert!(matches!(&blocks[3], Block::Text { spans, .. } if plain(spans) == "raw <T>" && spans[0].bold));
    }

    #[test]
    fn folded_html_reads_as_text() {
        let blocks = parse(
            "<details>\n<summary>Notes</summary>\n<p>One <a href=\"https://a.example\">two</a><br />three</p>\n\n\
             </details>\n\n<!-- hidden -->\n\n<img alt=\"Chart\" src=\"https://a.example/x.png\">",
        );
        let texts: Vec<String> = blocks
            .iter()
            .map(|b| match b {
                Block::Text { spans, .. } => plain(spans),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(texts, ["Notes", "One two\nthree", "Chart"]);
    }

    #[test]
    fn an_unfinished_fence_still_shows() {
        assert_eq!(
            parse("```\npart"),
            [Block::Code {
                language: String::new(),
                text: "part".into()
            }]
        );
    }
}
