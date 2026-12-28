use shed_ui_core::{Action, Block, Glyph, Input, InputKind, Outcome, Page, Row, Tone, fmt};

use super::{Args, Doors, details, done, empty, line, long, section, sure, switch, text, unknown};
use crate::hooks::{End, Hook, check};
use crate::hub::Hub;
use crate::outside::Level;
use crate::schedule::Schedule;
use crate::{Error, fail, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[],
    acts: &[("hooks", |hub, verb, args| hub.hooks_act(verb, args))],
};

const SIGNATURE: &str = "x-hub-signature-256";
const WINDOW: u64 = 120;

pub fn inputs(task: Option<&Schedule>) -> Vec<Input> {
    let hook = task.and_then(|t| t.hook.clone()).unwrap_or_default();
    let header = Some(hook.header).filter(|h| !h.is_empty());
    let window = Some(hook.window).filter(|w| *w > 0).unwrap_or(WINDOW);
    let late = Some(hook.late).filter(|l| *l > 0);
    let secret = if hook.secret.is_some() {
        "Leave empty to keep it"
    } else {
        "The same one as at the sender"
    };
    let inputs = [
        text("filters", "Only when")
            .hint("One condition a line, such as body.action = opened, reopened")
            .value(hook.filters),
        line("once", "Counts once for each")
            .hint("{{headers.x-github-delivery}}")
            .value(hook.once),
        line("merge", "Gather events for each")
            .hint("{{body.pull_request.number}}")
            .value(hook.merge),
        line("window", "Gather for, in seconds").value(window.to_string()),
        line("late", "Skip held calls older than, in minutes")
            .hint("Empty for any")
            .value(late.map_or_default(|l| l.to_string())),
        switch("signed", "Calls are signed", hook.secret.is_some()),
        Input::new("secret", "Secret", InputKind::Secret)
            .hint(secret)
            .only("signed", &["true"]),
        line("header", "Header with the signature")
            .value(header.unwrap_or_else(|| SIGNATURE.into()))
            .only("signed", &["true"]),
    ];
    inputs.into_iter().map(|i| i.only("when", &["hook"])).collect()
}

/// The hook a form describes, with the address and secret it had.
pub fn read(args: &Args, old: Option<Hook>) -> Result<Hook, Error> {
    let old = old.unwrap_or_default();
    check(args.get("filters"))?;
    let window = args.some("window").map_or(Ok(WINDOW), |_| args.number("window"))?;
    if !(10..=3_600).contains(&window) {
        return fail("Gather for 10 to 3600 seconds");
    }
    let late = args.some("late").map_or(Ok(0), |_| args.number("late"))?;
    let secret = match (args.on("signed"), args.some("secret")) {
        (false, _) => None,
        (true, given) => Some(
            given
                .or(old.secret)
                .ok_or_else(|| Error("Fill in the secret first".into()))?,
        ),
    };
    let key = Some(old.key).filter(|k| !k.is_empty());
    Ok(Hook {
        key: key.map_or_else(crate::auth::new_token, Ok)?,
        secret,
        header: args.some("header").unwrap_or_else(|| SIGNATURE.into()),
        filters: args.get("filters").to_owned(),
        once: args.get("once").to_owned(),
        merge: args.get("merge").to_owned(),
        window,
        late,
    })
}

const fn ended(end: End) -> (&'static str, Tone) {
    match end {
        End::Started => ("Started", Tone::Good),
        End::Failed => ("Failed", Tone::Bad),
        End::Waiting => ("Gathered", Tone::Info),
        End::Filtered => ("Left out", Tone::Plain),
        End::Repeated => ("Repeated", Tone::Plain),
        End::Late => ("Too late", Tone::Plain),
    }
}

impl Hub {
    pub(super) fn hook_blocks(&self, task: &Schedule) -> Vec<Block> {
        let Some(hook) = task.hook.as_ref() else {
            return Vec::new();
        };
        let port = self.config.port.unwrap_or_default();
        let signed = if hook.secret.is_some() {
            "Calls must be signed"
        } else {
            "Whoever knows it can start the task"
        };
        let calls = Row::new(Glyph::Flow, "Calls")
            .about("What arrived and what came of it")
            .to(format!("schedule/{}/calls", task.id));
        let mut more = vec![
            long("Address to call", format!("{signed}. Send a POST to it")),
            Block::Code {
                text: format!("http://127.0.0.1:{port}/hook/{}", hook.key),
            },
        ];
        more.extend(self.held_blocks(&hook.key));
        std::iter::once(calls.into()).chain(details(more)).collect()
    }

    pub(super) fn held_blocks(&self, key: &str) -> Vec<Block> {
        if let Some(holder) = self.holder() {
            let about = "It keeps calls for up to a day while this computer is off";
            let stop = "Stop taking calls there? Its addresses stop working.";
            let row = Row::new(Glyph::Machine, format!("Held by {}", holder.name))
                .about(holder.trouble.clone().unwrap_or_else(|| about.into()))
                .tone(if holder.trouble.is_some() {
                    Tone::Bad
                } else {
                    Tone::Good
                })
                .act(sure("Stop", "hooks.release", stop));
            return vec![Block::Code { text: holder.at(key) }, row.into()];
        }
        let fits = self.computers().into_iter().filter(|c| c.level > Level::Read);
        let fits: Vec<(String, String)> = fits.map(|c| (c.id, c.name)).collect();
        let row = Row::new(Glyph::Machine, "Calls while this computer is off are lost");
        let row = if fits.is_empty() {
            row.about("A linked computer that stays on can keep them")
                .to("machines")
        } else {
            let at = line("address", "Where others reach it").hint("Empty for the address this computer uses");
            let hold = Action::new("Have them held…", "hooks.hold")
                .input(Input::choice("computer", "Computer that stays on", fits))
                .input(at);
            row.about("Every web hook here then gets an address there too")
                .act(hold)
        };
        vec![row.into()]
    }

    pub(super) fn hooks_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "hold" => {
                let new = self.hold_hooks(args.need("computer")?, args.some("address").as_deref())?;
                Ok(done(format!("{} keeps calls for this computer now", new.name)))
            }
            "release" => Ok(done(if self.release_hooks()? {
                "Calls only arrive while this computer is on"
            } else {
                "Stopped here. The other computer did not answer and still keeps calls for a day"
            })),
            _ => unknown(),
        }
    }

    pub(super) fn hook_action(task: &Schedule) -> Action {
        sure(
            "New address",
            "schedule.rotate",
            "Make a new address? The old one stops working.",
        )
        .arg("id", &task.id)
    }

    pub(super) fn rotate(&self, id: &str) -> Result<Outcome, Error> {
        let key = crate::auth::new_token()?;
        self.with_schedules(|all| {
            let hook = all.iter_mut().find(|t| t.id == id).and_then(|t| t.hook.as_mut());
            hook.map_or_else(
                || fail("That task is gone"),
                |h| {
                    h.key = key;
                    Ok(done("The old address no longer works"))
                },
            )
        })
    }

    pub(super) fn calls_page(&self, id: &str, call: &str) -> Result<Page, Error> {
        let all = self.hook_log(id).deliveries;
        if call.is_empty() {
            let row = |d: &crate::hooks::Delivery| {
                let (name, tone) = ended(d.end);
                let row = Row::new(Glyph::Flow, fmt::since(now(), d.at)).tag(name, tone);
                row.to(format!("schedule/{id}/calls/{}", d.id)).into()
            };
            let mut blocks: Vec<Block> = all.iter().map(row).collect();
            if blocks.is_empty() {
                blocks.push(empty("Nothing has called yet"));
            }
            return Ok(Page {
                title: "Calls".into(),
                back: Some(format!("schedule/{id}")),
                blocks,
                refresh: 15,
                ..Page::default()
            });
        }
        let Some(one) = all.into_iter().find(|d| d.id == call) else {
            return fail("That call is no longer kept");
        };
        Ok(Page {
            title: ended(one.end).0.into(),
            about: fmt::since(now(), one.at),
            back: Some(format!("schedule/{id}/calls")),
            blocks: vec![
                section("Prompt", ""),
                Block::Code { text: one.prompt },
                section("What was sent", ""),
                Block::Code { text: one.body },
            ],
            ..Page::default()
        })
    }
}
