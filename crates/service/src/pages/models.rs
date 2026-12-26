use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use shed_ui_core::graph::{Graph, GraphKind, SERIES};
use shed_ui_core::{Action, Block, Glyph, Outcome, Row, fmt};

use super::usage::{Sum, all, days};
use super::{Args, Doors, done, empty, line, section, unknown};
use crate::hub::Hub;
use crate::spent::{Spent, countable};
use crate::{Error, fail, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[],
    acts: &[("usage", |hub, verb, args| hub.usage_act(verb, args))],
};

const READ: &str = "usage-read";
const PRICES: &str = "usage-prices";
const RATES: [(&str, &str); 4] = [
    ("input", "Input"),
    ("output", "Output"),
    ("cached", "Input from the cache"),
    ("written", "Input written to the cache"),
];

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
struct Price {
    input: f64,
    output: f64,
    cached: f64,
    written: f64,
}

fn float(n: u64) -> f64 {
    let [high, low] = [n >> 32, n & 0xffff_ffff].map(|half| u32::try_from(half).unwrap_or(u32::MAX));
    f64::from(high).mul_add(4_294_967_296., f64::from(low))
}

impl Price {
    fn rates(self) -> [f64; 4] {
        [self.input, self.output, self.cached, self.written]
    }

    fn of(self, spent: &Spent) -> f64 {
        let t = spent.tokens;
        let part = |count: u64, rate: f64| float(count) * rate / 1e6;
        part(t.input, self.input)
            + part(t.output, self.output)
            + part(t.cache_read, self.cached)
            + part(t.cache_write, self.written)
    }
}

fn price_form(model: &str, price: Option<Price>) -> Action {
    let name = if price.is_some() { "Change price" } else { "Set price" };
    let start = Action::new(name, "usage.price").arg("model", model);
    let rates = price.map(Price::rates);
    RATES.iter().enumerate().fold(start, |form, (at, (key, label))| {
        let now = rates.and_then(|r| r.get(at).copied());
        let label = format!("{label}, dollars for a million tokens");
        form.input(line(key, &label).value(now.map_or_default(|n| n.to_string())))
    })
}

fn grouped(spent: &[Spent], prices: &BTreeMap<String, Price>) -> Vec<(String, Sum)> {
    let mut sums: BTreeMap<String, Sum> = BTreeMap::new();
    for one in spent {
        let sum = sums.entry(one.model.clone()).or_default();
        sum.tokens = sum.tokens.plus(one.tokens);
        if let Some(price) = prices.get(&one.model) {
            *sum.cost.entry("USD".into()).or_default() += price.of(one);
        }
    }
    let mut sums: Vec<_> = sums.into_iter().collect();
    sums.sort_by_key(|(_, sum)| std::cmp::Reverse(all(sum.tokens)));
    sums
}

fn chart(spent: &[Spent], order: &[(String, Sum)], from: jiff::civil::Date, count: i64) -> Option<Graph> {
    let all_fit = order.len() <= SERIES;
    let alone = if all_fit { order.len() } else { SERIES - 1 };
    let days: Vec<_> = days(from, count).collect();
    let line = |holds: &dyn Fn(&str) -> bool| -> Vec<f64> {
        let mut sums: BTreeMap<&str, u64> = BTreeMap::new();
        for one in spent.iter().filter(|s| holds(&s.model)) {
            *sums.entry(&one.day).or_default() += all(one.tokens);
        }
        let on = |d: &jiff::civil::Date| sums.get(d.to_string().as_str()).copied();
        days.iter().map(|d| float(on(d).unwrap_or(0))).collect()
    };
    let (named, rest) = order.split_at_checked(alone)?;
    let mut series: Vec<(String, Vec<f64>)> = named
        .iter()
        .map(|(model, _)| (model.clone(), line(&|m| m == model)))
        .collect();
    if !rest.is_empty() {
        let others = line(&|m| rest.iter().any(|(model, _)| m == model));
        series.push(("Other models".into(), others));
    }
    let labels = days.iter().map(|d| d.strftime("%-d %b").to_string()).collect();
    Graph::new("Tokens a day by model", GraphKind::Lines, labels, &series, "").ok()
}

impl Hub {
    fn read_from(&self) -> BTreeSet<String> {
        self.world().db.get(READ).ok().flatten().unwrap_or_default()
    }

    pub(super) fn model_blocks(self: &Arc<Self>, from: jiff::civil::Date, count: i64) -> (Vec<Block>, bool) {
        let read = self.read_from();
        if !read.is_empty() && self.spent.due(now()) {
            let (hub, agents) = (Arc::clone(self), read.clone());
            std::thread::spawn(move || hub.spent.gather(&hub.config.home, &agents, now()));
        }
        let reading = self.spent.busy();
        let mut blocks = vec![section(
            "By model",
            "Counted from the logs that agents keep on this computer, for up to 92 days",
        )];
        let prices: BTreeMap<String, Price> = self.world().db.get(PRICES).ok().flatten().unwrap_or_default();
        let spent = match self.spent.since(&from.to_string()) {
            Ok(spent) => spent,
            Err(e) => {
                blocks.push(empty(e.0));
                Vec::new()
            }
        };
        blocks.extend(self.spent.trouble().map(empty));
        let order = grouped(&spent, &prices);
        if !order.is_empty() {
            blocks.extend(chart(&spent, &order, from, count).map(Block::Chart));
        }
        blocks.extend(order.iter().map(|(model, sum)| {
            let form = price_form(model, prices.get(model).copied());
            sum.row(Glyph::Agent, model).act(form).into()
        }));
        blocks.extend(countable().map(|agent| {
            let on = read.contains(agent);
            let (about, name) = if on {
                ("Its logs are counted", "Stop and forget")
            } else {
                ("Its logs are not read until you allow it", "Read its logs")
            };
            let act = Action::new(name, "usage.read")
                .arg("agent", agent)
                .arg("on", (!on).to_string());
            Row::new(Glyph::Gear, fmt::agent_name(agent))
                .about(about)
                .act(act)
                .into()
        }));
        (blocks, reading)
    }

    pub(super) fn usage_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "read" => {
                let Some(agent) = countable().find(|a| *a == args.get("agent")) else {
                    return fail("This agent keeps no logs that can be counted");
                };
                let mut read = self.read_from();
                if args.on("on") {
                    read.insert(agent.to_owned());
                } else {
                    read.remove(agent);
                    self.spent.forget(agent)?;
                }
                self.world().db.set(READ, &read)?;
                self.spent.stale();
                Ok(Outcome::default())
            }
            "price" => {
                let model = args.need("model")?.to_owned();
                let mut rates = [0.; 4];
                for ((key, label), rate) in RATES.iter().zip(&mut rates) {
                    let given = args.some(key).unwrap_or_else(|| "0".into());
                    let good = given
                        .trim_start_matches('$')
                        .parse()
                        .ok()
                        .filter(|r: &f64| (0. ..1e6).contains(r));
                    *rate = good.ok_or_else(|| Error(format!("{label} has to be a price such as 2.5")))?;
                }
                let [input, output, cached, written] = rates;
                let world = self.world();
                let mut prices: BTreeMap<String, Price> = world.db.get(PRICES)?.unwrap_or_default();
                if rates.iter().all(|r| *r <= 0.) {
                    prices.remove(&model);
                } else {
                    let price = Price {
                        input,
                        output,
                        cached,
                        written,
                    };
                    prices.insert(model, price);
                }
                world.db.set(PRICES, &prices)?;
                Ok(done("Price saved"))
            }
            _ => unknown(),
        }
    }
}
