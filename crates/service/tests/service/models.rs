use serde_json::{Value, json};
use shed_ui_core::{Block, Page};

use crate::rig::{Rig, rig, rows};

fn keep(rig: &Rig, file: &str, lines: &[Value]) {
    let at = rig.dir.path().join("home").join(file);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    std::fs::write(&at, format!("not json\n{}\n{{\"cut", lines.join("\n"))).unwrap();
}

fn said(id: &str, model: &str, output: u64) -> Value {
    json!({"type": "assistant", "timestamp": jiff::Timestamp::now().to_string(), "message": {"id": id, "model": model,
        "usage": {"input_tokens": 1_000_000, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0,
            "output_tokens": output}}})
}

fn settled(rig: &Rig) -> Page {
    loop {
        let page = rig.page("usage/7");
        if page.refresh > 2 {
            return page;
        }
        std::thread::yield_now();
    }
}

fn side(page: &Page, model: &str) -> Option<String> {
    let row = rows(page).into_iter().find(|r| r.title == model)?;
    Some(row.side.clone())
}

#[test]
fn models_are_counted_once_allowed_and_priced_by_hand() {
    let rig = rig();
    let log = ".claude/projects/any/one.jsonl";
    let first = [said("m1", "model-a", 10), said("m1", "model-a", 500_000)];
    keep(&rig, log, &first);
    keep(
        &rig,
        ".claude/projects/any/one/subagents/two.jsonl",
        &[said("m2", "model-b", 1)],
    );
    assert_eq!(side(&settled(&rig), "model-a"), None);
    let allow = [("agent", "claude-acp"), ("on", "true")];
    rig.act("usage.read", &allow).unwrap();
    let page = settled(&rig);
    assert_eq!(side(&page, "model-a").as_deref(), Some("1.5M"));
    assert!(side(&page, "model-b").is_some());
    let charts = page
        .blocks
        .iter()
        .filter(|b| matches!(b, Block::Chart(c) if c.series.len() == 2));
    assert_eq!(charts.count(), 1);

    let price = [("model", "model-a"), ("input", "$2"), ("output", "10")];
    rig.act("usage.price", &price).unwrap();
    assert!(
        rig.act("usage.price", &[("model", "model-a"), ("input", "much")])
            .is_err()
    );
    keep(&rig, log, &[&first[..], &[said("m3", "model-a", 500_000)]].concat());
    rig.act("usage.read", &allow).unwrap();
    assert_eq!(side(&settled(&rig), "model-a").as_deref(), Some("3.0M · 14.00 USD"));

    rig.act("usage.read", &[("agent", "claude-acp"), ("on", "false")])
        .unwrap();
    assert_eq!(side(&settled(&rig), "model-a"), None);
    assert!(rig.act("usage.read", &[("agent", "other"), ("on", "true")]).is_err());
}
