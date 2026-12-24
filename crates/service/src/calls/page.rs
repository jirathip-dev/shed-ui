use std::sync::Arc;

use shed_ui_core::{PageCall, Reply};

use crate::Error;
use crate::hub::Hub;

impl Hub {
    pub(super) fn page_call(self: &Arc<Self>, call: PageCall) -> Result<Reply, Error> {
        match call {
            PageCall::Show { place } => Ok(Reply::Page {
                page: Box::new(self.page(&place)?),
            }),
            PageCall::Act { act, args } => Ok(Reply::Outcome {
                outcome: self.act(&act, args)?,
            }),
        }
    }
}
