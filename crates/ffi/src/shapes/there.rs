use shed_ui_core::{Computers, Contact, Elsewhere, Light, Named, Reach, Station, There, Thread};

#[uniffi::remote(Record)]
pub struct Elsewhere {
    pub computer: String,
    pub name: String,
    pub page: String,
    pub asleep: Option<u64>,
    pub may: bool,
    pub answers: bool,
    pub stays: bool,
}

#[uniffi::remote(Enum)]
pub enum Contact {
    Online,
    Asleep,
    Old,
    Ended,
}

#[uniffi::remote(Record)]
pub struct There {
    pub id: String,
    pub name: String,
    pub contact: Contact,
    pub since: u64,
    pub threads: Vec<Thread>,
    pub projects: Vec<Named>,
    pub more: u32,
}

#[uniffi::remote(Enum)]
pub enum Reach {
    Here,
    All,
    Only { computer: String },
}

#[uniffi::remote(Enum)]
pub enum Light {
    Good,
    Trouble,
    Off,
}

#[uniffi::remote(Record)]
pub struct Station {
    pub id: String,
    pub name: String,
    pub light: Light,
    pub words: String,
    pub since: Option<u64>,
    pub works: u32,
    pub needs: u32,
    pub page: String,
}

#[uniffi::remote(Record)]
pub struct Computers {
    pub all: Vec<Station>,
    pub short: String,
    pub light: Light,
    pub spoken: String,
}
