use shed_ui_core::place::within;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use shed_ui_core::Project;

use super::Tool;
use crate::guide::Run;
use crate::hub::Hub;
use crate::{Error, fail};

const MOST: usize = 10;

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "read_review_guide",
        about: "Read the review guide of a pull request of this project, or whether one is being written",
        takes: || json!({"number": {"type": "integer", "description": "The pull request's number"}}),
        needs: &["number"],
        run: read,
    },
    Tool {
        name: "write_review_guides",
        about: "Have another agent write review guides for pull requests of this project, when the person asks for \
                them. It takes minutes and goes on after you finish. The person reads a guide on the pull request's \
                page.",
        takes: || {
            json!({"numbers": {"type": "array", "items": {"type": "integer"}, "maxItems": MOST,
                "description": "The pull requests' numbers"}})
        },
        needs: &["numbers"],
        run: write,
    },
];

fn project_of(hub: &Hub, own: &str) -> Result<Project, Error> {
    let world = hub.world();
    let Some(id) = world.thread(own)?.project.clone() else {
        return fail("This thread is in no project");
    };
    drop(world);
    hub.project_at(&within(&id, hub.checkout(own)?.name.as_deref()))
}

fn write(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let numbers = given.get("numbers").and_then(Value::as_array);
    let numbers: Option<Vec<u64>> = numbers.and_then(|n| n.iter().map(Value::as_u64).collect());
    let Some(numbers) = numbers.filter(|n| (1..=MOST).contains(&n.len())) else {
        return fail(format!("Give 1 to {MOST} pull request numbers"));
    };
    let project = project_of(hub, own)?;
    hub.forge_at(Path::new(&project.path))?;
    for number in &numbers {
        hub.write_guide(&project, *number);
    }
    Ok(format!("{} on the way", numbers.len()))
}

fn read(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let Some(number) = given.get("number").and_then(Value::as_u64) else {
        return fail("Give the pull request's number");
    };
    let (guide, run) = hub.guide(&project_of(hub, own)?.id, number);
    let mut out = match run {
        Some(Run::Writing(_)) => "A guide is being written now.\n".to_owned(),
        Some(Run::Failed(why)) => format!("The last try failed: {why}\n"),
        None if guide.is_none() => "It has no guide.\n".to_owned(),
        None => String::new(),
    };
    for (n, stop) in guide.iter().flat_map(|g| g.stops.iter().enumerate()) {
        writeln!(out, "## {}. {}\n\n{}", n.saturating_add(1), stop.title, stop.text)?;
        if !stop.look.is_empty() {
            writeln!(out, "\nLook closely: {}", stop.look)?;
        }
        for file in &stop.files {
            writeln!(out, "- {} {}", file.path, file.about)?;
        }
    }
    Ok(out)
}
