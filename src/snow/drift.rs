//! Snow settles. A thin drift lies along the top of each session's window
//! and along the bottom edge of the app's own: in an ordinary fall a layer
//! a pixel deep, two on its lumps and bare in a place here and there; a
//! bank after a storm, and gone back to the thin layer some minutes later.
//! Along the bottom, where there is a band of the window with next to
//! nothing in it, a storm's bank fills the band, its lumps up against the
//! lower edge of the sessions' windows and its hollows some way below it.
//! On a window it comes up behind the window's title, two thirds of the
//! way up the row the title is in.
//!
//! How much lies is worked out, like the weather it comes of: it is all
//! that has fallen so far, each bit of it melting away as the snow goes
//! on. So there is nothing to keep. The drift is what it was after the
//! window was covered or the Mac slept (the snow stood still, and so did
//! the thaw), and a window opened a moment ago has what the others have.
//!
//! A drift is drawn in the snow's own pixels: so many columns, each one
//! pixel wide and a few high, higher where there is a lump and lower
//! between two. The lumps are worked out too, from which stretch it is and
//! which column. It keeps below whatever is to be read: a column under a
//! label or a button stops short of it, and one that would meet it is not
//! there. Only some things are not in its way: the buttons at the foot of
//! the window (the one under the stack and the tag under the focused
//! window), and over a window its title and the tags beside that. A storm's
//! snow passes behind those, and they are drawn over it with nothing of it
//! showing through (see `Lie::reaches`, and `workspace::drift`, which
//! tells it what is what and gives what has no face of its own a plate).
//!
//! It is snow to look at, not a white bar: a bright crust where the light
//! falls on it, from the upper left, and under the crust a few shades
//! that darken toward the foot of a bank; the side of a lump away from
//! the light is a shade darker, and where two shades meet their pixels
//! are scattered into each other. All of that is in the picture, which is
//! only made again when a column's height changes.

use std::ops::Range;

use super::{Clock, HEAVY, Patch, chance, ease, pixel};

/// How many of its pixels a drift is high at the most, whatever has
/// fallen and whatever room it has.
pub const BANK: usize = 24;
/// How long what has fallen takes to melt, in seconds of an ordinary fall:
/// after this long, a little over a third of it is left.
pub const MELT: f64 = 240.0;
/// How far back what fell still counts: by then next to none of it is
/// left. A drift cleared longer ago than this is as if it never had been.
pub const BACK: f64 = 6.0 * MELT;
/// How much lies is reckoned in steps of this many seconds of fall: it
/// changes too slowly to need more.
pub const STEP: f64 = 4.0;
/// How many pixels deep an ordinary fall lies that has gone on for long,
/// where there is a lump. It is that deep soon after it has begun to lie,
/// and no deeper however heavy the fall: by the time this much lies (an
/// ordinary fall that has gone on for long leaving 1), it is two thirds of
/// the way there.
const THIN: f64 = 2.0;
const SETTLES: f64 = 0.3;
/// How that thin layer lies: of the columns of a stretch, from the lowest
/// to the highest (see `rise`), those below the first of these are bare
/// and those above the second two pixels high; the rest, most of them,
/// are one. So it is a layer with lumps on it and a gap here and there,
/// not a ruled line and not a scatter of single pixels.
const BARE: f64 = 0.21;
const DOUBLE: f64 = 0.56;
/// How much of the room it has a storm's snow fills where there is a
/// lump, once as much lies as a storm leaves at its thickest (so many
/// times what an ordinary fall leaves). Along the bottom, all of it and a
/// little over, so that the highest lumps come up to the edge the room is
/// under and lie level along it for a few columns, and no hollow does. On
/// a window, where there is no edge over it to lie against, all of it.
const FILLS: f64 = 1.1;
const FILLS_ON_A_WINDOW: f64 = 1.0;
const BANKED: f64 = 3.8;
/// A column is a pixel higher once it is this much short of it.
const NEARLY: f64 = 0.25;
/// How high a column between two lumps is, one on a lump being 1.
const HOLLOW: f64 = 0.45;
/// How uneven a drift is: its lumps are some columns long, on swells that
/// are longer still, and the columns of one lump are much alike. (On a
/// window as along the bottom: a line a pixel or two high whose every
/// column is its own looks like a fault in the picture, not like snow.)
struct Uneven {
    /// How many columns it is from one lump to the next, and from one
    /// swell to the next.
    lump: f64,
    swell: f64,
    /// How much of a column's height is its swell's, and how much its
    /// own; the rest is its lump's.
    swells: f64,
    grain: f64,
}
const UNEVEN: Uneven = Uneven {
    lump: 8.0,
    swell: 37.0,
    swells: 0.4,
    grain: 0.1,
};
/// Where there is room for so many pixels and the snow is deeper, it lies
/// as if it were this many times as deep as the room: so that most of the
/// columns there reach the room there is, and those in a hollow do not.
const HEAPED: f64 = 1.25;

/// The snow's colours, from the top down: the crust, which the light
/// falls on, a little warm; the body under it; and three shades cooler
/// and darker, the last for the foot of a deep bank.
const SHADES: [[u8; 3]; 5] = [
    [0xf6, 0xf3, 0xea],
    [0xdd, 0xe6, 0xf4],
    [0xbf, 0xcc, 0xe6],
    [0x9f, 0xae, 0xd2],
    [0x82, 0x92, 0xbc],
];
/// A speck of the crust that catches the light.
const SPARKLE: [u8; 3] = [0xff, 0xff, 0xff];
/// How many pixels of a column are of each shade in turn, from its top
/// pixel down; what is deeper than all of them is of the last.
const BANDS: [usize; 4] = [1, 2, 3, 4];
/// Where two shades meet, this much of the row either side is of the
/// other shade: scattered, the same pixels every time.
const SCATTERED: f64 = 0.25;
/// One column in so many has a sparkle on its crust.
const SPARKLES: f64 = 1.0 / 19.0;

/// Whether it is snowing now, in a window that can be seen: whether the
/// flakes were let fall, or let hang, when the snow was last looked at.
/// Where it does not (it is not the season, the snow is off, the window
/// is covered), nothing settles, nothing melts and no plow comes. (While
/// they hang, to save power, what lies goes on lying as it is: see
/// `Clock::hang`.)
pub fn falling(clock: &Clock) -> bool {
    clock.last.is_some()
}

/// How much snow lies when it has snowed as far as a clock says, an
/// ordinary fall that has gone on for long leaving 1: what fell from
/// `since` on (when it began to snow, at the earliest), less what has
/// melted of it. It is the same whenever it is asked for.
pub fn lying(clock: &Clock, since: f64) -> f64 {
    let now = (clock.fallen / STEP).floor();
    let at = now * STEP;
    let from = since.max(at - BACK).max(0.0);
    // How much is left of what fell so long ago.
    let left = |ago: f64| (-ago / MELT).exp();
    let mut step = (from / STEP).floor();
    let mut lies = 0.0;
    while step < now {
        let (begins, ends) = ((step * STEP).max(from), (step + 1.0) * STEP);
        let fell = clock.weather_at((step + 0.5) * STEP).amount;
        lies += fell * (left(at - ends) - left(at - begins));
        step += 1.0;
    }
    lies
}

/// How much snow lies in a track a snowball cleared at `since` (see
/// `runners::Track`): what has fallen in it since then, and the wind's
/// drifting too, which fills it from the snow around it, the faster the
/// more snow comes. A storm fills one plainly in a minute or two and
/// as full as the rest in three to five; an ordinary fall, which brings a
/// tenth as much snow in a minute, takes some ten times as long. (Where
/// the plow has been since, less lies around it, and the bank there has
/// whichever is less.)
pub fn refilled(clock: &Clock, since: f64) -> f64 {
    let (fell, all) = (lying(clock, since), lying(clock, 0.0));
    // How much snow has come since, in seconds of an ordinary fall.
    let now = (clock.fallen / STEP).floor();
    let mut step = (since.max(now * STEP - BACK).max(0.0) / STEP).floor();
    let mut came = 0.0;
    while step < now {
        came += clock.weather_at((step + 0.5) * STEP).amount * STEP;
        step += 1.0;
    }
    let drifted = 1.0 - (-came / DRIFTS).exp();
    fell + (all - fell).max(0.0) * drifted
}

/// How much snow (in seconds of an ordinary fall) it takes the wind to
/// drift two thirds of what a track lacks into it.
const DRIFTS: f64 = 700.0;

/// How many pixels deep that much snow lies where there is a lump and
/// room for `room` of them, a storm's snow filling `fills` of the room:
/// what no storm has added to lies thin, as deep as an ordinary fall ever
/// does soon after it begins to lie; a storm's snow banks up on that, the
/// more of the room the more of it there is. Where it fills more than all
/// of the room this is deeper than the room, which is for `Lie` to bring
/// down to the room column by column, and for nobody else to be told.
fn deep(lying: f64, room: usize, fills: f64) -> f64 {
    let thin = THIN * (1.0 - (-lying.max(0.0) / SETTLES).exp());
    let more = (room as f64 * fills - THIN).max(0.0);
    let storm = ((lying - HEAVY) / (BANKED - HEAVY)).clamp(0.0, 1.0);
    thin + more * storm
}

/// How many pixels high that much snow stands on a window, where there is
/// a lump, with room for `room` of them: never more than the room.
pub fn depth(lying: f64, room: usize) -> f64 {
    deep(lying, room, FILLS_ON_A_WINDOW).min(room as f64)
}

/// How many pixels high it stands along the bottom, where there is a lump,
/// with room for `room` of them: never more than the room. (This is the
/// one place that says how high the bank is: whatever stands on it, or
/// says how high it is, asks here or asks a `Lie` for its columns.)
pub fn bank(lying: f64, room: usize) -> f64 {
    deep(lying, room, FILLS).min(room as f64)
}

/// Where a column is between the lowest of a stretch and the highest,
/// from 0 to 1: the lumps rise and sink gently along a stretch, and no two
/// columns are quite alike. (Most are near the middle: few are under a
/// quarter or over three quarters.)
fn rise(uneven: &Uneven, which: u64, index: usize) -> f64 {
    // Chance numbers so many columns apart, going gently from one to the
    // next.
    let wave = |apart: f64, salt: u64| {
        let along = index as f64 / apart;
        let from = along.floor();
        let knot = |knot: f64| chance(knot as usize, salt + which * 4);
        knot(from) + (knot(from + 1.0) - knot(from)) * ease(along - from)
    };
    let grain = chance(index, 0x5e79 + which * 4);
    let lumps = 1.0 - uneven.swells - uneven.grain;
    lumps * wave(uneven.lump, 0x5e77)
        + uneven.swells * wave(uneven.swell, 0x5e78)
        + uneven.grain * grain
}

/// How high a column stands, in pixels and parts of one, where the snow
/// lies `depth` deep on a lump and the column is so far up between the
/// lowest and the highest. The first of the depth, as much as an ordinary
/// fall leaves, lies thin: nothing in the lowest columns, a pixel in most
/// and two in the highest, however much of it there is. What a storm adds
/// to that banks up: the higher the column the more of it, a hollow
/// having `HOLLOW` of what a lump has.
fn stands(depth: f64, rise: f64) -> f64 {
    let thin = ((rise - BARE) / (DOUBLE - BARE) + 1.0 - NEARLY).clamp(0.0, THIN);
    let lump = HOLLOW + (1.0 - HOLLOW) * rise;
    depth.clamp(0.0, THIN) / THIN * thin + (depth - THIN).max(0.0) * lump
}

/// How many pixels high a column is that stands so high.
pub fn height(stands: f64) -> u8 {
    (stands + NEARLY).floor().clamp(0.0, BANK as f64) as u8
}

/// One stretch of drift: where it lies, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lie {
    /// Its left end, and the line it lies on: both on a whole pixel.
    pub left: f32,
    pub foot: f32,
    /// How many columns it has, and how many physical pixels each is wide
    /// (and each of its rows high).
    pub columns: usize,
    pub pixel: u32,
    /// How many of its pixels high it may be, and its picture is.
    pub deepest: usize,
    /// Which stretch it is: its lumps are its own.
    pub which: u64,
    /// Whether it thins out towards its ends, as on a window: there the
    /// corners are round, and it must not end in a step.
    pub tapers: bool,
}

impl Lie {
    /// The drift along the bottom of a window of the app, from edge to
    /// edge. `room` is how much of the window is free above its bottom
    /// edge, in physical pixels: the band under the sessions' windows. The
    /// bank may fill it up to the windows' lower edge, but for a pixel of
    /// the screen at the least, as on a window: it lies under the windows
    /// and never on one. And it is no higher than any bank may be.
    pub fn along_the_bottom(viewport: (u32, u32), room: f32, scale: f32) -> Option<Lie> {
        let pixel = pixel(scale);
        let deepest = ((room - 1.0) / pixel as f32)
            .floor()
            .clamp(0.0, BANK as f32) as usize;
        (viewport.0 > 0 && viewport.1 > 0 && deepest > 0).then(|| Lie {
            left: 0.0,
            foot: viewport.1 as f32,
            columns: viewport.0.div_ceil(pixel) as usize,
            pixel,
            deepest,
            which: 0,
            tapers: false,
        })
    }

    /// The drift on a session's window, given the two ends of the window's
    /// top edge and how round its corners are: it lies on the edge, above
    /// the window and not on it, between the corners. `room` is how much
    /// of what is above the edge it may fill, in physical pixels (the
    /// window says: two thirds of the row its title is in); it keeps a
    /// pixel of the screen below that at the least, and is no higher than
    /// any bank may be. `place` is which of the places a window can be up
    /// in this is: the drift is the place's, and is the same whichever
    /// session's window is there.
    pub fn on_a_window(
        (left, top): (f32, f32),
        right: f32,
        radius: f32,
        room: f32,
        scale: f32,
        place: u64,
    ) -> Option<Lie> {
        let pixel = pixel(scale);
        let from = (left + radius).ceil();
        let columns = ((right - radius - from) / pixel as f32).floor();
        let deepest = ((room - 1.0) / pixel as f32)
            .floor()
            .clamp(0.0, BANK as f32) as usize;
        (columns >= 8.0 && deepest > 0).then(|| Lie {
            left: from,
            foot: top.round(),
            columns: columns as usize,
            pixel,
            deepest,
            which: place + 1,
            tapers: true,
        })
    }

    /// The left edge of a column.
    fn column(&self, index: usize) -> f32 {
        self.left + (index as u32 * self.pixel) as f32
    }

    /// How many of its columns are wholly left of a line down the window
    /// at `x`: those the plow's blade has passed when it is there. (A
    /// column whose far edge the line is on has been passed, though the
    /// sum that gave the line came out a hair short of it.)
    pub fn behind(&self, x: f32) -> usize {
        let columns = ((x - self.left) / self.pixel as f32 + 0.01).floor();
        columns.clamp(0.0, self.columns as f32) as usize
    }

    /// Where its picture goes: its top-left corner, and its size.
    pub fn place(&self) -> ((f32, f32), (f32, f32)) {
        let size = (
            (self.columns as u32 * self.pixel) as f32,
            (self.deepest as u32 * self.pixel) as f32,
        );
        ((self.left, self.foot - size.1), size)
    }

    /// Of all there is in the window, what it could reach: the rest has no
    /// say in how high it is. Nor has what begins at the line it lies on
    /// or below it: that is what it lies on.
    pub fn near(&self, there: &[Patch]) -> Vec<Patch> {
        let ((left, top), (wide, _)) = self.place();
        let top = top - self.pixel as f32;
        there
            .iter()
            .filter(|patch| patch.from.1 < self.foot - 0.5 && patch.to.1 > top)
            .filter(|patch| patch.from.0 < left + wide && patch.to.0 > left)
            .copied()
            .collect()
    }

    /// How high a column may be for what is near it: under a label or a
    /// button it stops a pixel of the screen short of it at the least, and
    /// where one comes down to the line it lies on, or across it, it is
    /// not there.
    fn room(&self, index: usize, near: &[Patch]) -> usize {
        let (left, pixel) = (self.column(index), self.pixel as f32);
        near.iter()
            .filter(|patch| patch.from.0 < left + pixel && patch.to.0 > left)
            .map(|patch| ((self.foot - patch.to.1 - 1.0) / pixel).floor())
            .fold(self.deepest as f32, f32::min)
            .max(0.0) as usize
    }

    /// How high a column may be for where in the stretch it is.
    fn taper(&self, index: usize) -> usize {
        if !self.tapers {
            return self.deepest;
        }
        let from_end = index.min(self.columns.saturating_sub(index + 1));
        (from_end + 1).min(self.deepest)
    }

    /// Whether any of it, its columns as high as `heights` says, lies
    /// where a part of the window is: whether the bank reaches a button
    /// it passes behind, which is then to be drawn over it.
    pub fn reaches(&self, heights: &[u8], patch: &Patch) -> bool {
        let pixel = self.pixel as f32;
        if patch.from.1 >= self.foot {
            return false;
        }
        // (The columns any of which is under it, whatever the sums that
        // gave its edges came out as.)
        let first = ((patch.from.0 - self.left) / pixel).floor().max(0.0) as usize;
        let last = ((patch.to.0 - self.left) / pixel).ceil().max(0.0) as usize;
        let under = heights.get(first..last.min(heights.len())).unwrap_or(&[]);
        under.iter().enumerate().any(|(index, high)| {
            let left = self.column(first + index);
            let top = self.foot - (u32::from(*high) * self.pixel) as f32;
            *high > 0 && left < patch.to.0 && left + pixel > patch.from.0 && top < patch.to.1
        })
    }

    /// How deep the snow lies on it where there is a lump, when so much
    /// lies: as deep as its room and its kind make it (see `deep`), which
    /// along the bottom is a little deeper than the room.
    fn deep(&self, lying: f64) -> f64 {
        let fills = if self.tapers {
            FILLS_ON_A_WINDOW
        } else {
            FILLS
        };
        deep(lying, self.deepest, fills)
    }

    /// How high one of its columns stands, in its own pixels and parts of
    /// one, where the snow lies `deep` on a lump; `near` is what it keeps
    /// clear of. Where the column has less room than the snow is deep, it
    /// is as if the snow lay only a little deeper there than there is
    /// room for: lower, and still uneven, not cut off straight. And it is
    /// never higher than its room: this is the one place that sees to
    /// that, whatever is asked.
    fn piled(&self, index: usize, deep: f64, near: &[Patch]) -> f64 {
        let room = self.taper(index).min(self.room(index, near)) as f64;
        let deep = deep.min(room * HEAPED);
        stands(deep, rise(&UNEVEN, self.which, index)).min(room)
    }

    /// How high one of its columns stands when so much snow lies, in its
    /// own pixels and parts of one; `near` is what it keeps clear of. Its
    /// height is the whole pixels of this (see `height`). It changes
    /// little by little as the snow does, where the height goes a pixel
    /// at a time: what is to fade in or out with the snow goes by this.
    pub fn stands(&self, index: usize, lying: f64, near: &[Patch]) -> f64 {
        self.piled(index, self.deep(lying), near)
    }

    /// How high each of its columns is where the snow lies `deep` on a
    /// lump (along the bottom it is not the same all the way where the
    /// plow has been). The window asks column by column, by how much
    /// lies, and only for those that can have changed; this is all of
    /// them by how deep it is, for tests.
    #[cfg(test)]
    pub fn heights(&self, deep: impl Fn(usize) -> f64, near: &[Patch]) -> Vec<u8> {
        (0..self.columns)
            .map(|index| height(self.piled(index, deep(index), near)))
            .collect()
    }
}

/// Which shade a pixel so far under the top of its column is, the top
/// pixel being 0 under it.
fn band(under: usize) -> usize {
    let mut below = 0;
    for (shade, rows) in BANDS.iter().enumerate() {
        below += rows;
        if under < below {
            return shade;
        }
    }
    BANDS.len()
}

/// The colour of one pixel of a drift: in which column of `heights`, and
/// how far `up` from the foot, the lowest being 1. None above the snow.
///
/// It goes by how far under the top of its own column the pixel is, and
/// by where in the stretch it is: so it is the same every time, and when
/// the column beside it gains or loses a pixel it changes only if it is
/// on the column's bare side, facing the light or away from it.
fn shade(heights: &[u8], which: u64, column: usize, up: u8) -> Option<[u8; 3]> {
    let high = heights[column];
    if up == 0 || up > high {
        return None;
    }
    // (Past either end the snow is taken to go on as it is.)
    let beside = |column: Option<usize>| {
        let beside = column.and_then(|column| heights.get(column));
        beside.copied().unwrap_or(high)
    };
    let lit = beside(column.checked_sub(1)) < up;
    let lee = beside(Some(column + 1)) < up;
    let under = usize::from(high - up);
    let salt = 0x5e7a_0000 + which * 0x1_0000;
    if under == 0 && !lee {
        // The crust, with a sparkle here and there: never two together.
        let sparkles = |column: usize| chance(column, salt) < SPARKLES;
        let alone = column.checked_sub(1).is_none_or(|before| !sparkles(before));
        return Some(if sparkles(column) && alone {
            SPARKLE
        } else {
            SHADES[0]
        });
    }
    if lit {
        // A step up that faces the light is as bright as the crust.
        return Some(SHADES[0]);
    }
    let shade = if under == 0 {
        0
    } else {
        // Where two shades meet, some pixels of the row above the line
        // are of the lower shade and some of the row below it of the
        // upper: which ones is a matter of where they are, not of how
        // high the snow is. Under the crust nothing is ever crust.
        let scattered = chance(column, salt + 1 + u64::from(up));
        let moved = if scattered < SCATTERED {
            under - 1
        } else if scattered < 1.0 - SCATTERED {
            under
        } else {
            under + 1
        };
        band(moved.max(1))
    };
    // Away from the light, a shade darker.
    Some(SHADES[(shade + usize::from(lee)).min(SHADES.len() - 1)])
}

/// Some columns of a drift as a picture: as many pixels wide as there are
/// `columns`, `deepest` high, RGBA, see-through above the snow. (All of
/// the heights are given: a pixel's colour goes by the columns beside it.
/// So when a column changes, the one either side of it is to be drawn
/// again as well.)
pub fn picture(heights: &[u8], deepest: usize, which: u64, columns: Range<usize>) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(columns.len() * deepest * 4);
    for row in 0..deepest {
        // How far up from the foot this row is, the lowest being 1.
        let up = (deepest - row).min(usize::from(u8::MAX)) as u8;
        for column in columns.clone() {
            rgba.extend(match shade(heights, which, column, up) {
                Some([r, g, b]) => [r, g, b, 0xff],
                None => [0; 4],
            });
        }
    }
    rgba
}

/// The snow in front of the feet of one who crosses a bank that is deeper
/// than he may stand high (he may not cover the window over it): he is
/// drawn in front of the bank, and would look to be floating there. So a
/// little of the bank is drawn again in front of him, over his feet: he
/// wades. `bank` is how high the bank's columns under him are, from his
/// left to his right, `stands` how many pixels over the foot of the bank
/// he stands, and `wades` how deep he wades at the most. For each column,
/// how high the snow before his feet is: a pixel short of that where the
/// bank is of middling height under him, all of it on a lump of the
/// bank and a pixel less in a dip, so that it goes by the bank's own
/// lumps; never over the bank's own top; and less toward his either
/// side, so that it has no ends. Nothing at all where he stands on the
/// snow, as in an ordinary fall, or within a pixel of that.
pub fn lip(bank: &[u8], stands: usize, wades: usize) -> Vec<u8> {
    let none = vec![0; bank.len()];
    if bank.is_empty() || wades == 0 {
        return none;
    }
    let mean = bank.iter().map(|high| f64::from(*high)).sum::<f64>() / bank.len() as f64;
    if mean - (stands as f64) < 1.0 {
        return none;
    }
    (bank.iter().enumerate())
        .map(|(index, high)| {
            let lump = (f64::from(*high) - mean).round().clamp(-1.0, 1.0) as i64;
            let wade = (wades as i64 - 1 + lump).clamp(1, wades as i64) as usize;
            let over = usize::from(*high).saturating_sub(stands);
            let from_end = index.min(bank.len() - 1 - index);
            wade.min(over).min(from_end + 1) as u8
        })
        .collect()
}

/// That snow as a picture, `rows` high and as wide as he is: a little of
/// the bank's own picture, the pixels it has just over his feet, so that
/// nothing is to be seen of it but that his feet are not. `bank` is the
/// whole bank's columns and `which` its stretch; the snow begins at the
/// column `first` of it (which may be left of the bank, for one on his
/// way in) and he stands `stands` pixels over its foot.
pub fn lip_picture(
    bank: &[u8],
    which: u64,
    first: isize,
    lip: &[u8],
    stands: usize,
    rows: usize,
) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(lip.len() * rows * 4);
    for row in 0..rows {
        // How far over his feet this row is, the lowest being 1.
        let over = rows - row;
        for (index, high) in lip.iter().enumerate() {
            let up = (stands + over).min(usize::from(u8::MAX)) as u8;
            let shade = usize::try_from(first + index as isize)
                .ok()
                .filter(|column| *column < bank.len() && over <= usize::from(*high))
                .and_then(|column| shade(bank, which, column, up));
            rgba.extend(match shade {
                Some([r, g, b]) => [r, g, b, 0xff],
                None => [0; 4],
            });
        }
    }
    rgba
}

/// How much lies, an ordinary fall that has gone on for long leaving 1:
/// on the windows; and along the bottom, behind the line the plow last
/// cleared it up to and ahead of that line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lies {
    pub all: f64,
    pub behind: f64,
    pub ahead: f64,
}

/// How much lies now, kept from one frame to the next: it is worked out
/// again only when it can have changed.
#[derive(Default)]
pub struct Settled {
    /// What it was worked out for: the weather's seed, the step the snow
    /// was in, and since when the bottom has lain, behind the plow's line
    /// and ahead of it.
    of: Option<(u64, i64, u64, u64)>,
    lies: Lies,
    /// How many times it has been worked out.
    reckoned: u32,
}

impl Settled {
    /// How much lies: on the windows, and along the bottom, which has
    /// lain since `since` behind the line the plow cleared it up to and
    /// since `before` ahead of it.
    pub fn lies(&mut self, clock: &Clock, since: f64, before: f64) -> Lies {
        let of = (
            clock.seed,
            (clock.fallen / STEP).floor() as i64,
            since.to_bits(),
            before.to_bits(),
        );
        if self.of != Some(of) {
            let all = lying(clock, 0.0);
            // (Cleared too long ago to tell, the bottom has what the
            // windows have.)
            let from = |since: f64| {
                if since <= clock.fallen - BACK - STEP {
                    all
                } else {
                    lying(clock, since)
                }
            };
            let behind = from(since);
            let ahead = if before == since {
                behind
            } else {
                from(before)
            };
            self.lies = Lies { all, behind, ahead };
            self.of = Some(of);
            self.reckoned += 1;
        }
        self.lies
    }

    /// How many times it has had to be worked out.
    pub fn reckoned(&self) -> u32 {
        self.reckoned
    }
}

/// How much lies, in a line, for diagnostics: how deep on the windows and
/// along the bottom, in pixels where there is a lump, and how many pixels
/// each has room for. `reach` is how much of the bottom the plow last
/// cleared, 1 being all of it; where it cleared only a part, the bottom
/// is said for both parts.
pub fn describe(lies: Lies, reach: f32, (windows, bottom): (usize, usize)) -> String {
    let bank = |lying: f64| bank(lying, bottom);
    let along = if reach >= 1.0 {
        format!("bottom={:.2} of {bottom}", bank(lies.behind))
    } else if reach <= 0.0 {
        format!("bottom={:.2} of {bottom}", bank(lies.ahead))
    } else {
        format!(
            "bottom={:.2} of {bottom} where the plow got to (the first {:.0}% of it) and {:.2} beyond",
            bank(lies.behind),
            reach * 100.0,
            bank(lies.ahead),
        )
    };
    format!(
        "drift: lying={:.2} windows={:.2} of {windows} {along}",
        lies.all,
        depth(lies.all, windows),
    )
}

#[cfg(test)]
mod tests {
    use super::super::{Look, STORM_AMOUNT, Stage, Storm, when};
    use super::*;

    /// A seed whose first spell has no storm.
    const CALM: u64 = 1;

    fn after(secs: f64) -> Clock {
        Clock::at(CALM, secs)
    }

    /// A storm of the seed, its fifth: one as strong as the one these
    /// tests were written for, which left as much lying.
    fn storm() -> Storm {
        Storm::of(CALM, 4).unwrap()
    }

    fn patch(from: (f32, f32), to: (f32, f32)) -> Patch {
        Patch { from, to }
    }

    /// The drift on a window from 400 to 2580 across, its top edge at 118
    /// and its corners twenty pixels round, which may fill thirty-three
    /// pixels of what is above it (two thirds of a row forty-nine high,
    /// at two pixels to a point): as the app lays one out.
    fn on_a_window(place: u64) -> Lie {
        Lie::on_a_window((400.0, 118.0), 2580.0, 20.0, 33.0, 2.0, place).unwrap()
    }

    /// The drift along the bottom of a window of 1300 by 800 points, at
    /// two pixels to a point, with a band so many pixels high under the
    /// sessions' windows.
    fn bottom(band: f32) -> Lie {
        Lie::along_the_bottom((2600, 1600), band, 2.0).unwrap()
    }

    /// How many columns of a stretch are so high, from none up, when the
    /// snow lies so deep.
    fn tally(lie: &Lie, depth: f64) -> Vec<usize> {
        let mut tally = vec![0; lie.deepest + 1];
        for high in lie.heights(|_| depth, &[]) {
            tally[usize::from(high)] += 1;
        }
        tally
    }

    #[test]
    fn an_ordinary_fall_leaves_a_thin_layer_with_lumps_on_it_and_few_gaps() {
        // On a window and along the bottom alike, whatever room there is.
        let (window, low, high) = (on_a_window(0), bottom(42.0), bottom(73.0));
        assert_eq!((window.columns, window.pixel, window.deepest), (535, 4, 8));
        assert_eq!((low.deepest, high.deepest), (10, 18));
        // An ordinary fall that has gone on for long: a layer a pixel
        // deep, two on its lumps, with a gap here and there, and nothing
        // higher. Most columns are one pixel, a fair share two, few bare.
        let usual = when(CALM, 3000.0, Look::Usual).unwrap();
        let lies = lying(&after(usual), 0.0);
        assert!((0.9..1.4).contains(&lies), "{lies}");
        for lie in [window, low, high] {
            let tally = tally(&lie, lie.deep(lies));
            let (bare, one, two) = (tally[0], tally[1], tally[2]);
            assert_eq!(bare + one + two, lie.columns, "{tally:?}");
            assert!(bare * 100 < lie.columns * 15, "{tally:?}");
            assert!(one * 100 > lie.columns * 45, "{tally:?}");
            assert!(two * 100 > lie.columns * 15, "{tally:?}");
            assert!(two * 100 < lie.columns * 50, "{tally:?}");
        }
        // Over many stretches of it: one column in twenty or so is bare,
        // a third are two pixels high, and the rest one.
        let (mut bare, mut two, mut all) = (0, 0, 0);
        for which in 0..40 {
            let lie = Lie { which, ..high };
            let tally = tally(&lie, lie.deep(1.0));
            (bare, two, all) = (bare + tally[0], two + tally[2], all + lie.columns);
            assert_eq!(tally[3..].iter().sum::<usize>(), 0, "{which}");
        }
        assert!(
            bare * 100 > all * 2 && bare * 100 < all * 10,
            "{bare} of {all}"
        );
        assert!(
            two * 100 > all * 25 && two * 100 < all * 45,
            "{two} of {all}"
        );
        // It is as deep as that soon after it begins to lie, and no
        // deeper however heavy the fall: with half as much lying as an
        // ordinary fall leaves (the lightest there is, gone on for long)
        // it is the layer without its lumps, with a few more gaps; and
        // with the most there is without a storm it is still no higher
        // than two.
        for lie in [window, high] {
            let light = tally(&lie, lie.deep(0.5));
            assert!(light[0] * 100 < lie.columns * 20, "{light:?}");
            assert!(light[1] * 100 > lie.columns * 75, "{light:?}");
            assert!(light[2] * 100 < lie.columns * 5, "{light:?}");
            for tenth in 0..=17 {
                let lies = f64::from(tenth) / 10.0;
                assert!(lie.deep(lies) <= THIN, "{lies}");
                let heights = lie.heights(|_| lie.deep(lies), &[]);
                assert!(heights.iter().all(|high| *high <= 2), "{lies}");
            }
        }
        // It comes little by little: nothing at first, a pixel here and
        // there, then the layer, each with more covered than the last.
        let covered = |lies: f64| high.columns - tally(&high, high.deep(lies))[0];
        assert_eq!((covered(0.05), covered(0.1)), (0, 0));
        let mut was = 0;
        for lies in [0.15, 0.2, 0.3, 0.5, 1.0] {
            let now = covered(lies);
            assert!(now > was, "{lies}: {was} {now}");
            was = now;
        }
        assert!(covered(0.15) < high.columns / 2 && covered(0.3) > high.columns * 2 / 3);
    }

    #[test]
    fn a_storm_banks_up_on_that_in_the_room_there_is() {
        // With no storm it is as deep as an ordinary fall leaves it,
        // whatever room there is: nearly two pixels, and no more.
        let much = |deep: f64, of: f64| (deep - of).abs() < 1e-9;
        for room in [3, 9, 15, BANK] {
            assert_eq!(bank(0.0, room), 0.0);
            assert!((1.9..THIN).contains(&bank(1.0, room)), "{room}");
            assert!((1.99..THIN).contains(&bank(HEAVY, room)), "{room}");
            assert_eq!(bank(1.0, room), depth(1.0, room));
        }
        // A storm's snow banks up on that. Along the bottom all of the
        // room is filled where there is a lump, and a tenth over, once
        // there is as much as a storm leaves at its thickest; and never
        // more than that. On a window, all of the room and none over.
        // (The two pixels an ordinary fall leaves are all but there.)
        let near = |deep: f64, of: f64| (deep - of).abs() < 1e-3;
        assert!(near(deep(BANKED, 15, FILLS), 16.5) && near(deep(BANKED, 9, FILLS), 9.9));
        assert!(near(deep(100.0, 15, FILLS), 16.5) && near(deep(100.0, 3, FILLS), 3.3));
        assert!(near(deep(BANKED, 8, FILLS_ON_A_WINDOW), 8.0));
        // Nobody who asks how high the bank is gets told more than the
        // room: only a stretch's own columns know of the tenth over, and
        // no column is higher than the room for it (see the next test
        // but one).
        for room in [1, 2, 3, 8, 9, 15, BANK] {
            for lies in [0.0, 0.5, 1.0, 2.0, 3.0, BANKED, 4.4, 100.0] {
                assert!(bank(lies, room) <= room as f64, "{room} {lies}");
                assert!(depth(lies, room) <= room as f64, "{room} {lies}");
            }
            assert!(much(bank(BANKED, room), room as f64));
            assert!(near(depth(BANKED, room), room as f64));
        }
        // Half-way to its thickest from the heaviest fall there is
        // without a storm, it is half-way up.
        let half = (HEAVY + BANKED) / 2.0;
        assert!(near(deep(half, 15, FILLS), (THIN + 16.5) / 2.0));
        // The more lies, the higher the bank, steadily: in the highest
        // band there is, little more than a pixel for a tenth more.
        for room in [5, 9, 15, BANK] {
            let mut was = 0.0;
            for tenth in 1..60 {
                let now = deep(f64::from(tenth) / 10.0, room, FILLS);
                assert!(now >= was && now - was < 1.2, "{room}: {was} {now}");
                was = now;
            }
        }
        // The band as it is laid out, forty-two pixels high and sixty-two:
        // room for ten of the snow's pixels and for fifteen.
        let (low, high) = (bottom(42.0), bottom(62.0));
        assert_eq!((low.deepest, high.deepest), (10, 15));
        assert_eq!((low.columns, low.pixel), (650, 4));
        // When a storm begins to thin (this one is not of the thickest),
        // the bank is some fourteen pixels high on its lumps in the higher
        // band, one short of the room there is, and little over half that
        // in its hollows.
        let lies = lying(&after(storm().thins), 0.0);
        assert!(lies < BANKED, "{lies}");
        let heights = high.heights(|_| high.deep(lies), &[]);
        let (least, most) = (
            *heights.iter().min().unwrap(),
            *heights.iter().max().unwrap(),
        );
        assert!(
            (6..=9).contains(&least) && (13..=15).contains(&most),
            "{least} {most}"
        );
        let heights = low.heights(|_| low.deep(lies), &[]);
        assert!(heights.iter().all(|high| (4..=10).contains(high)));
        // And on a window it comes up to within a pixel or two of all it
        // may fill there, on its lumps, and thins to nothing at its ends.
        let window = on_a_window(0);
        let heights = window.heights(|_| window.deep(lies), &[]);
        let most = *heights.iter().max().unwrap();
        assert!((6..=8).contains(&most), "{most}");
        assert!(heights[0] <= 1 && heights[534] <= 1);
        let middle = &heights[20..515];
        assert!(middle.iter().all(|high| *high >= 3), "{middle:?}");
    }

    #[test]
    fn it_builds_through_a_storm_and_melts_back_in_some_minutes() {
        let storm = storm();
        let lies = |at: f64| lying(&after(at), 0.0);
        // Before the storm it is as a fall with no storm leaves it; at
        // the storm's height there is more with every minute, and when
        // the storm thins it is at its thickest.
        let before = lies(storm.begins);
        assert!(before < HEAVY, "{before}");
        let mut was = before;
        for minute in 1..=5 {
            let now = lies(storm.begins + f64::from(minute) * 60.0);
            assert!(now > was + 0.15, "minute {minute}: {was} {now}");
            was = now;
        }
        let thickest = lies(storm.thins);
        assert!(thickest >= was && thickest > before + 1.8, "{thickest}");
        // From then on it melts: less with every minute for ten, a third
        // of it gone in three, and after ten nearly what a fall with no
        // storm leaves.
        let mut was = thickest;
        for minute in 1..=10 {
            let now = lies(storm.thins + f64::from(minute) * 60.0);
            assert!(now < was, "minute {minute}: {was} {now}");
            was = now;
        }
        assert!(lies(storm.thins + 180.0) < thickest * 0.67);
        assert!(was < HEAVY && was < thickest / 2.0, "{was}");
        // The weather says a storm is on for all the time it builds.
        let clock = after(storm.thins - 1.0);
        assert_eq!(clock.weather.storm, Some(Stage::Height));
    }

    #[test]
    fn it_is_never_deeper_than_its_limit_and_no_column_is_higher_than_there_is_room_for() {
        // Every half minute of eight hours of the weather of sixty
        // seeds, storms and all, and since a clearing as well as since
        // it began to snow: never more lying than the thickest storm
        // lets fall, and never deeper than a drift may be.
        let (mut most, mut storms) = (0.0f64, 0);
        for seed in (1..=40).chain((1..=20).map(|n| n * 0x9e37_79b9 + 17)) {
            storms += (0..8).filter_map(|spell| Storm::of(seed, spell)).count();
            for step in 0..960 {
                let at = f64::from(step) * 30.0;
                let clock = Clock::at(seed, at);
                let lies = lying(&clock, 0.0);
                assert!((0.0..=STORM_AMOUNT.1).contains(&lies), "{seed}: {lies}");
                for room in [1, 9, 15, BANK] {
                    assert!(depth(lies, room) <= room as f64);
                    assert!(bank(lies, room) <= room as f64);
                    assert!(deep(lies, room, FILLS) <= (room as f64 * FILLS).max(THIN));
                }
                let since = lying(&clock, at - 700.0);
                assert!((0.0..=lies).contains(&since), "{seed}: {since} {lies}");
                most = most.max(lies);
            }
        }
        assert!(most > 3.4 && storms > 80, "{most} {storms}");
        // And whichever stretch it is, however deep the snow and
        // whatever room there is, no column is higher than the room.
        for which in 0..200u64 {
            for room in [6.0, 14.0, 30.0, 62.0, 98.0, 400.0] {
                let lie = Lie::along_the_bottom((1700, 900), room, 2.0).unwrap();
                let lie = Lie { which, ..lie };
                assert!(lie.deepest <= BANK);
                for deep in [0.3, 1.0, 2.5, 7.0, 16.0, 1e9] {
                    let heights = lie.heights(|_| deep, &[]);
                    let fits = |high: &u8| usize::from(*high) <= lie.deepest;
                    assert!(heights.iter().all(fits), "{which} {room} {deep}");
                }
            }
            let lie = on_a_window(which);
            for deep in [0.3, 1.0, 2.5, 9.0, 1e9] {
                let heights = lie.heights(|_| deep, &[]);
                assert!(heights.iter().all(|high| *high <= 8), "{which} {deep}");
            }
            // (And where the row over a window is as low as it once was
            // taken to be, two pixels.)
            let lie = Lie::on_a_window((400.0, 118.0), 2580.0, 20.0, 10.0, 2.0, which).unwrap();
            for deep in [0.3, 1.0, 2.5, 9.0, 1e9] {
                let heights = lie.heights(|_| deep, &[]);
                assert!(heights.iter().all(|high| *high <= 2), "{which} {deep}");
            }
        }
        // Buried, every column is as high as it may be where it is, and
        // none higher: what the row over a window or the band along the
        // bottom has room for, and never more than a bank may be.
        for lie in [on_a_window(1), bottom(42.0), bottom(62.0)] {
            for deep in [0.0, 0.5, 1.0, 3.0, 1000.0] {
                let heights = lie.heights(|_| deep, &[]);
                assert_eq!(heights.len(), lie.columns);
                let fits = |high: &u8| usize::from(*high) <= lie.deepest;
                assert!(heights.iter().all(fits), "{deep}");
            }
            assert_eq!(tally(&lie, 0.0)[0], lie.columns);
            // (Not every column: where there is less room than snow, the
            // hollows are still a little lower than the lumps, and it
            // thins to a window's corners.)
            let buried = tally(&lie, 1000.0);
            assert!(buried[0] <= 2, "{buried:?}");
            assert!(buried[lie.deepest] > lie.columns / 5, "{buried:?}");
            // (On a window the few columns at either end are low.)
            let low: usize = buried[..lie.deepest / 2].iter().sum();
            assert!(
                low <= if lie.tapers { 2 * lie.deepest } else { 2 },
                "{buried:?}"
            );
        }
        assert_eq!(bottom(10_000.0).deepest, BANK);
        let roomy = Lie::on_a_window((0.0, 100.0), 900.0, 20.0, 500.0, 2.0, 1).unwrap();
        assert_eq!(roomy.deepest, BANK);
    }

    #[test]
    fn how_much_lies_is_the_same_whenever_it_is_asked_and_changes_a_pixel_at_a_time() {
        let storm = storm();
        for at in [0.0, 90.0, 2000.0, storm.thins, storm.thins + 400.0] {
            // Nothing but the seed and how far it has snowed has a say.
            assert_eq!(lying(&after(at), 0.0), lying(&after(at), 0.0));
            // It is reckoned in steps: the same all through one.
            let step = (at / STEP).floor() * STEP;
            assert_eq!(lying(&after(step), 0.0), lying(&after(step + 3.9), 0.0));
        }
        // Another seed has other weather, and so another drift.
        let other = Clock::at(CALM + 1, storm.thins);
        assert_ne!(lying(&other, 0.0), lying(&after(storm.thins), 0.0));
        // From one step to the next it changes by little: a column gains
        // or loses a pixel now and then, never two at once, and at many a
        // step nothing changes at all. Through a storm and the quarter of
        // an hour after it, on a window and along the bottom.
        let (window, bottom) = (on_a_window(1), bottom(62.0));
        let heights = |at: f64| {
            let lies = lying(&after(at), 0.0);
            (
                window.heights(|_| window.deep(lies), &[]),
                bottom.heights(|_| bottom.deep(lies), &[]),
            )
        };
        let mut was = heights(storm.begins);
        let (mut steps, mut changed) = (0, [0, 0]);
        let mut at = storm.begins;
        while at < storm.thins + 900.0 {
            at += STEP;
            let now = heights(at);
            for (a, b) in was.0.iter().zip(&now.0).chain(was.1.iter().zip(&now.1)) {
                assert!(a.abs_diff(*b) <= 1, "at {at}");
            }
            steps += 1;
            changed[0] += usize::from(was.0 != now.0);
            changed[1] += usize::from(was.1 != now.1);
            was = now;
        }
        assert!(steps > 300, "{steps}");
        assert!(changed[0] > 20 && changed[0] < steps - 60, "{changed:?}");
        assert!(changed[1] > 100 && changed[1] < steps - 30, "{changed:?}");
    }

    #[test]
    fn nothing_lies_when_it_begins_to_snow_nor_where_it_was_just_cleared() {
        // The snow begins with the app: bare then, a line some minutes
        // on.
        assert_eq!(lying(&after(0.0), 0.0), 0.0);
        assert!(lying(&after(30.0), 0.0) < 0.2);
        let lie = on_a_window(1);
        assert_eq!(tally(&lie, lie.deep(lying(&after(30.0), 0.0)))[0], 535);
        assert!(lying(&after(600.0), 0.0) > 0.5);
        // Cleared a moment ago there is none, whatever lay before, and
        // what falls from then on builds it again as it did at first.
        let at = storm().ends() + 10.0;
        assert!(lying(&after(at), 0.0) > 2.0);
        assert_eq!(lying(&after(at), at), 0.0);
        assert_eq!(lying(&after(at), at + 100.0), 0.0);
        let mut was = 0.0;
        for minute in 1..=8 {
            let later = at + f64::from(minute) * 60.0;
            let (all, since) = (lying(&after(later), 0.0), lying(&after(later), at));
            assert!(since > was && since < all, "minute {minute}: {since} {all}");
            was = since;
        }
        // Cleared long ago is as never cleared.
        let later = at + BACK + STEP;
        assert_eq!(lying(&after(later), at), lying(&after(later), 0.0));
        // Kept from frame to frame it is the same as worked out afresh,
        // for the windows and for the bottom, and follows the snow.
        let mut settled = Settled::default();
        for (at, since) in [
            (at, 0.0),
            (at + 60.0, at),
            (at + 61.0, at),
            (at + 900.0, at),
            (at + 5000.0, at),
        ] {
            let clock = after(at);
            let fresh = Lies {
                all: lying(&clock, 0.0),
                behind: lying(&clock, since),
                ahead: lying(&clock, 0.0),
            };
            assert_eq!(settled.lies(&clock, since, 0.0), fresh, "at {at}");
            assert_eq!(settled.lies(&clock, since, 0.0), fresh, "at {at}");
        }
        // It was worked out once for each of those, not once for each
        // time it was asked: and all through a step of the snow it is
        // not worked out again.
        let reckoned = settled.reckoned();
        assert!((4..=5).contains(&reckoned), "{reckoned}");
        let step = (at / STEP).floor() * STEP + 400.0;
        for tenth in 0..39 {
            settled.lies(&after(step + f64::from(tenth) / 10.0), at, 0.0);
        }
        assert_eq!(settled.reckoned(), reckoned + 1);
        // Where the plow got only part of the way, what it passed has
        // lain since then and the rest since the time before.
        let clock = after(at + 120.0);
        let lies = settled.lies(&clock, at, at - 4000.0);
        assert_eq!(lies.behind, lying(&clock, at));
        assert_eq!(lies.ahead, lies.all);
        assert!(lies.behind < lies.ahead);
    }

    #[test]
    fn its_top_is_uneven_and_the_same_every_time_and_each_stretch_has_its_own() {
        // A bank some ten pixels deep: lumps and hollows, every height
        // from six to nine is there, from one column to the next it goes
        // up or down by one at the most nearly everywhere, and it is
        // never level for long.
        let lie = bottom(62.0);
        let heights = lie.heights(|_| 10.0, &[]);
        assert_eq!(heights, lie.heights(|_| 10.0, &[]));
        for high in 6..=9 {
            assert!(heights.contains(&high), "{high}: {heights:?}");
        }
        let steps = heights
            .windows(2)
            .filter(|pair| pair[0].abs_diff(pair[1]) > 1)
            .count();
        assert!(steps < heights.len() / 20, "{steps}");
        let level = heights
            .windows(40)
            .filter(|run| run.iter().all(|high| *high == run[0]));
        assert_eq!(level.count(), 0);
        // On a window after a storm it is never level for long either.
        let heights = on_a_window(1).heights(|_| 7.0, &[]);
        let level = heights
            .windows(40)
            .filter(|run| run.iter().all(|high| *high == run[0]));
        assert_eq!(level.count(), 0, "{heights:?}");
        // The drift in another place has other lumps, and a window made
        // wider moves none of those it had (but where it thins to its
        // end).
        let (one, two) = (on_a_window(1), on_a_window(2));
        assert_ne!(one.heights(|_| 3.0, &[]), two.heights(|_| 3.0, &[]));
        let narrow = Lie::on_a_window((400.0, 118.0), 1500.0, 20.0, 33.0, 2.0, 1).unwrap();
        let (a, b) = (narrow.heights(|_| 3.0, &[]), one.heights(|_| 3.0, &[]));
        assert_eq!(a[..a.len() - 8], b[..a.len() - 8]);
    }

    #[test]
    fn on_a_window_it_lies_on_the_top_edge_between_the_round_corners_and_thins_to_its_ends() {
        let lie = on_a_window(7);
        assert_eq!((lie.left, lie.foot, lie.pixel), (420.0, 118.0, 4));
        assert_eq!((lie.columns, lie.deepest), (535, 8));
        let ((left, top), (wide, high)) = lie.place();
        // All of it is above the edge and none on the window, it ends
        // short of both corners, and it is no higher than what it may
        // fill of the row over the window, thirty-three pixels.
        assert_eq!((top + high, high), (118.0, 32.0));
        assert!(left >= 420.0 && left + wide <= 2560.0);
        // Buried, it still comes down to a single pixel at each end, or
        // to none, a pixel more with each column from the end.
        let heights = lie.heights(|_| 1000.0, &[]);
        assert!(heights[0] <= 1 && heights[heights.len() - 1] <= 1);
        for from_end in 0..8 {
            assert!(usize::from(heights[from_end]) <= from_end + 1);
            assert!(usize::from(heights[534 - from_end]) <= from_end + 1);
        }
        assert!(heights[1..heights.len() - 1].iter().all(|high| *high >= 1));
        assert!(heights.contains(&8));
        // With more of the row to fill it is higher, up to what a bank
        // may be; with none it is not there.
        let on = |room: f32| Lie::on_a_window((400.0, 118.0), 2580.0, 20.0, room, 2.0, 7);
        assert_eq!(on(13.0).map(|lie| lie.deepest), Some(3));
        assert_eq!(on(40.0).map(|lie| lie.deepest), Some(9));
        assert_eq!(on(400.0).map(|lie| lie.deepest), Some(BANK));
        assert_eq!(on(5.0).map(|lie| lie.deepest), Some(1));
        assert_eq!(on(4.0), None);
        // Along the bottom it goes from edge to edge, at full height, and
        // keeps a pixel of the screen below the band's upper edge.
        let low = bottom(42.0);
        assert_eq!(low.place(), ((0.0, 1560.0), (2600.0, 40.0)));
        assert_eq!(low.heights(|_| 1000.0, &[])[0], 10);
        assert_eq!(bottom(40.0).deepest, 9);
        assert_eq!(bottom(40.9).deepest, 9);
        assert_eq!(bottom(41.0).deepest, 10);
        // A window whose width is not a whole number of its pixels is
        // covered all the way, the last column cut off by the edge.
        let odd = Lie::along_the_bottom((2601, 1600), 42.0, 2.0).unwrap();
        assert_eq!(odd.columns, 651);
        // At one pixel to a point its pixels are two across.
        let plain = Lie::along_the_bottom((1300, 800), 21.0, 1.0).unwrap();
        assert_eq!((plain.columns, plain.pixel, plain.deepest), (650, 2, 10));
        // No window, no drift; nor with no band under the sessions, nor
        // on a window with no room between its corners.
        assert_eq!(Lie::along_the_bottom((0, 0), 42.0, 2.0), None);
        assert_eq!(Lie::along_the_bottom((2600, 1600), 4.9, 2.0), None);
        let least = Lie::along_the_bottom((2600, 1600), 5.0, 2.0).unwrap();
        assert_eq!(least.deepest, 1);
        assert_eq!(Lie::on_a_window((0.0, 0.0), 60.0, 20.0, 10.0, 2.0, 1), None);
        // The drift is the place's: whichever session's window is there,
        // it lies the same.
        assert_eq!(on_a_window(0).which, 1);
        assert_eq!(on_a_window(0), on_a_window(0));
        assert_ne!(on_a_window(0).which, on_a_window(1).which);
    }

    /// Whether a column so high, its left edge at `left`, meets a patch.
    fn meets(lie: &Lie, left: f32, high: u8, patch: &Patch) -> bool {
        let pixel = lie.pixel as f32;
        let top = lie.foot - (u32::from(high) * lie.pixel) as f32;
        high > 0
            && left < patch.to.0
            && left + pixel > patch.from.0
            && top < patch.to.1
            && lie.foot > patch.from.1
    }

    #[test]
    fn it_stops_short_of_a_label_above_it_and_is_not_there_where_one_would_be_met() {
        let lie = on_a_window(7);
        // A window's title: its lower edge ten pixels above the window's
        // top, from 412 to 760 across. A tag whose lower edge is six
        // above it. And a button far to the right that comes down to the
        // edge itself.
        let title = patch((412.0, 78.0), (760.0, 108.0));
        let tag = patch((1500.0, 82.0), (1700.0, 112.0));
        let button = patch((2300.0, 90.0), (2360.0, 118.0));
        // What is far above, below the edge, or beside the window has no
        // say.
        let far = [
            patch((1000.0, 20.0), (1400.0, 60.0)),
            patch((1000.0, 118.0), (1400.0, 160.0)),
            patch((0.0, 90.0), (410.0, 118.0)),
        ];
        assert_eq!(lie.near(&far), []);
        // Nor has the window it lies on, whose top edge is the line
        // (which is on a whole pixel, as the edge need not be), nor the
        // window beside that one.
        let under = [
            patch((400.0, 118.0), (2580.0, 1500.0)),
            patch((400.0, 117.6), (2580.0, 1500.0)),
            patch((2600.0, 117.6), (3000.0, 1500.0)),
        ];
        assert_eq!(lie.near(&under), []);
        let clear = [title, tag, button, far[0], far[1], far[2]];
        let near = lie.near(&clear);
        assert_eq!(near, [title, tag, button]);
        let buried = lie.heights(|_| 1000.0, &near);
        let free = lie.heights(|_| 1000.0, &[]);
        let mut under = [0, 0, 0];
        for (index, (high, free)) in buried.iter().zip(&free).enumerate() {
            let left = lie.column(index);
            // No column meets any of them, however deep the snow.
            for patch in &near {
                assert!(!meets(&lie, left, *high, patch), "column {index}");
            }
            if left + 4.0 > 412.0 && left < 760.0 {
                // Under the title there is room for two pixels.
                assert!(*high <= 2 && high <= free, "column {index}");
                under[0] += 1;
            } else if left + 4.0 > 1500.0 && left < 1700.0 {
                // Under the tag for one.
                assert!(*high <= 1, "column {index}");
                under[1] += usize::from(*high);
            } else if left + 4.0 > 2300.0 && left < 2360.0 {
                assert_eq!(*high, 0, "column {index}");
                under[2] += 1;
            } else {
                assert_eq!(high, free, "column {index}");
            }
        }
        // (Under the tag nearly every column is a pixel high.)
        assert_eq!((under[0], under[2]), (85, 15));
        assert!(under[1] > 40, "{under:?}");
    }

    #[test]
    fn along_the_bottom_it_banks_up_beside_a_label_and_stops_below_it() {
        // The band sixty-two pixels high, and in it a label, such as the
        // one that says how many sessions wait further down a stack: from
        // 412 to 588 across, its lower edge twenty pixels above the
        // window's. (Not the tag under the focused window, nor the button
        // under the stack: those are not among what it is told to keep
        // clear of, see the test of what it passes behind.)
        let lie = bottom(62.0);
        let label = patch((412.0, 1552.0), (588.0, 1580.0));
        // A label well above the band has no say, one standing on the
        // window's edge has no snow under it.
        let above = patch((800.0, 1400.0), (1000.0, 1530.0));
        let standing = patch((1200.0, 1560.0), (1400.0, 1600.0));
        assert_eq!(lie.near(&[label, above, standing]), [label, standing]);
        let near = [label, standing];
        for deep in [1.0, 4.0, 11.0, 1000.0] {
            let heights = lie.heights(|_| deep, &near);
            let free = lie.heights(|_| deep, &[]);
            for (index, (high, free)) in heights.iter().zip(&free).enumerate() {
                let left = lie.column(index);
                assert!(!meets(&lie, left, *high, &label), "column {index}");
                assert!(!meets(&lie, left, *high, &standing), "column {index}");
                if left + 4.0 > 412.0 && left < 588.0 {
                    // Under the label: four pixels at the most, a pixel of
                    // the screen and more to spare.
                    assert!(*high <= 4 && high <= free, "column {index}");
                } else if left + 4.0 > 1200.0 && left < 1400.0 {
                    assert_eq!(*high, 0, "column {index}");
                } else {
                    // Beside it the bank is as high as anywhere.
                    assert_eq!(high, free, "column {index}");
                }
            }
        }
        // Deep snow is higher beside the label than under it, and under it
        // still uneven.
        let heights = lie.heights(|_| 11.0, &near);
        assert!(heights[100] > 4 && heights[149] > 4, "{heights:?}");
        let under = &heights[103..147];
        assert!(under.contains(&3) && under.contains(&4), "{under:?}");
        // While the plow is crossing, what is behind its blade is bare
        // and what is ahead as deep as it was.
        let passed = lie.behind(1000.0);
        assert_eq!(passed, 250);
        let deep = |index: usize| if index < passed { 0.0 } else { 11.0 };
        let heights = lie.heights(deep, &[]);
        assert!(heights[..250].iter().all(|high| *high == 0));
        assert!(heights[250..].iter().all(|high| *high >= 5));
        // A column is behind the blade once all of it is: none before
        // the plow is in the window, all when it has left.
        assert_eq!((lie.behind(-120.0), lie.behind(0.0)), (0, 0));
        assert_eq!((lie.behind(3.9), lie.behind(4.0)), (0, 1));
        assert_eq!((lie.behind(895.999_94), lie.behind(893.0)), (224, 223));
        assert_eq!((lie.behind(2599.0), lie.behind(2600.0)), (649, 650));
        assert_eq!((lie.behind(1e9), lie.behind(f32::MAX)), (650, 650));
    }

    /// Which of the snow's shades a colour is, from the crust (0) down;
    /// a sparkle is none of them.
    fn shade_of(colour: [u8; 3]) -> Option<usize> {
        SHADES.iter().position(|shade| *shade == colour)
    }

    #[test]
    fn its_picture_is_the_snow_from_the_foot_up_and_see_through_above_it() {
        let heights = [0, 1, 3, 5];
        let rgba = picture(&heights, 5, 0, 0..4);
        assert_eq!(rgba.len(), 4 * 5 * 4);
        let at = |column: usize, row: usize| -> [u8; 4] {
            rgba[(row * 4 + column) * 4..][..4].try_into().unwrap()
        };
        for (column, high) in heights.iter().enumerate() {
            for row in 0..5 {
                let [r, g, b, a] = at(column, row);
                if 5 - row > usize::from(*high) {
                    // Nothing where nothing lies.
                    assert_eq!([r, g, b, a], [0; 4], "{column} {row}");
                } else {
                    // Snow, of one of its colours, and nothing shows
                    // through it.
                    assert_eq!(a, 0xff);
                    assert!([r, g, b] == SPARKLE || shade_of([r, g, b]).is_some());
                    let up = (5 - row) as u8;
                    assert_eq!(Some([r, g, b]), shade(&heights, 0, column, up));
                }
            }
        }
        // As high as it is asked for, and no higher.
        assert_eq!(picture(&[1, 2], 2, 0, 0..2).len(), 2 * 2 * 4);
        // Some columns of it are those columns of the whole, pixel for
        // pixel: so a part of a picture can be made again by itself.
        let lie = bottom(62.0);
        let heights = lie.heights(|_| 11.0, &[]);
        let whole = picture(&heights, lie.deepest, lie.which, 0..lie.columns);
        for columns in [0..1, 0..7, 100..103, 640..650, 0..650] {
            let part = picture(&heights, lie.deepest, lie.which, columns.clone());
            let wide = columns.len() * 4;
            assert_eq!(part.len(), wide * lie.deepest);
            for row in 0..lie.deepest {
                let from = (row * lie.columns + columns.start) * 4;
                assert_eq!(part[row * wide..][..wide], whole[from..from + wide]);
            }
        }
        // And it is the same every time it is made.
        assert_eq!(whole, picture(&heights, lie.deepest, lie.which, 0..650));
    }

    #[test]
    fn its_crust_is_bright_and_a_deep_bank_darkens_toward_its_foot() {
        // The colours go from light to dark, and from warm to cool: the
        // crust has least blue for its red, the foot most.
        for pair in SHADES.windows(2) {
            let light = |c: [u8; 3]| c.iter().map(|part| u32::from(*part)).sum::<u32>();
            assert!(light(pair[0]) > light(pair[1]) + 20, "{pair:?}");
            let cool = |c: [u8; 3]| i32::from(c[2]) - i32::from(c[0]);
            assert!(cool(pair[0]) < cool(pair[1]), "{pair:?}");
        }
        assert!(SHADES[0][0] > SHADES[0][2] && SHADES[0][0] > 0xf0);
        // A level bank twelve pixels deep. Its top row is all crust.
        let heights = [12u8; 200];
        let row = |under: u8| -> Vec<usize> {
            (1..199)
                .filter_map(|column| shade(&heights, 0, column, 12 - under))
                .filter_map(shade_of)
                .collect()
        };
        assert!(row(0).iter().all(|shade| *shade == 0));
        // Under it nothing is crust. In the middle of each shade's rows
        // every pixel is of that shade; where two shades meet, the row
        // either side of the line is mostly its own and has some of the
        // other scattered in it, and nothing else.
        for (under, shades) in [
            (1, vec![1]),
            (2, vec![1, 2]),
            (3, vec![2, 1]),
            (4, vec![2]),
            (5, vec![2, 3]),
            (6, vec![3, 2]),
            (7, vec![3]),
            (8, vec![3]),
            (9, vec![3, 4]),
            (10, vec![4, 3]),
            (11, vec![4]),
        ] {
            let row = row(under);
            assert_eq!(row.len(), 198);
            let of = |shade: usize| row.iter().filter(|of| **of == shade).count();
            let other = shades.get(1).map_or(0, |other| of(*other));
            assert_eq!(of(shades[0]) + other, 198, "{under}");
            if shades.len() > 1 {
                assert!(other > 25 && other < 75, "{under}: {other}");
            }
        }
        // A thin drift has no dark in it: a pixel or two high, as an
        // ordinary fall leaves it, it is crust and the shade under it.
        let lie = on_a_window(3);
        let heights = lie.heights(|_| 2.0, &[]);
        let (mut crust, mut body) = (0, 0);
        for (column, high) in heights.iter().enumerate() {
            for up in 1..=*high {
                match shade(&heights, lie.which, column, up).unwrap() {
                    colour if colour == SPARKLE || colour == SHADES[0] => crust += 1,
                    colour if colour == SHADES[1] => body += 1,
                    colour => panic!("{colour:?} in column {column}"),
                }
            }
        }
        assert!(crust > body && body > 100, "{crust} {body}");
        // The line a light fall leaves is mostly crust.
        let heights = lie.heights(|_| 1.0, &[]);
        let colours: Vec<[u8; 3]> = (0..lie.columns)
            .filter_map(|column| shade(&heights, lie.which, column, 1))
            .collect();
        let crust = colours.iter().filter(|colour| **colour != SHADES[1]);
        assert!(crust.count() * 10 >= colours.len() * 7 && colours.len() > 100);
    }

    #[test]
    fn the_side_of_a_lump_away_from_the_light_is_a_shade_darker() {
        // One lump: up from the left, where the light is, level on top,
        // and down to the right.
        let heights = [2, 2, 3, 4, 5, 5, 5, 4, 3, 2, 2];
        let top = |column: usize| {
            let colour = shade(&heights, 0, column, heights[column]).unwrap();
            if colour == SPARKLE {
                Some(0)
            } else {
                shade_of(colour)
            }
        };
        // Facing the light and on top it is crust; on the way down, the
        // top of every column is the shade under the crust.
        for column in 0..=5 {
            assert_eq!(top(column), Some(0), "column {column}");
        }
        for column in 6..=8 {
            assert_eq!(top(column), Some(1), "column {column}");
        }
        assert_eq!((top(9), top(10)), (Some(0), Some(0)));
        // A step down of more than a pixel: every pixel of its bare side
        // is a shade darker than it would be inside the bank. A step up
        // as high is as bright as the crust all the way.
        let level = [9u8; 6];
        let down = [9, 9, 9, 5, 5, 5];
        let up = [5, 5, 5, 9, 9, 9];
        // (A sparkle is on the crust.)
        let of = |heights: &[u8], column: usize, high: u8| {
            let colour = shade(heights, 0, column, high).unwrap();
            shade_of(colour).unwrap_or(0)
        };
        for high in 6..=9 {
            assert_eq!(of(&down, 2, high), of(&level, 2, high) + 1, "{high}");
            assert_eq!(of(&up, 3, high), 0, "{high}");
        }
        // Below the step both are as inside the bank.
        for high in 1..=5 {
            assert_eq!(shade(&down, 0, 2, high), shade(&level, 0, 2, high));
            assert_eq!(shade(&up, 0, 3, high), shade(&level, 0, 3, high));
        }
        // A pixel by itself is crust: the light is on it.
        let alone = shade(&[0, 1, 0], 7, 1, 1).unwrap();
        assert!(alone == SPARKLE || alone == SHADES[0]);
        // At the ends of a stretch the snow is taken to go on as it is:
        // the last column of a level bank has no bare side.
        for (column, high) in [(0, 9), (5, 9), (0, 4), (5, 4)] {
            let colour = shade(&level, 0, column, high).unwrap();
            let within = if high == 9 { 0..=0 } else { 2..=3 };
            assert!(colour == SPARKLE || within.contains(&shade_of(colour).unwrap()));
        }
    }

    #[test]
    fn a_pixel_keeps_its_colour_when_the_column_beside_it_changes_unless_that_bares_or_covers_it() {
        // A bank as a storm leaves it. One column at a time gains a
        // pixel, or loses one: nothing changes but in that column and,
        // in the one either side of it, the single pixel beside its top.
        let lie = bottom(62.0);
        let heights = lie.heights(|_| 11.0, &[]);
        let all = |heights: &[u8]| -> Vec<Vec<Option<[u8; 3]>>> {
            (0..heights.len())
                .map(|column| {
                    (1..=15)
                        .map(|up| shade(heights, lie.which, column, up))
                        .collect()
                })
                .collect()
        };
        let before = all(&heights);
        let mut beside = 0;
        for column in (1..649).step_by(3) {
            for by in [1i8, -1] {
                let mut changed = heights.clone();
                changed[column] = changed[column].saturating_add_signed(by);
                let after = all(&changed);
                for (other, (was, now)) in before.iter().zip(&after).enumerate() {
                    let differ = was.iter().zip(now).filter(|(was, now)| was != now).count();
                    if other.abs_diff(column) > 1 {
                        assert_eq!(differ, 0, "column {column}, {other}");
                    } else if other != column {
                        assert!(differ <= 1, "column {column}, {other}");
                        beside += differ;
                    }
                }
            }
        }
        // (Not nothing: the bare side of a lump is shaded as it is bared.)
        assert!(beside > 100, "{beside}");
        // And as a column grows, the scattered pixels in it stay where
        // they are in the bank: which of its pixels take the shade of
        // the next row is a matter of the place. So a pixel only ever
        // gets darker as snow comes to lie on it, a shade at a time.
        for column in 20..60 {
            for up in 1..=6u8 {
                let shades: Vec<usize> = (10..=14u8)
                    .filter_map(|high| shade(&[high; 80], 0, column, up))
                    .filter_map(shade_of)
                    .collect();
                assert_eq!(shades.len(), 5);
                for pair in shades.windows(2) {
                    assert!(pair[1] == pair[0] || pair[1] == pair[0] + 1, "{shades:?}");
                }
            }
        }
    }

    #[test]
    fn a_sparkle_is_on_the_crust_here_and_there_and_never_two_together() {
        let heights = [6u8; 650];
        let sparkles = |which: u64| -> Vec<usize> {
            (0..650)
                .filter(|column| shade(&heights, which, *column, 6) == Some(SPARKLE))
                .collect()
        };
        // One column in nineteen or so, none next to another, and each
        // stretch has its own.
        let here = sparkles(0);
        assert!(here.len() > 18 && here.len() < 55, "{}", here.len());
        assert!(here.windows(2).all(|pair| pair[1] - pair[0] > 1));
        assert_ne!(here, sparkles(1));
        assert_eq!(here, sparkles(0));
        // Only on the crust: no pixel under it sparkles, nor the top of
        // a column that is in the shade.
        for column in 0..650 {
            for up in 1..6 {
                assert_ne!(shade(&heights, 0, column, up), Some(SPARKLE));
            }
        }
        let mut stepped = heights;
        for column in &here {
            if column + 1 < 650 {
                stepped[column + 1] = 4;
            }
        }
        for column in &here {
            assert_ne!(shade(&stepped, 0, *column, 6), Some(SPARKLE));
        }
    }

    #[test]
    fn along_the_bottom_it_fills_the_band_up_to_the_windows_edge_and_is_never_on_a_window() {
        // The band under the sessions' windows as the app lays it out, in
        // a window of 1300 by 800 points and in one of 1728 by 1000, at
        // two pixels to a point and at one: how many of its pixels the
        // bank may be high, and how far its top then is from the windows'
        // lower edge.
        for (viewport, scale, band, deepest, short) in [
            ((2600, 1600), 2.0, 73.0, 18, 1.0),
            ((3456, 2000), 2.0, 63.0, 15, 3.0),
            ((1300, 800), 1.0, 37.0, 18, 1.0),
            ((1728, 1000), 1.0, 32.0, 15, 2.0),
        ] {
            let lie = Lie::along_the_bottom(viewport, band, scale).unwrap();
            let ((_, top), (_, high)) = lie.place();
            let edge = viewport.1 as f32 - band;
            assert_eq!(lie.deepest, deepest, "{viewport:?}");
            assert_eq!((top + high, top - edge), (viewport.1 as f32, short));
        }
        // Whatever the band and the scale: its foot is the bottom of the
        // window, and its top a pixel of the screen under the windows'
        // edge at the least, and as near that as its own pixels let it
        // be (unless it is as high as any bank may be).
        let height = 1600.0;
        let mut seen = 0;
        for scale in [1.0, 1.5, 2.0, 3.0] {
            let pixel = pixel(scale) as f32;
            for tenth in 20..1300 {
                let band = tenth as f32 / 10.0;
                let edge = height - band;
                let Some(lie) = Lie::along_the_bottom((2600, 1600), band, scale) else {
                    assert!(band - 1.0 < pixel, "{band} at {scale}");
                    continue;
                };
                let ((_, top), (_, high)) = lie.place();
                assert_eq!(top + high, height);
                assert!(top >= edge + 1.0, "{band} at {scale}: {top}");
                if lie.deepest < BANK {
                    assert!(top < edge + 1.0 + pixel, "{band} at {scale}: {top}");
                }
                // Buried, it comes up to there under a window at rest,
                // which takes nothing from it, and no column is on the
                // window.
                let window = patch((400.0, 100.0), (2580.0, edge));
                let buried = lie.heights(|_| 1e9, &lie.near(&[window]));
                assert_eq!(buried, lie.heights(|_| 1e9, &[]));
                assert!(buried.contains(&(lie.deepest as u8)));
                // Nor on one that is lower than the band says (a window
                // on its way, or one the layout has yet to move): under
                // that one it stops short, as under anything.
                let low = patch((400.0, 100.0), (2580.0, edge + 2.0 * pixel + 1.5));
                let under = lie.heights(|_| 1e9, &lie.near(&[low]));
                for (index, high) in buried.iter().zip(&under).enumerate() {
                    let left = lie.column(index);
                    assert!(!meets(&lie, left, *high.0, &window), "{band} {index}");
                    assert!(!meets(&lie, left, *high.1, &low), "{band} {index}");
                }
                seen += 1;
            }
        }
        assert!(seen > 4 * 1200, "{seen}");
        // When as much lies as a storm leaves at its thickest, the highest
        // lumps are up against the windows' edge, a few columns of each,
        // and every hollow is well below it.
        let lie = bottom(73.0);
        let thickest = lie.heights(|_| lie.deep(BANKED), &[]);
        let tally = tally(&lie, lie.deep(BANKED));
        assert_eq!(thickest.iter().max(), Some(&18));
        assert!(tally[18] > 5 && tally[18] < lie.columns / 20, "{tally:?}");
        assert_eq!(tally[..10].iter().sum::<usize>(), 0, "{tally:?}");
        assert!(tally[10..=13].iter().sum::<usize>() > 150, "{tally:?}");
        // A storm that leaves less does not bring it up to the edge.
        let lesser = lie.heights(|_| lie.deep(3.1), &[]);
        let most = *lesser.iter().max().unwrap();
        assert!((12..=14).contains(&most), "{most}");
        // And with no storm it is the thin layer an ordinary fall leaves:
        // no column is higher than two pixels, whatever falls and
        // whatever room there is.
        for tenth in 0..=17 {
            let lies = f64::from(tenth) / 10.0;
            let line = lie.heights(|_| lie.deep(lies), &[]);
            assert!(line.iter().all(|high| *high <= 2), "{lies}");
        }
    }

    #[test]
    fn it_passes_behind_what_it_is_not_told_to_keep_clear_of_and_says_where_it_reaches_it() {
        // The band as the app lays it out, seventy-three pixels high. In
        // it the tag under the focused window, ten pixels under the
        // window's edge and thirty-six over the bottom; over a part of it
        // the button under a full stack, its lower edge forty-eight
        // pixels over the bottom; and a label, as high as the tag is.
        let lie = bottom(73.0);
        let tag = patch((412.0, 1537.0), (588.0, 1564.0));
        let button = patch((68.0, 1484.0), (620.0, 1552.0));
        let label = patch((700.0, 1537.0), (900.0, 1564.0));
        // It is told of the label, and not of the two it passes behind.
        let near = lie.near(&[label]);
        assert_eq!(near, [label]);
        let thickest = lie.deep(BANKED);
        for deep in [1.0, 6.0, 12.0, 14.0, thickest, 1000.0] {
            let heights = lie.heights(|_| deep, &near);
            let free = lie.heights(|_| deep, &[]);
            for (index, (high, free)) in heights.iter().zip(&free).enumerate() {
                let left = lie.column(index);
                if left + 4.0 > 700.0 && left < 900.0 {
                    // Under the label it stops short, as it ever did.
                    assert!(!meets(&lie, left, *high, &label), "column {index}");
                    assert!(*high <= 8 && high <= free, "column {index}");
                } else {
                    // Everywhere else, behind the tag and the button
                    // too, it is as high as with nothing there.
                    assert_eq!(high, free, "column {index}");
                }
            }
            // It has reached the tag once a column under it is higher
            // than the tag's lower edge, nine of its pixels over the
            // bottom; the button, once one is higher than twelve; and
            // the label never.
            let highest = |columns: Range<usize>| heights[columns].iter().copied().max();
            assert_eq!(lie.reaches(&heights, &tag), highest(103..147) > Some(9));
            assert_eq!(lie.reaches(&heights, &button), highest(17..155) > Some(12));
            assert!(!lie.reaches(&heights, &label), "{deep}");
            // A line of single pixels reaches neither, and a bank as a
            // storm leaves it both.
            if deep <= 6.0 {
                assert!(!lie.reaches(&heights, &tag) && !lie.reaches(&heights, &button));
            }
            if deep >= thickest {
                assert!(lie.reaches(&heights, &tag) && lie.reaches(&heights, &button));
            }
        }
        // Level snow ten pixels high, its top at 1560: what comes down
        // into it is reached, what ends on it or above it is not.
        let level = vec![10u8; lie.columns];
        assert!(lie.reaches(&level, &patch((100.0, 1500.0), (200.0, 1561.0))));
        assert!(!lie.reaches(&level, &patch((100.0, 1500.0), (200.0, 1560.0))));
        assert!(!lie.reaches(&level, &patch((100.0, 1400.0), (200.0, 1500.0))));
        // Where nothing lies nothing is reached, nor is anything by a
        // picture that has no columns yet.
        assert!(!lie.reaches(&vec![0; lie.columns], &tag));
        assert!(!lie.reaches(&[], &tag));
        // Only the columns under a thing count: one column of snow, from
        // 600 to 604 across.
        let mut one = vec![0u8; lie.columns];
        one[150] = 18;
        assert!(lie.reaches(&one, &patch((603.0, 1540.0), (700.0, 1560.0))));
        assert!(!lie.reaches(&one, &patch((604.0, 1540.0), (700.0, 1560.0))));
        assert!(lie.reaches(&one, &patch((500.0, 1540.0), (601.0, 1560.0))));
        assert!(!lie.reaches(&one, &patch((500.0, 1540.0), (600.0, 1560.0))));
        // What is beside the window or under its bottom edge is not
        // reached; what hangs over its side is, by the columns it is
        // over.
        assert!(!lie.reaches(&level, &patch((-300.0, 1540.0), (-10.0, 1590.0))));
        assert!(!lie.reaches(&level, &patch((2600.0, 1540.0), (2900.0, 1590.0))));
        assert!(!lie.reaches(&level, &patch((100.0, 1600.0), (200.0, 1650.0))));
        assert!(lie.reaches(&level, &patch((-300.0, 1540.0), (2.0, 1590.0))));
        assert!(lie.reaches(&level, &patch((2598.0, 1540.0), (2900.0, 1590.0))));
    }

    #[test]
    fn one_who_may_not_stand_as_high_as_the_bank_is_deep_wades_in_it() {
        // In an ordinary fall he stands on the snow: nothing is drawn
        // before his feet, nor where he is within a pixel of on top.
        assert_eq!(lip(&[1, 2, 1, 1, 2, 2, 1, 1], 1, 4), [0; 8]);
        assert_eq!(lip(&[2; 8], 2, 4), [0; 8]);
        assert_eq!(lip(&[4, 4, 5, 4, 4, 4], 4, 4), [0; 6]);
        // In a level bank far deeper than he stands: a pixel short of as
        // deep as he may wade, and less toward his either side.
        assert_eq!(lip(&[18; 8], 3, 4), [1, 2, 3, 3, 3, 3, 2, 1]);
        // It goes by the bank's own lumps: all of it on a lump, a pixel
        // less in a dip.
        let bank = [16, 16, 17, 19, 20, 19, 17, 16, 15, 15];
        assert_eq!(lip(&bank, 3, 4), [1, 2, 3, 4, 4, 4, 3, 2, 2, 1]);
        // And never over the bank's own top, where that is not far over
        // his feet.
        assert_eq!(lip(&[5, 5, 4, 6, 5, 5], 3, 4), [1, 2, 1, 3, 2, 1]);
        // A small one wades a pixel deep; one who does not wade, not at
        // all.
        assert_eq!(lip(&[18; 5], 0, 1), [1; 5]);
        assert_eq!(lip(&[18; 5], 0, 0), [0; 5]);
        assert_eq!(lip(&[], 0, 4), [0u8; 0]);

        // Its picture is the bank's own, the pixels just over his feet:
        // drawn over him, nothing of it is to be seen but that his feet
        // are not.
        let bank: Vec<u8> = (0..40).map(|at| 14 + (at % 5) as u8).collect();
        let (first, stands, rows) = (10, 3, 4);
        let before = lip(&bank[10..18], stands, 4);
        let rgba = lip_picture(&bank, 7, first, &before, stands, rows);
        let whole = picture(&bank, 18, 7, 10..18);
        assert_eq!(rgba.len(), 8 * rows * 4);
        for (index, high) in before.iter().enumerate() {
            for over in 1..=rows {
                let mine = &rgba[((rows - over) * 8 + index) * 4..][..4];
                let its = &whole[((18 - stands - over) * 8 + index) * 4..][..4];
                if over <= usize::from(*high) {
                    assert_eq!((mine, mine[3]), (its, 0xff), "{index} {over}");
                } else {
                    assert_eq!(mine, [0; 4], "{index} {over}");
                }
            }
        }
        // One on his way in, half left of the bank: there is none there.
        let rgba = lip_picture(&bank, 7, -3, &[2; 8], stands, rows);
        for row in 0..rows {
            assert_eq!(&rgba[row * 8 * 4..][..3 * 4], [0; 12]);
        }
        assert_eq!(rgba[(3 * 8 + 3) * 4 + 3], 0xff);
    }

    #[test]
    fn it_says_how_much_lies() {
        let line = describe(Lies::default(), 1.0, (2, 15));
        assert_eq!(
            line,
            "drift: lying=0.00 windows=0.00 of 2 bottom=0.00 of 15"
        );
        // After a storm: more than the windows have room for, and along
        // the bottom, cleared a moment ago, nothing.
        let at = storm().ends() + 10.0;
        let lies = Settled::default().lies(&after(at + 8.0), at, 0.0);
        let line = describe(lies, 1.0, (2, 15));
        assert!(line.starts_with("drift: lying=2."), "{line}");
        assert!(
            line.contains(" windows=2.00 of 2 bottom=0.") && line.ends_with(" of 15"),
            "{line}"
        );
        // Where the plow got a third of the way: both parts.
        let line = describe(lies, 0.34, (2, 15));
        assert!(line.contains(" windows=2.00 of 2 bottom=0."), "{line}");
        // (How much a storm leaves is the storm's own: a good part of the
        // room and no more than it, whichever storm this is.)
        let banked = |line: &str, after: &str| -> f64 {
            let rest = line.split(after).nth(1).unwrap_or_else(|| panic!("{line}"));
            let figure: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            figure.parse().unwrap_or_else(|_| panic!("{line}"))
        };
        let beyond = banked(
            &line,
            " of 15 where the plow got to (the first 34% of it) and ",
        );
        assert!((5.0..=15.0).contains(&beyond), "{line}");
        assert!(line.ends_with(" beyond"), "{line}");
        // And where it did not drive: what lay there before.
        let line = describe(lies, 0.0, (2, 15));
        assert_eq!(banked(&line, " bottom="), beyond, "{line}");
        assert!(line.ends_with(" of 15"), "{line}");
        // Deeper than the band has room for, it is said to be as high as
        // the band.
        let buried = Lies {
            all: 4.5,
            behind: 4.5,
            ahead: 4.5,
        };
        let line = describe(buried, 1.0, (2, 15));
        assert!(line.ends_with(" bottom=15.00 of 15"), "{line}");
    }

    #[test]
    fn a_track_fills_with_drifting_snow_in_minutes_in_a_storm_and_slower_in_an_ordinary_fall() {
        // A track made in a storm's deep bank, at its height, and what lies
        // in it so many minutes by the clock on the wall later: as a share
        // of what it lacks of the bank around it.
        let storm = storm();
        let made = storm.begins + 80.0;
        let speed = super::super::weather(CALM, made).speed;
        let filled = |made: f64, speed: f64, minutes: f64| {
            let clock = after(made + minutes * 60.0 * speed);
            let (fell, all) = (lying(&clock, made), lying(&clock, 0.0));
            (refilled(&clock, made) - fell) / (all - fell)
        };
        // Plainly within a minute or two, as full as the rest in four or
        // five; not at once.
        assert!(filled(made, speed, 0.25) < 0.25);
        assert!(filled(made, speed, 1.0) > 0.4);
        assert!(filled(made, speed, 2.0) > 0.7);
        assert!(filled(made, speed, 3.0) > 0.9);
        assert!(filled(made, speed, 5.0) > 0.93);
        // And so the bank in it is as deep as the bank around it by then,
        // and a minute in, it is plainly deeper than the snow that fell
        // in it alone would make it.
        let depths = |minutes: f64| {
            let clock = after(made + minutes * 60.0 * speed);
            [
                lying(&clock, made),
                refilled(&clock, made),
                lying(&clock, 0.0),
            ]
            .map(|lying| bank(lying, BANK))
        };
        let [_, filled_up, around] = depths(4.0);
        assert!(filled_up > around - 0.5, "{filled_up} {around}");
        let [fell, drifted, around] = depths(1.0);
        assert!(
            drifted - fell > 0.4 * (around - fell),
            "{fell} {drifted} {around}"
        );
        assert!(drifted - fell > 2.0, "{fell} {drifted} {around}");
        // An ordinary fall drifts some ten times slower.
        let calm = when(CALM, 0.0, Look::Usual).unwrap();
        assert!(filled(calm, 1.0, 4.0) < 0.35);
        assert!(filled(calm, 1.0, 10.0) > 0.45);
        // It never has more than the rest, and while it does not snow
        // more, nothing comes.
        for minutes in [0.0, 1.0, 3.0, 10.0] {
            let clock = after(made + minutes * 60.0 * speed);
            assert!(refilled(&clock, made) <= lying(&clock, 0.0) + 1e-9);
        }
        assert_eq!(refilled(&after(made), made), 0.0);
    }
}
