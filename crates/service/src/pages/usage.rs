use std::collections::BTreeMap;

use shed_client::Calls as _;
use shed_client::proto::{Cost, Method, Tokens, UsageDay, UsageParams};
use shed_ui_core::{Bar, Block, Glyph, Page, Row, fmt};

use super::{empty, section, tabs};
use crate::Error;
use crate::hub::Hub;
use crate::pages::accounts::limits;

const RANGES: [(&str, &str); 3] = [("7", "7 days"), ("30", "30 days"), ("90", "90 days")];

const fn all(t: Tokens) -> u64 {
    t.input
        .saturating_add(t.output)
        .saturating_add(t.cache_read)
        .saturating_add(t.cache_write)
}

#[derive(Default, Clone)]
struct Sum {
    tokens: Tokens,
    cost: BTreeMap<String, f64>,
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

    fn row(&self, glyph: Glyph, name: &str) -> Row {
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

fn bars(days: &[UsageDay], from: jiff::civil::Date, count: i64) -> Vec<Bar> {
    let sums: BTreeMap<String, Sum> = grouped(days, |d| d.day.clone()).into_iter().collect();
    (0..count)
        .filter_map(|n| from.checked_add(jiff::Span::new().days(n)).ok())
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

impl Hub {
    pub(super) fn usage_page(&self, range: &str) -> Result<Page, Error> {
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
        let answer = shed.call_raw(Method::AccountUsage, serde_json::to_value(params)?)?;
        let days: Vec<UsageDay> = serde_json::from_value(answer)?;
        let mut total = Sum::default();
        for day in &days {
            total.add(day);
        }
        let mut blocks: Vec<Block> = vec![total.row(Glyph::Chart, "Total").into()];
        blocks.push(Block::Bars {
            title: "Tokens a day".into(),
            bars: bars(&days, from, count),
        });
        if days.is_empty() {
            blocks.push(empty("No agent used any tokens in these days"));
        } else {
            blocks.push(section("By agent", ""));
            let by_agent = grouped(&days, |d| d.agent.clone());
            blocks.extend(
                by_agent
                    .iter()
                    .map(|(id, sum)| sum.row(Glyph::Agent, &fmt::agent_name(id)).into()),
            );
            blocks.push(section("By account", ""));
            let by_account = grouped(&days, |d| format!("{} · {}", fmt::agent_name(&d.provider), d.account));
            blocks.extend(by_account.iter().map(|(name, sum)| sum.row(Glyph::Person, name).into()));
        }
        let known = shed.accounts(None).unwrap_or_default();
        let limits: Vec<Block> = known.iter().flat_map(limits).map(Block::from).collect();
        if !limits.is_empty() {
            blocks.push(section("Limits", "How much of each subscription's window is used"));
            blocks.extend(limits);
        }
        Ok(Page {
            title: "Usage".into(),
            tabs: tabs("usage", &count.to_string(), &RANGES),
            blocks,
            refresh: 120,
            ..Page::default()
        })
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
