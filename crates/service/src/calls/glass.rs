use shed_ui_core::{GlassCall, Reply};

use crate::Error;
use crate::hub::Hub;

impl Hub {
    pub(super) fn glass_call(&self, call: &GlassCall) -> Result<Reply, Error> {
        match call {
            GlassCall::List { thread } => Ok(Reply::Glasses {
                glasses: self.glasses(thread),
            }),
            GlassCall::Touch { id, how } => self.touch_glass(id, how).map(|()| Reply::Done),
            GlassCall::Close { id } => self.close_glass(id).map(|()| Reply::Done),
        }
    }
}
