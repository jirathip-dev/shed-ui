use super::{Doors, done, unknown};

pub(super) const ENTRY: Doors = Doors {
    shows: &[],
    acts: &[("cloud", |hub, verb, args| match verb {
        "end" => {
            hub.end_cloud(args.need("thread")?)?;
            Ok(done("The commits come back first, then the machine is deleted"))
        }
        "here" => {
            hub.go_on_from_cloud(args.need("thread")?, false)?;
            Ok(done("It goes on on this computer"))
        }
        "again" => {
            hub.go_on_from_cloud(args.need("thread")?, true)?;
            Ok(done("It goes on on a new cloud machine"))
        }
        "allow" => {
            hub.allow_cloud(args.need("project")?, true)?;
            Ok(done("Its code may go to cloud machines"))
        }
        "forbid" => {
            hub.allow_cloud(args.need("project")?, false)?;
            Ok(done("Its code does not go to cloud machines any more"))
        }
        _ => unknown(),
    })],
};
