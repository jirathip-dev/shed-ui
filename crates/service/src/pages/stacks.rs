use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use shed_ui_core::{Action, Block, Glyph, Input, Outcome, Page, Row, Tone};
use shed_ui_forge::{Can, Forge, Merge, Move, rebase, text, yes};

use super::{Args, Doors, done, section, switch};
use crate::hub::Hub;
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[],
    acts: &[("stack", |hub, verb, args| hub.stack_act(verb, args))],
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Layer {
    number: u64,
    title: String,
    head: String,
    base: String,
    end: String,
    draft: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Stack {
    below: Vec<Layer>,
    above: Vec<Layer>,
}

fn layers(open: &[Value]) -> Vec<Layer> {
    let own = open.iter().filter(|p| !yes(p, "/isCrossRepository"));
    let layer = |p: &Value| Layer {
        number: shed_ui_forge::number(p, "/number"),
        title: text(p, "/title"),
        head: text(p, "/headRefName"),
        base: text(p, "/baseRefName"),
        end: text(p, "/headRefOid"),
        draft: yes(p, "/isDraft"),
    };
    let all = own.map(layer);
    all.filter(|l| !l.head.is_empty() && l.head != l.base).collect()
}

fn on_top(all: &[Layer], of: &Layer, seen: &mut Vec<u64>, out: &mut Vec<Layer>) {
    for layer in all.iter().filter(|l| l.base == of.head) {
        if seen.contains(&layer.number) {
            continue;
        }
        seen.push(layer.number);
        out.push(layer.clone());
        on_top(all, layer, seen, out);
    }
}

fn stack(all: &[Layer], number: u64) -> Option<Stack> {
    let mut below = vec![all.iter().find(|l| l.number == number)?.clone()];
    while let Some(next) = below.last().and_then(|top| all.iter().find(|l| l.head == top.base)) {
        if below.iter().any(|l| l.number == next.number) {
            return None;
        }
        below.push(next.clone());
    }
    below.reverse();
    let (mut seen, mut above) = (below.iter().map(|l| l.number).collect(), Vec::new());
    on_top(all, below.last()?, &mut seen, &mut above);
    (below.len() + above.len() > 1).then_some(Stack { below, above })
}

impl Stack {
    fn count(&self) -> usize {
        self.below.len() + self.above.len()
    }

    fn all(&self) -> impl Iterator<Item = &Layer> {
        self.below.iter().chain(&self.above)
    }

    fn ends<'a>(of: impl Iterator<Item = &'a Layer>) -> String {
        of.map(|l| format!("{}:{}", l.number, l.end))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Say of each open pull request which place it has in its stack.
pub fn place_all(mut open: Vec<Value>) -> Vec<Value> {
    let all = layers(&open);
    for pull in &mut open {
        let found = stack(&all, shed_ui_forge::number(pull, "/number"));
        if let (Some(found), Value::Object(own)) = (found, pull) {
            let place = format!("{} of {}", found.below.len(), found.count());
            own.insert("stack".into(), place.into());
        }
    }
    open
}

fn row(project: &str, at: usize, layer: &Layer, here: bool) -> Block {
    let row = Row::new(Glyph::Pull, &layer.title)
        .about(format!("#{} · {} into {}", layer.number, layer.head, layer.base))
        .side(at.to_string());
    let row = if layer.draft {
        row.tag("Draft", Tone::Plain)
    } else {
        row
    };
    if here {
        row.tag("This one", Tone::Info).into()
    } else {
        row.to(format!("pull/{project}/{}", layer.number)).into()
    }
}

/// Show the stack a pull request is in, with what can be done to all of it.
pub fn dress(page: &mut Page, open: &[Value], forge: &dyn Forge, (project, number): (&str, u64), talk: bool) {
    let Some(stack) = stack(&layers(open), number) else {
        return;
    };
    let act = |name: &str, verb: &str| {
        Action::new(name, format!("stack.{verb}"))
            .arg("project", project)
            .arg("number", number.to_string())
    };
    if forge.merges_stacks() && stack.below.len() > 1 && !stack.below.iter().any(|l| l.draft) {
        let mut merge = act("Merge stack", "merge").arg("ends", Stack::ends(stack.below.iter()));
        if forge.ways().is_empty() {
            let root = stack.below.first().map_or("", |l| l.base.as_str());
            merge = if root == "main" {
                merge.input(switch("guarded", "Yes, merge into main", false))
            } else {
                merge.confirm(format!("Merge {} pull requests into {root}?", stack.below.len()))
            };
        } else {
            let ways = forge.ways().iter();
            let ways = ways.map(|(id, name)| ((*id).to_owned(), (*name).to_owned()));
            merge = merge.input(Input::choice("how", "How", ways).hint(format!(
                "This one and the {} below it, the lowest first",
                stack.below.len() - 1
            )));
            if forge.can().contains(&Can::Drop) {
                merge = merge.input(switch("delete", "Delete the branches afterwards", true));
            }
        }
        page.actions.push(merge.tone(Tone::Good));
    }
    let rebase = act("Rebase stack", "rebase").arg("ends", Stack::ends(stack.all()));
    page.actions.push(rebase.confirm(
        "Put every branch of this stack on the newest commit of the one below it? Their history on the site is \
         rewritten and checks start again. Folders on this computer stay as they are.",
    ));
    if !talk {
        return;
    }
    let here = stack.below.len();
    let title = section("Stack", "Each one is made on top of the one before it");
    let rows = stack
        .all()
        .enumerate()
        .map(|(i, l)| row(project, i + 1, l, i + 1 == here));
    let blocks: Vec<Block> = std::iter::once(title).chain(rows).collect();
    let talk = |b: &Block| matches!(b, Block::Section { title, .. } if title == "Conversation");
    let at = page.blocks.iter().position(talk).unwrap_or(0);
    page.blocks.splice(at..at, blocks);
}

fn alike(one: &str, other: &str) -> bool {
    !one.is_empty() && !other.is_empty() && (one.starts_with(other) || other.starts_with(one))
}

struct Work<'a> {
    forge: &'a dyn Forge,
    dir: &'a Path,
    all: Vec<Layer>,
}

impl Work<'_> {
    fn settled(&self, number: u64, end: &str) -> Result<(), Error> {
        for _ in 0..15 {
            let pull = self.forge.pull(number)?;
            if alike(&text(&pull, "/headRefOid"), end) && text(&pull, "/mergeable") != "UNKNOWN" {
                return Ok(());
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        fail(format!("the site has not taken in the new commits of #{number} yet"))
    }

    fn above(&self, branch: &str) -> Vec<Layer> {
        let on = self.all.iter().filter(|l| l.base == branch);
        on.cloned().collect()
    }

    fn move_onto(&mut self, layer: &Layer, after: &str, onto: &str) -> Result<(), Error> {
        let told = |e: shed_ui_forge::Error| Error(format!("#{}: {e}", layer.number));
        let end = rebase::replay(self.dir, onto, after, &layer.end).map_err(told)?;
        rebase::replace(self.dir, &layer.head, &layer.end, &end).map_err(told)?;
        for one in self.all.iter_mut().filter(|l| l.number == layer.number) {
            one.end.clone_from(&end);
        }
        for next in self.above(&layer.head) {
            self.move_onto(&next, &layer.end, &end)?;
        }
        Ok(())
    }

    fn fetch(&mut self) -> Result<(), Error> {
        let heads: Vec<&str> = self.all.iter().map(|l| l.head.as_str()).collect();
        let ends = rebase::fetch(self.dir, &heads)?;
        for (layer, end) in self.all.iter_mut().zip(ends) {
            if !alike(&layer.end, &end) {
                return fail(format!(
                    "New commits were pushed to #{}. Look at them first",
                    layer.number
                ));
            }
            layer.end = end;
        }
        Ok(())
    }

    fn rebase(&mut self) -> Result<(), Error> {
        self.fetch()?;
        let Some(lowest) = self.all.first().cloned() else {
            return Ok(());
        };
        let root = rebase::fetch(self.dir, &[&lowest.base])?.concat();
        self.move_onto(&lowest, &root, &root)
    }

    fn up(&mut self, how: Merge<'_>, wanted: &[u64]) -> Result<(), Error> {
        let Some(root) = self.all.first().map(|l| l.base.clone()) else {
            return Ok(());
        };
        for (at, number) in wanted.iter().enumerate() {
            let step = self.merge_lowest(how, *number, &root);
            step.map_err(|e| match at {
                0 => e,
                1 => Error(format!("1 of {} is merged. Then: {e}", wanted.len())),
                n => Error(format!("{n} of {} are merged. Then: {e}", wanted.len())),
            })?;
        }
        Ok(())
    }

    fn merge_lowest(&mut self, how: Merge<'_>, number: u64, root: &str) -> Result<(), Error> {
        let Some(layer) = self.all.iter().find(|l| l.number == number).cloned() else {
            return fail("The stack changed. Look at it again");
        };
        for next in self.above(&layer.head) {
            self.forge.change(next.number, Move::Base(root))?;
        }
        self.settled(number, &layer.end)?;
        let how = Merge {
            head: Some(&layer.end),
            ..how
        };
        self.forge.change(number, Move::Merge(how))?;
        if how.how != "merge" {
            let onto = rebase::fetch(self.dir, &[root])?.concat();
            for next in self.above(&layer.head) {
                self.move_onto(&next, &layer.end, &onto)?;
            }
        }
        for next in self.all.iter_mut().filter(|l| l.base == layer.head) {
            root.clone_into(&mut next.base);
        }
        Ok(())
    }

    fn down(&self, how: Merge<'_>, wanted: &[u64]) -> Result<(), Error> {
        for number in wanted.iter().rev() {
            let lowest = wanted.first() == Some(number);
            let how = Merge {
                guarded: lowest && how.guarded,
                head: None,
                ..how
            };
            let step = self.forge.change(*number, Move::Merge(how));
            step.map_err(|e| Error(format!("#{number}, after those above it went in: {e}")))?;
        }
        Ok(())
    }
}

impl Hub {
    pub(super) fn stack_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let (_, dir) = self.at_project(args.need("project")?)?;
        let number = args.number("number")?;
        let forge = self.forge_at(&dir)?;
        let Some(found) = stack(&layers(&forge.pulls("open")?), number) else {
            return fail("This pull request is in no stack any more");
        };
        let merges = verb == "merge";
        let now = if merges {
            Stack::ends(found.below.iter())
        } else {
            Stack::ends(found.all())
        };
        if now != args.get("ends") {
            return fail("The stack changed since you opened it. Look at it, then do this again");
        }
        let wanted: Vec<u64> = found.below.iter().map(|l| l.number).collect();
        let mut work = Work {
            forge: forge.as_ref(),
            dir: &dir,
            all: found.all().cloned().collect(),
        };
        let how = Merge {
            how: args.some("how").map_or("squash", |_| args.get("how")),
            delete: args.on("delete"),
            auto: false,
            guarded: args.on("guarded"),
            head: None,
            said: self.merges_say(),
        };
        match verb {
            "rebase" => work.rebase()?,
            "merge" if forge.can().contains(&Can::Base) => {
                work.fetch()?;
                work.up(how, &wanted)?;
            }
            "merge" => work.down(how, &wanted)?,
            _ => return super::unknown(),
        }
        Ok(done(if merges { "Merged" } else { "Rebased" }))
    }
}
