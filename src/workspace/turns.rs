//! The queue of the winter's visitors (see `crate::turns`), as the window
//! keeps it: told, twice a frame, which of them is on (the sleigh in the
//! air, the plow driving, a bird flying in, the elf peeking, something
//! crossing the bottom), once before they are looked at themselves, so
//! that one let go sets out in that same frame, and once after, so that
//! one that has just ended is seen to have. Whoever has something fall
//! due asks the queue for itself, where it is tended.
//!
//! This asks for no frame while nothing waits: only, while something
//! does, for one when the pause before it is over.

use super::*;
use crate::turns::{Act, Facts, Turns};
use crate::{perch, runners as visitors};

/// The queue.
#[derive(Default)]
pub(super) struct Queue {
    pub(super) turns: Turns,
}

/// What a `turn:` step of a test asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Order {
    /// One of a kind falls due now, by a seed.
    Due(Act, u64),
    /// Have the pause that runs end so many seconds from now.
    Pause(f64),
    /// Have nothing waiting and no pause.
    Off,
}

/// Read a `turn:` step. Anything after what it takes is a mistake, and
/// said to be.
fn order(command: &str) -> Result<Order> {
    let usage = || {
        anyhow::anyhow!(
            "turn:due:sleigh|plow|bird|elf|owl|reindeer|penguins|chase|carols|fox|snowball[:SEED]|pause:SECONDS|off"
        )
    };
    let mut parts = command.split(':');
    let order = match parts.next() {
        Some("due") => {
            let act = parts.next().and_then(Act::named).ok_or_else(usage)?;
            let seed = parts.next().map(str::parse).transpose()?;
            if act == Act::Plow && seed.is_some() {
                anyhow::bail!("turn:{command}: the plow takes no seed: it has one way to go");
            }
            Order::Due(act, seed.unwrap_or(1))
        }
        Some("pause") => {
            let secs: f64 = parts.next().ok_or_else(usage)?.parse()?;
            if !(0.0..=crate::turns::PAUSE.1).contains(&secs) {
                anyhow::bail!(
                    "turn:{command}: SECONDS is how long until the pause is over, from 0 to {:.0}",
                    crate::turns::PAUSE.1
                );
            }
            Order::Pause(secs)
        }
        Some("off") => Order::Off,
        _ => return Err(usage()),
    };
    match parts.next() {
        Some(_) => Err(usage()),
        None => Ok(order),
    }
}

impl Workspace {
    /// Why nothing takes turns now, if nothing does: it is not the season,
    /// the snow is off, or the window cannot be seen. (A window too small
    /// for the sleigh still has the others.)
    fn turns_grounded(&self) -> Option<santa::Grounded> {
        sleigh_grounded(
            self.in_winter(),
            self.options.config.snow,
            true,
            self.window_visible,
        )
    }

    /// Which of the visitors say they are on now.
    fn turns_facts(&self, now: Instant) -> Facts {
        let mut facts = Facts {
            grounded: self.turns_grounded().is_some(),
            ..Facts::default()
        };
        if facts.grounded {
            return facts;
        }
        self.perches.tell(now, &mut facts);
        let mut on = |act: Act, is: bool| facts.on[act.index()] = is;
        on(Act::Sleigh, self.santa.flying());
        on(Act::Plow, self.settling.plow().driving());
        let under_way = self.runners.under_way();
        for kind in visitors::Kind::ALL {
            on(Act::of(kind), under_way == Some(kind));
        }
        facts
    }

    /// Look at the queue before the visitors are tended: what may be let
    /// go now is, and sets out when it is tended, in this frame.
    pub(super) fn tend_turns(&mut self, now: Instant) {
        let facts = self.turns_facts(now);
        self.turns.turns.tend(now, &facts);
    }

    /// Look at it again when they have been: returns what the queue asks
    /// of the window, which is nothing while nothing waits.
    pub(super) fn settle_turns(&mut self, now: Instant) -> santa::Next {
        let facts = self.turns_facts(now);
        self.turns.turns.settle(now, &facts)
    }

    /// For tests: `due:KIND[:SEED]` has one of a kind fall due now, as its
    /// timetable would have it, so that it sets out when it is its turn:
    /// at once if nothing is on and no pause runs, and otherwise when the
    /// queue lets it go (`sleigh`, `plow`, `bird`, `elf`, `owl`, `reindeer`,
    /// `penguins`, `chase`, `carols`, `fox` or `snowball`, which does not
    /// come where too little snow lies; the seed gives the rest, as for the step
    /// that sets one out at once, and the plow takes none). `pause:SECONDS`
    /// has the pause that runs end that many seconds from now, so that a
    /// test need not sit through all of it, and `off` empties the queue:
    /// nothing waits and no pause runs (what is on stays on). Where nothing can
    /// come (it is not the season, the snow is off, the window cannot be
    /// seen) `due` says so.
    pub fn turn_command(&mut self, command: &str) -> Result<()> {
        let now = Instant::now();
        let (act, seed) = match order(command)? {
            Order::Off => {
                self.turns.turns.clear();
                return Ok(());
            }
            Order::Pause(secs) => {
                self.turns.turns.rest(now, secs);
                return Ok(());
            }
            Order::Due(act, seed) => (act, seed),
        };
        let grounded = match act {
            Act::Sleigh => self.santa_grounded(),
            act if act.of_christmas() && !self.in_christmas() => Some(santa::Grounded::Season),
            _ => self.turns_grounded(),
        };
        if let Some(grounded) = grounded {
            anyhow::bail!(
                "turn:{command}: nothing can come: {} (they come in November, December and January, HEXCODE_MONTH in a development build, with Snow on, to a window that can be seen)",
                grounded.why()
            );
        }
        // (As a frame would: the queue hears who is on before it is
        // asked.)
        let facts = self.turns_facts(now);
        self.turns.turns.hear(now, &facts);
        let turns = &mut self.turns.turns;
        match act {
            Act::Sleigh => self.santa.book(now, seed, turns),
            Act::Plow => self
                .book_plow(now)
                .map_err(|why| anyhow::anyhow!("turn:{command}: {why}"))?,
            Act::Bird => self.perches.book(now, perch::Who::Bird, seed, turns),
            Act::Elf => self.perches.book(now, perch::Who::Elf, seed, turns),
            Act::Owl => self.perches.book(now, perch::Who::Owl, seed, turns),
            Act::Reindeer | Act::Penguins | Act::Chase | Act::Carols | Act::Fox | Act::Snowball => {
                let kind = visitors::Kind::ALL
                    .into_iter()
                    .find(|kind| Act::of(*kind) == act)
                    .unwrap_or(visitors::Kind::Reindeer);
                self.book_runner(now, kind, seed)
                    .map_err(|why| anyhow::anyhow!("turn:{command}: {why}"))?;
            }
        }
        Ok(())
    }

    /// Who is on and who waits, and when each kind next falls due by the
    /// clock, in a line, for diagnostics.
    pub(super) fn describe_turns(&self) -> String {
        if let Some(grounded) = self.turns_grounded() {
            return format!("turns: none: {}", grounded.why());
        }
        let now = Instant::now();
        let mut due: Vec<(f64, &str)> = Vec::new();
        if let Some(wait) = self.santa.next_in(self.sleigh_wall()) {
            due.push((wait, "sleigh"));
        }
        if let Some((wait, who)) = self.perches.next_due(self.options.sleigh_by_clock) {
            due.push((wait, who));
        }
        if let Some((wait, kind)) = self.runners.next_due() {
            due.push((wait, kind));
        }
        due.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut next: Vec<String> = due
            .iter()
            .map(|(wait, what)| format!("{what} in {wait:.0}s"))
            .collect();
        if let Some((wait, what)) = self.runners.snow_in(self.runner_snow()) {
            next.push(format!("{what} in {wait:.0}s of fall"));
        }
        if let Some(wait) = crate::snow::plow::due(self.snow.clock()) {
            next.push(format!("plow in {wait:.0}s of fall"));
        }
        let next = if next.is_empty() {
            "none by the clock".to_owned()
        } else {
            next.join(", ")
        };
        format!("{}; due next: {next}", self.turns.turns.describe(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_step_is_read_whole_or_not_at_all() {
        assert_eq!(order("due:sleigh").unwrap(), Order::Due(Act::Sleigh, 1));
        assert_eq!(order("due:plow").unwrap(), Order::Due(Act::Plow, 1));
        assert_eq!(order("due:bird:7").unwrap(), Order::Due(Act::Bird, 7));
        assert_eq!(order("due:elf:2").unwrap(), Order::Due(Act::Elf, 2));
        assert_eq!(order("due:owl:5").unwrap(), Order::Due(Act::Owl, 5));
        assert_eq!(order("due:reindeer").unwrap(), Order::Due(Act::Reindeer, 1));
        assert_eq!(
            order("due:penguins:3").unwrap(),
            Order::Due(Act::Penguins, 3)
        );
        assert_eq!(order("due:chase").unwrap(), Order::Due(Act::Chase, 1));
        assert_eq!(order("due:carols:4").unwrap(), Order::Due(Act::Carols, 4));
        assert_eq!(order("due:fox").unwrap(), Order::Due(Act::Fox, 1));
        assert_eq!(
            order("due:snowball:2").unwrap(),
            Order::Due(Act::Snowball, 2)
        );
        assert_eq!(order("pause:5").unwrap(), Order::Pause(5.0));
        assert_eq!(order("pause:0").unwrap(), Order::Pause(0.0));
        assert_eq!(order("off").unwrap(), Order::Off);
        for wrong in [
            "",
            "due",
            "due:robin",
            "due:sleigh:x",
            "due:sleigh:1:2",
            "due:plow:3",
            "pause",
            "pause:-1",
            "pause:61",
            "pause:NaN",
            "pause:x",
            "pause:1:2",
            "off:1",
            "on",
        ] {
            assert!(order(wrong).is_err(), "{wrong}");
        }
    }
}
