use gpui::prelude::*;
use gpui::{Context, Window, div, px};
use shed_ui_core::{FilesCall, Named, Offer, OfferKind, Reply};
use shed_ui_kit::{Icon, Side, Theme, item, menu, popover};

use super::Composer;
use crate::base::feature::slashes;
use crate::base::part::Asks;

/// What completes the word being typed, and the text it would replace.
#[derive(Debug, Clone, Default)]
pub struct Offered {
    pub choices: Vec<Offer>,
    pub at: usize,
    pub range: std::ops::Range<usize>,
}

fn asking(text: &str, cursor: usize) -> Option<(char, std::ops::Range<usize>)> {
    let head = text.get(..cursor)?;
    let start = head.rfind(char::is_whitespace).map_or(0, |i| {
        i + head.get(i..).and_then(|t| t.chars().next()).map_or(1, char::len_utf8)
    });
    match head.get(start..)?.chars().next()? {
        mark @ ('@' | '#' | '$') => Some((mark, start..cursor)),
        '/' if start == 0 => Some(('/', start..cursor)),
        '/' if start + 1 < cursor => Some(('$', start..cursor)),
        _ => None,
    }
}

fn command(named: Named) -> Offer {
    let name = format!("/{}", named.id.trim_start_matches('/'));
    Offer {
        kind: OfferKind::Command,
        text: name.clone(),
        name,
        about: named.name,
    }
}

const fn face(kind: OfferKind) -> Icon {
    match kind {
        OfferKind::File => Icon::File,
        OfferKind::Command => Icon::Terminal,
        OfferKind::Thread => Icon::Chat,
        OfferKind::Project => Icon::Folder,
        OfferKind::Model => Icon::Spark,
        OfferKind::Pull => Icon::Pull,
    }
}

impl Composer {
    pub(super) fn set_offer(&mut self, offer: Offered, cx: &mut Context<Self>) {
        let on = !offer.choices.is_empty();
        self.offer = offer;
        self.field.update(cx, |c, _| c.choosing = on);
        cx.notify();
    }

    fn commands(&self, first: bool, query: &str, cx: &Context<Self>) -> Vec<Offer> {
        let low = query.to_lowercase();
        let here = self.here.read(cx);
        let Some(open) = here.open.as_ref() else {
            return Vec::new();
        };
        let own = slashes(here.features).map(|s| Named {
            id: s.name.to_owned(),
            name: s.about.to_owned(),
        });
        let own: Vec<Offer> = own.map(command).collect();
        let mut all = open.commands.iter().cloned().map(command).collect::<Vec<Offer>>();
        all.retain(|c| !own.iter().any(|o| o.name == c.name));
        if first {
            all.splice(0..0, own);
        }
        let fits = |c: &Offer| {
            let name = c.name.trim_start_matches('/').to_lowercase();
            if first {
                name.contains(&low)
            } else {
                name.starts_with(&low)
            }
        };
        all.into_iter().filter(fits).take(12).collect()
    }

    pub(super) fn look_up(&mut self, window: &Window, cx: &mut Context<Self>) {
        let field = self.field.read(cx);
        let Some((mark, range)) = asking(field.text(), field.cursor()) else {
            if !self.offer.choices.is_empty() {
                self.set_offer(Offered::default(), cx);
            }
            return;
        };
        let query = field
            .text()
            .get(range.start + 1..range.end)
            .unwrap_or_default()
            .to_owned();
        if matches!(mark, '/' | '$') {
            let choices = self.commands(mark == '/', &query, cx);
            self.set_offer(Offered { choices, at: 0, range }, cx);
            return;
        }
        let thread = self.place(cx).unwrap_or_default();
        let asked = query.clone();
        self.ask(
            FilesCall::Mention {
                thread,
                pulls: mark == '#',
                query,
            },
            window,
            cx,
            move |this, reply, _, cx| {
                let field = this.field.read(cx);
                let now = asking(field.text(), field.cursor());
                let same = |(m, r): &(char, std::ops::Range<usize>)| {
                    *m == mark && field.text().get(r.start + 1..r.end) == Some(&asked)
                };
                let Some((_, range)) = now.filter(same) else {
                    return;
                };
                if let Reply::Offers { offers: choices } = reply {
                    this.set_offer(Offered { choices, at: 0, range }, cx);
                }
            },
        );
    }

    pub(super) fn accept(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(choice) = self.offer.choices.get(at) else {
            return;
        };
        let range = self.offer.range.clone();
        let text = format!("{} ", choice.text);
        self.set_offer(Offered::default(), cx);
        self.field.update(cx, |c, cx| c.replace(range, &text, cx));
        self.focus(window, cx);
    }

    pub(super) fn offers(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = Theme::of(cx);
        if self.offer.choices.is_empty() {
            return None;
        }
        let rows = self.offer.choices.iter().enumerate().map(|(i, c)| {
            item(("offer", i), Some(face(c.kind)), c.name.clone(), i == self.offer.at, cx)
                .when(c.about != c.name && !c.about.is_empty(), |s| {
                    s.child(
                        div()
                            .flex_none()
                            .max_w(px(320.))
                            .truncate()
                            .text_color(t.faint)
                            .child(c.about.clone()),
                    )
                })
                .on_click(cx.listener(move |this, _, window, cx| this.accept(i, window, cx)))
        });
        let this = cx.entity();
        let close = move |_: &mut Window, cx: &mut gpui::App| {
            this.update(cx, |this, cx| this.set_offer(Offered::default(), cx));
        };
        Some(popover(
            "offers",
            Side::AboveLeft,
            menu(520., cx).children(rows),
            close,
            cx,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::asking;

    #[test]
    fn files_and_skills_complete_anywhere_and_commands_first() {
        assert_eq!(asking("see @src/ma", 11), Some(('@', 4..11)));
        assert_eq!(asking("/rev", 4), Some(('/', 0..4)));
        assert_eq!(asking("a /rev", 6), Some(('$', 2..6)));
        assert_eq!(asking("a /", 3), None);
        assert_eq!(asking("a $", 3), Some(('$', 2..3)));
        assert_eq!(asking("fix #12", 7), Some(('#', 4..7)));
        assert_eq!(asking("me@home", 7), None);
        assert_eq!(asking("é\u{3000}@x", 7), Some(('@', 5..7)));
        assert_eq!(asking("", 0), None);
    }
}
