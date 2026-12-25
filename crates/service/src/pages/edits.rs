use serde_json::Value;
use shed_ui_core::Action;
use shed_ui_forge::{Words, text, yes};

use super::{Args, line, text as area};
use crate::auth::hash;
use crate::{Error, fail};

fn body(from: &Value) -> String {
    text(from, "/body").replace('\r', "").trim().to_owned()
}

fn print(from: &Value) -> String {
    hash(&format!("{}\n{}", text(from, "/title"), body(from)))
}

/// Offer to change the title and text of a pull request or an issue.
pub fn action(action: Action, from: &Value) -> Action {
    let action = action
        .arg("was", print(from))
        .input(line("title", "Title").value(text(from, "/title")));
    if yes(from, "/fixed") {
        return action;
    }
    action.input(area("text", "Description").value(body(from)))
}

/// The new title, and the new text when it is another one. Refuses when somebody else changed it meanwhile.
pub fn words(args: &Args, now: &Value) -> Result<(String, Option<String>), Error> {
    if print(now) != args.get("was") {
        return fail("Somebody changed it meanwhile. Copy what you wrote, then open Edit again");
    }
    let given = args.get("text");
    let other = !yes(now, "/fixed") && given != body(now);
    Ok((args.need("title")?.to_owned(), other.then(|| given.to_owned())))
}

pub fn said<'a>(title: &'a str, body: Option<&'a String>) -> Words<'a> {
    Words {
        title,
        body: body.map(String::as_str),
    }
}
