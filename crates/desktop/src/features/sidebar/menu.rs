use gpui::prelude::*;
use gpui::{ClickEvent, ClipboardItem, Context, Div, SharedString, Stateful, div, px};
use shed_ui_core::{Action, Command, ProjectCall, Pull, Reply, Thread, ThreadCall};
use shed_ui_kit::{Icon, Theme, icon, item, menu, menu_label, rule};

use super::Sidebar;
use super::dialogs::Delete;
use super::lines::{leaving, placeable};
use super::nap::Nap;
use super::relocate::Relocate;
use super::row::{groups_menu, pulls_menu};
use crate::base::apart::own_window;
use crate::base::here::{View, Wish};
use crate::base::look::pull_color;
use crate::base::naming::{Naming, Words};
use crate::base::part::Asks;
use crate::base::text::{now, safe};

const SNOOZES: [(&str, &str, u64); 3] = [
    ("snooze-hour", "Snooze for an hour", 1),
    ("snooze-day", "Snooze for a day", 24),
    ("snooze-week", "Snooze for a week", 168),
];

impl Sidebar {
    pub(super) fn press(&mut self, id: &str, event: &ClickEvent, cx: &mut Context<Self>) {
        let keys = event.modifiers();
        if self.far(id) {
            self.picked.clear();
            self.show(self.view_for(id), cx);
        } else if keys.platform {
            if !self.picked.remove(id) {
                self.picked.insert(id.to_owned());
            }
        } else if keys.shift {
            let here = self.here.read(cx);
            let all: Vec<&Thread> = self.in_sight().filter(|t| t.elsewhere.is_none()).collect();
            let place = |id: Option<&str>| all.iter().position(|x| Some(x.id.as_str()) == id);
            if let (Some(a), Some(b)) = (place(here.thread_id()), place(Some(id))) {
                let range = all.get(a.min(b)..=a.max(b)).unwrap_or_default();
                self.picked = range.iter().map(|x| x.id.clone()).collect();
            }
        } else {
            self.picked.clear();
            self.show(View::Thread(id.to_owned()), cx);
        }
        cx.notify();
    }

    pub(super) fn chosen(&self, thread: &Thread) -> Vec<Thread> {
        if !self.picked.contains(&thread.id) {
            return vec![thread.clone()];
        }
        self.listed().filter(|t| self.picked.contains(&t.id)).cloned().collect()
    }

    pub(super) fn mover(
        key: &'static str,
        glyph: Icon,
        name: &'static str,
        said: &'static str,
        threads: &[Thread],
        call: impl Fn(String) -> ThreadCall + 'static,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let threads = threads.to_vec();
        item(key, Some(glyph), name, false, cx).on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.no_menu(cx);
            let calls: Vec<Command> = threads.iter().map(|t| call(t.id.clone()).into()).collect();
            this.shelve(&threads, said, calls, window, cx);
        }))
    }

    fn snooze_items(threads: &[Thread], cx: &Context<Self>) -> Vec<Stateful<Div>> {
        if threads.is_empty() {
            return Vec::new();
        }
        if threads.iter().all(|t| t.snoozed.is_some()) {
            let wake = |thread| ThreadCall::Snooze { thread, until: None };
            return vec![Self::mover("wake", Icon::Moon, "Wake now", "", threads, wake, cx)];
        }
        let row = |(key, name, hours): (&'static str, &'static str, u64)| {
            let call = move |thread| ThreadCall::Snooze {
                thread,
                until: Some(now() + hours * 3_600),
            };
            Self::mover(key, Icon::Moon, name, "Snoozed", threads, call, cx)
        };
        let all: Vec<String> = threads.iter().map(|t| t.id.clone()).collect();
        let until = item("snooze-until", Some(Icon::Moon), "Snooze until…", false, cx);
        let until = until.on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.no_menu(cx);
            this.picked.clear();
            Nap::cover(&this.here, all.clone(), window, cx);
        }));
        SNOOZES.into_iter().map(row).chain([until]).collect()
    }

    fn unread(threads: &[Thread], cx: &Context<Self>) -> Stateful<Div> {
        let all: Vec<String> = threads.iter().map(|t| t.id.clone()).collect();
        item("unread", Some(Icon::Bell), "Mark as unread", false, cx).on_click(cx.listener(
            move |this, _, window, cx| {
                cx.stop_propagation();
                this.no_menu(cx);
                this.picked.clear();
                if this
                    .here
                    .read(cx)
                    .thread_id()
                    .is_some_and(|id| all.iter().any(|t| t == id))
                {
                    this.show(View::Draft(None), cx);
                }
                for thread in all.clone() {
                    this.tell(ThreadCall::Unread { thread }, window, cx);
                }
            },
        ))
    }

    fn group_item(thread: &Thread, cx: &Context<Self>) -> Stateful<Div> {
        let to = groups_menu(thread);
        let put = item("group", Some(Icon::Folder), "Put in a group", false, cx);
        put.child(icon(Icon::Right, 11., Theme::of(cx).faint))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_menu(to.clone(), cx);
            }))
    }

    fn home_items(thread: &Thread, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let (moved, path) = (thread.clone(), thread.cwd.clone());
        let relocate = item("relocate", Some(Icon::Right), "Move to project…", false, cx);
        let relocate = relocate.on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.no_menu(cx);
            Relocate::cover(&this.here, moved.clone(), cx);
        }));
        let adopt = item("adopt", Some(Icon::Folder), "Turn into project", false, cx);
        let adopt = adopt.on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.no_menu(cx);
            this.tell(ProjectCall::Add { path: path.clone() }, window, cx);
        }));
        let mut out = Vec::new();
        if !thread.status.busy() {
            out.push(relocate);
        }
        if thread.project.is_none() && !thread.worktree {
            out.push(adopt);
        }
        out
    }

    fn retitle(thread: &Thread, cx: &Context<Self>) -> Stateful<Div> {
        let thread = thread.id.clone();
        item("retitle", Some(Icon::Spark), "Write a new title", false, cx).on_click(cx.listener(
            move |this, _, window, cx| {
                cx.stop_propagation();
                this.no_menu(cx);
                this.notice("Writing a new title", false, cx);
                this.tell(ThreadCall::Retitle { thread: thread.clone() }, window, cx);
            },
        ))
    }

    fn handy_items(thread: &Thread, cx: &Context<Self>) -> [Stateful<Div>; 2] {
        let (id, link) = (thread.id.clone(), thread.link());
        let fork = cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            this.no_menu(cx);
            let (thread, item) = (id.clone(), None);
            this.ask(ThreadCall::Fork { thread, item }, window, cx, |this, reply, _, cx| {
                if let Reply::Thread { thread } = reply {
                    this.show(View::Thread(thread.id), cx);
                }
            });
        });
        let copy = cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.no_menu(cx);
            cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
        });
        [
            item("fork", Some(Icon::Branch), "Fork", false, cx).on_click(fork),
            item("link", Some(Icon::Copy), "Copy link", false, cx).on_click(copy),
        ]
    }

    fn pull_row(key: &'static str, name: String, pull: &Pull, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let state = pull.state.clone().unwrap_or_default();
        let color = pull_color(&state, &t);
        let (place, link) = (pull.place.clone(), pull.link.clone());
        item(
            SharedString::from(format!("{key}-{link}")),
            Some(Icon::Pull),
            name,
            false,
            cx,
        )
        .child(div().flex_none().text_size(px(12.)).text_color(color).child(state))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.no_menu(cx);
            match &place {
                Some(place) => this.go(place.clone(), cx),
                None if safe(&link) => cx.open_url(&link),
                None => {}
            }
        }))
    }

    pub(super) fn pull_list(thread: &Thread, cx: &Context<Self>) -> Div {
        let pulls = thread.pulls();
        let row = |pull: &Pull| Self::pull_row("pull", format!("{} {}", pull.name, pull.title), pull, cx);
        let rows = pulls.iter().map(row);
        let list = div()
            .id("pull-list")
            .flex()
            .flex_col()
            .max_h(px(360.))
            .overflow_y_scroll()
            .children(rows);
        menu(330., cx).child(menu_label("Pull requests", cx)).child(list)
    }

    fn pull_items(thread: &Thread, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let pulls = thread.pulls();
        if let [one] = pulls.as_slice() {
            return Some(Self::pull_row("open", format!("Open {}", one.name), one, cx));
        }
        let (count, to) = (pulls.len(), pulls_menu(thread));
        let all = item("pulls", Some(Icon::Pull), format!("{count} pull requests"), false, cx);
        (count > 0).then(|| {
            all.child(icon(Icon::Right, 11., Theme::of(cx).faint))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_menu(to.clone(), cx);
                }))
        })
    }

    fn own_items(thread: &Thread, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let named = thread.clone();
        let rename = cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            this.no_menu(cx);
            let thread = named.id.clone();
            let call = move |title| {
                let thread = thread.clone();
                ThreadCall::Rename { thread, title }.into()
            };
            Naming::cover(
                &this.here,
                Words::rename("Rename thread"),
                &named.title,
                call,
                window,
                cx,
            );
        });
        let id = thread.id.clone();
        let apart = if own_window(&id, cx).is_some() {
            "Bring back here"
        } else {
            "Open in its own window"
        };
        let apart =
            item("own-window", Some(Icon::Window), apart, false, cx).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.no_menu(cx);
                this.wish(Wish::Apart(id.clone()), cx);
            }));
        let page = |key, glyph, name, place: String| {
            item(key, Some(glyph), name, false, cx).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.no_menu(cx);
                this.go(place.clone(), cx);
            }))
        };
        vec![
            apart,
            page(
                "elsewhere",
                Icon::Machine,
                "Continue on another computer…",
                format!("move/{}", thread.id),
            ),
            item("rename", Some(Icon::Edit), "Rename…", false, cx).on_click(rename),
            Self::retitle(thread, cx),
            page(
                "report",
                Icon::Alert,
                "Report a problem…",
                format!("report/{}/Mac {}", thread.id, env!("CARGO_PKG_VERSION")),
            ),
        ]
    }

    pub(super) fn control_acts(&self, thread: &Thread, cx: &gpui::App) -> Vec<Action> {
        let session = self.here.read(cx).session.as_ref();
        session.map_or_default(|session| session.store().control_menu(&thread.id))
    }

    fn control_items(&self, thread: &Thread, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let all = self.control_acts(thread, cx).into_iter().enumerate();
        let items = all.map(|(i, action)| {
            let id = SharedString::from(format!("control-act-{i}"));
            item(id, Some(Icon::Binoculars), action.name.clone(), false, cx).on_click(cx.listener(
                move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.act(&action, window, cx);
                },
            ))
        });
        items.collect()
    }

    pub(super) fn thread_menu(&self, thread: &Thread, cx: &Context<Self>) -> Div {
        let threads = self.chosen(thread);
        let (one, away) = (threads.len() == 1, leaving(&threads));
        let (pinned, settled) = (!thread.pinned, !thread.settled);
        let pin = move |thread| ThreadCall::Pin { thread, pinned };
        let settle = move |thread| ThreadCall::Settle { thread, settled };
        let archive = |thread| ThreadCall::Archive { thread, archived: true };
        let (pin_name, pin_said) = if pinned { ("Pin", "") } else { ("Unpin", "Unpinned") };
        let (settle_name, settle_said) = if settled {
            ("Settle", "Settled")
        } else {
            ("Bring back", "")
        };
        let doomed = thread.clone();
        let delete = cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.no_menu(cx);
            Delete::cover(&this.here, doomed.clone(), cx);
        });
        menu(256., cx)
            .child(Self::mover("pin", Icon::Pin, pin_name, pin_said, &threads, pin, cx))
            .when(!away.is_empty(), |s| {
                s.child(Self::mover(
                    "settle",
                    Icon::Check,
                    settle_name,
                    settle_said,
                    &away,
                    settle,
                    cx,
                ))
            })
            .when(one, |s| {
                s.children(Self::handy_items(thread, cx))
                    .children(Self::pull_items(thread, cx))
            })
            .when(threads.iter().any(|t| !t.unread && !t.settled), |s| {
                s.child(Self::unread(&threads, cx))
            })
            .children(Self::snooze_items(&away, cx))
            .child(Self::mover(
                "archive",
                Icon::Archive,
                "Archive",
                "Archived",
                &threads,
                archive,
                cx,
            ))
            .when(!placeable(&threads).is_empty(), |s| {
                s.child(Self::group_item(thread, cx))
            })
            .when(one, |s| {
                s.children(self.control_items(thread, cx))
                    .children(Self::home_items(thread, cx))
                    .children(Self::own_items(thread, cx))
                    .child(div().py(px(4.)).child(rule(cx)))
                    .child(item("delete", Some(Icon::Trash), "Delete…", false, cx).on_click(delete))
            })
    }
}
