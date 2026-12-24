//! What Claude costs: counted from what each answer says it took, by month, and
//! stopped at a limit.
//!
//! The count is on the careful side. What is refused is counted though some of it is
//! not billed, a model that is not in the table is taken for the dearest there is, and
//! what is under way counts as if it had already cost what such a thing usually does.

use std::{collections::BTreeMap, time::SystemTime};

use serde_json::Value;

use super::{
    Spent,
    store::{Money, Today},
    when,
};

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

/// What nobody asked for (judging mail, writing for what nobody has opened) costs no more
/// in one day than this part of the month's limit: whoever sends very much mail shall not
/// use it up.
const UNASKED: u64 = 10;

/// Spending, by month and by day, in millionths of a dollar.
impl Money {
    /// `unasked`: the user did not ask for it, nor look at what it is for.
    pub fn add(&mut self, cost: u64, unasked: bool, now: SystemTime) {
        let month = self.spent.entry(when::month(now)).or_default();
        *month = month.saturating_add(cost);
        while self.spent.len() > MONTHS {
            self.spent.pop_first();
        }
        if unasked {
            let today = self.today(now);
            today.spent = today.spent.saturating_add(cost);
        }
    }

    /// What was done today. (On another day it begins with nothing.)
    pub fn today(&mut self, now: SystemTime) -> &mut Today {
        let day = when::day_of(now);
        if self.today.day != day {
            self.today = Today {
                day,
                ..Today::default()
            };
        }
        &mut self.today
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

    /// The same for what nobody asked for, with what of that is under way.
    pub fn allows_unasked(&self, about: u64, under_way: u64, now: SystemTime) -> bool {
        let spent = match self.today.day == when::day_of(now) {
            true => self.today.spent,
            false => 0,
        };
        let most = self.shown(now).limit / UNASKED;
        spent.saturating_add(under_way).saturating_add(about) <= most
    }

    /// Take over what another copy of this knows more of: one of them is from a file that
    /// was lost.
    pub fn at_least(&mut self, limit: Option<u64>, spent: &BTreeMap<String, u64>) {
        self.limit = self.limit.or(limit);
        for (month, spent) in spent {
            let known = self.spent.entry(month.clone()).or_default();
            *known = (*known).max(*spent);
        }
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
        let mut money = Money {
            limit: Some(1_000),
            ..Money::default()
        };
        money.add(600, false, day("2026-12-31"));
        money.add(300, false, day("2026-12-31"));
        assert_eq!(money.shown(day("2026-12-31")).month, 900);
        assert!(money.allows(100, 0, day("2026-12-31")));
        assert!(!money.allows(100, 1, day("2026-12-31")));
        assert!(money.allows(1_000, 0, day("2027-01-01")));
        // A clock that is put back finds what was spent then.
        assert!(!money.allows(101, 0, day("2026-12-01")));
        for year in 2027..2090 {
            money.add(1, false, day(&format!("{year}-01-01")));
        }
        assert_eq!(money.spent.len(), MONTHS);
        assert_eq!(Money::default().shown(day("2026-12-31")).limit, LIMIT);
    }

    #[test]
    fn what_nobody_asked_for_costs_a_tenth_of_it_in_a_day_at_the_most() {
        let day = |text: &str| when::day_named(text).unwrap();
        let (one, next) = (day("2026-12-30"), day("2026-12-31"));
        let mut money = Money {
            limit: Some(10_000),
            ..Money::default()
        };
        assert!(money.allows_unasked(1_000, 0, one) && !money.allows_unasked(1_001, 0, one));
        money.add(900, true, one);
        assert!(money.allows_unasked(100, 0, one) && !money.allows_unasked(100, 1, one));
        // What the user asked for does not count for that, and is not held back by it.
        money.add(5_000, false, one);
        assert!(money.allows_unasked(100, 0, one) && money.allows(4_100, 0, one));
        assert_eq!(money.shown(one).month, 5_900);
        assert!(money.allows_unasked(1_000, 0, next));
        money.add(1, true, next);
        assert_eq!(
            (money.today.day.as_str(), money.today.spent),
            ("2026-12-31", 1)
        );
    }

    #[test]
    fn what_one_file_lost_the_other_knows() {
        let months = |all: &[(&str, u64)]| -> BTreeMap<String, u64> {
            all.iter()
                .map(|(month, spent)| ((*month).to_owned(), *spent))
                .collect()
        };
        let mut money = Money::default();
        money.at_least(Some(5), &months(&[("2026-11", 7), ("2026-12", 3)]));
        assert_eq!((money.limit, money.spent.len()), (Some(5), 2));
        money.at_least(Some(9), &months(&[("2026-12", 2)]));
        assert_eq!((money.limit, money.spent["2026-12"]), (Some(5), 3));
    }
}
