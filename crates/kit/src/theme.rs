use gpui::{
    App, BoxShadow, Global, Hsla, Styled, WindowAppearance, linear_color_stop, linear_gradient, point, px, rgb,
};

/// The interface font.
pub const UI: &str = ".SystemUIFont";
/// The code and terminal font.
pub const MONO: &str = "Menlo";

/// The corners of a card.
pub const ROUND: f32 = 16.;

/// Looks that several elements share: raised for cards, buttons and what floats, sunk for fields and code.
pub trait Relief: Styled + Sized {
    #[must_use]
    fn raised(self, cx: &App) -> Self {
        let t = Theme::of(cx);
        let (from, to, edge) = if t.dark {
            (0x0026_2626, 0x001f_1f1f, alpha(hex(0x00ff_ffff), 0.07))
        } else {
            (0x00ff_ffff, 0x00fb_fbfb, alpha(hex(0), 0.05))
        };
        let shade = linear_gradient(180., linear_color_stop(hex(from), 0.), linear_color_stop(hex(to), 1.));
        self.bg(shade).border_1().border_color(edge).shadow(t.drop(28.))
    }

    #[must_use]
    fn sunk(self, cx: &App) -> Self {
        let t = Theme::of(cx);
        let depth = alpha(hex(0), if t.dark { 0.45 } else { 0.12 });
        let inner = BoxShadow {
            color: depth,
            offset: point(px(0.), px(1.)),
            blur_radius: px(4.),
            spread_radius: px(0.),
            inset: true,
        };
        self.bg(t.code).shadow(vec![inner])
    }
}

impl<E: Styled> Relief for E {}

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
    /// Done, passed, open.
    pub ok: Hsla,
    /// It waits for the person. Nothing else has this colour.
    pub need: Hsla,
    /// Failed, or too full.
    pub bad: Hsla,
    /// At work, and news without a hurry.
    pub info: Hsla,
    /// Tests and checks run.
    pub check: Hsla,
    /// Somebody reads the work; also what is merged.
    pub review: Hsla,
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
            bg: hex(0x0016_1616),
            sidebar: hex(0x0012_1212),
            card: hex(0x0022_2222),
            popover: hex(0x0026_2626),
            fg: hex(0x00f2_f2f2),
            muted: hex(0x00a3_a3a3),
            faint: hex(0x008e_8e8e),
            hover: alpha(white, 0.05),
            active: alpha(white, 0.10),
            border: alpha(white, 0.08),
            input: alpha(white, 0.12),
            primary: hex(0x00f4_f4f4),
            on_primary: hex(0x0017_1717),
            message: hex(0x002a_2a2a),
            code: hex(0x001d_1d1d),
            ok: hex(0x008f_d09b),
            need: hex(0x00f0_b45c),
            bad: hex(0x00f0_937f),
            info: hex(0x008a_b8f2),
            check: hex(0x006d_d0c6),
            review: hex(0x00b9_a6f7),
            added: alpha(hex(0x008f_d09b), 0.14),
            removed: alpha(hex(0x00f0_937f), 0.14),
            plus: hex(0x008f_d09b),
            minus: hex(0x00f0_937f),
            selection: alpha(hex(0x008a_b8f2), 0.30),
            scrim: alpha(hex(0), 0.50),
            keyword: hex(0x00c4_b5fd),
            string: hex(0x0086_efac),
            number: hex(0x00fd_ba74),
            kind: hex(0x007d_d3fc),
            series: [0x005b_7cfa, 0x00d9_5926, 0x0019_9e70, 0x00b0_5fd0].map(hex),
        }
    }

    #[must_use]
    pub fn light() -> Self {
        let ink = hex(0x001b_1b1b);
        Self {
            dark: false,
            bg: hex(0x00f6_f5f4),
            sidebar: hex(0x00ef_edeb),
            card: hex(0x00ff_ffff),
            popover: hex(0x00ff_ffff),
            fg: ink,
            muted: hex(0x005f_5f5f),
            faint: hex(0x006b_6b6b),
            hover: alpha(ink, 0.045),
            active: alpha(ink, 0.09),
            border: alpha(ink, 0.10),
            input: alpha(ink, 0.16),
            primary: ink,
            on_primary: hex(0x00ff_ffff),
            message: hex(0x00e9_e8e6),
            code: hex(0x00ec_ebe9),
            ok: hex(0x002b_7040),
            need: hex(0x0094_580d),
            bad: hex(0x00b0_3a26),
            info: hex(0x001f_5fb0),
            check: hex(0x000b_6b6b),
            review: hex(0x0068_46b8),
            added: alpha(hex(0x002b_7040), 0.12),
            removed: alpha(hex(0x00b0_3a26), 0.10),
            plus: hex(0x002b_7040),
            minus: hex(0x00b0_3a26),
            selection: alpha(hex(0x001f_5fb0), 0.20),
            scrim: alpha(ink, 0.28),
            keyword: hex(0x007c_3aed),
            string: hex(0x0015_803d),
            number: hex(0x00be_400c),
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
            (0x001d_4ed8, 0x00be_400c)
        };
        Self {
            added: alpha(hex(0x003b_82f6), 0.20),
            removed: alpha(hex(0x00f9_7316), 0.17),
            plus: hex(plus),
            minus: hex(minus),
            ..self
        }
    }

    /// The soft shadow below something raised, `far` pixels deep.
    #[must_use]
    pub fn drop(&self, far: f32) -> Vec<BoxShadow> {
        let (near, wide) = if self.dark { (0.45, 0.55) } else { (0.08, 0.16) };
        let shadow = |down: f32, blur: f32, spread: f32, strength: f32| BoxShadow {
            color: alpha(hex(if self.dark { 0 } else { 0x003c_2d1e }), strength),
            offset: point(px(0.), px(down)),
            blur_radius: px(blur),
            spread_radius: px(spread),
            inset: false,
        };
        vec![shadow(1., 2., 0., near), shadow(far * 0.36, far, far * -0.32, wide)]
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
            for color in [t.faint, t.ok, t.need, t.bad, t.info, t.check, t.review, t.plus, t.minus] {
                for on in [t.bg, t.sidebar, t.card] {
                    assert!(contrast(color, on) >= 4.5, "{}", contrast(color, on));
                }
            }
            assert!(contrast(t.on_primary, t.primary) >= 7.0);
            for color in t.series {
                assert!(contrast(color, t.card) >= 3.0, "{}", contrast(color, t.card));
            }
        }
    }
}
