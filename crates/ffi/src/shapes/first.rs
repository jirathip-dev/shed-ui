use shed_ui_core::needs::NeedYou;
use shed_ui_core::{Beginning, FirstStep, FirstSteps, Progress};

#[uniffi::remote(Record)]
pub struct NeedYou {
    pub count: u32,
    pub text: String,
}

#[uniffi::remote(Record)]
pub struct FirstSteps {
    pub title: String,
    pub about: String,
    pub steps: Vec<FirstStep>,
    pub earlier: String,
    pub go_on: String,
    pub place: String,
}

#[uniffi::remote(Record)]
pub struct FirstStep {
    pub what: Beginning,
    pub name: String,
    pub about: String,
    pub progress: Progress,
}

#[uniffi::remote(Enum)]
pub enum Beginning {
    Agent,
    Project,
    Thread,
}

#[uniffi::remote(Enum)]
pub enum Progress {
    Done,
    Open,
    Later,
}
