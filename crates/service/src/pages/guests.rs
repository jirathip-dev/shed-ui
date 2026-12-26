use std::path::Path;

use shed_ui_core::{Action, Block, Glyph, Outcome, Page, Row, Tone, fmt};

use super::{Args, Doors, done, empty, halves, joined, line, section, sure, switch, unknown};
use crate::guests::{Letter, Share};
use crate::hub::Hub;
use crate::{Error, fail, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[
        ("guests", |hub, _| Ok(hub.guests_page())),
        ("guest", |hub, rest| hub.guest_page(rest)),
    ],
    acts: &[("guest", Hub::guest_act)],
};

const SEEN: usize = 20_000;

fn stands(share: &Share) -> (&'static str, Tone) {
    if share.opened() {
        ("Opened", Tone::Good)
    } else {
        ("Not opened yet", Tone::Info)
    }
}

fn left(share: &Share) -> String {
    format!("{} left", fmt::duration(share.until().saturating_sub(now())))
}

fn letter_rows(thread: &str, letter: &Letter) -> Vec<Block> {
    let act = |name: &str, choice: &str| {
        Action::new(name, "guest.answer")
            .arg("thread", thread)
            .arg("letter", &letter.id)
            .arg("choice", choice)
    };
    let head = Row::new(Glyph::Person, fmt::since(now(), letter.at))
        .act(act("Dismiss", "dismiss"))
        .act(act("Send", "send").tone(Tone::Good));
    let mut out = vec![head.into()];
    if !letter.text.is_empty() {
        out.push(Block::Code {
            text: letter.text.clone(),
        });
    }
    out.extend(letter.files.iter().enumerate().map(|(i, file)| {
        Row::new(Glyph::Archive, file.name())
            .about(fmt::size(file.size))
            .to(format!("guest/{thread}/{}/{i}", letter.id))
            .into()
    }));
    out
}

fn read(path: &Path) -> Result<Block, Error> {
    let text = path.to_string_lossy();
    if fmt::is_picture(&text) && !text.to_lowercase().ends_with(".svg") {
        return Ok(Block::Markdown {
            text: format!("![](<{text}>)"),
        });
    }
    let bytes = std::fs::read(path)?;
    Ok(String::from_utf8(bytes).map_or_else(
        |_| empty("This file holds no text"),
        |text| Block::Code {
            text: text.chars().take(SEEN).collect(),
        },
    ))
}

impl Hub {
    pub(super) fn guests_page(&self) -> Page {
        let welcome = self.welcome();
        let set = Action::new("Change", "guest.set")
            .input(switch("on", "Threads can be shared with a guest", welcome.on))
            .input(
                line("address", "Address of this computer for guests")
                    .hint("https://computer.example.com")
                    .value(&welcome.address),
            );
        let (state, tone) = if welcome.on {
            ("On", Tone::Good)
        } else {
            ("Off", Tone::Plain)
        };
        let address = if welcome.address.is_empty() {
            "Links work on this computer only, until you name an address that guests reach".to_owned()
        } else {
            welcome.address
        };
        let mut blocks = vec![
            Row::new(Glyph::Person, "Guest links")
                .about(address)
                .tag(state, tone)
                .act(set)
                .into(),
            section("Shared now", ""),
        ];
        let shares = self.shares();
        let row = |share: &Share| {
            let world = self.world();
            let title = world.thread(&share.thread).map_or_default(|t| t.title.clone());
            let (state, tone) = stands(share);
            let waits = match share.letters.len() {
                0 => String::new(),
                1 => "1 message waits".into(),
                n => format!("{n} messages wait"),
            };
            Row::new(Glyph::Chat, title)
                .about(joined([left(share), waits]))
                .tag(state, tone)
                .to(format!("guest/{}", share.thread))
                .into()
        };
        blocks.extend(shares.iter().map(row));
        if shares.is_empty() {
            blocks.push(empty("No thread is shared"));
        }
        Page {
            title: "Guests".into(),
            about: "Let somebody read one thread in a browser, without an account. What they write reaches the agent \
                    only after you send it."
                .into(),
            blocks,
            refresh: 10,
            ..Page::default()
        }
    }

    pub(super) fn guest_page(&self, rest: &str) -> Result<Page, Error> {
        let (thread, file) = halves(rest);
        if !file.is_empty() {
            return self.enclosed_page(thread, file);
        }
        let title = self.world().thread(thread)?.title.clone();
        let mut page = Page {
            title: "Share with a guest".into(),
            about: format!(
                "Whoever opens the link reads “{title}” with everything the agent said and ran, for 24 hours."
            ),
            back: Some("guests".into()),
            refresh: 5,
            ..Page::default()
        };
        if !self.welcome().on {
            page.blocks
                .push(empty("Guest links are off. Turn them on under Guests"));
            return Ok(page);
        }
        let make = |name: &str| Action::new(name, "guest.share").arg("thread", thread);
        let shares = self.shares();
        let Some(share) = shares.iter().find(|s| s.thread == thread) else {
            page.actions.push(make("Make a link"));
            page.blocks.push(empty("This thread is not shared"));
            return Ok(page);
        };
        let (state, tone) = stands(share);
        page.actions = vec![
            make("New link").confirm("Make a new link? The old one stops working."),
            sure("Stop sharing", "guest.end", "Let the guest out?").arg("thread", thread),
        ];
        page.blocks.push(
            Row::new(Glyph::Person, "Guest")
                .about(left(share))
                .tag(state, tone)
                .into(),
        );
        if let Some(text) = self.guest_link(share) {
            page.blocks.push(section(
                "Link",
                "Give it to one person. It works in the first browser that opens it",
            ));
            page.blocks.push(Block::Code { text });
        }
        if !share.letters.is_empty() {
            page.blocks.push(section(
                "Messages",
                "Send one to the agent as your own message, or dismiss it",
            ));
        }
        let letters = share.letters.iter().flat_map(|l| letter_rows(thread, l));
        page.blocks.extend(letters);
        Ok(page)
    }

    fn enclosed_page(&self, thread: &str, at: &str) -> Result<Page, Error> {
        let (letter, at) = halves(at);
        let shares = self.shares();
        let share = shares.iter().find(|s| s.thread == thread);
        let letter = share.and_then(|s| s.letters.iter().find(|l| l.id == letter));
        let file = at.parse().ok().and_then(|at: usize| letter?.files.get(at));
        let Some(file) = file else {
            return fail("That message no longer waits");
        };
        Ok(Page {
            title: file.name().to_owned(),
            about: fmt::size(file.size),
            back: Some(format!("guest/{thread}")),
            blocks: vec![read(&self.upload_path(&file.upload)?)?],
            ..Page::default()
        })
    }

    pub(super) fn guest_act(self: &std::sync::Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "set" => {
                self.set_welcome(args.on("on"), args.get("address"))?;
                Ok(done("Saved"))
            }
            "share" => {
                self.share(args.need("thread")?)?;
                Ok(Outcome::default())
            }
            "end" => {
                self.end_share(args.need("thread")?)?;
                Ok(done("The link no longer works"))
            }
            "answer" => {
                let choice = args.need("choice")?;
                match self.answer_letter(args.need("thread")?, args.need("letter")?, choice)? {
                    Some(_) if choice == "send" => Ok(done("Sent")),
                    Some(_) => Ok(done("Dismissed")),
                    None => fail("That message no longer waits"),
                }
            }
            _ => unknown(),
        }
    }
}
