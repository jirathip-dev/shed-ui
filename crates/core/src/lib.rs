pub mod call;
pub mod diff;
pub mod fmt;
pub mod highlight;
pub mod job;
pub mod markdown;
pub mod mention;
pub mod model;
pub mod page;
pub mod store;
pub mod timeline;

pub mod web;

/// The protocol a request asks for to become a connection to a server on the service's computer.
pub const TUNNEL: &str = "shed-ui-tunnel";

pub use call::{
    BrowserCall, Command, DeviceCall, FilesCall, GitCall, PageCall, ProjectCall, Reply, TerminalCall, ThreadCall,
};
pub use job::{Did, Job, Work};
pub use mention::{Offer, OfferKind};
pub use model::*;
pub use page::{Action, Arg, Bar, Block, Glyph, Input, InputKind, Outcome, Page, Row, Tab, Tag, Tone};
pub use store::Store;
