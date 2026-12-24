//! What Claude costs: counted from what each answer says it took, by month, and
//! stopped at a limit.
//!
//! The count is on the careful side. What is refused is counted though some of it is
//! not billed, a model that is not in the table is taken for the dearest there is, and
//! what is under way counts as if it had already cost what such a thing usually does.

use std::{collections::BTreeMap, time::SystemTime};

use serde_json::Value;

use super::{Spent, when};

/// Fifty dollars a month, unless the user sets another limit.
const LIMIT: u64 = 50_000_000;
/// How many months are kept.
const MONTHS: usize = 24;

/// What one token costs, in thousandths of a millionth of a dollar: with two dollars for
/// a million of them that is 2,000.
struct Price {
    model: &'static str,
    input: u64,
    output: u64,
    /// Reading from the cache.
    read: u64,
}

/// As of December 2026. (platform.claude.com/docs/en/about-claude/pricing)
const PRICES: &[Price] = &[
    Price {
        model: "claude-haiku-5-5",
        input: 100,
        output: 500,
        read: 10,
    },
    Price {
        model: "claude-sonnet-5-6",
        input: 2_000,
        output: 10_000,
        read: 100,
    },
    // What may take over from it.
    Price {
        model: "claude-sonnet-5-5",
        input: 2_000,
        output: 10_000,
        read: 100,
    },
    Price {
        model: "claude-sonnet-5",
        input: 2_000,
        output: 10_000,
        read: 200,
    },
];
const DEAREST: Price = Price {
    model: "",
    input: 10_000,
    output: 50_000,
    read: 1_000,
};
/// Haiku costs five times as much when it is given more than this.
const LONG: u64 = 100_000;

/// What an answer cost, in millionths of a dollar, by its `usage` as the server sends
/// it. If several models had a go at it, each is counted at its own price.
pub fn cost(model: &str, usage: &Value, batch: bool) -> u64 {
    let rounds = usage["iterations"].as_array().filter(|all| !all.is_empty());
    let thousandths: u64 = match rounds {
        Some(rounds) => rounds
            .iter()
            .map(|round| one(round["model"].as_str().unwrap_or(model), round, usage))
            .fold(0, u64::saturating_add),
        None => one(model, usage, usage),
    };
    let thousandths = if batch { thousandths / 2 } else { thousandths };
    thousandths.div_ceil(1_000)
}

/// In thousandths of a millionth.
fn one(model: &str, round: &Value, usage: &Value) -> u64 {
    let price = PRICES.iter().find(|p| p.model == model).unwrap_or(&DEAREST);
    // (More than any answer has is nonsense, and must not stop the counting for good.)
    let tokens = |value: &Value| value.as_u64().unwrap_or(0).min(10_000_000);
    let (fresh, read) = (
        tokens(&round["input_tokens"]),
        tokens(&round["cache_read_input_tokens"]),
    );
    let written = tokens(&round["cache_creation_input_tokens"]);
    // What is kept for an hour costs twice as much to write, else a quarter more.
    let hour = tokens(&round["cache_creation"]["ephemeral_1h_input_tokens"]).min(written);
    let long = model.starts_with("claude-haiku") && fresh + read + written > LONG;
    let sum = fresh * price.input
        + (written - hour) * price.input * 5 / 4
        + hour * price.input * 2
        + read * price.read
        + tokens(&round["output_tokens"]) * price.output;
    let sum = if long { sum * 5 } else { sum };
    // Kept to one country, by the settings of the user's own account there.
    match usage["inference_geo"].as_str() {
        Some(place) if !["global", "not_available"].contains(&place) => sum * 11 / 10,
        _ => sum,
    }
}

/// What something is taken to cost before it has: so many characters given to a model,
/// and so many tokens of an answer.
pub fn estimate(model: &str, characters: usize, output: u64, batch: bool) -> u64 {
    let price = PRICES.iter().find(|p| p.model == model).unwrap_or(&DEAREST);
    let sum = (characters as u64 / 3) * price.input + output * price.output;
    sum / if batch { 2_000 } else { 1_000 }
}

/// Spending as it is kept: by month, in millionths of a dollar.
pub struct Purse<'a> {
    pub spent: &'a mut BTreeMap<String, u64>,
    pub limit: Option<u64>,
}

impl Purse<'_> {
    pub fn add(&mut self, cost: u64, now: SystemTime) {
        let month = self.spent.entry(when::month(now)).or_default();
        *month = month.saturating_add(cost);
        while self.spent.len() > MONTHS {
            self.spent.pop_first();
        }
    }

    pub fn shown(&self, now: SystemTime) -> Spent {
        Spent {
            month: self.spent.get(&when::month(now)).copied().unwrap_or(0),
            limit: self.limit.unwrap_or(LIMIT),
        }
    }

    /// Whether something may be asked that costs about so much, with what is under way.
    pub fn allows(&self, about: u64, under_way: u64, now: SystemTime) -> bool {
        let Spent { month, limit } = self.shown(now);
        month.saturating_add(under_way).saturating_add(about) <= limit
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_answer_costs_what_the_price_list_says() {
        let usage = json!({ "input_tokens": 10_000, "output_tokens": 2_000 });
        // Two cents for what went in and two for what came out.
        assert_eq!(cost("claude-sonnet-5-6", &usage, false), 40_000);
        assert_eq!(cost("claude-sonnet-5-6", &usage, true), 20_000);
        assert_eq!(cost("claude-haiku-5-5", &usage, false), 2_000);
        assert_eq!(cost("claude-something-new", &usage, false), 200_000);
        let cached = json!({ "input_tokens": 0, "output_tokens": 0, "cache_read_input_tokens": 10_000,
            "cache_creation_input_tokens": 10_000, "cache_creation": { "ephemeral_1h_input_tokens": 4_000 } });
        assert_eq!(
            cost("claude-sonnet-5-6", &cached, false),
            1_000 + 15_000 + 16_000
        );
        let long = json!({ "input_tokens": 200_000, "output_tokens": 1_000 });
        assert_eq!(cost("claude-haiku-5-5", &long, false), 102_500);
        let at_home = json!({ "input_tokens": 10_000, "output_tokens": 0, "inference_geo": "us" });
        assert_eq!(cost("claude-sonnet-5-6", &at_home, false), 22_000);
        // The least there is is not nothing.
        assert_eq!(
            cost("claude-haiku-5-5", &json!({ "input_tokens": 1 }), true),
            1
        );
    }

    #[test]
    fn when_another_model_took_over_both_are_counted() {
        let usage = json!({ "input_tokens": 400, "output_tokens": 200, "iterations": [
            { "type": "message", "model": "claude-sonnet-5-6", "input_tokens": 1_000, "output_tokens": 0 },
            { "type": "fallback_message", "model": "claude-sonnet-5-5", "input_tokens": 400, "output_tokens": 200 },
        ] });
        assert_eq!(
            cost("claude-sonnet-5-5", &usage, false),
            2_000 + 800 + 2_000
        );
    }

    #[test]
    fn rubbish_for_a_usage_costs_nothing_and_does_not_overflow() {
        for usage in [
            json!(null),
            json!([]),
            json!({ "input_tokens": -4, "iterations": 7 }),
        ] {
            assert_eq!(cost("claude-sonnet-5-6", &usage, false), 0);
        }
        let much = json!({ "input_tokens": u64::MAX, "output_tokens": u64::MAX, "cache_read_input_tokens": u64::MAX,
            "cache_creation_input_tokens": u64::MAX });
        assert!(cost("x", &much, false) > 0);
    }

    #[test]
    fn spending_is_kept_by_month_and_stops_at_the_limit() {
        let day = |text: &str| when::day_named(text).unwrap();
        let mut spent = BTreeMap::new();
        let mut purse = Purse {
            spent: &mut spent,
            limit: Some(1_000),
        };
        purse.add(600, day("2026-12-31"));
        purse.add(300, day("2026-12-31"));
        assert_eq!(purse.shown(day("2026-12-31")).month, 900);
        assert!(purse.allows(100, 0, day("2026-12-31")));
        assert!(!purse.allows(100, 1, day("2026-12-31")));
        assert!(purse.allows(1_000, 0, day("2027-01-01")));
        // A clock that is put back finds what was spent then.
        assert!(!purse.allows(101, 0, day("2026-12-01")));
        for year in 2027..2090 {
            purse.add(1, day(&format!("{year}-01-01")));
        }
        assert_eq!(spent.len(), MONTHS);
        let mut none = BTreeMap::new();
        let purse = Purse {
            spent: &mut none,
            limit: None,
        };
        assert_eq!(purse.shown(day("2026-12-31")).limit, LIMIT);
    }
}
