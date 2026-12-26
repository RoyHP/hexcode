//! "About HexCode": a small window of its own, opened from the app's menu, in
//! the manner of the intros of about 2001: the name in large letters, whose
//! app it is, words that go by along the bottom, and a tune.
//!
//! The one idea in it is the tunnel behind all that. It has twelve lanes laid
//! with hexagons; a lane is a channel of the tune, a hexagon a row of it, lit
//! where a note is struck, and so the tune's own pattern comes down the
//! tunnel and is heard where the bright ring is. Nothing of that is worked
//! out beforehand: the player (`xm`) says each tick as it plays it, `music`
//! which of them is being heard now, and the picture (here) goes by that. With
//! no tune to be heard the tunnel goes on by a clock of its own, calmly.
//!
//! It is drawn thirty times a second while it can be seen, at 336 by 224
//! pixels, two points each, and not at all otherwise (`window`); with the
//! system's Reduce motion on it is one still picture, whose words stand still
//! to be read. No large part of it flashes more than three times a second,
//! whatever the drums do (a test counts, over the whole tune): what is struck
//! flares in its own hexagon while that is small, the lane glows on evenly
//! after it, and the name only grows deeper.

mod letters;
mod music;
pub mod offscreen;
pub mod window;
mod xm;

use std::time::Instant;

use crate::gpu::{
    Gpu,
    about::{BEHIND, LANES, Look, Painter, ROWS, SIZE},
};
use music::{Now, Tune};
use xm::{Module, Tick};

/// How large the window is, in points: two to each pixel.
pub const POINTS: (f64, f64) = (SIZE.0 as f64 * 2.0, SIZE.1 as f64 * 2.0);
/// How many pictures a second there are.
const PICTURES: f64 = 30.0;

const VERSION: &str = concat!("version ", env!("CARGO_PKG_VERSION"));
const OWNER: &str = "\u{a9} 2026 HexTech Systems LLC";
/// The tune's credit, which is always there to be read, and what a click on it
/// opens: its author's page.
const CREDIT: &str = "Music: Unreal Superhero 3 by Rez & Ken\u{eb}t, CC BY-ND";
const PAGE: &str = "https://soundcloud.com/chiptune/unreal-superhero-3";
/// What goes by along the bottom, or stands there in a still picture.
const WORDS: &str = "HexCode: many Claude Code sessions in one window, drawn by the GPU \
    and idle when you are. It stands on the terminal core of Ghostty, and on wgpu, winit, \
    cosmic-text, portable-pty, objc2, tokio, reqwest, rustls, serde, pulldown-cmark, glam \
    and many more, all of them listed in THIRD-PARTY-PACKAGES. The themes are from \
    iTerm2-Color-Schemes. Thank you, every one. And thank you, Rez & Ken\u{eb}t, for the \
    tune. M is for quiet, Esc is for going back to work.";

/// The channel in each lane, from the wall below round to the right: the bass
/// and the drums are below, and once more above.
const CHANNEL: [usize; LANES] = [3, 4, 9, 1, 7, 6, 4, 3, 5, 2, 0, 8];
/// How fast the tunnel goes with no tune, in rows a second.
const CALM: f64 = 1.6;
/// How bright a lit hexagon is on its way to the ring; by how much brighter it
/// is there than from there on; and how bright what lies between the lit ones
/// of a lane is by then. The flare is over before the hexagon is large, and a
/// lane that has been heard glows on as a whole: near the eye eight hexagons go
/// by in a second, and with the dark between them they would flicker (a test
/// counts how much of the picture does).
const AHEAD: f32 = 0.42;
const FLARE: f32 = 0.5;
const PASSED: f32 = 0.4;
const BETWEEN: f32 = 0.52;
/// Colours of the hexagons, as about.wgsl has them.
const GREEN: u8 = 1;
const BLUE: u8 = 2;
const HOT: u8 = 3;

/// What there is to click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Credit,
    Sound,
}

/// Where the button is that turns the tune off and on, and the credit.
const BUTTON: (usize, usize) = (318, 4);
const CREDIT_AT: usize = 164;
const CREDIT_STILL: usize = 122;

/// The screen: what is on it, and what it is drawn with.
pub struct Screen {
    painter: Painter,
    tune: Option<Tune>,
    pub still: bool,
    pub quiet: bool,
    pub hover: Option<Spot>,
    dressed: (bool, bool, Option<Spot>),
    strip: usize,
    motion: Motion,
    last: Option<Instant>,
}

/// Where everything is that moves.
#[derive(Clone, Debug, Default)]
struct Motion {
    /// Since it began to be seen, in seconds.
    clock: f64,
    /// How far the tunnel has gone, in rows, and how fast it goes.
    travel: f64,
    speed: f64,
    /// Which of the tunnel's rows is the tune's first, while any of it is lit;
    /// whether the tunnel goes by it now, and how far it is still off it.
    first: Option<f64>,
    follows: bool,
    off: f64,
    /// How much of what is lit is the tune's.
    tuned: f32,
    loud: [f32; LANES],
    /// How lately a drum was struck.
    kick: f32,
    along: f64,
    owed: f64,
}

impl Motion {
    /// Go on by so many seconds, to what is heard now.
    fn go(&mut self, by: f64, now: Option<&Now>, module: Option<&Module>) {
        self.clock += by;
        let dies = |seconds: f64| (-by / seconds).exp();
        // The words go three pixels with each picture, not by the clock: what
        // a picture is late by would be seen in them.
        self.owed += by * PICTURES;
        let whole = self.owed.round();
        self.owed -= whole;
        self.along += whole * 3.0;
        for loud in &mut self.loud {
            *loud *= dies(0.3) as f32;
        }
        self.kick *= dies(0.35) as f32;
        let (Some(now), Some(module)) = (now, module) else {
            self.follows = false;
            self.speed = CALM + (self.speed - CALM) * dies(0.7);
            self.travel += self.speed * by;
            // (What is lit of it dies away where it is.)
            self.tuned *= dies(0.7) as f32;
            if self.tuned < 0.02 {
                self.first = None;
            }
            return;
        };
        let was = self.travel;
        let first = match self.first.filter(|_| self.follows) {
            Some(first) => {
                self.off *= dies(0.45);
                first
            }
            // It falls in with the tune by getting faster, a few rows ahead
            // at first.
            None => {
                let first = (self.travel - now.row - 3.0).floor();
                self.off = self.travel - now.row - first;
                first
            }
        };
        (self.first, self.follows) = (Some(first), true);
        self.travel = (now.row + first + self.off).max(was);
        if by > 0.0 {
            self.speed = ((self.travel - was) / by).min(12.0);
        }
        self.tuned = 1.0 - (1.0 - self.tuned) * dies(0.5) as f32;
        for tick in &now.ticks {
            self.hear(tick, module);
        }
    }

    fn hear(&mut self, tick: &Tick, module: &Module) {
        for (lane, channel) in CHANNEL.iter().enumerate() {
            let Some(heard) = tick.channels.get(*channel) else {
                continue;
            };
            self.loud[lane] = self.loud[lane].max((heard.level * 1.6).sqrt().min(1.0));
            // (The short ones are the cymbals.)
            let drum = !module.holds(heard.instrument) && module.length(heard.instrument) > 800;
            if heard.struck && drum && heard.level > 0.0 {
                self.kick = 1.0;
            }
        }
    }

    /// The colour and light of a hexagon: the byte the shader reads.
    fn light(&self, lane: usize, row: i64, module: Option<&Module>) -> u8 {
        let struck = |row: i64| {
            let (module, first) = (module?, self.first? as i64);
            let cells = module.row(u64::try_from(row - first).ok()?);
            let cell = cells[CHANNEL[lane] % module.channels()];
            let drum = cell.instrument > 0 && !module.holds(cell.instrument);
            cell.strikes().then_some(match cell.note {
                _ if drum => HOT,
                ..64 => 0,
                64..76 => BLUE,
                _ => GREEN,
            })
        };
        // How many rows ago it was at the ring.
        let ago = (self.travel - row as f64) as f32;
        let its = struck(row);
        let mut much = match its {
            None => 0.0,
            Some(_) if ago < 0.0 => AHEAD,
            Some(_) => PASSED + FLARE * (-ago / 0.4).exp(),
        };
        let mut colour = its;
        if ago > 0.0 {
            // What glows between: the more of those by it are lit, the more,
            // in the colour of the nearest.
            let mut lit = 0;
            for by in [0i64, -1, 1, -2, 2, -3, 3] {
                if let Some(other) = struck(row + by) {
                    lit += 4 - by.abs();
                    colour = colour.or(Some(other));
                }
            }
            let comes = 1.0 - (-ago / 0.6).exp();
            much = much.max(BETWEEN * (lit as f32 / 16.0).sqrt() * comes);
        }
        let (mut much, mut colour) = (much * self.tuned, colour.unwrap_or(0));
        // With none to be heard, one here and there.
        let which = row.wrapping_mul(LANES as i64) + lane as i64;
        let chance = (which as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40;
        if chance.is_multiple_of(9) && 0.45 * (1.0 - self.tuned) > much {
            much = 0.45 * (1.0 - self.tuned);
            colour = [0, BLUE, GREEN][chance as usize / 9 % 3];
        }
        colour << 6 | (much * 63.0) as u8
    }

    fn look(&self, module: Option<&Module>, still: bool, strip: usize) -> Look {
        let t = self.clock as f32;
        let sway = |every: f32, from: f32| (t * std::f32::consts::TAU / every + from).sin();
        let turn = 0.16 * sway(37.0, 0.0);
        let first = self.travel.floor() as i64 - BEHIND as i64;
        let mut lights = [[0; LANES]; ROWS];
        for (n, row) in lights.iter_mut().enumerate() {
            for (lane, light) in row.iter_mut().enumerate() {
                *light = self.light(lane, first + n as i64, module);
            }
        }
        Look {
            end: [
                168.0 + 26.0 * sway(17.0, 0.6),
                101.0 + 13.0 * sway(11.0, 0.0),
            ],
            eye: [0.17 * sway(13.0, 2.0), 0.12 * sway(19.0, 1.0)],
            turn: [turn.cos(), turn.sin()],
            row: BEHIND as f32 + self.travel.fract() as f32,
            deep: (8.0 + 5.0 * self.kick).round(),
            along: (self.along % (strip.max(1) as f64)) as f32
                + if self.along >= strip as f64 {
                    strip as f32
                } else {
                    0.0
                },
            wave: (t * 2.2) % std::f32::consts::TAU,
            // It passes over every seven seconds.
            shine: (t % 7.0) * 220.0 - 60.0,
            still: f32::from(u8::from(still)),
            loud: self.loud,
            lights,
        }
    }

    /// The one moment a still picture shows, some way into the tune.
    fn posed(module: Option<&Module>) -> Self {
        let mut posed = Self {
            clock: 5.0,
            travel: 300.0,
            first: module.map(|_| 0.0),
            tuned: 1.0,
            ..Self::default()
        };
        if let Some(module) = module {
            for (lane, loud) in posed.loud.iter_mut().enumerate() {
                let cell = module.row(300)[CHANNEL[lane] % module.channels()];
                *loud = if cell.strikes() { 0.7 } else { 0.2 };
            }
        }
        posed
    }
}

/// What stands still, as a picture: the words, the button, and the name under
/// it all for the shader to cut out.
struct Art(Vec<u8>);

impl Art {
    fn dot(&mut self, x: usize, y: usize, [r, g, b, a]: [u8; 4]) {
        let (wide, at) = (SIZE.0 as usize, (y * SIZE.0 as usize + x) * 4);
        if x < wide && at + 4 <= self.0.len() {
            // (With what is see-through already taken off its colours.)
            let part = |c: u8| (u16::from(c) * u16::from(a) / 255) as u8;
            self.0[at..at + 4].copy_from_slice(&[part(r), part(g), part(b), a]);
        }
    }

    fn block(&mut self, (x, y): (usize, usize), (w, h): (usize, usize), ink: [u8; 4]) {
        for n in 0..w * h {
            self.dot(x + n % w, y + n / w, ink);
        }
    }

    /// Words with a dark edge round them, to be read over anything.
    fn write(&mut self, words: &str, (x, y): (usize, usize), ink: [u8; 4]) {
        let pixels = letters::pixels(words);
        for (px, py) in &pixels {
            for (dx, dy) in [(0, 1), (2, 1), (1, 0), (1, 2), (2, 2)] {
                self.dot(x + px + dx - 1, y + py + dy - 1, [9, 5, 22, 255]);
            }
        }
        for (px, py) in pixels {
            self.dot(x + px, y + py, ink);
        }
    }

    fn centred(&mut self, words: &str, y: usize, ink: [u8; 4]) -> usize {
        let x = (SIZE.0 as usize - letters::wide(words)) / 2;
        self.write(words, (x, y), ink);
        x
    }
}

const WHITE: [u8; 4] = [240, 238, 255, 255];
const PALE: [u8; 4] = [176, 166, 226, 255];
const MINT: [u8; 4] = [93, 245, 155, 255];
const DARK: [u8; 4] = [9, 5, 22, 226];

fn art(quiet: bool, still: bool, hover: Option<Spot>) -> Vec<u8> {
    let (wide, high) = (SIZE.0 as usize, SIZE.1 as usize);
    let mut art = Art(vec![0; wide * (high + letters::NAME_HIGH) * 4]);
    let (first, credit) = if still {
        (96, CREDIT_STILL)
    } else {
        (100, CREDIT_AT)
    };
    art.centred(VERSION, first, MINT);
    art.centred(OWNER, first + 13, WHITE);
    let over = hover == Some(Spot::Credit);
    let x = art.centred(CREDIT, credit, if over { WHITE } else { PALE });
    if over {
        let under = (x, credit + 8);
        art.block(under, (letters::wide(CREDIT), 1), WHITE);
    }
    if still {
        // (Over the dark, to be read as a page is.)
        art.block((0, 137), (wide, high - 137), DARK);
        art.block((0, 137), (wide, 1), [82, 51, 196, 255]);
        for (n, line) in letters::lines(WORDS, wide - 16).iter().enumerate() {
            art.write(line, (8, 142 + n * (letters::LINE - 1)), PALE);
        }
    } else {
        art.block((0, 191), (wide, 33), DARK);
        for (y, ink) in [(191, [82, 51, 196, 255]), (193, [54, 32, 138, 255])] {
            art.block((0, y), (wide, 1), ink);
        }
    }
    // The button: a loudspeaker, and what it does while it is pointed at.
    let lit = hover == Some(Spot::Sound);
    let (x, y) = BUTTON;
    let ink = if lit { WHITE } else { PALE };
    let shape = [
        "....#......",
        "...##...#..",
        "#####.#..#.",
        "#####..#.#.",
        "#####..#.#.",
        "#####.#..#.",
        "...##...#..",
        "....#......",
    ];
    for (row, line) in shape.iter().enumerate() {
        for (column, dot) in line.bytes().enumerate() {
            let sounds = column < 5 || !quiet;
            if dot == b'#' && sounds {
                art.block((x + column, y + row + 1), (1, 2), DARK);
                art.dot(x + column, y + row, ink);
            }
        }
    }
    if quiet {
        for n in 0..4 {
            art.dot(x + 6 + n, y + 2 + n, ink);
            art.dot(x + 9 - n, y + 2 + n, ink);
        }
    }
    if lit {
        let says = if quiet {
            "Music on (M)"
        } else {
            "Music off (M)"
        };
        let long = letters::wide(says);
        let at = (wide - long - 10, 17);
        art.block(at, (long + 7, 13), [35, 20, 90, 255]);
        art.write(says, (at.0 + 4, at.1 + 3), WHITE);
    }
    for (n, _) in letters::name().iter().enumerate().filter(|(_, on)| **on) {
        let (x, y) = (n % letters::NAME_WIDE, n / letters::NAME_WIDE);
        art.dot(x, high + y, [255; 4]);
    }
    art.0
}

impl Screen {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, tune: Option<Tune>) -> Self {
        let (wide, strip) = letters::strip(&format!("{WORDS}{}", " ".repeat(24)));
        let art = art(false, false, None);
        Self {
            painter: Painter::new(gpu, format, &art, (wide, &strip)),
            tune,
            still: false,
            quiet: false,
            hover: None,
            dressed: (false, false, None),
            strip: wide,
            motion: Motion::default(),
            last: None,
        }
    }

    /// Draw it as it is at `now`, into a window so many pixels wide.
    pub fn draw(&mut self, gpu: &Gpu, target: &wgpu::TextureView, width: u32, now: Instant) {
        // (After a while out of sight it goes on where it was.)
        let by = self.last.replace(now).map_or(0.0, |last| {
            now.saturating_duration_since(last).as_secs_f64().min(0.1)
        });
        let module = self.tune.as_ref().map(|tune| tune.module.clone());
        let module = module.as_deref();
        let heard = self.tune.as_ref().and_then(|tune| tune.heard(now));
        let look = if self.still {
            Motion::posed(module).look(module, true, self.strip)
        } else {
            self.motion.go(by, heard.as_ref(), module);
            self.motion.look(module, false, self.strip)
        };
        let dress = (self.quiet, self.still, self.hover);
        if dress != self.dressed {
            self.dressed = dress;
            self.painter
                .redress(gpu, &art(self.quiet, self.still, self.hover));
        }
        self.painter.draw(gpu, &look, target, width);
    }

    /// What there is at a point, in the screen's own pixels.
    pub fn spot(&self, (x, y): (f32, f32)) -> Option<Spot> {
        let within = |(left, top): (usize, usize), (w, h): (usize, usize)| {
            (left as f32..(left + w) as f32).contains(&x)
                && (top as f32..(top + h) as f32).contains(&y)
        };
        let long = letters::wide(CREDIT);
        let credit = if self.still { CREDIT_STILL } else { CREDIT_AT };
        let from = ((SIZE.0 as usize - long) / 2, credit - 2);
        if within((BUTTON.0 - 4, 0), (SIZE.0 as usize - BUTTON.0 + 4, 16)) {
            Some(Spot::Sound)
        } else {
            within(from, (long, 12)).then_some(Spot::Credit)
        }
    }
}

#[cfg(test)]
mod tests;
