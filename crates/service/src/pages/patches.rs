use std::sync::Arc;

use serde_json::Value;
use shed_ui_core::diff::{self, File};
use shed_ui_core::patch::{Patch, Remark};
use shed_ui_core::{Action, Block, Glyph, Input, Outcome, Row, Tone, fmt};
use shed_ui_forge::{Note, number, text, time, yes};

use super::{Args, Doors, done, section, sure, text as area, unknown};
use crate::hub::Hub;
use crate::review::{Draft, Review, print};
use crate::{Error, fail, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[],
    acts: &[("review", Hub::review_act)],
};

const HOW: [(&str, &str); 2] = [("draft", "Add to your review"), ("ask", "Ask an agent")];

fn act(name: &str, verb: &str, at: (&str, u64)) -> Action {
    Action::new(name, format!("review.{verb}"))
        .arg("project", at.0)
        .arg("number", at.1.to_string())
}

fn draft_actions(draft: &Draft, at: (&str, u64)) -> Vec<Action> {
    let edit = act("Edit", "edit", at)
        .arg("id", &draft.id)
        .input(area("text", "Comment").value(&draft.note.text));
    vec![
        edit,
        sure("Remove", "review.drop", "Remove this note?")
            .arg("project", at.0)
            .arg("number", at.1.to_string())
            .arg("id", &draft.id),
    ]
}

fn mine(draft: &Draft, at: (&str, u64)) -> Remark {
    Remark {
        path: draft.note.path.clone(),
        line: draft.note.new.or(draft.note.old).unwrap_or_default(),
        old: draft.note.new.is_none(),
        by: "You".into(),
        side: "Not sent yet".into(),
        text: draft.note.text.clone(),
        draft: true,
        actions: draft_actions(draft, at),
    }
}

fn theirs(remark: &Value, at: (&str, u64)) -> Remark {
    let thread = text(remark, "/thread");
    let reply = act("Reply", "answer", at)
        .arg("to", &thread)
        .input(area("text", "Reply"));
    Remark {
        path: text(remark, "/path"),
        line: u32::try_from(number(remark, "/line")).unwrap_or_default(),
        old: yes(remark, "/old"),
        by: text(remark, "/author/login"),
        side: fmt::ago(now(), time(remark, "/createdAt")),
        text: text(remark, "/body"),
        draft: false,
        actions: (!thread.is_empty()).then_some(reply).into_iter().collect(),
    }
}

fn shown(mark: &Remark, files: &[File]) -> bool {
    let file = files.iter().find(|f| f.path == mark.path);
    file.is_some_and(|f| f.lines.iter().any(|l| mark.is_on(&f.path, l)))
}

fn lost(mark: Remark) -> [Block; 2] {
    let mut row = Row::new(Glyph::Chat, mark.by)
        .about(mark.path)
        .side(mark.side)
        .tag("The line changed since", Tone::Plain);
    row.actions = mark.actions;
    [row.into(), Block::Markdown { text: mark.text }]
}

/// What was said on lines, for the conversation.
pub fn said_on_lines(remarks: &[Value]) -> Vec<(u64, Row, String)> {
    let said = |r: &Value| {
        let at = time(r, "/createdAt");
        let line = match number(r, "/line") {
            0 => String::new(),
            n => format!(":{n}"),
        };
        let row = Row::new(Glyph::Chat, text(r, "/author/login"))
            .about(format!("{}{line}", text(r, "/path")))
            .side(fmt::ago(now(), at));
        (at, row, text(r, "/body"))
    };
    remarks.iter().map(said).collect()
}

fn at_of(args: &Args) -> Result<(&str, u64), Error> {
    Ok((args.need("project")?, args.number("number")?))
}

fn noted(args: &Args) -> Result<Draft, Error> {
    let line = |key: &str| args.some(key).and_then(|n| n.parse().ok());
    let (old, new) = (line("old"), line("new"));
    if old.is_none() && new.is_none() {
        return fail("Pick a line of the change");
    }
    let code = args.0.iter().rfind(|a| a.key == "code").map(|a| a.value.clone());
    Ok(Draft {
        id: crate::auth::new_id()?,
        note: Note {
            path: args.need("path")?.to_owned(),
            was: None,
            old,
            new,
            text: args.need("text")?.to_owned(),
        },
        code: code.unwrap_or_default(),
    })
}

/// A change whose lines take notes, without what was said on them.
pub fn open_patch(change: String, at: (&str, u64)) -> Patch {
    let how = HOW.map(|(id, name)| (id.to_owned(), name.to_owned()));
    let line = act("Add note", "note", at)
        .input(area("text", "About this line"))
        .input(Input::choice("how", "Then", how));
    Patch {
        text: change,
        line: Some(line),
        ..Patch::default()
    }
}

/// The change with all that was said on it, after what no longer fits anywhere.
pub fn patch_blocks(change: String, review: &Review, remarks: &[Value], at: (&str, u64)) -> Vec<Block> {
    let files = diff::parse(&change);
    let drafts = review.drafts.iter().map(|d| (mine(d, at), d.holds(&files)));
    let remarks = remarks.iter().map(|r| (theirs(r, at), true));
    let (marks, off): (Vec<_>, Vec<_>) = remarks
        .chain(drafts)
        .partition(|(mark, holds)| *holds && shown(mark, &files));
    let mut out = Vec::new();
    if !off.is_empty() {
        out.push(section("On lines that changed since", ""));
        out.extend(off.into_iter().flat_map(|(mark, _)| lost(mark)));
        out.push(section("Files", ""));
    }
    let known = files.iter().filter_map(|f| Some((f, review.seen.get(&f.path)?)));
    let (seen, stale): (Vec<_>, Vec<_>) = known.partition(|(f, then)| print(f) == **then);
    let paths = |all: Vec<(&File, &String)>| all.into_iter().map(|(f, _)| f.path.clone()).collect();
    out.push(Block::Diff(Patch {
        marks: marks.into_iter().map(|(mark, _)| mark).collect(),
        seen: paths(seen),
        stale: paths(stale),
        file: Some(act("Viewed", "seen", at)),
        ..open_patch(change, at)
    }));
    out
}

impl Hub {
    pub(super) fn review_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let at = at_of(args)?;
        let (project, dir) = self.at_project(at.0)?;
        let quiet = Ok(Outcome::default());
        match verb {
            "note" => {
                let draft = noted(args)?;
                if args.get("how") == "ask" {
                    let line = draft.note.new.or(draft.note.old).unwrap_or_default();
                    let ask = format!(
                        "This is about `{}:{line}`:\n\n```\n{}\n```\n\n{}",
                        draft.note.path, draft.code, draft.note.text
                    );
                    return self.pull_thread(&project, self.forge_at(&dir)?.as_ref(), at.1, &ask);
                }
                self.add_note(at, draft)?;
                Ok(done("Kept. It is sent with your review"))
            }
            "edit" => {
                let (id, text) = (args.need("id")?, args.need("text")?);
                self.change_review(at.0, at.1, |r| {
                    let found = r.drafts.iter_mut().find(|d| d.id == id);
                    if let Some(d) = found {
                        text.clone_into(&mut d.note.text);
                    }
                })?;
                quiet
            }
            "drop" => {
                let id = args.need("id")?;
                self.change_review(at.0, at.1, |r| r.drafts.retain(|d| d.id != id))?;
                quiet
            }
            "seen" => {
                self.turn_seen(at, args.need("path")?)?;
                quiet
            }
            "look" => {
                self.look_again(at.0, at.1);
                quiet
            }
            "answer" => {
                let forge = self.forge_at(&dir)?;
                forge.answer(at.1, args.need("to")?, args.need("text")?)?;
                Ok(done("Sent"))
            }
            _ => unknown(),
        }
    }

    fn change_of(&self, at: (&str, u64)) -> Result<Vec<File>, Error> {
        let (_, dir) = self.at_project(at.0)?;
        Ok(diff::parse(&self.forge_at(&dir)?.diff(at.1)?))
    }

    fn add_note(&self, at: (&str, u64), mut draft: Draft) -> Result<(), Error> {
        let files = self.change_of(at)?;
        if !draft.holds(&files) {
            return fail("The pull request changed meanwhile. Look at that line again");
        }
        let file = files.iter().find(|f| f.path == draft.note.path);
        let was = file
            .and_then(|f| f.note.as_deref())
            .and_then(|n| n.strip_prefix("Renamed from "));
        draft.note.was = was.map(str::to_owned);
        self.change_review(at.0, at.1, |r| r.drafts.push(draft))
    }

    fn turn_seen(&self, at: (&str, u64), path: &str) -> Result<(), Error> {
        let files = self.change_of(at)?;
        let Some(file) = files.iter().find(|f| f.path == path) else {
            return fail("The pull request does not change that file any more");
        };
        let now = print(file);
        self.change_review(at.0, at.1, |r| {
            if r.seen.get(path) == Some(&now) {
                r.seen.remove(path);
            } else {
                r.seen.insert(path.to_owned(), now);
            }
        })
    }
}
