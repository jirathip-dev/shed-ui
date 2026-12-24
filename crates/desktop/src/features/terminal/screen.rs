use gpui::{FontWeight, HighlightStyle, Hsla, Keystroke, SharedString, StyledText, rgb};
use shed_ui_core::Cell;
use shed_ui_kit::Theme;

/// What a key means to a shell.
#[derive(Debug, PartialEq, Eq)]
pub enum Press {
    Text(String),
    Key(String),
}

pub fn press(key: &Keystroke) -> Option<Press> {
    let m = &key.modifiers;
    if m.platform {
        return None;
    }
    let named = |name: &str| Some(Press::Key(name.to_owned()));
    match key.key.as_str() {
        "tab" if m.shift => Some(Press::Text("\x1b[Z".into())),
        "escape" => named("esc"),
        "enter" | "tab" | "backspace" | "up" | "down" | "left" | "right" | "home" | "end" | "pageup" | "pagedown"
        | "delete" => named(&key.key),
        "space" if m.control => Some(Press::Text("\0".into())),
        "space" => Some(Press::Text(" ".into())),
        letter if m.control && letter.chars().count() == 1 => Some(Press::Key(format!("ctrl-{letter}"))),
        letter if m.alt && letter.len() == 1 => Some(Press::Text(format!("\x1b{letter}"))),
        letter => {
            let typed = key
                .key_char
                .clone()
                .or_else(|| (letter.chars().count() == 1).then(|| letter.to_owned()));
            typed.map(Press::Text)
        }
    }
}

const PALETTE: [u32; 16] = [
    0x003f_3f46,
    0x00e5_4b4b,
    0x0022_a06b,
    0x00c4_8a12,
    0x003b_82f6,
    0x00a8_55f7,
    0x0006_9fb8,
    0x00a1_a1aa,
    0x0071_717a,
    0x00f8_7171,
    0x0034_d399,
    0x00ea_b308,
    0x0060_a5fa,
    0x00c0_84fc,
    0x0022_d3ee,
    0x00d4_d4d8,
];

fn colour(text: &str) -> Option<Hsla> {
    if let Some(hex) = text.strip_prefix('#') {
        return u32::from_str_radix(hex, 16).ok().map(|v| rgb(v).into());
    }
    let index: u32 = text.parse().ok()?;
    let level = |v: u32| if v == 0 { 0 } else { v * 40 + 55 };
    let value = match index {
        0..=15 => *PALETTE.get(usize::try_from(index).ok()?)?,
        16..=231 => {
            let i = index - 16;
            (level(i / 36) << 16) | (level(i / 6 % 6) << 8) | level(i % 6)
        }
        _ => (index.min(255) - 232) * 0x000a_0a0a + 0x0008_0808,
    };
    Some(rgb(value).into())
}

pub fn line(cells: &[Cell], cursor: Option<usize>, t: &Theme) -> StyledText {
    let mut text = String::new();
    let mut marks = Vec::new();
    for cell in cells {
        let from = text.len();
        text.push_str(&cell.text);
        let (mut fg, mut bg) = (cell.fg.as_deref().and_then(colour), cell.bg.as_deref().and_then(colour));
        if cell.inverse {
            (fg, bg) = (Some(bg.unwrap_or(t.bg)), Some(fg.unwrap_or(t.fg)));
        }
        let style = HighlightStyle {
            color: fg,
            background_color: bg,
            font_weight: cell.bold.then_some(FontWeight::BOLD),
            ..HighlightStyle::default()
        };
        if style != HighlightStyle::default() {
            marks.push((from..text.len(), style));
        }
    }
    if let Some(column) = cursor {
        while text.chars().count() <= column {
            text.push(' ');
        }
        let start = text.char_indices().nth(column).map_or(text.len(), |(i, _)| i);
        let end = start
            + text
                .get(start..)
                .and_then(|r| r.chars().next())
                .map_or(0, char::len_utf8);
        marks = split(marks, &(start..end));
        let block = HighlightStyle {
            color: Some(t.bg),
            background_color: Some(t.fg),
            ..HighlightStyle::default()
        };
        marks.push((start..end, block));
        marks.sort_by_key(|(r, _)| r.start);
    }
    if text.is_empty() {
        text.push(' ');
    }
    StyledText::new(SharedString::from(text)).with_highlights(marks)
}

type Marks = Vec<(std::ops::Range<usize>, HighlightStyle)>;

fn split(marks: Marks, hole: &std::ops::Range<usize>) -> Marks {
    let parts = |(r, s): (std::ops::Range<usize>, HighlightStyle)| {
        [(r.start..r.end.min(hole.start), s), (r.start.max(hole.end)..r.end, s)]
    };
    marks
        .into_iter()
        .flat_map(parts)
        .filter(|(r, _)| r.start < r.end)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &'static str) -> Keystroke {
        Keystroke::parse(text).unwrap()
    }

    #[test]
    fn keys_become_text_or_names() {
        assert_eq!(press(&key("a")), Some(Press::Text("a".into())));
        assert_eq!(press(&key("ctrl-c")), Some(Press::Key("ctrl-c".into())));
        assert_eq!(press(&key("escape")), Some(Press::Key("esc".into())));
        assert_eq!(press(&key("space")), Some(Press::Text(" ".into())));
        assert_eq!(press(&key("cmd-k")), None);
        let thai = Keystroke {
            key_char: Some("ๆ".into()),
            ..key("q")
        };
        assert_eq!(press(&thai), Some(Press::Text("ๆ".into())));
    }

    #[test]
    fn the_cursor_never_overlaps_a_colour() {
        let s = HighlightStyle::default();
        assert_eq!(split(vec![(0..5, s)], &(2..3)), [(0..2, s), (3..5, s)]);
        assert_eq!(split(vec![(0..2, s)], &(4..5)), [(0..2, s)]);
    }

    #[test]
    fn palette_indexes_and_hex_both_read() {
        assert_eq!(colour("#ff0000"), Some(rgb(0x00ff_0000).into()));
        assert_eq!(colour("196"), Some(rgb(0x00ff_0000).into()));
        assert_eq!(colour("232"), Some(rgb(0x0008_0808).into()));
        assert_eq!(colour("x"), None);
    }
}
