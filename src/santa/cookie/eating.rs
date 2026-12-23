//! What happens when a cookie is clicked: it is eaten in three bites, a good
//! third of a second apart, each of which leaves the marks of teeth and a few
//! crumbs that fall; then its name comes up under where it was, as a gift's
//! does (see `gift::opening`), with "NEW" the first time, and goes again. All
//! of it takes four seconds, less than a present takes to open. Everything is
//! worked out from the plan and the time since the click.
//!
//! It is drawn as a picture of its own with the cookie standing where it stood
//! and as large as it was. One that floated is eaten in mid-air, and its shadow
//! grows less with it.

use std::time::Duration;

use super::{COOKIES, Cookie};
use crate::santa::{
    chance,
    gift::{
        OUTLINE, colour,
        opening::{Area, BADGE, Frame, Shade, Wants, dragged, name_tag_size},
    },
    present,
};

/// How large the picture is, in pixels as large as the cookie's, with room
/// about it for the crumbs; and where in it the picture is of the cookie as it
/// lay there.
pub const WIDTH: usize = 60;
pub const HEIGHT: usize = 84;
pub const COOKIE_AT: (i32, i32) = ((WIDTH - present::WIDTH) as i32 / 2, 8);

/// When each bite is taken, in milliseconds after the click.
const BITES: [u64; 3] = [0, 360, 720];
/// How much of the cookie is gone after each, at the least; and as a share of
/// it, how much of its shadow is left.
const GONE: [f64; 3] = [0.28, 0.6, 1.0];
const SHADED: [f32; 4] = [1.0, 0.8, 0.5, 0.0];
/// How long the crumbs of one fall, at the most, and how many there are.
const FALLS: u64 = 700;
const CRUMBS: usize = 7;
/// How long the cookie is pulled aside by a bite.
const TUGS: u64 = 80;
/// When all of it is gone and has come to the ground: from then on nothing
/// moves until its name goes.
const STILL: u64 = BITES[2] + FALLS;
const NAMED: u64 = 900;
/// When the name fades, and when that is over.
const FADES: u64 = 3700;
const ENDS: u64 = 4000;

/// How long all of it takes, from the click.
pub const EATEN: Duration = Duration::from_millis(ENDS);
/// How long after the click its name comes up, when the pet speaks of it.
pub const NAMED_AT: Duration = Duration::from_millis(NAMED);
/// For so long a click where the cookie is, or was a moment ago, was meant for
/// it.
pub const CHEWED: Duration = Duration::from_millis(BITES[2] + 300);

/// One cookie eaten: which it is, in `COOKIES`, what the bites and the
/// crumbs are drawn from, and what is left of it after none of the bites, one
/// and so on.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub seed: u64,
    pub cookie: usize,
    left: [Left; BITES.len() + 1],
    /// Where the mouth was at each bite but the last, from the top-left corner
    /// of the cookie's own picture, in its pixels.
    mouths: [(f64, f64); BITES.len() - 1],
}

fn ms(time: Duration) -> u64 {
    time.as_millis().min(u128::from(u64::MAX)) as u64
}

/// A cookie, or what is left of it: the colour of each of its pixels, row by
/// row.
#[derive(Clone, Debug, PartialEq)]
struct Left {
    wide: i32,
    high: i32,
    pixels: Vec<Option<[u8; 3]>>,
}

const BESIDE: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

impl Left {
    fn whole(cookie: &Cookie) -> Left {
        let rows = cookie.rows;
        Left {
            wide: rows.first().map_or(0, |row| row.len()) as i32,
            high: rows.len() as i32,
            pixels: rows
                .iter()
                .flat_map(|row| row.chars().map(colour))
                .collect(),
        }
    }

    fn places(&self) -> impl Iterator<Item = (i32, i32)> + use<> {
        let (wide, high) = (self.wide, self.high);
        (0..high).flat_map(move |y| (0..wide).map(move |x| (x, y)))
    }

    fn at(&self, (x, y): (i32, i32)) -> Option<[u8; 3]> {
        if !(0..self.wide).contains(&x) || !(0..self.high).contains(&y) {
            return None;
        }
        self.pixels[(y * self.wide + x) as usize]
    }

    fn put(&mut self, (x, y): (i32, i32), rgb: Option<[u8; 3]>) {
        self.pixels[(y * self.wide + x) as usize] = rgb;
    }

    /// Whether there is some of the cookie itself there, not only its outline.
    fn dough(&self, at: (i32, i32)) -> bool {
        self.at(at).is_some_and(|rgb| rgb != OUTLINE)
    }

    /// Just outside the part of it that is furthest that way.
    fn furthest(&self, (dx, dy): (f64, f64)) -> Option<(f64, f64)> {
        let far = |(x, y): &(i32, i32)| f64::from(*x) * dx + f64::from(*y) * dy;
        let own = self.places().filter(|at| self.dough(*at));
        let (x, y) = own.max_by(|a, b| far(a).total_cmp(&far(b)))?;
        let out = |at: i32, way: f64| f64::from(at) + 0.5 + 2.0 * way;
        Some((out(x, dx), out(y, dy)))
    }

    fn count(&self) -> usize {
        self.places().filter(|at| self.dough(*at)).count()
    }

    /// Which pixels are of the largest of the pieces it is in; the others come
    /// off with the bite.
    fn largest(&self) -> Vec<bool> {
        let index = |(x, y): (i32, i32)| (y * self.wide + x) as usize;
        let mut seen = vec![false; self.pixels.len()];
        let mut best: Vec<(i32, i32)> = Vec::new();
        for from in self.places().filter(|at| self.dough(*at)) {
            if std::mem::replace(&mut seen[index(from)], true) {
                continue;
            }
            let (mut piece, mut next) = (vec![from], 0);
            while let Some((x, y)) = piece.get(next).copied() {
                next += 1;
                for at in BESIDE.map(|(dx, dy)| (x + dx, y + dy)) {
                    if self.dough(at) && !std::mem::replace(&mut seen[index(at)], true) {
                        piece.push(at);
                    }
                }
            }
            if piece.len() > best.len() {
                best = piece;
            }
        }
        let mut of_it = vec![false; self.pixels.len()];
        best.into_iter().for_each(|at| of_it[index(at)] = true);
        of_it
    }

    /// Whether there is more than a sliver of it there: a piece of it two pixels
    /// across and down.
    fn stout(&self, (x, y): (i32, i32)) -> bool {
        let piece = |left: i32, top: i32| {
            [(0, 0), (1, 0), (0, 1), (1, 1)]
                .iter()
                .all(|(dx, dy)| self.dough((left + dx, top + dy)))
        };
        piece(x, y) || piece(x - 1, y) || piece(x, y - 1) || piece(x - 1, y - 1)
    }

    /// What a bite leaves of it that has its middle there and reaches so far:
    /// each tooth has left a small round mark along its edge.
    fn less(&self, (x, y): (f64, f64), reach: f64) -> Left {
        let mut left = self.clone();
        for at in self.places() {
            let (dx, dy) = (f64::from(at.0) + 0.5 - x, f64::from(at.1) + 0.5 - y);
            let along = dy.atan2(dx) * reach / TOOTH;
            let deep = reach + MARK * (std::f64::consts::PI * along).sin().abs();
            if dx.hypot(dy) < deep {
                left.put(at, None);
            }
        }
        // (No slivers are left where it was thicker: they come off with it.)
        let bitten = left.clone();
        for at in self.places() {
            if bitten.dough(at) && self.stout(at) && !bitten.stout(at) {
                left.put(at, None);
            }
        }
        let largest = left.largest();
        let kept =
            |at: (i32, i32)| left.at(at).is_some() && largest[(at.1 * self.wide + at.0) as usize];
        let mut stay = Vec::with_capacity(self.pixels.len());
        for (x, y) in self.places() {
            // (Of the outline, what still has some of the cookie by it.)
            let near = || (-1..=1).any(|dx| (-1..=1).any(|dy| kept((x + dx, y + dy))));
            let outline = left.at((x, y)) == Some(OUTLINE);
            stay.push(kept((x, y)) || outline && near());
        }
        for (at, stays) in self.places().zip(stay) {
            if !stays {
                left.put(at, None);
            }
        }
        left
    }

    /// The same with the edge of the bite drawn: the crumb of the cookie, which
    /// is seen there, and its outline round that.
    fn edged(mut self, whole: &Left, crumb: [u8; 3]) -> Left {
        let bitten = self.clone();
        for at in self.places() {
            let beside = BESIDE.map(|(dx, dy)| (at.0 + dx, at.1 + dy));
            let open = |at: &(i32, i32)| bitten.at(*at).is_none() && whole.at(*at).is_some();
            if bitten.dough(at) && beside.iter().any(open) {
                self.put(at, Some(crumb));
            } else if open(&at) && beside.iter().any(|at| bitten.dough(*at)) {
                self.put(at, Some(OUTLINE));
            }
        }
        self
    }
}

/// How far apart the marks of two teeth are along the edge of a bite, and how
/// deep each is, in the cookie's pixels.
const TOOTH: f64 = 3.4;
const MARK: f64 = 1.3;

/// What a cookie is like inside, where it was bitten.
fn crumb(cookie: &Cookie) -> [u8; 3] {
    colour(if cookie.chocolate { 'T' } else { 'l' }).unwrap_or(OUTLINE)
}

/// Which ways each bite but the last may come from, the one it does if that is
/// as good as another first, given which side the first is on: from above, one
/// side and then the other, or from below.
fn ways(bite: usize, side: f64) -> [(f64, f64); 4] {
    let (side, across, up) = match bite {
        0 => (side, 0.75, -0.66),
        _ => (-side, 0.94, -0.34),
    };
    [
        (across * side, up),
        (-across * side, up),
        (across * side, -up),
        (-across * side, -up),
    ]
}

/// How much more than it is to a bite may take, as a share of the cookie: from
/// where it would take more (a thin one breaks), it does not come if there is
/// another way.
const TOO_MUCH: f64 = 0.12;

impl Plan {
    /// Each bite takes as much as it is to, whatever the shape of the cookie: it
    /// comes from the part of what is left that is furthest one way (see
    /// `ways`), and reaches as far in as it takes.
    pub fn new(seed: u64, cookie: usize) -> Plan {
        let cookie = cookie % COOKIES.len();
        let whole = Left::whole(&COOKIES[cookie]);
        let mut left = [whole.clone(), whole.clone(), whole.clone(), whole.clone()];
        let mut mouths = [(0.0, 0.0); BITES.len() - 1];
        let all = whole.count() as f64;
        for (bite, mouth) in mouths.iter_mut().enumerate() {
            let before = &left[bite];
            let most = all * (1.0 - GONE[bite]);
            let least = all * (1.0 - GONE[bite] - TOO_MUCH);
            let bitten = ways(bite, side(seed)).map(|way| {
                let mouth = before.furthest(way)?;
                let mut reaches = (0..60).map(|step| 3.0 + 0.5 * f64::from(step));
                let after = reaches.find_map(|reach| {
                    let after = before.less(mouth, reach);
                    (after.count() as f64 <= most).then_some(after)
                });
                Some((mouth, after?))
            });
            // (The first that does not break it, or the one that leaves most.)
            let left_of = |(_, after): &((f64, f64), Left)| (after.count() as f64).min(least);
            let best = (bitten.into_iter().flatten())
                .reduce(|a, b| if left_of(&b) > left_of(&a) { b } else { a });
            let Some((from, after)) = best else { continue };
            *mouth = from;
            left[bite + 1] = after.edged(before, crumb(&COOKIES[cookie]));
        }
        left[BITES.len()].pixels.fill(None);
        Plan {
            seed,
            cookie,
            left,
            mouths,
        }
    }

    fn cookie(&self) -> &'static Cookie {
        &COOKIES[self.cookie]
    }

    /// For tests: what is left of it after so many bites: each pixel, and its
    /// colour.
    #[cfg(test)]
    pub fn left_after(&self, bites: usize) -> Vec<((i32, i32), [u8; 3])> {
        let left = &self.left[bites];
        let pixels = left.places();
        pixels.filter_map(|at| Some((at, left.at(at)?))).collect()
    }

    /// For tests: how deep the marks of the teeth are in the edge of the first
    /// bite, in pixels: how much further from the mouth some of what it took
    /// off was than some of what it left. (Nothing, for a round bite.)
    #[cfg(test)]
    pub fn marks(&self) -> f64 {
        let [whole, bitten, ..] = &self.left;
        let (x, y) = self.mouths[0];
        let far = |at: (i32, i32)| (f64::from(at.0) + 0.5 - x).hypot(f64::from(at.1) + 0.5 - y);
        let left = |at: &(i32, i32)| bitten.dough(*at);
        let off = whole.places().filter(|at| whole.dough(*at) && !left(at));
        // (Those at the edge: a piece that came off with it is far away.)
        let off = off.filter(|(x, y)| BESIDE.iter().any(|(dx, dy)| left(&(x + dx, y + dy))));
        let least = whole
            .places()
            .filter(left)
            .map(far)
            .fold(f64::MAX, f64::min);
        off.map(far).fold(0.0, f64::max) - least
    }

    /// For tests: the crumbs in the air at a moment: which each is, and how far
    /// down the picture it is.
    #[cfg(test)]
    pub fn crumbs(&self, t: u64) -> Vec<(usize, i32)> {
        let (_, y) = present::cookie_inset(self.cookie);
        let y = COOKIE_AT.1 + y as i32;
        let crumbs = crumbs(self, t).into_iter();
        crumbs.map(|crumb| (crumb.nth, y + crumb.at.1)).collect()
    }

    /// For diagnostics.
    pub fn describe(&self) -> String {
        format!("cookie={}", super::step_name(self.cookie))
    }
}

/// Which side the first bite is on: the right, or the left.
fn side(seed: u64) -> f64 {
    if chance(seed, 0, 0xb17e) < 0.5 {
        1.0
    } else {
        -1.0
    }
}

/// Where the cookie lies, or lay, from the middle of its foot, and under it the
/// tag with its name and "NEW" (see `opening::resting`).
pub fn resting(plan: &Plan) -> [Area; 2] {
    let (x, y) = present::cookie_inset(plan.cookie);
    let (x, y) = (
        x as i32 - present::WIDTH as i32 / 2,
        y as i32 - present::HEIGHT as i32,
    );
    let rows = plan.cookie().rows;
    let wide = rows.first().map_or(0, |row| row.len());
    let (x1, foot) = (x + wide as i32, y + rows.len() as i32);
    let (plate, tall) = name_tag_size(plan.cookie().name);
    let left = (x + x1) / 2 - plate as i32 / 2;
    let right = left + (plate + BADGE.0) as i32;
    [
        (x, y, x1, foot),
        (left, foot, right, foot + 1 + tall as i32),
    ]
}

/// How many bites have been taken so long after the click.
fn bites(t: u64) -> usize {
    BITES.iter().filter(|at| t >= **at).count()
}

/// What part of it is under way, for diagnostics.
pub fn part(since: Duration) -> &'static str {
    match ms(since) {
        t if t < STILL => ["whole", "bitten", "bitten twice", "eaten"][bites(t)],
        t if t < FADES => "named",
        t if t < ENDS => "going",
        _ => "over",
    }
}

/// What the picture shows at a moment, as a number (see `opening::moment`):
/// none once it is over.
pub fn moment(since: Duration) -> Option<u64> {
    match ms(since) {
        t if t >= ENDS => None,
        t if t >= STILL => Some(STILL / 33 + 1),
        // (And again at each bite, whenever that is.)
        t => Some((t / 33) | ((bites(t) as u64) << 32)),
    }
}

/// What it asks of the window at a moment (see `opening::wants`).
pub fn wants(since: Duration) -> Wants {
    match ms(since) {
        t if t >= ENDS => Wants::Nothing,
        t if (STILL..FADES).contains(&t) => Wants::At(Duration::from_millis(FADES)),
        _ => Wants::Frames,
    }
}

/// A crumb in the air: which of all it is (for tests), where it is, from the top-left
/// corner of the cookie's own picture, its colour, and whether it is one of the
/// larger.
struct Crumb {
    #[cfg(test)]
    nth: usize,
    at: (i32, i32),
    rgb: [u8; 3],
    large: bool,
}

/// The crumbs in the air at a moment: each begins where something came off with
/// its bite, and has the colour of that.
fn crumbs(plan: &Plan, t: u64) -> Vec<Crumb> {
    let mut all = Vec::new();
    for (bite, from) in BITES.into_iter().enumerate() {
        if !(from..from + FALLS).contains(&t) {
            continue;
        }
        let (before, after) = (&plan.left[bite], &plan.left[bite + 1]);
        let off: Vec<(i32, i32)> = (before.places())
            .filter(|at| before.dough(*at) && !after.dough(*at))
            .collect();
        let secs = (t - from) as f64 / 1000.0;
        for nth in CRUMBS * bite..CRUMBS * (bite + 1) {
            let draw = |of: u64| chance(plan.seed, nth as i64, 0xc7_0000 + of);
            let life = FALLS as f64 / 1000.0 * (0.6 + 0.4 * draw(0));
            let place = (draw(1) * off.len() as f64) as usize;
            let Some(at) = off.get(place).filter(|_| secs < life) else {
                continue;
            };
            let speed = ((draw(2) - 0.5) * 56.0, -10.0 - 30.0 * draw(3));
            let (dx, dy) = dragged(speed, 1.0, 330.0, secs);
            all.push(Crumb {
                #[cfg(test)]
                nth,
                at: (at.0 + dx.round() as i32, at.1 + dy.round() as i32),
                rgb: before.at(*at).unwrap_or(OUTLINE),
                large: draw(4) < 0.5,
            });
        }
    }
    all
}

/// What is to be seen of it so long after the click; none once it is over.
pub fn frame(plan: &Plan, since: Duration) -> Option<Frame> {
    let t = ms(since);
    if t >= ENDS {
        return None;
    }
    let mut rgba = vec![0u8; WIDTH * HEIGHT * 4];
    let mut put = |x: i32, y: i32, [r, g, b]: [u8; 3]| {
        if (0..WIDTH as i32).contains(&x) && (0..HEIGHT as i32).contains(&y) {
            let at = (y as usize * WIDTH + x as usize) * 4;
            rgba[at..at + 4].copy_from_slice(&[r, g, b, 0xff]);
        }
    };
    let (x0, y0) = present::cookie_inset(plan.cookie);
    let (x0, y0) = (COOKIE_AT.0 + x0 as i32, COOKIE_AT.1 + y0 as i32);
    if t < STILL {
        let taken = bites(t);
        let left = &plan.left[taken];
        // (Pulled towards the mouth for a moment as it is bitten.)
        let tug = match taken {
            0 => 0,
            taken if taken < BITES.len() && t < BITES[taken - 1] + TUGS => {
                let middle = f64::from(left.wide) / 2.0;
                (plan.mouths[taken - 1].0 - middle).signum() as i32
            }
            _ => 0,
        };
        for at in left.places() {
            if let Some(rgb) = left.at(at) {
                put(x0 + at.0 + tug, y0 + at.1, rgb);
            }
        }
    }
    for crumb in crumbs(plan, t) {
        let (x, y) = (x0 + crumb.at.0, y0 + crumb.at.1);
        put(x, y, crumb.rgb);
        if crumb.large {
            put(x + 1, y, crumb.rgb);
            put(x, y + 1, crumb.rgb);
            put(x + 1, y + 1, crumb.rgb);
        }
    }
    let faded = t.saturating_sub(FADES) as f32 / (ENDS - FADES) as f32;
    Some(Frame {
        rgba,
        tag: (t >= NAMED).then(|| 3.0 * (1.0 - (t - NAMED) as f32 / 150.0).max(0.0)),
        gift: None,
        up: 0,
        left: 1.0 - faded,
    })
}

/// The shadow under one that floated, given how that was as it was clicked: it
/// grows less with each bite, and goes with the last.
pub fn shadow(was: Shade, since: Duration) -> Shade {
    let t = ms(since);
    let taken = bites(t);
    let (from, to) = (SHADED[taken.max(1) - 1], SHADED[taken]);
    let ago = t - BITES[taken.max(1) - 1];
    let part = from + (to - from) * (ago as f32 / 150.0).min(1.0);
    Shade {
        wide: (was.wide * part.sqrt()).round().max(8.0),
        strong: was.strong * part,
        ..was
    }
}
