use std::sync::Arc;

use serde_json::Value;
use shed_ui_core::{Action, Block, Glyph, Input, Outcome, Project, Row, Tone};
use shed_ui_forge::{Can, Forge, Merge, Move, Said, Ways, many, text, yes};

use super::{Args, Doors, done, edits, line, text as area, unknown};
use crate::hub::Hub;
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[],
    acts: &[("pull", Hub::pull_act)],
};

const BARE: &str = "bare-merge";
const MOVED: &str = "New commits were pushed since you opened it. Load them, look at them, then do this again";

fn act(name: &str, verb: &str, at: &(Project, u64)) -> Action {
    Action::new(name, format!("pull.{verb}"))
        .arg("project", &at.0.id)
        .arg("number", at.1.to_string())
}

fn choices(of: Ways) -> impl Iterator<Item = (String, String)> {
    of.iter().map(|(id, name)| ((*id).to_owned(), (*name).to_owned()))
}

fn merge(at: &(Project, u64), pull: &Value, forge: &dyn Forge, head: &str) -> Action {
    let action = act("Merge", "merge", at).arg("head", head).tone(Tone::Good);
    if forge.ways().is_empty() {
        let base = text(pull, "/baseRefName");
        return if base == "main" {
            action.input(super::switch("guarded", "Yes, merge into main", false))
        } else {
            action.confirm(format!("Merge this into {base}?"))
        };
    }
    let mut action = action.input(Input::choice("how", "How", choices(forge.ways())));
    if forge.can().contains(&Can::Drop) {
        action = action.input(super::switch("delete", "Delete the branch afterwards", true));
    }
    if forge.can().contains(&Can::Wait) {
        return action.input(super::switch("auto", "Wait for the checks to pass", false));
    }
    action
}

fn open_actions(at: &(Project, u64), pull: &Value, forge: &dyn Forge, (notes, head): (usize, &str)) -> Vec<Action> {
    let can = |what| forge.can().contains(&what);
    let mut out = Vec::new();
    if forge.verdicts().len() > 1 || notes > 0 {
        let name = match notes {
            0 => "Review".to_owned(),
            1 => "Send review (1 note)".to_owned(),
            n => format!("Send review ({n} notes)"),
        };
        out.push(
            act(&name, "review", at)
                .arg("head", head)
                .input(Input::choice("how", "Verdict", choices(forge.verdicts())))
                .input(area("text", "Comment")),
        );
    }
    if yes(pull, "/isDraft") {
        out.extend(can(Can::Ready).then(|| act("Mark ready", "ready", at)));
    } else {
        out.push(merge(at, pull, forge, head));
    }
    if can(Can::Ask) {
        out.push(
            act("Reviewers", "ask", at)
                .input(line("names", "Who should review it, with commas between").value(asked(pull).join(", "))),
        );
    }
    if can(Can::Allow) && yes(pull, "/isCrossRepository") {
        out.push(act("Let workflows run", "allow", at).confirm(
            "Run the workflows on a change from somebody else's copy? They run code from it. Read the change first.",
        ));
    }
    out.extend(can(Can::Update).then(|| act("Update branch", "update", at)));
    if can(Can::Close) {
        out.push(
            act("Close", "close", at)
                .confirm("Close this pull request without merging it?")
                .tone(Tone::Bad),
        );
    }
    out
}

/// What a person can do to a pull request here, when they have `notes` to send and know its commits up to `head`.
pub fn actions(at: &(Project, u64), pull: &Value, forge: &dyn Forge, (notes, head): (usize, &str)) -> Vec<Action> {
    let ask = area("text", "What should the agent do?").value("Look at this pull request and address what is open.");
    let mut out = vec![act("Start a thread", "thread", at).input(ask)];
    match text(pull, "/state").as_str() {
        "OPEN" => out.extend(open_actions(at, pull, forge, (notes, head))),
        "MERGED" if forge.can().contains(&Can::Revert) => {
            out.push(act("Revert", "revert", at).confirm("Open a pull request that takes this one back?"));
        }
        "CLOSED" if forge.can().contains(&Can::Reopen) => out.push(act("Reopen", "reopen", at)),
        _ => {}
    }
    out.push(edits::action(act("Edit", "edit", at), pull));
    out.push(act("Comment", "comment", at).input(area("text", "Comment")));
    out.push(Action::new(format!("Open on {}", forge.name()), "pull.link").arg("link", text(pull, "/url")));
    out
}

/// The people a pull request still waits for.
pub fn asked(pull: &Value) -> Vec<String> {
    let names = many(pull, "/reviewRequests").iter().map(|r| text(r, "/login"));
    names.filter(|n| !n.is_empty()).collect()
}

/// Says that a pull request got new commits after `known`, the newest one the person saw.
pub fn moved(pull: &Value, known: &str, at: (&str, u64)) -> Option<Block> {
    if known == text(pull, "/headRefOid") {
        return None;
    }
    let all = many(pull, "/commits");
    let seen = all.iter().position(|c| text(c, "/oid") == known);
    let title = match seen.map(|n| all.len().saturating_sub(n + 1)) {
        Some(1) => "A new commit was pushed while you had this open".to_owned(),
        Some(n @ 2..) => format!("{n} new commits were pushed while you had this open"),
        _ => "Its commits were replaced while you had this open".to_owned(),
    };
    let load = Action::new("Load new commits", "review.look")
        .arg("project", at.0)
        .arg("number", at.1.to_string());
    let row = Row::new(Glyph::Alert, title).about("Merging and sending a review wait until you have loaded them");
    Some(row.tone(Tone::Warn).act(load).into())
}

fn edit(forge: &dyn Forge, number: u64, args: &Args) -> Result<Outcome, Error> {
    let (title, body) = edits::words(args, &forge.pull(number)?)?;
    forge.change(number, Move::Edit(edits::said(&title, body.as_ref())))?;
    Ok(done("Saved"))
}

fn ask(forge: &dyn Forge, number: u64, args: &Args) -> Result<Outcome, Error> {
    let wanted: Vec<String> = args
        .get("names")
        .split(',')
        .map(|n| n.trim().trim_start_matches('@').to_owned())
        .filter(|n| !n.is_empty())
        .collect();
    ask_for(forge, number, &wanted)?;
    Ok(done("Saved"))
}

/// Make `wanted` the people a pull request waits for.
pub fn ask_for(forge: &dyn Forge, number: u64, wanted: &[String]) -> Result<(), Error> {
    let now = asked(&forge.pull(number)?);
    let not_in = |all: &[String], name: &String| !all.iter().any(|n| n.eq_ignore_ascii_case(name));
    let add: Vec<String> = wanted.iter().filter(|n| not_in(&now, n)).cloned().collect();
    let drop: Vec<String> = now.iter().filter(|n| not_in(wanted, n)).cloned().collect();
    Ok(forge.change(number, Move::Ask { add: &add, drop: &drop })?)
}

/// Refuse to act on commits nobody looked at.
pub fn still(forge: &dyn Forge, number: u64, known: &str) -> Result<(), Error> {
    if known.is_empty() || text(&forge.pull(number)?, "/headRefOid") == known {
        return Ok(());
    }
    fail(MOVED)
}

impl Hub {
    pub(super) fn merges_bare(&self) -> bool {
        self.world().db.get(BARE).ok().flatten().unwrap_or(false)
    }

    /// What the commits of merges say, as the person chose it.
    pub fn merges_say(&self) -> Said {
        if self.merges_bare() { Said::Bare } else { Said::Whole }
    }

    pub(super) fn set_merges_bare(&self, on: bool) -> Result<(), Error> {
        self.world().db.set(BARE, &on)
    }

    fn revert(&self, forge: &dyn Forge, number: u64) -> Result<Outcome, Error> {
        let link = forge.revert(number)?;
        let place = self.place_of(&link);
        Ok(Outcome {
            link: place.is_none().then_some(link),
            place,
            ..done("Opened")
        })
    }

    pub(super) fn pull_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        if verb == "link" {
            return Ok(Outcome {
                link: args.some("link"),
                ..Outcome::default()
            });
        }
        let (project, dir) = self.at_project(args.need("project")?)?;
        let number = args.number("number")?;
        let forge = self.forge_at(&dir)?;
        if matches!(verb, "merge" | "review") {
            still(forge.as_ref(), number, args.get("head"))?;
        }
        let mut notes = Vec::new();
        let step = match verb {
            "thread" => return self.pull_thread(&project, forge.as_ref(), number, args.need("text")?),
            "edit" => return edit(forge.as_ref(), number, args),
            "ask" => return ask(forge.as_ref(), number, args),
            "revert" => return self.revert(forge.as_ref(), number),
            "comment" => Move::Comment(args.need("text")?),
            "review" => {
                let how = args.get("how");
                notes = self.notes(&project.id, number, &forge.diff(number)?)?;
                still(forge.as_ref(), number, args.get("head"))?;
                if how == "request-changes" || how != "approve" && notes.is_empty() {
                    args.need("text")?;
                }
                Move::Review {
                    how,
                    text: args.get("text"),
                    notes: &notes,
                    head: args.some("head").is_some().then(|| args.get("head")),
                }
            }
            "merge" => Move::Merge(Merge {
                how: args.some("how").map_or("squash", |_| args.get("how")),
                delete: args.on("delete"),
                auto: args.on("auto"),
                guarded: args.on("guarded"),
                head: args.some("head").is_some().then(|| args.get("head")),
                said: self.merges_say(),
            }),
            "allow" => Move::Allow,
            "ready" => Move::Ready,
            "update" => Move::Update,
            "close" => Move::Close,
            "reopen" => Move::Reopen,
            _ => return unknown(),
        };
        forge.change(number, step)?;
        if verb == "review" {
            self.change_review(&project.id, number, |r| r.drafts.retain(|d| !notes.contains(&d.note)))?;
        }
        Ok(done("Done"))
    }
}
