use shed_ui_core::mention::Said;
use shed_ui_core::{Entry, FilesCall, Offer, OfferKind};

#[uniffi::remote(Enum)]
pub enum FilesCall {
    List {
        thread: String,
        path: String,
    },
    Read {
        thread: String,
        path: String,
    },
    Save {
        thread: String,
        path: String,
        was: String,
        text: String,
    },
    Find {
        thread: String,
        query: String,
    },
    Mention {
        thread: String,
        pulls: bool,
        query: String,
    },
}

#[uniffi::remote(Enum)]
pub enum OfferKind {
    File,
    Command,
    Thread,
    Project,
    Model,
    Pull,
}

#[uniffi::remote(Record)]
pub struct Offer {
    pub kind: OfferKind,
    pub name: String,
    pub about: String,
    pub text: String,
}

#[uniffi::remote(Record)]
pub struct Said {
    pub text: String,
    pub link: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub folder: bool,
}
