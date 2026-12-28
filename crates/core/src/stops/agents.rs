use crate::page::{Glyph, Part, Stop};

pub(super) const STOP: (u16, Stop) = (
    105,
    Stop::new("Work", "Agents and accounts", Glyph::Agent, "agents")
        .about("Who works for you, and the sign-ins they use")
        .words("model effort install default limit subscription")
        .parts(&[
            Part::new("Agents", "agents", "install update model effort default registry"),
            Part::new("Accounts", "accounts", "sign in subscription limit"),
        ]),
);
