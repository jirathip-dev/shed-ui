use serde_json::{Value, json};
use shed_ui_core::markdown::{Block, Span, parse};

use crate::{many, text};

const ELSEWHERE: &str = "*(attachment, open in Jira to see it)*";

fn safe(words: &str) -> String {
    let one = |c: char| {
        if "\\`*_~[]<".contains(c) {
            format!("\\{c}")
        } else {
            c.to_string()
        }
    };
    words.chars().map(one).collect()
}

fn fence(code: &str, least: usize) -> String {
    let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(least.max(longest.saturating_add(1)))
}

fn styled(node: &Value) -> String {
    let words = text(node, "/text");
    let marks = many(node, "/marks");
    let has = |kind: &str| marks.iter().any(|m| text(m, "/type") == kind);
    let core = words.trim();
    if core.is_empty() {
        return words;
    }
    let mut out = if has("code") {
        let ticks = fence(core, 1);
        format!("{ticks}{core}{ticks}")
    } else {
        safe(core)
    };
    for (mark, around) in [("strong", "**"), ("em", "*"), ("strike", "~~")] {
        if has(mark) && !has("code") {
            out = format!("{around}{out}{around}");
        }
    }
    if let Some(link) = marks.iter().find(|m| text(m, "/type") == "link") {
        out = format!("[{out}](<{}>)", text(link, "/attrs/href"));
    }
    let (before, after) = words.split_once(core).unwrap_or_default();
    format!("{before}{out}{after}")
}

fn inline(node: &Value) -> String {
    let named = |keys: &[&str]| {
        let found = keys.iter().map(|k| text(node, &format!("/attrs/{k}")));
        found.into_iter().find(|t| !t.is_empty()).unwrap_or_default()
    };
    match text(node, "/type").as_str() {
        "text" => styled(node),
        "hardBreak" => "\\\n".into(),
        "mention" | "status" => safe(&named(&["text"])),
        "emoji" => named(&["text", "shortName"]),
        "inlineCard" => named(&["url"]),
        "date" => {
            let at = named(&["timestamp"]).parse().ok();
            let at = at.and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok());
            at.map_or_default(|t| t.strftime("%Y-%m-%d").to_string())
        }
        "mediaInline" => ELSEWHERE.into(),
        _ => inlines(node),
    }
}

fn inlines(node: &Value) -> String {
    many(node, "/content").iter().map(inline).collect()
}

fn moved(body: &str, first: &str, rest: &str) -> String {
    let lead = |(i, line): (usize, &str)| {
        let lead = if i == 0 { first } else { rest };
        format!("{lead}{line}").trim_end().to_owned()
    };
    body.lines().enumerate().map(lead).collect::<Vec<_>>().join("\n")
}

fn list(node: &Value, first: Option<u64>) -> String {
    let one = |(i, item): (usize, &Value)| {
        let mark = match first {
            Some(first) => format!("{}. ", first.saturating_add(u64::try_from(i).unwrap_or(0))),
            None => "- ".to_owned(),
        };
        moved(&blocks(item), &mark, &" ".repeat(mark.len()))
    };
    let items = many(node, "/content").iter().enumerate().map(one);
    items.collect::<Vec<_>>().join("\n")
}

fn table(node: &Value) -> String {
    let cell = |cell: &Value| blocks(cell).replace("\\\n", " ").replace('\n', " ").replace('|', "\\|");
    let rows = many(node, "/content").iter();
    let rows: Vec<Vec<String>> = rows.map(|r| many(r, "/content").iter().map(cell).collect()).collect();
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let line = |cells: &[String]| {
        let cells = cells
            .iter()
            .map(String::as_str)
            .chain(std::iter::repeat(""))
            .take(width);
        format!("| {} |", cells.collect::<Vec<_>>().join(" | "))
    };
    let Some((head, rest)) = rows.split_first() else {
        return String::new();
    };
    let rule = vec!["---".to_owned(); width];
    let lines = [line(head), line(&rule)].into_iter();
    lines.chain(rest.iter().map(|r| line(r))).collect::<Vec<_>>().join("\n")
}

fn tasks(node: &Value) -> String {
    let one = |item: &Value| {
        let mark = if text(item, "/attrs/state") == "DONE" { "x" } else { " " };
        format!("- [{mark}] {}", inlines(item))
    };
    many(node, "/content").iter().map(one).collect::<Vec<_>>().join("\n")
}

fn block(node: &Value) -> String {
    let count = |key: &str| node.pointer(&format!("/attrs/{key}")).and_then(Value::as_u64);
    match text(node, "/type").as_str() {
        "paragraph" => {
            let body = inlines(node);
            if body.starts_with(['#', '>', '+', '-']) {
                format!("\\{body}")
            } else {
                body
            }
        }
        "heading" => {
            let level = usize::try_from(count("level").unwrap_or(1)).unwrap_or(1);
            format!("{} {}", "#".repeat(level.clamp(1, 6)), inlines(node))
        }
        "bulletList" => list(node, None),
        "orderedList" => list(node, Some(count("order").unwrap_or(1))),
        "taskList" => tasks(node),
        "codeBlock" => {
            let code: String = many(node, "/content").iter().map(|t| text(t, "/text")).collect();
            let ticks = fence(&code, 3);
            format!("{ticks}{}\n{code}\n{ticks}", text(node, "/attrs/language"))
        }
        "blockquote" | "panel" => moved(&blocks(node), "> ", "> "),
        "rule" => "---".into(),
        "expand" | "nestedExpand" => format!("**{}**\n\n{}", safe(&text(node, "/attrs/title")), blocks(node)),
        "table" => table(node),
        "mediaSingle" | "mediaGroup" => ELSEWHERE.into(),
        "blockCard" | "embedCard" => text(node, "/attrs/url"),
        _ if node.get("content").is_some() => blocks(node),
        _ => inline(node),
    }
}

fn blocks(node: &Value) -> String {
    let all = many(node, "/content").iter().map(block).filter(|t| !t.is_empty());
    all.collect::<Vec<_>>().join("\n\n")
}

/// Jira's rich text as Markdown.
pub fn read(document: &Value) -> String {
    document.as_str().map_or_else(|| blocks(document), str::to_owned)
}

fn words(spans: &[Span]) -> Vec<Value> {
    let one = |span: &Span| {
        let marks = [
            (span.bold && !span.code, json!({"type": "strong"})),
            (span.italic && !span.code, json!({"type": "em"})),
            (span.strike && !span.code, json!({"type": "strike"})),
            (span.code, json!({"type": "code"})),
        ];
        let mut marks: Vec<Value> = marks.into_iter().filter(|(on, _)| *on).map(|(_, m)| m).collect();
        if let Some(link) = &span.link {
            marks.push(json!({"type": "link", "attrs": {"href": link}}));
        }
        let mut out = Vec::new();
        for (i, line) in span.text.split('\n').enumerate() {
            if i > 0 {
                out.push(json!({"type": "hardBreak"}));
            }
            if !line.is_empty() {
                out.push(json!({"type": "text", "text": line, "marks": marks}));
            }
        }
        out
    };
    spans.iter().flat_map(one).collect()
}

fn paragraph(spans: &[Span]) -> Value {
    json!({"type": "paragraph", "content": words(spans)})
}

struct Entry {
    depth: u8,
    marker: String,
    spans: Vec<Span>,
}

fn nested(mut rest: &[Entry]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    while let Some((first, after)) = rest.split_first() {
        let mine = |e: &&Entry| e.depth > first.depth || e.marker.is_empty();
        let (inner, next) = after.split_at(after.iter().take_while(mine).count());
        let more = inner.iter().take_while(|e| e.marker.is_empty()).count();
        let (more, deeper) = inner.split_at(more);
        let mut spans = first.spans.clone();
        if matches!(first.marker.as_str(), "☑" | "☐") {
            let text = format!("{} ", first.marker);
            spans.insert(
                0,
                Span {
                    text,
                    ..Span::default()
                },
            );
        }
        let mut content = vec![paragraph(&spans)];
        content.extend(more.iter().map(|e| paragraph(&e.spans)));
        content.extend(nested(deeper));
        let item = json!({"type": "listItem", "content": content});
        let number: Option<u64> = first.marker.strip_suffix('.').and_then(|n| n.parse().ok());
        let kind = if number.is_some() { "orderedList" } else { "bulletList" };
        match out.last_mut().filter(|l| text(l, "/type") == kind) {
            Some(list) => {
                if let Some(items) = list.get_mut("content").and_then(Value::as_array_mut) {
                    items.push(item);
                }
            }
            None => out.push(match number {
                Some(first) => json!({"type": kind, "attrs": {"order": first}, "content": [item]}),
                None => json!({"type": kind, "content": [item]}),
            }),
        }
        rest = next;
    }
    out
}

fn written(block: Block) -> Value {
    let row = |kind: &str, cells: &[Vec<Span>]| {
        let cell = |spans: &Vec<Span>| json!({"type": kind, "content": [paragraph(spans)]});
        json!({"type": "tableRow", "content": cells.iter().map(cell).collect::<Vec<_>>()})
    };
    match block {
        Block::Heading { level, spans } => {
            json!({"type": "heading", "attrs": {"level": level}, "content": words(&spans)})
        }
        Block::Text { spans, quote: true } => json!({"type": "blockquote", "content": [paragraph(&spans)]}),
        Block::Text { spans, .. } | Block::Item { spans, .. } => paragraph(&spans),
        Block::Code { language, text } => {
            let content = if text.is_empty() {
                json!([])
            } else {
                json!([{"type": "text", "text": text}])
            };
            let attrs = if language.is_empty() {
                json!({})
            } else {
                json!({"language": language})
            };
            json!({"type": "codeBlock", "attrs": attrs, "content": content})
        }
        Block::Formula { tex } => written(Block::Code {
            language: "latex".into(),
            text: tex,
        }),
        Block::Picture { name, .. } => {
            json!({"type": "paragraph", "content": [{"type": "text", "text": format!("[{name}]")}]})
        }
        Block::Table { head, rows } => {
            let rows = rows.iter().map(|r| row("tableCell", r));
            let all = std::iter::once(row("tableHeader", &head)).chain(rows);
            json!({"type": "table", "content": all.collect::<Vec<_>>()})
        }
        Block::Rule => json!({"type": "rule"}),
    }
}

/// Markdown as Jira's rich text.
pub fn write(markdown: &str) -> Value {
    let (mut out, mut items) = (Vec::new(), Vec::new());
    for block in parse(markdown) {
        if let Block::Item { depth, marker, spans } = block {
            items.push(Entry { depth, marker, spans });
            continue;
        }
        out.extend(nested(&std::mem::take(&mut items)));
        out.push(written(block));
    }
    out.extend(nested(&items));
    json!({"type": "doc", "version": 1, "content": out})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_markdown_says_comes_back_the_same() {
        for said in [
            "Plain **bold** *slanted* ~~gone~~ `code`",
            "## A title\n\nSee [it](<https://example.com/a?b=c>)",
            "- one\n\n  - deep\n- two",
            "3. three\n4. four",
            "```rs\nlet x = 1;\n```",
            "| a | b |\n| --- | --- |\n| 1 | 2 |",
            "> said\n\n---",
            "one\\\ntwo",
        ] {
            assert_eq!(read(&write(said)), said);
        }
    }

    #[test]
    fn what_only_jira_has_is_named() {
        let doc = json!({"type": "doc", "content": [
            {"type": "panel", "content": [{"type": "paragraph", "content": [
                {"type": "mention", "attrs": {"text": "@Sam"}}, {"type": "text", "text": " at "},
                {"type": "date", "attrs": {"timestamp": "1767225600000"}}]}]},
            {"type": "taskList", "content": [{"type": "taskItem", "attrs": {"state": "DONE"},
                "content": [{"type": "text", "text": "a_b"}]}]},
            {"type": "mediaSingle", "content": [{"type": "media"}]}]});
        assert_eq!(
            read(&doc),
            format!("> @Sam at 2026-01-01\n\n- [x] a\\_b\n\n{ELSEWHERE}")
        );
        assert_eq!(read(&Value::Null), "");
    }

    #[test]
    fn no_text_is_ever_empty_since_jira_refuses_that() {
        let out = write("a\n\n- [ ] b\n\n```\n```").to_string();
        assert!(!out.contains(r#""text":"""#) && out.contains("☐ "), "{out}");
    }
}
