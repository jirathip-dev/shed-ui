use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

/// The most series a chart tells apart by colour.
pub const SERIES: usize = 4;
/// The top of a chart's height, which every place in it counts towards.
pub const TOP: u32 = 10_000;
const BARS: usize = 60;
const LINES: usize = 500;

/// How a chart draws its numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphKind {
    #[default]
    Bars,
    Lines,
}

/// A chart with every place worked out, so that an app only draws it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Graph {
    pub title: String,
    pub shape: GraphKind,
    /// What the numbers belong to, from left to right.
    pub names: Vec<String>,
    /// Which of the names fit below the chart.
    pub named: Vec<u32>,
    pub series: Vec<Series>,
    /// The lines across it, from the bottom up.
    pub marks: Vec<Spot>,
    /// Where bars start.
    pub zero: u32,
}

/// Numbers that belong together.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Series {
    pub name: String,
    pub points: Vec<Spot>,
}

/// A place between the bottom, 0, and [`TOP`], with what it stands for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spot {
    pub at: u32,
    pub label: String,
}

pub(crate) fn whole(value: f64) -> u32 {
    format!("{value:.0}").parse().unwrap_or_default()
}

fn plain(value: f64) -> String {
    let size = value.abs();
    let digits = match size {
        0.0..0.01 => 5,
        0.01..1. => 3,
        1. ..100. => 2,
        100. ..1_000. => 1,
        _ => 0,
    };
    let text = format!("{size:.digits$}");
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::new();
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    let part = part.trim_end_matches('0');
    if !part.is_empty() {
        write!(out, ".{part}").ok();
    }
    out
}

fn short(value: f64) -> String {
    let steps = [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")];
    let big = steps.into_iter().find(|(from, _)| value.abs() >= *from);
    match big.filter(|_| value.abs() >= 10_000.) {
        Some((from, name)) => format!("{}{name}", plain(value / from)),
        None => plain(value),
    }
}

fn with_unit(text: &str, below: bool, unit: &str) -> String {
    let sign = if below { "\u{2212}" } else { "" };
    match unit {
        "" => format!("{sign}{text}"),
        "$" | "€" | "£" | "¥" | "฿" => format!("{sign}{unit}{text}"),
        "%" => format!("{sign}{text}%"),
        _ => format!("{sign}{text} {unit}"),
    }
}

fn step(span: f64) -> f64 {
    let rough = span / 4.;
    let ten = 10f64.powf(rough.log10().floor());
    let nice = [1., 2., 5.].into_iter().find(|n| n * ten >= rough * 0.999);
    nice.unwrap_or(10.) * ten
}

fn named(names: &[String]) -> Vec<u32> {
    let letters: usize = names.iter().map(|n| n.chars().count().max(2)).sum();
    let every = if names.len() <= 8 && letters <= 48 {
        1
    } else {
        names.len().div_ceil(4).max(2)
    };
    let few = (0..names.len()).step_by(every);
    few.filter_map(|at| u32::try_from(at).ok()).collect()
}

impl Graph {
    /// Work out a chart. The answer says what is wrong when it cannot be drawn.
    pub fn new(
        title: &str,
        shape: GraphKind,
        names: Vec<String>,
        numbers: &[(String, Vec<f64>)],
        unit: &str,
    ) -> Result<Self, String> {
        let most = if shape == GraphKind::Bars { BARS } else { LINES };
        if names.is_empty() || names.len() > most {
            return Err(format!("Give 1 to {most} names"));
        }
        if numbers.is_empty() || numbers.len() > SERIES {
            return Err(format!(
                "Give 1 to {SERIES} series. Put the rest together, or make another chart"
            ));
        }
        if let Some((name, _)) = numbers.iter().find(|(_, v)| v.len() != names.len()) {
            return Err(format!(
                "\"{name}\" needs one number for each of the {} names",
                names.len()
            ));
        }
        let all = || numbers.iter().flat_map(|(_, v)| v.iter().copied());
        if all().any(|v| !v.is_finite() || v.abs() > 1e15) {
            return Err("One of the numbers is too large".into());
        }
        let (low, high) = (all().fold(f64::MAX, f64::min), all().fold(f64::MIN, f64::max));
        let far = shape == GraphKind::Lines && low > high * 0.5 && high > low;
        let (low, high) = if far { (low, high) } else { (low.min(0.), high.max(0.)) };
        let step = step(if high > low { high - low } else { 1. });
        let (bottom, top) = ((low / step).floor() * step, (high / step).ceil() * step);
        let top = if top > bottom { top } else { bottom + step };
        let place = |v: f64| whole((v - bottom) / (top - bottom) * f64::from(TOP));
        let mark = |v: f64, text: String| Spot {
            at: place(v),
            label: with_unit(&text, v < 0., unit),
        };
        let lines = whole((top - bottom) / step);
        Ok(Self {
            title: title.to_owned(),
            shape,
            named: named(&names),
            names,
            series: numbers
                .iter()
                .map(|(name, values)| Series {
                    name: name.clone(),
                    points: values.iter().map(|v| mark(*v, plain(*v))).collect(),
                })
                .collect(),
            marks: (0..=lines)
                .map(|n| f64::from(n).mul_add(step, bottom))
                .map(|v| if v.abs() < step / 2. { 0. } else { v })
                .map(|v| mark(v, short(v)))
                .collect(),
            zero: if bottom >= 0. { 0 } else { place(0f64.min(top)) },
        })
    }

    /// Everything one place says, such as `May: 12 h`, a line for each series.
    #[must_use]
    pub fn said(&self, at: usize) -> String {
        let name = self.names.get(at).map_or("", String::as_str);
        let label = |s: &Series| s.points.get(at).map_or_default(|p| p.label.clone());
        match self.series.as_slice() {
            [one] => format!("{name}: {}", label(one)),
            many => many
                .iter()
                .fold(name.to_owned(), |all, s| format!("{all}\n{}: {}", s.name, label(s))),
        }
    }

    /// The same numbers as a Markdown table.
    #[must_use]
    pub fn table(&self) -> String {
        let cell = |text: &str| text.replace('|', "\\|");
        let line = |cells: Vec<String>| format!("| {} |", cells.join(" | "));
        let head = std::iter::once(String::new()).chain(self.series.iter().map(|s| cell(&s.name)));
        let rule = vec!["---".to_owned(); self.series.len() + 1];
        let rows = self.names.iter().enumerate().map(|(at, name)| {
            let labels = self
                .series
                .iter()
                .filter_map(|s| s.points.get(at))
                .map(|p| cell(&p.label));
            line(std::iter::once(cell(name)).chain(labels).collect())
        });
        let lines: Vec<String> = [line(head.collect()), line(rule)].into_iter().chain(rows).collect();
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chart(shape: GraphKind, values: &[f64], unit: &str) -> Graph {
        let names = (0..values.len()).map(|n| format!("d{n}")).collect();
        Graph::new("t", shape, names, &[("a".into(), values.to_vec())], unit).unwrap()
    }

    fn marks(chart: &Graph) -> Vec<&str> {
        chart.marks.iter().map(|m| m.label.as_str()).collect()
    }

    #[test]
    fn bars_start_at_zero_and_lines_may_not() {
        let bars = chart(GraphKind::Bars, &[90., 100.], "$");
        assert_eq!(marks(&bars), ["$0", "$50", "$100"]);
        assert_eq!((bars.zero, bars.series[0].points[0].at), (0, 9_000));
        let lines = chart(GraphKind::Lines, &[90., 100.], "%");
        assert_eq!(marks(&lines), ["90%", "95%", "100%"]);
        assert_eq!(lines.series[0].points[0].at, 0);
    }

    #[test]
    fn numbers_below_zero_hang_from_it() {
        let both = chart(GraphKind::Bars, &[-20_000., 40_000.], "");
        assert_eq!(marks(&both), ["−20K", "0", "20K", "40K"]);
        assert_eq!((both.zero, both.series[0].points[0].at), (3_333, 0));
        assert_eq!(both.said(0), "d0: −20,000");
        let below = chart(GraphKind::Bars, &[-3., -1.], "");
        assert_eq!((below.zero, below.marks.last().unwrap().at), (TOP, TOP));
    }

    #[test]
    fn small_flat_and_empty_numbers_still_make_a_chart() {
        assert_eq!(
            chart(GraphKind::Bars, &[0.0012], "s").series[0].points[0].label,
            "0.0012 s"
        );
        assert_eq!(marks(&chart(GraphKind::Lines, &[0., 0.], "")).first(), Some(&"0"));
        assert_eq!(chart(GraphKind::Lines, &[5., 5.], "").zero, 0);
        assert_eq!(
            chart(GraphKind::Bars, &[1_234_567.], "").series[0].points[0].label,
            "1,234,567"
        );
        assert_eq!(chart(GraphKind::Bars, &[100.], "").series[0].points[0].label, "100");
    }

    #[test]
    fn what_cannot_be_drawn_is_refused() {
        let names = || vec!["x".to_owned(), "y".to_owned()];
        let one = |values: &[f64]| vec![("a|b".to_owned(), values.to_vec())];
        let make = |names, numbers: &[_]| Graph::new("t", GraphKind::Bars, names, numbers, "");
        assert!(make(names(), &one(&[1.])).is_err());
        assert!(make(Vec::new(), &one(&[])).is_err());
        assert!(make(names(), &[]).is_err());
        assert!(make(names(), &one(&[1., f64::NAN])).is_err());
        assert!(make(names(), &vec![one(&[1., 2.]).remove(0); 5]).is_err());
        let good = make(names(), &one(&[1., 2.])).unwrap();
        assert_eq!(good.table(), "|  | a\\|b |\n| --- | --- |\n| x | 1 |\n| y | 2 |");
    }

    #[test]
    fn long_rows_of_names_are_thinned() {
        assert_eq!(chart(GraphKind::Bars, &[1.; 7], "").named.len(), 7);
        assert_eq!(chart(GraphKind::Lines, &[1.; 100], "").named, [0, 25, 50, 75]);
    }
}
