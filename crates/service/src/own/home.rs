use serde_json::json;

use super::Tool;
use crate::home::{takes, takes_back};
use crate::hub::Hub;
use crate::{Error, now};

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "home",
        about: "Read Home, the first screen of the person: what went wrong or needs them, what runs, what is done \
                today, and what agents wrote there.",
        takes: || json!({}),
        needs: &[],
        run: |hub, _, _| {
            let home = hub.world().home(now());
            Ok(serde_json::to_string_pretty(&home.unwrap_or_default())?)
        },
    },
    Tool {
        name: "home_write",
        about: "Write on Home, the first screen of the person: a headline, a few words under a thread, or an entry \
                for work outside shed-ui that went wrong or is done. The states come by themselves, so write only \
                what they do not say. It is shown as plain text with your thread's name. It ends by itself; write \
                it again when things change, and take back what is no longer true.",
        takes,
        needs: &[],
        run: |hub, own, given| {
            let writer = hub.writer_of(own)?;
            hub.write_home(&writer, given, |thread| meant(hub, own, thread))
        },
    },
    Tool {
        name: "home_take_back",
        about: "Take back what was written on Home before it ends by itself.",
        takes: takes_back,
        needs: &[],
        run: |hub, own, given| {
            let writer = hub.writer_of(own)?;
            hub.unwrite_home(Some(&writer), given, |thread| meant(hub, own, thread))
                .map(|()| "Gone".into())
        },
    },
];

fn meant(hub: &Hub, own: &str, thread: &str) -> Result<String, Error> {
    if thread.is_empty() || thread == own {
        return Ok(own.to_owned());
    }
    hub.reach(own, thread).map(|t| t.id)
}
