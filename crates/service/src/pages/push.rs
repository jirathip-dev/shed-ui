use shed_ui_core::{Action, Block, Glyph, Input, InputKind, Outcome, Page, Row, Tone};
use shed_ui_forge::safe_for_token;

use super::{Args, Doors, details, done, empty, line, long, section, sure, switch, unknown};
use crate::hub::Hub;
use crate::push::{Sender, key};
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[(PLACE, |hub, _| hub.push_page())],
    acts: &[(PLACE, |hub, verb, args| hub.push_act(verb, args))],
};

pub const PLACE: &str = "push";
const ABOUT: &str = "Tell your phone at once when a thread needs you, also while the app is closed.";
const NONE: &str = "No phone yet. In the app on the phone open Settings, turn on a notification and allow it when iOS asks. Then try again";

fn form(now: Option<&Sender>) -> Action {
    let shown = now.cloned().unwrap_or_default();
    let name = if now.is_some() { "Change" } else { "Set up" };
    Action::new(name, "push.save")
        .input(line("id", "Key ID").value(shown.id))
        .input(line("team", "Team ID").value(shown.team))
        .input(
            Input::new("key", "The key, a .p8 file's whole text", InputKind::Secret).hint(if now.is_some() {
                "Empty keeps the one saved here"
            } else {
                "-----BEGIN PRIVATE KEY-----"
            }),
        )
        .input(
            line("address", "Server, when it is not Apple's")
                .hint("http://127.0.0.1:7791/production")
                .value(shown.address),
        )
        .input(switch(
            "titles",
            "Say which thread it is. Apple then sees its title",
            shown.titles,
        ))
}

fn sender(args: &Args, old: Option<Sender>) -> Result<Sender, Error> {
    let address = args.get("address").trim_end_matches('/').to_owned();
    if !address.is_empty() && !safe_for_token(&address) {
        return fail("Notifications are only sent over https, or to this computer");
    }
    let kept = old.filter(|o| o.address == address).map(|o| o.key);
    let new = match args.some("key") {
        Some(new) if crate::vault::refers(&new) => Some(new),
        Some(new) => Some(key(&new)?),
        None => kept,
    };
    let Some(key) = new else {
        return fail("The key is needed too");
    };
    Ok(Sender {
        id: args.need("id")?.to_owned(),
        team: args.need("team")?.to_owned(),
        key,
        address,
        titles: args.on("titles"),
    })
}

impl Hub {
    pub(super) fn push_page(&self) -> Result<Page, Error> {
        let (now, phones) = (self.sender(), self.push_phones()?);
        let names = self.world().db.devices()?;
        let row = if now.is_some() {
            let row = Row::new(Glyph::Phone, "Your phones are told at once");
            let row = match self.push_trouble() {
                Some(why) => row.about(why).tag("Not working", Tone::Bad),
                None => row.tag("On", Tone::Good),
            };
            row.act(Action::new("Send a test", "push.test"))
                .act(form(now.as_ref()))
                .act(sure("Remove", "push.forget", "Forget the key and send no more?"))
        } else {
            Row::new(Glyph::Key, "Not set up")
                .about("It needs a key from Apple, from developer.apple.com, or a server that has one")
                .act(form(None).tone(Tone::Good))
        };
        let mut blocks: Vec<Block> = vec![row.into(), section("Phones", "")];
        for (id, phone) in &phones {
            let name = names.iter().find(|d| d.id == *id).map_or("Phone", |d| d.name.as_str());
            blocks.push(Row::new(Glyph::Phone, name).about(phone.hears()).into());
        }
        if phones.is_empty() {
            blocks.push(empty(NONE));
        }
        if let Some(s) = &now {
            let to = if s.address.is_empty() { "Apple" } else { &s.address };
            blocks.extend(details(vec![long("Sent through", to), long("Key", &s.id)]));
        }
        Ok(Page {
            title: "Phone notifications".into(),
            about: ABOUT.into(),
            blocks,
            ..Page::default()
        })
    }

    pub(super) fn push_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "save" => self.set_sender(Some(&sender(args, self.sender())?))?,
            "forget" => {
                self.set_sender(None)?;
                return Ok(done("Removed"));
            }
            "test" if self.push_phones()?.is_empty() => return Ok(done(NONE)),
            "test" => {
                return Ok(done(match self.push_test()? {
                    0 => "No phone took it".to_owned(),
                    1 => "Sent to 1 phone".to_owned(),
                    n => format!("Sent to {n} phones"),
                }));
            }
            _ => return unknown(),
        }
        Ok(done("Saved"))
    }
}
