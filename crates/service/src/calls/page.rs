use std::sync::Arc;

use shed_ui_core::{PageCall, Reply};

use crate::auth::LOCAL;
use crate::hub::Hub;
use crate::{Error, fail};

impl Hub {
    pub(super) fn page_call(self: &Arc<Self>, call: PageCall, device: &str) -> Result<Reply, Error> {
        match call {
            PageCall::Show { place } => Ok(Reply::Page {
                page: Box::new(self.page(&place)?),
            }),
            PageCall::Find { link } => Ok(Reply::Outcome {
                outcome: shed_ui_core::Outcome {
                    place: self.place_of(&link),
                    ..shed_ui_core::Outcome::default()
                },
            }),
            PageCall::Act { act, .. } if act.starts_with("outside.") && device != LOCAL => {
                fail("Other apps are managed on the computer itself")
            }
            PageCall::Act { act, args } => Ok(Reply::Outcome {
                outcome: self.act(&act, args)?,
            }),
        }
    }
}
