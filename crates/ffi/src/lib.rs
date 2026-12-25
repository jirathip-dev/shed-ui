uniffi::setup_scaffolding!();

mod glass;
mod leaf;
mod shapes;
mod sheet;
mod spoken;
mod strains;
mod waiting;
mod work;

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

use shed_ui_client::{Link, Session};
use shed_ui_core::aim::{self, Aimed};
use shed_ui_core::applet::Told;
use shed_ui_core::call::{Commit, Paired};
use shed_ui_core::diff::{self, File, Line};
use shed_ui_core::face::{self, Face};
use shed_ui_core::graph::Graph;
use shed_ui_core::highlight::{self, Token};
use shed_ui_core::keys;
use shed_ui_core::markdown::{self, Block, Span};
use shed_ui_core::mention::{self, Said};
use shed_ui_core::store::Sections;
use shed_ui_core::tex::{self, Math};
use shed_ui_core::timeline::{self, Noise, Row};
use shed_ui_core::{
    Approval, Board, Cell, Choice, Command, Device, Entry, Git, Glass, Hit, Named, Offer, Outcome, Port, Project,
    Reply, Snapshot, Thread, Tool, fmt as text, sketch, web,
};

pub use leaf::{FileRuns, LineRun, action_on_file, action_on_line};
pub use sheet::{Fact, Part, Sheet, Stop, stops};
pub use spoken::Spoken;
pub use waiting::{Packed, Waiting};
pub use work::{
    folder_name, linked_name, news, project_folders, project_scripts, project_starts, pull_place, repo_id, thread_link,
    thread_runs, unfinished, worker,
};

/// Why a call failed; its text is what the user reads.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
#[uniffi(flat_error)]
pub enum Trouble {
    Unpaired(String),
    Offline(String),
    Refused(String),
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unpaired(why) | Self::Offline(why) | Self::Refused(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Trouble {}

impl From<shed_ui_client::Error> for Trouble {
    fn from(e: shed_ui_client::Error) -> Self {
        let why = e.to_string();
        match e {
            shed_ui_client::Error::Unpaired => Self::Unpaired(why),
            shed_ui_client::Error::Offline(_) => Self::Offline(why),
            shed_ui_client::Error::Refused(_) => Self::Refused(why),
        }
    }
}

/// What a command answers. An opened thread is read with [`Connection::thread`] instead.
#[derive(Debug, Clone, uniffi::Enum)]
#[expect(clippy::large_enum_variant, reason = "Swift gets this shape, and answers are few")]
pub enum Answer {
    Applet { told: Told },
    Boards { boards: Vec<Board> },
    Code { code: String, expires: u64 },
    Commits { commits: Vec<Commit> },
    Devices { devices: Vec<Device> },
    Done,
    Entries { entries: Vec<Entry> },
    Git { git: Git },
    Glasses { glasses: Vec<Glass> },
    Hits { hits: Vec<Hit> },
    Names { names: Vec<String> },
    Offers { offers: Vec<Offer> },
    Outcome { outcome: Outcome },
    Page { page: Sheet },
    Ports { ports: Vec<Port> },
    Project { project: Project },
    Prompt { text: String, files: Vec<String> },
    Terminal { terminal: String },
    Text { text: String },
    Thread { thread: Box<Thread> },
}

impl From<Reply> for Answer {
    fn from(reply: Reply) -> Self {
        match reply {
            Reply::Applet { told } => Self::Applet { told },
            Reply::Boards { boards } => Self::Boards { boards },
            Reply::Code { code, expires } => Self::Code { code, expires },
            Reply::Commits { commits } => Self::Commits { commits },
            Reply::Devices { devices } => Self::Devices { devices },
            Reply::Done | Reply::Detail { .. } => Self::Done,
            Reply::Entries { entries } => Self::Entries { entries },
            Reply::Git { git } => Self::Git { git },
            Reply::Glasses { glasses } => Self::Glasses { glasses },
            Reply::Hits { hits } => Self::Hits { hits },
            Reply::Names { names } => Self::Names { names },
            Reply::Offers { offers } => Self::Offers { offers },
            Reply::Outcome { outcome } => Self::Outcome { outcome },
            Reply::Page { page } => Self::Page { page: (*page).into() },
            Reply::Ports { ports } => Self::Ports { ports },
            Reply::Project { project } => Self::Project { project: *project },
            Reply::Prompt { text, files } => Self::Prompt { text, files },
            Reply::Terminal { terminal } => Self::Terminal { terminal },
            Reply::Text { text } => Self::Text { text },
            Reply::Thread { thread } => Self::Thread { thread },
        }
    }
}

/// An open thread, ready to show.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Conversation {
    pub thread: Thread,
    pub rows: Vec<Row>,
    pub approval: Option<Approval>,
    pub modes: Vec<Named>,
    pub mode: Option<String>,
    pub commands: Vec<Named>,
    pub terminals: Vec<String>,
    pub queued: Vec<String>,
}

/// A terminal's visible screen.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Screen {
    pub cursor_row: u16,
    pub cursor_col: u16,
    pub lines: Vec<Vec<Cell>>,
}

/// A coloured piece of code.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Piece {
    pub token: Token,
    pub text: String,
}

/// An approval's answers, and whether they are too long to sit side by side.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Answers {
    pub heading: String,
    pub options: Vec<Choice>,
    pub long: bool,
}

/// Told whenever anything changed, on a background thread.
#[uniffi::export(with_foreign)]
pub trait Listener: Send + Sync {
    fn changed(&self);
}

/// The live connection to one service.
#[derive(uniffi::Object)]
pub struct Connection {
    session: Session,
}

#[uniffi::export]
impl Connection {
    #[uniffi::constructor]
    #[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
    pub fn open(url: String, token: String, folder: String, listener: Arc<dyn Listener>) -> Result<Self, Trouble> {
        let session = Session::open_kept(&url, &token, Path::new(&folder), move || listener.changed())?;
        Ok(Self { session })
    }

    /// Write down what is known now, to read it when the service cannot be reached.
    pub fn keep(&self) {
        self.session.keep();
    }

    /// Do it now, or keep it until the service is back. Without an answer it waits.
    pub async fn post(&self, command: Command, files: Vec<Packed>) -> Result<Option<Answer>, Trouble> {
        let files = files.into_iter().map(Into::into).collect();
        Ok(self.session.post(command, files).await?.map(Into::into))
    }

    /// What waits for the service, the oldest first.
    pub fn waiting(&self) -> Vec<Waiting> {
        self.session.letters().iter().map(Into::into).collect()
    }

    /// Take back something that waits.
    pub fn take_back(&self, id: &str) {
        self.session.take_back(id);
    }

    /// Ask the service for something.
    pub async fn ask(&self, command: Command) -> Result<Answer, Trouble> {
        Ok(self.session.ask(command).await?.into())
    }

    /// Send a file for a prompt to take along. Returns what the prompt names it by.
    pub async fn upload(&self, name: String, bytes: Vec<u8>) -> Result<String, Trouble> {
        Ok(self.session.upload(&name, bytes).await?)
    }

    /// The bytes of a sent file.
    pub async fn download(&self, upload: String) -> Result<Vec<u8>, Trouble> {
        Ok(self.session.download(&upload).await?)
    }

    /// The bytes of a file in a thread's folder.
    pub async fn file(&self, thread: String, path: String) -> Result<Vec<u8>, Trouble> {
        Ok(self.session.file(&thread, &path).await?)
    }

    /// The address on this device that shows `address`, by way of the service when it names a server there.
    pub async fn reach(&self, address: String) -> Result<String, Trouble> {
        match web::local_port(&address) {
            Some(port) => Ok(web::with_port(&address, self.session.tunnel(port).await?)),
            None => Ok(address),
        }
    }

    pub fn link(&self) -> Link {
        self.session.link()
    }

    pub fn retry(&self) {
        self.session.retry();
    }

    pub fn snapshot(&self) -> Snapshot {
        self.session.store().snapshot.clone()
    }

    #[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
    pub fn sections(&self, query: &str, project: Option<String>) -> Sections {
        self.session.store().sections(query, project.as_deref())
    }

    /// The groups that a thread can join.
    pub fn groups(&self) -> Vec<String> {
        self.session.store().groups()
    }

    /// The side chats of a thread, the newest first.
    pub fn asides(&self, thread: &str) -> Vec<Thread> {
        self.session.store().asides(thread)
    }

    /// The thread, once `OpenThread` has loaded it. `unfolded` holds the ids of the rows the reader opened.
    pub fn thread(&self, id: &str, unfolded: Vec<u64>, noise: Noise) -> Option<Conversation> {
        let store = self.session.store();
        let detail = store.details.get(id)?;
        let unfolded: BTreeSet<u64> = unfolded.into_iter().collect();
        Some(Conversation {
            thread: detail.thread.clone(),
            rows: timeline::rows(&detail.items, &unfolded, noise),
            approval: detail.approval.clone(),
            modes: detail.modes.clone(),
            mode: detail.mode.clone(),
            commands: detail.commands.clone(),
            terminals: detail.terminals.clone(),
            queued: detail.queued.clone(),
        })
    }

    pub fn close(&self, thread: &str) {
        self.session.close(thread);
    }

    pub fn screen(&self, terminal: &str) -> Option<Screen> {
        let store = self.session.store();
        let screen = store.screens.get(terminal)?;
        Some(Screen {
            cursor_row: screen.cursor.0,
            cursor_col: screen.cursor.1,
            lines: screen.lines.clone(),
        })
    }
}

/// Trade a pairing code for this device's token. It waits for the network, so call it off the main thread.
#[uniffi::export]
pub fn pair(url: &str, code: &str, name: &str) -> Result<Paired, Trouble> {
    Ok(shed_ui_client::pair(url, code, name)?)
}

#[uniffi::export]
#[must_use]
pub fn markdown_blocks(text: &str) -> Vec<Block> {
    markdown::parse(text)
}

/// The parts of a formula.
#[uniffi::export]
#[must_use]
pub fn formula_parts(tex: &str) -> Vec<Math> {
    tex::read(tex)
}

/// How many lines of type the highest of these parts is.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn formula_lines(items: Vec<Math>) -> u32 {
    tex::most(&items)
}

/// Where a run of text leads.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn span_link(span: Span) -> Option<String> {
    aim::of(&span)
}

/// The file that a link of a message leads to.
#[uniffi::export]
#[must_use]
pub fn file_link(link: &str) -> Option<Aimed> {
    aim::file(link)
}

#[uniffi::export]
#[must_use]
pub fn may_be_ours(link: &str) -> bool {
    aim::may_be_ours(link)
}

#[uniffi::export]
#[must_use]
pub fn diff_files(text: &str, calm: bool) -> Vec<File> {
    let files = diff::parse(text);
    if calm { diff::calm(files) } else { files }
}

/// The lines an edit replaced.
#[uniffi::export]
#[must_use]
pub fn edit_lines(before: &str, after: &str) -> Vec<Line> {
    diff::replaced(before, after)
}

/// Code split into lines of coloured pieces; `name` is a file name or a language.
#[uniffi::export]
#[must_use]
pub fn code_lines(name: &str, code: &str) -> Vec<Vec<Piece>> {
    let language = highlight::language(name);
    let pieces = |line| {
        highlight::line(language, line).into_iter().map(|(token, text)| Piece {
            token,
            text: text.to_owned(),
        })
    };
    code.lines().map(|line| pieces(line).collect()).collect()
}

#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn approval_answers(approval: Approval) -> Answers {
    let (options, long) = approval.answers();
    Answers {
        heading: approval.heading().to_owned(),
        options,
        long,
    }
}

/// The numbers of a chart as a Markdown table.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn chart_table(chart: Graph) -> String {
    chart.table()
}

#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn tool_ended(tool: Tool) -> bool {
    timeline::ended(&tool)
}

#[uniffi::export]
#[must_use]
pub fn ago(now: u64, then: u64) -> String {
    text::ago(now, then)
}

#[uniffi::export]
#[must_use]
pub fn since(now: u64, then: u64) -> String {
    text::since(now, then)
}

/// A prompt in pieces, so that its links read as their names.
#[uniffi::export]
#[must_use]
pub fn said(text: &str) -> Vec<Said> {
    mention::said(text)
}

/// Whether pasted text is attached as a file.
#[uniffi::export]
#[must_use]
pub fn is_long_paste(text: &str) -> bool {
    text.len() >= mention::LONG_PASTE
}

/// Whether a key, token or password stands in a text.
#[uniffi::export]
#[must_use]
pub fn holds_key(text: &str) -> bool {
    !keys::within(text).is_empty()
}

/// A name for a pasted text that is not among those attached already.
#[uniffi::export]
#[must_use]
pub fn pasted_name(taken: &[String]) -> String {
    mention::pasted_name(taken)
}

/// Text as a quote that an answer can follow.
#[uniffi::export]
#[must_use]
pub fn quoted(text: &str) -> String {
    text::quoted(text)
}

/// The file name in what an upload answered.
#[uniffi::export]
#[must_use]
pub fn upload_name(upload: &str) -> String {
    text::upload_name(upload).to_owned()
}

#[uniffi::export]
#[must_use]
pub fn is_picture(name: &str) -> bool {
    text::is_picture(name)
}

/// Whether a form asks for this field, seen from what is filled in so far.
#[uniffi::export]
#[must_use]
pub fn is_asked(input: &shed_ui_core::Input, filled: &[shed_ui_core::Arg]) -> bool {
    input.asked(filled)
}

/// Whether a file with this name holds text that can be read and changed.
#[uniffi::export]
#[must_use]
pub fn is_text(name: &str) -> bool {
    face::is_text(name)
}

/// Whether a file with this name is an archive that can be looked into.
#[uniffi::export]
#[must_use]
pub fn is_pack(name: &str) -> bool {
    Face::of(name) == Face::Pack
}

/// Whether a file with this name is more than its text, such as a table or a page.
#[uniffi::export]
#[must_use]
pub fn is_drawn(name: &str) -> bool {
    !matches!(Face::of(name), Face::Prose | Face::Code)
}

#[uniffi::export]
#[must_use]
pub fn is_prose(name: &str) -> bool {
    text::is_prose(name)
}

#[uniffi::export]
#[must_use]
pub fn duration(secs: u64) -> String {
    text::duration(secs)
}

#[uniffi::export]
#[must_use]
pub fn monogram(name: &str) -> String {
    text::monogram(name)
}

#[uniffi::export]
#[must_use]
pub fn tint(name: &str, count: u32) -> u32 {
    text::tint(name, count)
}

#[uniffi::export]
#[must_use]
pub fn agent_name(id: &str) -> String {
    text::agent_name(id)
}

/// The web address a person means by what they typed.
#[uniffi::export]
#[must_use]
pub fn web_address(typed: &str) -> Option<String> {
    web::address(typed)
}

/// The whole page to load for the HTML an agent made.
#[uniffi::export]
#[must_use]
pub fn sketch_document(html: &str, dark: bool) -> String {
    sketch::document(html, dark)
}

/// Script that gives how high that page is.
#[uniffi::export]
#[must_use]
pub fn sketch_high() -> String {
    sketch::HIGH.to_owned()
}

/// Script that lets a finger choose an element of a page.
#[uniffi::export]
#[must_use]
pub fn pick_script() -> String {
    web::PICK.to_owned()
}

/// Script that lets a finger mark a part of the page.
#[must_use]
#[uniffi::export]
pub fn mark_script() -> String {
    web::MARK.to_owned()
}

/// Left, top, width and height of a marked part, and what to say of it.
#[derive(uniffi::Record)]
pub struct MarkedPart {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub text: String,
}

/// What a marked part left.
#[must_use]
#[uniffi::export]
pub fn marked_part(said: &str) -> Option<MarkedPart> {
    let web::Marked { rect, text } = web::marked(said)?;
    let [left, top, width, height] = rect;
    Some(MarkedPart {
        left,
        top,
        width,
        height,
        text,
    })
}

/// Script that gives the chosen element's description, or nothing yet.
#[uniffi::export]
#[must_use]
pub fn picked_script() -> String {
    web::PICKED.to_owned()
}

#[cfg(test)]
mod tests {
    use super::{Piece, Token, code_lines};

    #[test]
    fn code_keeps_every_character_across_its_pieces() {
        let code = "fn main() {\n    let a = \"b\"; // c\n}";
        let lines = code_lines("src/main.rs", code);
        let joined: Vec<String> = lines
            .iter()
            .map(|line| line.iter().map(|p| p.text.as_str()).collect())
            .collect();
        assert_eq!(joined.join("\n"), code);
        let keyword = Piece {
            token: Token::Keyword,
            text: "fn".into(),
        };
        assert_eq!(lines.first().and_then(|l| l.first()), Some(&keyword));
    }
}
