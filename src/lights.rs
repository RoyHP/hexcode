//! A strand of small pixel lights along the top of the window, in the
//! months it snows, with the snow turned on.
//!
//! The strand is fixed at points a span apart, all along the title bar,
//! and sags a little between them; a span is hung only where nothing else
//! is, so that it never runs through a label, a tag, the pet or what the
//! pet says. Spans are laid from the window's left edge the same whatever
//! the window's size: a window made wider shows more of them, a bubble
//! coming up takes away those it would touch, and none of them ever moves.
//! What comes and goes by fading (the pet's bubble) has the spans it
//! touches fade out and back with it. Where fewer than two spans in a row
//! are clear there is no strand at all, and with no title bar, or one too
//! low for it, none either.
//!
//! Each bulb brightens and dims, a step at a time and never more than
//! once a second, out of step with its neighbours; and now and then one
//! flickers for a moment as if it were loose. A span's five bulbs go
//! through the same few brightnesses each at its own point in them, and
//! each span at its own pace, so that a span is always one of a few
//! pictures, made once, and drawn as one tile. How every bulb looks is
//! worked out from a seed, the time and the bulbs that are hung, and
//! nothing else.
//!
//! The lights hardly ever ask for a frame of their own. While it is the
//! season, the snow is on and the window can be seen, the snow moves ten
//! times a second (twenty in a storm's wind) and has the window drawn
//! each time: a bulb's change shows at the snow's next step. Only where
//! the flakes are not falling (the strand hung by a test with the snow
//! off, or a window with no room for flakes) do the lights ask for a frame
//! when a bulb next changes, and at no other time.

pub mod art;

use std::{
    ops::Range,
    time::{Duration, Instant},
};

use crate::snow::Patch;

/// How large the strand's art pixels are, in the window's pixels: a
/// point and a half, in whole pixels, and one pixel where there are fewer
/// than one and a half to a point (two there would make the strand as
/// tall as the title bar). So the fixing points (`art::SPAN` art pixels
/// apart) are 60 points apart at one pixel to a point, 80 at one and a
/// half, 90 at two and 100 at three; and the strand is 14, 18.7, 21 and
/// 23.3 points tall, under a title bar of 28.
pub fn pixel(scale: f32) -> u32 {
    if scale < 1.5 {
        1
    } else {
        (1.5 * scale).round() as u32
    }
}

/// How far a span keeps from anything else in the window, in points: to
/// either side, and under its lowest pixel. And how far from the window's
/// sides it keeps.
const ASIDE: f32 = 6.0;
const BELOW: f32 = 3.0;
const EDGE: f32 = 6.0;

/// Where the strand hangs: the spans that are hung, in stretches of them
/// side by side, and how much of each is seen (less than all while
/// something fades in or out near it). Span `n` is the one whose first
/// fixing point is `n` spans from the window's left edge.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Route {
    pub pixel: u32,
    pub stretches: Vec<Range<usize>>,
    /// For each span hung, from left to right: from just above 0 to 1.
    pub seen: Vec<f32>,
}

/// One bulb where it hangs: which it is along the whole strand, and
/// where its stem is, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bulb {
    pub index: usize,
    pub at: (f32, f32),
}

impl Route {
    fn bare(pixel: u32) -> Self {
        Self {
            pixel,
            stretches: Vec::new(),
            seen: Vec::new(),
        }
    }

    /// How far apart the fixing points are, in pixels.
    pub fn span_width(&self) -> f32 {
        (art::SPAN as u32 * self.pixel) as f32
    }

    /// How tall the strand is, in pixels.
    pub fn height(&self) -> f32 {
        (art::HEIGHT as u32 * self.pixel) as f32
    }

    /// The part of the window a span's picture is in.
    pub fn covers(&self, span: usize) -> Patch {
        let left = span as f32 * self.span_width();
        let pixel = self.pixel as f32;
        Patch {
            from: (left, 0.0),
            to: (left + (art::SPAN + 1) as f32 * pixel, self.height()),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.stretches.is_empty()
    }

    pub fn spans(&self) -> impl Iterator<Item = usize> + '_ {
        self.stretches.iter().flat_map(Clone::clone)
    }

    /// Every bulb on the strand, from left to right.
    pub fn bulbs(&self) -> impl Iterator<Item = Bulb> + '_ {
        let pixel = self.pixel as f32;
        self.spans().flat_map(move |span| {
            let left = self.covers(span).from.0;
            art::BULBS
                .iter()
                .enumerate()
                .map(move |(colour, column)| Bulb {
                    index: span * art::COLOURS + colour,
                    at: (
                        left + *column as f32 * pixel,
                        art::stem(*column) as f32 * pixel,
                    ),
                })
        })
    }

    /// Which bulbs there are, from left to right.
    pub fn indices(&self) -> Vec<usize> {
        self.bulbs().map(|bulb| bulb.index).collect()
    }
}

/// How many spans' pictures a window so wide may need at the most.
pub fn spans_across(width: f32, scale: f32) -> usize {
    (width / Route::bare(pixel(scale)).span_width()).max(0.0) as usize + 1
}

/// Where the strand hangs in a window `width` pixels wide, at `scale`
/// pixels to a point, under a title bar `bar` pixels high, with what is
/// `taken` there and how much of each is seen (from 0 to 1): every span
/// that keeps clear of all of it and of the window's sides, in stretches
/// of at least two side by side (one by itself would look like a piece
/// left over: a span is hung, then, if one beside it is). A span near
/// something partly seen (fading in or out) is seen so much less, and so
/// is one whose only neighbour is. With no title bar, or one too low for
/// the strand, there is none.
pub fn route(width: f32, scale: f32, bar: f32, taken: &[(Patch, f32)]) -> Route {
    clear(width, scale, bar, taken, art::HEIGHT)
}

/// The same for something else that hangs in the spans the lights would
/// (see `valentine`), its pictures so many art pixels high.
pub fn clear(width: f32, scale: f32, bar: f32, taken: &[(Patch, f32)], rows: usize) -> Route {
    let mut route = Route::bare(pixel(scale));
    let (aside, below, edge) = (ASIDE * scale, BELOW * scale, EDGE * scale);
    let high = (rows as u32 * route.pixel) as f32;
    if high + below > bar {
        return route;
    }
    // How much room each span has for what is near it: none beside what
    // is fully there, all where nothing is.
    let across = spans_across(width, scale);
    let free: Vec<f32> = (0..across)
        .map(|span| {
            let covers = route.covers(span);
            let (left, right) = (covers.from.0 - aside, covers.to.0 + aside);
            let bottom = covers.from.1 + high + below;
            if covers.from.0 < edge || covers.to.0 > width - edge {
                return 0.0;
            }
            let near = (taken.iter())
                .filter(|(patch, _)| {
                    patch.from.0 < right
                        && patch.to.0 > left
                        && patch.from.1 < bottom
                        && patch.to.1 > 0.0
                })
                .map(|(_, seen)| seen.clamp(0.0, 1.0))
                .fold(0.0, f32::max);
            1.0 - near
        })
        .collect();
    // A span is hung as much as it has room and as a span beside it does.
    let room = |span: Option<usize>| span.and_then(|span| free.get(span)).copied().unwrap_or(0.0);
    let seen: Vec<f32> = (0..across)
        .map(|span| room(Some(span)) * room(span.checked_sub(1)).max(room(Some(span + 1))))
        .collect();
    let mut from = None;
    for span in 0..=across {
        match (from, span < across && seen[span] > 0.0) {
            (None, true) => from = Some(span),
            (Some(first), false) => {
                route.stretches.push(first..span);
                route.seen.extend(&seen[first..span]);
                from = None;
            }
            _ => {}
        }
    }
    route
}

/// Whether the strand is hung: in the season for snow, with the snow on
/// and the lights not put away in the settings (`snow` is both); unless a
/// test says otherwise.
pub fn hung(season: bool, snow: bool, told: Option<bool>) -> bool {
    told.unwrap_or(season && snow)
}

/// How often the lights may change at the most, in milliseconds.
pub const STEP_MS: u64 = 500;
/// The brightnesses a bulb goes through (1 the dimmest lit, 4 the
/// brightest), a step at a time; and how far along them each of a span's
/// bulbs is, against the first, so that no two rise and fall together.
pub const PHASES: usize = 8;
const RISE: [u8; PHASES] = [1, 2, 3, 4, 4, 3, 2, 1];
const APART: [usize; art::COLOURS] = [0, 3, 6, 1, 5];
/// How many steps of `STEP_MS` a span keeps to one phase before the next:
/// the fewest, and how many more it may.
const BEAT: (u64, f64) = (2, 3.0);
/// Time is cut into stretches of this many milliseconds, and in this many
/// of them one of the bulbs hung flickers, at a moment that chance gives.
const FLICKER_EVERY: u64 = 15_000;
const FLICKERS: f64 = 0.6;
/// A flicker: whether the bulb is lit for each of so many milliseconds,
/// out and on and out, then back.
const FLICKER_MS: u64 = 90;
const FLICKER: [bool; 8] = [false, true, false, false, true, false, true, true];

/// A number from 0 to 1 that looks like chance but is always the same.
fn chance(seed: u64, at: u64, salt: u64) -> f64 {
    let mut n = at.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ seed.rotate_left(17)
        ^ salt.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// How bright each of a span's bulbs is in a phase.
pub fn levels(phase: usize) -> [u8; art::COLOURS] {
    std::array::from_fn(|colour| RISE[(phase + APART[colour]) % PHASES])
}

/// Which phase a span is in at a moment: each goes at a pace of its own,
/// from a point of its own, and only from one step to the next.
pub fn phase(seed: u64, span: usize, at: u64) -> usize {
    let beat = BEAT.0 + (chance(seed, span as u64, 1) * BEAT.1) as u64;
    let shift = (chance(seed, span as u64, 2) * (beat * PHASES as u64) as f64) as u64;
    ((at / STEP_MS + shift) / beat % PHASES as u64) as usize
}

/// How bright a bulb is at a moment, by its span's phase (1 to 4).
pub fn twinkle(seed: u64, bulb: usize, at: u64) -> u8 {
    levels(phase(seed, bulb / art::COLOURS, at))[bulb % art::COLOURS]
}

/// A bulb flickering: which, and from when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flicker {
    pub bulb: usize,
    pub from: u64,
}

impl Flicker {
    fn ends(&self) -> u64 {
        self.from + FLICKER.len() as u64 * FLICKER_MS
    }

    fn on(&self, at: u64) -> bool {
        (self.from..self.ends()).contains(&at)
    }

    /// Whether the bulb is out at a moment, flickering.
    pub fn out(&self, at: u64) -> bool {
        self.on(at) && !FLICKER[((at - self.from) / FLICKER_MS) as usize]
    }

    /// The moments its look changes, from its start to its end.
    fn changes(&self) -> impl Iterator<Item = u64> + '_ {
        (0..=FLICKER.len() as u64).map(|step| self.from + step * FLICKER_MS)
    }
}

/// The flicker that comes by itself in one stretch of time, if one does:
/// of one of the bulbs hung.
fn flicker_in(seed: u64, stretch: u64, bulbs: &[usize]) -> Option<Flicker> {
    if bulbs.is_empty() || chance(seed, stretch, 3) >= FLICKERS {
        return None;
    }
    let room = FLICKER_EVERY - FLICKER.len() as u64 * FLICKER_MS;
    let which = (chance(seed, stretch, 5) * bulbs.len() as f64) as usize;
    Some(Flicker {
        bulb: bulbs[which.min(bulbs.len() - 1)],
        from: stretch * FLICKER_EVERY + (chance(seed, stretch, 4) * room as f64) as u64,
    })
}

/// The flickers that come by themselves around a moment: in the stretch
/// of time it is in, and the next.
pub fn flickers(seed: u64, at: u64, bulbs: &[usize]) -> impl Iterator<Item = Flicker> + '_ {
    let stretch = at / FLICKER_EVERY;
    [stretch, stretch + 1]
        .into_iter()
        .filter_map(move |stretch| flicker_in(seed, stretch, bulbs))
}

/// The flicker there is at a moment, if any: one a test asked for, or
/// else the one that comes by itself. (Only one at a time.)
pub fn flicker_at(seed: u64, at: u64, bulbs: &[usize], told: Option<Flicker>) -> Option<Flicker> {
    told.filter(|told| told.on(at))
        .or_else(|| flickers(seed, at, bulbs).find(|flicker| flicker.on(at)))
        .filter(|flicker| bulbs.contains(&flicker.bulb))
}

/// How the bulbs given look at a moment, in order: 0 out, 1 to 4 lit, as
/// dim or as bright as `art::BRIGHTNESS` says. `told` is a flicker a test
/// asked for. Nothing but the seed and the moment goes into it.
pub fn looks(seed: u64, at: u64, bulbs: &[usize], told: Option<Flicker>) -> Vec<u8> {
    let flicker = flicker_at(seed, at, bulbs, told);
    bulbs
        .iter()
        .map(|bulb| match flicker {
            Some(flicker) if flicker.bulb == *bulb && flicker.out(at) => 0,
            _ => twinkle(seed, *bulb, at),
        })
        .collect()
}

/// Which bulb is flickering at a moment, if one is.
pub fn flickering(seed: u64, at: u64, bulbs: &[usize], told: Option<Flicker>) -> Option<usize> {
    flicker_at(seed, at, bulbs, told).map(|flicker| flicker.bulb)
}

/// The next moment after `at` that any of the bulbs given looks other
/// than it does at `at`, if there is one within a minute. Only a moment
/// one changes at is asked for: a bulb changes at a step's start or in a
/// flicker, so only those moments are looked at.
pub fn next_change(seed: u64, at: u64, bulbs: &[usize], told: Option<Flicker>) -> Option<u64> {
    if bulbs.is_empty() {
        return None;
    }
    let now = looks(seed, at, bulbs, told);
    let mut moment = at;
    while moment < at + 60_000 {
        let step = (moment / STEP_MS + 1) * STEP_MS;
        let flicker = flickers(seed, moment, bulbs)
            .chain(told)
            .flat_map(|flicker| flicker.changes().collect::<Vec<_>>())
            .filter(|change| *change > moment)
            .min();
        moment = flicker.map_or(step, |flicker| flicker.min(step));
        if looks(seed, moment, bulbs, told) != now {
            return Some(moment);
        }
    }
    None
}

/// The lights' own time, in milliseconds: it goes by the clock on the
/// wall, from wherever it was put.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    epoch: Instant,
    from: u64,
}

impl Clock {
    pub fn new(now: Instant) -> Self {
        Self {
            epoch: now,
            from: 0,
        }
    }

    pub fn at(&self, now: Instant) -> u64 {
        self.from + now.saturating_duration_since(self.epoch).as_millis() as u64
    }

    /// Have it be `at` now.
    pub fn put(&mut self, now: Instant, at: u64) {
        *self = Self {
            epoch: now,
            from: at,
        };
    }

    /// When it will be `at`, by the clock on the wall.
    pub fn when(&self, at: u64) -> Instant {
        self.epoch + Duration::from_millis(at.saturating_sub(self.from))
    }
}

/// The strand in a line, for diagnostics: how many bulbs over which
/// stretches (in points), how each looks (0 out, 1 to 4 lit), which one
/// flickers, and how soon the strand asked for the next frame (none while
/// the snow falls: it is drawn often enough).
pub fn describe(
    route: &Route,
    looks: &[u8],
    flickering: Option<usize>,
    next: Option<u64>,
    scale: f32,
) -> String {
    if route.is_empty() {
        return "lights: none: there is no clear stretch along the top".to_owned();
    }
    let mut stretches = Vec::new();
    let mut shown = Vec::new();
    let mut looked = looks.iter();
    for stretch in &route.stretches {
        let (from, to) = (
            route.covers(stretch.start).from.0 / scale,
            route.covers(stretch.end - 1).to.0 / scale,
        );
        let bulbs = stretch.len() * art::COLOURS;
        stretches.push(format!("{from:.0}-{to:.0}pt ({bulbs})"));
        let digits: String = looked
            .by_ref()
            .take(bulbs)
            .map(|look| char::from(b'0' + look))
            .collect();
        shown.push(digits);
    }
    let bulbs = route.bulbs().count();
    let lit = looks.iter().filter(|look| **look > 0).count();
    let order = |bulb: usize| route.bulbs().position(|at| at.index == bulb);
    // Spans fading out or back, with what fades near them.
    let fading: Vec<String> = (route.spans().zip(&route.seen))
        .filter(|(_, seen)| **seen < 1.0)
        .map(|(span, seen)| format!("{span} at {seen:.2}"))
        .collect();
    let fading = match fading.is_empty() {
        true => String::new(),
        false => format!("; spans fading: {}", fading.join(", ")),
    };
    format!(
        "lights: {bulbs} bulbs in {} {}: {}; lit {lit} [{}]; flickering: {}; frame asked for: {}{fading}",
        route.stretches.len(),
        if route.stretches.len() == 1 {
            "stretch"
        } else {
            "stretches"
        },
        stretches.join(", "),
        shown.join(" | "),
        flickering
            .and_then(order)
            .map_or("none".to_owned(), |at| format!("bulb {at}")),
        next.map_or("none".to_owned(), |ms| format!("in {ms}ms")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(from: (f32, f32), to: (f32, f32)) -> Patch {
        Patch { from, to }
    }

    /// What is taken, all of it seen.
    fn full(patches: &[Patch]) -> Vec<(Patch, f32)> {
        patches.iter().map(|patch| (*patch, 1.0)).collect()
    }

    fn meets(a: &Patch, b: &Patch) -> bool {
        a.from.0 < b.to.0 && a.to.0 > b.from.0 && a.from.1 < b.to.1 && a.to.1 > b.from.1
    }

    /// What is along the top of a window as the app lays it out, roughly:
    /// the window's own buttons, the pet and its bubble at the left, the
    /// usage and the version at the right, the title and the tags over a
    /// session's window, and the window.
    fn top_of(width: f32, scale: f32, bubble: f32, titled: bool) -> Vec<Patch> {
        let s = scale;
        let inset = if titled { 28.0 * s } else { 0.0 };
        let mut taken = vec![
            patch((14.0 * s, inset + 8.0 * s), (60.0 * s, inset + 40.0 * s)),
            patch((200.0 * s, inset + 36.0 * s), (width - 14.0 * s, 800.0 * s)),
            patch((200.0 * s, inset + 8.0 * s), (360.0 * s, inset + 30.0 * s)),
            patch(
                (width - 420.0 * s, inset + 8.0 * s),
                (width - 40.0 * s, inset + 30.0 * s),
            ),
        ];
        if titled {
            taken.push(patch((0.0, 0.0), (72.0 * s, 22.0 * s)));
            taken.push(patch(
                (width - 60.0 * s, 6.0 * s),
                (width - 10.0 * s, 22.0 * s),
            ));
            taken.push(patch(
                (width - 300.0 * s, 6.0 * s),
                (width - 70.0 * s, 22.0 * s),
            ));
        }
        if bubble > 0.0 {
            taken.push(patch(
                (60.0 * s, 4.0 * s),
                ((60.0 + bubble) * s, inset + 24.0 * s),
            ));
        }
        taken
    }

    #[test]
    fn the_strand_keeps_clear_of_everything_taken_whatever_the_window() {
        let (mut hung, mut bare) = (0, 0);
        for scale in [1.0f32, 1.5, 2.0] {
            for points in [300.0, 520.0, 800.0, 1000.0, 1300.0, 1720.0, 2560.0] {
                let width = points * scale;
                for titled in [true, false] {
                    for bubble in [0.0, 120.0, 400.0, 900.0] {
                        let taken = top_of(width, scale, bubble, titled);
                        let bar = if titled { 28.0 * scale } else { 0.0 };
                        let route = route(width, scale, bar, &full(&taken));
                        // With no title bar there is never a strand.
                        assert!(titled || route.is_empty());
                        if route.is_empty() {
                            bare += 1;
                            continue;
                        }
                        hung += 1;
                        let what = format!("{points}pt at {scale}, {titled} {bubble}");
                        for span in route.spans() {
                            let covers = route.covers(span);
                            // Clear of all of it, by a little more.
                            let grown = patch(
                                (covers.from.0 - 5.0 * scale, 0.0),
                                (covers.to.0 + 5.0 * scale, covers.to.1 + 2.0 * scale),
                            );
                            assert!(!taken.iter().any(|patch| meets(patch, &grown)), "{what}");
                            // In the window, short of its sides.
                            assert!(
                                covers.from.0 >= 5.0 * scale && covers.to.0 <= width - 5.0 * scale
                            );
                        }
                        for stretch in &route.stretches {
                            assert!(stretch.len() >= 2, "{what}");
                        }
                        // All of it in the title bar, with room under it;
                        // and, with nothing fading, all of it seen.
                        assert!(route.height() + 3.0 * scale <= bar, "{what}");
                        assert!(route.seen.iter().all(|seen| *seen == 1.0));
                        assert_eq!(route.seen.len(), route.spans().count());
                        // Every bulb hangs in its span's picture.
                        for bulb in route.bulbs() {
                            let span = route.covers(bulb.index / art::COLOURS);
                            assert!(bulb.at.0 > span.from.0 && bulb.at.0 < span.to.0);
                            assert!(bulb.at.1 > 0.0 && bulb.at.1 < span.to.1);
                        }
                    }
                }
            }
        }
        assert!(hung > 40 && bare > 4, "{hung} {bare}");
    }

    #[test]
    fn where_there_is_no_clear_stretch_there_is_no_strand() {
        // Too narrow for two spans.
        assert!(route(100.0, 1.0, 28.0, &[]).is_empty());
        assert!(route(300.0, 2.0, 56.0, &[]).is_empty());
        // No title bar, or one too low for the strand and the room under
        // it, however wide the window.
        for (scale, bar) in [
            (1.0, 0.0),
            (2.0, 0.0),
            (1.0, 16.0),
            (2.0, 47.0),
            (3.0, 60.0),
        ] {
            assert!(
                route(3000.0 * scale, scale, bar, &[]).is_empty(),
                "{scale} {bar}"
            );
        }
        // The title bar the app has is enough at every scale.
        for scale in [1.0f32, 1.5, 2.0, 3.0] {
            let bar = (28.0 * scale).round();
            assert!(
                !route(1300.0 * scale, scale, bar, &[]).is_empty(),
                "{scale}"
            );
        }
        // All of the top taken, or all but a span at a time.
        let all = [patch((0.0, 0.0), (2600.0, 40.0))];
        assert!(route(2600.0, 2.0, 56.0, &full(&all)).is_empty());
        let mut gaps = Vec::new();
        for at in (0..14).map(|n| n as f32 * 360.0) {
            gaps.push(patch((at, 10.0), (at + 20.0, 30.0)));
        }
        assert!(route(2600.0, 2.0, 56.0, &full(&gaps)).is_empty());
        // Something lower than the strand leaves it be.
        let low = [patch((0.0, 200.0), (2600.0, 1600.0))];
        let route = route(2600.0, 2.0, 56.0, &full(&low));
        assert_eq!(route.stretches, vec![1..14]);
        // And no strand has no bulbs and asks for no frame.
        assert_eq!(next_change(1, 0, &[], None), None);
        assert!(describe(&Route::default(), &[], None, None, 2.0).contains("none"));
    }

    #[test]
    fn a_wider_window_or_something_coming_moves_no_span() {
        let scale = 2.0;
        let was = route(1600.0, scale, 56.0, &[]);
        let wider = route(2600.0, scale, 56.0, &[]);
        let spans: Vec<usize> = was.spans().collect();
        assert!(
            spans
                .iter()
                .all(|span| wider.spans().any(|other| other == *span))
        );
        // The same span is in the same place, its bulbs too.
        for (a, b) in was.bulbs().zip(wider.bulbs()) {
            assert_eq!(a, b);
        }
        // A bubble coming up takes the spans it is near away and leaves
        // the rest where they were.
        let bubble = [patch((500.0, 10.0), (1000.0, 50.0))];
        let with = route(2600.0, scale, 56.0, &full(&bubble));
        assert!(with.spans().count() < wider.spans().count());
        for bulb in with.bulbs() {
            assert!(wider.bulbs().any(|other| other == bulb));
        }
    }

    #[test]
    fn spans_fade_out_and_back_with_what_fades_in_and_out_near_them() {
        let scale = 2.0;
        // A bubble over the middle of three spans (spans 2 to 4 are clear
        // between the window's buttons and the version), and over the
        // first two of a long stretch.
        let fixed = [
            (patch((0.0, 0.0), (300.0, 40.0)), 1.0),
            (patch((960.0, 0.0), (2600.0, 40.0)), 1.0),
        ];
        let bubble = patch((600.0, 10.0), (650.0, 40.0));
        let mut was: Option<Route> = None;
        for step in 0..=20 {
            let shown = step as f32 / 20.0;
            let mut taken = fixed.to_vec();
            taken.push((bubble, shown));
            let route = route(2600.0, scale, 56.0, &taken);
            if shown < 1.0 {
                // All three are there, each as much as the bubble is not;
                // the outer two go with the middle one, which they need.
                assert_eq!(route.stretches, vec![2..5], "{shown}");
                for seen in &route.seen {
                    assert!((seen - (1.0 - shown)).abs() < 1e-6, "{shown}: {seen}");
                }
            } else {
                // With the bubble fully there, none of them is left.
                assert!(route.is_empty());
            }
            // No span jumps from one step of the fade to the next.
            if let Some(was) = was.filter(|was| !was.is_empty() && !route.is_empty()) {
                for (a, b) in was.seen.iter().zip(&route.seen) {
                    assert!((a - b).abs() <= 0.051, "{a} {b}");
                }
            }
            was = Some(route);
        }
        // Where enough is left beside it, only the span it is near fades.
        let wide = route(2600.0, scale, 56.0, &[(bubble, 0.5)]);
        let faded: Vec<usize> = (wide.spans().zip(&wide.seen))
            .filter(|(_, seen)| **seen < 1.0)
            .map(|(span, _)| span)
            .collect();
        assert_eq!(faded, vec![3]);
    }

    #[test]
    fn how_the_bulbs_look_is_the_same_for_the_same_seed_and_moment() {
        let bulbs: Vec<usize> = (5..60).collect();
        for at in [0, 499, 500, 12_345, 3_600_000, 86_400_123] {
            let once = looks(7, at, &bulbs, None);
            assert_eq!(once, looks(7, at, &bulbs, None));
            assert!(once.iter().all(|look| *look <= 4));
        }
        // The bulb that flickers is one of those hung, the same for the
        // same seed, moment and bulbs; and every one of them does now
        // and then, the first and the last too.
        let fewer: Vec<usize> = (40..50).collect();
        let mut flickered = std::collections::BTreeSet::new();
        for at in (0..20_000_000).step_by(90) {
            let flicker = flicker_at(7, at, &fewer, None);
            assert_eq!(flicker, flicker_at(7, at, &fewer, None));
            if let Some(flicker) = flicker {
                assert!(fewer.contains(&flicker.bulb));
                flickered.insert(flicker.bulb);
            }
        }
        assert_eq!(flickered.into_iter().collect::<Vec<_>>(), fewer);
        // Another seed, another rhythm.
        let differ = (0..40u64)
            .filter(|step| looks(7, step * 500, &bulbs, None) != looks(8, step * 500, &bulbs, None))
            .count();
        assert!(differ > 30, "{differ}");
        // Mostly lit, and all four brightnesses come.
        let all: Vec<u8> = (0..400u64)
            .flat_map(|step| looks(7, step * 500, &bulbs, None))
            .collect();
        for level in 1..=4 {
            assert!(all.iter().filter(|look| **look == level).count() > all.len() / 10);
        }
        assert!(all.iter().filter(|look| **look == 0).count() < all.len() / 100);
    }

    #[test]
    fn a_bulb_changes_at_most_once_a_second_except_for_a_moment_now_and_then() {
        let bulbs: Vec<usize> = (5..55).collect();
        let seed = 3;
        // Ten minutes, a twentieth of a second at a time.
        let mut was: Vec<u8> = bulbs.iter().map(|bulb| twinkle(seed, *bulb, 0)).collect();
        let mut last: Vec<Option<u64>> = vec![None; bulbs.len()];
        let (mut changes, mut out) = (0, 0usize);
        for at in (50..600_000).step_by(50) {
            // By its own rhythm a bulb changes only as a step begins, and
            // no sooner than a second after it last did.
            for (index, bulb) in bulbs.iter().enumerate() {
                let now = twinkle(seed, *bulb, at);
                if now != was[index] {
                    assert_eq!(at % STEP_MS, 0);
                    assert!(last[index].is_none_or(|last| at - last >= 2 * STEP_MS));
                    last[index] = Some(at);
                    was[index] = now;
                    changes += 1;
                }
            }
            // Otherwise only the one flickering, while it is out.
            let looks = looks(seed, at, &bulbs, None);
            let flicker = flicker_at(seed, at, &bulbs, None);
            for (index, bulb) in bulbs.iter().enumerate() {
                if looks[index] != was[index] {
                    assert!(
                        flicker.is_some_and(|flicker| flicker.bulb == *bulb && flicker.out(at))
                    );
                    assert_eq!(looks[index], 0);
                    out += 1;
                }
            }
        }
        // A bulb changes once in two seconds or so on its span's rhythm.
        let per_bulb_minute = changes as f64 / bulbs.len() as f64 / 10.0;
        assert!((10.0..60.0).contains(&per_bulb_minute), "{per_bulb_minute}");
        // And a flicker comes in six of ten stretches of fifteen seconds
        // (out for a third of a second in all each time), one bulb at a
        // time.
        let flickers = (0..600_000 / FLICKER_EVERY)
            .filter_map(|stretch| flicker_in(seed, stretch, &bulbs))
            .count();
        assert!((14..=34).contains(&flickers), "{flickers}");
        let dark = FLICKER.iter().filter(|on| !**on).count() * FLICKER_MS as usize / 50;
        assert!(
            out.abs_diff(flickers * dark) <= flickers,
            "{out} {flickers}"
        );
    }

    #[test]
    fn the_next_frame_asked_for_is_the_first_moment_a_bulb_changes() {
        let bulbs: Vec<usize> = (10..40).collect();
        for seed in [1, 2, 9] {
            let mut at = 1_000;
            let mut asked = 0;
            while at < 120_000 {
                let next = next_change(seed, at, &bulbs, None).unwrap();
                assert!(next > at);
                // Nothing changes before it.
                let now = looks(seed, at, &bulbs, None);
                for moment in (at + 1..next).step_by(10) {
                    assert_eq!(looks(seed, moment, &bulbs, None), now, "{seed} {moment}");
                }
                assert_ne!(looks(seed, next, &bulbs, None), now);
                at = next;
                asked += 1;
            }
            // Two frames a second at the most for the twinkling, and a
            // few more for each flicker.
            assert!(asked <= 2 * 119 + 5 * 10, "{asked}");
        }
        // A flicker asked for shows at once, and frames come quickly for
        // as long as it lasts.
        let told = Flicker {
            bulb: 20,
            from: 5_000,
        };
        let at = looks(1, 5_000, &bulbs, Some(told));
        assert_eq!(at[10], 0);
        assert_eq!(flickering(1, 5_000, &bulbs, Some(told)), Some(20));
        assert_eq!(next_change(1, 5_000, &bulbs, Some(told)), Some(5_090));
        assert_eq!(
            flickering(1, 5_000 + 8 * FLICKER_MS, &bulbs, Some(told)),
            None
        );
    }

    #[test]
    fn the_strand_hangs_only_in_the_season_with_the_snow_on_unless_a_test_says() {
        assert!(hung(true, true, None));
        assert!(!hung(false, true, None));
        assert!(!hung(true, false, None));
        assert!(!hung(false, false, None));
        assert!(hung(false, false, Some(true)));
        assert!(!hung(true, true, Some(false)));
    }

    #[test]
    fn the_clock_goes_by_the_wall_from_where_it_was_put() {
        let start = Instant::now();
        let mut clock = Clock::new(start);
        assert_eq!(clock.at(start + Duration::from_millis(1500)), 1500);
        clock.put(start, 90_000);
        assert_eq!(clock.at(start + Duration::from_millis(250)), 90_250);
        assert_eq!(clock.when(91_000), start + Duration::from_secs(1));
    }
}
