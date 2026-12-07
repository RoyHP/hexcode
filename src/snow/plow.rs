//! After a storm, once its wind has dropped, a little snowplow drives
//! along the bottom of the window, from the left to the right, and the
//! drift there is gone behind it. It drives in the band under the
//! sessions' windows, in front of the snow and of the tag that is there,
//! which it hides for the second it takes to pass. It is only a picture:
//! nothing can be done to it, and a click where it is goes to whatever is
//! under it.
//!
//! It is as large as the snow it clears if the band has room for that,
//! smaller if it has not, and where there is no room for it at half that
//! size it does not come: the bottom is then not cleared, and what lies
//! there melts by itself.
//!
//! When it falls due is worked out from the storm, and so from the weather
//! alone: so many seconds of fall after the storm ends. It sets out then
//! if nothing else is on, and otherwise when it is its turn (see
//! `turns`): it waits as long as there is a bank for it to clear, and if
//! that has melted by itself there is nothing to plow and it does not
//! come. From the moment it sets out the bottom is clear, and only what
//! falls after it lies there; the plow is what is seen of that. So next
//! to nothing is kept: of the plow that it is crossing now and which
//! moment it last fell due at, and of the clearing only what the weather
//! does not say: that the last plow set out later than its moment, or
//! that it was cut short (the window covered, the Mac put to sleep) and
//! how far the blade had got. What was ahead of it then stays as it was.
//! A storm the window was not there for (the weather was put elsewhere,
//! or it does not snow) has no plow made up for it afterwards, and a
//! crossing cut short is over: when the window is seen again no plow
//! stands half-way along it, and none sets out a second time.
//!
//! The snow stands still while the window cannot be seen, and the storm
//! with it; so the plow's moment does not go by unseen either. It comes
//! when the storm that is watched has ended.

mod art;

use std::time::{Duration, Instant};

use super::{Clock, HEAVY, drift, pixel};
use crate::turns::{Act, Turns, Word};

pub use art::{HEIGHT, WIDTH};

/// How long it takes from wholly out of sight on the left to wholly out of
/// sight on the right: it is in no hurry.
pub const CROSSING: Duration = Duration::from_secs(18);
/// How long after a storm has ended it sets out, in seconds of fall.
pub const AFTER: f64 = 10.0;
/// How late it may fall due, in seconds of fall. The snow is looked at
/// several times a second while it falls; a moment the weather was put
/// past is missed.
const LATE: f64 = 2.0;
/// How long may pass between two looks at a crossing. If more does (the
/// Mac slept, the app stood still), the crossing is over: it does not
/// carry on from the middle of the window.
const STALL: f64 = 1.0;
/// It does not ask to be drawn again sooner than this after a frame,
/// however fast it goes: in a wide window it passes more of its pixels in
/// a second than a screen draws frames, and a frame for each would be
/// more frames than it had before it went by its steps.
const FRAME: Duration = Duration::from_millis(16);
/// How much of the band it drives in it leaves free above its roof, in
/// its own pixels: it never touches what the band is under.
const AIR: f32 = 0.5;

/// The last moment a plow set out at, of those `within` allows, if any is
/// near enough to tell: one for each storm, `AFTER` its end.
fn last(clock: &Clock, within: impl Fn(f64) -> bool) -> Option<f64> {
    // (A storm is all in one spell, and its plow too. The weather goes
    // back before the snow began, but nothing lay then and no plow came.)
    (clock.spell(clock.fallen - drift::BACK) - 1..=clock.spell(clock.fallen))
        .filter(|spell| *spell >= 0)
        .filter_map(|spell| clock.storm(spell))
        .map(|storm| storm.ends() + AFTER)
        .filter(|moment| within(*moment))
        .reduce(f64::max)
}

/// How long until the plow sets out, in seconds of fall, if the storm it
/// comes after is on or just over.
pub fn due(clock: &Clock) -> Option<f64> {
    let at = clock.fallen;
    (clock.spell(at) - 1..=clock.spell(at))
        .filter(|spell| *spell >= 0)
        .filter_map(|spell| clock.storm(spell))
        .find(|storm| storm.begins <= at && at < storm.ends() + AFTER)
        .map(|storm| storm.ends() + AFTER - at)
}

/// The next storm with a plow still to come, which is the one now on or
/// just over if its plow has not set out: when it ends, and when the plow
/// sets out after it. For putting the weather there.
pub fn next(clock: &Clock) -> Option<(f64, f64)> {
    let at = clock.fallen;
    // (The storm of the spell it is in may have set out its plow, or be
    // still to.) Far enough on to find one.
    (clock.spell(at)..clock.spell(at) + 400)
        .filter(|spell| *spell >= 0)
        .filter_map(|spell| clock.storm(spell))
        .map(|storm| (storm.ends(), storm.ends() + AFTER))
        .find(|(_, moment)| *moment > at)
}

/// Which frame is shown so long after it set out.
pub fn frame(since: Duration) -> usize {
    (since.as_millis() / u128::from(art::FRAME_MS)) as usize % art::FRAMES.len()
}

/// A frame as a picture, `WIDTH` by `HEIGHT` RGBA pixels, see-through
/// around it.
pub fn picture(frame: usize) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(WIDTH * HEIGHT * 4);
    for row in art::FRAMES[frame % art::FRAMES.len()] {
        for c in row.chars() {
            let colour = art::PALETTE.iter().find(|(key, _)| *key == c);
            rgba.extend(match colour {
                Some((_, [r, g, b])) => [*r, *g, *b, 0xff],
                None => [0; 4],
            });
        }
    }
    rgba
}

/// The band it drives in: the window of the app, how much of it is free
/// above its bottom edge all the way across (under the sessions' windows
/// and whatever else stays where it is), both in physical pixels, and how
/// many of those there are to a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub viewport: (u32, u32),
    pub room: f32,
    pub scale: f32,
}

impl Band {
    /// How large each of its pixels is in this band, in physical pixels:
    /// the size of the drift's if there is room for it so, or else the
    /// largest whole number of them at which there is, down to half the
    /// drift's (smaller than that it would be no plow to look at). None
    /// if it does not fit at that: it does not drive.
    pub fn pixel(&self) -> Option<u32> {
        let usual = pixel(self.scale);
        let least = usual.div_ceil(2);
        let fits = |pixel: &u32| (HEIGHT as f32 + AIR) * *pixel as f32 <= self.room;
        (self.viewport.0 > 0 && self.viewport.1 > 0)
            .then(|| (least..=usual).rev().find(fits))
            .flatten()
    }

    /// How high the band has to be for it to drive, in physical pixels.
    pub fn needs(&self) -> f32 {
        (HEIGHT as f32 + AIR) * pixel(self.scale).div_ceil(2) as f32
    }
}

/// What it looks like now: where its top-left corner is, how large each of
/// its pixels is (both in physical pixels), and which frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub x: f32,
    pub y: f32,
    pub pixel: u32,
    pub frame: usize,
}

impl Look {
    /// What it looks like so far along (0 to 1) and so long after it set
    /// out, if the band has room for it: on the bottom edge of the
    /// window, all of it under what the band is under, and so many of its
    /// own pixels along, never a part of one. At the start all of it is
    /// just left of the window, at the end all of it just right.
    fn at(along: f32, since: Duration, band: Band) -> Option<Look> {
        let pixel = band.pixel()?;
        let wide = WIDTH as u32 * pixel;
        let way = (band.viewport.0 + wide) as f32 * along.clamp(0.0, 1.0);
        let steps = (way / pixel as f32).floor();
        Some(Look {
            x: steps * pixel as f32 - wide as f32,
            y: band.viewport.1 as f32 - (HEIGHT as u32 * pixel) as f32,
            pixel,
            frame: frame(since),
        })
    }

    /// How far across the bottom is clear: up to the foot of its blade.
    pub fn cleared(&self) -> f32 {
        self.x + (art::BLADE as u32 * self.pixel) as f32
    }

    /// Where it is: its top-left corner and its size.
    pub fn place(&self) -> ((f32, f32), (f32, f32)) {
        let size = (
            (WIDTH as u32 * self.pixel) as f32,
            (HEIGHT as u32 * self.pixel) as f32,
        );
        ((self.x, self.y), size)
    }
}

/// One crossing.
#[derive(Clone, Copy, Debug)]
struct Crossing {
    /// How far it had snowed when it set out: the bottom is clear from
    /// then on.
    moment: f64,
    began: Instant,
    /// When it was last looked at: by the time the app keeps, and by the
    /// clock on the wall (in seconds) where that is known. (The first
    /// stands still while the Mac sleeps; the second does not.)
    looked: (Instant, Option<f64>),
    /// For a still: how far along it is kept, and it goes no further.
    held: Option<f32>,
    /// How much of the bottom its blade had passed when it was last
    /// looked at, from none of it (0) to all (1).
    reach: f32,
}

impl Crossing {
    /// How far along it is, from 0 to 1; none once it is over.
    fn along(&self, now: Instant) -> Option<f32> {
        if self.held.is_some() {
            return self.held;
        }
        let since = now.saturating_duration_since(self.began);
        (since < CROSSING).then(|| since.as_secs_f32() / CROSSING.as_secs_f32())
    }

    /// How long it has been driving, for which frame to show.
    fn since(&self, now: Instant) -> Duration {
        match self.held {
            Some(along) => CROSSING.mul_f32(along),
            None => now.saturating_duration_since(self.began),
        }
    }

    /// Whether it has been looked at lately enough to be carried on with.
    fn kept_up(&self, now: Instant, wall: Option<f64>) -> bool {
        let app = now.saturating_duration_since(self.looked.0).as_secs_f64();
        let clock = wall
            .zip(self.looked.1)
            .map_or(0.0, |(wall, looked)| (wall - looked).abs());
        self.held.is_some() || app.max(clock) <= STALL
    }

    /// What it looks like now, if it is still on its way and the band has
    /// room for it.
    fn look(&self, now: Instant, band: Band) -> Option<Look> {
        Look::at(self.along(now)?, self.since(now), band)
    }

    /// What it has cleared, when it is over before it is across.
    fn cut(&self, clock: &Clock) -> Part {
        Part {
            seed: clock.seed,
            moment: self.moment,
            reach: self.reach,
            drove: true,
        }
    }

    /// When it is to be drawn again: when it has gone one more of its
    /// pixels, and not sooner than a frame from now. Until it has moved
    /// there is nothing new to draw of it. (Its next frame is shown from
    /// the step after it is due, a moment late at the most, and has no
    /// frame of the window drawn for it alone; only where it goes more
    /// slowly than its frames change, in a window hardly wider than it
    /// is, do they have one.)
    fn changes(&self, now: Instant, band: Band) -> Option<Instant> {
        let pixel = band.pixel()?;
        let way = (band.viewport.0 + WIDTH as u32 * pixel) as f64;
        let since = now.saturating_duration_since(self.began).as_secs_f64();
        let step = CROSSING.as_secs_f64() * f64::from(pixel) / way;
        let frame = art::FRAME_MS as f64 / 1000.0;
        let next = |every: f64| ((since / every).floor() + 1.0) * every;
        let at = if step <= frame {
            next(step)
        } else {
            next(step).min(next(frame))
        };
        // (A little after, to be past it for certain.)
        let moved = self.began + Duration::from_secs_f64(at) + Duration::from_micros(500);
        Some(moved.max(now + FRAME))
    }
}

/// The clock on the wall, in seconds since 1970: for telling that the Mac
/// has slept.
pub fn wall() -> Option<f64> {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.ok().map(|since| since.as_secs_f64())
}

/// Since when the snow along the bottom has lain, as far as the plow has
/// a say: since `since` in the part of it the plow last cleared, which is
/// the first `reach` of the way across (1 is all of it, and 0 none: it
/// did not drive), and since `before` in the rest, which the time before
/// left. Both are 0 where no plow has been.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cleared {
    pub since: f64,
    pub before: f64,
    pub reach: f32,
}

/// The plow: the crossing under way, if there is one, and the moment of
/// the last.
#[derive(Default)]
pub struct Plow {
    crossing: Option<Crossing>,
    /// The moment it last set out at by the weather, and which weather's:
    /// a moment has one crossing.
    gone: Option<(u64, f64)>,
    /// For tests: a moment made up for it (it was sent across then), from
    /// which on the bottom is clear as after one of the weather's own.
    sent: Option<f64>,
    /// A clearing that was not all of the bottom. The weather alone would
    /// have all of it clear from that moment.
    part: Option<Part>,
    /// The weather's last moment, if no plow set out at it: one had to
    /// wait for its turn, and set out later or not at all.
    late: Option<Late>,
    /// What waits for its turn, if anything does.
    waits: Option<Waits>,
}

/// A moment of the weather's at which no plow set out, as something else
/// was on: which weather's, the moment, and how far it had snowed when
/// the plow did set out, none while it waits (and none for good if the
/// bank melted first, and it never came). The bottom is clear from when
/// it set out, not from the moment.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Late {
    seed: u64,
    moment: f64,
    set_out: Option<f64>,
}

/// What waits for its turn: the plow of the weather's last moment, or one
/// a test asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waits {
    Storm,
    Asked,
}

/// A clearing that was not all of the bottom: which weather's moment it
/// was, how much of the way across the blade got, and whether the plow
/// drove at all (it did not where there was no room for it).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    seed: u64,
    moment: f64,
    reach: f32,
    drove: bool,
}

impl Plow {
    /// Let time pass. `band` is what it has to drive in, and is none
    /// while it is stopped: it does not snow, or the window cannot be
    /// seen. A plow falls due when the weather comes to its moment, and
    /// only then, and only if the band has room for it; it sets out when
    /// `turns` lets it go, which is at once if nothing else is on, and
    /// waits for that as long as there is a bank to clear. One that is
    /// crossing is over as soon as it is stopped, if it has not been
    /// looked at for a while, if the band has no room for it any more, or
    /// if the weather is put back before it. Over before it was across,
    /// it has cleared the bottom as far as its blade got and no further.
    ///
    /// Returns when it next looks other than it does now, while it is
    /// crossing: the window is to be drawn again then, and need not be
    /// before.
    pub fn tend_in_turn(
        &mut self,
        now: Instant,
        wall: Option<f64>,
        clock: &Clock,
        band: Option<Band>,
        turns: &mut Turns,
    ) -> Option<Instant> {
        if let Some(crossing) = &mut self.crossing {
            let look = band.and_then(|band| Some((crossing.look(now, band)?, band)));
            if crossing.moment > clock.fallen {
                // (Put back before it set out, it never did.)
                self.crossing = None;
            } else if band.is_none() || !crossing.kept_up(now, wall) {
                self.part = Some(crossing.cut(clock));
                self.crossing = None;
            } else if crossing.along(now).is_none() {
                // Across: all of the bottom is clear.
                self.part = None;
                self.crossing = None;
            } else if let Some((look, band)) = look {
                let reach = look.cleared() / band.viewport.0 as f32;
                crossing.reach = crossing.reach.max(reach.clamp(0.0, 1.0));
                crossing.looked = (now, wall);
                // (One kept for a picture goes nowhere.)
                return match crossing.held {
                    Some(_) => None,
                    None => crossing.changes(now, band),
                };
            } else {
                // No room for it any more.
                self.part = Some(crossing.cut(clock));
                self.crossing = None;
            }
        }
        // (The weather put elsewhere: what waited for a moment that is
        // not there any more waits no longer.)
        if self
            .late
            .is_some_and(|late| late.seed != clock.seed || late.moment > clock.fallen)
        {
            self.late = None;
            if self.waits == Some(Waits::Storm) {
                self.waits = None;
                turns.forget(Act::Plow);
            }
        }
        let band = band?;
        let at = clock.fallen;
        // One that waits sets out when it is let go. It waits as long as
        // there is a bank to clear, and asks again when the queue has
        // forgotten it (the window was not seen for a while): the snow
        // stood still meanwhile, and its bank lies as it did.
        if let Some(waits) = self.waits {
            if waits == Waits::Storm && !self.bank_lies(clock) {
                self.waits = None;
                turns.forget(Act::Plow);
            } else {
                let word = match turns.word(Act::Plow) {
                    Word::Gone => turns.due(Act::Plow, now),
                    word => word,
                };
                if word == Word::Go {
                    self.waits = None;
                    // (No room for it any more: it does not come.)
                    band.pixel()?;
                    match waits {
                        Waits::Storm => {
                            if let Some(late) = &mut self.late {
                                late.set_out = Some(at);
                            }
                        }
                        Waits::Asked => self.sent = Some(at),
                    }
                    return self.set_out(now, wall, at, band);
                }
            }
        }
        // No moment has just come: one gone by is not made up.
        let moment = last(clock, |moment| moment <= at && at - moment < LATE)?;
        if self.gone == Some((clock.seed, moment)) {
            return None;
        }
        self.gone = Some((clock.seed, moment));
        if band.pixel().is_none() {
            // No room to drive in: nothing is cleared at this moment.
            self.part = Some(Part {
                seed: clock.seed,
                moment,
                reach: 0.0,
                drove: false,
            });
            return None;
        }
        if turns.due(Act::Plow, now) == Word::Go {
            // (What is known of the last storm's plow, if that one was
            // late or never came, is kept: what lies ahead of this one's
            // blade has lain since then.)
            self.waits = None;
            return self.set_out(now, wall, moment, band);
        }
        // Something else is on: the bank lies until the plow has had its
        // turn.
        self.late = Some(Late {
            seed: clock.seed,
            moment,
            set_out: None,
        });
        self.waits = Some(Waits::Storm);
        None
    }

    /// Let time pass with nothing else to take turns with: it sets out at
    /// its moment.
    #[cfg(test)]
    pub fn tend(
        &mut self,
        now: Instant,
        wall: Option<f64>,
        clock: &Clock,
        band: Option<Band>,
    ) -> Option<Instant> {
        self.tend_in_turn(now, wall, clock, band, &mut Turns::default())
    }

    /// It sets out now: the bottom is clear from `moment` on, behind its
    /// blade.
    fn set_out(
        &mut self,
        now: Instant,
        wall: Option<f64>,
        moment: f64,
        band: Band,
    ) -> Option<Instant> {
        let crossing = Crossing {
            moment,
            began: now,
            looked: (now, wall),
            held: None,
            reach: 0.0,
        };
        self.part = None;
        self.crossing = Some(crossing);
        crossing.changes(now, band)
    }

    /// Whether there is a bank along the bottom for a plow that waits to
    /// clear: more lies there than an ordinary fall ever leaves. Once the
    /// storm's snow has melted back to that, there is nothing to plow.
    fn bank_lies(&self, clock: &Clock) -> bool {
        drift::lying(clock, self.cleared(clock).since) > HEAVY
    }

    /// Whether it is driving across: it is on, for the queue, until it is
    /// out of the window.
    pub fn driving(&self) -> bool {
        self.crossing.is_some()
    }

    /// Whether one waits for its turn to set out.
    pub fn waits(&self) -> bool {
        self.waits.is_some()
    }

    /// Since when the snow along the bottom has lain: since the plow last
    /// set out, as far across as it got then, and since the time before
    /// in what is ahead of it while it crosses or was when it was cut
    /// short.
    pub fn cleared(&self, clock: &Clock) -> Cleared {
        let at = clock.fallen;
        // (A moment at which the plow had to wait is none of the
        // weather's clearings: the bottom was cleared when it set out.)
        let late = self.late.filter(|late| late.seed == clock.seed);
        let latest = |before: f64| {
            let within = |moment: f64| moment <= at && moment < before;
            let own = |moment: f64| within(moment) && late.is_none_or(|late| late.moment != moment);
            let sent = self.sent.filter(|sent| within(*sent));
            let moved = late
                .and_then(|late| late.set_out)
                .filter(|set_out| within(*set_out));
            sent.into_iter()
                .chain(moved)
                .chain(last(clock, own))
                .reduce(f64::max)
        };
        let Some(since) = latest(f64::INFINITY) else {
            return Cleared {
                since: 0.0,
                before: 0.0,
                reach: 1.0,
            };
        };
        let reach = match (&self.crossing, self.part(clock, since)) {
            (Some(crossing), _) if crossing.moment == since => crossing.reach,
            (_, Some(part)) => part.reach,
            _ => 1.0,
        };
        Cleared {
            since,
            before: latest(since).unwrap_or(0.0),
            reach,
        }
    }

    /// The clearing at a moment, if it was not all of the bottom.
    fn part(&self, clock: &Clock, moment: f64) -> Option<Part> {
        self.part
            .filter(|part| (part.seed, part.moment) == (clock.seed, moment))
    }

    /// For tests: set out now whatever the weather, or be kept so far
    /// along for a picture. (Kept nowhere that is a place, it is kept at
    /// the start.)
    pub fn send(&mut self, now: Instant, clock: &Clock, held: Option<f32>) {
        let held = held.map(|along| if along.is_nan() { 0.0 } else { along });
        self.sent = Some(clock.fallen);
        self.part = None;
        self.crossing = Some(Crossing {
            moment: clock.fallen,
            began: now,
            looked: (now, None),
            held: held.map(|along| along.clamp(0.0, 1.0)),
            reach: 0.0,
        });
    }

    /// For tests: a plow falls due now, whatever the weather, and sets
    /// out when it is its turn. (Not if one waits already, or is
    /// crossing.)
    pub fn book(&mut self, now: Instant, clock: &Clock, turns: &mut Turns) {
        if self.waits.is_some() || self.crossing.is_some() {
            return;
        }
        if turns.due(Act::Plow, now) == Word::Go {
            self.send(now, clock, None);
        } else {
            self.waits = Some(Waits::Asked);
        }
    }

    /// For tests: put it away, and have the bottom as the weather alone
    /// leaves it.
    pub fn away(&mut self) {
        self.crossing = None;
        self.sent = None;
        self.part = None;
        self.late = None;
        self.waits = None;
    }

    /// What to draw, if it is crossing and the band has room for it.
    pub fn look(&self, now: Instant, band: Band) -> Option<Look> {
        self.crossing.as_ref()?.look(now, band)
    }

    /// Where it is, or when it is due, or why it does not come, in a line,
    /// for diagnostics. `stopped` is why it cannot drive now, if it
    /// cannot.
    pub fn describe(
        &self,
        now: Instant,
        clock: &Clock,
        stopped: Option<&str>,
        band: Band,
    ) -> String {
        if let Some(why) = stopped {
            return format!("plow: none: {why}");
        }
        let scale = band.scale;
        let crossing = self.crossing.as_ref();
        if let Some((crossing, look)) = crossing.zip(self.look(now, band)) {
            let (_, (wide, high)) = look.place();
            return format!(
                "plow: crossing along={:.2}{} at={:.0},{:.0} size={}x{} cleared_to={:.0} frame={}",
                crossing.along(now).unwrap_or(1.0),
                if crossing.held.is_some() {
                    " (held)"
                } else {
                    ""
                },
                look.x / scale,
                look.y / scale,
                wide / scale,
                high / scale,
                look.cleared() / scale,
                look.frame,
            );
        }
        let cleared = self.cleared(clock);
        let last = if cleared.since <= 0.0 {
            String::new()
        } else {
            let ago = clock.fallen - cleared.since;
            match self.part(clock, cleared.since) {
                Some(part) if !part.drove => {
                    format!(", last was due {ago:.0}s of fall ago and did not drive: no room")
                }
                Some(part) => format!(
                    ", last set out {ago:.0}s of fall ago and was cut short {:.0}% of the way across",
                    part.reach * 100.0
                ),
                None => format!(", last set out {ago:.0}s of fall ago"),
            }
        };
        let room = if band.pixel().is_some() {
            String::new()
        } else {
            format!(
                "; no room for it now: the band under the windows is {:.1} points high and it needs {:.1}",
                band.room / scale,
                band.needs() / scale,
            )
        };
        if self.waits.is_some() {
            return format!("plow: none, waiting for its turn{last}{room}");
        }
        match due(clock) {
            Some(wait) => format!("plow: none, next in {wait:.0}s of fall{last}{room}"),
            None if last.is_empty() => format!("plow: none until a storm has been{room}"),
            None => format!("plow: none{last}{room}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Look as Weather, Stage, Storm, when};
    use super::*;
    use crate::santa::Next;
    use crate::turns::{self, Facts};

    /// A window of 1300 by 800 points at two pixels to a point, and the
    /// band under its sessions' windows: sixty-two pixels high.
    const WINDOW: (u32, u32) = (2600, 1600);
    const BAND: Band = Band {
        viewport: WINDOW,
        room: 62.0,
        scale: 2.0,
    };
    /// A seed whose first storm comes late: for its first fifty minutes or
    /// so the fall is an ordinary one.
    const CALM: u64 = 1;

    /// The same window with a band so many pixels high.
    fn band(room: f32) -> Band {
        Band { room, ..BAND }
    }

    /// The storms of a seed's first spells.
    fn storms(seed: u64, spells: i64) -> Vec<Storm> {
        (0..spells)
            .filter_map(|spell| Storm::of(seed, spell))
            .collect()
    }

    /// The moment the plow sets out after the seed's first storm.
    fn moment() -> f64 {
        storms(CALM, 40)[0].ends() + AFTER
    }

    fn after(secs: f64) -> Clock {
        Clock::at(CALM, secs)
    }

    fn secs(secs: f64) -> Duration {
        Duration::from_secs_f64(secs)
    }

    /// A plow that has just set out at its moment, a little after
    /// `start`, and been looked at since.
    fn crossing(start: Instant) -> Plow {
        let mut plow = Plow::default();
        let set_out = plow.tend(start, Some(50.0), &after(moment()), Some(BAND));
        assert!(set_out.is_some());
        let clock = after(moment() + 0.5);
        let on = plow.tend(start + secs(0.5), Some(50.5), &clock, Some(BAND));
        assert!(on.is_some());
        plow
    }

    /// All of the bottom, cleared at a moment.
    fn all(since: f64, before: f64) -> Cleared {
        Cleared {
            since,
            before,
            reach: 1.0,
        }
    }

    #[test]
    fn it_sets_out_once_after_every_storm_when_the_wind_has_dropped_and_at_no_other_time() {
        let start = Instant::now();
        let storms: Vec<Storm> = storms(CALM, 100)
            .into_iter()
            .filter(|storm| storm.ends() + AFTER < 60.0 * 3600.0)
            .collect();
        assert!(storms.len() > 60);
        let mut plow = Plow::default();
        let mut crossings = Vec::new();
        // Every second of sixty hours of weather, the plow put away
        // after each look so that every second is asked afresh.
        for sec in 0..60 * 3600 {
            let clock = after(f64::from(sec));
            if plow.tend(start, None, &clock, Some(BAND)).is_some() {
                crossings.push(f64::from(sec));
                // Its storm is over by then: no storm is on.
                assert_eq!(clock.weather.storm, None, "at {sec}");
                assert_eq!(clock.weather.speed, 1.0);
            }
            plow.crossing = None;
        }
        // One for each storm, in the second its moment comes: ten
        // seconds after the storm has ended.
        assert_eq!(crossings.len(), storms.len());
        for (set_out, storm) in crossings.iter().zip(&storms) {
            assert_eq!(*set_out, (storm.ends() + AFTER).ceil());
            assert!(*set_out >= storm.thins + 115.0);
        }
        // However heavily it snows between storms, no plow comes then:
        // this seed's first heavy fall is between its first storm's plow
        // and its second storm, and the next plow is the second's. Nor
        // does one come before the first storm.
        let heavy = when(CALM, 0.0, Weather::Heavy).unwrap();
        assert!(storms[0].ends() + AFTER < heavy && heavy < storms[1].begins);
        assert!(crossings[1] > storms[1].ends());
        assert!(Storm::of(CALM, -1).is_none() && crossings[0] > storms[0].ends());
        // The same storm has no second plow, though its moment is asked
        // about again and again.
        let mut plow = Plow::default();
        let clock = after(moment() + 0.1);
        assert!(plow.tend(start, None, &clock, Some(BAND)).is_some());
        plow.crossing = None;
        assert_eq!(plow.tend(start, None, &clock, Some(BAND)), None);
        let later = after(moment() + 1.5);
        assert_eq!(plow.tend(start, None, &later, Some(BAND)), None);
    }

    #[test]
    fn it_says_how_long_until_it_comes_while_its_storm_is_on() {
        let storm = storms(CALM, 40)[0];
        assert_eq!(due(&after(storm.begins - 1.0)), None);
        assert_eq!(
            due(&after(storm.begins)),
            Some(storm.ends() + AFTER - storm.begins)
        );
        let easing = after(storm.thins + 30.0);
        assert_eq!(easing.weather.storm, Some(Stage::Easing));
        assert_eq!(
            due(&easing),
            Some(storm.ends() + AFTER - storm.thins - 30.0)
        );
        assert_eq!(due(&after(moment() - 1.0)), Some(1.0));
        assert_eq!(due(&after(moment())), None);
        assert_eq!(due(&after(100.0)), None);
    }

    #[test]
    fn no_storm_comes_before_the_plow_of_the_one_before_is_across() {
        // Storms come one after another, half an hour apart at the least:
        // none is on while another is, and after each the plow has set
        // out and crossed (eighteen seconds of an ordinary fall, which is the
        // clock on the wall's) long before the next begins.
        let crossing = CROSSING.as_secs_f64();
        let mut shortest = f64::MAX;
        for seed in (0..40).chain([u64::MAX]) {
            let storms = storms(seed, 200);
            for pair in storms.windows(2) {
                let (storm, following) = (pair[0], pair[1]);
                let across = storm.ends() + AFTER + crossing;
                assert!(storm.ends() < following.begins);
                assert!(across + 1000.0 < following.begins, "{seed}");
                shortest = shortest.min(following.begins - across);
                // All that time is an ordinary fall, and the plow's moment
                // is the only one in it.
                for at in [storm.ends(), across, following.begins - 0.01] {
                    let clock = Clock::at(seed, at);
                    assert_eq!((clock.weather.storm, clock.weather.speed), (None, 1.0));
                    let moment = storm.ends() + AFTER;
                    let coming = (at < moment).then_some((storm.ends(), moment));
                    let coming = coming.unwrap_or((following.ends(), following.ends() + AFTER));
                    assert_eq!(next(&clock), Some(coming));
                }
                assert_eq!(due(&Clock::at(seed, across)), None);
            }
        }
        // (Half an hour less the longest storm, its ten seconds and its
        // crossing.)
        assert!(
            shortest > 1800.0 - 360.0 - AFTER - crossing - 1.0,
            "{shortest}"
        );
    }

    #[test]
    fn the_next_plow_to_come_is_the_one_of_the_storm_just_over_until_it_has_set_out() {
        let storms = storms(CALM, 60);
        let (first, second) = (storms[0], storms[1]);
        let own = Some((first.ends(), first.ends() + AFTER));
        // Long before the storm, while it is on, and in the ten seconds
        // between its end and its plow: that storm's.
        for at in [
            0.0,
            first.begins - 1.0,
            first.begins + 60.0,
            first.thins + 30.0,
            first.ends(),
            first.ends() + 3.0,
            moment() - 0.01,
        ] {
            assert_eq!(next(&after(at)), own, "at {at}");
        }
        // Once it has set out, the one after the storm that follows.
        let following = Some((second.ends(), second.ends() + AFTER));
        assert_eq!(next(&after(moment())), following);
        assert_eq!(next(&after(moment() + 300.0)), following);
        // Wherever the snow is put by it, the plow is still to come and
        // comes in the time said.
        for seed in 1..40 {
            for at in [0.0, 1800.0, 7000.0, 20_000.0] {
                let clock = Clock::at(seed, at);
                let Some((ends, moment)) = next(&clock) else {
                    continue;
                };
                assert!(moment > at && moment == ends + AFTER);
                assert_eq!(due(&Clock::at(seed, moment - 2.0)), Some(2.0));
                let mut plow = Plow::default();
                let there = Clock::at(seed, moment);
                assert!(
                    plow.tend(Instant::now(), None, &there, Some(BAND))
                        .is_some()
                );
            }
        }
    }

    #[test]
    fn a_moment_the_weather_was_put_past_or_it_did_not_snow_at_is_not_made_up() {
        let now = Instant::now();
        // The weather is put two seconds past the moment, or a minute,
        // or ten: no plow, then or later.
        for late in [LATE, 60.0, 600.0] {
            let mut plow = Plow::default();
            let clock = after(moment() + late);
            assert_eq!(plow.tend(now, None, &clock, Some(BAND)), None);
            let clock = after(moment() + late + 1.0);
            assert_eq!(plow.tend(now, None, &clock, Some(BAND)), None);
            assert_eq!(plow.look(now, BAND), None);
            // The bottom is clear all the same, from the moment on.
            assert_eq!(plow.cleared(&after(moment() + late)), all(moment(), 0.0));
        }
        // A little late (the app was busy) it still sets out.
        let mut plow = Plow::default();
        let clock = after(moment() + 1.5);
        assert!(plow.tend(now, None, &clock, Some(BAND)).is_some());
        // While it does not snow, or the window cannot be seen, none
        // sets out; and the snow stands still then, so that the moment
        // has not gone by when it is seen again.
        let mut plow = Plow::default();
        let clock = after(moment() + 0.5);
        for _ in 0..3 {
            assert_eq!(plow.tend(now, None, &clock, None), None);
            assert_eq!(plow.look(now, BAND), None);
        }
        assert!(plow.tend(now, None, &clock, Some(BAND)).is_some());
        // Before its moment there is none either, and the bottom has all
        // that the storm left.
        let mut plow = Plow::default();
        let clock = after(moment() - 0.1);
        assert_eq!(plow.tend(now, None, &clock, Some(BAND)), None);
        assert_eq!(plow.cleared(&clock), all(0.0, 0.0));
    }

    #[test]
    fn a_crossing_is_over_once_the_window_is_not_seen_and_never_carries_on_from_half_way() {
        let start = Instant::now();
        let later = |since: f64| (start + secs(since), Some(50.0 + since));
        let clock = |since: f64| after(moment() + since);
        // The window is covered a second into a crossing: the crossing
        // is over there and then, and uncovered a moment later there is
        // no plow in the middle of it, nor one setting out again.
        let mut plow = crossing(start);
        let (now, wall) = later(1.0);
        assert_eq!(plow.tend(now, wall, &clock(1.0), None), None);
        assert_eq!(plow.look(now, BAND), None);
        let (now, wall) = later(1.4);
        assert_eq!(plow.tend(now, wall, &clock(1.0), Some(BAND)), None);
        assert_eq!(plow.look(now, BAND), None);
        // The Mac sleeps in the middle of a crossing: the app's own time
        // stands still, the clock on the wall does not. Three hours later
        // there is no plow half-way.
        let mut plow = crossing(start);
        let woken = start + secs(0.6);
        let wall = Some(50.0 + 3.0 * 3600.0);
        assert_eq!(plow.tend(woken, wall, &clock(0.6), Some(BAND)), None);
        assert_eq!(plow.look(woken, BAND), None);
        // The app stands still for more than a second (nothing was
        // drawn): over as well. For less, it carries on.
        let mut plow = crossing(start);
        let (now, wall) = later(1.4);
        assert!(plow.tend(now, wall, &clock(1.4), Some(BAND)).is_some());
        let (now, wall) = later(2.5);
        assert_eq!(plow.tend(now, wall, &clock(1.5), Some(BAND)), None);
        assert_eq!(plow.look(now, BAND), None);
        // It stood still until long after it would have been across: it
        // did not get across for that, and is over where it was.
        let mut plow = crossing(start);
        let (now, wall) = later(60.0);
        assert_eq!(plow.tend(now, wall, &clock(0.6), Some(BAND)), None);
        assert!(plow.cleared(&clock(0.6)).reach < 0.1);
        // The weather is put back before its moment: over, and the
        // bottom has its snow again.
        let mut plow = crossing(start);
        let (now, wall) = later(0.6);
        assert_eq!(plow.tend(now, wall, &clock(-30.0), Some(BAND)), None);
        assert_eq!(plow.look(now, BAND), None);
        assert_eq!(plow.cleared(&clock(-30.0)), all(0.0, 0.0));
        // One kept somewhere for a picture stays however long it is
        // until the picture is taken, but not in a window that cannot
        // show it.
        let mut plow = Plow::default();
        plow.send(start, &after(500.0), Some(0.5));
        let (now, wall) = later(60.0);
        assert_eq!(plow.tend(now, wall, &after(560.0), Some(BAND)), None);
        assert!(plow.look(now, BAND).is_some());
        assert_eq!(plow.tend(now, wall, &after(560.0), None), None);
        assert_eq!(plow.look(now, BAND), None);
    }

    #[test]
    fn cut_short_it_has_cleared_the_bottom_as_far_as_its_blade_got_and_no_further() {
        let start = Instant::now();
        let clock = |since: f64| after(moment() + since);
        // A third of the way across (six seconds in), the window is
        // covered: a change of Space is enough.
        let mut plow = Plow::default();
        let mut blade = 0.0;
        for tenth in 0..=60 {
            let since = f64::from(tenth) / 10.0;
            let now = start + secs(since);
            assert!(plow.tend(now, None, &clock(since), Some(BAND)).is_some());
            blade = plow.look(now, BAND).unwrap().cleared();
        }
        assert!((860.0..940.0).contains(&blade), "{blade}");
        let covered = start + secs(6.05);
        assert_eq!(plow.tend(covered, None, &clock(6.0), None), None);
        // What the plow got to is clear from its moment on; the rest has
        // lain since before it, which here is since it began to snow.
        let part = Cleared {
            since: moment(),
            before: 0.0,
            reach: blade / 2600.0,
        };
        assert_eq!(plow.cleared(&clock(6.0)), part);
        // So the first third of the bottom is bare and the rest as deep
        // as it was, column for column.
        let lie = drift::Lie::along_the_bottom(WINDOW, 62.0, 2.0).unwrap();
        let heights = |plow: &Plow, clock: &Clock| {
            let cleared = plow.cleared(clock);
            let passed = lie.behind(cleared.reach * 2600.0);
            let deep = |since: f64| drift::bank(drift::lying(clock, since), lie.deepest);
            let (behind, ahead) = (deep(cleared.since), deep(cleared.before));
            let deep = |index: usize| if index < passed { behind } else { ahead };
            (passed, lie.heights(deep, &[]))
        };
        let untouched = lie.heights(
            |_| drift::bank(drift::lying(&clock(6.0), 0.0), lie.deepest),
            &[],
        );
        let (passed, now) = heights(&plow, &clock(6.0));
        assert_eq!(passed, (blade / 4.0) as usize);
        assert!((215..235).contains(&passed), "{passed}");
        assert!(now[..passed].iter().all(|high| *high == 0));
        assert_eq!(now[passed..], untouched[passed..]);
        assert!(now[passed..].iter().all(|high| *high >= 2), "{now:?}");
        // Uncovered again, no plow stands there, none sets out a second
        // time for that storm, and nothing asks for a frame.
        for since in [6.2, 8.0, 18.5, 60.0, 600.0] {
            let now = start + secs(since);
            assert_eq!(plow.tend(now, None, &clock(since), Some(BAND)), None);
            assert_eq!(plow.look(now, BAND), None);
            assert_eq!(plow.cleared(&clock(since)), part);
        }
        // What was ahead of it melts by itself: minutes later there is
        // less of it than there was, and still more than behind the line.
        let (_, later) = heights(&plow, &clock(240.0));
        let sum = |heights: &[u8]| heights.iter().map(|high| u32::from(*high)).sum::<u32>();
        assert!(sum(&later[passed..]) < sum(&now[passed..]));
        assert!(sum(&later[passed..]) / 2 > sum(&later[..passed]));
        // The next storm's plow clears all of it again.
        let following = storms(CALM, 60)[1].ends() + AFTER;
        let began = start + secs(4000.0);
        for half in 0..36 {
            let since = f64::from(half) / 2.0;
            let then = after(following + 0.5 + since);
            assert!(
                plow.tend(began + secs(since), None, &then, Some(BAND))
                    .is_some()
            );
        }
        let across = began + CROSSING;
        assert_eq!(
            plow.tend(across, None, &after(following + 18.5), Some(BAND)),
            None
        );
        assert_eq!(
            plow.cleared(&after(following + 18.5)),
            all(following, moment())
        );
        // A plow that knows nothing of the cut (the app was opened
        // again) has the bottom clear from the moment on, as the weather
        // alone says.
        let fresh = Plow::default();
        assert_eq!(fresh.cleared(&clock(60.0)), all(moment(), 0.0));
    }

    #[test]
    fn the_bottom_is_clear_behind_it_as_it_goes_and_stays_so_after() {
        let start = Instant::now();
        let storm = storms(CALM, 40)[0];
        // Until its moment the bottom has what the windows have.
        let mut plow = Plow::default();
        let before = after(moment() - 0.1);
        assert_eq!(plow.tend(start, None, &before, Some(BAND)), None);
        assert_eq!(plow.cleared(&before), all(0.0, 0.0));
        assert!(drift::lying(&before, 0.0) > 2.0);
        // While it crosses, what lies ahead of it is still what the
        // storm left, and how far it has cleared is where its blade is:
        // nothing at first, then steadily more, all of it at the end.
        let mut was = f32::MIN;
        for tenth in 0..180 {
            let since = f64::from(tenth) / 10.0;
            let (now, clock) = (start + secs(since), after(moment() + since));
            assert!(
                plow.tend(now, None, &clock, Some(BAND)).is_some(),
                "after {since}"
            );
            let look = plow.look(now, BAND).unwrap();
            assert!(look.cleared() > was && look.cleared() > look.x);
            was = look.cleared();
            let cleared = plow.cleared(&clock);
            assert_eq!((cleared.since, cleared.before), (moment(), 0.0));
            assert_eq!(cleared.reach, (was / 2600.0).clamp(0.0, 1.0));
            if tenth == 0 {
                assert!(look.cleared() <= 0.0, "{look:?}");
            }
        }
        assert!(was > 2500.0, "{was}");
        // Once it is across, the bottom has only what has fallen since
        // its moment: next to nothing yet, and for minutes after less than the
        // windows.
        let (now, clock) = (start + CROSSING, after(moment() + 18.0));
        assert_eq!(plow.tend(now, None, &clock, Some(BAND)), None);
        assert_eq!(plow.look(now, BAND), None);
        assert_eq!(plow.cleared(&clock), all(moment(), 0.0));
        assert!(drift::lying(&clock, moment()) < 0.1);
        assert!(drift::lying(&clock, 0.0) > 2.0);
        for minutes in [1.0, 5.0, 15.0] {
            let clock = after(moment() + minutes * 60.0);
            assert_eq!(plow.cleared(&clock), all(moment(), 0.0));
            let (bottom, windows) = (drift::lying(&clock, moment()), drift::lying(&clock, 0.0));
            assert!(bottom < windows - 0.02, "{bottom} {windows}");
        }
        // It is so with no plow there to remember it (the app was opened
        // again): it goes by the weather alone.
        let fresh = Plow::default();
        assert_eq!(fresh.cleared(&after(moment() + 60.0)), all(moment(), 0.0));
        // Long after, the clearing no longer tells; and the next storm's
        // plow clears it anew.
        let long_after = fresh.cleared(&after(moment() + drift::BACK + 3700.0));
        assert!(long_after.since == 0.0 || long_after.since > moment());
        let next = storms(CALM, 60)[1].ends() + AFTER;
        assert_eq!(fresh.cleared(&after(next + 5.0)).since, next);
        assert!(storm.ends() < moment());
    }

    #[test]
    fn nothing_of_it_happens_while_it_does_not_snow() {
        // Out of season, or with the snow turned off, the weather stands
        // still and the plow is stopped: at no moment of a storm and the
        // hour after it does one set out or is one drawn.
        let now = Instant::now();
        let storm = storms(CALM, 40)[0];
        let mut plow = Plow::default();
        for sec in 0..4000 {
            let clock = after(storm.begins + f64::from(sec));
            assert_eq!(plow.tend(now, None, &clock, None), None, "at {sec}");
            assert_eq!(plow.look(now, BAND), None);
        }
        assert_eq!(
            plow.describe(now, &after(moment()), Some("Snow is off"), BAND),
            "plow: none: Snow is off"
        );
        // One sent across is stopped too.
        plow.send(now, &after(100.0), None);
        assert_eq!(plow.tend(now, None, &after(100.0), None), None);
        assert_eq!(plow.look(now, BAND), None);
    }

    #[test]
    fn it_takes_eighteen_seconds_along_the_bottom_edge_out_of_sight_at_both_ends() {
        let now = Instant::now();
        let mut plow = Plow::default();
        plow.send(now, &after(100.0), None);
        let look = |plow: &Plow, ms: u64| plow.look(now + Duration::from_millis(ms), BAND);
        // Its pixels are the drift's, four to one of its own here; it
        // stands on the bottom edge all the way.
        let first = look(&plow, 0).unwrap();
        let (wide, high) = ((WIDTH * 4) as f32, (HEIGHT * 4) as f32);
        assert_eq!((first.pixel, first.x, first.y), (4, -wide, 1600.0 - high));
        assert_eq!(first.place(), ((-wide, 1600.0 - high), (wide, high)));
        // Steadily across: as far in each second as in any other, to one
        // of its own pixels, and never a part of one.
        let xs: Vec<f32> = (0..18)
            .map(|sec| look(&plow, sec * 1000).unwrap().x)
            .collect();
        for pair in xs.windows(2) {
            assert!((pair[1] - pair[0] - (2600.0 + wide) / 18.0).abs() <= 4.0);
        }
        for ms in (0..18_000).step_by(7) {
            let at = look(&plow, ms).unwrap();
            assert_eq!(at.x.rem_euclid(4.0), 0.0, "{at:?}");
            assert_eq!(at.y, first.y);
        }
        let last = look(&plow, 17_999).unwrap();
        assert!(last.x > 2600.0 - 5.0, "{last:?}");
        assert_eq!(look(&plow, 18_000), None);
        // Its frames follow the clock.
        let frames: Vec<usize> = (0..5)
            .map(|n| look(&plow, n * 160).unwrap().frame)
            .collect();
        assert_eq!(frames, [0, 1, 0, 1, 0]);
        assert_eq!(look(&plow, 159).unwrap().frame, 0);
        // Kept somewhere for a picture, it stays there; put away, it is
        // gone, and the bottom is as the weather has it.
        plow.send(now, &after(100.0), Some(0.5));
        let held = look(&plow, 0).unwrap();
        assert_eq!(look(&plow, 60_000), Some(held));
        assert_eq!(held.x + wide / 2.0, 1300.0);
        plow.away();
        assert_eq!(look(&plow, 0), None);
        assert_eq!(plow.cleared(&after(100.0)), all(0.0, 0.0));
        // Sent across and gone, the bottom stays clear from then on.
        plow.send(now, &after(100.0), None);
        for half in 1..36 {
            let since = f64::from(half) / 2.0;
            let on = plow.tend(now + secs(since), None, &after(100.0 + since), Some(BAND));
            assert!(on.is_some());
        }
        assert_eq!(
            plow.tend(now + CROSSING, None, &after(118.0), Some(BAND)),
            None
        );
        assert_eq!(plow.cleared(&after(118.0)), all(100.0, 0.0));
        // In a window with no room there is nothing to draw.
        plow.send(now, &after(100.0), Some(0.5));
        let nowhere = Band {
            viewport: (0, 0),
            ..BAND
        };
        assert_eq!(plow.look(now, nowhere), None);
        // At one pixel to a point it is half as many pixels.
        let plain = Band {
            viewport: (1300, 800),
            room: 31.0,
            scale: 1.0,
        };
        assert_eq!(plow.look(now, plain).unwrap().pixel, 2);
        // Kept nowhere that is a place, it is at the start, and nothing
        // breaks.
        plow.send(now, &after(100.0), Some(f32::NAN));
        assert_eq!(look(&plow, 0), Some(first));
        assert_eq!(plow.tend(now, None, &after(100.0), Some(BAND)), None);
        for beyond in [f32::INFINITY, f32::NEG_INFINITY, -3.0, 7.0] {
            plow.send(now, &after(100.0), Some(beyond));
            assert!(look(&plow, 0).is_some());
        }
    }

    #[test]
    fn it_is_as_large_as_the_band_has_room_for_and_where_there_is_none_it_does_not_drive() {
        // At two pixels to a point the drift's pixels are four across,
        // and it is eleven of its own high, with half of one free over
        // its roof: forty-six pixels of band for it at full size, less
        // for it smaller, and under twenty-three it does not fit.
        for (room, pixel) in [
            (200.0, Some(4)),
            (62.0, Some(4)),
            (46.0, Some(4)),
            (45.9, Some(3)),
            (34.5, Some(3)),
            (34.4, Some(2)),
            (23.0, Some(2)),
            (22.9, None),
            (8.0, None),
            (0.0, None),
            (-5.0, None),
        ] {
            assert_eq!(band(room).pixel(), pixel, "{room}");
        }
        assert_eq!(band(0.0).needs(), 23.0);
        // At one to a point: two across, or one.
        let plain = |room: f32| Band {
            viewport: (1300, 800),
            room,
            scale: 1.0,
        };
        assert_eq!(plain(31.0).pixel(), Some(2));
        assert_eq!(plain(22.9).pixel(), Some(1));
        assert_eq!(plain(11.4).pixel(), None);
        // Wherever it is on its way and whatever the band, all of it is
        // in the band: its wheels on the bottom edge, its roof below
        // what the band is under.
        let now = Instant::now();
        let mut plow = Plow::default();
        for scale in [1.0, 1.5, 2.0, 3.0] {
            for tenth in 0..800 {
                let room = tenth as f32 / 10.0 * scale;
                let band = Band {
                    viewport: (2000, 1200),
                    room,
                    scale,
                };
                for along in [0.0, 0.3, 0.77, 1.0] {
                    plow.send(now, &after(100.0), Some(along));
                    let Some(look) = plow.look(now, band) else {
                        assert!(room < band.needs(), "{scale} {room}");
                        continue;
                    };
                    let ((_, top), (wide, high)) = look.place();
                    assert_eq!(top + high, 1200.0);
                    assert!(top > 1200.0 - room, "{scale} {room}: {look:?}");
                    assert_eq!(
                        (wide, high),
                        ((30 * look.pixel) as f32, (11 * look.pixel) as f32)
                    );
                    let usual = pixel(scale);
                    assert!(look.pixel <= usual && look.pixel >= usual.div_ceil(2));
                }
            }
        }
        // Its moment comes in a band too low for it: it does not set
        // out, nothing is drawn and nothing asked for, and none of the
        // bottom is cleared. What lies there has lain since before.
        let low = band(20.0);
        let mut plow = Plow::default();
        let clock = after(moment() + 0.2);
        assert_eq!(plow.tend(now, None, &clock, Some(low)), None);
        assert_eq!(plow.look(now, low), None);
        let none = Cleared {
            since: moment(),
            before: 0.0,
            reach: 0.0,
        };
        assert_eq!(plow.cleared(&clock), none);
        // The window is made larger a second later: that storm's plow
        // does not come after all.
        let clock = after(moment() + 1.2);
        assert_eq!(plow.tend(now + secs(1.0), None, &clock, Some(BAND)), None);
        assert_eq!(plow.cleared(&clock), none);
        let says = plow.describe(now, &after(moment() + 30.0), None, low);
        assert_eq!(
            says,
            "plow: none, last was due 30s of fall ago and did not drive: no room; no room for it now: the band under the windows is 10.0 points high and it needs 11.5"
        );
        // The band is made too low while it crosses: it is over where
        // it was, like one the window was covered on.
        let mut plow = crossing(now);
        let clock = after(moment() + 2.0);
        assert!(
            plow.tend(now + secs(1.3), None, &clock, Some(band(40.0)))
                .is_some()
        );
        assert_eq!(plow.look(now + secs(1.3), band(40.0)).unwrap().pixel, 3);
        assert_eq!(plow.tend(now + secs(2.0), None, &clock, Some(low)), None);
        let cleared = plow.cleared(&clock);
        assert!(cleared.reach > 0.05 && cleared.reach < 0.3, "{cleared:?}");
    }

    #[test]
    fn it_asks_to_be_drawn_again_only_when_it_has_moved() {
        // From setting out to the far side, drawn only when it asks to
        // be: every time, it has gone on by one of its own pixels at the
        // least; and where it asks for more than the shortest wait, it
        // was where it had been until just before.
        for band in [
            BAND,
            // A narrow window, where it goes slowly, and a wide one.
            Band {
                viewport: (900, 600),
                room: 31.0,
                scale: 1.0,
            },
            Band {
                viewport: (6000, 3000),
                room: 62.0,
                scale: 2.0,
            },
        ] {
            let start = Instant::now();
            let mut plow = Plow::default();
            let mut now = start;
            let mut looks = Vec::new();
            loop {
                let since = now.duration_since(start).as_secs_f64();
                let clock = after(moment() + since);
                let Some(next) = plow.tend(now, None, &clock, Some(band)) else {
                    break;
                };
                let look = plow.look(now, band).unwrap();
                assert!(next >= now + FRAME && next <= now + Duration::from_millis(161));
                if next > now + FRAME {
                    let just_before = next - Duration::from_millis(1);
                    let then = plow.look(just_before, band).unwrap();
                    assert_eq!(then.x, look.x);
                }
                if next < start + CROSSING {
                    assert_ne!(plow.look(next, band), Some(look));
                }
                looks.push(look);
                now = next;
            }
            assert_eq!(now.duration_since(start).as_secs(), 18);
            // No look twice: no frame was for nothing.
            assert!(looks.windows(2).all(|pair| pair[0] != pair[1]));
            // One for each pixel of the way, or where it goes faster
            // than that can be drawn, one each sixtieth of a second or
            // so: and no more.
            let pixel = band.pixel().unwrap();
            let steps = (band.viewport.0 / pixel) as usize + WIDTH;
            let most = steps.min(18_000 / 16);
            assert!(looks.len() > most * 9 / 10, "{}", looks.len());
            assert!(looks.len() <= most + 1, "{} {most}", looks.len());
        }
        // (In the narrow window that is some twenty-five a second, and
        // in this one under forty: fewer than a screen draws.) And when
        // it is not crossing, none.
        let mut plow = Plow::default();
        let now = Instant::now();
        assert_eq!(
            plow.tend(now, None, &after(moment() - 5.0), Some(BAND)),
            None
        );
        assert_eq!(
            plow.tend(now, None, &after(moment() + 50.0), Some(BAND)),
            None
        );
    }

    /// What the queue is told while one visitor or another is on.
    fn on(act: Act) -> Facts {
        let mut facts = Facts::default();
        facts.on[act.index()] = true;
        facts
    }

    #[test]
    fn due_while_something_else_is_on_it_waits_its_turn_and_the_bank_lies_until_it_drives() {
        let start = Instant::now();
        let mut turns = Turns::default();
        let mut plow = Plow::default();
        let clock = |since: f64| after(moment() + since);
        // A reindeer is crossing at the plow's moment: no plow sets out,
        // it asks for no frame, and the bank lies as the storm left it.
        turns.tend(start, &on(Act::Reindeer));
        let next = plow.tend_in_turn(start, None, &clock(0.0), Some(BAND), &mut turns);
        assert_eq!(next, None);
        assert!(!plow.driving() && turns.waits(Act::Plow));
        for since in [0.5, 1.0, 4.0, 9.0] {
            let now = start + secs(since);
            turns.tend(now, &on(Act::Reindeer));
            let next = plow.tend_in_turn(now, None, &clock(since), Some(BAND), &mut turns);
            assert_eq!(next, None, "{since}");
            assert_eq!(plow.look(now, BAND), None);
            assert_eq!(plow.cleared(&clock(since)), all(0.0, 0.0));
            assert!(drift::lying(&clock(since), 0.0) > 2.0);
            assert_eq!(
                plow.describe(now, &clock(since), None, BAND),
                "plow: none, waiting for its turn"
            );
        }
        // The reindeer has gone: the pause, and then the plow is let go
        // and sets out, half a minute and more after its moment.
        let gone = start + secs(10.0);
        let wake = match turns.settle(gone, &Facts::default()) {
            Next::At(wake) => wake,
            next => panic!("{next:?}"),
        };
        let pause = wake.duration_since(gone).as_secs_f64();
        assert!(
            (turns::PAUSE.0..=turns::PAUSE.1).contains(&pause),
            "{pause}"
        );
        let late = 10.0 + pause;
        turns.tend(wake, &Facts::default());
        let next = plow.tend_in_turn(wake, None, &clock(late), Some(BAND), &mut turns);
        assert!(next.is_some() && plow.driving() && !turns.waits(Act::Plow));
        assert_eq!(turns.settle(wake, &on(Act::Plow)), Next::Nothing);
        // The bottom is clear from when it set out, behind its blade as
        // it goes: not from the moment it had to let pass.
        let mut was = f32::MIN;
        for tenth in 1..180 {
            let since = f64::from(tenth) / 10.0;
            let now = wake + secs(since);
            let then = clock(late + since);
            assert!(
                plow.tend_in_turn(now, None, &then, Some(BAND), &mut turns)
                    .is_some()
            );
            let cleared = plow.cleared(&then);
            assert_eq!((cleared.since, cleared.before), (moment() + late, 0.0));
            assert!(cleared.reach >= was && cleared.reach <= 1.0);
            was = cleared.reach;
        }
        assert!(was > 0.95, "{was}");
        let across = wake + CROSSING;
        let then = clock(late + 18.0);
        assert_eq!(
            plow.tend_in_turn(across, None, &then, Some(BAND), &mut turns),
            None
        );
        assert_eq!(plow.cleared(&then), all(moment() + late, 0.0));
        // It does not come a second time for that storm.
        for since in [19.0, 60.0, 600.0] {
            let now = wake + secs(since);
            let then = clock(late + since);
            turns.tend(now, &Facts::default());
            assert_eq!(
                plow.tend_in_turn(now, None, &then, Some(BAND), &mut turns),
                None
            );
            assert_eq!(plow.cleared(&then), all(moment() + late, 0.0));
        }
        let line = plow.describe(wake + secs(60.0), &clock(late + 60.0), None, BAND);
        assert_eq!(line, "plow: none, last set out 60s of fall ago");
        // One a test's step has fall due waits the same way, and the
        // bottom is clear from when it drove.
        let mut turns = Turns::default();
        let mut plow = Plow::default();
        turns.tend(start, &on(Act::Elf));
        plow.book(start, &after(100.0), &mut turns);
        assert!(!plow.driving() && turns.waits(Act::Plow));
        let wake = match turns.settle(start + secs(4.0), &Facts::default()) {
            Next::At(wake) => wake,
            next => panic!("{next:?}"),
        };
        turns.tend(wake, &Facts::default());
        let next = plow.tend_in_turn(wake, None, &after(150.0), Some(BAND), &mut turns);
        assert!(next.is_some() && plow.driving());
        assert_eq!(plow.cleared(&after(150.0)).since, 150.0);
    }

    #[test]
    fn a_fox_that_waits_for_the_bank_goes_first_and_the_plow_drives_after_it() {
        let start = Instant::now();
        let mut turns = Turns::default();
        let mut plow = Plow::default();
        let clock = |since: f64| after(moment() + since);
        // A reindeer is crossing; the fox of this storm falls due, and then
        // the plow's moment comes: both wait.
        turns.tend(start, &on(Act::Reindeer));
        assert_eq!(turns.due(Act::Fox, start), Word::Wait);
        plow.tend_in_turn(start, None, &clock(0.0), Some(BAND), &mut turns);
        assert!(turns.waits(Act::Plow) && turns.waits(Act::Fox));
        // The reindeer has gone: after the pause the fox is let go, and
        // the plow waits on, its bank lying.
        let wake = match turns.settle(start + secs(10.0), &Facts::default()) {
            Next::At(wake) => wake,
            next => panic!("{next:?}"),
        };
        let late = wake.duration_since(start).as_secs_f64();
        turns.tend(wake, &Facts::default());
        plow.tend_in_turn(wake, None, &clock(late), Some(BAND), &mut turns);
        assert_eq!(turns.word(Act::Fox), Word::Go);
        assert!(!plow.driving() && turns.waits(Act::Plow));
        assert_eq!(plow.cleared(&clock(late)), all(0.0, 0.0));
        // The fox dives, and is gone for as long as it may be at the most;
        // then the pause, and the plow drives, the bank still there for it.
        let gone = wake + secs(Act::Fox.longest());
        for since in [1.0, 10.0, Act::Fox.longest() - 0.1] {
            let now = wake + secs(since);
            turns.tend(now, &on(Act::Fox));
            plow.tend_in_turn(now, None, &clock(late + since), Some(BAND), &mut turns);
            assert!(!plow.driving() && turns.waits(Act::Plow), "{since}");
        }
        let wake = match turns.settle(gone, &Facts::default()) {
            Next::At(wake) => wake,
            next => panic!("{next:?}"),
        };
        let late = wake.duration_since(start).as_secs_f64();
        assert!(late < 10.0 + 2.0 * turns::PAUSE.1 + Act::Fox.longest() + 1.0);
        assert!(drift::lying(&clock(late), 0.0) > HEAVY);
        turns.tend(wake, &Facts::default());
        let next = plow.tend_in_turn(wake, None, &clock(late), Some(BAND), &mut turns);
        assert!(next.is_some() && plow.driving() && !turns.waits(Act::Plow));
    }

    #[test]
    fn one_that_waits_until_its_bank_has_melted_does_not_come_and_one_unseen_asks_again() {
        let start = Instant::now();
        let clock = |since: f64| after(moment() + since);
        // The queue is never free (a test's steps set one out after
        // another): the plow waits for as long as more lies along the
        // bottom than an ordinary fall leaves, which after this storm is
        // some five minutes. Nothing else ends its wait: the queue does
        // not drop it as it drops the others.
        let mut turns = Turns::default();
        let mut plow = Plow::default();
        let taken = |since: f64| {
            if (since / 5.0) as i64 % 2 == 0 {
                on(Act::Bird)
            } else {
                on(Act::Elf)
            }
        };
        let mut since = 0.0;
        loop {
            let now = start + secs(since);
            turns.tend(now, &taken(since));
            let then = clock(since);
            assert_eq!(
                plow.tend_in_turn(now, None, &then, Some(BAND), &mut turns),
                None
            );
            if !turns.waits(Act::Plow) {
                break;
            }
            assert!(drift::lying(&then, 0.0) > HEAVY, "{since}");
            since += 1.0;
            assert!(since < 3000.0);
        }
        assert!((240.0..turns::WAITS).contains(&since), "{since}");
        assert!(drift::lying(&clock(since), 0.0) <= HEAVY);
        // Then there is nothing to plow: it does not come, when the queue
        // is free either, and nothing was cleared at that moment.
        for later in [since + 100.0, since + 200.0] {
            let now = start + secs(later);
            turns.tend(now, &Facts::default());
            assert_eq!(
                plow.tend_in_turn(now, None, &clock(later), Some(BAND), &mut turns),
                None
            );
            assert!(!plow.driving() && !turns.waits(Act::Plow));
            assert_eq!(plow.cleared(&clock(later)), all(0.0, 0.0));
        }
        let line = plow.describe(start, &clock(since + 200.0), None, BAND);
        assert_eq!(line, "plow: none until a storm has been");
        // The window is covered while one waits: the queue is emptied,
        // and the snow stands still. Seen again, the bank lies as it did,
        // and the plow asks again and has its turn.
        let mut turns = Turns::default();
        let mut plow = Plow::default();
        turns.tend(start, &on(Act::Sleigh));
        plow.tend_in_turn(start, None, &clock(0.0), Some(BAND), &mut turns);
        assert!(turns.waits(Act::Plow));
        let covered = Facts {
            grounded: true,
            ..Facts::default()
        };
        let now = start + secs(3.0);
        turns.tend(now, &covered);
        assert_eq!(
            plow.tend_in_turn(now, None, &clock(3.0), None, &mut turns),
            None
        );
        assert!(!turns.waits(Act::Plow));
        let seen = start + secs(4000.0);
        turns.tend(seen, &Facts::default());
        let next = plow.tend_in_turn(seen, None, &clock(3.1), Some(BAND), &mut turns);
        assert!(next.is_some() && plow.driving());
        assert_eq!(plow.cleared(&clock(3.1)).since, moment() + 3.1);
        // The weather is put back before the moment while one waits: it
        // waits no more.
        let mut turns = Turns::default();
        let mut plow = Plow::default();
        turns.tend(start, &on(Act::Sleigh));
        plow.tend_in_turn(start, None, &clock(0.0), Some(BAND), &mut turns);
        assert!(turns.waits(Act::Plow));
        plow.tend_in_turn(start, None, &clock(-30.0), Some(BAND), &mut turns);
        assert!(!turns.waits(Act::Plow));
        turns.tend(start + secs(100.0), &Facts::default());
        let now = start + secs(100.0);
        assert_eq!(
            plow.tend_in_turn(now, None, &clock(-20.0), Some(BAND), &mut turns),
            None
        );
        assert!(!plow.driving());
    }

    #[test]
    fn what_lies_ahead_of_the_next_storms_plow_has_lain_since_the_last_drove_or_since_before() {
        let start = Instant::now();
        let (first, second) = (moment(), storms(CALM, 60)[1].ends() + AFTER);
        for came in [true, false] {
            // At the first storm's moment something else is on.
            let mut turns = Turns::default();
            let mut plow = Plow::default();
            turns.tend(start, &on(Act::Reindeer));
            plow.tend_in_turn(start, None, &after(first), Some(BAND), &mut turns);
            assert!(turns.waits(Act::Plow));
            let mut since = 0.0;
            if came {
                // A hundred seconds on it has its turn, and crosses.
                since = 100.0;
                let mut turns = Turns::default();
                while since == 100.0 || plow.driving() {
                    let (now, clock) = (start + secs(since), after(first + since));
                    plow.tend_in_turn(now, None, &clock, Some(BAND), &mut turns);
                    since += 0.5;
                }
            } else {
                // It never does: its bank melts while it waits.
                while turns.waits(Act::Plow) {
                    since += 1.0;
                    let taken = if (since / 5.0) as i64 % 2 == 0 {
                        Act::Bird
                    } else {
                        Act::Elf
                    };
                    let (now, clock) = (start + secs(since), after(first + since));
                    turns.tend(now, &on(taken));
                    plow.tend_in_turn(now, None, &clock, Some(BAND), &mut turns);
                }
            }
            assert!(!plow.driving());
            // The next storm's plow sets out at its own moment. Ahead of
            // its blade the snow has lain since the last one drove, late
            // as it was, or since before that if it never came: not since
            // the moment the weather alone would say.
            let mut turns = Turns::default();
            let now = start + secs(second - first);
            let next = plow.tend_in_turn(now, None, &after(second), Some(BAND), &mut turns);
            assert!(next.is_some() && plow.driving());
            let clock = after(second + 0.2);
            plow.tend_in_turn(now + secs(0.2), None, &clock, Some(BAND), &mut turns);
            let cleared = plow.cleared(&clock);
            let before = if came { first + 100.0 } else { 0.0 };
            assert_eq!((cleared.since, cleared.before), (second, before));
        }
    }

    #[test]
    fn it_says_where_it_is_or_when_it_is_due() {
        let now = Instant::now();
        let storm = storms(CALM, 40)[0];
        let mut plow = Plow::default();
        let says = |plow: &Plow, at: f64| plow.describe(now, &after(at), None, BAND);
        assert_eq!(says(&plow, 100.0), "plow: none until a storm has been");
        assert_eq!(says(&plow, storm.ends()), "plow: none, next in 10s of fall");
        assert_eq!(
            says(&plow, moment() + 3.0),
            "plow: none, last set out 3s of fall ago"
        );
        // Where there is no room for it, that is said as well.
        assert_eq!(
            plow.describe(now, &after(100.0), None, band(20.0)),
            "plow: none until a storm has been; no room for it now: the band under the windows is 10.0 points high and it needs 11.5"
        );
        plow.tend(now, None, &after(moment()), Some(BAND));
        let line = says(&plow, moment());
        assert_eq!(
            line,
            "plow: crossing along=0.00 at=-60,778 size=60x22 cleared_to=-4 frame=0"
        );
        // Cut short: how far it got.
        for tenth in 1..=60 {
            let since = f64::from(tenth) / 10.0;
            plow.tend(
                now + secs(since),
                None,
                &after(moment() + since),
                Some(BAND),
            );
        }
        plow.tend(now + secs(6.1), None, &after(moment() + 6.0), None);
        assert_eq!(
            says(&plow, moment() + 40.0),
            "plow: none, last set out 40s of fall ago and was cut short 34% of the way across"
        );
        plow.send(now, &after(100.0), Some(0.5));
        let line = says(&plow, 100.0);
        assert!(
            line.starts_with("plow: crossing along=0.50 (held) at=620,778 "),
            "{line}"
        );
    }

    #[test]
    fn every_frame_is_as_large_as_it_says_and_of_the_palettes_colours() {
        assert_eq!((WIDTH, HEIGHT, art::FRAME_MS), (30, 11, 160));
        assert_eq!(art::FRAMES.len(), 2);
        for (index, frame) in art::FRAMES.iter().enumerate() {
            assert_eq!(frame.len(), HEIGHT);
            for row in frame {
                assert_eq!(row.len(), WIDTH, "frame {index}: {row}");
                assert!(
                    row.chars()
                        .all(|c| c == '.' || art::PALETTE.iter().any(|(key, _)| *key == c)),
                    "frame {index}: {row}"
                );
            }
            // It stands on its last row: wheels and blade come down to it.
            // And it is as high as its picture: the lamp on its roof is in
            // the first row, with no row of nothing over it to take room
            // in the band.
            assert!(frame[HEIGHT - 1].contains("kkkk"));
            assert!(frame[0].chars().any(|c| c != '.'));
            // Behind the foot of its blade there is no snow, only before
            // it.
            for row in frame {
                assert!(!row[..art::BLADE - 2].contains('w'), "frame {index}: {row}");
            }
            assert!(frame[HEIGHT - 1][art::BLADE..].contains('w'));
        }
        // No colour twice, and none that no frame uses.
        for (index, (key, _)) in art::PALETTE.iter().enumerate() {
            assert!(art::PALETTE[..index].iter().all(|(other, _)| other != key));
            let used = |frame: &art::Frame| frame.iter().any(|row| row.contains(*key));
            assert!(art::FRAMES.iter().any(used), "{key}");
        }
        // The pictures are the frames, pixel for pixel, and differ (it
        // moves) and come round.
        let rgba = picture(0);
        assert_eq!(rgba.len(), WIDTH * HEIGHT * 4);
        let at = |x: usize, y: usize| -> [u8; 4] {
            rgba[(y * WIDTH + x) * 4..][..4].try_into().unwrap()
        };
        assert_eq!(at(0, 0), [0, 0, 0, 0]);
        assert_eq!(at(15, 0), [0xff, 0xd9, 0x5c, 0xff]);
        assert_eq!(at(1, 7), [0xd9, 0x3b, 0x3f, 0xff]);
        assert_ne!(picture(0), picture(1));
        assert_eq!(picture(0), picture(2));
    }
}
