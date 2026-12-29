use super::{Doors, done, unknown};

pub(super) const ENTRY: Doors = Doors {
    shows: &[],
    acts: &[("helper", |hub, verb, args| match verb {
        "stop" => {
            let told = match hub.stop_helpers(args.need("thread")?, args.need("turns")?)? {
                0 => "None of them is still at that work".to_owned(),
                1 => "Told one agent to stop".to_owned(),
                n => format!("Told {n} agents to stop"),
            };
            Ok(done(told))
        }
        _ => unknown(),
    })],
};
