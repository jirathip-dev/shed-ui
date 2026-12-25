use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;

use serde_json::{Value, json};
use shed_ui_core::applet::{Kept, Told};
use shed_ui_core::{AppletCall, Reply};

use crate::hub::Hub;
use crate::own::text;
use crate::{Error, fail};

const LONGEST: usize = 20_000;

fn words(params: &Value) -> String {
    let content = params.get("content");
    let one = content.filter(|c| c.is_object()).into_iter();
    let many = content.and_then(Value::as_array).into_iter().flatten();
    let texts = one.chain(many).filter_map(|c| c.get("text")?.as_str());
    texts.collect::<Vec<_>>().join("\n").chars().take(LONGEST).collect()
}

fn done() -> Told {
    Told {
        answer: Some(json!({"result": {}}).to_string()),
        ..Told::default()
    }
}

fn question(text: String) -> Told {
    Told {
        question: Some(text),
        ..Told::default()
    }
}

fn context_key(thread: &str) -> String {
    format!("applets/{thread}")
}

impl Hub {
    pub(super) fn applet_call(self: &Arc<Self>, call: AppletCall) -> Result<Reply, Error> {
        let AppletCall::Ask {
            thread,
            file,
            body,
            sure,
        } = call;
        let said: Value = serde_json::from_str(&body)?;
        let params = said.get("params").cloned().unwrap_or_default();
        let told = self.applet_ask(&thread, &file, text(&said, "method"), params, sure)?;
        Ok(Reply::Applet { told })
    }

    fn applet_ask(
        self: &Arc<Self>,
        thread: &str,
        file: &str,
        method: &str,
        params: Value,
        sure: bool,
    ) -> Result<Told, Error> {
        let server = self.applet_server(thread, file)?;
        match method {
            "tools/call" => {
                let kept: Kept = serde_json::from_slice(&self.read_upload(file)?)?;
                let tool = kept.tools.iter().find(|t| t.name == text(&params, "name") && t.open);
                let Some(tool) = tool else {
                    return fail("This view cannot call that tool");
                };
                if !tool.reads && !sure {
                    let given = params
                        .get("arguments")
                        .filter(|a| a.as_object().is_some_and(|a| !a.is_empty()));
                    let given = given.map(serde_json::to_string_pretty).transpose()?.unwrap_or_default();
                    return Ok(question(
                        format!("Let {server} run {}?\n{given}", tool.title).trim().to_owned(),
                    ));
                }
                self.pass_on(thread, &server, method, params)
            }
            "resources/read" => self.pass_on(thread, &server, method, params),
            "ui/open-link" => {
                let url = text(&params, "url");
                if !url.starts_with("https://") && !url.starts_with("http://") {
                    return fail("A view can open web pages only");
                }
                Ok(Told {
                    link: Some(url.to_owned()),
                    ..done()
                })
            }
            "ui/message" => {
                let words = words(&params);
                if words.trim().is_empty() {
                    return fail("The message is empty");
                }
                if !sure {
                    return Ok(question(format!("Send this message from {server}?\n{words}")));
                }
                self.send(thread, &words, Vec::new()).map(|()| done())
            }
            "ui/update-model-context" => self.keep_context(thread, file, &server, &params).map(|()| done()),
            _ => fail("shed-ui does not know that request"),
        }
    }

    fn applet_server(&self, thread: &str, file: &str) -> Result<String, Error> {
        let mut world = self.world();
        let items = &world.fold(thread)?.items;
        let mut views = items.iter().filter_map(|item| match &item.body {
            shed_ui_core::Body::Applet(applet) => Some(applet),
            _ => None,
        });
        let found = views.find(|a| a.file == file).map(|a| a.server.clone());
        found.ok_or_else(|| Error("That view is not in this thread".into()))
    }

    fn pass_on(&self, thread: &str, server: &str, method: &str, params: Value) -> Result<Told, Error> {
        let answer = self.ask_server(thread, server, method, params)?;
        Ok(Told {
            answer: Some(answer.to_string()),
            ..Told::default()
        })
    }

    fn keep_context(&self, thread: &str, file: &str, server: &str, params: &Value) -> Result<(), Error> {
        let mut said = words(params);
        if let Some(facts) = params.get("structuredContent").filter(|f| !f.is_null()) {
            let facts: String = facts.to_string().chars().take(LONGEST).collect();
            write!(said, "\n{facts}")?;
        }
        let (world, key) = (self.world(), context_key(thread));
        let mut all: BTreeMap<String, String> = world.db.get(&key)?.unwrap_or_default();
        all.insert(
            file.to_owned(),
            format!("From the {server} view in this thread:\n{}", said.trim()),
        );
        if said.trim().is_empty() {
            all.remove(file);
        }
        world.db.set(&key, &all)
    }

    pub(super) fn views_said(&self, thread: &str) -> Option<String> {
        let (world, key) = (self.world(), context_key(thread));
        let all: BTreeMap<String, String> = world.db.get(&key).ok()??;
        world.db.remove(&key).ok()?;
        let all: Vec<String> = all.into_values().collect();
        (!all.is_empty()).then(|| all.join("\n\n"))
    }
}
