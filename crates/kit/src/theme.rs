use gpui::{App, Global, Hsla, WindowAppearance, rgb};

/// The interface font.
pub const UI: &str = ".SystemUIFont";
/// The code and terminal font.
pub const MONO: &str = "Menlo";

/// Which of the two themes to show.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// Every colour the app draws with. There are two: [`Theme::dark`] and [`Theme::light`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub bg: Hsla,
    pub sidebar: Hsla,
    pub card: Hsla,
    pub popover: Hsla,
    pub fg: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub hover: Hsla,
    pub active: Hsla,
    pub border: Hsla,
    pub input: Hsla,
    pub primary: Hsla,
    pub on_primary: Hsla,
    pub message: Hsla,
    pub code: Hsla,
    pub ok: Hsla,
    pub warn: Hsla,
    pub bad: Hsla,
    pub info: Hsla,
    pub added: Hsla,
    pub removed: Hsla,
    /// How many lines were added.
    pub plus: Hsla,
    /// How many lines were removed.
    pub minus: Hsla,
    pub selection: Hsla,
    pub scrim: Hsla,
    pub keyword: Hsla,
    pub string: Hsla,
    pub number: Hsla,
    pub kind: Hsla,
    /// What tells the series of a chart apart, in this order.
    pub series: [Hsla; 4],
}

impl Global for Theme {}

/// `color` at `opacity`, from 0 to 1.
#[must_use]
pub fn alpha(color: Hsla, opacity: f32) -> Hsla {
    Hsla { a: opacity, ..color }
}

fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

impl Theme {
    #[must_use]
    pub fn dark() -> Self {
        let white = hex(0x00ff_ffff);
        Self {
            dark: true,
            bg: hex(0x000a_0a0b),
            sidebar: hex(0x0010_1012),
            card: hex(0x0014_1416),
            popover: hex(0x001a_1a1d),
            fg: hex(0x00f4_f4f5),
            muted: hex(0x00a1_a1aa),
            faint: hex(0x0071_717a),
            hover: alpha(white, 0.05),
            active: alpha(white, 0.09),
            border: alpha(white, 0.08),
            input: alpha(white, 0.12),
            primary: hex(0x005b_7cfa),
            on_primary: white,
            message: hex(0x001f_1f23),
            code: hex(0x0012_1214),
            ok: hex(0x0034_d399),
            warn: hex(0x00fb_bf24),
            bad: hex(0x00f8_7171),
            info: hex(0x0060_a5fa),
            added: alpha(hex(0x0010_b981), 0.14),
            removed: alpha(hex(0x00ef_4444), 0.14),
            plus: hex(0x0034_d399),
            minus: hex(0x00f8_7171),
            selection: alpha(hex(0x005b_7cfa), 0.35),
            scrim: alpha(hex(0), 0.55),
            keyword: hex(0x00c4_b5fd),
            string: hex(0x0086_efac),
            number: hex(0x00fd_ba74),
            kind: hex(0x007d_d3fc),
            series: [0x005b_7cfa, 0x00d9_5926, 0x0019_9e70, 0x00b0_5fd0].map(hex),
        }
    }

    #[must_use]
    pub fn light() -> Self {
        let ink = hex(0x0018_181b);
        Self {
            dark: false,
            bg: hex(0x00ff_ffff),
            sidebar: hex(0x00f7_f7f8),
            card: hex(0x00ff_ffff),
            popover: hex(0x00ff_ffff),
            fg: ink,
            muted: hex(0x0063_636c),
            faint: hex(0x0085_858f),
            hover: alpha(ink, 0.045),
            active: alpha(ink, 0.08),
            border: alpha(ink, 0.10),
            input: alpha(ink, 0.16),
            primary: hex(0x0033_55d8),
            on_primary: hex(0x00ff_ffff),
            message: hex(0x00ee_eef1),
            code: hex(0x00f7_f7f8),
            ok: hex(0x0004_7857),
            warn: hex(0x00b4_5309),
            bad: hex(0x00c8_1e1e),
            info: hex(0x001d_4ed8),
            added: alpha(hex(0x0010_b981), 0.13),
            removed: alpha(hex(0x00ef_4444), 0.11),
            plus: hex(0x0004_7857),
            minus: hex(0x00c8_1e1e),
            selection: alpha(hex(0x0033_55d8), 0.20),
            scrim: alpha(ink, 0.28),
            keyword: hex(0x007c_3aed),
            string: hex(0x0015_803d),
            number: hex(0x00c2_410c),
            kind: hex(0x0003_69a1),
            series: [0x0033_55d8, 0x00eb_6834, 0x0019_9e70, 0x008e_44ad].map(hex),
        }
    }

    /// The same theme with changes in blue and orange.
    #[must_use]
    pub fn blue(self) -> Self {
        let (plus, minus) = if self.dark {
            (0x0060_a5fa, 0x00fb_923c)
        } else {
            (0x001d_4ed8, 0x00c2_410c)
        };
        Self {
            added: alpha(hex(0x003b_82f6), 0.20),
            removed: alpha(hex(0x00f9_7316), 0.17),
            plus: hex(plus),
            minus: hex(minus),
            ..self
        }
    }

    /// The theme in use.
    #[must_use]
    pub fn of(cx: &App) -> Self {
        *cx.global::<Self>()
    }

    /// Use the theme `appearance` asks for, given what the system shows.
    pub fn apply(appearance: Appearance, system: WindowAppearance, blue: bool, cx: &mut App) {
        let dark = match appearance {
            Appearance::Dark => true,
            Appearance::Light => false,
            Appearance::System => matches!(system, WindowAppearance::Dark | WindowAppearance::VibrantDark),
        };
        let next = if dark { Self::dark() } else { Self::light() };
        let next = if blue { next.blue() } else { next };
        if Self::of(cx) != next {
            cx.set_global(next);
            cx.refresh_windows();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Rgba;

    fn light(c: Hsla) -> f32 {
        let Rgba { r, g, b, .. } = c.into();
        let part = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126f32.mul_add(part(r), 0.7152f32.mul_add(part(g), 0.0722 * part(b)))
    }

    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_stays_readable_in_both_themes() {
        for t in [
            Theme::dark(),
            Theme::light(),
            Theme::dark().blue(),
            Theme::light().blue(),
        ] {
            for on in [t.bg, t.sidebar, t.card, t.popover, t.message] {
                assert!(contrast(t.fg, on) >= 7.0);
                assert!(contrast(t.muted, on) >= 4.5, "{}", contrast(t.muted, on));
            }
            for color in [t.ok, t.warn, t.bad, t.info, t.plus, t.minus] {
                assert!(contrast(color, t.sidebar) >= 4.5, "{}", contrast(color, t.sidebar));
            }
            assert!(contrast(t.faint, t.bg) >= 3.0);
            for color in t.series {
                assert!(contrast(color, t.card) >= 3.0, "{}", contrast(color, t.card));
            }
        }
    }
}
