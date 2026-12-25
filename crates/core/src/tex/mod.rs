mod marks;
mod read;
mod signs;

pub use marks::dollars;
use read::Reader;
use signs::{lowered, raised};

const LONGEST: usize = 8_000;

/// How a sign of a formula is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Letter,
    Plain,
    Name,
    Under,
    Between,
    Comma,
    Large,
}

/// A part of a formula.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Math {
    Symbol {
        text: String,
        sign: Sign,
    },
    Space {
        width: u8,
    },
    Row {
        items: Vec<Math>,
    },
    Fraction {
        over: Vec<Math>,
        under: Vec<Math>,
        bar: bool,
    },
    Root {
        index: Vec<Math>,
        body: Vec<Math>,
    },
    Script {
        base: Vec<Math>,
        up: Vec<Math>,
        under: Vec<Math>,
    },
    Stack {
        base: Vec<Math>,
        over: Vec<Math>,
        under: Vec<Math>,
    },
    Accent {
        mark: String,
        body: Vec<Math>,
    },
    Fence {
        open: String,
        body: Vec<Math>,
        close: String,
    },
    Grid {
        rows: Vec<Vec<Vec<Math>>>,
        equations: bool,
    },
}

/// Read a formula; what is not known stays as it was written.
#[must_use]
pub fn read(tex: &str) -> Vec<Math> {
    if tex.len() > LONGEST {
        return vec![Math::Symbol {
            text: tex.to_owned(),
            sign: Sign::Plain,
        }];
    }
    Reader::new(tex).all()
}

/// How many lines of type the highest of these parts is.
#[must_use]
pub fn most(items: &[Math]) -> u32 {
    items.iter().map(lines).max().unwrap_or(1)
}

/// About how many lines of type a part is high, for the signs around it.
#[must_use]
pub fn lines(part: &Math) -> u32 {
    match part {
        Math::Symbol { sign: Sign::Large, .. } => 2,
        Math::Symbol { .. } | Math::Space { .. } => 1,
        Math::Row { items } => most(items),
        Math::Fraction { over, under, .. } => most(over) + most(under),
        Math::Root { body, .. } | Math::Accent { body, .. } | Math::Fence { body, .. } => most(body),
        Math::Script { base, .. } => most(base),
        Math::Stack { base, over, under } => most(base) + u32::from(!over.is_empty()) + u32::from(!under.is_empty()),
        Math::Grid { rows, .. } => rows.iter().map(|r| r.iter().map(|c| most(c)).max().unwrap_or(1)).sum(),
    }
}

/// Whether some letters of a line are slanted.
pub type Slanted = (String, bool);

fn add(out: &mut Vec<Slanted>, text: &str, slanted: bool) {
    match out.last_mut() {
        Some((last, same)) if *same == slanted => last.push_str(text),
        _ => out.push((text.to_owned(), slanted)),
    }
}

fn held(items: &[Math], inner: Vec<Slanted>, longest: usize, out: &mut Vec<Slanted>) {
    let simple = matches!(
        items,
        [] | [Math::Symbol { .. } | Math::Fence { .. } | Math::Accent { .. }]
    );
    let letters = || inner.iter().flat_map(|(text, _)| text.chars());
    let simple = simple || (letters().all(char::is_alphanumeric) && letters().nth(longest).is_none());
    add(out, if simple { "" } else { "(" }, false);
    for (text, slanted) in inner {
        add(out, &text, slanted);
    }
    add(out, if simple { "" } else { ")" }, false);
}

fn script(items: &[Math], shift: fn(&str) -> Option<String>, sign: &str, out: &mut Vec<Slanted>) {
    if items.is_empty() {
        return;
    }
    let inner = line(items);
    let whole: String = inner.iter().map(|(text, _)| text.as_str()).collect();
    if let Some(text) = shift(&whole) {
        add(out, &text, false);
        return;
    }
    add(out, sign, false);
    held(items, inner, 1, out);
}

fn parts(items: &[Math], out: &mut Vec<Slanted>) {
    for (at, item) in items.iter().enumerate() {
        match item {
            Math::Symbol { text, sign } => match sign {
                Sign::Letter => add(out, text, true),
                Sign::Between if at > 0 => add(out, &format!(" {text} "), false),
                Sign::Name | Sign::Under if at + 1 < items.len() => add(out, &format!("{} ", text.trim_end()), false),
                Sign::Comma => add(out, &format!("{text} "), false),
                _ => add(out, text, false),
            },
            Math::Space { width } => add(out, if *width > 4 { " " } else { "" }, false),
            Math::Row { items } => parts(items, out),
            Math::Fraction { over, under, .. } => {
                held(over, line(over), LONGEST, out);
                add(out, "/", false);
                held(under, line(under), LONGEST, out);
            }
            Math::Root { index, body } => {
                script(index, raised, "", out);
                add(out, "√", false);
                held(body, line(body), 1, out);
            }
            Math::Script { base, up, under } | Math::Stack { base, over: up, under } => {
                parts(base, out);
                script(under, lowered, "_", out);
                script(up, raised, "^", out);
                if matches!(item, Math::Stack { .. }) {
                    add(out, " ", false);
                }
            }
            Math::Accent { mark, body } => {
                parts(body, out);
                let mark = match mark.as_str() {
                    "^" => "\u{302}",
                    "‾" => "\u{304}",
                    "→" => "\u{20d7}",
                    "~" => "\u{303}",
                    "¨" => "\u{308}",
                    _ => "\u{307}",
                };
                if let Some((last, _)) = out.last_mut() {
                    last.push_str(mark);
                }
            }
            Math::Fence { open, body, close } => {
                add(out, open, false);
                parts(body, out);
                add(out, close, false);
            }
            Math::Grid { rows, .. } => {
                for (at, row) in rows.iter().enumerate() {
                    add(out, if at > 0 { "; " } else { "" }, false);
                    for (at, cell) in row.iter().enumerate() {
                        add(out, if at > 0 { " " } else { "" }, false);
                        parts(cell, out);
                    }
                }
            }
        }
    }
}

/// A formula on one line, for the middle of a sentence.
#[must_use]
pub fn line(items: &[Math]) -> Vec<Slanted> {
    let mut out = Vec::new();
    parts(items, &mut out);
    out.retain(|(text, _)| !text.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(tex: &str) -> String {
        line(&read(tex)).into_iter().map(|(text, _)| text).collect()
    }

    #[test]
    fn formulas_read_on_one_line() {
        for (tex, text) in [
            ("E = mc^2", "E = mc²"),
            (r"x_{n+1} \le \frac{a+b}{2c}", "xₙ₊₁ ≤ (a + b)/2c"),
            (r"\sqrt[3]{x^2 + 1}", "³√(x² + 1)"),
            (r"\sum_{i=1}^{n} i", "∑ᵢ₌₁ⁿ i"),
            (r"\alpha \to \infty, \sin\theta", "α → ∞, sin θ"),
            (r"f'(x) \in \mathbb{R}", "f′(x) ∈ ℝ"),
            (r"\vec{v} \not= \hat x", "v\u{20d7} ≠ x\u{302}"),
            (r"e^{i\pi Q}", "e^(iπQ)"),
            (r"\text{if } x < 0", "if x < 0"),
            (r"\nosuch{x}", r"\nosuch x"),
            ("x = -1 - 2", "x = −1 − 2"),
        ] {
            assert_eq!(flat(tex), text, "{tex}");
        }
        assert_eq!(line(&read("2x"))[1], ("x".into(), true));
    }

    #[test]
    fn a_formula_keeps_its_shape() {
        let Some(Math::Fence { open, body, close }) = read(r"\begin{cases} 1 & x > 0 \\ 0 \end{cases}").pop() else {
            panic!("no fence")
        };
        assert_eq!((open.as_str(), close.as_str()), ("{", ""));
        assert!(matches!(&body[0], Math::Grid { rows, equations: false } if rows.len() == 2 && rows[0].len() == 2));
        assert_eq!(lines(&body[0]), 2);
        let all = read(r"\left( \frac{1}{2} \right)^2");
        assert!(matches!(&all[0], Math::Script { base, .. } if matches!(&base[0], Math::Fence { .. })));
        let sum = read(r"\sum_{i}^{n} \int_0^1");
        assert!(
            matches!((&sum[0], &sum[1]), (Math::Stack { .. }, Math::Script { .. })),
            "{sum:?}"
        );
        let both = read("x^2_i");
        assert!(matches!(&both[0], Math::Script { up, under, .. } if up.len() == 1 && under.len() == 1));
    }

    #[test]
    fn broken_and_endless_formulas_end() {
        for tex in [
            "{",
            "}",
            "x^",
            r"\frac{1",
            r"\left(",
            r"\begin{matrix} 1 &",
            "a}b",
            "&",
            r"\",
            r"\sqrt[",
            "^2",
        ] {
            assert!(flat(tex).len() < 9, "{tex}");
        }
        assert_eq!(flat("a}b"), "ab");
        for part in [
            "{",
            r"\sqrt",
            r"\left(",
            "x^",
            "x'",
            "^{",
            r"\not",
            r"\begin{matrix}",
            r"\sum_",
            "{x}^",
        ] {
            let long = part.repeat(LONGEST / part.len());
            assert!(flat(&long).len() < 4 * LONGEST, "{part}");
        }
        assert_eq!(read(&"x".repeat(9_000)).len(), 1);
    }
}
