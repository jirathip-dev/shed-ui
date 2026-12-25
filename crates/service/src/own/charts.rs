use std::sync::Arc;

use serde_json::{Value, json};
use shed_ui_core::Body;
use shed_ui_core::graph::{Graph, GraphKind};

use super::{Tool, text};
use crate::hub::Hub;
use crate::{Error, fail};

pub const TOOLS: &[Tool] = &[Tool {
    name: "chart",
    about: "Show numbers as a chart in this thread. Use it when a trend or a comparison is easier to see than to \
            read. It has one axis, so numbers of different kinds need a chart each.",
    takes: || {
        json!({
            "title": {"type": "string", "description": "What it shows, with the period or place it is about"},
            "shape": {"type": "string", "enum": ["bars", "lines"],
                "description": "bars compare things, lines show a change over time"},
            "names": {"type": "array", "items": {"type": "string"}, "description": "From left to right"},
            "series": {"type": "array", "maxItems": 4, "items": {"type": "object",
                "properties": {"name": {"type": "string"}, "values": {"type": "array", "items": {"type": "number"}}},
                "required": ["name", "values"]},
                "description": "Each has one value for every name"},
            "unit": {"type": "string", "description": "Such as $, %, ms or users"},
        })
    },
    needs: &["title", "shape", "names", "series"],
    run: show,
}];

fn list<'a>(given: &'a Value, key: &str) -> Result<&'a Vec<Value>, Error> {
    let found = given.get(key).and_then(Value::as_array);
    found.ok_or_else(|| Error(format!("Give {key} as a list")))
}

fn word(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_owned)
}

fn show(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let shape = match text(given, "shape") {
        "bars" => GraphKind::Bars,
        "lines" => GraphKind::Lines,
        _ => return fail("The shape is bars or lines"),
    };
    let names = list(given, "names")?.iter().map(word).collect();
    let mut numbers = Vec::new();
    for series in list(given, "series")? {
        let values: Option<Vec<f64>> = list(series, "values")?.iter().map(Value::as_f64).collect();
        let values = values.ok_or_else(|| Error("Every value has to be a number".into()))?;
        numbers.push((text(series, "name").to_owned(), values));
    }
    let chart = Graph::new(text(given, "title"), shape, names, &numbers, text(given, "unit")).map_err(Error)?;
    hub.world().say(own, &|e| hub.emit(e), Body::Chart(chart))?;
    Ok("The person sees the chart in the thread now, so do not repeat all its numbers".into())
}
