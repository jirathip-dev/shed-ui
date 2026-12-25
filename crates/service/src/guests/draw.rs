use std::fmt::Write as _;

use shed_ui_core::graph::Series;
use shed_ui_core::markdown::{Block, Span, parse};
use shed_ui_core::{Body, Graph, Item, Tool, fmt};

use crate::oauth::plain;

const LONG: usize = 20_000;

fn safe(link: &str) -> bool {
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|way| link.starts_with(way))
}

fn spans(all: &[Span]) -> String {
    let one = |span: &Span| {
        let mut text = plain(&span.text);
        for (on, tag) in [
            (span.code, "code"),
            (span.bold, "strong"),
            (span.italic, "em"),
            (span.strike, "s"),
        ] {
            if on {
                text = format!("<{tag}>{text}</{tag}>");
            }
        }
        match span.link.as_deref().filter(|l| safe(l)) {
            Some(link) => format!(
                "<a href=\"{}\" target=_blank rel=\"noopener noreferrer\">{text}</a>",
                plain(link)
            ),
            None => text,
        }
    };
    all.iter().map(one).collect::<String>()
}

fn cells(row: &[Vec<Span>], tag: &str) -> String {
    let one = |cell: &Vec<Span>| format!("<{tag}>{}</{tag}>", spans(cell));
    format!("<tr>{}</tr>", row.iter().map(one).collect::<String>())
}

fn table(head: &[Vec<Span>], rows: &[Vec<Vec<Span>>]) -> String {
    let rows: Vec<String> = rows.iter().map(|r| cells(r, "td")).collect();
    format!(
        "<div class=wide><table>{}{}</table></div>",
        cells(head, "th"),
        rows.join("")
    )
}

fn shown(at: &str, name: &str) -> String {
    let (at, name) = (plain(at), plain(name));
    if fmt::is_picture(&name) && !name.to_lowercase().ends_with(".svg") {
        format!("<img src=\"{at}\" alt=\"{name}\" loading=lazy>")
    } else {
        format!("<a class=file href=\"{at}\" download>{name}</a>")
    }
}

/// The paths of the pictures an answer shows.
pub fn pictures(text: &str) -> Vec<String> {
    let blocks = parse(text).into_iter();
    let path = |block| match block {
        Block::Picture { path, .. } => Some(path),
        _ => None,
    };
    blocks.filter_map(path).collect()
}

fn answer(text: &str, at: &str) -> String {
    let mut count = 0;
    let one = |block: &Block| match block {
        Block::Heading { level, spans: s } => format!("<h{0}>{1}</h{0}>", level.saturating_add(1).min(6), spans(s)),
        Block::Text { spans: s, quote: false } => format!("<p>{}</p>", spans(s)),
        Block::Text { spans: s, quote: true } => format!("<blockquote>{}</blockquote>", spans(s)),
        Block::Item {
            depth,
            marker,
            spans: s,
        } => format!(
            "<div class=\"item d{}\"><span>{}</span><div>{}</div></div>",
            (*depth).min(4),
            plain(marker),
            spans(s)
        ),
        Block::Code { text, .. } | Block::Formula { tex: text } => format!("<pre>{}</pre>", plain(text)),
        Block::Table { head, rows } => table(head, rows),
        Block::Picture { path, name } => {
            count += 1;
            let file = fmt::upload_name(path);
            let name = if fmt::is_picture(name) || name.is_empty() {
                file
            } else {
                name
            };
            if !path.contains("://") && fmt::is_picture(path) && !path.to_lowercase().ends_with(".svg") {
                format!("<img src=\"{at}/{}\" alt=\"{}\" loading=lazy>", count - 1, plain(name))
            } else {
                format!("<p class=quiet>{}</p>", plain(name))
            }
        }
        Block::Rule => "<hr>".into(),
    };
    parse(text).iter().map(one).collect::<String>()
}

fn work(tool: &Tool) -> String {
    let title = plain(&fmt::tool(&tool.title));
    let state = match (tool.exit, tool.status.as_str()) {
        (Some(code), _) if code != 0 => format!("failed with {code}"),
        (_, "failed") => "failed".into(),
        (_, "completed") => String::new(),
        (_, other) => other.replace('_', " "),
    };
    let detail: String = if tool.edit.is_some() {
        tool.paths.join("\n")
    } else {
        tool.detail.chars().take(LONG).collect()
    };
    let head = format!("{title} <small>{}</small>", plain(&state));
    if detail.trim().is_empty() || detail.trim() == tool.title.trim() {
        return format!("<div class=work>{head}</div>");
    }
    format!(
        "<details class=work><summary>{head}</summary><pre>{}</pre></details>",
        plain(&detail)
    )
}

fn chart(graph: &Graph) -> String {
    let head: Vec<String> = graph
        .series
        .iter()
        .map(|s| format!("<th>{}</th>", plain(&s.name)))
        .collect();
    let mut rows = String::new();
    for (i, name) in graph.names.iter().enumerate() {
        let label = |s: &Series| {
            let label = s.points.get(i).map_or("", |p| p.label.as_str());
            format!("<td>{}</td>", plain(label))
        };
        let cells: Vec<String> = graph.series.iter().map(label).collect();
        write!(rows, "<tr><td>{}</td>{}</tr>", plain(name), cells.join("")).ok();
    }
    format!(
        "<p><strong>{}</strong></p><div class=wide><table><tr><th></th>{}</tr>{rows}</table></div>",
        plain(&graph.title),
        head.join("")
    )
}

/// A timeline entry as a guest sees it. `at` is where its files are.
pub fn item(item: &Item, at: &str) -> String {
    let at = format!("{at}/file/{}", item.id);
    let only = |title: &str| format!("<p class=quiet>{} is shown in the app only</p>", plain(title));
    match &item.body {
        Body::User { text, files } => {
            let files = files.iter().enumerate();
            let files: Vec<String> = files
                .map(|(n, f)| shown(&format!("{at}/{n}"), fmt::upload_name(f)))
                .collect();
            format!("<div class=me><div>{}</div>{}</div>", plain(text), files.join(""))
        }
        Body::Assistant { text } => answer(text, &at),
        Body::Tool(tool) => work(tool),
        Body::Plan { steps } => {
            let step = |s: &shed_ui_core::Step| {
                let done = if s.status == "completed" { " class=done" } else { "" };
                format!("<li{done}>{}</li>", plain(&s.text))
            };
            format!("<ol>{}</ol>", steps.iter().map(step).collect::<String>())
        }
        Body::Note { text } => format!("<p class=quiet>{}</p>", plain(text)),
        Body::Chart(graph) => chart(graph),
        Body::Sketch(sketch) => only(&sketch.title),
        Body::Applet(applet) => only(&applet.title),
        Body::Board(board) => only(&board.title),
        Body::TurnEnd { secs, .. } => format!("<p class=quiet>Worked for {}</p>", fmt::duration(*secs)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(body: Body) -> String {
        item(&Item { id: 7, at: 0, body }, "/guest/a")
    }

    #[test]
    fn nothing_a_thread_holds_becomes_markup() {
        let bad = "[x](javascript:alert(1)) [y](https://example.com/%22a) <script>alert(1)</script>";
        let html = of(Body::Assistant { text: bad.into() });
        assert!(
            !html.contains("<script") && !html.contains("href=\"javascript"),
            "{html}"
        );
        assert!(html.contains("href=\"https://example.com"), "{html}");
        let html = of(Body::User {
            text: bad.into(),
            files: vec!["0123abcd/\"><img src=x>.png".into()],
        });
        assert!(!html.contains("<script") && !html.contains("<img src=x"), "{html}");
        let tool = Tool {
            title: "run <b>".into(),
            detail: "<i>".into(),
            ..Tool::default()
        };
        let html = of(Body::Tool(tool));
        assert!(!html.contains("<b>") && !html.contains("<i>"), "{html}");
    }

    #[test]
    fn an_edit_names_its_files_and_keeps_the_change_back() {
        let tool = Tool {
            title: "Edit".into(),
            paths: vec!["src/a.rs".into()],
            detail: "- secret\n+ other".into(),
            edit: Some(shed_ui_core::Edit::default()),
            ..Tool::default()
        };
        let html = of(Body::Tool(tool));
        assert!(html.contains("src/a.rs") && !html.contains("secret"), "{html}");
    }

    #[test]
    fn a_picture_is_named_by_its_place_and_never_by_its_path() {
        let text = "Look:\n\n![shot](/home/me/private/shot.png)";
        assert_eq!(pictures(text), ["/home/me/private/shot.png"]);
        let html = of(Body::Assistant { text: text.into() });
        assert!(
            html.contains("/guest/a/file/7/0") && !html.contains("private"),
            "{html}"
        );
    }
}
