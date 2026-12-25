//! A whole winter through the queue: every timetable as the app has it
//! (the sleigh's, Christmas Eve among its days; the bird's and the elf's,
//! and the owl's after dark, the clock taken to be Greenwich's;
//! the reindeer's, the penguins', the chase's and the carol singers'; the
//! plow after every storm of a weather, and the fox in three storms in
//! four and the snowball in one in two, while the storm's bank is deep),
//! each visitor on for as long as its kind is, and the queue itself
//! deciding who goes when. It says how often each kind falls due and sets
//! out, how long those that waited did, and how far apart the reindeer,
//! the penguins and the carol singers come now that they wait their turn.
//!
//! The fox is let go only while its bank is still deep in the window the
//! visitors cross, and the snowball while a layer still lies there (the
//! plow, which goes after them, has not cleared it, and it has not melted
//! below that): one let go later does not set out, and is counted so ("no
//! bank").
//!
//! What it leaves out: a window that cannot be seen, a dog asleep, a band
//! with no room; and the seconds of fall the plow, the fox and the
//! snowball go by are taken for seconds of the clock (in a storm the
//! snow's clock runs two and a half times as fast as the wall's: what that
//! comes to is said apart).

use super::tests::World;
use super::*;
use crate::runners::{Band, Kind, Plan, deep};
use crate::snow::{Clock, drift};

/// An hour of the clock, some time in 2027.
const HOUR: i64 = 1_800_000_000;
/// A season: ninety days, Christmas Eve the twenty-fourth of them.
const SEASON: i64 = 90 * 24;
const EVE: santa::Span = santa::Span {
    from: HOUR + 23 * 24 * 3600,
    to: HOUR + 24 * 24 * 3600,
    till: 0,
    before: None,
    after: None,
};
/// The window the visitors along the bottom cross.
const BAND: Band = Band {
    viewport: (2600, 1600),
    room: 72.0,
    scale: 2.0,
    tag: Some((434.0, 616.0)),
    snowman: None,
    button: None,
    presents: [None; crate::runners::PRESENTS],
    snow: Some(runners::Snowfall {
        seed: 1,
        fallen: 2000.0,
        lies: true,
        bare: [None; runners::BARE],
    }),
};

/// One that falls due: when, in seconds from `HOUR`; how long it is on;
/// for a bird or the owl, how long it stays after and how long its flight
/// off is; until when it can set out at all; and for the fox and the
/// snowball, when the plow after their storm falls due.
#[derive(Clone, Copy, Debug)]
struct Due {
    at: f64,
    act: Act,
    lasts: f64,
    stays: f64,
    off: f64,
    until: f64,
    plow: Option<f64>,
}

/// How many of the snow's pixels the bank along the bottom of `BAND` may
/// be high.
fn deepest() -> usize {
    drift::Lie::along_the_bottom(BAND.viewport, BAND.room, BAND.scale)
        .unwrap()
        .deepest
}

/// How deep the bank along the bottom of `BAND` is on the whole, in the
/// snow's pixels, when so much lies, as it is drawn.
fn layer(lying: f64) -> f32 {
    let lie = drift::Lie::along_the_bottom(BAND.viewport, BAND.room, BAND.scale).unwrap();
    let heights = (0..lie.columns).map(|index| drift::height(lie.stands(index, lying, &[])));
    heights.map(f32::from).sum::<f32>() / lie.columns as f32
}

/// Whether one of a kind finds what it needs in `BAND` when so much lies:
/// the fox a bank deep enough to dive into, the snowball a layer.
fn enough(kind: Kind, lying: f64) -> bool {
    match kind {
        Kind::Fox => drift::bank(lying, deepest()) as f32 >= deep::DEEP,
        _ => lying >= layer_lies(),
    }
}

/// How much is to lie for a layer along the bottom of `BAND`: the least
/// that is drawn so deep on the whole, to a hair. (Worked out once: the
/// layer is the same for the same amount, and deeper for more.)
fn layer_lies() -> f64 {
    static LIES: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *LIES.get_or_init(|| {
        let (mut low, mut high) = (0.0, deep::DEEPLY);
        assert!(layer(high) >= runners::LAYER && layer(low) < runners::LAYER);
        while high - low > 1e-4 {
            let middle = (low + high) / 2.0;
            if layer(middle) >= runners::LAYER {
                high = middle;
            } else {
                low = middle;
            }
        }
        high
    })
}

/// Until when a fox or a snowball that fell due at `at` finds what it
/// needs in `BAND`, the plow not having been: as the bank melts after the
/// storm. (How much lies is worked out step by step from the moment, as
/// `deep::deep` does.)
fn bank_lasts(kind: Kind, at: f64) -> f64 {
    let step = drift::STEP;
    let mut when = (at / step).floor() * step;
    let mut lies = drift::lying(&Clock::at(1, when), 0.0);
    assert!(enough(kind, lies), "{at}");
    let kept = (-step / drift::MELT).exp();
    while enough(kind, lies) && when < at + WAITS {
        let fell = crate::snow::weather(1, when + step / 2.0).amount;
        lies = lies * kept + fell * (1.0 - kept);
        when += step;
    }
    when
}

/// All that falls due in so many hours from `HOUR`, the earliest first.
fn timetable(eve: Option<santa::Span>, hours: i64) -> Vec<Due> {
    let mut sleigh = santa::Santa::new(santa::SEED, true);
    sleigh.set_span(eve);
    let mut all = Vec::new();
    let plain = |at: f64, act: Act, lasts: f64| Due {
        at,
        act,
        lasts,
        stays: 0.0,
        off: 0.0,
        until: f64::INFINITY,
        plow: None,
    };
    for count in 0..hours {
        let hour = HOUR + count * 3600;
        let start = (count * 3600) as f64;
        for (_, at) in sleigh.flights(hour) {
            let lasts = santa::CROSSING.as_secs_f64();
            all.push(plain(start + at, Act::Sleigh, lasts));
        }
        for moment in perch::moments(perch::SEED, hour) {
            let roll = |salt: u64| {
                chance(
                    77 ^ (hour as u64).rotate_left(17),
                    salt + 10 * moment.slot as u64,
                )
            };
            all.push(match moment.who {
                // It flies in for a second or three, sits for half a
                // minute or so, and flies off.
                perch::Who::Bird => Due {
                    lasts: 1.24 + 1.6 * roll(1),
                    stays: 20.0 + 20.0 * roll(2),
                    off: 0.84 + 1.6 * roll(3),
                    ..plain(start + moment.at, Act::Bird, 0.0)
                },
                // He slides out, looks one way and the other, holds
                // still, waves one time in two, and ducks.
                perch::Who::Elf => {
                    let looks = 2.2 + 0.5 * (roll(1) + roll(2));
                    let waves = if roll(3) < 0.5 { 1.4 } else { 0.0 };
                    let lasts = 0.45 + looks + 0.15 + 1.0 + waves + 0.4;
                    plain(start + moment.at, Act::Elf, lasts)
                }
                perch::Who::Owl => unreachable!("the owl's are not among these"),
            });
        }
        // (By a clock that is Greenwich's.)
        if let Some(moment) = perch::owl_moment(perch::SEED, hour, 0) {
            let roll = |salt: u64| chance(77 ^ (hour as u64).rotate_left(17), salt + 120);
            // It glides in for three to five seconds, sits for half a
            // minute to a minute, and glides off.
            all.push(Due {
                lasts: 3.6 + 2.4 * roll(1),
                stays: 30.0 + 30.0 * roll(2),
                off: 2.6 + 1.9 * roll(3),
                ..plain(start + moment.at, Act::Owl, 0.0)
            });
        }
        for (at, kind) in runners::moments(runners::SEED, hour) {
            let seed = runners::plan_seed(runners::SEED, hour, at);
            let plan = Plan::new(kind, seed, &BAND).unwrap();
            all.push(plain(start + at, Act::of(kind), f64::from(plan.lasts())));
        }
    }
    // The plow after each storm, and the fox and the snowball in those
    // that have them.
    for (ends, moment) in storms(hours) {
        all.push(plain(moment, Act::Plow, plow::CROSSING.as_secs_f64()));
        for (at, kind) in deep::storm(runners::SEED, 1, ends, moment).moments() {
            let seed = deep::plan_seed(runners::SEED, 1, at);
            let plan = Plan::new(kind, seed, &BAND).unwrap();
            all.push(Due {
                until: bank_lasts(kind, at),
                plow: Some(moment),
                ..plain(at, Act::of(kind), f64::from(plan.lasts()))
            });
        }
    }
    all.sort_by(|a, b| a.at.total_cmp(&b.at));
    all
}

/// The storms of weather 1 whose plow falls due in so many hours: when
/// each ends and when its plow falls due, in seconds of fall.
fn storms(hours: i64) -> Vec<(f64, f64)> {
    let mut all = Vec::new();
    let mut fallen = 0.0;
    while let Some((ends, moment)) = plow::next(&Clock::at(1, fallen)) {
        if moment >= (hours * 3600) as f64 {
            break;
        }
        all.push((ends, moment));
        fallen = moment + 1.0;
    }
    all
}

/// What became of all of a kind that fell due.
#[derive(Default, Clone)]
struct Tally {
    due: usize,
    started: usize,
    at_once: usize,
    /// How long after falling due each set out.
    delays: Vec<f64>,
    /// Dropped after waiting ten minutes.
    expired: usize,
    /// Not queued: one of its kind waited already, or (a bird, the owl)
    /// one was still here, or (the owl) a bird was.
    lost: usize,
    /// Let go too late to set out: the fox or the snowball, its bank
    /// gone.
    bare: usize,
    /// When each set out.
    starts: Vec<f64>,
}

impl Tally {
    fn sorted(&self) -> Vec<f64> {
        let mut delays = self.delays.clone();
        delays.sort_by(f64::total_cmp);
        delays
    }

    fn greatest(&self) -> f64 {
        self.delays.iter().copied().fold(0.0, f64::max)
    }
}

/// The whole of it through the queue; `counted` is the stretch of it the
/// tallies are of, all of it if none.
fn run(events: &[Due], counted: Option<(f64, f64)>) -> [Tally; ACTS] {
    let counted = |at: f64| counted.is_none_or(|(from, to)| (from..to).contains(&at));
    let mut tallies: [Tally; ACTS] = Default::default();
    let mut world = World::new(SEED);
    // The bird and the owl that are here or wait, if they do: the one
    // that waits, and until when the one here is, once it has set out.
    let mut sitters: [(Option<Due>, f64); 2] = [(None, f64::MIN); 2];
    let sitter = |act: Act| match act {
        Act::Bird => Some(0),
        Act::Owl => Some(1),
        _ => None,
    };
    let mut seen = 0;
    let mut secs = 0.0;
    let mut settle = |world: &mut World, sitters: &mut [(Option<Due>, f64); 2]| {
        for fate in &world.log[seen..] {
            let mut fate = *fate;
            // (An owl that waited and is let go while a bird sits does not
            // set out: it is dropped there and then, and the queue goes on
            // at once, which is shorter than it is taken to be on here.)
            if fate.act == Act::Owl && fate.began.is_some_and(|began| began < sitters[0].1) {
                sitters[1].0 = None;
                (fate.began, fate.twin) = (None, true);
            }
            // (The bird or the owl that waited has come, or was dropped
            // for waiting.)
            if let Some(index) = sitter(fate.act)
                && !fate.twin
                && let (Some(began), Some(due)) = (fate.began, sitters[index].0.take())
            {
                sitters[index].1 = began + due.lasts + due.stays + due.off;
            }
            if !counted(fate.due) {
                continue;
            }
            let tally = &mut tallies[fate.act.index()];
            tally.due += 1;
            match fate.began {
                Some(began) => {
                    tally.started += 1;
                    tally.at_once += usize::from(began - fate.due < 0.05);
                    tally.delays.push(began - fate.due);
                    tally.starts.push(began);
                }
                None if fate.twin => tally.lost += 1,
                None if fate.bare => tally.bare += 1,
                None => tally.expired += 1,
            }
        }
        seen = world.log.len();
    };
    for due in events {
        world.run(secs, due.at);
        settle(&mut world, &mut sitters);
        secs = due.at;
        // (A bird or the owl does not come to one of its kind that is
        // here, or that waits; nor the owl while a bird is here.)
        let here = |index: usize| due.at < sitters[index].1 || sitters[index].0.is_some();
        let lost = match sitter(due.act) {
            Some(0) => here(0),
            Some(_) => here(1) || due.at < sitters[0].1,
            None => false,
        };
        if lost {
            world.log.push(super::tests::Fate {
                act: due.act,
                due: due.at,
                began: None,
                twin: true,
                bare: false,
            });
            continue;
        }
        if let Some(index) = sitter(due.act) {
            sitters[index].0 = Some(*due);
        }
        world.frame_until(secs, &[(due.act, due.lasts, due.until)]);
        settle(&mut world, &mut sitters);
    }
    world.run(secs, secs + 1200.0);
    settle(&mut world, &mut sitters);
    // A fox or a snowball that came had its bank: it set out before it
    // was gone, and before the plow after its storm set out to clear it.
    // In a storm with both, the fox set out first.
    for due in events.iter().filter(|due| due.plow.is_some()) {
        let Some(began) = world.began(due.act, due.at) else {
            continue;
        };
        assert!(began <= due.until, "{due:?}");
        let plow = due.plow.and_then(|plow| world.began(Act::Plow, plow));
        assert!(plow.is_none_or(|plow| plow > began), "{due:?}: {plow:?}");
        if due.act == Act::Snowball {
            let fox = events
                .iter()
                .find(|fox| fox.act == Act::Fox && fox.plow == due.plow)
                .and_then(|fox| world.began(Act::Fox, fox.at));
            assert!(fox.is_none_or(|fox| fox < began), "{due:?}");
        }
        // And the plow that waited for it still had its bank: more lies
        // than an ordinary fall ever leaves (1.7), or in the app it would
        // have given up.
        if let Some(plow) = plow {
            let lying = drift::lying(&Clock::at(1, plow), 0.0);
            assert!(lying > 1.7, "{due:?}: {plow} {lying}");
        }
    }
    tallies
}

/// The 95th of a hundred, of delays sorted.
fn p95(sorted: &[f64]) -> f64 {
    let index = (sorted.len() as f64 * 0.95) as usize;
    let last = sorted.len().saturating_sub(1);
    sorted.get(index.min(last)).copied().unwrap_or(0.0)
}

/// From one start of a kind to the next: the least, the greatest, and the
/// share within the kind's own range and within five minutes more.
fn gaps(tally: &Tally, every: (f64, f64)) -> (f64, f64, f64, f64) {
    let gaps: Vec<f64> = tally.starts.windows(2).map(|p| p[1] - p[0]).collect();
    let least = gaps.iter().copied().fold(f64::MAX, f64::min);
    let most = gaps.iter().copied().fold(f64::MIN, f64::max);
    let within = |by: f64| {
        let range = every.0 - by..=every.1 + by;
        let count = gaps.iter().filter(|gap| range.contains(*gap)).count();
        100.0 * count as f64 / gaps.len().max(1) as f64
    };
    (least, most, within(1e-6), within(300.0))
}

const EVERY: [(Act, (f64, f64)); 3] = [
    (Act::Reindeer, (1800.0, 3000.0)),
    (Act::Penguins, (2700.0, 3600.0)),
    (Act::Carols, (1800.0, 5400.0)),
];

fn table(title: &str, tallies: &[Tally; ACTS], hours: f64) {
    println!("{title}");
    println!(
        "  {:<9} {:>6} {:>9} {:>8} {:>10} {:>8} {:>8} {:>8} {:>8} {:>8}",
        "kind",
        "due/h",
        "started/h",
        "at once",
        "delay mean",
        "p95",
        "max",
        "expired",
        "lost",
        "no bank"
    );
    for (act, tally) in Act::ALL.iter().zip(tallies) {
        let delays = tally.sorted();
        let mean = delays.iter().sum::<f64>() / delays.len().max(1) as f64;
        let share = |n: usize| 100.0 * n as f64 / tally.due.max(1) as f64;
        println!(
            "  {:<9} {:>6.3} {:>9.3} {:>7.1}% {:>9.1}s {:>7.1}s {:>7.1}s {:>7.2}% {:>7.2}% {:>7.2}%",
            act.name(),
            tally.due as f64 / hours,
            tally.started as f64 / hours,
            100.0 * tally.at_once as f64 / tally.started.max(1) as f64,
            mean,
            p95(&delays),
            tally.greatest(),
            share(tally.expired),
            share(tally.lost),
            share(tally.bare),
        );
    }
    for (act, every) in EVERY {
        let tally = &tallies[act.index()];
        if tally.starts.len() < 2 {
            continue;
        }
        let (least, most, within, wider) = gaps(tally, every);
        println!(
            "  {:<9} from one start to the next: least {:.1} min, greatest {:.1} min, {:.1}% within {:.0} to {:.0} min, {:.1}% within five minutes more either way",
            act.name(),
            least / 60.0,
            most / 60.0,
            within,
            every.0 / 60.0,
            every.1 / 60.0,
            wider
        );
    }
}

/// What holds of any stretch of it, however crowded.
fn check(tallies: &[Tally; ACTS], eve: bool) {
    // Every flight of the sleigh sets out, no later than the longest act
    // and the longest pause after it fell due.
    let sleigh = &tallies[Act::Sleigh.index()];
    assert_eq!(
        (sleigh.started, sleigh.expired, sleigh.lost),
        (sleigh.due, 0, 0)
    );
    assert!(sleigh.greatest() <= SLEIGH_WAITS, "{}", sleigh.greatest());
    // The plow always comes, behind a flight, or the fox or the snowball
    // of its storm, at the worst (they fall due eighty seconds of fall
    // before it at the latest, so seldom both) and whatever was on.
    let plow = &tallies[Act::Plow.index()];
    assert_eq!((plow.started, plow.lost), (plow.due, 0));
    let most = 2.0 * (LONGEST + PAUSE.1);
    assert!(plow.greatest() <= most, "{}", plow.greatest());
    for (act, tally) in Act::ALL.iter().zip(tallies) {
        // Nothing waits ten minutes: nothing is ever dropped for that.
        assert_eq!(tally.expired, 0, "{act:?}");
        assert!(tally.greatest() < WAITS, "{act:?}");
        // On an ordinary day none waits five minutes; on the Eve, with
        // the sleigh out every five, the rest take what turns are left.
        if !eve {
            assert!(tally.greatest() < 300.0, "{act:?}: {}", tally.greatest());
        }
        // Next to none is lost to one of its kind waiting (and a bird
        // to one that still sits here, as ever; the owl to that, or to a
        // bird).
        let lost = tally.lost as f64 / tally.due.max(1) as f64;
        let most = if matches!(act, Act::Bird | Act::Owl) {
            0.08
        } else {
            0.01
        };
        assert!(lost <= most, "{act:?}: {lost}");
    }
    // Next to no fox or snowball is let go too late for its bank (each
    // falls due well before the end of its deep spell, and goes ahead of
    // all but a flight and the fox).
    for act in [Act::Fox, Act::Snowball] {
        let tally = &tallies[act.index()];
        assert!(tally.bare * 100 <= tally.due, "{act:?}: {}", tally.bare);
    }
}

/// What became of the fox and the snowball, in a line each: how many
/// storms had one, and how often they came, by the snow's clock (as the
/// table) and by the wall's. (Storms come every 30 to 55 minutes by the
/// wall's clock, whatever the snow's says.)
fn winter_lines(tallies: &[Tally; ACTS], hours: i64) {
    let storms = storms(hours).len();
    let per_wall = 3600.0 / ((1800.0 + 3300.0) / 2.0);
    for act in [Act::Fox, Act::Snowball] {
        let tally = &tallies[act.index()];
        let share = tally.due as f64 / storms.max(1) as f64;
        println!(
            "  {}: {} storms, one due in {} ({:.1}%), {} came: {:.3} an hour by the snow's clock, about {:.2} by the wall's",
            act.name(),
            storms,
            tally.due,
            100.0 * share,
            tally.started,
            tally.started as f64 / hours as f64,
            share * per_wall,
        );
    }
}

#[test]
fn a_whole_winter_through_the_queue_and_christmas_eve_in_it() {
    let events = timetable(Some(EVE), SEASON);
    let season = run(&events, None);
    table(
        "now: a season of ninety days, Christmas Eve among them",
        &season,
        SEASON as f64,
    );
    check(&season, true);
    winter_lines(&season, SEASON);
    let (from, to) = ((EVE.from - HOUR) as f64, (EVE.to - HOUR) as f64);
    let eve = run(&events, Some((from, to)));
    table("now: Christmas Eve alone", &eve, 24.0);
    check(&eve, true);
    // All 288 flights of the Eve, and the others still come that day.
    assert_eq!(eve[Act::Sleigh.index()].started, 24 * 12);
    for act in [
        Act::Bird,
        Act::Elf,
        Act::Owl,
        Act::Reindeer,
        Act::Penguins,
        Act::Carols,
        Act::Fox,
        Act::Snowball,
    ] {
        let tally = &eve[act.index()];
        assert!(tally.started * 10 >= tally.due * 9, "{act:?}");
    }
    // Most of what falls due sets out at once, all season: three in four
    // at the least, with ten kinds taking turns.
    for (act, tally) in Act::ALL.iter().zip(&season) {
        assert!(tally.at_once * 4 >= tally.started * 3, "{act:?}");
    }
    // The reindeer, the penguins, the carol singers and the snowball come
    // as far apart as their kind does, give or take the minute or two one
    // may wait. (The fox goes by the storms, one in each at the most.)
    for (act, every) in EVERY {
        let (least, most, _, wider) = gaps(&season[act.index()], every);
        assert!(least >= every.0 - 300.0, "{act:?}: {least}");
        assert!(most <= every.1 + 300.0, "{act:?}: {most}");
        assert_eq!(wider, 100.0, "{act:?}");
    }
}

#[test]
fn two_ordinary_years_through_the_queue() {
    let hours = 2 * 365 * 24;
    let events = timetable(None, hours);
    let years = run(&events, None);
    table("now: two ordinary years", &years, hours as f64);
    check(&years, false);
    winter_lines(&years, hours);
    for (act, tally) in Act::ALL.iter().zip(&years) {
        assert!(tally.at_once * 4 >= tally.started * 3, "{act:?}");
    }
    for (act, every) in EVERY {
        let (least, most, within, wider) = gaps(&years[act.index()], every);
        assert!(least >= every.0 - 300.0, "{act:?}: {least}");
        assert!(most <= every.1 + 300.0, "{act:?}: {most}");
        assert!(within >= 90.0, "{act:?}: {within}");
        assert_eq!(wider, 100.0, "{act:?}");
    }
}
