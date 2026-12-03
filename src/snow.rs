//! A little pixel snow, falling behind everything else in the window. It
//! never covers a terminal, and the settings panel can turn it off.
//!
//! A flake's place is worked out from how long it has been snowing, so
//! there is nothing to keep but that. Flakes move in whole steps of one of
//! their own pixels, a few times a second: they look drawn by hand, and
//! cost little.

use std::time::{Duration, Instant};

/// How often the flakes move.
pub const TICK: Duration = Duration::from_millis(100);
/// One flake for this much of the window, in square points, up to a
/// limit: with nothing in front of it, and in the strip beside a session.
const OPEN_AREA: f32 = 26_000.0;
const STRIP_AREA: f32 = 7_000.0;
const MOST: usize = 150;
/// How far a flake falls before it comes round again, in points.
const FALL: f32 = 2048.0;
/// With a session up, one flake in this many falls across the whole
/// window, to be seen above and below the session.
const STRAY: usize = 3;

/// Rows of each kind of flake, `#` being a pixel that is drawn.
const SHAPES: [&[&str]; 3] = [
    &["#"],
    &[".#.", "###", ".#."],
    &["..#..", "#.#.#", ".###.", "#.#.#", "..#.."],
];

/// Whether it snows in a month (1 is January): November to January.
fn snowy(month: u32) -> bool {
    matches!(month, 11 | 12 | 1)
}

/// Whether it is the season for snow, by this Mac's own calendar.
pub fn in_season() -> bool {
    // For looking at the other seasons.
    if cfg!(debug_assertions)
        && let Some(month) = std::env::var("HEXCODE_MONTH")
            .ok()
            .and_then(|month| month.parse().ok())
    {
        return snowy(month);
    }
    local_time().is_some_and(|(month, ..)| snowy(month))
}

/// This Mac's own calendar and clock: the month (1 is January), the day of
/// the week (0 is Sunday) and the hour.
pub fn local_time() -> Option<(u32, u32, u32)> {
    // SAFETY: both calls are given valid storage of our own, and
    // `localtime_r` fills in `local` unless it returns null.
    let local = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut local: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut local).is_null() {
            return None;
        }
        local
    };
    Some((
        (local.tm_mon + 1) as u32,
        local.tm_wday as u32,
        local.tm_hour as u32,
    ))
}

/// How long it has been snowing. This stands still while the window is not
/// in use, and carries on from there.
#[derive(Default)]
pub struct Clock {
    elapsed: Duration,
    last: Option<Instant>,
}

impl Clock {
    /// Let time pass, if it is snowing; returns when the flakes next move.
    pub fn advance(&mut self, now: Instant, falling: bool) -> Option<Instant> {
        let last = self.last.replace(now);
        if !falling {
            self.last = None;
            return None;
        }
        // After a pause (the window was covered) there is no jump.
        self.elapsed += last
            .map_or(Duration::ZERO, |last| now.duration_since(last))
            .min(TICK * 2);
        let into = self.elapsed.as_nanos() % TICK.as_nanos();
        Some(now + TICK - Duration::from_nanos(into as u64))
    }

    /// Seconds, in whole ticks.
    fn seconds(&self) -> f64 {
        let ticks = self.elapsed.as_nanos() / TICK.as_nanos();
        ticks as f64 * TICK.as_secs_f64()
    }
}

/// One flake as it is now, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flake {
    /// Its top-left corner, on a whole pixel.
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub opacity: f32,
}

/// The size of a flake's pixels in physical pixels.
fn pixel(scale: f32) -> u32 {
    (2.0 * scale).round().max(1.0) as u32
}

/// Where it snows, in physical pixels.
#[derive(Clone, Copy, Debug)]
pub struct Sky {
    pub width: f32,
    pub height: f32,
    /// How much of the width, from the left, is clear of the sessions
    /// shown at full size; none if there are no sessions.
    pub strip: Option<f32>,
    pub scale: f32,
}

impl Sky {
    /// How far a flake falls before it comes round again, in physical
    /// pixels. This does not follow the window's height, except for a very
    /// tall one: resizing must not move the flakes there are.
    fn way(&self) -> f32 {
        let blocks = ((self.height / self.scale + 64.0) / FALL).ceil().max(1.0);
        blocks * FALL * self.scale
    }

    /// How many flakes there are, those below the window included.
    pub fn count(&self) -> usize {
        if self.width <= 0.0 || self.height <= 0.0 {
            return 0;
        }
        let points = |width: f32| width.max(0.0) * self.way() / (self.scale * self.scale);
        let flakes = match self.strip {
            Some(strip) => points(strip) / STRIP_AREA * STRAY as f32 / (STRAY - 1) as f32,
            None => points(self.width) / OPEN_AREA,
        };
        (flakes as usize).min(MOST)
    }
}

/// Which kind of flake one is: mostly the small ones.
pub fn shape(index: usize) -> usize {
    match index % 7 {
        0 => 2,
        2 | 5 => 1,
        _ => 0,
    }
}

#[cfg(test)]
const fn shapes() -> usize {
    SHAPES.len()
}

/// A kind of flake as a picture: its width (and height), and its RGBA.
pub fn picture(shape: usize, scale: f32) -> (u32, Vec<u8>) {
    let rows = SHAPES[shape];
    let pixel = pixel(scale);
    let size = rows.len() as u32 * pixel;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        let row = rows[(y / pixel) as usize].as_bytes();
        for x in 0..size {
            let drawn = row[(x / pixel) as usize] == b'#';
            rgba.extend(if drawn {
                [0xdc, 0xe8, 0xff, 0xff]
            } else {
                [0; 4]
            });
        }
    }
    (size, rgba)
}

/// A number from 0 to 1 that looks like chance but is always the same.
fn chance(index: usize, salt: u64) -> f64 {
    let mut n = (index as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ salt.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

pub fn flake(index: usize, clock: &Clock, sky: Sky) -> Flake {
    let pixel = f64::from(pixel(sky.scale));
    let size = SHAPES[shape(index)].len() as f64 * pixel;
    let width = match sky.strip {
        Some(strip) if index % STRAY != STRAY - 1 => strip,
        _ => sky.width,
    };
    let width = f64::from(width);
    let scale = f64::from(sky.scale);
    // Points a second; from just above the window to well below it.
    let speed = (9.0 + 11.0 * chance(index, 1)) * scale;
    let way = f64::from(sky.way());
    let fallen = chance(index, 2) * way + clock.seconds() * speed;
    let trip = (fallen / way).floor();
    let y = fallen - trip * way - size;
    // Somewhere else each time down, swaying a little on the way.
    let turn = chance(index, 3) * std::f64::consts::TAU;
    let sway = (clock.seconds() * (0.25 + 0.3 * chance(index, 4)) + turn).sin() * 7.0 * scale;
    let x = chance(index, 5 + trip as u64) * width + sway;
    let step = |at: f64| ((at / pixel).floor() * pixel) as f32;
    Flake {
        x: step(x),
        y: step(y),
        size: size as f32,
        opacity: 0.16 + 0.24 * chance(index, 6) as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(secs: f64) -> Clock {
        Clock {
            elapsed: Duration::from_secs_f64(secs),
            last: None,
        }
    }

    fn sky(width: f32, height: f32, strip: Option<f32>) -> Sky {
        Sky {
            width,
            height,
            strip,
            scale: 2.0,
        }
    }

    #[test]
    fn flakes_fall_in_whole_pixel_steps_and_come_round_again() {
        let sky = sky(2400.0, 1500.0, Some(380.0));
        for index in 0..sky.count() {
            let mut lowest = f32::MIN;
            let mut came_round = false;
            for tenth in 0..3000 {
                let at = flake(index, &after(f64::from(tenth) / 10.0), sky);
                assert_eq!((at.x % 4.0, at.y % 4.0), (0.0, 0.0));
                assert!(at.y >= -at.size - 4.0 && at.y <= 2.0 * FALL);
                assert!(at.opacity <= 0.4);
                // Most keep to the strip that can be seen, give or take
                // their sway.
                if index % STRAY != STRAY - 1 {
                    assert!(at.x < 380.0 + 15.0);
                }
                came_round |= at.y < lowest;
                lowest = at.y;
            }
            assert!(came_round, "flake {index}");
        }
    }

    #[test]
    fn it_snows_from_november_to_january() {
        let months: Vec<u32> = (1..=12).filter(|month| snowy(*month)).collect();
        assert_eq!(months, [1, 11, 12]);
    }

    #[test]
    fn resizing_does_not_move_them_however_long_it_has_snowed() {
        for hours in [0.1, 1.0, 24.0, 240.0] {
            let clock = after(hours * 3600.0);
            let was = sky(2400.0, 1500.0, Some(380.0));
            let now = sky(2410.0, 1720.0, Some(380.0));
            assert_eq!(was.count(), now.count());
            for index in 0..was.count() {
                let (a, b) = (flake(index, &clock, was), flake(index, &clock, now));
                assert_eq!(a.y, b.y, "flake {index} after {hours} hours");
                assert!(
                    (a.x - b.x).abs() <= 12.0,
                    "flake {index} after {hours} hours"
                );
            }
        }
    }

    #[test]
    fn it_stands_still_while_not_falling_and_does_not_jump_after() {
        let start = Instant::now();
        let mut clock = Clock::default();
        let next = clock.advance(start, true).unwrap();
        assert!(next > start && next <= start + TICK);
        clock.advance(start + TICK, true);
        assert_eq!(clock.elapsed, TICK);
        assert_eq!(clock.advance(start + TICK * 50, false), None);
        clock.advance(start + TICK * 90, true);
        assert_eq!(clock.elapsed, TICK);
        // A long gap counts as a short one.
        clock.advance(start + TICK * 990, true);
        assert_eq!(clock.elapsed, TICK * 3);
    }

    #[test]
    fn there_are_few_of_them_however_large_the_window() {
        let beside = sky(3000.0, 1900.0, Some(390.0)).count();
        assert!((60..=MOST).contains(&beside), "{beside}");
        assert!(sky(3000.0, 1900.0, None).count() >= 30);
        assert_eq!(sky(20_000.0, 20_000.0, None).count(), MOST);
        assert_eq!(sky(0.0, 0.0, None).count(), 0);
        assert_eq!(sky(100.0, 100.0, Some(-5.0)).count(), 0);
        for shape in 0..shapes() {
            let (size, rgba) = picture(shape, 2.0);
            assert_eq!(rgba.len(), (size * size * 4) as usize);
        }
    }
}
