use shed_ui_core::{Action, Glyph, Input, InputKind, Outcome, Page, Row, Tone};

use super::{Args, Doors, details, done, line, long, section, sure, switch, text as area, unknown};
use crate::hub::Hub;
use crate::scribe::{SCRIBES, Scribe, spellings};
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[(PLACE, |hub, _| Ok(hub.speech_page()))],
    acts: &[("speech", |hub, verb, args| hub.speech_act(verb, args))],
};

pub const PLACE: &str = "speech";

fn choose(now: Option<&Scribe>) -> Action {
    let kinds = SCRIBES.map(|(id, name, ..)| (id.to_owned(), name.to_owned()));
    let at = now.map_or("openai", |s| s.kind.as_str());
    let shown = now.cloned().unwrap_or_default();
    Action::new(
        if now.is_some() { "Change" } else { "Choose a service" },
        "speech.service",
    )
    .input(Input::choice("kind", "Service", kinds).value(at))
    .input(Input::new("key", "API key", InputKind::Secret).hint("Empty keeps the one saved here"))
    .input(
        line("model", "Model")
            .hint("Empty for the usual one")
            .value(shown.model),
    )
    .input(
        line("address", "Address, for your own server")
            .hint("http://127.0.0.1:8080/v1")
            .value(shown.address),
    )
}

fn chosen(args: &Args, old: Option<Scribe>) -> Result<Scribe, Error> {
    let kind = args.need("kind")?;
    let Some((_, _, address, model)) = SCRIBES.into_iter().find(|(id, ..)| *id == kind) else {
        return fail("The service does not know that kind of speech service");
    };
    let own = address.is_empty();
    let old = old.filter(|o| o.kind == kind);
    let scribe = Scribe {
        kind: kind.to_owned(),
        address: if own { args.need("address")? } else { address }.to_owned(),
        model: args.some("model").unwrap_or_else(|| model.to_owned()),
        key: String::new(),
    };
    let kept = old.filter(|o| o.address == scribe.address).map(|o| o.key);
    let key = args.some("key").or(kept).unwrap_or_default();
    if key.is_empty() && !own {
        return fail("This service needs an API key");
    }
    let scribe = Scribe { key, ..scribe };
    scribe.check()?;
    Ok(scribe)
}

impl Hub {
    pub(super) fn speech_page(&self) -> Page {
        let (writer, scribe) = (self.writer(), self.scribe());
        let words = spellings(&writer.words);
        let known = match words.len() {
            0 => "No names or words yet".to_owned(),
            1 => "1 name or word to spell right".to_owned(),
            n => format!("{n} names and words to spell right"),
        };
        let set = Action::new("Change", "speech.words")
            .input(area("words", "Names and words to spell right, one on each line").value(&writer.words))
            .input(switch(
                "tidy",
                "Let a small model correct what was dictated. This uses your agent's account",
                writer.tidy,
            ));
        let how = if writer.tidy {
            "A small model corrects what was dictated"
        } else {
            "What was dictated stays as it was heard"
        };
        let service = match &scribe {
            Some(s) => {
                let name = SCRIBES.iter().find(|(id, ..)| *id == s.kind);
                let name = name.map_or(s.kind.as_str(), |(_, name, ..)| *name);
                Row::new(Glyph::Key, name)
                    .about(s.model.clone())
                    .tone(Tone::Good)
                    .act(choose(scribe.as_ref()))
                    .act(sure("Remove", "speech.forget", "Forget this service and its key?"))
            }
            None => Row::new(Glyph::Key, "No service")
                .about("Dictation then works on the device you speak to")
                .act(choose(None)),
        };
        let own = scribe.as_ref().filter(|s| s.kind == "own");
        let own = own.map(|s| long("Address of the speech service", &s.address));
        Page {
            title: "Voice".into(),
            about: "What this computer does with dictation, for all your devices.".into(),
            blocks: [
                section(
                    "Words",
                    "Dictation listens for these, and corrections spell them this way",
                ),
                Row::new(Glyph::Chat, known).about(how).act(set).into(),
                section(
                    "Speech service",
                    "A device that writes down with a service sends its recording here, and this computer sends it on. \
                     Neither keeps it",
                ),
                service.into(),
            ]
            .into_iter()
            .chain(details(own.into_iter().collect()))
            .collect(),
            ..Page::default()
        }
    }

    pub(super) fn speech_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "words" => {
                let mut writer = self.writer();
                (writer.tidy, writer.words) = (args.on("tidy"), args.get("words").to_owned());
                self.set_writer(&writer)?;
            }
            "service" => self.set_scribe(Some(&chosen(args, self.scribe())?))?,
            "forget" => {
                self.set_scribe(None)?;
                return Ok(done("Removed"));
            }
            _ => return unknown(),
        }
        Ok(done("Saved"))
    }
}
