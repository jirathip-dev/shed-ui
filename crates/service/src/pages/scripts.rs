use shed_ui_core::shared::{FILE, Shared};
use shed_ui_core::{Action, Block, Glyph, Outcome, Project, Row, Script, Tone};

use super::{Args, empty, joined, line, section, sure, switch};
use crate::hub::Hub;
use crate::shared::is_page;
use crate::{Error, fail};

/// The form for a script, with what an existing one says.
pub fn form(name: &str, project: &str, now: &Script) -> Action {
    Action::new(name, "project.script")
        .arg("id", project)
        .arg("was", &now.name)
        .input(line("name", "Name").hint("Test").value(&now.name))
        .input(line("command", "Command").hint("cargo test").value(&now.command))
        .input(
            line("page", "Page to open beside the thread, on macOS")
                .hint("http://localhost:3000")
                .value(now.page.clone().unwrap_or_default()),
        )
        .input(switch(
            "until_settle",
            "Stop it when the thread settles",
            now.until_settle,
        ))
        .input(switch(
            "on_settle",
            "Run it in the worktree when a thread settles",
            now.on_settle,
        ))
}

fn row(script: &Script) -> Row {
    let when = |on: bool, text: &str| if on { text.to_owned() } else { String::new() };
    Row::new(Glyph::Terminal, &script.name).about(joined([
        script.command.clone(),
        when(script.on_settle, "runs when a thread settles"),
        when(script.until_settle, "stops when a thread settles"),
        script.page.clone().unwrap_or_default(),
    ]))
}

/// The scripts a person added to a project.
pub fn listed(project: &Project) -> Vec<Block> {
    let mut blocks = vec![section(
        "Scripts",
        "One click in a thread's terminal. The first five have shortcuts on macOS",
    )];
    blocks.extend(project.scripts.iter().map(|s| {
        let gone = sure("Remove", "project.unscript", "Remove this script?")
            .arg("id", &project.id)
            .arg("name", &s.name);
        row(s).act(form("Edit", &project.id, s)).act(gone).into()
    }));
    if project.scripts.is_empty() {
        blocks.push(empty("No scripts yet"));
    }
    blocks
}

fn allowing(project: &Project, commands: String) -> Vec<Block> {
    let act = |name: &str, commands: &str| {
        Action::new(name, "project.trust")
            .arg("id", &project.id)
            .arg("commands", commands)
    };
    let row = if project.trusts() {
        Row::new(Glyph::Terminal, "Its commands")
            .about("You allowed them. When they change, you are asked again")
            .tag("Allowed", Tone::Good)
            .act(act("Stop allowing", ""))
    } else {
        Row::new(Glyph::Alert, "Its commands")
            .about("Nothing below runs or is offered until you allow it")
            .tone(Tone::Warn)
            .act(act("Allow these commands", &commands).confirm("Did you read them? They run with your rights."))
    };
    vec![row.into(), Block::Code { text: commands }]
}

/// What a project's shared file says.
pub fn shared(project: &Project) -> Vec<Block> {
    let Some(shared) = &project.shared else {
        return Vec::new();
    };
    let mut blocks = vec![section(
        FILE,
        "Shared by everyone who works in this folder. What you set here wins",
    )];
    if let Some(why) = &shared.wrong {
        blocks.push(
            Row::new(Glyph::Alert, "It cannot be read")
                .about(why)
                .tone(Tone::Bad)
                .into(),
        );
        return blocks;
    }
    let fact = |name: &str, value: String| Block::from(Row::new(Glyph::None, name).side(value));
    if let Some(own) = shared.worktree {
        blocks.push(fact("Own worktree", if own { "Yes" } else { "No" }.into()));
    }
    if !shared.ignore.is_empty() {
        blocks.push(fact("Left out", shared.ignore.join(", ")));
    }
    if !shared.tests.is_empty() {
        blocks.push(fact("Shown as testing", shared.tests.join(", ")));
    }
    let commands = Shared::commands(shared);
    if !commands.is_empty() {
        blocks.extend(allowing(project, commands));
    }
    blocks
}

impl Hub {
    pub(super) fn set_script(&self, id: &str, args: &Args) -> Result<Outcome, Error> {
        let page = args.some("page");
        if page.as_deref().is_some_and(|p| !is_page(p)) {
            return fail("A page starts with http:// or https://");
        }
        let script = Script {
            name: args.need("name")?.to_owned(),
            command: args.need("command")?.to_owned(),
            on_settle: args.on("on_settle"),
            until_settle: args.on("until_settle"),
            page,
        };
        let was = args.get("was").to_owned();
        self.edit_project(id, |p| {
            let at = p.scripts.iter().position(|s| s.name == was);
            p.scripts.retain(|s| s.name != script.name && s.name != was);
            p.scripts
                .insert(at.unwrap_or(p.scripts.len()).min(p.scripts.len()), script);
        })
    }

    pub(super) fn trust_shared(&self, id: &str, args: &Args) -> Result<Outcome, Error> {
        let said = args.some("commands");
        self.learn_shared(id);
        let now = self.world().project(id)?.shared.as_ref().map(Shared::commands);
        if said.is_some() && said != now {
            return fail("The commands changed since you read them. Look at them again");
        }
        self.edit_project(id, |p| p.trusted = said)
    }
}
