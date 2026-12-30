//! One visitor at a time. In the months it snows several things come to
//! the window, do something and are gone: the sleigh flies across, a bird
//! lands on a window (after dark, an owl), the elf peeks out, a reindeer,
//! the penguins, a chase, the carol singers, the fox or a snowball cross
//! the bottom, the plow drives along it.
//! Each has a timetable of its own, which says when it falls due and knows
//! nothing of the others. This is the one place that says which of them
//! is on: they take turns.
//!
//! What falls due sets out at once if nothing is on and nothing has just
//! been; otherwise it waits. Only one is ever on, and when it has ended
//! half a minute to a minute passes (a chance length, from a seed) before
//! the next that waits is let go. Of those waiting, a flight of the sleigh
//! goes first, then the fox, then the snowball, then the plow, then the
//! rest in the order they fell due. (The fox and the snowball come while
//! a storm's bank lies, the fox first, and go before the plow that would
//! clear it; each is one a storm at the most, and on for no longer than
//! its longest, so the plow waits for them once.)
//! So nothing is lost to something else being on, as it was when each kept
//! clear of the others by its timetable and what came at a taken moment
//! was simply missed.
//!
//! An act is on from when it is let go until it says it has ended, and
//! that is not always when the last of it is gone: the sleigh has ended
//! when it is out of the window, though the present it let go still
//! falls, and lies its thirty-two minutes; a bird when it has landed and
//! settled, though it sits a while yet and flies off later. What is cut
//! short (the pointer near the bird, its window gone, the window of the
//! app covered) has ended too. And none holds the others up for ever:
//! after its longest time (`Act::longest`) an act is taken to be over,
//! whatever it says.
//!
//! Nothing piles up. What has waited ten minutes is dropped, and never
//! do two of a kind wait: whoever keeps a timetable drops the later one.
//! (The plow alone waits as long as there is a bank for it to clear: see
//! `snow::plow`.) A flight cannot wait so long: it goes ahead of all that
//! waits, so it waits for no more than the act that is on and the pause
//! after it, `SLEIGH_WAITS` at the most, and the flights of Christmas Eve
//! are four minutes apart at the least. While the window cannot be seen,
//! out of season or with the snow off nothing is on and nothing waits:
//! what fell due then is missed, as it always was. Only the pause runs
//! on, so that a window covered for a moment does not have the next
//! come at once.
//!
//! The queue is told who is on by those who are (`Facts`), and believes
//! them: so one a test set out by a step, which never asked, is on as
//! any other, and nothing is let go under it. It asks for nothing while
//! nothing waits; while something does, for one wake-up, when the pause
//! is over.
//!
//! Another season has a queue of its own (`Queue`), which goes by the same
//! rules for whoever takes turns in it (`Turn`): those who call at
//! Valentine's (see `valentine::callers`). No two seasons are on at once,
//! and so neither are two queues.

use std::time::{Duration, Instant};

use crate::santa::{self, Next};
use crate::snow::plow;
use crate::{perch, runners};

/// What the pauses of the app are worked out from.
pub const SEED: u64 = 0x7a2b_90c1_5e44_d3f7;
/// How long it is from the end of one act to when the next is let go, in
/// seconds: a chance length between these two, any as likely as another.
pub const PAUSE: (f64, f64) = (30.0, 60.0);
/// How long an act waits for its turn at the most, in seconds; then it is
/// dropped. (Not the plow.)
pub const WAITS: f64 = 600.0;
/// How much longer than it can last an act may say it is on before it is
/// taken to be over: time for the frame in which it finds that out.
const SLACK: f64 = 2.0;

/// What can take turns: one of so many kinds, in an order of their own.
pub trait Turn: Copy + PartialEq + std::fmt::Debug + 'static {
    /// All of them, in the order they go in where two fell due at the same
    /// moment.
    const EVERY: &'static [Self];

    /// Which of them it is.
    fn place(self) -> usize;
    fn called(self) -> &'static str;
    /// The longest it is on, in seconds: after that it is over for the
    /// queue whatever it says.
    fn at_most(self) -> f64;
    /// Who goes before whom of those that wait: the least first.
    fn rank(self) -> u8;
    /// Whether it waits for as long as it takes, and is not dropped.
    fn patient(self) -> bool;
}

impl Turn for Act {
    const EVERY: &'static [Act] = &Act::ALL;

    fn place(self) -> usize {
        self.index()
    }

    fn called(self) -> &'static str {
        self.name()
    }

    fn at_most(self) -> f64 {
        self.longest()
    }

    /// A flight of the sleigh goes first, then the fox, then the snowball,
    /// then the plow, then the rest.
    fn rank(self) -> u8 {
        match self {
            Act::Sleigh => 0,
            Act::Fox => 1,
            Act::Snowball => 2,
            Act::Plow => 3,
            _ => 4,
        }
    }

    fn patient(self) -> bool {
        self == Act::Plow
    }
}

/// What takes turns in the winter. In this order where two fell due at the
/// same moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Sleigh,
    Plow,
    Bird,
    Elf,
    Owl,
    Reindeer,
    Penguins,
    Chase,
    Carols,
    Fox,
    Snowball,
}

/// How many acts there are.
pub const ACTS: usize = 11;

/// The longest any act may be on, in seconds: none is on for longer,
/// whatever it says and however long its kind says it can last.
pub const LONGEST: f64 = 24.0;
/// The longest a flight of the sleigh waits for its turn: for the longest
/// act and the longest pause. So none is ever dropped for waiting; and on
/// Christmas Eve, with a flight every five minutes and never sooner than
/// four after the last (the least of any day), none is still waiting when
/// the next falls due.
pub const SLEIGH_WAITS: f64 = LONGEST + PAUSE.1;
const _: () = assert!(SLEIGH_WAITS < WAITS && SLEIGH_WAITS < santa::EVE_APART);

impl Act {
    pub const ALL: [Act; ACTS] = [
        Act::Sleigh,
        Act::Plow,
        Act::Bird,
        Act::Elf,
        Act::Owl,
        Act::Reindeer,
        Act::Penguins,
        Act::Chase,
        Act::Carols,
        Act::Fox,
        Act::Snowball,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Act::Sleigh => "sleigh",
            Act::Plow => "plow",
            Act::Bird => "bird",
            Act::Elf => "elf",
            Act::Owl => "owl",
            Act::Reindeer => "reindeer",
            Act::Penguins => "penguins",
            Act::Chase => "chase",
            Act::Carols => "carols",
            Act::Fox => "fox",
            Act::Snowball => "snowball",
        }
    }

    pub fn named(name: &str) -> Option<Act> {
        Act::ALL.into_iter().find(|act| act.name() == name)
    }

    /// Whether it is Christmas's, and comes no more once that is over (see
    /// `season::Today::after_christmas`). The rest come all winter.
    pub fn of_christmas(self) -> bool {
        matches!(self, Act::Sleigh | Act::Elf | Act::Chase | Act::Carols)
    }

    /// The act a visitor along the bottom is.
    pub fn of(kind: runners::Kind) -> Act {
        match kind {
            runners::Kind::Reindeer => Act::Reindeer,
            runners::Kind::Penguins => Act::Penguins,
            runners::Kind::Chase => Act::Chase,
            runners::Kind::Carols => Act::Carols,
            runners::Kind::Fox => Act::Fox,
            runners::Kind::Snowball => Act::Snowball,
        }
    }

    /// The act a visitor to a window is.
    pub fn of_visitor(who: perch::Who) -> Act {
        match who {
            perch::Who::Bird => Act::Bird,
            perch::Who::Elf => Act::Elf,
            perch::Who::Owl => Act::Owl,
        }
    }

    pub fn index(self) -> usize {
        Act::ALL.iter().position(|act| *act == self).unwrap_or(0)
    }

    /// The longest it is on, in seconds: as long as it can last, and a
    /// moment more. After that it is over for the queue whatever it says.
    /// The sleigh and the plow by how long they take to cross; a bird (and
    /// the owl) by how long it takes to fly in and settle; the elf by his longest peek;
    /// those along the bottom by the longest their kind is allowed.
    pub fn longest(self) -> f64 {
        let lasts = match self {
            Act::Sleigh => santa::CROSSING.as_secs_f64(),
            Act::Plow => plow::CROSSING.as_secs_f64(),
            Act::Bird => perch::longest(perch::Who::Bird),
            Act::Elf => perch::longest(perch::Who::Elf),
            Act::Owl => perch::longest(perch::Who::Owl),
            Act::Reindeer => runners::Kind::Reindeer.longest(),
            Act::Penguins => runners::Kind::Penguins.longest(),
            Act::Chase => runners::Kind::Chase.longest(),
            Act::Carols => runners::Kind::Carols.longest(),
            Act::Fox => runners::Kind::Fox.longest(),
            Act::Snowball => runners::Kind::Snowball.longest(),
        };
        (lasts + SLACK).min(LONGEST)
    }
}

/// A number from 0 to 1 that looks like chance but is always the same for
/// a seed and a count.
fn chance(seed: u64, count: u64) -> f64 {
    let mut n = count.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ seed.rotate_left(23).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// What the queue says to one that asks about its act.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    /// It is let go: it sets out now.
    Go,
    /// It waits for its turn.
    Wait,
    /// It does not wait any more (it waited too long, or the window was
    /// not seen): there is nothing to set out.
    Gone,
}

/// What the window tells the queue, each time it looks: which acts say
/// they are on now; which were let go and are still finding out whether
/// they can set out at all (a bird or the elf, until a frame has looked
/// the window over for a place); and whether there can be none at all (it
/// is not the season, the snow is off, the window cannot be seen).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Told<const N: usize> {
    pub on: [bool; N],
    pub pending: [bool; N],
    pub grounded: bool,
}

/// What it tells the winter's.
pub type Facts = Told<ACTS>;

impl<const N: usize> Default for Told<N> {
    fn default() -> Self {
        Self {
            on: [false; N],
            pending: [false; N],
            grounded: false,
        }
    }
}

/// The act that is on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct On<A> {
    act: A,
    since: Instant,
    /// Whether it has said it is on since it was let go. One that never
    /// does did not set out (it had no room, or nowhere to land).
    begun: bool,
    /// Whether it has been told it is let go.
    told: bool,
    /// Whether it set out without asking: a test's step sent it.
    unasked: bool,
}

/// One that waits, and since when.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Waiting<A> {
    act: A,
    since: Instant,
}

/// The queue: who is on, until when the pause after the last runs, and
/// who waits.
pub struct Queue<A, const N: usize> {
    seed: u64,
    on: Option<On<A>>,
    rests: Option<Instant>,
    waiting: Vec<Waiting<A>>,
    /// How many pauses there have been: each has its own length.
    pauses: u64,
    /// The acts taken to be over that have said they are on ever since:
    /// they are not taken to have set out again.
    outstayed: [bool; N],
}

/// The winter's queue.
pub type Turns = Queue<Act, ACTS>;

impl<A: Turn, const N: usize> Default for Queue<A, N> {
    fn default() -> Self {
        Self::new(SEED)
    }
}

impl<A: Turn, const N: usize> Queue<A, N> {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            on: None,
            rests: None,
            waiting: Vec::new(),
            pauses: 0,
            outstayed: [false; N],
        }
    }

    /// How long the pause after the next act to end is, in seconds.
    fn pause(&self) -> f64 {
        PAUSE.0 + (PAUSE.1 - PAUSE.0) * chance(self.seed, self.pauses)
    }

    /// The act that is on has ended at `at`: the pause begins.
    fn over(&mut self, at: Instant) {
        self.on = None;
        self.rests = Some(at + Duration::from_secs_f64(self.pause()));
        self.pauses += 1;
    }

    /// An act on for longer than its longest is over, from when that was.
    fn outstay(&mut self, now: Instant) {
        let Some(on) = self.on else {
            return;
        };
        let longest = Duration::from_secs_f64(on.act.at_most());
        if now.saturating_duration_since(on.since) >= longest {
            self.outstayed[on.act.place()] = true;
            self.over(on.since + longest);
        }
    }

    /// What has waited too long waits no more.
    fn expire(&mut self, now: Instant) {
        let waits = Duration::from_secs_f64(WAITS);
        self.waiting.retain(|waiting| {
            waiting.act.patient() || now.saturating_duration_since(waiting.since) <= waits
        });
    }

    /// Whether nothing is on and the pause after the last is over.
    fn free(&self, now: Instant) -> bool {
        self.on.is_none() && self.rests.is_none_or(|rests| now >= rests)
    }

    /// Who is let go next: a flight of the sleigh, then the fox, then the
    /// snowball, then the plow, then whoever fell due first, and of two
    /// that fell due together the first in the order of `Act::ALL`.
    fn first(&self) -> Option<A> {
        self.waiting
            .iter()
            .min_by(|a, b| {
                (a.act.rank())
                    .cmp(&b.act.rank())
                    .then(a.since.cmp(&b.since))
                    .then(a.act.place().cmp(&b.act.place()))
            })
            .map(|waiting| waiting.act)
    }

    /// Let the first that waits go, if anything may go now.
    fn release(&mut self, now: Instant, told: bool) -> Option<A> {
        if !self.free(now) {
            return None;
        }
        let act = self.first()?;
        self.waiting.retain(|waiting| waiting.act != act);
        self.rests = None;
        self.on = Some(On {
            act,
            since: now,
            begun: false,
            told,
            unasked: false,
        });
        Some(act)
    }

    /// An act falls due. It sets out at once (`Go`) if nothing is on, the
    /// pause after the last is over and nothing waits that goes before
    /// it; otherwise it waits (`Wait`), and whoever asked is to ask again
    /// with `word` until it is let go or gone. One of a kind that waits
    /// already goes on waiting as it did: nothing is added for it.
    pub fn due(&mut self, act: A, now: Instant) -> Word {
        self.outstay(now);
        self.expire(now);
        if !self.waits(act) {
            self.waiting.push(Waiting { act, since: now });
        }
        // (Only itself: another that waits is let go when the window
        // next looks, and can then be told so.)
        if self.first() == Some(act) && self.release(now, true).is_some() {
            Word::Go
        } else {
            Word::Wait
        }
    }

    /// What there is to say to one that has been told to wait: that it is
    /// let go (once), that it still waits, or that it is gone.
    pub fn word(&mut self, act: A) -> Word {
        if let Some(on) = &mut self.on
            && on.act == act
            && !on.told
        {
            on.told = true;
            Word::Go
        } else if self.waits(act) {
            Word::Wait
        } else {
            Word::Gone
        }
    }

    /// Whether one of a kind waits.
    pub fn waits(&self, act: A) -> bool {
        self.waiting.iter().any(|waiting| waiting.act == act)
    }

    /// One that waited waits no more: there is nothing left for it to do.
    pub fn forget(&mut self, act: A) {
        self.waiting.retain(|waiting| waiting.act != act);
    }

    /// Take in what the window says. The act that is on has ended when it
    /// says it is on no more, and the pause begins; one let go that never
    /// said it was on did not set out (it had no room, or found nowhere
    /// to land), and no pause follows it; one on past its longest is over;
    /// and one that says it is on though nothing was let go (a step set
    /// it out) is on from now. While the window cannot be seen nothing is
    /// on and nothing waits: what was on is cut short, and the pause
    /// after it runs as after any other; a pause that ran runs on.
    ///
    /// `settled` is whether those who take turns have all been looked at
    /// since the last was let go: then one that was not told so had
    /// nothing to set out with.
    fn heed(&mut self, now: Instant, facts: &Told<N>, settled: bool) {
        if facts.grounded {
            if self.on.is_some_and(|on| on.begun) {
                self.over(now);
            }
            self.on = None;
            self.waiting.clear();
            self.outstayed = [false; N];
            return;
        }
        for (outstayed, on) in self.outstayed.iter_mut().zip(facts.on) {
            *outstayed &= on;
        }
        if let Some(on) = &mut self.on {
            let index = on.act.place();
            if facts.on[index] {
                on.begun = true;
            } else if facts.pending[index] && !on.begun {
                // Let go, and still finding its place.
                on.told = true;
            } else if on.begun {
                self.over(now);
            } else if on.told || settled {
                self.on = None;
            }
        }
        self.outstay(now);
        if self.on.is_none() {
            let unasked = (A::EVERY.iter().copied())
                .find(|act| facts.on[act.place()] && !self.outstayed[act.place()]);
            if let Some(act) = unasked {
                self.rests = None;
                self.on = Some(On {
                    act,
                    since: now,
                    begun: true,
                    told: true,
                    unasked: true,
                });
            }
        }
        self.expire(now);
    }

    /// Look, before those who take turns are looked at themselves: if
    /// something may be let go now, it is, and learns so when it asks
    /// (`word`), in this same frame.
    pub fn tend(&mut self, now: Instant, facts: &Told<N>) {
        self.heed(now, facts, false);
        self.release(now, false);
    }

    /// Take in what the window says, and let nothing go: for a test's
    /// step, which is no frame.
    pub fn hear(&mut self, now: Instant, facts: &Told<N>) {
        self.heed(now, facts, false);
    }

    /// Look again, when they have all been looked at: who set out, who
    /// has ended. Returns what the window is to do for the queue next:
    /// nothing while nothing waits; while something does, a frame at once
    /// if it may go now, and otherwise one when the pause is over (or, if
    /// the act that is on should never say it has ended, when it has been
    /// on its longest).
    pub fn settle(&mut self, now: Instant, facts: &Told<N>) -> Next {
        self.heed(now, facts, true);
        if self.waiting.is_empty() {
            return Next::Nothing;
        }
        match (self.on, self.rests) {
            (Some(on), _) => Next::At(on.since + Duration::from_secs_f64(on.act.at_most())),
            (None, Some(rests)) if rests > now => Next::At(rests),
            _ => Next::Flying,
        }
    }

    /// For tests: have nothing waiting and no pause. What is on is on
    /// until it ends, as it was.
    pub fn clear(&mut self) {
        self.waiting.clear();
        self.rests = None;
    }

    /// For tests: have the pause that runs, if one does, end so many
    /// seconds from now.
    pub fn rest(&mut self, now: Instant, secs: f64) {
        if self.rests.is_some() {
            self.rests = Some(now + Duration::from_secs_f64(secs.max(0.0)));
        }
    }

    /// Who is on and who waits, in a line, for diagnostics.
    pub fn describe(&self, now: Instant) -> String {
        let secs = |since: Instant| now.saturating_duration_since(since).as_secs_f64();
        let on = match self.on {
            Some(on) => format!(
                "on={} for {:.1}s of {:.0}s at the most{}",
                on.act.called(),
                secs(on.since),
                on.act.at_most(),
                if on.unasked {
                    " (set out by a step)"
                } else if !on.begun {
                    " (let go, not yet out)"
                } else {
                    ""
                },
            ),
            None => "on=nothing".to_owned(),
        };
        let waits = Duration::from_secs_f64(WAITS);
        let mut waiting: Vec<&Waiting<A>> = self
            .waiting
            .iter()
            .filter(|waiting| {
                waiting.act.patient() || now.saturating_duration_since(waiting.since) <= waits
            })
            .collect();
        waiting.sort_by_key(|waiting| waiting.since);
        let waiting = if waiting.is_empty() {
            "waiting=none".to_owned()
        } else {
            let each: Vec<String> = waiting
                .iter()
                .map(|waiting| format!("{} {:.1}s", waiting.act.called(), secs(waiting.since)))
                .collect();
            format!(
                "waiting=[{}] next={}",
                each.join(", "),
                self.first().map_or("none", A::called)
            )
        };
        let pause = match self.rests {
            Some(rests) if rests > now => format!(
                "pause ends in {:.1}s",
                rests.saturating_duration_since(now).as_secs_f64()
            ),
            _ => "no pause".to_owned(),
        };
        format!("turns: {on}; {waiting}; {pause}")
    }
}

#[cfg(test)]
mod season;
#[cfg(test)]
mod tests;
