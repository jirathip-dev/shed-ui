use std::collections::BTreeMap;
use std::sync::Arc;

use shed_client::Calls;
use shed_client::proto::{Cost, Method, Tokens, UsageDay, UsageParams};
use shed_ui_core::{Bar, Block, Glyph, Page, Row, fmt};

use super::{Doors, empty, section, tabs};
use crate::Error;
use crate::hub::Hub;
use crate::pages::accounts::limits;

pub(super) const ENTRY: Doors = Doors {
    shows: &[("usage", |hub, rest| Ok(hub.usage_page(rest)))],
    acts: &[],
};

const RANGES: [(&str, &str); 3] = [("7", "7 days"), ("30", "30 days"), ("90", "90 days")];

pub const fn all(t: Tokens) -> u64 {
    t.input
        .saturating_add(t.output)
        .saturating_add(t.cache_read)
        .saturating_add(t.cache_write)
}

#[derive(Default, Clone)]
pub struct Sum {
    pub tokens: Tokens,
    pub cost: BTreeMap<String, f64>,
    unknown: bool,
}

impl Sum {
    fn add(&mut self, day: &UsageDay) {
        self.tokens = self.tokens.plus(day.tokens);
        match &day.cost {
            Cost::Known(money) => *self.cost.entry(money.currency.clone()).or_default() += money.amount,
            Cost::Unknown(_) => self.unknown = true,
        }
    }

    fn price(&self) -> String {
        let known: Vec<String> = self
            .cost
            .iter()
            .filter(|(_, amount)| **amount > 0.0)
            .map(|(currency, amount)| format!("{amount:.2} {currency}"))
            .collect();
        match (known.is_empty(), self.unknown) {
            (true, true) => "no price known".to_owned(),
            (true, false) => String::new(),
            (false, true) => format!("{} and more", known.join(" + ")),
            (false, false) => known.join(" + "),
        }
    }

    pub fn row(&self, glyph: Glyph, name: &str) -> Row {
        let t = self.tokens;
        let cached = t.cache_share().map_or_default(|p| format!(" · {p}% from cache"));
        Row::new(glyph, name)
            .about(format!(
                "{} in, {} out{cached}",
                fmt::count(t.input.saturating_add(t.cache_read).saturating_add(t.cache_write)),
                fmt::count(t.output)
            ))
            .side(
                [fmt::count(all(t)), self.price()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · "),
            )
    }
}

fn grouped(days: &[UsageDay], key: impl Fn(&UsageDay) -> String) -> Vec<(String, Sum)> {
    let mut out: BTreeMap<String, Sum> = BTreeMap::new();
    for day in days {
        out.entry(key(day)).or_default().add(day);
    }
    let mut out: Vec<_> = out.into_iter().collect();
    out.sort_by_key(|(_, sum)| std::cmp::Reverse(all(sum.tokens)));
    out
}

/// The days of a range, from the first on.
pub fn days(from: jiff::civil::Date, count: i64) -> impl Iterator<Item = jiff::civil::Date> {
    (0..count).filter_map(move |n| from.checked_add(jiff::Span::new().days(n)).ok())
}

fn bars(days: &[UsageDay], from: jiff::civil::Date, count: i64) -> Vec<Bar> {
    let sums: BTreeMap<String, Sum> = grouped(days, |d| d.day.clone()).into_iter().collect();
    self::days(from, count)
        .map(|date| {
            let value = sums.get(&date.to_string()).map_or(0, |s| all(s.tokens));
            Bar {
                name: date.strftime("%-d %b").to_string(),
                value,
                label: fmt::count(value),
            }
        })
        .collect()
}

fn shed_days(shed: &impl Calls, params: &UsageParams) -> Result<Vec<UsageDay>, Error> {
    let answer = shed.call_raw(Method::AccountUsage, serde_json::to_value(params)?)?;
    Ok(serde_json::from_value(answer)?)
}

fn totals(used: &[UsageDay], from: jiff::civil::Date, count: i64) -> Vec<Block> {
    let mut total = Sum::default();
    for day in used {
        total.add(day);
    }
    let mut blocks: Vec<Block> = vec![total.row(Glyph::Chart, "Total").into()];
    blocks.push(Block::Bars {
        title: "Tokens a day".into(),
        bars: bars(used, from, count),
    });
    if used.is_empty() {
        blocks.push(empty("No agent used any tokens in these days"));
        return blocks;
    }
    blocks.push(section("By agent", ""));
    let by_agent = grouped(used, |d| d.agent.clone());
    let row = |(id, sum): &(String, Sum)| {
        let row = sum.row(Glyph::Agent, &fmt::agent_name(id));
        Block::from(Row {
            agent: Some(id.clone()),
            ..row
        })
    };
    blocks.extend(by_agent.iter().map(row));
    blocks.push(section("By account", ""));
    let by_account = grouped(used, |d| format!("{} · {}", fmt::agent_name(&d.provider), d.account));
    blocks.extend(by_account.iter().map(|(name, sum)| sum.row(Glyph::Person, name).into()));
    blocks
}

impl Hub {
    pub(super) fn usage_page(self: &Arc<Self>, range: &str) -> Page {
        let count: i64 = range.parse().ok().filter(|n| (1..=90).contains(n)).unwrap_or(30);
        let today = jiff::Zoned::now().date();
        let from = today.checked_sub(jiff::Span::new().days(count - 1)).unwrap_or(today);
        let params = UsageParams {
            from: from.to_string(),
            to: today.to_string(),
            account: None,
            agent: None,
        };
        let shed = self.shed();
        let mut blocks = match shed_days(&shed, &params) {
            Ok(used) => totals(&used, from, count),
            Err(e) => vec![empty(e.0)],
        };
        let (models, reading) = self.model_blocks(from, count);
        blocks.extend(models);
        let known = shed.accounts(None).unwrap_or_default();
        let limits: Vec<Block> = known.iter().flat_map(limits).map(Block::from).collect();
        if !limits.is_empty() {
            blocks.push(section("Limits", "How much of each subscription's window is used"));
            blocks.extend(limits);
        }
        Page {
            title: "Usage".into(),
            tabs: tabs("usage", &count.to_string(), &RANGES),
            blocks,
            refresh: if reading { 2 } else { 120 },
            ..Page::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn days_without_use_still_have_a_bar_and_currencies_stay_apart() {
        let day = |day: &str, cost: serde_json::Value| -> UsageDay {
            serde_json::from_value(
                json!({"day": day, "provider": "claude", "account": "default", "agent": "claude-acp",
                "tokens": {"input": 10, "cache_read": 0, "cache_write": 0, "output": 5}, "cost": cost}),
            )
            .unwrap()
        };
        let days = [
            day("2030-01-01", json!({"amount": 1.5, "currency": "USD"})),
            day("2030-01-03", json!({"amount": 2.0, "currency": "EUR"})),
            day("2030-01-03", json!("unknown")),
        ];
        let made = bars(&days, jiff::civil::date(2030, 1, 1), 3);
        assert_eq!(made.iter().map(|b| b.value).collect::<Vec<_>>(), [15, 0, 30]);
        let all = grouped(&days, |d| d.agent.clone());
        assert_eq!(all[0].1.price(), "2.00 EUR + 1.50 USD and more");
    }
}
