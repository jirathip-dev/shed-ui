use gpui::prelude::*;
use gpui::{ClipboardItem, Context, div, px};
use shed_ui_core::{Thread, ThreadCall};
use shed_ui_kit::{Icon, item, menu, rule};

use super::Sidebar;
use super::dialogs::{Delete, Rename};
use crate::base::part::Asks;
use crate::base::text::now;

impl Sidebar {
    fn snooze_items(thread: &Thread, cx: &Context<Self>) -> Vec<gpui::Stateful<gpui::Div>> {
        let choices: &[(&'static str, &'static str, u64)] = if thread.snoozed.is_some() {
            &[("wake", "Wake now", 0)]
        } else {
            &[
                ("snooze-hour", "Snooze for an hour", 1),
                ("snooze-day", "Snooze for a day", 24),
                ("snooze-week", "Snooze for a week", 168),
            ]
        };
        let row = |&(key, name, hours): &(&'static str, &'static str, u64)| {
            let thread = thread.id.clone();
            item(key, Some(Icon::Moon), name, false, cx).on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.no_menu(cx);
                let (thread, until) = (thread.clone(), (hours > 0).then(|| now() + hours * 3_600));
                this.tell(ThreadCall::Snooze { thread, until }, window, cx);
            }))
        };
        choices.iter().map(row).collect()
    }

    pub(super) fn thread_menu(thread: &Thread, cx: &Context<Self>) -> gpui::Div {
        let act = |command: ThreadCall| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| {
                cx.stop_propagation();
                this.no_menu(cx);
                this.tell(command.clone(), window, cx);
            })
        };
        let (named, doomed) = (thread.clone(), thread.clone());
        let rename = cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| {
            cx.stop_propagation();
            this.no_menu(cx);
            Rename::cover(&this.here, &named, window, cx);
        });
        let delete = cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
            cx.stop_propagation();
            this.no_menu(cx);
            Delete::cover(&this.here, doomed.clone(), cx);
        });
        let link = thread.link();
        let copy = cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
            cx.stop_propagation();
            this.no_menu(cx);
            cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
        });
        let id = thread.id.clone();
        let (pin, settle) = (!thread.pinned, !thread.settled);
        menu(200., cx)
            .child(
                item("pin", Some(Icon::Pin), if pin { "Pin" } else { "Unpin" }, false, cx).on_click(act(
                    ThreadCall::Pin {
                        thread: id.clone(),
                        pinned: pin,
                    },
                )),
            )
            .child(
                item(
                    "settle",
                    Some(Icon::Check),
                    if settle { "Settle" } else { "Bring back" },
                    false,
                    cx,
                )
                .on_click(act(ThreadCall::Settle {
                    thread: id.clone(),
                    settled: settle,
                })),
            )
            .children(Self::snooze_items(thread, cx))
            .child(
                item("archive", Some(Icon::Archive), "Archive", false, cx).on_click(act(ThreadCall::Archive {
                    thread: id,
                    archived: true,
                })),
            )
            .child(item("rename", Some(Icon::Edit), "Rename…", false, cx).on_click(rename))
            .child(item("link", Some(Icon::Copy), "Copy link", false, cx).on_click(copy))
            .child(div().py(px(4.)).child(rule(cx)))
            .child(item("delete", Some(Icon::Trash), "Delete…", false, cx).on_click(delete))
    }
}
