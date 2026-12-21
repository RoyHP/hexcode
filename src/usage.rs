//! How much of each machine's Claude subscription is used.
//!
//! Claude Code tells its status line how full the account's usage windows
//! are (the five-hour one, the weekly one), and every session passes that
//! on. The figures belong to the account, not to the session, and a machine
//! is taken to be signed in to one account: so they are kept per machine,
//! and shown once for each, at the top right of the window.
//!
//! Machines signed in to one and the same account would each show it, and
//! the one used least lately would show it as it was: told that they
//! share this Mac's plan (see [`Usage::share`]), the figures of all of
//! them are kept as one account's, and shown once.
//!
//! A session learns the figures only when Claude answers it, and goes on
//! repeating the last it heard every few seconds. Of two sessions on one
//! machine, the one that has just had an answer is right and the other is
//! behind, so the last report to arrive is not simply the newest: see
//! [`Usage::take`].
//!
//! Times here are by this Mac's clock, not a stopwatch's `Instant`: a
//! limit resets at a time of day, which comes whether or not this Mac
//! slept on the way there, and an `Instant` stands still through sleep.

use std::time::{Duration, SystemTime};

use crate::{
    hooks::Limit,
    protocol,
    remote::{Machine, same_host, same_machine},
    session::{SessionId, char_cells, text_cells},
};

/// A machine not heard from for this long is shown dimmer: no session
/// there is reporting any more.
pub const STALE: Duration = Duration::from_secs(120);
/// Two resets this close together are the same one: a report says how long
/// is left in whole seconds, and takes a moment to arrive.
const SAME_RESET: Duration = Duration::from_secs(120);
/// A window this full is amber, and this full red.
const HIGH: u8 = 80;
const FULL: u8 = 95;
/// The longest a machine's name and a window's name are written, in the
/// full wording and in the short one.
const MACHINE_CELLS: (usize, usize) = (16, 8);
const WINDOW_CELLS: (usize, usize) = (14, 8);
/// How much longer the names of machines sharing a plan may be together.
const SHARED_CELLS: usize = 12;

/// One usage window of an account, as last heard.
#[derive(Clone, Debug)]
struct Window {
    name: String,
    /// How much of it is used, in percent.
    used: u8,
    /// When it starts again from nothing, if that was said.
    resets: Option<SystemTime>,
    /// The session that said so, and when.
    from: SessionId,
    at: SystemTime,
}

impl Window {
    /// When it stops being shown: at its reset, or with none known, once
    /// it has gone unsaid for a while.
    fn ends(&self) -> SystemTime {
        self.resets.unwrap_or(self.at + STALE)
    }

    /// Whether this is further on than `held`: in a later period, or in
    /// the same one with more of it used. Use only ever goes up until the
    /// reset, so of two figures for one period the higher is the newer.
    fn ahead_of(&self, held: &Window) -> bool {
        match (self.resets, held.resets) {
            (Some(new), Some(old)) if new > old + SAME_RESET => true,
            (Some(new), Some(old)) if old > new + SAME_RESET => false,
            // One that does not say when it resets may be of any period:
            // it is not taken over one that does.
            (None, Some(_)) => false,
            _ => self.used > held.used,
        }
    }
}

/// The account a machine is signed in to.
struct Account {
    /// None for this Mac.
    machine: Option<Machine>,
    windows: Vec<Window>,
    /// When a session there last reported any windows.
    heard: SystemTime,
    /// The machines it has been heard from, and when each last was: more
    /// than one only when they share a plan.
    members: Vec<(Option<String>, SystemTime)>,
}

impl Account {
    fn stale(&self, now: SystemTime) -> bool {
        now.duration_since(self.heard)
            .is_ok_and(|quiet| quiet >= STALE)
    }

    /// Whose figures these are: the machine they go by, and the others
    /// sharing them. Of several, those heard from lately; a machine with
    /// no session reporting any more is not named for figures that have
    /// moved on without it.
    fn names(&self, now: SystemTime) -> (Option<String>, Vec<String>) {
        let quiet =
            |heard: &SystemTime| now.duration_since(*heard).is_ok_and(|quiet| quiet >= STALE);
        let mut names: Vec<&Option<String>> = self
            .members
            .iter()
            .filter(|(_, heard)| !quiet(heard))
            .map(|(name, _)| name)
            .collect();
        if names.is_empty() {
            // All quiet: the one heard from last.
            names.extend(
                self.members
                    .iter()
                    .max_by_key(|(_, heard)| *heard)
                    .map(|(name, _)| name),
            );
        }
        let mut names = names.into_iter().cloned();
        match names.next() {
            Some(first) => (first, names.flatten().collect()),
            None => (self.machine.as_ref().map(|m| m.name.clone()), Vec::new()),
        }
    }
}

/// The usage of every machine that has said anything, this Mac first and
/// the others by name.
#[derive(Default)]
pub struct Usage {
    accounts: Vec<Account>,
    /// The machines signed in to this Mac's account, by where they are
    /// reached (what is given to ssh): there is one set of figures for it
    /// and them, whichever they are heard from.
    shared: Vec<String>,
}

/// What the readout says about one machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    /// The machine's name; none for this Mac.
    pub machine: Option<String>,
    /// The other machines these are the figures of as well: those sharing
    /// the plan, and lately heard from (or another name of the same one,
    /// if it is listed twice).
    pub also: Vec<String>,
    /// Nothing has been heard from it for a while.
    pub stale: bool,
    pub windows: Vec<Gauge>,
}

/// One window of a reading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gauge {
    pub name: String,
    pub used: u8,
    /// Seconds until it resets, if known.
    pub resets_in: Option<u64>,
}

impl Usage {
    /// Say which machines share this Mac's plan, by where each is
    /// reached. Returns whether that is a change: then what was heard of
    /// this Mac's plan, and from the machines that joined or left it, is
    /// forgotten (which machine's it was is no longer what it is kept
    /// by), and every session is to be heard as for the first time. The
    /// figures of machines it makes no difference to are kept: one of
    /// them may be out of reach, with nothing to say them again.
    pub fn share(&mut self, shared: &[String]) -> bool {
        let among = |list: &[String], host: &str| list.iter().any(|h| same_host(h, host));
        let moved: Vec<&String> = shared
            .iter()
            .filter(|host| !among(&self.shared, host))
            .chain(self.shared.iter().filter(|host| !among(shared, host)))
            .collect();
        let changed = !moved.is_empty();
        if changed {
            self.accounts.retain(|account| {
                account
                    .machine
                    .as_ref()
                    .is_some_and(|m| !moved.iter().any(|host| same_host(host, &m.host)))
            });
            self.shared = shared.to_vec();
        }
        changed
    }

    /// Forget what was heard from the machine reached at `host`, and of
    /// this Mac's plan if that machine shares it: it goes by another name
    /// now, and is heard again under that one.
    pub fn forget(&mut self, host: &str) {
        let shared = self.shared.iter().any(|h| same_host(h, host));
        self.accounts.retain(|account| match &account.machine {
            Some(machine) => !same_host(&machine.host, host),
            None => !shared,
        });
    }

    /// Take in the windows a session on `machine` reported at `at`, having
    /// said `before` in its last report (`None` if this is the first word
    /// from it since it was opened here). Returns whether what the readout
    /// shows changed.
    ///
    /// Each window is settled by itself. The session a figure came from
    /// may always change it, or take it back by leaving it out. Another
    /// session's figure replaces it when that session has news: its figure
    /// is not the one it gave last time, or it gave none last time (either
    /// way it has had an answer since), and its report is no older. A
    /// session that only repeats itself is behind, and changes nothing.
    /// One heard from for the first time (a session on another machine,
    /// found running there, may have been idle for hours), or whose report
    /// is an old one arriving late, is believed only if it is further on
    /// (see [`Window::ahead_of`]).
    pub fn take(
        &mut self,
        machine: Option<&Machine>,
        session: SessionId,
        before: Option<&[Limit]>,
        limits: &[Limit],
        at: SystemTime,
        now: SystemTime,
    ) -> bool {
        // A session with nothing to say (it has had no answer yet) takes
        // nothing back.
        if limits.is_empty() {
            return false;
        }
        let shown = self.figures(now);
        let from = machine.map(|m| m.name.clone());
        // One plan is one account, wherever it is heard from; and one
        // machine is, whatever it is called and however the place it is
        // reached at is written.
        let machine = machine.filter(|m| !self.shared.iter().any(|h| same_host(h, &m.host)));
        let key = |machine: Option<&Machine>| machine.map(|m| (m.name.clone(), m.host.clone()));
        let place = self
            .accounts
            .iter()
            .position(|account| same_machine(account.machine.as_ref(), machine))
            .unwrap_or_else(|| {
                let place = self
                    .accounts
                    .partition_point(|account| key(account.machine.as_ref()) < key(machine));
                self.accounts.insert(
                    place,
                    Account {
                        machine: machine.cloned(),
                        windows: Vec::new(),
                        heard: at,
                        members: Vec::new(),
                    },
                );
                place
            });
        let account = &mut self.accounts[place];
        // (Nothing was heard later than now: the clock has been set back.)
        account.heard = account.heard.max(at).min(now);
        match account.members.iter_mut().find(|(name, _)| *name == from) {
            Some((_, heard)) => *heard = (*heard).max(at).min(now),
            None => {
                account.members.push((from, at.min(now)));
                // This Mac first, the others by name.
                account.members.sort_by(|a, b| a.0.cmp(&b.0));
            }
        }
        account
            .windows
            .retain(|held| held.from != session || limits.iter().any(|l| l.name == held.name));
        for limit in limits.iter().take(protocol::LIMITS_MOST) {
            let new = Window {
                name: limit.name.clone(),
                used: limit.used.min(100),
                resets: limit
                    .resets_in
                    .map(|left| at + Duration::from_secs(left.min(protocol::LIMIT_RESET_MAX))),
                from: session,
                at,
            };
            let last = before.map(|before| before.iter().find(|b| b.name == limit.name));
            let Some(held) = account.windows.iter_mut().find(|w| w.name == limit.name) else {
                account.windows.push(new);
                continue;
            };
            held.at = held.at.min(now);
            let repeated = last.flatten().is_some_and(|last| last.used == limit.used);
            let news = last.is_some() && !repeated && at >= held.at;
            if held.from == session || news || (!repeated && new.ahead_of(held)) {
                *held = new;
            } else if held.used == new.used {
                // Another session says the same: it stands a while longer.
                held.at = held.at.max(at);
            }
        }
        account
            .windows
            .sort_by(|a, b| protocol::limit_rank(&a.name).cmp(&protocol::limit_rank(&b.name)));
        account.windows.truncate(protocol::LIMITS_MOST);
        self.tidy(now);
        self.figures(now) != shown
    }

    /// Forget what is no longer true: a window whose reset has passed (it
    /// would read nothing used, and the next report brings it back), a
    /// window with no known reset that nobody has vouched for lately
    /// (there is nothing else to say when it stops being so), and a
    /// machine with no windows left.
    pub fn tidy(&mut self, now: SystemTime) {
        for account in &mut self.accounts {
            account.windows.retain(|window| window.ends() > now);
        }
        self.accounts.retain(|account| !account.windows.is_empty());
    }

    /// When what is shown next changes with nothing new being reported: a
    /// window goes, or a machine has been quiet too long.
    pub fn next_change(&self, now: SystemTime) -> Option<SystemTime> {
        self.accounts
            .iter()
            .flat_map(|account| {
                // (Each machine of several going quiet changes the name.)
                let quiet = account.members.iter().map(|(_, heard)| *heard + STALE);
                let ends = account.windows.iter().map(Window::ends);
                std::iter::once(account.heard + STALE)
                    .chain(quiet)
                    .chain(ends)
            })
            .filter(|at| *at > now)
            .min()
    }

    /// What there is to show for each machine.
    pub fn readings(&self, now: SystemTime) -> Vec<Reading> {
        self.accounts
            .iter()
            .map(|account| {
                let (machine, also) = account.names(now);
                (account, machine, also)
            })
            .map(|(account, machine, also)| Reading {
                machine,
                also,
                stale: account.stale(now),
                windows: account
                    .windows
                    .iter()
                    .map(|window| Gauge {
                        name: window.name.clone(),
                        used: window.used,
                        resets_in: window
                            .resets
                            .map(|at| at.duration_since(now).map_or(0, |left| left.as_secs())),
                    })
                    .collect(),
            })
            .collect()
    }

    /// The readings without the times, which move on by themselves: what
    /// a redraw is owed for when it changes.
    fn figures(&self, now: SystemTime) -> Vec<Reading> {
        let mut readings = self.readings(now);
        for gauge in readings.iter_mut().flat_map(|r| &mut r.windows) {
            gauge.resets_in = None;
        }
        readings
    }
}

/// How a piece of the readout is coloured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    /// Plain figures, as quiet as the version beside them.
    Quiet,
    /// This Mac's name: quieter still.
    Here,
    /// Another machine's name.
    Remote,
    /// A window that is getting full, and one that is nearly used up.
    High,
    Full,
}

/// A piece of the readout in one colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub ink: Ink,
    /// It belongs to a machine that has gone quiet, and is dimmer.
    pub stale: bool,
    /// Which of the readings it is part of, if any: what pointing at it
    /// asks about.
    pub reading: Option<usize>,
}

/// How many cells a line takes.
pub fn width(line: &[Span]) -> usize {
    line.iter().map(|span| text_cells(&span.text)).sum()
}

/// A line as plain text.
pub fn text(line: &[Span]) -> String {
    line.iter().map(|span| span.text.as_str()).collect()
}

/// Which reading the cell at `column` of a line belongs to.
pub fn reading_at(line: &[Span], column: usize) -> Option<usize> {
    let mut end = 0;
    for span in line {
        end += text_cells(&span.text);
        if column < end {
            return span.reading;
        }
    }
    None
}

/// The readout, in at most `cols` cells: every machine in full; failing
/// that in shorter words; failing that fewer machines, with a count of
/// those left out; failing that nothing.
pub fn line(readings: &[Reading], cols: usize) -> Vec<Span> {
    let all = readings.len();
    std::iter::once((false, all))
        .chain((1..=all).rev().map(|kept| (true, kept)))
        .map(|(short, kept)| wording(readings, short, kept))
        .find(|line| width(line) <= cols)
        .unwrap_or_default()
}

/// When the windows of one machine reset, to show in the readout's place
/// while that machine is pointed at; in shorter words if the full ones do
/// not fit. Nothing if no reset is known or there is no room even so.
pub fn resets_line(readings: &[Reading], index: usize, cols: usize) -> Vec<Span> {
    let Some(reading) = readings.get(index) else {
        return Vec::new();
    };
    let named = named(readings);
    [false, true]
        .into_iter()
        .map(|short| {
            let mut line = Vec::new();
            let mut put = |text: String, ink: Ink| {
                line.push(Span {
                    text,
                    ink,
                    stale: reading.stale,
                    reading: Some(index),
                });
            };
            let known = reading
                .windows
                .iter()
                .filter_map(|gauge| Some((gauge, gauge.resets_in?)));
            for (count, (gauge, left)) in known.enumerate() {
                if count == 0 && named {
                    let (name, ink) = machine_name(reading, short);
                    put(format!("{name} "), ink);
                } else if count > 0 {
                    put(" · ".to_owned(), Ink::Quiet);
                }
                let name = window_name(&gauge.name, short);
                let resets = if short { "in" } else { "resets in" };
                put(
                    format!("{name} {resets} {}", time_left(left)),
                    ink_of(gauge),
                );
            }
            line
        })
        .find(|line| width(line) <= cols)
        .unwrap_or_default()
}

/// A reading in full, for diagnostics: every window under the name Claude
/// Code gives it, how it is coloured if not plainly, and when it resets.
pub fn describe(reading: &Reading) -> String {
    let windows: Vec<String> = reading
        .windows
        .iter()
        .map(|gauge| {
            let ink = match ink_of(gauge) {
                Ink::Full => " red",
                Ink::High => " amber",
                _ => "",
            };
            let resets = gauge
                .resets_in
                .map(|left| format!(", resets in {}", time_left(left)))
                .unwrap_or_default();
            format!("{} {}%{ink}{resets}", gauge.name, gauge.used)
        })
        .collect();
    format!(
        "{}{}: {}",
        machine_name(reading, false).0,
        if reading.stale { " (quiet)" } else { "" },
        windows.join("; ")
    )
}

/// Whether machines are named in the readout: not when this Mac is the
/// only one there is anything to say about.
fn named(readings: &[Reading]) -> bool {
    readings.len() > 1
        || readings
            .iter()
            .any(|reading| reading.machine.is_some() || !reading.also.is_empty())
}

/// The readout for the first `kept` machines, in full or in short.
fn wording(readings: &[Reading], short: bool, kept: usize) -> Vec<Span> {
    let named = named(readings);
    let gap = if short { "  " } else { "    " };
    let mut line = Vec::new();
    for (index, reading) in readings.iter().take(kept).enumerate() {
        let mut put = |text: String, ink: Ink, reading: Option<usize>, stale: bool| {
            line.push(Span {
                text,
                ink,
                stale,
                reading,
            });
        };
        if index > 0 {
            put(gap.to_owned(), Ink::Quiet, None, false);
        }
        if named {
            let (name, ink) = machine_name(reading, short);
            put(format!("{name} "), ink, Some(index), reading.stale);
        }
        for (count, gauge) in reading.windows.iter().enumerate() {
            if count > 0 {
                put(" · ".to_owned(), Ink::Quiet, Some(index), reading.stale);
            }
            let name = window_name(&gauge.name, short);
            let percent = if short { "" } else { "%" };
            put(
                format!("{name} {}{percent}", gauge.used),
                ink_of(gauge),
                Some(index),
                reading.stale,
            );
        }
    }
    if kept < readings.len() {
        line.push(Span {
            text: format!("{gap}+{}", readings.len() - kept),
            ink: Ink::Quiet,
            stale: false,
            reading: None,
        });
    }
    line
}

fn ink_of(gauge: &Gauge) -> Ink {
    match gauge.used {
        FULL.. => Ink::Full,
        HIGH.. => Ink::High,
        _ => Ink::Quiet,
    }
}

/// What a machine is called in the readout, and in what colour.
fn machine_name(reading: &Reading, short: bool) -> (String, Ink) {
    let most = if short {
        MACHINE_CELLS.1
    } else {
        MACHINE_CELLS.0
    };
    let (name, ink) = match &reading.machine {
        Some(name) => (name.as_str(), Ink::Remote),
        None => ("this Mac", Ink::Here),
    };
    if reading.also.is_empty() {
        return (cut(name, most), ink);
    }
    // One plan on several machines: all of them, where there is room to
    // say which.
    let all = if short {
        format!("{}+", cut(name, most))
    } else {
        // As many of the others as there is room to name in full, and
        // the rest counted.
        let room = most + SHARED_CELLS;
        let mut all = cut(name, most);
        for (at, other) in reading.also.iter().enumerate() {
            let rest = reading.also.len() - at - 1;
            let more = if rest > 0 {
                format!(" +{rest}").len()
            } else {
                0
            };
            if text_cells(&all) + 3 + text_cells(other) + more > room {
                all.push_str(&format!(" +{}", rest + 1));
                break;
            }
            all.push_str(" / ");
            all.push_str(other);
        }
        all
    };
    (all, ink)
}

/// What a window is called in the readout. The ones known today have
/// names of their own; any other is its name tidied up, so that a window
/// Claude Code starts reporting some day reads well enough as it is.
fn window_name(name: &str, short: bool) -> String {
    let (week, most) = if short {
        ("wk", WINDOW_CELLS.1)
    } else {
        ("week", WINDOW_CELLS.0)
    };
    let tidy = match name {
        "five_hour" => "5h".to_owned(),
        "seven_day" => week.to_owned(),
        "spend_limit" => "spend".to_owned(),
        other => {
            let named = if let Some(rest) = other.strip_prefix("seven_day_") {
                format!("{week} {rest}")
            } else if let Some(rest) = other.strip_prefix("five_hour_") {
                format!("5h {rest}")
            } else {
                other.to_owned()
            };
            named.replace(['_', '-', '.'], " ")
        }
    };
    cut(tidy.trim(), most)
}

/// Text in at most `most` cells, ending with an ellipsis if it was cut.
fn cut(text: &str, most: usize) -> String {
    if text_cells(text) <= most {
        return text.to_owned();
    }
    let mut kept = String::new();
    let mut cells = 1;
    for c in text.chars() {
        cells += usize::from(char_cells(c));
        if cells > most {
            break;
        }
        kept.push(c);
    }
    format!("{}…", kept.trim_end())
}

/// A length of time as a person would say it, in whole minutes: a minute
/// that has been started is counted, as on a countdown.
fn time_left(seconds: u64) -> String {
    let minutes = seconds.div_ceil(60).max(1);
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    match (days, hours) {
        (0, 0) => format!("{minutes}m"),
        (0, _) => format!("{hours}h {minutes}m"),
        _ => format!("{days}d {hours}h"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(name: &str, used: u8, resets_in: Option<u64>) -> Limit {
        Limit {
            name: name.into(),
            used,
            resets_in,
        }
    }

    /// A five-hour and a weekly window, resetting in two hours and in
    /// three days.
    fn pair(five: u8, week: u8) -> Vec<Limit> {
        vec![
            limit("five_hour", five, Some(7200)),
            limit("seven_day", week, Some(259_200)),
        ]
    }

    fn mini() -> Machine {
        Machine {
            name: "mini".into(),
            host: "mini.local".into(),
        }
    }

    /// What is shown, as text, with all the room in the world.
    fn shown(usage: &Usage, now: SystemTime) -> String {
        text(&line(&usage.readings(now), 200))
    }

    fn reading(machine: Option<&str>, windows: &[(&str, u8)]) -> Reading {
        Reading {
            machine: machine.map(str::to_owned),
            also: Vec::new(),
            stale: false,
            windows: windows
                .iter()
                .map(|(name, used)| Gauge {
                    name: (*name).to_owned(),
                    used: *used,
                    resets_in: Some(7800),
                })
                .collect(),
        }
    }

    #[test]
    fn each_machine_has_its_own_figures() {
        let now = SystemTime::now();
        let mut usage = Usage::default();
        assert_eq!(shown(&usage, now), "");
        // A session with no windows to report says nothing.
        assert!(!usage.take(None, 1, None, &[], now, now));
        assert_eq!(usage.readings(now), []);
        // This Mac alone needs no name.
        assert!(usage.take(None, 1, None, &pair(20, 52), now, now));
        assert_eq!(shown(&usage, now), "5h 20% · week 52%");
        // Another machine is another account; this Mac comes first.
        let mini = mini();
        assert!(usage.take(Some(&mini), 2, None, &pair(3, 71), now, now));
        assert_eq!(
            shown(&usage, now),
            "this Mac 5h 20% · week 52%    mini 5h 3% · week 71%"
        );
        // The same again changes nothing, and asks for no redraw.
        assert!(!usage.take(Some(&mini), 2, Some(&pair(3, 71)), &pair(3, 71), now, now));
        assert!(!usage.take(None, 1, Some(&pair(20, 52)), &pair(20, 52), now, now));
        // A machine by itself that is not this Mac is still named.
        let mut usage = Usage::default();
        usage.take(Some(&mini), 2, None, &pair(3, 71), now, now);
        assert_eq!(shown(&usage, now), "mini 5h 3% · week 71%");
    }

    #[test]
    fn of_two_sessions_on_a_machine_the_one_with_news_is_believed() {
        let start = SystemTime::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut usage = Usage::default();
        usage.take(None, 1, None, &pair(20, 52), at(0), at(0));
        // A second session, heard from for the first time, is behind: it
        // last had an answer a while ago.
        assert!(!usage.take(None, 2, None, &pair(12, 50), at(1), at(1)));
        assert_eq!(shown(&usage, at(1)), "5h 20% · week 52%");
        // It repeats itself every few seconds, and changes nothing; nor
        // does the first, which has had no answer since either.
        for tick in 2..10 {
            assert!(!usage.take(
                None,
                2,
                Some(&pair(12, 50)),
                &pair(12, 50),
                at(tick),
                at(tick)
            ));
            assert!(!usage.take(
                None,
                1,
                Some(&pair(20, 52)),
                &pair(20, 52),
                at(tick),
                at(tick)
            ));
        }
        // Then it has an answer: its figures move, and are the newest.
        assert!(usage.take(None, 2, Some(&pair(12, 50)), &pair(23, 53), at(10), at(10)));
        assert_eq!(shown(&usage, at(10)), "5h 23% · week 53%");
        // The first goes on repeating what is now old.
        assert!(!usage.take(None, 1, Some(&pair(20, 52)), &pair(20, 52), at(11), at(11)));
        assert_eq!(shown(&usage, at(11)), "5h 23% · week 53%");
        // News is believed even when the figure goes down (limits are
        // sometimes reset early), and the other's repeats do not undo it.
        assert!(usage.take(None, 1, Some(&pair(20, 52)), &pair(2, 1), at(12), at(12)));
        assert!(!usage.take(None, 2, Some(&pair(23, 53)), &pair(23, 53), at(13), at(13)));
        assert_eq!(shown(&usage, at(13)), "5h 2% · week 1%");
        // A session heard from for the first time is believed where it is
        // further on: more used in the same period, or a later period.
        assert!(usage.take(None, 3, None, &pair(9, 1), at(14), at(14)));
        assert_eq!(shown(&usage, at(14)), "5h 9% · week 1%");
        let later = [limit("five_hour", 0, Some(18_000))];
        assert!(usage.take(None, 4, None, &later, at(15), at(15)));
        assert_eq!(shown(&usage, at(15)), "5h 0% · week 1%");
        // An old report arriving late (from a machine that was out of
        // reach) is not news, though it differs from the one before it.
        let old = [limit("five_hour", 40, Some(7200))];
        assert!(!usage.take(None, 2, Some(&pair(23, 53)), &old, at(3), at(16)));
        assert_eq!(shown(&usage, at(16)), "5h 0% · week 1%");
        // A session that had no figures a moment ago has just had its
        // first answer: that is news, whichever way the figures went, and
        // though the sessions the old ones came from are long closed.
        let mut usage = Usage::default();
        usage.take(None, 1, None, &pair(60, 95), at(0), at(0));
        assert!(!usage.take(None, 2, Some(&[]), &[], at(500), at(500)));
        assert!(usage.take(None, 2, Some(&[]), &pair(5, 19), at(505), at(505)));
        assert_eq!(shown(&usage, at(505)), "5h 5% · week 19%");
    }

    #[test]
    fn machines_sharing_a_plan_are_one_reading() {
        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let week = |used, resets_in| vec![limit("seven_day", used, Some(resets_in))];
        let mut usage = Usage::default();
        // Each by itself, they disagree: the mini was last used long ago.
        usage.take(None, 1, None, &week(15, 500_000), t0, t0);
        usage.take(Some(&mini()), 2, None, &week(83, 90_000), t0, t0);
        assert_eq!(shown(&usage, t0), "this Mac week 15%    mini week 83%");

        // Told that they share a plan, everything starts over.
        let both = ["mini.local".to_owned()];
        assert!(usage.share(&both));
        assert!(!usage.share(&both));
        assert!(usage.readings(t0).is_empty());
        // What the mini still says is of a week that was ended early: the
        // one that ends later is the one that is running.
        usage.take(Some(&mini()), 2, None, &week(83, 90_000), t0, t0);
        assert_eq!(shown(&usage, t0), "mini week 83%");
        usage.take(None, 1, None, &week(15, 500_000), t0, t0);
        assert_eq!(shown(&usage, t0), "this Mac / mini week 15%");
        // Repeating itself, the mini changes nothing, in either order.
        let t1 = t0 + Duration::from_secs(5);
        assert!(!usage.take(
            Some(&mini()),
            2,
            Some(&week(83, 90_000)),
            &week(83, 89_995),
            t1,
            t1
        ));
        assert_eq!(shown(&usage, t1), "this Mac / mini week 15%");
        let readings = usage.readings(t1);
        assert_eq!(readings.len(), 1);
        assert_eq!(
            (&readings[0].machine, &readings[0].also[..]),
            (&None, &["mini".to_owned()][..])
        );
        // In a narrow window it is all of them, in a word.
        assert_eq!(text(&wording(&readings, true, 1)), "this Mac+ wk 15");

        // Used there, the mini has news: it is the same account's.
        let t2 = t1 + Duration::from_secs(5);
        assert!(usage.take(
            Some(&mini()),
            2,
            Some(&week(83, 89_995)),
            &week(16, 499_990),
            t2,
            t2
        ));
        assert_eq!(shown(&usage, t2), "this Mac / mini week 16%");
        // In one week the higher figure is the later, whoever says it.
        let mut same = Usage::default();
        same.share(&both);
        same.take(None, 1, None, &week(15, 500_000), t0, t0);
        same.take(Some(&mini()), 2, None, &week(40, 500_000), t0, t0);
        assert_eq!(shown(&same, t0), "this Mac / mini week 40%");

        // A machine with nothing reporting any more is no longer named,
        // and the readout is told when that will be.
        usage.take(
            None,
            1,
            Some(&week(15, 500_000)),
            &week(16, 499_000),
            t2 + STALE,
            t2 + STALE,
        );
        assert_eq!(usage.next_change(t2), Some(t2 + STALE));
        assert_eq!(shown(&usage, t2 + STALE), "week 16%");
        // Heard from the mini alone, the figures go by its name.
        let later = t2 + STALE * 3;
        usage.take(
            Some(&mini()),
            2,
            Some(&week(16, 499_990)),
            &week(16, 400_000),
            later,
            later,
        );
        assert_eq!(shown(&usage, later), "mini week 16%");

        // Told otherwise again, each is by itself once more.
        // A machine not said to share it is by itself all along.
        let studio = Machine {
            name: "studio".into(),
            host: "studio".into(),
        };
        usage.take(Some(&studio), 3, None, &week(60, 200_000), later, later);
        assert_eq!(shown(&usage, later), "mini week 16%    studio week 60%");

        // Told otherwise again, each is by itself once more. What the
        // studio said is kept: nothing has changed for it, and it may
        // not be there to say it again.
        assert!(usage.share(&[]));
        assert_eq!(shown(&usage, later), "studio week 60%");
        usage.take(None, 1, None, &week(16, 400_000), later, later);
        usage.take(Some(&mini()), 2, None, &week(83, 90_000), later, later);
        assert_eq!(
            shown(&usage, later),
            "this Mac week 16%    mini week 83%    studio week 60%"
        );

        // A figure that does not say when it resets is not taken over one
        // that does, from a session heard for the first time.
        let mut usage = Usage::default();
        usage.share(&both);
        usage.take(None, 1, None, &week(10, 500_000), t0, t0);
        usage.take(
            Some(&mini()),
            2,
            None,
            &[limit("seven_day", 90, None)],
            t0,
            t0,
        );
        assert_eq!(shown(&usage, t0), "this Mac / mini week 10%");

        // Names that do not all fit are counted, not cut in the middle.
        let reading = Reading {
            machine: None,
            also: vec!["buildserver-01".into(), "studio".into(), "den".into()],
            stale: false,
            windows: Vec::new(),
        };
        assert_eq!(
            machine_name(&reading, false).0,
            "this Mac / buildserver-01 +2"
        );
        assert_eq!(machine_name(&reading, true).0, "this Mac+");
    }

    #[test]
    fn a_machine_is_one_reading_however_its_place_is_written() {
        let now = SystemTime::now();
        let machine = |name: &str, host: &str| Machine {
            name: name.into(),
            host: host.into(),
        };
        // Heard from sessions that have its place in different letters.
        let mut usage = Usage::default();
        usage.take(Some(&mini()), 1, None, &pair(3, 71), now, now);
        let other = machine("mini", "MINI.local");
        usage.take(Some(&other), 2, None, &pair(4, 71), now, now);
        assert_eq!(shown(&usage, now), "mini 5h 4% · week 71%");
        // Listed twice under two names, it is one all the same, and is
        // called by both.
        let twice = machine("mini-b", "mini.local");
        usage.take(Some(&twice), 3, None, &pair(4, 71), now, now);
        assert_eq!(shown(&usage, now), "mini / mini-b 5h 4% · week 71%");
        // Another user there has a plan of their own, whatever the
        // letters.
        let mut users = Usage::default();
        users.take(
            Some(&machine("a", "me@mini")),
            1,
            None,
            &pair(3, 71),
            now,
            now,
        );
        users.take(
            Some(&machine("b", "Me@mini")),
            2,
            None,
            &pair(9, 20),
            now,
            now,
        );
        assert_eq!(users.readings(now).len(), 2);
        // It is forgotten, and shares this Mac's plan, by its place too.
        usage.forget("Mini.Local");
        assert_eq!(usage.readings(now), []);
        assert!(usage.share(&["MINI.LOCAL".into()]));
        assert!(!usage.share(&["mini.local".into()]));
        usage.take(None, 1, None, &pair(20, 52), now, now);
        usage.take(Some(&mini()), 2, None, &pair(20, 52), now, now);
        assert_eq!(shown(&usage, now), "this Mac / mini 5h 20% · week 52%");
    }

    #[test]
    fn a_window_goes_when_it_resets_or_is_taken_back() {
        let start = SystemTime::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut usage = Usage::default();
        let limits = [
            limit("five_hour", 90, Some(600)),
            limit("seven_day", 52, Some(259_200)),
            limit("spend_limit", 3, None),
        ];
        usage.take(None, 1, None, &limits, at(0), at(0));
        assert_eq!(shown(&usage, at(0)), "5h 90% · week 52% · spend 3%");
        // The next thing to happen by itself: the machine going quiet,
        // and after that the five-hour window resetting.
        assert_eq!(usage.next_change(at(0)), Some(at(0) + STALE));
        assert_eq!(usage.next_change(at(300)), Some(at(600)));
        // Still reporting ten minutes on: the window that reset is gone.
        let mut later = limits.clone();
        later[0].resets_in = Some(10);
        usage.take(None, 1, Some(&limits), &later, at(590), at(590));
        usage.tidy(at(600));
        assert_eq!(shown(&usage, at(600)), "week 52% · spend 3%");
        // The session that gave a figure takes it back by leaving it out;
        // another session leaving it out does not.
        usage.take(None, 2, None, &limits[1..2], at(601), at(601));
        assert_eq!(shown(&usage, at(601)), "week 52% · spend 3%");
        assert!(usage.take(None, 1, Some(&limits[1..]), &limits[1..2], at(602), at(602)));
        assert_eq!(shown(&usage, at(602)), "week 52%");
        // A report made a while ago counts from when it was made.
        let mut usage = Usage::default();
        usage.take(None, 1, None, &limits, at(0), at(700));
        assert_eq!(shown(&usage, at(700)), "week 52%");
        // When the last window resets, the machine goes too.
        usage.tidy(at(259_200));
        assert_eq!(usage.readings(at(259_200)), []);
        assert_eq!(usage.next_change(at(259_200)), None);
    }

    #[test]
    fn a_machine_gone_quiet_stays_but_dimmer() {
        let start = SystemTime::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mini = mini();
        let mut usage = Usage::default();
        usage.take(None, 1, None, &pair(20, 52), at(0), at(0));
        let limits = [
            limit("five_hour", 3, Some(7200)),
            limit("spend_limit", 9, None),
        ];
        usage.take(Some(&mini), 2, None, &limits, at(0), at(0));
        // This Mac goes on reporting; the other stops.
        let quiet = at(STALE.as_secs());
        assert!(!usage.take(
            None,
            1,
            Some(&pair(20, 52)),
            &pair(20, 52),
            at(100),
            at(100)
        ));
        usage.tidy(at(119));
        let stale = |usage: &Usage, now| -> Vec<bool> {
            usage.readings(now).iter().map(|r| r.stale).collect()
        };
        assert_eq!(stale(&usage, at(119)), [false, false]);
        assert_eq!(usage.next_change(at(119)), Some(quiet));
        usage.tidy(quiet);
        assert_eq!(stale(&usage, quiet), [false, true]);
        // Its figures stay, all but the one with no reset to end it.
        assert_eq!(
            shown(&usage, quiet),
            "this Mac 5h 20% · week 52%    mini 5h 3%"
        );
        let drawn = line(&usage.readings(quiet), 200);
        assert!(
            drawn
                .iter()
                .all(|span| span.stale == (span.reading == Some(1)))
        );
        // Next this Mac would go quiet; after that there are only the
        // resets to wait for.
        assert_eq!(usage.next_change(at(130)), Some(at(220)));
        assert_eq!(usage.next_change(at(300)), Some(at(7200)));
        // Heard from again, it is as it was, which is a change to show.
        usage.take(
            None,
            1,
            Some(&pair(20, 52)),
            &pair(20, 52),
            at(399),
            at(399),
        );
        assert!(usage.take(Some(&mini), 2, Some(&limits), &limits, at(400), at(400)));
        assert_eq!(stale(&usage, at(400)), [false, false]);
        assert!(shown(&usage, at(400)).ends_with("mini 5h 3% · spend 9%"));
    }

    #[test]
    fn windows_are_named_and_coloured() {
        let readings = [reading(
            None,
            &[
                ("five_hour", 79),
                ("seven_day", 80),
                ("seven_day_opus", 94),
                ("spend_limit", 95),
                ("an_unheard_of_window_with_a_long_name", 100),
            ],
        )];
        let drawn = line(&readings, 200);
        assert_eq!(
            text(&drawn),
            "5h 79% · week 80% · week opus 94% · spend 95% · an unheard of… 100%"
        );
        let inks: Vec<Ink> = drawn
            .iter()
            .filter(|span| span.text != " · ")
            .map(|span| span.ink)
            .collect();
        assert_eq!(
            inks,
            [Ink::Quiet, Ink::High, Ink::High, Ink::Full, Ink::Full]
        );
        assert_eq!(window_name("five_hour_sonnet", false), "5h sonnet");
        assert_eq!(window_name("seven_day_opus", true), "wk opus");
        assert_eq!(window_name("monthly.v2-b", false), "monthly v2 b");
        assert_eq!(window_name("seven_day_something_long", true), "wk some…");
        // Names of machines are in their own colours, and cut if long.
        let readings = [
            reading(None, &[("five_hour", 20)]),
            reading(Some("a-machine-with-a-long-name"), &[("five_hour", 3)]),
        ];
        let drawn = line(&readings, 200);
        assert_eq!(text(&drawn), "this Mac 5h 20%    a-machine-with-… 5h 3%");
        assert_eq!((drawn[0].ink, drawn[3].ink), (Ink::Here, Ink::Remote));
        assert_eq!(cut("日本語のマシン", 8), "日本語…");
    }

    #[test]
    fn a_narrow_window_is_told_less() {
        let readings = [
            reading(None, &[("five_hour", 20), ("seven_day", 52)]),
            reading(Some("mini"), &[("five_hour", 3), ("seven_day", 71)]),
            reading(Some("studio"), &[("five_hour", 88), ("seven_day", 9)]),
        ];
        let full = "this Mac 5h 20% · week 52%    mini 5h 3% · week 71%    studio 5h 88% · week 9%";
        let short = "this Mac 5h 20 · wk 52  mini 5h 3 · wk 71  studio 5h 88 · wk 9";
        let two = "this Mac 5h 20 · wk 52  mini 5h 3 · wk 71  +1";
        let one = "this Mac 5h 20 · wk 52  +2";
        let cells = |text: &str| text.chars().count();
        let mut seen = Vec::new();
        for cols in (0..=cells(full) + 5).rev() {
            let drawn = line(&readings, cols);
            // Never more than there is room for.
            assert!(width(&drawn) <= cols, "{cols}: {:?}", text(&drawn));
            let said = text(&drawn);
            if seen.last() != Some(&said) {
                seen.push(said);
            }
        }
        assert_eq!(seen, [full, short, two, one, ""]);
        // Each step is taken only when the one before no longer fits.
        assert_eq!(text(&line(&readings, cells(full))), full);
        assert_eq!(text(&line(&readings, cells(full) - 1)), short);
        assert_eq!(text(&line(&readings, cells(short) - 1)), two);
        assert_eq!(text(&line(&readings, cells(two) - 1)), one);
        assert_eq!(text(&line(&readings, cells(one) - 1)), "");
        // This Mac by itself: its figures, shorter, or nothing.
        let alone = &readings[..1];
        assert_eq!(text(&line(alone, 17)), "5h 20% · week 52%");
        assert_eq!(text(&line(alone, 16)), "5h 20 · wk 52");
        assert_eq!(text(&line(alone, 12)), "");
        assert_eq!(line(&[], 80), []);
    }

    #[test]
    fn pointing_at_a_machine_finds_it_and_says_when_its_windows_reset() {
        let mut readings = vec![
            reading(None, &[("five_hour", 20), ("seven_day", 96)]),
            reading(Some("mini"), &[("five_hour", 3), ("spend_limit", 9)]),
        ];
        readings[0].windows[1].resets_in = Some(3 * 86_400 + 4 * 3600 + 59);
        readings[1].windows[1].resets_in = None;
        let drawn = line(&readings, 200);
        // "this Mac 5h 20% · week 96%    mini 5h 3% · spend 9%"
        assert_eq!(reading_at(&drawn, 0), Some(0));
        assert_eq!(reading_at(&drawn, 25), Some(0));
        assert_eq!(reading_at(&drawn, 26), None);
        assert_eq!(reading_at(&drawn, 29), None);
        assert_eq!(reading_at(&drawn, 30), Some(1));
        assert_eq!(reading_at(&drawn, width(&drawn) - 1), Some(1));
        assert_eq!(reading_at(&drawn, width(&drawn)), None);
        let resets = resets_line(&readings, 0, 200);
        assert_eq!(
            text(&resets),
            "this Mac 5h resets in 2h 10m · week resets in 3d 4h"
        );
        assert_eq!(resets.last().map(|span| span.ink), Some(Ink::Full));
        // Short of room, in fewer words; with none, not at all.
        assert_eq!(
            text(&resets_line(&readings, 0, 40)),
            "this Mac 5h in 2h 10m · wk in 3d 4h"
        );
        assert_eq!(resets_line(&readings, 0, 20), []);
        // Only the windows that say when.
        assert_eq!(
            text(&resets_line(&readings, 1, 200)),
            "mini 5h resets in 2h 10m"
        );
        readings[1].windows[0].resets_in = None;
        assert_eq!(resets_line(&readings, 1, 200), []);
        assert_eq!(resets_line(&readings, 2, 200), []);
        assert_eq!(time_left(0), "1m");
        assert_eq!(time_left(1), "1m");
        assert_eq!(time_left(60), "1m");
        assert_eq!(time_left(61), "2m");
        assert_eq!(time_left(3600), "1h 0m");
        assert_eq!(time_left(7799), "2h 10m");
        assert_eq!(time_left(86_340), "23h 59m");
        assert_eq!(time_left(86_341), "1d 0h");
    }
}
