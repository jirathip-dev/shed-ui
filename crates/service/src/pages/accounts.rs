use shed_client::Calls as _;
use shed_client::proto::flow::account::State;
use shed_client::proto::{Account, AccountAdd, AccountAnswer, AccountLogin, AccountSet, AgentInfo, LoginAnswer};
use shed_ui_core::{Action, Block, Glyph, Outcome, Page, Row, Tone, fmt};

use super::{Args, Doors, details, done, empty, fact, go, halves, line, long, section, sure, unknown};
use crate::hub::Hub;
use crate::{Error, fail, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[
        ("accounts", |hub, _| hub.accounts_page()),
        ("account", |hub, rest| hub.account_page(rest)),
    ],
    acts: &[("account", |hub, verb, args| hub.account_act(verb, args))],
};

fn state(account: &Account) -> (&'static str, Tone) {
    match account.flow.as_ref().map(|f| f.state) {
        Some(State::SignedIn) => ("Signed in", Tone::Good),
        Some(State::AtLimit | State::Switched) => ("At its limit", Tone::Bad),
        Some(State::SignedOut) => ("Signed out", Tone::Bad),
        None => ("Not checked", Tone::Plain),
    }
}

fn signed_in(account: &Account) -> bool {
    account.flow.as_ref().is_none_or(|f| f.state != State::SignedOut)
}

/// Whether an agent has accounts and none of them can be used. One that was never looked at counts as signed in.
pub fn signed_out(agent: &AgentInfo, accounts: &[Account]) -> bool {
    let Some(provider) = &agent.provider else {
        return false;
    };
    let mut own = accounts.iter().filter(|a| a.provider == provider.agent).peekable();
    own.peek().is_some() && own.all(|a| !signed_in(a))
}

fn title(account: &Account) -> String {
    format!("{} · {}", fmt::agent_name(&account.provider), account.name)
}

/// One row for each usage window of an account.
pub fn limits(account: &Account) -> Vec<Row> {
    let windows = account.usage.as_ref().map_or(&[][..], |u| &u.windows);
    let row = |w: &shed_client::proto::Window| {
        let left = w.resets_at.map(|at| at.saturating_sub(now()));
        let mut row = Row::new(Glyph::Clock, title(account))
            .about(match left {
                Some(left) => format!("{} · resets in {}", w.id, fmt::duration(left)),
                None => w.id.clone(),
            })
            .side(format!("{}%", w.used_pct))
            .tone(match w.used_pct {
                0..70 => Tone::Good,
                70..90 => Tone::Info,
                _ => Tone::Bad,
            });
        row.meter = Some(w.used_pct.min(100));
        row
    };
    windows.iter().map(row).collect()
}

fn listed(account: &Account) -> Row {
    let (word, tone) = state(account);
    let who = account.who.clone().unwrap_or_else(|| account.line.clone());
    let row = Row::new(Glyph::Person, title(account))
        .about(who)
        .tone(tone)
        .tag(word, tone)
        .to(format!("account/{}/{}", account.provider, account.name));
    if account.preferred {
        row.tag("Used first", Tone::Info)
    } else {
        row
    }
}

fn actions(account: &Account) -> Vec<Action> {
    let act = |name: &str, verb: &str| {
        Action::new(name, format!("account.{verb}"))
            .arg("provider", &account.provider)
            .arg("name", &account.name)
    };
    let mut out = vec![act("Sign in", "login"), act("Check now", "check")];
    out.push(if account.preferred {
        act("Stop using it first", "unuse")
    } else {
        act("Use it first", "use")
    });
    out.push(
        act("End date", "ends").input(
            line("ends", "Last day of the subscription")
                .hint("YYYY-MM-DD, empty for none")
                .value(account.ends.as_ref().map_or("", |e| &e.on)),
        ),
    );
    if account.name != "default" {
        out.push(
            sure("Remove", "account.remove", "Remove this account from this computer?")
                .arg("provider", &account.provider)
                .arg("name", &account.name),
        );
    }
    out
}

impl Hub {
    pub(super) fn accounts_page(&self) -> Result<Page, Error> {
        let accounts = self.shed().accounts(None)?;
        let mut providers: Vec<(String, String)> = Vec::new();
        for agent in self.shed().agents()? {
            if let Some(provider) = agent.provider
                && !providers.iter().any(|(id, _)| *id == provider.agent)
            {
                providers.push((provider.agent.clone(), fmt::agent_name(&provider.agent)));
            }
        }
        let mut blocks: Vec<Block> = accounts.iter().map(|a| listed(a).into()).collect();
        if blocks.is_empty() {
            blocks.push(empty("No agent has an account here yet"));
        }
        Ok(Page {
            title: "Accounts".into(),
            about: "The sign-ins your agents work with. When one reaches its limit, the next one takes over.".into(),
            actions: vec![
                Action::new("Add an account", "account.add")
                    .input(super::pick("provider", "Agent", None, providers, None))
                    .input(line("name", "Name").hint("work, personal, …")),
            ],
            blocks,
            refresh: 30,
            ..Page::default()
        })
    }

    pub(super) fn account_page(&self, rest: &str) -> Result<Page, Error> {
        let (provider, name) = halves(rest);
        let accounts = self.shed().accounts(Some(provider))?;
        let Some(account) = accounts.iter().find(|a| a.name == name) else {
            return fail("That account is gone");
        };
        let mut row = listed(account);
        row.place = None;
        let mut blocks: Vec<Block> = vec![row.into()];
        if let Some(at) = account.checked_at {
            blocks.push(fact("Checked", fmt::since(now(), at)));
        }
        blocks.push(fact("Agents running on it", account.runs.to_string()));
        if let Some(balance) = &account.balance {
            blocks.push(fact("Balance", format!("{:.2} {}", balance.total, balance.currency)));
        }
        let limits = limits(account);
        if !limits.is_empty() {
            blocks.push(section("Limits", ""));
            blocks.extend(limits.into_iter().map(Block::from));
        }
        let folder = account.folder.as_ref();
        blocks.extend(details(
            folder
                .map(|f| long("Folder", f.display().to_string()))
                .into_iter()
                .collect(),
        ));
        Ok(Page {
            title: title(account),
            back: Some("accounts".into()),
            actions: actions(account),
            blocks,
            refresh: 5,
            ..Page::default()
        })
    }

    pub(super) fn account_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let (provider, name) = (args.need("provider")?.to_owned(), args.need("name")?.to_owned());
        let shed = self.shed();
        let place = format!("account/{provider}/{name}");
        match verb {
            "add" => {
                shed.account_add(&AccountAdd {
                    provider,
                    name,
                    ..AccountAdd::default()
                })?;
                Ok(go(place))
            }
            "login" => self.sign_in(provider, name),
            "answer" => {
                shed.account_answer(&AccountAnswer {
                    provider,
                    name,
                    answer: args.need("answer")?.to_owned(),
                    ..AccountAnswer::default()
                })?;
                Ok(Outcome {
                    text: Some("Signing in…".into()),
                    ..go(place)
                })
            }
            "check" => shed.account_status(&provider, &name).map(|a| Ok(done(a.line)))?,
            "use" | "unuse" => {
                let moves = shed.account_use(&provider, (verb == "use").then_some(name.as_str()))?;
                Ok(done(match moves.moved.len() {
                    0 => "Done".to_owned(),
                    n => format!("Done, and {n} running agents moved over"),
                }))
            }
            "ends" => {
                shed.account_set(&AccountSet {
                    provider,
                    name,
                    ends: args.some("ends"),
                    ..AccountSet::default()
                })?;
                Ok(done("Saved"))
            }
            "remove" => {
                shed.account_rm(&provider, &name)?;
                Ok(go("accounts"))
            }
            _ => unknown(),
        }
    }

    fn sign_in(&self, provider: String, name: String) -> Result<Outcome, Error> {
        let login = self.shed().account_login(&AccountLogin {
            provider: provider.clone(),
            name: name.clone(),
            remote: true,
            ..AccountLogin::default()
        })?;
        let Some(link) = login.link else {
            return Ok(done("Finish the sign-in in the browser window that opened"));
        };
        let answer = match login.answer {
            Some(LoginAnswer::Paste) => Some("Code the page shows"),
            Some(LoginAnswer::Callback) => Some("Address of the page the browser could not open"),
            _ => None,
        };
        Ok(Outcome {
            text: login.code.map(|code| format!("The page asks for this code: {code}")),
            link: Some(link),
            ask: answer.map(|label| {
                Action::new("Finish signing in", "account.answer")
                    .arg("provider", provider)
                    .arg("name", name)
                    .input(line("answer", label))
            }),
            ..Outcome::default()
        })
    }
}
