//! The card that comes up beside a gift or a Christmas cookie had for the first
//! time: its group of the page of things had (see `settings::achievements`) in
//! small, with its place there lit, into which a copy of it flies and is filled
//! in.
//!
//! It comes up soon after the name (`UP`): its heading and count, and
//! every place there is, those had in colour and the rest question marks, drawn
//! by the page's own drawing (`settings::Shelf::small`). The copy sets out from
//! the gift (`SETS_OUT`), goes there in an arc, growing small, and lands with a
//! little squash; the question mark gives way, a glint and a few sparkles run
//! over the place, and the count goes up by one with a small hop. With the last
//! there is to be had, a glint runs over all of them. The gift itself stays
//! where it is all the while, with its name. Of a cookie nothing is left by
//! then: a whole little one rises from where it was, and goes.
//!
//! All of that goes by the time since the click (`Filler::step`). There is one
//! card for each group, for all of it that is opened while that is up: each
//! lands in its turn (`TURN`). A gift's card stays for the last gift that has not
//! gone, and goes as that begins to go, by itself or clicked away. A cookie's
//! has a time of its own after the last has landed (`LOOKED_AT`), since the
//! cookie is gone before.
//!
//! Where it is (`placed`) is settled as it comes up, and it stays there: as near
//! the gift as there is room, on any side, and never over the gift or its name,
//! what a present is never over, anything else that is read or clicked but the
//! text in the sessions' windows, another present, or the other group's card.
//! Where there is no such place near there is no card; but if it is only for the
//! other card that there is none, it comes up after that. If something of all
//! that comes to be under it later, it goes. It is under an open panel. A left
//! click on it opens the page.
//!
//! It asks for frames of its own only while something on it moves, which is
//! about a second in all beside those the opening has anyway.
//!
//! Which groups of things have a card is a word with each group
//! (`settings::filled_in`).

use super::signs::{NoteStyle, note_label, note_rows};
use super::unwrapping::{EARLY, Stretch};
use super::*;
use crate::config::achievements;
use crate::santa::gift::colour;
use crate::settings::{Lit, Shelf};

/// How long after the name of what was opened the card comes up, and the copy
/// sets out; how long that flies, and how long all that its landing brings
/// about takes, the squash first. In milliseconds.
const UP: u64 = 400;
const SETS_OUT: u64 = 700;
const FLIES: u64 = 700;
const LANDS: u64 = 600;
const SQUASH: u64 = 180;
/// How long after one the next lands at the least, where several were opened
/// close together.
const TURN: u64 = 950;
/// How long a cookie's card stays after the last has landed.
const LOOKED_AT: u64 = 3000;
/// How long the glint over all of them takes, with the last there is.
const ALL_GLINT: u64 = 1100;
/// How long the card takes to come up, and to go.
const COMES: u64 = 180;
const GOES: u64 = 220;
/// How often what is drawn on it changes while something glints.
const STEP: u64 = 33;

/// How large a card is: a cell of the page on it, in points; and the letters over
/// it against the app's own, but no higher than that, in points, however large
/// those are.
struct Large {
    cell: (f32, f32),
    letters: f32,
    highest: f32,
}

/// How large it may be, the first that there is a place for: so that each pixel of
/// what is had is two by two of a Retina screen's, as on the page; and in a
/// window too small for that, half as large.
const SIZES: [Large; 2] = [
    Large {
        cell: (8.0, 14.0),
        letters: 1.0,
        highest: 18.0,
    },
    Large {
        cell: (4.0, 7.0),
        letters: 0.85,
        highest: 14.5,
    },
];
/// In points: the room at its edge, and between its heading and its places; how
/// far it keeps from what it is clear of, and how far from the gift it may be at
/// the most.
const EDGE: f32 = 10.0;
const UNDER_HEADING: f32 = 5.0;
const APART: f32 = 8.0;
const NEAR: f32 = 220.0;
/// What a place for it costs, that the best may be taken, beside how far it is
/// from the gift: so much of how far its middle is from the gift's; and as if it
/// were so much further, in points, if it lay over any words, or as near them as
/// it is to nothing, and so much more if all of it did. So it goes to an empty
/// place wherever there is one near.
const OFF_THE_MIDDLE: f32 = 0.25;
const OVER_ANY_WORDS: f32 = 1000.0;
const OVER_WORDS: f32 = 90.0;

/// The colours of its face and of its heading: the page's.
const FACE: [f32; 4] = [0.106, 0.118, 0.149, 1.0];
const TITLE: [u8; 3] = [0xa6, 0xae, 0xbf];
const COUNT: [u8; 3] = [0xe6, 0xe9, 0xef];
const GOLD: [u8; 3] = [0xf3, 0xcb, 0x6b];
const WHITE: [u8; 3] = [0xff; 3];

/// One had for the first time, that is to be filled in: a gift out of a present,
/// or a cookie.
pub(super) struct Filler {
    /// Which present or cookie it was (see `present::Look::of`).
    pub(super) of: u64,
    /// Which group it is of, and which of that it is.
    pub(super) kept: achievements::Group,
    pub(super) within: usize,
    /// Whether nothing of it is left once it is named (a cookie): then a whole
    /// one rises where it was, and the card has a time of its own.
    pub(super) eaten: bool,
    /// How long after the click its name comes up.
    pub(super) named: Duration,
    /// When it was clicked, and for a picture, how far in it is kept.
    pub(super) opened: Instant,
    pub(super) held: Option<Duration>,
    /// Where it is, and its name, and how large its pixels are.
    pub(super) gift: Stretch,
    pub(super) name: Stretch,
    pub(super) pixel: u32,
    /// How long after the click a copy of it sets out for its place.
    sets_out: Duration,
    /// How long after the click it was clicked away, if it was; and whether it
    /// goes, or is gone.
    sent: Option<Duration>,
    goes: bool,
}

/// How far one is on its way to its place.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Waits,
    /// In the air: so much of its way, from 0 to 1.
    Flies(f32),
    /// Down: for so long, in milliseconds.
    Lands(u64),
    There,
}

impl Filler {
    /// One of `kept` that is `within` it, whose name comes up at `named`; `eaten`
    /// if nothing of it is left by then.
    pub(super) fn new(
        of: u64,
        (kept, within): (achievements::Group, usize),
        eaten: bool,
        named: Duration,
    ) -> Filler {
        Filler {
            of,
            kept,
            within,
            eaten,
            named,
            opened: Instant::now(),
            held: None,
            gift: (Vec2::ZERO, Vec2::ZERO),
            name: (Vec2::ZERO, Vec2::ZERO),
            pixel: 1,
            sets_out: named + ms(SETS_OUT),
            sent: None,
            goes: false,
        }
    }

    /// The same, where it rests, with its name, and how large its pixels are.
    pub(super) fn at(self, (gift, name): (Stretch, Stretch), pixel: u32) -> Filler {
        Filler {
            gift,
            name,
            pixel,
            ..self
        }
    }

    /// The same, clicked then, and for a picture kept so far in.
    pub(super) fn since_then(self, opened: Instant, held: Option<Duration>) -> Filler {
        Filler {
            opened,
            held,
            ..self
        }
    }

    /// What has become of the gift: how long after its click it was clicked away,
    /// if it was, and whether it goes.
    pub(super) fn follows(&mut self, sent: Option<Duration>, goes: bool) {
        (self.sent, self.goes) = (sent, goes);
    }

    /// It is no more.
    pub(super) fn gone(&mut self) {
        self.goes = true;
    }

    fn since(&self, now: Instant) -> Duration {
        self.held
            .unwrap_or_else(|| now.saturating_duration_since(self.opened) + EARLY)
    }

    /// How far one is, so long after its click. (One clicked away before its
    /// copy set out sends none: it is there at once.)
    fn step(&self, since: Duration) -> Step {
        if self.sent.is_some_and(|sent| sent < self.sets_out) {
            return Step::There;
        }
        let Some(gone) = since.checked_sub(self.sets_out) else {
            return Step::Waits;
        };
        let gone = gone.as_millis() as u64;
        match gone.checked_sub(FLIES) {
            None => Step::Flies(gone as f32 / FLIES as f32),
            Some(down) if down < LANDS => Step::Lands(down),
            Some(_) => Step::There,
        }
    }

    /// When its copy sets out.
    fn out_at(&self) -> Instant {
        self.opened + self.sets_out
    }

    /// Until when a cookie's card stays for it, from its click.
    fn looked_at(&self) -> Duration {
        self.sets_out + ms(FLIES + LOOKED_AT)
    }

    /// When, after its click, something about it changes that no frame is asked
    /// for before: its card comes up, its copy sets out, or a cookie's card goes.
    fn waits_for(&self, since: Duration, up: bool) -> Option<Duration> {
        let comes = (!up).then_some(self.named + ms(UP));
        let goes = self.eaten.then(|| self.looked_at());
        let all = [comes, Some(self.sets_out), goes];
        all.into_iter().flatten().filter(|at| *at > since).min()
    }
}

/// Have each of a group set out `TURN` after the one before it at the least, in
/// the order they were opened.
fn in_turn(fillers: &mut [Filler], kept: achievements::Group) {
    let mut free: Option<Instant> = None;
    for one in fillers.iter_mut().filter(|one| one.kept == kept) {
        if one.held.is_some() || one.sent.is_some_and(|sent| sent < one.sets_out) {
            continue;
        }
        if let Some(free) = free {
            let after = free.saturating_duration_since(one.opened);
            one.sets_out = one.sets_out.max(after);
        }
        free = Some(one.out_at() + ms(TURN));
    }
}

/// Where the card goes, its top-left corner on a whole pixel: `size` large, for
/// a gift that with its name takes up `gift`, in the part `view` of the window,
/// clear of all of `never` and no further from the gift than `NEAR`; and of all
/// such places the one that costs least (see `OFF_THE_MIDDLE`): one with none of
/// `words` (which are given row by row) if there is one.
fn placed(
    size: Vec2,
    gift: Stretch,
    view: Stretch,
    never: &[Stretch],
    words: &[Stretch],
    scale: f32,
) -> Option<Vec2> {
    let apart = APART * scale;
    let least = view.0.ceil();
    let most = (view.1 - size).floor();
    if !least.cmple(most).all() {
        return None;
    }
    let without = |(from, to): &Stretch| (*from - size - apart, *to + apart);
    let shut: Vec<Stretch> = never.iter().chain([&gift]).map(without).collect();
    // (Words with no room for it between them are one thing to it: a row is one
    // or two, and not dozens.)
    let mut rows: Vec<Stretch> = Vec::new();
    for (from, to) in words {
        match rows.last_mut() {
            Some((first, last))
                if first.y == from.y
                    && last.y == to.y
                    && (last.x..last.x + size.x + 2.0 * apart).contains(&from.x) =>
            {
                last.x = to.x;
            }
            _ => rows.push((*from, *to)),
        }
    }
    let written: Vec<Stretch> = rows.iter().map(without).collect();
    let middle = (gift.0 + gift.1 - size) / 2.0;
    // (The best is beside something that shuts the rest out, or as near the
    // middle of the gift as the window lets it be.)
    let places = |of: fn(Vec2) -> f32| {
        let ends = (shut.iter().chain(&written))
            .flat_map(move |(from, to)| [of(*from).floor(), of(*to).ceil()]);
        let mut places: Vec<f32> = ends
            .chain([of(middle).round(), of(least), of(most)])
            .collect();
        places.retain(|at| (of(least)..=of(most)).contains(at));
        places.sort_by(f32::total_cmp);
        places.dedup();
        places
    };
    let (across, down) = (places(|at| at.x), places(|at| at.y));
    let cost = |at: Vec2| {
        let gap = (gift.0 - at - size)
            .max(at - gift.1)
            .max(Vec2::ZERO)
            .length();
        if gap > NEAR * scale {
            return None;
        }
        let over: f32 = (words.iter())
            .map(|(from, to)| {
                let both = (to.min(at + size) - from.max(at)).max(Vec2::ZERO);
                both.element_product()
            })
            .sum();
        let mut over = OVER_WORDS * over / size.element_product();
        if !clear_of(&written, &at) {
            over += OVER_ANY_WORDS;
        }
        Some(gap + OFF_THE_MIDDLE * at.distance(middle) + scale * over)
    };
    across
        .iter()
        .flat_map(|x| down.iter().map(|y| Vec2::new(*x, *y)))
        .filter(|at| clear_of(&shut, at))
        .filter_map(|at| Some((cost(at)?, at)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, at)| at)
}

/// Whether a place is in none of those: see `placed`.
fn clear_of(shut: &[Stretch], at: &Vec2) -> bool {
    !(shut.iter()).any(|(from, to)| at.cmpgt(*from).all() && at.cmplt(*to).all())
}

/// How far on its way, and how small, a copy is that is so far through its
/// flight: slowly out of the gift, and slowly in.
fn eased(part: f32) -> f32 {
    part * part * (3.0 - 2.0 * part)
}

/// Where the middle of a copy is on its way from one place to another: in an arc
/// over the higher of the two.
fn arc(from: Vec2, to: Vec2, part: f32, scale: f32) -> Vec2 {
    let part = eased(part);
    let over = 36.0 * scale + 0.18 * from.distance(to);
    let top = Vec2::new((from.x + to.x) / 2.0, from.y.min(to.y) - over);
    let left = 1.0 - part;
    from * left * left + top * 2.0 * left * part + to * part * part
}

/// How wide and how high something is that landed so long ago, for its own size:
/// pressed, and back.
fn squashed(down: u64) -> Vec2 {
    let part = (down as f32 / SQUASH as f32).min(1.0);
    let much = (std::f32::consts::PI * part).sin();
    Vec2::new(1.0 + 0.3 * much, 1.0 - 0.34 * much)
}

/// How far up the count is, in points, so long after one landed.
fn hop(down: u64) -> f32 {
    let part = down as f32 / 300.0;
    if part < 1.0 {
        4.0 * 4.0 * part * (1.0 - part)
    } else {
        0.0
    }
}

/// Light over some places: a glint that crosses `lit` (a corner and how large
/// it is, in a picture `size` large) from its upper left to its lower right, and
/// sparkles about its edge, `part` of the way through: how strong the glint is
/// and how many sparkles there are; `unit` is how large one of a sparkle's pixels
/// is. RGBA, premultiplied.
fn glinting(
    size: (u32, u32),
    lit: (i64, i64, i64, i64),
    unit: i64,
    part: f32,
    (strong, sparkles): (f32, usize),
) -> Vec<u8> {
    let (wide, high) = (i64::from(size.0), i64::from(size.1));
    let mut rgba = vec![0u8; (wide * high * 4) as usize];
    let mut put = |x: i64, y: i64, rgb: [u8; 3], strong: f32| {
        if (0..wide).contains(&x) && (0..high).contains(&y) {
            let at = ((y * wide + x) * 4) as usize;
            if f32::from(rgba[at + 3]) < strong * 255.0 {
                let part = |value: u8| (f32::from(value) * strong).round() as u8;
                let [r, g, b] = rgb.map(part);
                rgba[at..at + 4].copy_from_slice(&[r, g, b, (255.0 * strong).round() as u8]);
            }
        }
    };
    let (x0, y0, w, h) = lit;
    // The glint, over the first two thirds of it.
    let crossed = part / 0.66;
    if crossed < 1.0 {
        let broad = (h as f32 * 0.32).max(3.0);
        let band = crossed * ((w + h) as f32 + 2.0 * broad) - broad;
        for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
            let off = ((x + y) as f32 - band).abs() / broad;
            if off < 1.0 {
                put(x0 + x, y0 + y, WHITE, strong * (1.0 - off * off));
            }
        }
    }
    // The sparkles, one after another, each in the same place every time.
    for nth in 0..sparkles {
        let along = nth as f32 / sparkles as f32;
        let own = (part - 0.12 - 0.5 * along) / 0.38;
        if !(0.0..1.0).contains(&own) {
            continue;
        }
        // (All the way round, by turns on one side and the other.)
        let turn = (nth as f32 * 0.618 + 0.13).fract() * 2.0 * (w + h) as f32;
        let (w, h) = (w as f32, h as f32);
        let (x, y) = match turn {
            t if t < w => (t, 0.0),
            t if t < w + h => (w, t - w),
            t if t < 2.0 * w + h => (2.0 * w + h - t, h),
            t => (0.0, 2.0 * (w + h) - t),
        };
        // (A little outside of it.)
        let out = |at: f32, long: f32| match at {
            at if at <= 0.0 => -2 * unit,
            at if at >= long => 2 * unit,
            _ => 0,
        };
        let (x, y) = (x0 + x as i64 + out(x, w), y0 + y as i64 + out(y, h));
        let reach = [0, 1, 3, 3, 2, 1][(own * 6.0) as usize % 6];
        let rgb = if nth % 2 == 0 { GOLD } else { WHITE };
        let mut dot = |dx: i64, dy: i64, rgb: [u8; 3]| {
            for (ax, ay) in (0..unit).flat_map(|ay| (0..unit).map(move |ax| (ax, ay))) {
                put(x + dx * unit + ax, y + dy * unit + ay, rgb, 1.0);
            }
        };
        for far in 1..=reach {
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                dot(dx * far, dy * far, rgb);
            }
        }
        dot(0, 0, WHITE);
    }
    rgba
}

/// The words over the places: the heading, how many have been had and of how
/// many, each a label of its own.
struct Words {
    said: (String, usize, usize),
    title: Label,
    had: Label,
    of: Label,
}

/// A picture with its tile, and what it was drawn from.
struct Drawn<K> {
    tile: TileGpu,
    pixels: wgpu::Texture,
    size: (u32, u32),
    from: Option<K>,
}

impl<K: PartialEq> Drawn<K> {
    fn new(scene: &Scene, gpu: &Gpu, size: (u32, u32)) -> Drawn<K> {
        let (tile, pixels) = scene.create_pixels(gpu, size.0, size.1);
        Drawn {
            tile,
            pixels,
            size,
            from: None,
        }
    }

    /// Have it show what `key` says, drawn by `picture` if it does not yet.
    fn show(&mut self, gpu: &Gpu, key: K, picture: impl FnOnce() -> Vec<u8>) {
        if self.from.as_ref() != Some(&key) {
            Scene::write_pixels(gpu, &self.pixels, &picture());
            self.from = Some(key);
        }
    }
}

/// One in the air, or being pressed as it lands: which, where its middle is and
/// how large it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Copied {
    middle: Vec2,
    size: Vec2,
    /// How much of it is there.
    there: f32,
}

/// A card that is up.
pub(super) struct Card {
    kept: achievements::Group,
    /// Its top-left corner and its size, and how large its cells are, in
    /// physical pixels.
    at: Vec2,
    size: Vec2,
    cell: (u32, u32),
    letters: f32,
    scale: f32,
    viewport: (u32, u32),
    face: TileGpu,
    grid: Drawn<Shelf>,
    words: Option<Words>,
    /// The copy in the air, by which of the group it is.
    copy: Option<(usize, TileGpu, wgpu::Texture)>,
    /// The light over the place something landed on, and over all of them.
    glint: Drawn<(usize, u64)>,
    all: Option<Drawn<u64>>,
    /// When it came up, and since when it goes, if it does.
    came: Instant,
    leaves: Option<Instant>,
    /// What the last frame worked out: what is on it, how much of it is there,
    /// the copy in the air, the place that glints, whether all of them do, and
    /// how far up the count is.
    shelf: Option<Shelf>,
    there: f32,
    copied: Option<Copied>,
    glints: Option<usize>,
    all_glint: bool,
    hop: f32,
}

impl Card {
    /// Where its places begin.
    fn places(&self) -> Vec2 {
        let edge = (EDGE * self.scale).round();
        self.at + Vec2::new(edge, self.size.y - edge - self.grid.size.1 as f32)
    }

    pub(super) fn stretch(&self) -> Stretch {
        (self.at, self.at + self.size)
    }

    /// Its tiles: see `Workspace::card_tiles`.
    fn tiles(&self) -> [Vec<(&TileGpu, TileParams)>; 2] {
        let there = self.there;
        let faded = |params: TileParams| TileParams {
            opacity: there,
            ..params
        };
        let whole = |corner: Vec2, size: Vec2| {
            faded(TileParams::plain((corner + size / 2.0).extend(0.0), size))
        };
        let scale = self.scale;
        let face = TileParams {
            icon: Icon::Blank,
            fill: FACE,
            radius: 9.0 * scale,
            border_color: [1.0, 1.0, 1.0, 0.18],
            border_width: scale.max(1.0),
            shadow: 0.8,
            ..whole(self.at, self.size)
        };
        let mut under = vec![(&self.face, face)];
        let sized = |size: (u32, u32)| Vec2::new(size.0 as f32, size.1 as f32);
        under.push((&self.grid.tile, whole(self.places(), sized(self.grid.size))));
        if let Some(words) = &self.words {
            let edge = (EDGE * scale).round();
            let mut at = self.at + Vec2::new(edge, (EDGE - 1.0) * scale);
            for (label, gap, up) in [
                (&words.title, 0.0, 0.0),
                (&words.had, 1.5, self.hop),
                (&words.of, 0.0, 0.0),
            ] {
                let surface = &label.surface;
                let size =
                    Vec2::new(surface.width() as f32, surface.height() as f32) * self.letters;
                let letter = surface.grid().cell_w as f32 * self.letters;
                at.x += gap * letter;
                under.push((&label.tile, whole((at - Vec2::new(0.0, up)).round(), size)));
                at.x += size.x;
            }
        }
        let mut over = Vec::new();
        let light = |tile| (tile, self.places());
        if let (Some(within), Some(shelf)) = (self.glints, &self.shelf) {
            let (tile, corner) = light(&self.glint.tile);
            let (aside, _) = self.lit(shelf, within);
            // (Under the copy while that is pressed.)
            over.push((tile, whole(corner + aside, sized(self.glint.size))));
        }
        if let Some(all) = self.all.as_ref().filter(|_| self.all_glint) {
            let (tile, corner) = light(&all.tile);
            let margin = 6.0 * scale.round();
            over.push((tile, whole(corner - margin, sized(all.size))));
        }
        if let (Some(copied), Some((_, tile, _))) = (self.copied, &self.copy) {
            let params = TileParams::plain(copied.middle.extend(0.0), copied.size);
            let opacity = there * copied.there;
            over.push((tile, TileParams { opacity, ..params }));
        }
        [under, over]
    }

    /// The part of the window about one of its places that the light over it
    /// may reach, from the corner of its places.
    fn lit(&self, shelf: &Shelf, within: usize) -> (Vec2, (i64, i64, i64, i64)) {
        let ((x, y, w, h), _) = shelf.place_in(within, self.cell);
        let (across, down) = (
            (i64::from(self.glint.size.0) - w) / 2,
            (i64::from(self.glint.size.1) - h) / 2,
        );
        (
            Vec2::new((x - across) as f32, (y - down) as f32),
            (across, down, w, h),
        )
    }
}

impl Workspace {
    /// How large the letters on a card are drawn, for their size in the windows.
    fn card_letters(&self, large: &Large) -> f32 {
        let own = self.term.cell_metrics().height.max(1) as f32;
        large.letters.min(large.highest * self.scale / own)
    }

    /// How large the card for a shelf is, and its cells, in physical pixels.
    fn card_size(&self, shelf: &Shelf, large: &Large) -> (Vec2, (u32, u32)) {
        let points = |points: f32| ((points * self.scale).round() as u32).max(1);
        let cell = (points(large.cell.0), points(large.cell.1));
        let edge = (EDGE * self.scale).round();
        let heading = self.term.cell_metrics().height as f32 * self.card_letters(large);
        let size = Vec2::new(
            (u32::from(shelf.grid.cols) * cell.0) as f32 + 2.0 * edge,
            (u32::from(shelf.grid.rows) * cell.1) as f32
                + 2.0 * edge
                + (heading + UNDER_HEADING * self.scale).round(),
        );
        (size, cell)
    }

    /// One has been opened, or eaten, and is to be filled in where its group has a
    /// card: that was had for the first time.
    pub(super) fn fill_in(&mut self, one: Filler) {
        let kept = one.kept;
        let fillers = &mut self.gift.unwrapping.fillers;
        // (A test may open one held, and then another under its number.)
        fillers.retain(|other| other.of != one.of);
        fillers.push(one);
        in_turn(fillers, kept);
    }

    /// Whether there is a card, or is to be one.
    pub(super) fn filling_in(&self) -> bool {
        !self.gift.unwrapping.fillers.is_empty()
    }

    /// Let the cards' time pass, given what became of the gifts that are to be
    /// filled in (see `Unwrapping::follow`): have one come up, or go, and work out
    /// what is on each now. Returns what they need next.
    pub(super) fn tend_cards(&mut self, now: Instant) -> santa::Next {
        let viewport = self.viewport;
        let grounded = !self.snowing() || self.presents_grounded().is_some();
        let state = &mut self.gift.unwrapping;
        // Over at once with the rest of the winter things, and where the window
        // is another.
        if grounded || state.cards.iter().any(|card| card.viewport != viewport) {
            state.cards.clear();
            state.fillers.clear();
        }
        for one in &mut state.fillers {
            // (Its time begins with its card, which may have to wait for the
            // other's to go. One held for a picture has no other time.)
            let up = one.held.is_some() || state.cards.iter().any(|card| card.kept == one.kept);
            one.goes |= one.eaten && up && one.since(now) >= one.looked_at();
        }
        let mut next = santa::Next::Nothing;
        for group in achievements::Group::ALL {
            next = next.sooner(self.tend_card(group, now));
        }
        next
    }

    fn tend_card(&mut self, kept: achievements::Group, now: Instant) -> santa::Next {
        let of_it = |one: &&Filler| one.kept == kept;
        let state = &mut self.gift.unwrapping;
        let at = state.cards.iter().position(|card| card.kept == kept);
        if !state.fillers.iter().any(|one| of_it(&one)) {
            // (Those it was up for went without a word: a window closed.)
            at.map(|at| state.cards.remove(at));
            return santa::Next::Nothing;
        }
        let mut card = match at {
            Some(at) => state.cards.remove(at),
            None => {
                state.fillers.retain(|one| one.kept != kept || !one.goes);
                let due = |one: &&Filler| one.since(now) >= one.named + ms(UP);
                let fillers = &self.gift.unwrapping.fillers;
                let Some(first) = fillers.iter().filter(of_it).find(due) else {
                    return self.wakes(kept, false, now);
                };
                let of = first.of;
                let Some(card) = self.new_card(first, now) else {
                    // (Only the other card is in its way: it comes after that.)
                    let state = &mut self.gift.unwrapping;
                    if state.cards.is_empty() {
                        state.fillers.retain(|one| one.of != of);
                    }
                    return santa::Next::Nothing;
                };
                // (It may have waited for the other: its copies wait for it.)
                let fillers = &mut self.gift.unwrapping.fillers;
                for one in fillers.iter_mut().filter(|one| one.kept == kept) {
                    if one.held.is_none() {
                        let after = one.since(now) + ms(SETS_OUT - UP);
                        one.sets_out = one.sets_out.max(after);
                    }
                }
                in_turn(fillers, kept);
                card
            }
        };
        if card.leaves.is_none() {
            let state = &self.gift.unwrapping;
            let all_go = state.fillers.iter().filter(of_it).all(|one| one.goes);
            if all_go || self.is_in_the_way(&card) {
                card.leaves = Some(now);
            }
        }
        let next = self.tend_fillers(&mut card, now);
        let gone = |leaves| now.saturating_duration_since(leaves) >= ms(GOES);
        if card.leaves.is_some_and(gone) {
            // (Those still to set out have a card of their own, elsewhere.)
            self.gift.unwrapping.fillers.retain(|one| {
                let waits = !one.goes && one.step(one.since(now)) == Step::Waits;
                one.kept != kept || waits
            });
            // (Whichever waited for it to go is seen to in the next frame.)
            return match self.filling_in() {
                true => santa::Next::Flying,
                false => santa::Next::Nothing,
            };
        }
        self.gift.unwrapping.cards.push(card);
        next.sooner(self.wakes(kept, true, now))
    }

    /// When a group's card needs a frame for what nothing else asks one for.
    fn wakes(&self, kept: achievements::Group, up: bool, now: Instant) -> santa::Next {
        let fillers = self.gift.unwrapping.fillers.iter();
        let at = fillers
            .filter(|one| one.kept == kept && one.held.is_none() && !one.goes)
            .filter_map(|one| Some(one.opened + one.waits_for(one.since(now), up)?))
            .min();
        at.map_or(santa::Next::Nothing, santa::Next::At)
    }

    /// The card for one whose time has come, if there is a place for it.
    fn new_card(&self, first: &Filler, now: Instant) -> Option<Card> {
        let kept = first.kept;
        let had = &self.options.config.achievements;
        let shelf = Shelf::small(kept, had, achievements::now(), &[], None)?;
        let (never, words) = self.kept_from_a_card(now);
        let edge = (APART * self.scale).round();
        let gift = (
            first.gift.0.min(first.name.0),
            first.gift.1.max(first.name.1),
        );
        let middle = (first.gift.0.x + first.gift.1.x) / 2.0;
        let (large, (size, cell), at) = SIZES.iter().find_map(|large| {
            let (size, cell) = self.card_size(&shelf, large);
            let mut view = (
                Vec2::new(edge, self.top_inset + edge),
                Vec2::new(self.viewport.0 as f32, self.viewport.1 as f32) - edge,
            );
            // (Not over the side of the session's window the gift is in, if it is
            // wide enough.)
            for block in &self.gift.ground.written {
                let (from, to) = (block.from.0, block.to.0);
                if (from..to).contains(&middle) && to - from >= size.x {
                    (view.0.x, view.1.x) = (view.0.x.max(from), view.1.x.min(to));
                }
            }
            let at = placed(size, gift, view, &never, &words, self.scale)?;
            Some((large, (size, cell), at))
        })?;
        let grid = (
            u32::from(shelf.grid.cols) * cell.0,
            u32::from(shelf.grid.rows) * cell.1,
        );
        let ((_, _, w, h), _) = shelf.place_in(0, cell);
        let glint = ((2 * w + h) as u32, (3 * h) as u32);
        let (scene, gpu) = (&self.scene, &self.gpu);
        Some(Card {
            kept,
            at,
            size,
            cell,
            letters: self.card_letters(large),
            scale: self.scale,
            viewport: self.viewport,
            face: scene.create_button(gpu),
            grid: Drawn::new(scene, gpu, grid),
            words: None,
            copy: None,
            glint: Drawn::new(scene, gpu, glint),
            all: None,
            came: now,
            leaves: None,
            shelf: None,
            there: 0.0,
            copied: None,
            glints: None,
            all_glint: false,
            hop: 0.0,
        })
    }

    /// Work out what is on the card now, and draw what of it has changed.
    fn tend_fillers(&self, card: &mut Card, now: Instant) -> santa::Next {
        let mut next = santa::Next::Nothing;
        let mut soon = |wants: santa::Next| next = next.sooner(wants);
        let fillers = &self.gift.unwrapping.fillers;
        let steps: Vec<(&Filler, Step)> = (fillers.iter())
            .filter(|one| one.kept == card.kept)
            .map(|one| (one, one.step(one.since(now))))
            .collect();
        let still = steps.iter().all(|(one, _)| one.held.is_some());
        let on_its_way = |step: &Step| matches!(step, Step::Waits | Step::Flies(_));
        let missing: Vec<usize> = (steps.iter())
            .filter(|(_, step)| on_its_way(step))
            .map(|(one, _)| one.within)
            .collect();
        // The one that is down last, and otherwise the next to come.
        let landing = steps.iter().find_map(|(one, step)| match step {
            Step::Lands(down) => Some((*one, *down)),
            _ => None,
        });
        let coming = (steps.iter())
            .filter(|(_, step)| on_its_way(step))
            .min_by_key(|(one, _)| one.out_at());
        let lit = match (landing, coming) {
            (Some((one, down)), _) if down < SQUASH => Some((one.within, Lit::Empty)),
            (_, Some((one, Step::Flies(_)))) => Some((one.within, Lit::Missing)),
            (Some((one, _)), _) => Some((one.within, Lit::Filled)),
            (None, Some((one, _))) => Some((one.within, Lit::Missing)),
            (None, None) => None,
        };
        let had = &self.options.config.achievements;
        let Some(shelf) = Shelf::small(card.kept, had, achievements::now(), &missing, lit) else {
            return santa::Next::Nothing;
        };
        let cell = card.cell;
        let gpu = &self.gpu;
        card.grid.show(gpu, shelf.clone(), || {
            settings::grid_picture(&shelf, cell).rgba
        });
        // How much of it is there: coming up, or going.
        let up = steps
            .iter()
            .map(|(one, _)| one.since(now).saturating_sub(one.named + ms(UP)));
        let up = up.max().unwrap_or_default().as_secs_f32() * 1000.0 / COMES as f32;
        let up =
            up.min(now.saturating_duration_since(card.came).as_secs_f32() * 1000.0 / COMES as f32);
        card.there = card.there.max(if still { 1.0 } else { up.min(1.0) });
        if card.there < 1.0 {
            soon(santa::Next::Flying);
        }
        if let Some(leaves) = card.leaves {
            let gone = now.saturating_duration_since(leaves).as_secs_f32() * 1000.0;
            card.there = card.there.min(1.0 - gone / GOES as f32).max(0.0);
            soon(santa::Next::Flying);
        }
        // The copy on its way, and as it is pressed.
        card.copied = None;
        for (one, step) in &steps {
            let (part, press) = match step {
                Step::Flies(part) => (*part, Vec2::ONE),
                Step::Lands(down) if *down < SQUASH => (1.0, squashed(*down)),
                _ => continue,
            };
            let within = one.within;
            let Some(thing) = settings::pictured(card.kept, within) else {
                continue;
            };
            let rows = thing.rows[usize::from(shelf.dog)];
            let art = (rows[0].len() as u32, rows.len() as u32);
            if card.copy.as_ref().is_none_or(|(of, ..)| *of != within) {
                let (tile, pixels) = self.scene.create_pixels(gpu, art.0, art.1);
                Scene::write_pixels(gpu, &pixels, &art_rgba(rows));
                card.copy = Some((within, tile, pixels));
            }
            let art = Vec2::new(art.0 as f32, art.1 as f32);
            let ((x, y, w, h), small) = shelf.place_in(within, cell);
            // (Where the page's drawing puts it, to the pixel.)
            let own = (art * small as f32).round();
            let corner = Vec2::new((x + w / 2) as f32, (y + h / 2) as f32) - (own / 2.0).floor();
            let to = card.places() + corner + own / 2.0;
            let from = (one.gift.0 + one.gift.1) / 2.0;
            let grown = one.pixel as f32 + (small as f32 - one.pixel as f32) * eased(part);
            // (A cookie is no more: a whole one comes up where it was.)
            let risen = if one.eaten {
                (part / 0.22).min(1.0)
            } else {
                1.0
            };
            let size = if part < 1.0 {
                art * grown * (0.3 + 0.7 * risen)
            } else {
                own * press
            };
            let mut middle = arc(from, to, part, card.scale);
            middle.y += (own.y - own.y * press.y) / 2.0;
            card.copied = Some(Copied {
                middle,
                size,
                there: risen,
            });
            if one.held.is_none() {
                soon(santa::Next::Flying);
            }
        }
        // What its landing brings about.
        (card.glints, card.all_glint, card.hop) = (None, false, 0.0);
        if let Some((one, down)) = landing {
            let within = one.within;
            card.hop = hop(down) * card.scale;
            let (_, lit) = card.lit(&shelf, within);
            let unit = (card.scale.round() as i64).max(1);
            let size = card.glint.size;
            card.glint.show(gpu, (within, down / STEP), || {
                glinting(size, lit, unit, down as f32 / LANDS as f32, (0.75, 8))
            });
            card.glints = Some(within);
            if one.held.is_none() {
                soon(santa::Next::At(now + ms(STEP - down % STEP)));
            }
        }
        // And over all of them, once the last there is has come down.
        let (_, count, all) = shelf.heading();
        let last = steps.iter().map(|(one, _)| {
            let down = one
                .since(now)
                .checked_sub(one.sets_out + ms(FLIES + SQUASH));
            (*one, down.map(|down| down.as_millis() as u64))
        });
        let last = last.filter_map(|(one, down)| Some((one, down?)));
        if let Some((one, since)) = last.min_by_key(|(_, down)| *down)
            && count == all
            && since < ALL_GLINT
        {
            let margin = 6 * card.scale.round() as i64;
            let (w, h) = (i64::from(card.grid.size.0), i64::from(card.grid.size.1));
            let size = ((w + 2 * margin) as u32, (h + 2 * margin) as u32);
            let unit = (card.scale.round() as i64).max(1);
            let drawn = card
                .all
                .get_or_insert_with(|| Drawn::new(&self.scene, gpu, size));
            drawn.show(gpu, since / STEP, || {
                let part = since as f32 / ALL_GLINT as f32;
                glinting(size, (margin, margin, w, h), unit, part, (0.5, 26))
            });
            card.all_glint = true;
            if one.held.is_none() {
                soon(santa::Next::At(now + ms(STEP - since % STEP)));
            }
        }
        card.shelf = Some(shelf);
        next
    }

    /// What the card is never over, and the words in the sessions' windows,
    /// which it may be over where it must.
    fn kept_from_a_card(&self, now: Instant) -> (Vec<Stretch>, Vec<Stretch>) {
        let ground = self.about_to_land(santa::present::Kind::Cookie, now);
        let stretch = |block: &santa::present::Block| (block.from.into(), block.to.into());
        let rooms = self.presents_rooms();
        let never = (ground.taken.iter().chain(&ground.passing))
            .chain(&ground.lain_on)
            .chain(&rooms);
        (
            never.map(stretch).collect(),
            ground.words.iter().map(stretch).collect(),
        )
    }

    /// Whether something has come to be under a card that it is never over.
    fn is_in_the_way(&self, card: &Card) -> bool {
        let (from, to) = card.stretch();
        let ground = &self.gift.ground;
        let never = (ground.taken.iter().chain(&ground.passing)).chain(&ground.lain_on);
        let never = never.map(|block| (block.from.into(), block.to.into()));
        let gifts = self.gifts_rest().into_iter().flatten();
        never
            .chain(gifts)
            .any(|(a, b): Stretch| a.cmplt(to).all() && from.cmplt(b).all())
    }

    /// Draw the words over the cards' places, where they have changed.
    pub(super) fn draw_cards(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let cell = self.term.cell_metrics();
        for card in &mut self.gift.unwrapping.cards {
            let Some(said) = card.shelf.as_ref().map(Shelf::heading) else {
                continue;
            };
            if card.words.as_ref().is_some_and(|words| words.said == said) {
                continue;
            }
            let mut label = |text: String, style: NoteStyle| {
                let cols = text.chars().count();
                let grid = Grid {
                    cols: cols as u16,
                    rows: 1,
                    cell_w: cell.width,
                    cell_h: cell.height,
                    pad: 0,
                    top: 0,
                };
                let rows = note_rows(&[(&text, style)], cols);
                note_label(
                    &mut self.term,
                    &self.gpu,
                    &self.scene,
                    encoder,
                    rows,
                    text,
                    grid,
                )
            };
            let (title, had, all) = said.clone();
            card.words = Some(Words {
                said,
                title: label(title, NoteStyle::plain(TITLE)),
                had: label(had.to_string(), NoteStyle::bold(COUNT)),
                of: label(format!(" of {all}"), NoteStyle::bold(COUNT)),
            });
        }
    }

    /// The cards' letters have to be drawn again.
    pub(super) fn redraw_cards(&mut self) {
        for card in &mut self.gift.unwrapping.cards {
            card.words = None;
        }
    }

    /// The cards' tiles: those that are under the gifts that are out, and those
    /// that are over them: the copy in the air, and the light where it lands.
    pub(super) fn card_tiles(&self) -> [Vec<(&TileGpu, TileParams)>; 2] {
        let (mut under, mut over) = (Vec::new(), Vec::new());
        for card in &self.gift.unwrapping.cards {
            let [own, light] = card.tiles();
            under.extend(own);
            over.extend(light);
        }
        [under, over]
    }

    /// Whether a card is at a point, to be clicked there.
    fn card_at(&self, point: Vec2) -> bool {
        let mut cards = self.gift.unwrapping.cards.iter();
        let on = cards.any(|card| {
            let (from, to) = card.stretch();
            // (One just before it came up was meant for what it has come up on.)
            let own = card.came.elapsed() >= super::presents::ITS_OWN;
            let up = card.leaves.is_none() && card.there > 0.5 && own;
            up && point.cmpge(from).all() && point.cmplt(to).all()
        });
        on && !self.opened_at(point)
    }

    /// Whether the pointer is on a card, to be shown as a pointing hand.
    pub(super) fn over_card(&self) -> bool {
        self.pointer_on_window() && self.card_at(self.mouse)
    }

    /// A press of a mouse button where the pointer is: if it is on a card,
    /// the card's, and the left button opens the page it is of (the others do
    /// nothing). Returns whether it was a card's.
    pub(super) fn press_on_card(&mut self, button: MouseButton) -> bool {
        if !self.card_at(self.mouse) {
            return false;
        }
        if button == MouseButton::Left {
            self.open_achievements();
        }
        true
    }

    /// The cards, for diagnostics: what is on each, where it is (its corner and
    /// size, in points), and how far each is that is to be filled in.
    pub(super) fn describe_cards(&self) -> String {
        let now = Instant::now();
        let state = &self.gift.unwrapping;
        let each = state.cards.iter().map(|card| {
            let (title, had, all) = card
                .shelf
                .as_ref()
                .map_or((String::new(), 0, 0), Shelf::heading);
            let (at, size) = (card.at / card.scale, card.size / card.scale);
            let mut line = format!(
                "{title} {had} of {all} at={:.0},{:.0} size={:.0}x{:.0}",
                at.x, at.y, size.x, size.y
            );
            for one in state.fillers.iter().filter(|one| one.kept == card.kept) {
                let name = settings::pictured(one.kept, one.within);
                let name = name.map_or("", |thing| thing.name[0]).replace(' ', "-");
                let said = match one.step(one.since(now)) {
                    Step::Waits => "waits".to_owned(),
                    Step::Flies(part) => format!("flies {part:.2}"),
                    Step::Lands(_) => "lands".to_owned(),
                    Step::There => "there".to_owned(),
                };
                line.push_str(&format!(", {} {said}", name.to_lowercase()));
            }
            if card.leaves.is_some() {
                line.push_str(" (going)");
            }
            line
        });
        let each: Vec<String> = each.collect();
        match each.len() {
            0 => "collected: no card".to_owned(),
            _ => format!("collected: {}", each.join("; ")),
        }
    }
}

/// The picture of a thing as RGBA, see-through around it.
fn art_rgba(rows: &[&str]) -> Vec<u8> {
    let pixels = rows.iter().flat_map(|row| row.chars());
    pixels
        .flat_map(|key| colour(key).map_or([0; 4], |[r, g, b]| [r, g, b, 0xff]))
        .collect()
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

#[cfg(test)]
mod tests;
