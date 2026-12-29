use std::sync::Arc;

use shed_ui_core::{Action, Block, Outcome, Page, Status, mention};

use super::{Args, Doors, done, halves, text, unknown};
use crate::auth::new_id;
use crate::health::{plain, version};
use crate::hub::Hub;
use crate::{Error, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[("report", |hub, rest| hub.report_page(rest))],
    acts: &[("report", Hub::report_act)],
};

const PROBLEMS: usize = 10;
const APPS: [&str; 3] = ["Mac", "iPad", "iPhone"];
const UNKNOWN: &str = "not known";

fn clock(at: u64) -> String {
    let at = jiff::Timestamp::from_second(i64::try_from(at).unwrap_or(0)).unwrap_or_default();
    at.strftime("%Y-%m-%d %H:%M UTC").to_string()
}

fn app(given: &str) -> String {
    let mut parts = given.split(' ');
    let kind = parts.next().filter(|kind| APPS.contains(kind));
    let number = parts.next().and_then(version);
    let build = parts
        .next()
        .and_then(|b| version(b.strip_prefix('(')?.strip_suffix(')')?));
    let build = build.map_or_else(String::new, |b| format!(" ({b})"));
    kind.zip(number)
        .map_or_else(|| UNKNOWN.into(), |(kind, number)| format!("{kind} {number}{build}"))
}

const fn stands(status: Status) -> &'static str {
    match status {
        Status::Idle => "Nothing runs",
        Status::Starting => "Starting",
        Status::Working => "Working",
        Status::Approval => "Needs an answer",
        Status::Failed => "Failed",
    }
}

fn with_note(args: &Args) -> Result<String, Error> {
    let text = args.need("text")?;
    Ok(match args.get("note") {
        "" => text.to_owned(),
        note => format!("{note}\n\n{text}"),
    })
}

impl Hub {
    fn report_text(&self, id: &str, by: &str) -> Result<String, Error> {
        let (thread, shed) = {
            let world = self.world();
            (world.thread(id)?.clone(), world.shed.clone())
        };
        let shed = shed.as_deref().map_or("not reached", |v| version(v).unwrap_or(UNKNOWN));
        let mut lines = vec![
            "A problem in shed-ui that the person reported.".to_owned(),
            String::new(),
            format!("- Thread: {}{id}", mention::THREAD_LINK),
            format!("- When: {}", clock(now())),
            format!("- App: {}", app(by)),
            format!("- Service: {}", env!("CARGO_PKG_VERSION")),
            format!("- shed: {shed}"),
            format!("- State: {}", stands(thread.status)),
        ];
        lines.extend(thread.error.map(|e| format!("- Error: {}", plain(&e))));
        let problems = self.health.journal.latest(PROBLEMS, true);
        lines.push(String::new());
        if problems.is_empty() {
            lines.push("The service's log has no problems.".into());
        } else {
            lines.push(
                "The last problems in the service's log. A … stands for what is left out, since it may be private:"
                    .into(),
            );
            lines.push(String::new());
            let told = problems.iter().map(|p| (clock(p.at), plain(&p.text)));
            lines.extend(told.map(|(at, text)| format!("- {at}: {text}")));
        }
        Ok(lines.join("\n"))
    }

    fn report_page(&self, rest: &str) -> Result<Page, Error> {
        let (id, app) = halves(rest);
        let report = self.report_text(id, app)?;
        let control = self.world().control_thread().map(|t| t.id.clone());
        let control = control.filter(|control| control != id);
        let (name, act, about) = if control.is_some() {
            (
                "Send to the control thread",
                "report.send",
                "This goes to your control thread as a message.",
            )
        } else {
            (
                "Copy",
                "report.copy",
                "Copy this and give it to whoever looks into it. shed-ui sends it nowhere.",
            )
        };
        let note = text("note", "What went wrong? (optional)").hint("Goes in front, as you write it");
        let action = Action::new(name, act)
            .arg("text", &report)
            .arg("to", control.unwrap_or_default())
            .arg("id", new_id()?);
        Ok(Page {
            title: "Report a problem".into(),
            about: format!("{about} It has no text of messages, no keys and no names. Read it before it goes."),
            actions: vec![action.input(note)],
            blocks: vec![Block::Code { text: report }],
            ..Page::default()
        })
    }

    fn report_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "send" => {
                self.report_to(args.need("to")?, args.need("id")?, with_note(args)?)?;
                Ok(done("The control thread has your report"))
            }
            "copy" => Ok(Outcome {
                copy: Some(with_note(args)?),
                ..done("The report is copied")
            }),
            _ => unknown(),
        }
    }
}
