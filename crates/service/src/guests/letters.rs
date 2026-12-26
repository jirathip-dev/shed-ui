use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::json;
use shed_ui_core::{Outcome, Reply, fmt};

use crate::auth::new_id;
use crate::db::Held;
use crate::hub::Hub;
use crate::{Error, fail, now};

/// The most bytes of files that one message brings.
pub const TOTAL: usize = 10 << 20;
const WAITING: usize = 20 << 20;
const FILES: usize = 4;
const LETTERS: usize = 10;
const WORDS: usize = 20_000;

/// A file of a guest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Enclosed {
    pub upload: String,
    pub size: u64,
}

impl Enclosed {
    pub fn name(&self) -> &str {
        fmt::upload_name(&self.upload)
    }
}

/// What a guest wrote, before the person sends it to the agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Letter {
    pub id: String,
    pub at: u64,
    pub text: String,
    pub files: Vec<Enclosed>,
}

impl Letter {
    /// The message with the names of its files.
    pub fn whole(&self) -> String {
        let named = |f: &Enclosed| format!("{} ({})", f.name(), fmt::size(f.size));
        let files: Vec<String> = self.files.iter().map(named).collect();
        let files = files.join(", ");
        match (self.text.is_empty(), files.is_empty()) {
            (_, true) => self.text.clone(),
            (true, false) => format!("Files: {files}"),
            (false, false) => format!("{}\n\nFiles: {files}", self.text),
        }
    }
}

fn weight(letter: &Letter) -> usize {
    let sizes = letter
        .files
        .iter()
        .map(|f| usize::try_from(f.size).unwrap_or(usize::MAX));
    sizes.fold(0, usize::saturating_add)
}

fn check(text: &str, files: &[(String, &[u8])]) -> Result<(), Error> {
    if text.is_empty() && files.is_empty() {
        return fail("Write a message first");
    }
    if text.chars().count() > WORDS {
        return fail("That message is too long");
    }
    if files.len() > FILES || files.iter().map(|f| f.1.len()).sum::<usize>() > TOTAL {
        return fail("Send up to 4 files with 10 MB together");
    }
    Ok(())
}

impl Hub {
    pub(super) fn receive(&self, share: &str, text: &str, files: &[(String, &[u8])]) -> Result<(), Error> {
        let text = text.trim();
        check(text, files)?;
        let mut letter = Letter {
            id: new_id()?,
            at: now(),
            text: text.to_owned(),
            files: Vec::new(),
        };
        for (name, bytes) in files {
            letter.files.push(Enclosed {
                upload: self.keep_upload(name, bytes)?,
                size: u64::try_from(bytes.len()).unwrap_or(u64::MAX),
            });
        }
        let kept = self.with_share(share, |share| {
            let held: usize = share.letters.iter().map(weight).sum();
            if share.letters.len() >= LETTERS || held + weight(&letter) > WAITING {
                return fail("Wait until your other messages were read");
            }
            share.letters.push(letter.clone());
            Ok(share.thread.clone())
        });
        let thread = kept.inspect_err(|_| self.drop_letter(&letter))?;
        self.count_letters(&thread)?;
        self.edit(&thread, |r| {
            (r.thread.unread, r.thread.settled, r.thread.snoozed) = (true, false, None);
            r.thread.rise(crate::moment());
        })?;
        self.tell_of("thread.guest_request", &thread, &[("request", json!(letter.id))]);
        self.offer_letter(&thread, &letter)
    }

    pub(super) fn tell_end(&self, thread: &str, letter: &str, outcome: &str) {
        let more = [("request", json!(letter)), ("outcome", json!(outcome))];
        self.tell_of("thread.guest_request_resolved", thread, &more);
    }

    /// Put the messages that waited before the service stopped in front of the person again.
    pub fn offer_letters(&self) {
        for share in self.shares() {
            for letter in &share.letters {
                self.offer_letter(&share.thread, letter).ok();
            }
        }
    }

    pub(super) fn drop_letter(&self, letter: &Letter) {
        letter.files.iter().for_each(|f| self.drop_upload(&f.upload));
    }

    fn take_letter(&self, thread: &str, id: &str) -> Result<Letter, Error> {
        let taken = self.with_shares(|all| {
            let share = all.iter_mut().find(|s| s.thread == thread);
            let at = share.and_then(|s| Some((s.letters.iter().position(|l| l.id == id)?, s)));
            at.map_or_else(
                || fail("That message no longer waits"),
                |(at, share)| Ok(share.letters.remove(at)),
            )
        })?;
        self.settle_offer(thread, id)?;
        self.count_letters(thread)?;
        Ok(taken)
    }

    fn give_back(&self, thread: &str, letter: Letter) -> Result<(), Error> {
        self.offer_letter(thread, &letter)?;
        self.with_shares(|all| {
            if let Some(share) = all.iter_mut().find(|s| s.thread == thread) {
                share.letters.insert(0, letter);
            }
            Ok(())
        })?;
        self.count_letters(thread)
    }

    /// Send or dismiss what a guest wrote; none when `id` is no message of a guest.
    pub fn answer_letter(self: &Arc<Self>, thread: &str, id: &str, choice: &str) -> Result<Option<Reply>, Error> {
        let known = |s: &super::Share| s.thread == thread && s.letters.iter().any(|l| l.id == id);
        if !self.shares().iter().any(known) {
            return Ok(None);
        }
        match choice {
            "look" => {
                let outcome = Outcome {
                    place: Some(format!("guest/{thread}")),
                    ..Outcome::default()
                };
                return Ok(Some(Reply::Outcome { outcome }));
            }
            "send" => {
                let letter = self.take_letter(thread, id)?;
                let files = letter.files.iter().map(|f| f.upload.clone()).collect();
                let prompt = Held::new(letter.text.clone(), files);
                if let Err(why) = self.send_call(thread, prompt, false) {
                    self.give_back(thread, letter)?;
                    return Err(why);
                }
                self.tell_end(thread, id, "sent");
            }
            "dismiss" => {
                self.drop_letter(&self.take_letter(thread, id)?);
                self.tell_end(thread, id, "dismissed");
            }
            _ => return fail("Send it or dismiss it"),
        }
        Ok(Some(Reply::Done))
    }
}
