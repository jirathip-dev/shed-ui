use serde_json::json;

use super::Tool;
use crate::home::{By, takes, takes_back};
use crate::now;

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
        run: |hub, own, given| hub.write_home(By::Thread(own), given),
    },
    Tool {
        name: "home_take_back",
        about: "Take back what was written on Home before it ends by itself.",
        takes: takes_back,
        needs: &[],
        run: |hub, own, given| hub.unwrite_home(Some(By::Thread(own)), given).map(|()| "Gone".into()),
    },
];
