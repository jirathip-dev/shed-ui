use shed_ui_core::{BrowserCall, Reply};

use super::expand;
use crate::hub::Hub;
use crate::{Error, ports};

impl Hub {
    pub(super) fn browser_call(&self, call: BrowserCall) -> Result<Reply, Error> {
        match call {
            BrowserCall::Ports { thread } => Ok(Reply::Ports {
                ports: ports::list(&self.folder(&thread)?, &expand("~"))?,
            }),
            BrowserCall::Stop { thread, port } => {
                ports::stop(&self.folder(&thread)?, &expand("~"), port).map(|()| Reply::Done)
            }
            BrowserCall::Take { id } => self.take_job(&id).map(|()| Reply::Done),
            BrowserCall::Did { id, did } => {
                self.end_job(&id, did);
                Ok(Reply::Done)
            }
        }
    }
}
