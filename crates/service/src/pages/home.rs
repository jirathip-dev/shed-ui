use serde_json::json;
use shed_ui_core::Outcome;

use super::{Args, Doors, unknown};
use crate::Error;
use crate::hub::Hub;

pub(super) const ENTRY: Doors = Doors {
    shows: &[],
    acts: &[("home", |hub, verb, args| hub.home_act(verb, args))],
};

impl Hub {
    fn home_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let any = |thread: &str| Ok(thread.to_owned());
        match verb {
            "drop" => self.unwrite_home(None, &json!({"entry": args.need("id")?}), any)?,
            "quiet" => self.unwrite_home(None, &json!({"headline": true}), any)?,
            "card" => self.remove_board(args.need("id")?, None)?,
            _ => return unknown(),
        }
        Ok(Outcome::default())
    }
}
