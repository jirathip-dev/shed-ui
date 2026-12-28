use std::sync::Arc;

use shed_client::Calls as _;
use shed_ui_core::{Reply, TerminalCall};

use crate::Error;
use crate::hub::Hub;

impl Hub {
    pub(super) fn terminal_call(self: &Arc<Self>, call: TerminalCall, by: &str) -> Result<Reply, Error> {
        match call {
            TerminalCall::Open { thread } => Ok(Reply::Terminal {
                terminal: self.open_shell(&thread, None)?,
            }),
            TerminalCall::Run { thread, name } => Ok(Reply::Terminal {
                terminal: self.run_script(&thread, &name)?,
            }),
            TerminalCall::Watch { terminal } => self.watch_shell(&terminal, by).map(|()| Reply::Done),
            TerminalCall::Look { terminals, turn } => {
                self.look_at_shells(&terminals, turn, by);
                Ok(Reply::Done)
            }
            TerminalCall::Write { terminal, text } => self.type_text(&terminal, text).map(|()| Reply::Done),
            TerminalCall::Press { terminal, keys } => {
                self.own_shell(&terminal)?;
                let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
                self.shed().keys(&terminal, &keys)?;
                Ok(Reply::Done)
            }
            TerminalCall::Resize { terminal, rows, cols } => {
                self.own_shell(&terminal)?;
                self.shed().resize(&terminal, rows.clamp(2, 500), cols.clamp(10, 500))?;
                Ok(Reply::Done)
            }
            TerminalCall::Scrollback { terminal } => self.scrollback(&terminal).map(|text| Reply::Text { text }),
            TerminalCall::Close { terminal } => {
                self.own_shell(&terminal)?;
                self.shed().close(&terminal)?;
                self.shell_closed(&terminal);
                Ok(Reply::Done)
            }
        }
    }
}
