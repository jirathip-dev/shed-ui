use shed_ui_core::{Action, Block, Glyph, Outcome, Page, Row, Tone};

use super::{Args, Doors, details, done, long, section, sure, unknown};
use crate::chrome::{fetch, own};
use crate::hub::Hub;
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[(PLACE, |hub, _| Ok(hub.chrome_page()))],
    acts: &[(PLACE, |hub, verb, args| hub.chrome_act(verb, args))],
};

pub const PLACE: &str = "chrome";
const ABOUT: &str = "Agents see the web with it while no app is open. It has none of your sign-ins. Watch it under Live in \
                     the thread.";
const HOW: &str = "In the macOS app agents use the browser beside a thread. Without an app they get one without a window \
                   on this computer, with an empty profile for each thread";

impl Hub {
    pub(super) fn chrome_page(&self) -> Page {
        let own = own(&self.browsers());
        let get = |name: &str| Action::new(name, "chrome.get");
        let row = Row::new(Glyph::Machine, "Browser without a window");
        let mut row = match (&own, self.browser()) {
            (Some((_, version)), _) => row
                .about(format!("Chrome {version}, fetched for agents"))
                .tag("Ready", Tone::Good)
                .act(get("Update"))
                .act(sure("Remove", "chrome.drop", "Remove this browser?")),
            (None, Some(_)) => row
                .about("Agents use the one of this computer")
                .tag("Ready", Tone::Good)
                .act(get("Get its own")),
            (None, None) => row
                .about("None is installed. About 100 MB from Google")
                .act(get("Get one").tone(Tone::Good)),
        };
        if self.config.browser.is_some() {
            row.actions.clear();
        }
        let mut blocks: Vec<Block> = vec![row.into()];
        let open = self.chrome.open();
        if !open.is_empty() {
            blocks.push(section("Open pages", "They close after 15 minutes without use"));
        }
        for (thread, url) in open {
            let title = self.world().live(&thread).map(|l| l.record.thread.title.clone());
            let close = Action::new("Close", "chrome.close").arg("thread", &thread);
            let mut row = Row::new(Glyph::Chat, title.unwrap_or_default()).about(url).act(close);
            row.thread = Some(thread);
            blocks.push(row.into());
        }
        let program = self.browser().filter(|_| own.is_none());
        let program = program.map(|p| long("Program", p.display().to_string()));
        blocks.extend(details(
            program.into_iter().chain([long("How it works", HOW)]).collect(),
        ));
        Page {
            title: "Browser".into(),
            about: ABOUT.into(),
            blocks,
            refresh: 5,
            ..Page::default()
        }
    }

    pub(super) fn chrome_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "get" => {
                self.close_all_leaves();
                Ok(done(format!("Agents can use Chrome {} now", fetch(&self.browsers())?)))
            }
            "drop" => {
                self.close_all_leaves();
                std::fs::remove_dir_all(self.browsers())?;
                Ok(Outcome::default())
            }
            "close" => {
                let thread = args.need("thread")?;
                if !self.has_leaf(thread) {
                    return fail("That page is closed");
                }
                self.close_leaf(thread);
                Ok(Outcome::default())
            }
            _ => unknown(),
        }
    }

    fn close_all_leaves(&self) {
        for (thread, _) in self.chrome.open() {
            self.close_leaf(&thread);
        }
    }
}
