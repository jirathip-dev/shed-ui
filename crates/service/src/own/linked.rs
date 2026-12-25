use serde_json::json;

use super::{Tool, flag, text};
use crate::fail;

pub const TOOLS: &[Tool] = &[Tool {
    name: "link_item",
    about: "Link this thread to a pull request, an issue or a page its work has to do with, besides its own pull \
        request, or take a link away. The person sees the links beside the thread, and it does not settle by itself \
        while a linked pull request is open. Link the issues you work on and every further pull request you open.",
    takes: || {
        json!({
            "item": {"type": "string", "description": "Its address, or in this thread's project its number such as \
                #12 or its key such as ENG-12"},
            "remove": {"type": "boolean", "description": "Take the link away. Give the address then"},
        })
    },
    needs: &["item"],
    run: |hub, own, given| {
        let item = text(given, "item");
        if flag(given, "remove") != Some(true) {
            return Ok(format!("Linked to {}", hub.tie(own, item)?.called()));
        }
        let linked = hub.world().thread(own)?.linked.len();
        hub.untie(own, item)?;
        if hub.world().thread(own)?.linked.len() == linked {
            return fail("This thread has no such link. Give its whole address");
        }
        Ok("The link is gone".into())
    },
}];
