use shed_ui_core::{Action, Outcome, Page, Row};

use super::{Args, Doors, done, line, pick, switch, text as area, unknown};
use crate::Error;
use crate::hub::Hub;
use crate::writer::Writer;

pub(super) const ENTRY: Doors = Doors {
    shows: &[("writer", |hub, _| Ok(hub.writer_page()))],
    acts: &[("writer", |hub, verb, args| hub.writer_act(verb, args))],
};

impl Hub {
    fn writer_page(&self) -> Page {
        let writer = self.writer();
        let agents = self.guide_agents();
        let named = |id: &String| agents.iter().find(|(a, _)| a == id).map(|(_, name)| name.clone());
        let by = writer.agent.as_ref().map(|id| named(id).unwrap_or_else(|| id.clone()));
        let by = by.unwrap_or_else(|| "The agent new threads use".into());
        let set = Action::new("Change", "writer.set")
            .input(pick(
                "agent",
                "Agent",
                Some("The one new threads use, if it can be kept to reading"),
                agents.clone(),
                writer.agent.as_deref(),
            ))
            .input(
                line("model", "Model id")
                    .hint("Empty for a small one, when the agent has one")
                    .value(writer.model.clone().unwrap_or_default()),
            )
            .input(switch("titles", "Name new threads", !writer.plain))
            .input(area("title", "How titles should be").value(&writer.title))
            .input(area("change", "How commit messages should be").value(&writer.change))
            .input(line("branch", "New branches start with").value(writer.prefix()))
            .input(switch(
                "suggest",
                "Suggest the next message after each turn. One more request each time",
                writer.suggest,
            ));
        let about = if writer.plain {
            "Commit messages and pull requests, when you ask. New threads keep the start of their first message"
        } else {
            "Titles of threads with a long first message. Commit messages and pull requests, when you ask"
        };
        let about = if writer.suggest {
            format!("{about}. Also suggests the next message")
        } else {
            about.to_owned()
        };
        Page {
            title: "Writing".into(),
            about:
                "Who writes titles, commit messages and suggestions. A small model of your agent does, on its account."
                    .into(),
            blocks: vec![
                Row::of_any(writer.agent.as_deref(), by).about(about).act(set).into(),
                self.pen_row().into(),
            ],
            ..Page::default()
        }
    }

    pub(super) fn writer_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        if verb != "set" {
            return unknown();
        }
        self.set_writer(&Writer {
            agent: args.some("agent"),
            model: args.some("model"),
            plain: args.get("titles") != "true",
            title: args.get("title").to_owned(),
            change: args.get("change").to_owned(),
            branch: Some(args.get("branch").trim().to_owned()),
            suggest: args.on("suggest"),
            ..self.writer()
        })?;
        Ok(done("Saved"))
    }
}
