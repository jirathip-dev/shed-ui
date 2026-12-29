use shed_ui_core::{Action, Arg, Bar, Glyph, Input, InputKind, Named, Only, Outcome, PageCall, Remark, Tab, Tag, Tone};

#[uniffi::remote(Enum)]
pub enum PageCall {
    Show { place: String },
    Act { act: String, args: Vec<Arg> },
    Find { link: String },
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
pub struct Remark {
    pub path: String,
    pub line: u32,
    pub old: bool,
    pub by: String,
    pub side: String,
    pub text: String,
    pub draft: bool,
    pub actions: Vec<Action>,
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
    Many,
}

#[uniffi::remote(Record)]
pub struct Only {
    pub key: String,
    pub values: Vec<String>,
}

#[uniffi::remote(Record)]
pub struct Input {
    pub key: String,
    pub label: String,
    pub value: String,
    pub hint: String,
    pub kind: InputKind,
    pub options: Vec<Named>,
    pub only: Vec<Only>,
}

#[uniffi::remote(Record)]
pub struct Outcome {
    pub text: Option<String>,
    pub place: Option<String>,
    pub thread: Option<String>,
    pub link: Option<String>,
    pub copy: Option<String>,
    pub ask: Option<Action>,
}
