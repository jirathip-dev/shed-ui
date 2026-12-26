pub mod aim;
pub mod applet;
pub mod board;
pub mod call;
pub mod diff;
pub mod face;
pub mod film;
pub mod fleet;
pub mod fmt;
pub mod folders;
pub mod glass;
pub mod graph;
pub mod highlight;
pub mod job;
pub mod keys;
pub mod linked;
pub mod markdown;
pub mod mention;
pub mod menu;
pub mod model;
pub mod pack;
pub mod page;
pub mod patch;
pub mod place;
pub mod rich;
pub mod said;
pub mod shared;
pub mod shelf;
pub mod sketch;
pub mod speech;
mod stops;
pub mod store;
pub mod strain;
pub mod tex;
pub mod timeline;
pub mod web;

/// The protocol a request asks for to become a connection to a server on the service's computer.
pub const TUNNEL: &str = "shed-ui-tunnel";

pub use applet::Applet;
pub use board::{Board, Poke, Push, Slab};
pub use call::{
    AppletCall, BoardCall, BrowserCall, Command, DeviceCall, FilesCall, GitCall, GlassCall, LimitCall, PageCall,
    ProjectCall, Reply, ShelfCall, TerminalCall, ThreadCall, WriteCall,
};
pub use fleet::Fleet;
pub use glass::{Glass, Touch};
pub use graph::Graph;
pub use job::{Did, Job, Work};
pub use linked::{Linked, Tie};
pub use mention::{Offer, OfferKind};
pub use model::*;
pub use page::{Action, Arg, Bar, Block, Glyph, Input, InputKind, Only, Outcome, Page, Row, Tab, Tag, Tone};
pub use patch::{Patch, Remark};
pub use said::Hit;
pub use shared::{Layout, Script, Shared};
pub use shelf::Shelf;
pub use sketch::Sketch;
pub use speech::{Speech, Uttered};
pub use store::Store;
pub use strain::Strain;
