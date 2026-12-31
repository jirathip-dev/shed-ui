use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, FontWeight, Hsla, MouseButton, SharedString, div, px};
use shed_ui_core::{Hand, ListKind, ListPart, Pulls, Status, Thread, fmt};
use shed_ui_kit::{Icon, Side, Theme, alpha, breadth, icon, icon_button, popover};

use super::Sidebar;
use super::computers::{drags, row_menu_button, row_place};
use super::lines::place;
use crate::base::apart::own_window;
use crate::base::look::{agent_marks, control_mark, marks_width, project_badge, pull_color, stand_look};
use crate::base::part::Asks;
use crate::base::text::now;

const SMALL: f32 = 11.5;
const BADGE: f32 = 24.;
const GAP: f32 = 6.;
const GLYPH: f32 = 13.;
const NEAR: f32 = 4.;
const EDGES: f32 = 37.;
const INDENT: f32 = 18.;
const LESS: usize = 3;

pub(super) fn pulls_menu(thread: &Thread) -> String {
    format!("pulls-{}", thread.id)
}

pub(super) fn groups_menu(thread: &Thread) -> String {
    format!("groups-{}", thread.id)
}

pub(super) fn row_menu(thread: &Thread) -> String {
    format!("row-{}", thread.id)
}

struct State {
    mark: Option<Icon>,
    color: Hsla,
    word: &'static str,
    time: String,
}

impl State {
    fn of(thread: &Thread, t: &Theme) -> Self {
        let (stand, since) = thread.stand();
        let age = fmt::ago(now(), since);
        let (mark, color) = stand_look(stand, t);
        let marked = |mark, color, word| (Some(mark), color, word);
        let asleep = thread.elsewhere.as_ref().and_then(|there| there.asleep);
        let age = asleep.map_or(age, |since| fmt::ago(now(), since));
        let (mark, color, word) = match thread.status {
            _ if asleep.is_some() => (Some(Icon::Moon), t.muted, "Asleep"),
            Status::Approval | Status::Starting | Status::Working | Status::Failed => marked(mark, color, stand.word()),
            Status::Idle if thread.limit.is_some() => marked(Icon::Clock, t.muted, "Limited"),
            Status::Idle if thread.unread => marked(mark, color, stand.word()),
            Status::Idle if thread.watched => marked(Icon::Eye, t.info, "Watching"),
            Status::Idle => (None, t.muted, ""),
        };
        let time = if age == "now" && mark.is_some() {
            String::new()
        } else {
            age
        };
        Self {
            mark,
            color,
            word,
            time,
        }
    }

    fn text(&self, whole: bool) -> String {
        match (whole && !self.word.is_empty(), self.time.is_empty()) {
            (true, true) => self.word.to_owned(),
            (true, false) => format!("{} {}", self.word, self.time),
            (false, _) => self.time.clone(),
        }
    }

    fn width(&self, whole: bool, cx: &App) -> f32 {
        let text = self.text(whole);
        let mark = if self.mark.is_some() { GLYPH } else { 0. };
        let gap = if self.mark.is_some() && !text.is_empty() {
            NEAR
        } else {
            0.
        };
        mark + gap + breadth(&text, SMALL, FontWeight::MEDIUM, cx)
    }

    fn draw(&self, whole: bool) -> Div {
        let text = Some(self.text(whole)).filter(|text| !text.is_empty());
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(NEAR))
            .text_size(px(SMALL))
            .font_weight(FontWeight::MEDIUM)
            .text_color(self.color)
            .children(self.mark.map(|mark| icon(mark, GLYPH, self.color)))
            .children(text.map(|text| div().whitespace_nowrap().child(text)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fit {
    word: bool,
    beside: bool,
    less: usize,
}

fn fit(room: f32, [whole, brief]: [f32; 2], name: f32, rests: [f32; LESS + 1]) -> Fit {
    let holds = |state: f32, name: f32, rest: f32| {
        let parts = [state, name, rest].into_iter().filter(|w| *w > 0.);
        parts.map(|w| w + GAP).sum::<f32>() - GAP <= room
    };
    let [all, ..] = rests;
    let of = |word, beside, less| Fit { word, beside, less };
    if name > 0. && (holds(whole, name, all) || holds(brief, name, all)) {
        return of(holds(whole, name, all), true, 0);
    }
    if holds(whole, 0., all) {
        return of(true, false, 0);
    }
    let less = rests.iter().position(|rest| holds(brief, 0., *rest));
    of(false, false, less.unwrap_or(LESS))
}

struct Rest {
    pulls: Option<Pulls>,
    crew: Vec<Hand>,
    pinned: bool,
    apart: bool,
}

impl Rest {
    fn of(thread: &Thread, cx: &App) -> Self {
        Self {
            pulls: thread.pulled(),
            crew: thread.marks(),
            pinned: thread.pinned,
            apart: own_window(&thread.id, cx).is_some(),
        }
    }

    fn crew(&self, less: usize) -> &[Hand] {
        let from = if less >= 1 {
            self.crew.len().saturating_sub(1)
        } else {
            0
        };
        self.crew.get(from..).unwrap_or_default()
    }

    const fn marks(&self, less: usize) -> [bool; 2] {
        [self.apart && less < 2, self.pinned && less < 2]
    }

    fn width(&self, less: usize, cx: &App) -> f32 {
        let number = |text: &str| 3. + breadth(text, SMALL, FontWeight::MEDIUM, cx);
        let pulls = self.pulls.as_ref();
        let pulls = pulls.map(|p| GLYPH + if less < LESS { number(&p.text) } else { 0. });
        let small = self.marks(less).map(|on| on.then_some(12.));
        let all = small.into_iter().chain([pulls]).flatten();
        all.map(|w| w + GAP).sum::<f32>() + marks_width(self.crew(less).len())
    }

    fn draw(&self, less: usize, cx: &App) -> Div {
        let t = Theme::of(cx);
        let [apart, pinned] = self.marks(less);
        let pulls = self.pulls.as_ref().map(|pulls| {
            let color = pull_color(pulls.state.as_deref().unwrap_or_default(), &t);
            let number = (less < LESS).then(|| div().whitespace_nowrap().child(pulls.text.clone()));
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(3.))
                .text_size(px(SMALL))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(icon(Icon::Pull, GLYPH, color))
                .children(number)
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(GAP))
            .when(apart, |s| s.child(icon(Icon::Window, 12., t.faint)))
            .when(pinned, |s| s.child(icon(Icon::Pin, 12., t.faint)))
            .children(pulls)
            .child(agent_marks(self.crew(less), cx))
    }
}

fn described(project: &str, thread: &Thread) -> String {
    let there = thread.elsewhere.as_ref();
    let asleep = there
        .and_then(|there| there.asleep)
        .map(|since| format!("asleep {}", fmt::ago(now(), since)));
    let goes = asleep.unwrap_or_else(|| thread.goes(now()));
    let name = there.map(|there| there.name.clone());
    let parts = [name, Some(project.to_owned()), Some(goes), thread.reason(now())];
    let parts = parts.into_iter().flatten().filter(|part| !part.is_empty());
    parts.collect::<Vec<_>>().join(", ")
}

impl Sidebar {
    pub(super) fn status(thread: &Thread, cx: &App) -> AnyElement {
        State::of(thread, &Theme::of(cx)).draw(true).into_any_element()
    }

    fn need_you(&self, cx: &App) -> Option<Div> {
        let (t, need) = (Theme::of(cx), self.needs.as_ref()?);
        let color = if need.count > 0 { t.need } else { t.muted };
        let text = div().flex_none().text_size(px(SMALL)).line_height(px(20.));
        Some(text.text_color(color).child(need.text.clone()))
    }

    fn reason(thread: &Thread, cx: &App) -> Option<Div> {
        let why = thread.reason(now())?;
        let text = div().text_size(px(SMALL)).text_color(Theme::of(cx).fg);
        Some(text.line_clamp(2).child(why))
    }

    fn row_title(&self, thread: &Thread, cx: &App) -> Div {
        let weight = if thread.unread {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        };
        let title = div().flex_1().min_w_0().font_weight(weight).child(thread.title.clone());
        let need = thread.control.then(|| self.need_you(cx)).flatten();
        let line = div().flex().items_start().gap(px(5.));
        line.child(title).children(need)
    }

    fn badge(kind: ListKind, repo: &str, cx: &App) -> Option<Div> {
        match kind {
            ListKind::Project => None,
            ListKind::Control => {
                let mark = control_mark("row", 14., cx);
                let place = div().flex().flex_none().items_center().justify_center().size(px(BADGE));
                Some(place.child(mark))
            }
            _ => Some(project_badge(repo, BADGE, cx).mt(px(2.))),
        }
    }

    fn row_words(&self, thread: &Thread, name: Option<String>, kind: ListKind, cx: &Context<Self>) -> Div {
        let why = Self::reason(thread, cx);
        let bare = kind == ListKind::Control && why.is_none();
        let name = name.filter(|_| kind != ListKind::Control);
        let line = (!bare).then(|| self.row_line(thread, name, kind, cx));
        let words = div().flex().flex_col().flex_1().min_w_0();
        let title = self.row_title(thread, cx).when(bare, |s| s.py(px(2.5)));
        words.child(title).children(line).children(why)
    }

    fn row_line(&self, thread: &Thread, name: Option<String>, kind: ListKind, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let (state, rest) = (State::of(thread, &t), Rest::of(thread, cx));
        let indent = if kind == ListKind::Group { INDENT } else { 0. };
        let badge = if kind == ListKind::Project { 0. } else { BADGE + 9. };
        let room = self.here.read(cx).prefs.sidebar - EDGES - badge - indent;
        let wide = name.as_ref().map_or(0., |n| breadth(n, SMALL, FontWeight::NORMAL, cx));
        let fits = fit(
            room,
            [true, false].map(|w| state.width(w, cx)),
            wide,
            std::array::from_fn(|less| rest.width(less, cx)),
        );
        let name = name.map(|name| div().text_size(px(SMALL)).text_color(t.muted).child(name));
        let (beside, own) = if fits.beside { (name, None) } else { (None, name) };
        let line = div()
            .flex()
            .items_center()
            .gap(px(GAP))
            .h(px(20.))
            .child(state.draw(fits.word))
            .children(beside.map(|name| name.flex_none().whitespace_nowrap()))
            .child(div().flex_1())
            .child(rest.draw(fits.less, cx).group_hover("thread", gpui::Styled::invisible));
        div().flex().flex_col().children(own).child(line)
    }

    fn row_more(thread: &Thread, cx: &Context<Self>) -> Div {
        let menu = row_menu(thread);
        let more = icon_button(
            format!("thread-more-{}", thread.id),
            Icon::More,
            row_menu_button(thread),
            cx,
        )
        .size(px(22.));
        div()
            .absolute()
            .bottom(px(5.))
            .right(px(6.))
            .rounded(px(7.))
            .invisible()
            .group_hover("thread", gpui::Styled::visible)
            .child(more.on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.unpoint(cx);
                this.toggle_menu(menu.clone(), cx);
            })))
    }

    fn row_popover(&self, thread: &Thread, cx: &Context<Self>) -> Option<AnyElement> {
        let (own, pulls, groups) = (row_menu(thread), pulls_menu(thread), groups_menu(thread));
        let (id, body) = if self.menu(&own, cx) && thread.elsewhere.is_some() {
            (own, Self::far_menu(thread, cx))
        } else if self.menu(&own, cx) {
            (own, self.thread_menu(thread, cx))
        } else if self.menu(&pulls, cx) {
            (pulls, Self::pull_list(thread, cx))
        } else if self.menu(&groups, cx) {
            (groups, self.group_list(&self.chosen(thread), Some(own), cx))
        } else {
            return None;
        };
        let close = self.closer(&id);
        Some(popover(gpui::SharedString::from(id), Side::BelowLeft, body, close, cx))
    }

    pub(super) fn row(&self, part: &ListPart, thread: &Thread, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let (id, over) = (thread.id.clone(), thread.id.clone());
        let on = self.here.read(cx).thread_id() == Some(&thread.id) || self.far_shown(thread, cx);
        let picked = self.picked.contains(&thread.id);
        let menu_here = row_menu(thread);
        let repos = thread.repositories(&self.projects);
        let group = thread.group.as_deref().filter(|_| part.kind != ListKind::Group);
        let project = place(group, &repos);
        let same = part.kind == ListKind::Project && project == part.name;
        let said = row_place(thread, if same { String::new() } else { project.clone() });
        let name = Some(said).filter(|said| !said.is_empty());
        let first = repos.first().map_or("", |r| r.name.as_str());
        let base = div()
            .id(SharedString::from(format!("thread-{id}")))
            .group("thread")
            .relative()
            .role(gpui::accesskit::Role::Button)
            .aria_label(thread.title.clone())
            .aria_description(described(&project, thread))
            .flex()
            .flex_none()
            .gap(px(9.))
            .px(px(9.))
            .py(px(6.))
            .rounded(px(11.))
            .cursor_pointer()
            .hover(move |s| s.bg(t.hover))
            .when(on, move |s| s.bg(t.active))
            .when(thread.elsewhere.as_ref().is_some_and(|e| e.asleep.is_some()), |s| {
                s.opacity(0.6)
            })
            .when(picked, move |s| s.bg(alpha(t.primary, 0.18)))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| this.press(&id, event, cx)))
            .on_hover(cx.listener(move |this, on: &bool, _, cx| this.hovered(&over, *on, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener({
                    let menu = menu_here.clone();
                    move |this, _, _, cx| {
                        this.unpoint(cx);
                        this.toggle_menu(menu.clone(), cx);
                    }
                }),
            )
            .children(Self::badge(part.kind, first, cx))
            .child(self.row_words(thread, name, part.kind, cx))
            .child(Self::row_more(thread, cx))
            .children(self.glance(thread, &repos, cx))
            .children(self.row_popover(thread, cx));
        let row = drags(thread, base, |base| self.row_drag(base, part.kind, thread, cx));
        let line = div().when(part.kind == ListKind::Group, |s| {
            s.ml(px(13.)).pl(px(4.)).border_l_1().border_color(t.border)
        });
        line.child(row).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Fit, fit};

    #[test]
    fn the_state_gives_way_before_the_name_and_the_name_is_never_cut() {
        let of = |room, name| {
            let Fit { word, beside, less } = fit(room, [80., 30.], name, [60.; 4]);
            assert_eq!(less == 0, room >= 96.);
            (word, beside)
        };
        assert_eq!(of(200., 40.), (true, true));
        assert_eq!(of(190., 40.), (false, true));
        assert_eq!(of(190., 100.), (true, false));
        assert_eq!(of(120., 100.), (false, false));
        assert_eq!(of(146., 0.), (true, false));
        assert_eq!(of(145., 0.), (false, false));
        assert_eq!(of(90., 100.), (false, false));
    }

    #[test]
    fn earlier_agents_then_the_pin_then_the_number_give_way_in_a_narrow_row() {
        let less = |room| fit(room, [90., 39.], 80., [109., 85., 67., 38.]).less;
        assert_eq!(
            [154., 153., 130., 129., 120., 112., 111., 83., 10.].map(less),
            [0, 1, 1, 2, 2, 2, 3, 3, 3]
        );
        let narrow = fit(120., [90., 39.], 80., [109., 85., 67., 38.]);
        assert!(!narrow.word && !narrow.beside);
    }
}
