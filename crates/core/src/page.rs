use serde::{Deserialize, Serialize};

use crate::graph::Graph;
use crate::model::Named;
use crate::patch::Patch;

/// A screen the service describes and both apps draw the same way.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    pub place: String,
    pub title: String,
    pub about: String,
    pub back: Option<String>,
    pub tabs: Vec<Tab>,
    pub actions: Vec<Action>,
    pub blocks: Vec<Block>,
    /// Seconds after which it is worth reading again; 0 when only a change matters.
    pub refresh: u32,
}

/// A sibling of the page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    pub name: String,
    pub place: String,
    pub on: bool,
}

/// One part of a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "block", rename_all = "snake_case")]
pub enum Block {
    Section { title: String, about: String },
    Row(Row),
    Markdown { text: String },
    Code { text: String },
    Bars { title: String, bars: Vec<Bar> },
    Chart(Graph),
    Diff(Patch),
    Empty { text: String },
}

/// One column of a bar chart.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bar {
    pub name: String,
    pub value: u64,
    pub label: String,
}

/// The meaning of a colour.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Plain,
    Good,
    Warn,
    Bad,
    Info,
}

/// What a row is about; each app has its own drawing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Glyph {
    #[default]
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

/// A small label beside a title.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub text: String,
    pub tone: Tone,
}

/// A line that says something and may lead somewhere.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Row {
    pub glyph: Glyph,
    pub tone: Tone,
    pub title: String,
    pub about: String,
    pub side: String,
    pub tags: Vec<Tag>,
    pub place: Option<String>,
    pub thread: Option<String>,
    pub link: Option<String>,
    /// How full something is, in percent.
    pub meter: Option<u32>,
    /// The agent it is about, whose icon stands instead of the glyph.
    #[serde(default)]
    pub agent: Option<String>,
    pub actions: Vec<Action>,
}

impl Row {
    #[must_use]
    pub fn of(agent: &str, title: impl Into<String>) -> Self {
        Self::of_any(Some(agent), title)
    }

    /// The same, when an agent was chosen.
    #[must_use]
    pub fn of_any(agent: Option<&str>, title: impl Into<String>) -> Self {
        Self {
            agent: agent.map(str::to_owned),
            ..Self::new(Glyph::Agent, title)
        }
    }

    #[must_use]
    pub fn new(glyph: Glyph, title: impl Into<String>) -> Self {
        Self {
            glyph,
            title: title.into(),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn about(mut self, about: impl Into<String>) -> Self {
        self.about = about.into();
        self
    }

    #[must_use]
    pub fn side(mut self, side: impl Into<String>) -> Self {
        self.side = side.into();
        self
    }

    #[must_use]
    pub const fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    #[must_use]
    pub fn tag(mut self, text: impl Into<String>, tone: Tone) -> Self {
        self.tags.push(Tag {
            text: text.into(),
            tone,
        });
        self
    }

    #[must_use]
    pub fn to(mut self, place: impl Into<String>) -> Self {
        self.place = Some(place.into());
        self
    }

    #[must_use]
    pub fn act(mut self, action: Action) -> Self {
        self.actions.push(action);
        self
    }
}

impl From<Row> for Block {
    fn from(row: Row) -> Self {
        Self::Row(row)
    }
}

/// Something a person can do on a page, after its question and its form.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Action {
    pub name: String,
    pub act: String,
    pub args: Vec<Arg>,
    pub tone: Tone,
    pub confirm: Option<String>,
    pub inputs: Vec<Input>,
}

impl Action {
    #[must_use]
    pub fn new(name: impl Into<String>, act: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            act: act.into(),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn arg(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.args.push(Arg {
            key: key.into(),
            value: value.into(),
        });
        self
    }

    #[must_use]
    pub const fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    #[must_use]
    pub fn confirm(mut self, question: impl Into<String>) -> Self {
        self.confirm = Some(question.into());
        self
    }

    #[must_use]
    pub fn input(mut self, input: Input) -> Self {
        self.inputs.push(input);
        self
    }
}

/// A named value of an action.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arg {
    pub key: String,
    pub value: String,
}

/// How a form field is filled in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputKind {
    #[default]
    Line,
    Text,
    Secret,
    Switch,
    Choice,
    Many,
}

/// A field that is asked for only while another has one of these values.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Only {
    pub key: String,
    pub values: Vec<String>,
}

/// One field of an action's form.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Input {
    pub key: String,
    pub label: String,
    pub value: String,
    pub hint: String,
    pub kind: InputKind,
    pub options: Vec<Named>,
    pub only: Vec<Only>,
}

/// The value of a [`InputKind::Many`] field after a tap on the option `id`.
#[must_use]
pub fn toggled(value: &str, id: &str) -> String {
    let on = value.split(',').any(|v| v == id);
    let left = value.split(',').filter(|v| !v.is_empty() && *v != id);
    left.chain((!on).then_some(id)).collect::<Vec<_>>().join(",")
}

impl Input {
    #[must_use]
    pub fn new(key: impl Into<String>, label: impl Into<String>, kind: InputKind) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            kind,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn choice(
        key: impl Into<String>,
        label: impl Into<String>,
        options: impl IntoIterator<Item = (String, String)>,
    ) -> Self {
        let mut input = Self::new(key, label, InputKind::Choice);
        input.options = options.into_iter().map(|(id, name)| Named { id, name }).collect();
        input.value = input.options.first().map_or_default(|o| o.id.clone());
        input
    }

    #[must_use]
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }

    /// Ask for it only while the field `key` has one of `values`.
    #[must_use]
    pub fn only(mut self, key: &str, values: &[&str]) -> Self {
        self.only.push(Only {
            key: key.to_owned(),
            values: values.iter().map(|v| (*v).to_owned()).collect(),
        });
        self
    }

    /// Whether to ask for it, seen from what is filled in so far.
    #[must_use]
    pub fn asked(&self, filled: &[Arg]) -> bool {
        self.only.iter().all(|only| {
            let now = filled.iter().rfind(|a| a.key == only.key);
            now.is_none_or(|a| only.values.contains(&a.value))
        })
    }

    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }
}

/// What an action led to; the page is read again unless there is somewhere to go.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Outcome {
    pub text: Option<String>,
    pub place: Option<String>,
    pub thread: Option<String>,
    pub link: Option<String>,
    /// What the app puts on the clipboard.
    pub copy: Option<String>,
    /// What to ask next.
    pub ask: Option<Action>,
}

/// A page the menus offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    pub group: &'static str,
    pub name: &'static str,
    /// What it is for, in one line.
    pub about: &'static str,
    /// What else a search finds it by.
    pub words: &'static str,
    pub glyph: Glyph,
    pub place: &'static str,
    /// The pages it holds, its own one first; none when it is only one.
    pub parts: &'static [Part],
    /// Whether it is under More.
    pub more: bool,
}

/// One of the pages that share an entry of the menus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub name: &'static str,
    pub place: &'static str,
    pub words: &'static str,
}

impl Part {
    pub(crate) const fn new(name: &'static str, place: &'static str, words: &'static str) -> Self {
        Self { name, place, words }
    }
}

impl Stop {
    #[must_use]
    pub const fn new(group: &'static str, name: &'static str, glyph: Glyph, place: &'static str) -> Self {
        Self {
            group,
            name,
            about: "",
            words: "",
            glyph,
            place,
            parts: &[],
            more: false,
        }
    }

    #[must_use]
    pub const fn about(mut self, about: &'static str) -> Self {
        self.about = about;
        self
    }

    #[must_use]
    pub const fn words(mut self, words: &'static str) -> Self {
        self.words = words;
        self
    }

    pub(crate) const fn parts(mut self, parts: &'static [Part]) -> Self {
        self.parts = parts;
        self
    }

    pub(crate) const fn more(mut self) -> Self {
        self.more = true;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Arg, Block, Glyph, Input, InputKind, Row, Tone, toggled};

    #[test]
    fn a_tap_adds_an_option_or_takes_it_away() {
        assert_eq!(toggled("", "1"), "1");
        assert_eq!(toggled("0,2", "1"), "0,2,1");
        assert_eq!(toggled("0,2", "0"), "2");
        assert_eq!(toggled("2", "2"), "");
    }

    #[test]
    fn a_field_is_asked_for_while_the_others_fit() {
        let input = Input::new("time", "Time", InputKind::Line)
            .only("when", &["daily"])
            .only("run", &[""]);
        let with = |when: &str, run: &str| {
            let arg = |key: &str, value: &str| Arg {
                key: key.into(),
                value: value.into(),
            };
            input.asked(&[arg("when", when), arg("run", run)])
        };
        assert!(with("daily", "") && !with("once", "") && !with("daily", "x"));
        assert!(input.asked(&[]));
    }

    #[test]
    fn a_row_travels_as_flat_json_and_a_choice_starts_on_its_first_option() {
        let input = Input::choice("how", "How", [("squash".into(), "Squash".into())]);
        assert_eq!(input.value, "squash");
        let row = Row::new(Glyph::Pull, "Fix login")
            .tag("Open", Tone::Good)
            .to("pull/o/r/1")
            .act(Action::new("Merge", "pull.merge").arg("number", "1").input(input));
        let block = Block::from(row);
        let json = serde_json::to_string(&block).unwrap_or_default();
        assert!(json.contains(r#""block":"row""#), "{json}");
        assert_eq!(serde_json::from_str::<Block>(&json).ok(), Some(block));
    }
}
