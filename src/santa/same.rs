//! The presents as they are: which flight lets one go and when, which it is
//! and where it aims, and where it comes to rest in a window with nothing in
//! its way, for twenty thousand hours from the first of November 2026, three
//! Christmases among them. The numbers here change only if the presents are
//! meant to: they were those of 0.15.8 when cookies came, of 0.16.4 when the
//! sleigh came five minutes later each time, of 0.17.2 when it came every five
//! minutes again on the Eve and the Day, and are of 0.17.5 since, when some of the
//! flights had a cookie in place of a present.

use super::present::{Aim, Drop, Ground, Home, Leaving, Ledge};
use super::*;
use crate::days::Date;

/// The first of November 2026, at midnight in Greenwich.
const FROM: i64 = 1_793_491_200;
const DAY: i64 = 86_400;
const WINDOW: (u32, u32) = (2600, 1600);
const SCALE: f32 = 2.0;

/// The day an hour is one of, for one of the five days.
pub fn span_of(hour: i64) -> Option<Span> {
    let from = hour - hour.rem_euclid(DAY);
    let till = |at: i64| Date::at(at as f64, 0).today().till_eve();
    Some(Span {
        from,
        to: from + DAY,
        till: till(from)?,
        before: till(from - DAY),
        after: till(from + DAY),
    })
}

/// A window with one session's in it, and nothing else.
fn empty_window() -> Ground {
    let ledge = |home, y, from, to| Ledge { home, y, from, to };
    Ground {
        ledges: vec![
            ledge(Home::Window(1), 118.0, 420.0, 2540.0),
            ledge(Home::Floor, 1600.0, 20.0, 2580.0),
        ],
        view: (WINDOW.0 as f32, WINDOW.1 as f32),
        sessions: vec![1],
        sinks: 19.0,
        ..Ground::default()
    }
}

/// Numbers taken together into one, in their order.
struct Sum(u64);

impl Sum {
    fn take(&mut self, number: u64) {
        for byte in number.to_le_bytes() {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
}

#[test]
fn the_presents_of_twenty_thousand_hours_are_what_they_were() {
    let (mut flown, mut landed) = (Sum(0xcbf2_9ce4_8422_2325), Sum(0xcbf2_9ce4_8422_2325));
    let (mut flights, mut presents, mut best) = (0, 0, 0);
    let ground = empty_window();
    let sleighs = pixel(WINDOW, SCALE).unwrap();
    let size = present::pixel(SCALE);
    let mut santa = Santa::new(SEED, true);
    for hour in (0..20_000).map(|count| FROM + count * 3600) {
        let span = span_of(hour);
        santa.set_span(span);
        let is_best = span.is_some_and(|span| span.best());
        for (which, at) in santa.flights(hour) {
            flights += 1;
            let (key, first) = santa.flight_of(hour, which);
            let way = Way::of(SEED, key, first);
            for number in [
                hour as u64,
                which as u64,
                at.to_bits(),
                u64::from(way.from.to_bits()),
                u64::from(way.to.to_bits()),
            ] {
                flown.take(number);
            }
            let Some(drop) = santa.drop_of(hour, which) else {
                continue;
            };
            presents += 1;
            best += usize::from(is_best);
            let Drop { along, design, aim } = drop;
            let Aim { floats, on, down } = aim;
            for number in [
                u64::from(along.to_bits()),
                design as u64,
                u64::from(floats),
                u64::from(on.to_bits()),
                u64::from(down.to_bits()),
            ] {
                flown.take(number);
            }
            // (Where each comes to rest takes a while to work out: of every
            // twentieth, and of every fifth on the Eve and the Day.)
            if presents % if is_best { 5 } else { 20 } != 0 {
                continue;
            }
            let leaving = Leaving {
                sure: is_best,
                aim,
                ..Leaving::off(
                    way.place(along, WINDOW, sleighs),
                    sleighs,
                    design,
                    Instant::now(),
                )
            };
            let (home, share) = ground.landing(&leaving, size).unwrap();
            let (x, y) = ground.place(home, share, design, size).unwrap();
            landed.take(match home {
                Home::Window(_) => 1,
                Home::Floor => 2,
                _ => 3,
            });
            landed.take(x as u64);
            landed.take(y as u64);
        }
    }
    assert_eq!((flights, presents, best), (28_641, 9_794, 1_103));
    let was = (0xdeb0_afd0_1b31_e2c6, 0x09eb_041e_dfd7_eb63);
    assert_eq!((flown.0, landed.0), was);
}
