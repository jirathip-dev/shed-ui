use shed_ui_core::{Action, Block, Glyph, Input, InputKind, Outcome, Page, Row, Tone};

use super::{Args, Doors, done, empty, go, line, section, sure, unknown};
use crate::hub::Hub;
use crate::pen::{PENS, Pen};
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[(PLACE, |hub, _| Ok(hub.pens_page()))],
    acts: &[("pen", |hub, verb, args| hub.pen_act(verb, args))],
};

pub const PLACE: &str = "writing";

fn form(now: Option<&Pen>) -> Action {
    let kinds = PENS.map(|(id, name, _)| (id.to_owned(), name.to_owned()));
    let shown = now.cloned().unwrap_or_default();
    let at = now.map_or("anthropic", |p| p.kind.as_str());
    let address = if at == "own" { shown.address } else { String::new() };
    Action::new(if now.is_some() { "Change" } else { "Use an API key" }, "pen.save")
        .input(Input::choice("kind", "Service", kinds).value(at))
        .input(
            Input::new("key", "API key", InputKind::Secret)
                .hint("Or op://vault/item/field. Empty keeps the one saved here"),
        )
        .input(
            line("address", "Address, for your own server")
                .hint("http://127.0.0.1:11434/v1")
                .value(address),
        )
}

fn chosen(args: &Args, old: Option<Pen>) -> Result<Pen, Error> {
    let kind = args.need("kind")?;
    let Some((_, _, address)) = PENS.into_iter().find(|(id, ..)| *id == kind) else {
        return fail("The service does not know that kind of writer");
    };
    let own = address.is_empty();
    let address = if own { args.need("address")? } else { address };
    let old = old
        .filter(|o| o.kind == kind && o.address == address)
        .unwrap_or_default();
    let pen = Pen {
        kind: kind.to_owned(),
        address: address.to_owned(),
        key: args.some("key").unwrap_or(old.key),
        model: old.model,
    };
    if pen.key.is_empty() && !own {
        return fail("This service needs an API key");
    }
    pen.check()?;
    Ok(pen)
}

impl Hub {
    pub(super) fn pen_row(&self) -> Row {
        match self.pen() {
            Some(pen) if pen.model.is_empty() => Row::new(Glyph::Key, pen.name())
                .about("Choose a model. Until then the agent writes")
                .tone(Tone::Warn),
            Some(pen) => Row::new(Glyph::Key, pen.name())
                .about(format!("{} writes in place of the agent", pen.model))
                .tone(Tone::Good),
            None => Row::new(Glyph::Key, "Write with an API key instead")
                .about("Much faster than an agent, and does not use its account"),
        }
        .to(PLACE)
    }

    pub(super) fn pens_page(&self) -> Page {
        let pen = self.pen();
        let mut blocks: Vec<Block> = Vec::new();
        if let Some(pen) = &pen {
            let mut row = self.pen_row().act(form(Some(pen)));
            row.place = None;
            if !pen.model.is_empty() {
                row = row.act(Action::new("Test", "pen.test"));
            }
            blocks.push(
                row.act(sure("Remove", "pen.forget", "Forget this service and its key?"))
                    .into(),
            );
            blocks.push(section("Models", "A small and quick one is enough"));
            match self.open_pen(pen.clone()).and_then(|p| p.models()) {
                Ok(all) => blocks.extend(all.iter().map(|id| {
                    let row = Row::new(Glyph::Agent, id);
                    if *id == pen.model {
                        row.tag("In use", Tone::Good).into()
                    } else {
                        row.act(Action::new("Use", "pen.model").arg("id", id)).into()
                    }
                })),
                Err(e) => blocks.push(empty(e.0)),
            }
        } else {
            blocks.push(empty("The agent new threads use writes them"));
        }
        let mut actions = vec![Action::new("Another model", "pen.model").input(line("id", "Model id"))];
        if pen.is_none() {
            actions = vec![form(None)];
        }
        Page {
            title: "Who writes".into(),
            about: "Titles, commit messages, corrections of dictation and suggestions, with a model behind your own \
                    API key. Review guides still need an agent."
                .into(),
            back: Some("writer".into()),
            actions,
            blocks,
            ..Page::default()
        }
    }

    pub(super) fn pen_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "save" => {
                self.set_pen(Some(&chosen(args, self.pen())?))?;
                Ok(go(PLACE))
            }
            "model" => {
                let Some(pen) = self.pen() else { return unknown() };
                let model = args.need("id")?.to_owned();
                self.set_pen(Some(&Pen { model, ..pen }))?;
                Ok(done("Saved"))
            }
            "test" => {
                let Some(pen) = self.pen() else { return unknown() };
                let said = self.open_pen(pen)?.write("Answer with the one word: ready")?;
                Ok(done(format!("It said: {}", crate::writer::cut(said.trim(), 80))))
            }
            "forget" => {
                self.set_pen(None)?;
                Ok(done("Removed. The agent writes again"))
            }
            _ => unknown(),
        }
    }
}
