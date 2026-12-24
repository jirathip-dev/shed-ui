use shed_ui_core::{Action, Arg, Bar, Glyph, Input, InputKind, Named, Outcome, PageCall, Tab, Tag, Tone};

#[uniffi::remote(Enum)]
pub enum PageCall {
    Show { place: String },
    Act { act: String, args: Vec<Arg> },
}

#[uniffi::remote(Record)]
pub struct Tab {
    pub name: String,
    pub place: String,
    pub on: bool,
}

#[uniffi::remote(Record)]
pub struct Bar {
    pub name: String,
    pub value: u64,
    pub label: String,
}

#[uniffi::remote(Record)]
pub struct Tag {
    pub text: String,
    pub tone: Tone,
}

#[uniffi::remote(Enum)]
pub enum Tone {
    Plain,
    Good,
    Warn,
    Bad,
    Info,
}

#[uniffi::remote(Enum)]
pub enum Glyph {
    None,
    Agent,
    Alert,
    Archive,
    Branch,
    Chart,
    Chat,
    Check,
    Clock,
    Flow,
    Folder,
    Gear,
    Issue,
    Key,
    Machine,
    Person,
    Phone,
    Pull,
    Terminal,
    Tree,
}

#[uniffi::remote(Record)]
pub struct Action {
    pub name: String,
    pub act: String,
    pub args: Vec<Arg>,
    pub tone: Tone,
    pub confirm: Option<String>,
    pub inputs: Vec<Input>,
}

#[uniffi::remote(Record)]
pub struct Arg {
    pub key: String,
    pub value: String,
}

#[uniffi::remote(Enum)]
pub enum InputKind {
    Line,
    Text,
    Secret,
    Switch,
    Choice,
}

#[uniffi::remote(Record)]
pub struct Input {
    pub key: String,
    pub label: String,
    pub value: String,
    pub hint: String,
    pub kind: InputKind,
    pub options: Vec<Named>,
}

#[uniffi::remote(Record)]
pub struct Outcome {
    pub text: Option<String>,
    pub place: Option<String>,
    pub thread: Option<String>,
    pub link: Option<String>,
    pub ask: Option<Action>,
}
