use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Global, Task};
use shed_ui_client::{Letter, Link, Session};
use shed_ui_core::{Command, Reply};
use tokio::sync::Notify;

use super::paper::{Kept, SENT, SIDE, answered, paper, put};
use super::returned::{Back, give_back};

const ON_ITS_WAY: &str = "It is already on its way";
const PAUSE: Duration = Duration::from_millis(30);

/// The one connection that messages are sent through. Two would mix up their order.
pub struct Line {
    session: Arc<Session>,
    wake: Arc<Notify>,
}

/// The messages that no answer came for yet. They belong to the app, and its windows only show them.
#[derive(Default)]
pub struct Posts {
    line: Option<Arc<Session>>,
    from: BTreeMap<String, String>,
    waiting: BTreeSet<String>,
    letters: Vec<Letter>,
}

impl Global for Posts {}

impl Line {
    pub(crate) fn open(url: &str, token: &str) -> Result<Self, shed_ui_client::Error> {
        let wake = Arc::new(Notify::new());
        let changed = Arc::clone(&wake);
        let session = Arc::new(Session::open_waiting(url, token, move || changed.notify_one())?);
        Ok(Self { session, wake })
    }
}

pub(crate) fn has_line(cx: &App) -> bool {
    cx.try_global::<Posts>().is_some_and(|posts| posts.line.is_some())
}

pub(crate) fn keep_line(Line { session, wake }: Line, cx: &mut App) {
    if has_line(cx) {
        return;
    }
    cx.default_global::<Posts>().line = Some(session);
    cx.spawn(async move |cx| {
        loop {
            wake.notified().await;
            cx.update(look);
            cx.background_executor().timer(PAUSE).await;
        }
    })
    .detach();
}

/// A window reached the service again, so the line need not wait for its next try.
pub fn hurry(cx: &App) {
    let line = cx.try_global::<Posts>().and_then(|posts| posts.line.as_ref());
    if let Some(line) = line.filter(|line| line.link() == Link::Offline) {
        line.retry();
    }
}

fn of(letters: &[Letter], from: &BTreeMap<String, String>, draft: Option<&str>) -> Vec<Letter> {
    let own = |letter: &&Letter| draft.is_some() && from.get(&letter.id).map(String::as_str) == draft;
    letters.iter().filter(own).cloned().collect()
}

fn over(waiting: &BTreeSet<String>, letters: &[Letter]) -> (Vec<String>, Vec<(String, String)>) {
    let there = |id: &String| letters.iter().any(|l| l.id == *id);
    let arrived = waiting.iter().filter(|id| !there(id)).cloned().collect();
    let refused = letters.iter().filter(|l| waiting.contains(&l.id));
    let refused = refused.filter_map(|l| Some((l.id.clone(), l.refused.clone()?)));
    (arrived, refused.collect())
}

fn record(once: &str, cx: &mut App) -> Option<Kept> {
    paper(cx).get(&format!("{SENT}{once}")).cloned()
}

/// Send a message, or let it wait while the service is away. It is in the line when this returns, so what is sent later arrives later. `once` is the name of its record on the disk.
pub fn post(once: String, command: Command, cx: &mut App) -> Task<Result<Option<Reply>, String>> {
    let from = record(&once, cx).map_or_default(|kept| kept.to);
    let posts = cx.default_global::<Posts>();
    posts.from.insert(once.clone(), from);
    let line = posts.line.as_ref();
    let asked = line.map(|line| line.post_as(once.clone(), command, Vec::new()));
    cx.spawn(async move |cx| {
        let done = match asked {
            Some(asked) => asked.await.map_err(|e| e.to_string()),
            None => Err("The service is not running yet".to_owned()),
        };
        cx.update(|cx| {
            let posts = cx.default_global::<Posts>();
            if matches!(done, Ok(None)) {
                posts.waiting.insert(once);
            } else {
                posts.from.remove(&once);
            }
            look(cx);
        });
        done
    })
}

/// See what became of the messages that wait.
pub fn look(cx: &mut App) {
    let Some(posts) = cx.try_global::<Posts>() else { return };
    let letters = posts.line.as_ref().map_or_default(|line| line.letters());
    let (arrived, refused) = over(&posts.waiting, &letters);
    if letters == posts.letters && arrived.is_empty() && refused.is_empty() {
        return;
    }
    let posts = cx.default_global::<Posts>();
    posts.letters = letters;
    for once in arrived {
        let posts = cx.default_global::<Posts>();
        posts.waiting.remove(&once);
        posts.from.remove(&once);
        answered(&once, cx);
    }
    for (once, why) in refused {
        if let Ok((kept, _)) = take_back(&once, cx) {
            bring_home(kept, Some(why), cx);
        }
    }
}

/// Those that wait and came from this draft, the oldest first.
pub fn letters(cx: &App, draft: Option<&str>) -> Vec<Letter> {
    let posts = cx.try_global::<Posts>();
    posts.map_or_default(|posts| of(&posts.letters, &posts.from, draft))
}

/// Take a message back that did not leave yet, with what it asked for. The caller gives it its place and then calls [`settled`].
pub fn take_back(once: &str, cx: &mut App) -> Result<(Kept, Command), String> {
    let line = cx.default_global::<Posts>().line.clone();
    let taken = line.and_then(|line| line.take_back(once).transpose());
    let letter = taken.unwrap_or_else(|| Err(shed_ui_client::Error::Refused(ON_ITS_WAY.into())));
    let letter = letter.map_err(|e| e.to_string())?;
    let posts = cx.default_global::<Posts>();
    posts.waiting.remove(once);
    posts.letters.retain(|l| l.id != once);
    let to = posts.from.remove(once).unwrap_or_default();
    let kept = record(once, cx).unwrap_or_else(|| Kept {
        key: format!("{SENT}{once}"),
        text: letter.text().unwrap_or_default().to_owned(),
        to,
        ..Kept::default()
    });
    Ok((kept, letter.command))
}

/// The message has another place now, which goes to the disk in the same step as the end of its record.
pub fn settled(kept: &Kept, cx: &mut App) {
    answered(kept.key.strip_prefix(SENT).unwrap_or_default(), cx);
}

pub(crate) fn bring_home(kept: Kept, why: Option<String>, cx: &mut App) {
    let sent = kept.clone();
    if kept.to.starts_with(SIDE) && paper(cx).get(&kept.to).is_none() {
        let holds = !shed_ui_core::keys::within(&kept.text).is_empty();
        let key = kept.to.clone();
        put(
            Kept {
                key,
                to: String::new(),
                ..kept
            },
            holds,
            cx,
        );
    } else {
        let back = Back {
            thread: Some(kept.to).filter(|to| !to.starts_with(SIDE)),
            text: kept.text,
            files: kept.files,
            why,
            ..Back::default()
        };
        give_back(back, cx);
    }
    settled(&sent, cx);
}

#[cfg(test)]
mod tests {
    use shed_ui_core::ThreadCall;
    use shed_ui_core::call::StartThread;

    use super::*;

    #[test]
    fn a_message_is_over_when_it_arrived_or_was_refused_and_not_while_it_waits() {
        let letter = |id: &str, refused: Option<&str>| Letter {
            id: id.into(),
            command: ThreadCall::Seen { thread: "t".into() }.into(),
            files: Vec::new(),
            refused: refused.map(str::to_owned),
            begun: false,
        };
        let waiting = ["a", "b", "c"].map(str::to_owned).into();
        let letters = [
            letter("b", None),
            letter("c", Some("gone")),
            letter("d", Some("not ours")),
        ];
        let (arrived, refused) = over(&waiting, &letters);
        assert_eq!(arrived, ["a"]);
        assert_eq!(refused, [("c".to_owned(), "gone".to_owned())]);
    }

    #[test]
    fn a_waiting_message_shows_only_at_the_draft_it_came_from() {
        let letter = |id: &str| Letter {
            id: id.into(),
            command: ThreadCall::Start(StartThread::default()).into(),
            files: Vec::new(),
            refused: None,
            begun: false,
        };
        let all = ["1", "2", "3", "4"].map(letter);
        let from = [("1", "new/a"), ("2", "new/b"), ("3", "aside/new/t")];
        let from = from.map(|(id, key)| (id.to_owned(), key.to_owned())).into();
        let shown = |draft: Option<&str>| of(&all, &from, draft).into_iter().map(|l| l.id).collect::<Vec<_>>();
        assert_eq!(
            (shown(Some("new/a")), shown(Some("new/b"))),
            (vec!["1".into()], vec!["2".into()])
        );
        assert_eq!(shown(Some("aside/new/t")), ["3"]);
        assert!(shown(Some("new/")).is_empty() && shown(Some("t")).is_empty() && shown(None).is_empty());
    }
}
