use super::*;

/// A window with nothing in it but the queue and those who take turns, as
/// the queue sees them: each is on for as long as it lasts once it has
/// set out, and says so. Time is in seconds from when it began.
pub(super) struct World {
    pub turns: Turns,
    start: Instant,
    /// Those that are on: from when, and until when each says it is.
    on: Vec<(Act, f64, f64)>,
    /// Those told to wait: when each fell due, how long it lasts, and
    /// until when it can set out at all (the fox, while its bank lies).
    booked: Vec<(Act, f64, f64, f64)>,
    /// What became of each that fell due, in the order it was settled.
    pub log: Vec<Fate>,
    /// When the last that was on ended.
    ended: Option<f64>,
    /// When the queue asked to be looked at next, at the last frame.
    pub wake: Option<f64>,
    /// The same to the nanosecond, which so many seconds are not.
    woke: Option<Instant>,
    /// How many frames there have been.
    pub frames: usize,
}

/// What became of one that fell due at `due`: it set out, or it was
/// dropped (it waited too long, or one of its kind waited already), or it
/// was let go too late to set out at all (`bare`: the fox, its bank gone).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fate {
    pub act: Act,
    pub due: f64,
    pub began: Option<f64>,
    pub twin: bool,
    pub bare: bool,
}

impl World {
    pub fn new(seed: u64) -> World {
        World {
            turns: Turns::new(seed),
            start: Instant::now(),
            on: Vec::new(),
            booked: Vec::new(),
            log: Vec::new(),
            ended: None,
            wake: None,
            woke: None,
            frames: 0,
        }
    }

    pub fn at(&self, secs: f64) -> Instant {
        self.start + Duration::from_secs_f64(secs)
    }

    pub fn facts(&self, secs: f64) -> Facts {
        let mut facts = Facts::default();
        for (act, from, until) in &self.on {
            facts.on[act.index()] |= (*from..*until).contains(&secs);
        }
        facts
    }

    /// Whether one of a kind is on at a moment.
    pub fn is_on(&self, act: Act, secs: f64) -> bool {
        self.facts(secs).on[act.index()]
    }

    /// When whatever is on will say it has ended, if anything is.
    pub fn ends(&self, secs: f64) -> Option<f64> {
        let later = self.on.iter().map(|(.., until)| *until);
        later.filter(|until| *until > secs).reduce(f64::min)
    }

    /// When one that set out at `from` and says it is on until `until` is
    /// over for the queue: when it says so, or when it has been on its
    /// longest.
    fn over(act: Act, from: f64, until: f64) -> f64 {
        until.min(from + act.longest())
    }

    /// One sets out: nothing else is on, and the last that was ended half
    /// a minute ago at the least.
    fn set_out(&mut self, act: Act, due: f64, secs: f64, lasts: f64) {
        for (other, from, until) in &self.on {
            let over = Self::over(*other, *from, *until);
            assert!(over <= secs + 1e-6, "{act:?} at {secs} with {other:?} on");
        }
        if let Some(ended) = self.ended {
            assert!(secs - ended >= PAUSE.0 - 1e-6, "{act:?}: {ended} {secs}");
        }
        self.on.push((act, secs, secs + lasts));
        self.log.push(Fate {
            act,
            due,
            began: Some(secs),
            twin: false,
            bare: false,
        });
    }

    /// A frame: the queue is looked at, those that waited ask it, those
    /// of `due` fall due (each with how long it lasts), and the queue is
    /// looked at again.
    pub fn frame(&mut self, secs: f64, due: &[(Act, f64)]) {
        let due: Vec<(Act, f64, f64)> = (due.iter())
            .map(|(act, lasts)| (*act, *lasts, f64::INFINITY))
            .collect();
        self.frame_until(secs, &due);
    }

    /// A frame, those of `due` each with how long it lasts and until when
    /// it can set out at all: one let go later does not, and the queue
    /// sees that it never did.
    pub fn frame_until(&mut self, secs: f64, due: &[(Act, f64, f64)]) {
        self.frames += 1;
        // (A frame the queue asked for is at the moment it asked for.)
        let near = |woke: &Instant| {
            let apart = woke
                .max(&self.at(secs))
                .duration_since(*woke.min(&self.at(secs)));
            apart < Duration::from_micros(1)
        };
        let now = self.woke.filter(near).unwrap_or(self.at(secs));
        let over = self
            .on
            .iter()
            .map(|(act, from, until)| Self::over(*act, *from, *until))
            .filter(|over| *over <= secs)
            .reduce(f64::max);
        if let Some(over) = over {
            self.ended = Some(self.ended.map_or(over, |ended| ended.max(over)));
        }
        self.on.retain(|(.., until)| *until > secs);
        self.turns.tend(now, &self.facts(secs));
        for (act, fell, lasts, until) in std::mem::take(&mut self.booked) {
            match self.turns.word(act) {
                Word::Go if secs > until => self.log.push(Fate {
                    act,
                    due: fell,
                    began: None,
                    twin: false,
                    bare: true,
                }),
                Word::Go => self.set_out(act, fell, secs, lasts),
                Word::Wait => self.booked.push((act, fell, lasts, until)),
                Word::Gone => self.log.push(Fate {
                    act,
                    due: fell,
                    began: None,
                    twin: false,
                    bare: false,
                }),
            }
        }
        for (act, lasts, until) in due {
            // (Whoever keeps a timetable drops one that falls due while
            // one of its kind waits.)
            if self.booked.iter().any(|(waits, ..)| waits == act) {
                self.log.push(Fate {
                    act: *act,
                    due: secs,
                    began: None,
                    twin: true,
                    bare: false,
                });
                continue;
            }
            match self.turns.due(*act, now) {
                Word::Go => self.set_out(*act, secs, secs, *lasts),
                _ => self.booked.push((*act, secs, *lasts, *until)),
            }
        }
        let next = self.turns.settle(now, &self.facts(secs));
        self.woke = match next {
            Next::At(at) => Some(at),
            _ => None,
        };
        self.wake = match next {
            Next::Flying => Some(secs + 0.016),
            Next::At(at) => Some(at.duration_since(self.start).as_secs_f64()),
            Next::Nothing => None,
        };
    }

    /// One set out by a step, which asks nobody.
    pub fn force(&mut self, act: Act, secs: f64, lasts: f64) {
        self.on.push((act, secs, secs + lasts));
    }

    /// Frames from `from` until `until`, as the window would draw them:
    /// when what is on ends (it asks for frames itself while it is on),
    /// and when the queue asked to be looked at.
    pub fn run(&mut self, from: f64, until: f64) {
        let mut secs = from;
        loop {
            // (A wake-up the last frame asked for is still to come.)
            let ends = self.ends(secs).filter(|ends| *ends > secs);
            let next = [self.wake.map(|wake| wake.max(secs + 1e-6)), ends]
                .into_iter()
                .flatten()
                .reduce(f64::min);
            match next {
                Some(next) if next <= until => secs = next,
                _ => return,
            }
            self.frame(secs, &[]);
        }
    }

    /// When the one of a kind that fell due at `due` set out, if it did.
    pub fn began(&self, act: Act, due: f64) -> Option<f64> {
        let found = self
            .log
            .iter()
            .find(|fate| fate.act == act && fate.due == due);
        found.and_then(|fate| fate.began)
    }
}

fn on(acts: &[Act]) -> Facts {
    let mut facts = Facts::default();
    for act in acts {
        facts.on[act.index()] = true;
    }
    facts
}

const NOTHING: Facts = Facts {
    on: [false; ACTS],
    pending: [false; ACTS],
    grounded: false,
};

#[test]
fn every_act_has_a_name_and_a_longest_time_and_none_is_on_for_longer_than_the_longest() {
    let longest: Vec<(&str, f64)> = Act::ALL
        .iter()
        .map(|act| (act.name(), (act.longest() * 100.0).round() / 100.0))
        .collect();
    assert_eq!(
        longest,
        [
            ("sleigh", 10.0),
            ("plow", 20.0),
            ("bird", 6.84),
            ("elf", 10.6),
            ("owl", 10.0),
            ("reindeer", 22.0),
            ("penguins", 15.3),
            ("chase", 16.0),
            ("carols", 22.0),
            ("fox", 22.0),
            ("snowball", 18.0),
        ]
    );
    for act in Act::ALL {
        assert_eq!(Act::named(act.name()), Some(act));
        assert_eq!(Act::ALL[act.index()], act);
        assert!(act.longest() <= LONGEST, "{act:?}");
    }
    assert_eq!(Act::named("robin"), None);
    // A flight waits for the longest of them and the longest pause, at
    // the most: less than the ten minutes after which one is dropped, and
    // less than the eight minutes that are the least between two flights
    // of Christmas Eve.
    assert_eq!(SLEIGH_WAITS, 84.0);
    // (That it is less than both is checked when the app is built.)
    assert_eq!(santa::EVE_APART, 480.0);
}

#[test]
fn what_falls_due_with_nothing_on_sets_out_at_once_and_the_queue_asks_for_nothing() {
    let mut world = World::new(1);
    world.frame(0.0, &[]);
    assert_eq!((world.wake, world.log.len()), (None, 0));
    world.frame(100.0, &[(Act::Reindeer, 15.0)]);
    assert_eq!(world.began(Act::Reindeer, 100.0), Some(100.0));
    // While it is on, and after, with nothing waiting: no wake-up.
    assert_eq!(world.wake, None);
    for secs in [101.0, 110.0, 115.0, 116.0, 150.0, 500.0] {
        world.frame(secs, &[]);
        assert_eq!(world.wake, None, "{secs}");
    }
    // Long after, the next sets out at once too: the pause is long over.
    world.frame(900.0, &[(Act::Elf, 5.0)]);
    assert_eq!(world.began(Act::Elf, 900.0), Some(900.0));
}

#[test]
fn only_one_is_ever_on_and_the_next_waits_for_it_to_end_and_for_the_pause() {
    let mut world = World::new(1);
    world.frame(0.0, &[(Act::Reindeer, 15.0)]);
    // Penguins fall due while it crosses, and the elf.
    world.frame(4.0, &[(Act::Penguins, 9.0)]);
    world.frame(6.0, &[(Act::Elf, 5.0)]);
    assert!(world.turns.waits(Act::Penguins) && world.turns.waits(Act::Elf));
    // (While it is on, the only wake-up is for when it has been on its
    // longest: it ends sooner, and says so in a frame of its own.)
    assert_eq!(world.wake, Some(Act::Reindeer.longest()));
    // (`World::set_out` sees to it that nothing sets out while another is
    // on, nor sooner than half a minute after the last ended.)
    world.run(6.0, 400.0);
    let penguins = world.began(Act::Penguins, 4.0).unwrap();
    let elf = world.began(Act::Elf, 6.0).unwrap();
    let pause = penguins - 15.0;
    assert!((PAUSE.0..=PAUSE.1).contains(&pause), "{pause}");
    let pause = elf - (penguins + 9.0);
    assert!((PAUSE.0..=PAUSE.1).contains(&pause), "{pause}");
    assert_eq!(world.log.len(), 3);
    // One that falls due while the pause runs waits for its end too.
    let rests = elf + 5.0;
    world.frame(rests + 10.0, &[(Act::Chase, 12.0)]);
    assert!(world.turns.waits(Act::Chase));
    world.run(rests + 10.0, 1000.0);
    let pause = world.began(Act::Chase, rests + 10.0).unwrap() - rests;
    assert!((PAUSE.0..=PAUSE.1).contains(&pause), "{pause}");
    // And the pause runs after every act, whether anything waits or not:
    // one due a minute and more after the last ended sets out at once.
    let free = rests + pause + 12.0 + PAUSE.1 + 0.1;
    world.frame(free, &[(Act::Bird, 3.0)]);
    assert_eq!(world.began(Act::Bird, free), Some(free));
}

#[test]
fn the_pause_is_always_half_a_minute_to_a_minute_and_the_same_for_a_seed() {
    let pauses = |seed: u64| -> Vec<f64> {
        let mut world = World::new(seed);
        let mut secs = 0.0;
        let mut pauses = Vec::new();
        for _ in 0..2000 {
            world.frame(secs, &[(Act::Elf, 4.0), (Act::Bird, 3.0)]);
            world.run(secs, secs + 200.0);
            let bird = world.began(Act::Bird, secs).unwrap();
            pauses.push(bird - (secs + 4.0));
            secs = bird + 200.0;
        }
        pauses
    };
    let first = pauses(SEED);
    assert_eq!(first, pauses(SEED));
    assert_ne!(first, pauses(SEED + 1));
    let least = first.iter().copied().fold(f64::MAX, f64::min);
    let most = first.iter().copied().fold(f64::MIN, f64::max);
    assert!(
        least >= PAUSE.0 - 1e-6 && most <= PAUSE.1 + 1e-6,
        "{least} {most}"
    );
    // Any length in it as likely as another: each five seconds of it has
    // about a sixth of them, and they come to three quarters of a minute
    // on the whole.
    assert!(least < PAUSE.0 + 0.5 && most > PAUSE.1 - 0.5);
    let mut fives = [0usize; 6];
    for pause in &first {
        fives[(((pause - PAUSE.0) / 5.0) as usize).min(5)] += 1;
    }
    for count in fives {
        assert!(
            (count as f64 / (2000.0 / 6.0) - 1.0).abs() < 0.2,
            "{fives:?}"
        );
    }
    let mean = first.iter().sum::<f64>() / first.len() as f64;
    assert!((mean - 45.0).abs() < 1.0, "{mean}");
}

#[test]
fn a_flight_goes_first_then_the_plow_then_the_rest_in_the_order_they_fell_due() {
    let mut world = World::new(3);
    world.frame(0.0, &[(Act::Reindeer, 15.0)]);
    // While it crosses: the elf, a chase, penguins, a bird; then the plow;
    // and last of all a flight of the sleigh.
    world.frame(1.0, &[(Act::Elf, 5.0)]);
    world.frame(2.0, &[(Act::Chase, 12.0)]);
    world.frame(3.0, &[(Act::Penguins, 9.0)]);
    world.frame(4.0, &[(Act::Bird, 3.0)]);
    world.frame(5.0, &[(Act::Plow, 18.0)]);
    world.frame(6.0, &[(Act::Sleigh, 8.0)]);
    let line = world.turns.describe(world.at(6.0));
    assert!(
        line.contains(
            "waiting=[elf 5.0s, chase 4.0s, penguins 3.0s, bird 2.0s, plow 1.0s, sleigh 0.0s] next=sleigh"
        ),
        "{line}"
    );
    world.run(6.0, 600.0);
    let order: Vec<Act> = world.log.iter().map(|fate| fate.act).collect();
    assert_eq!(
        order,
        [
            Act::Reindeer,
            Act::Sleigh,
            Act::Plow,
            Act::Elf,
            Act::Chase,
            Act::Penguins,
            Act::Bird,
        ]
    );
    assert!(world.log.iter().all(|fate| fate.began.is_some()));
    // Of those that fall due in the same moment, a fixed order: the
    // order of the kinds.
    let mut world = World::new(3);
    world.frame(0.0, &[(Act::Sleigh, 8.0)]);
    let together = [
        (Act::Chase, 12.0),
        (Act::Penguins, 9.0),
        (Act::Reindeer, 15.0),
        (Act::Elf, 5.0),
        (Act::Bird, 3.0),
    ];
    world.frame(1.0, &together);
    world.run(1.0, 600.0);
    let order: Vec<Act> = world.log.iter().map(|fate| fate.act).collect();
    assert_eq!(
        order,
        [
            Act::Sleigh,
            Act::Bird,
            Act::Elf,
            Act::Reindeer,
            Act::Penguins,
            Act::Chase,
        ]
    );
    // A flight that falls due while others already wait goes ahead of
    // them all the same, and the plow ahead of all but a flight.
    let mut world = World::new(3);
    world.frame(0.0, &[(Act::Reindeer, 15.0)]);
    world.frame(1.0, &[(Act::Elf, 5.0), (Act::Bird, 3.0)]);
    world.run(1.0, 30.0);
    // (The pause after the reindeer runs: nothing is on.)
    assert!(!world.is_on(Act::Reindeer, 30.0) && world.log.len() == 1);
    world.frame(30.0, &[(Act::Plow, 18.0)]);
    world.frame(31.0, &[(Act::Sleigh, 8.0)]);
    world.run(31.0, 600.0);
    let order: Vec<Act> = world.log.iter().map(|fate| fate.act).collect();
    assert_eq!(
        order,
        [Act::Reindeer, Act::Sleigh, Act::Plow, Act::Bird, Act::Elf]
    );
}

#[test]
fn the_fox_and_the_snowball_go_before_the_plow_that_would_clear_their_bank_and_only_a_flight_before_them()
 {
    // While a reindeer crosses: the plow, then the snowball and the fox
    // of the same storm, then a flight of the sleigh. The flight goes
    // first, then the fox, then the snowball, then the plow, then the
    // rest.
    let mut world = World::new(3);
    world.frame(0.0, &[(Act::Reindeer, 15.0)]);
    world.frame(1.0, &[(Act::Elf, 5.0)]);
    world.frame(2.0, &[(Act::Plow, 18.0)]);
    world.frame(2.5, &[(Act::Snowball, 12.0)]);
    world.frame(3.0, &[(Act::Fox, 16.0)]);
    world.frame(4.0, &[(Act::Sleigh, 8.0)]);
    let line = world.turns.describe(world.at(4.0));
    assert!(line.contains("next=sleigh"), "{line}");
    world.run(4.0, 900.0);
    let order: Vec<Act> = world.log.iter().map(|fate| fate.act).collect();
    assert_eq!(
        order,
        [
            Act::Reindeer,
            Act::Sleigh,
            Act::Fox,
            Act::Snowball,
            Act::Plow,
            Act::Elf
        ]
    );
    // The plow waits for one fox and one snowball at the most (there is
    // one of each a storm), and no longer than they may be on: what was
    // on, a flight, the fox, the snowball and the pause after each.
    let plow = world.began(Act::Plow, 2.0).unwrap();
    assert!(plow - 2.0 <= 4.0 * (LONGEST + PAUSE.1), "{plow}");
    let fox = world.began(Act::Fox, 3.0).unwrap();
    assert!(plow >= fox + 16.0 + PAUSE.0 - 1e-6);
    // One that falls due on its own goes at once, and the plow after it
    // waits only for it and its pause.
    let mut world = World::new(5);
    world.frame(0.0, &[(Act::Fox, 16.0)]);
    world.frame(1.0, &[(Act::Plow, 18.0)]);
    world.run(1.0, 300.0);
    let (fox, plow) = (world.began(Act::Fox, 0.0), world.began(Act::Plow, 1.0));
    assert_eq!(fox, Some(0.0));
    assert!(plow.unwrap() <= 16.0 + PAUSE.1 + 1e-6, "{plow:?}");
    // A fox let go when its bank has gone does not set out: the plow
    // waits for nothing, not even a pause.
    let mut world = World::new(5);
    world.frame(0.0, &[(Act::Reindeer, 15.0)]);
    world.frame_until(1.0, &[(Act::Fox, 16.0, 20.0)]);
    world.frame(2.0, &[(Act::Plow, 18.0)]);
    world.run(2.0, 300.0);
    let fox = world.log.iter().find(|fate| fate.act == Act::Fox).unwrap();
    assert!(fox.began.is_none() && fox.bare, "{fox:?}");
    let plow = world.began(Act::Plow, 2.0).unwrap();
    let reindeer_over = 15.0;
    assert!(plow <= reindeer_over + PAUSE.1 + 1e-6, "{plow}");
}

#[test]
fn a_flight_waits_no_longer_than_the_longest_act_and_the_pause_after_it() {
    // As crowded as it can be: every other kind falls due again the
    // moment it has set out (but the plow, which goes ahead of them and
    // would leave them no turn: it comes once an hour), each is on for
    // all of its longest time (it never says it has ended), and on
    // Christmas Eve a flight falls due as soon after the last as one ever
    // does. Every flight sets out, no
    // later than the longest act and the longest pause after it fell due;
    // so none is still waiting when the next falls due, and none is ever
    // dropped for that or for waiting.
    for (seed, phase) in [(1, 0.0), (2, 13.7), (3, 59.9), (4, 101.3), (5, 233.0)] {
        let mut world = World::new(seed);
        let others = [
            Act::Plow,
            Act::Bird,
            Act::Elf,
            Act::Reindeer,
            Act::Penguins,
            Act::Chase,
        ];
        let all: Vec<(Act, f64)> = others.iter().map(|act| (*act, 1e9)).collect();
        world.frame(0.0, &all);
        let mut flights = Vec::new();
        let mut next_flight = phase;
        let mut next_plow = 3600.0;
        let mut secs = 0.0;
        while secs < 24.0 * 3600.0 {
            // (Whatever waits no more falls due again at once.)
            let again: Vec<(Act, f64)> = others
                .iter()
                .filter(|act| **act != Act::Plow && !world.turns.waits(**act))
                .map(|act| (*act, 1e9))
                .collect();
            let mut due = again;
            if secs >= next_plow {
                due.push((Act::Plow, 1e9));
                next_plow += 3600.0;
            }
            if secs >= next_flight {
                due.push((Act::Sleigh, 8.0));
                flights.push(secs);
                next_flight += santa::EVE_APART;
            }
            world.frame(secs, &due);
            // (The window is drawn when the queue asks, when a flight
            // ends, and when the next falls due.)
            let wake = [world.wake, world.ends(secs).filter(|ends| *ends < 1e8)];
            let wake = wake.into_iter().flatten().reduce(f64::min);
            secs = wake.map_or(next_flight, |wake| wake.min(next_flight).max(secs + 0.001));
        }
        assert!(flights.len() >= 179, "{}", flights.len());
        let mut latest: f64 = 0.0;
        for due in &flights[..flights.len() - 1] {
            let began = world
                .began(Act::Sleigh, *due)
                .unwrap_or_else(|| panic!("the flight due at {due} did not set out"));
            latest = latest.max(began - due);
        }
        // (The longest act but the sleigh itself is the reindeer's.)
        assert!(
            latest <= Act::Reindeer.longest() + PAUSE.1 + 0.1,
            "{latest}"
        );
        assert!(latest <= SLEIGH_WAITS, "{latest}");
        // It is as bad as that, or nearly, when it is this crowded.
        assert!(latest > PAUSE.1, "{latest}");
        let twins = world.log.iter().filter(|fate| fate.act == Act::Sleigh);
        assert!(twins.clone().all(|fate| !fate.twin));
        // And the others still have their turns between the flights.
        for act in others {
            let came = world
                .log
                .iter()
                .filter(|fate| fate.act == act && fate.began.is_some())
                .count();
            let least = if act == Act::Plow { 20 } else { 50 };
            assert!(came > least, "{act:?}: {came}");
        }
    }
}

#[test]
fn what_has_waited_ten_minutes_is_dropped_but_never_the_plow() {
    let mut world = World::new(1);
    // A bird and the elf are set out by turns for a quarter of an hour, by
    // a test's steps: the queue is never free.
    let mut secs = 0.0;
    world.force(Act::Bird, 0.0, 5.0);
    world.frame(0.0, &[(Act::Reindeer, 15.0), (Act::Plow, 18.0)]);
    world.frame(1.0, &[(Act::Sleigh, 8.0)]);
    while secs < 900.0 {
        secs += 5.0;
        let act = if (secs / 5.0) as i64 % 2 == 0 {
            Act::Bird
        } else {
            Act::Elf
        };
        world.force(act, secs, 5.0);
        world.frame(secs, &[]);
        let waited = secs <= WAITS;
        assert_eq!(world.turns.waits(Act::Reindeer), waited, "{secs}");
        assert_eq!(
            world.turns.waits(Act::Sleigh),
            secs - 1.0 <= WAITS,
            "{secs}"
        );
        assert!(world.turns.waits(Act::Plow), "{secs}");
    }
    // Those dropped are told so when they next ask, and are gone; the
    // plow has its turn when the queue is free at last.
    let dropped: Vec<Act> = world
        .log
        .iter()
        .filter(|fate| fate.began.is_none())
        .map(|fate| fate.act)
        .collect();
    assert_eq!(dropped, [Act::Reindeer, Act::Sleigh]);
    world.run(secs, secs + 200.0);
    let plow = world.began(Act::Plow, 0.0).unwrap();
    assert!((secs + 5.0 + PAUSE.0..=secs + 5.0 + PAUSE.1).contains(&plow));
    // Just short of ten minutes, one still has its turn.
    let mut world = World::new(1);
    world.force(Act::Bird, 0.0, 5.0);
    world.frame(0.0, &[(Act::Chase, 12.0)]);
    let mut secs = 0.0;
    while secs < WAITS - 70.0 {
        secs += 5.0;
        let act = if (secs / 5.0) as i64 % 2 == 0 {
            Act::Bird
        } else {
            Act::Elf
        };
        world.force(act, secs, 5.0);
        world.frame(secs, &[]);
    }
    world.run(secs, secs + 200.0);
    let chase = world.began(Act::Chase, 0.0).unwrap();
    assert!(chase < WAITS, "{chase}");
}

#[test]
fn never_two_of_a_kind_wait_and_the_one_that_waits_keeps_its_place() {
    let start = Instant::now();
    let after = |secs: f64| start + Duration::from_secs_f64(secs);
    let mut turns = Turns::new(1);
    turns.tend(start, &on(&[Act::Sleigh]));
    assert_eq!(turns.due(Act::Penguins, after(1.0)), Word::Wait);
    assert_eq!(turns.due(Act::Elf, after(2.0)), Word::Wait);
    // Penguins again: nothing is added, and they wait since when they
    // first did, ahead of the elf.
    assert_eq!(turns.due(Act::Penguins, after(3.0)), Word::Wait);
    let line = turns.describe(after(3.0));
    assert!(
        line.contains("waiting=[penguins 2.0s, elf 1.0s] next=penguins"),
        "{line}"
    );
    // (Whoever keeps a timetable drops the later one itself: a `World`
    // does as they do.)
    let mut world = World::new(1);
    world.frame(0.0, &[(Act::Sleigh, 8.0)]);
    world.frame(1.0, &[(Act::Reindeer, 15.0)]);
    world.frame(2.0, &[(Act::Reindeer, 15.0)]);
    world.frame(3.0, &[(Act::Sleigh, 8.0)]);
    world.frame(4.0, &[(Act::Sleigh, 8.0)]);
    world.run(4.0, 600.0);
    let fates: Vec<(Act, f64, bool)> = world
        .log
        .iter()
        .map(|fate| (fate.act, fate.due, fate.began.is_some()))
        .collect();
    assert_eq!(
        fates,
        [
            (Act::Sleigh, 0.0, true),
            (Act::Reindeer, 2.0, false),
            (Act::Sleigh, 4.0, false),
            (Act::Sleigh, 3.0, true),
            (Act::Reindeer, 1.0, true),
        ]
    );
    // One on and one waiting is not two waiting: the second flight above
    // waited while the first was in the air.
}

#[test]
fn nothing_is_queued_while_the_window_cannot_be_seen_and_what_waited_is_missed() {
    let start = Instant::now();
    let after = |secs: f64| start + Duration::from_secs_f64(secs);
    let grounded = Facts {
        grounded: true,
        ..Facts::default()
    };
    let mut turns = Turns::new(1);
    turns.tend(start, &on(&[Act::Reindeer]));
    assert_eq!(turns.due(Act::Elf, after(1.0)), Word::Wait);
    assert_eq!(turns.due(Act::Plow, after(1.0)), Word::Wait);
    assert_eq!(turns.settle(after(1.0), &on(&[Act::Reindeer])), {
        Next::At(start + Duration::from_secs_f64(Act::Reindeer.longest()))
    });
    // The window is covered (or the snow turned off, or the season over):
    // nobody is on any more, nothing waits, and nothing is asked for.
    // What was on was cut short, and the pause after it runs.
    turns.tend(after(2.0), &grounded);
    assert_eq!(turns.settle(after(2.0), &grounded), Next::Nothing);
    assert_eq!(turns.word(Act::Elf), Word::Gone);
    assert_eq!(turns.word(Act::Plow), Word::Gone);
    let line = turns.describe(after(2.0));
    let pause = line
        .strip_prefix("turns: on=nothing; waiting=none; pause ends in ")
        .and_then(|rest| rest.strip_suffix('s'))
        .and_then(|secs| secs.parse::<f64>().ok())
        .unwrap_or_else(|| panic!("{line}"));
    assert!((PAUSE.0..=PAUSE.1).contains(&pause), "{pause}");
    // (Those who keep the timetables let nothing fall due meanwhile: see
    // their own tests.) Seen again a moment later, what falls due waits
    // for that pause to be over: a window covered for a second does not
    // have the next come at once.
    for secs in [2.3, 2.6, 10.0] {
        turns.tend(after(secs), &grounded);
        assert_eq!(turns.settle(after(secs), &grounded), Next::Nothing);
    }
    turns.tend(after(12.0), &NOTHING);
    assert_eq!(turns.due(Act::Bird, after(12.0)), Word::Wait);
    let wake = match turns.settle(after(12.0), &NOTHING) {
        Next::At(wake) => wake,
        next => panic!("{next:?}"),
    };
    assert_eq!(wake, after(2.0) + Duration::from_secs_f64(pause_of(&turns)));
    turns.tend(wake, &NOTHING);
    assert_eq!(turns.word(Act::Bird), Word::Go);
    // A pause that ran when the window was covered runs on the same, to
    // when it would have ended; and covered for longer than that, the
    // next that falls due sets out at once.
    let mut turns = Turns::new(1);
    turns.tend(start, &NOTHING);
    assert_eq!(turns.due(Act::Elf, start), Word::Go);
    turns.settle(start, &on(&[Act::Elf]));
    let rests = match (
        turns.due(Act::Chase, after(1.0)),
        turns.settle(after(5.0), &NOTHING),
    ) {
        (Word::Wait, Next::At(rests)) => rests,
        other => panic!("{other:?}"),
    };
    turns.tend(after(6.0), &grounded);
    turns.tend(after(6.3), &NOTHING);
    assert_eq!(turns.word(Act::Chase), Word::Gone);
    assert_eq!(turns.due(Act::Bird, after(6.4)), Word::Wait);
    assert_eq!(turns.settle(after(6.4), &NOTHING), Next::At(rests));
    turns.tend(after(7.0), &grounded);
    turns.tend(after(300.0), &NOTHING);
    assert_eq!(turns.due(Act::Reindeer, after(300.0)), Word::Go);
}

/// How long the pause that runs is, from its start to its end.
fn pause_of(turns: &Turns) -> f64 {
    let last = Turns {
        pauses: turns.pauses - 1,
        ..Turns::new(turns.seed)
    };
    last.pause()
}

#[test]
fn one_let_go_that_finds_nowhere_to_set_out_is_given_time_to_look_and_costs_no_pause() {
    let start = Instant::now();
    let after = |secs: f64| start + Duration::from_secs_f64(secs);
    let finding = |act: Act| {
        let mut facts = Facts::default();
        facts.pending[act.index()] = true;
        facts
    };
    // A bird is let go, and has to have the window looked over for an
    // edge to land on: it says so, and the queue keeps its turn for it.
    let mut turns = Turns::new(1);
    turns.tend(start, &NOTHING);
    assert_eq!(turns.due(Act::Bird, start), Word::Go);
    assert_eq!(turns.settle(start, &finding(Act::Bird)), Next::Nothing);
    turns.tend(after(0.016), &finding(Act::Bird));
    assert_eq!(turns.due(Act::Elf, after(0.016)), Word::Wait);
    let line = turns.describe(after(0.016));
    assert!(
        line.contains("on=bird for 0.0s of 7s at the most (let go, not yet out)"),
        "{line}"
    );
    // There is none: it does not come, the queue is free from that
    // moment, and the elf is let go in the next frame, with no pause.
    assert_eq!(turns.settle(after(0.016), &NOTHING), Next::Flying);
    turns.tend(after(0.032), &NOTHING);
    assert_eq!(turns.word(Act::Elf), Word::Go);
    // One that finds its place is on as any other, and the pause follows
    // when it has ended.
    turns.settle(after(0.032), &finding(Act::Elf));
    turns.tend(after(0.048), &on(&[Act::Elf]));
    assert_eq!(turns.due(Act::Bird, after(1.0)), Word::Wait);
    let next = turns.settle(after(5.0), &NOTHING);
    assert!(
        matches!(next, Next::At(rests) if rests >= after(5.0 + PAUSE.0)),
        "{next:?}"
    );
    // And one that goes on saying it is looking is over after its longest
    // time like any other.
    let mut turns = Turns::new(1);
    turns.tend(start, &NOTHING);
    assert_eq!(turns.due(Act::Elf, start), Word::Go);
    turns.settle(start, &finding(Act::Elf));
    assert_eq!(turns.due(Act::Chase, after(5.0)), Word::Wait);
    let longest = after(Act::Elf.longest());
    assert_eq!(
        turns.settle(after(5.0), &finding(Act::Elf)),
        Next::At(longest)
    );
    turns.tend(after(120.0), &finding(Act::Elf));
    assert_eq!(turns.word(Act::Chase), Word::Go);
}

#[test]
fn an_act_that_never_says_it_has_ended_is_taken_to_be_over_after_its_longest() {
    for act in Act::ALL {
        let mut world = World::new(1);
        // It sets out, and says it is on for ever after.
        world.frame(0.0, &[(act, 1e9)]);
        let other = if act == Act::Elf { Act::Bird } else { Act::Elf };
        world.frame(1.0, &[(other, 3.0)]);
        let wake = world.wake.unwrap();
        assert!((wake - act.longest()).abs() < 1e-6, "{act:?}: {wake}");
        world.run(1.0, 200.0);
        // The other had its turn after the longest time and the pause.
        let began = world.began(other, 1.0).unwrap();
        let pause = began - act.longest();
        assert!(
            (PAUSE.0..=PAUSE.1 + 1e-6).contains(&pause),
            "{act:?} {pause}"
        );
        // And the one that hangs there is not taken to have set out
        // again: the next after that has its turn as well.
        let third = if act == Act::Chase {
            Act::Penguins
        } else {
            Act::Chase
        };
        world.frame(began + 1.0, &[(third, 12.0), (act, 5.0)]);
        world.run(began + 1.0, began + 400.0);
        assert!(world.began(third, began + 1.0).is_some(), "{act:?}");
        assert!(world.began(act, began + 1.0).is_some(), "{act:?}");
        // (With nothing waiting the queue asks for no frame, and finds
        // out that the last has been on its longest when it is next
        // looked at.)
        world.frame(began + 400.0, &[]);
        let line = world.turns.describe(world.at(began + 400.0));
        assert!(line.starts_with("turns: on=nothing; "), "{act:?}: {line}");
    }
    // Found out late (nothing was drawn for a long while), the pause is
    // counted from when the longest time was up, not from when it was
    // found out.
    let start = Instant::now();
    let after = |secs: f64| start + Duration::from_secs_f64(secs);
    let mut turns = Turns::new(1);
    turns.tend(start, &NOTHING);
    assert_eq!(turns.due(Act::Sleigh, start), Word::Go);
    turns.settle(start, &on(&[Act::Sleigh]));
    assert_eq!(turns.due(Act::Elf, after(500.0)), Word::Go);
}

#[test]
fn one_set_out_by_a_step_is_on_and_nothing_is_let_go_under_it() {
    let mut world = World::new(1);
    // A test's step sets a reindeer out: it never asked the queue.
    world.force(Act::Reindeer, 0.0, 15.0);
    world.frame(0.0, &[]);
    let line = world.turns.describe(world.at(2.0));
    assert!(
        line.starts_with("turns: on=reindeer for 2.0s of 22s at the most (set out by a step);"),
        "{line}"
    );
    // What falls due meanwhile waits, a flight too.
    world.frame(3.0, &[(Act::Sleigh, 8.0), (Act::Elf, 5.0)]);
    assert!(world.turns.waits(Act::Sleigh) && world.turns.waits(Act::Elf));
    world.run(3.0, 300.0);
    let sleigh = world.began(Act::Sleigh, 3.0).unwrap();
    assert!(
        (15.0 + PAUSE.0..=15.0 + PAUSE.1).contains(&sleigh),
        "{sleigh}"
    );
    // Two set out by steps at once (a test may): the queue is taken until
    // both are gone.
    let mut world = World::new(1);
    world.force(Act::Plow, 0.0, 18.0);
    world.force(Act::Bird, 2.0, 3.0);
    world.frame(0.0, &[]);
    world.frame(2.5, &[(Act::Chase, 12.0)]);
    world.frame(5.5, &[]);
    assert!(world.turns.waits(Act::Chase));
    world.run(5.5, 300.0);
    let chase = world.began(Act::Chase, 2.5).unwrap();
    assert!(
        (18.0 + PAUSE.0..=18.0 + PAUSE.1).contains(&chase),
        "{chase}"
    );
    // One set out by a step under one the queue let go: the queue's own
    // ends, and the step's is on from then.
    let mut world = World::new(1);
    world.frame(0.0, &[(Act::Elf, 5.0)]);
    world.force(Act::Reindeer, 1.0, 15.0);
    world.frame(1.0, &[(Act::Penguins, 9.0)]);
    world.frame(5.0, &[]);
    let line = world.turns.describe(world.at(5.0));
    assert!(line.contains("on=reindeer for 0.0s"), "{line}");
    world.run(5.0, 300.0);
    let penguins = world.began(Act::Penguins, 1.0).unwrap();
    assert!((16.0 + PAUSE.0..=16.0 + PAUSE.1).contains(&penguins));
}

#[test]
fn one_let_go_that_does_not_set_out_holds_nothing_up_and_has_no_pause_after_it() {
    let start = Instant::now();
    let after = |secs: f64| start + Duration::from_secs_f64(secs);
    // Let go at once, with nowhere to land: by the time the window has
    // been looked over it has not said it is on, and the queue is free.
    let mut turns = Turns::new(1);
    turns.tend(start, &NOTHING);
    assert_eq!(turns.due(Act::Bird, start), Word::Go);
    assert_eq!(turns.settle(start, &NOTHING), Next::Nothing);
    assert_eq!(turns.due(Act::Elf, after(0.1)), Word::Go);
    assert_eq!(turns.settle(after(0.1), &on(&[Act::Elf])), Next::Nothing);
    // Let go after waiting, the same; and the next that waits is let go in
    // the frame after, with no pause between.
    turns.due(Act::Reindeer, after(1.0));
    turns.due(Act::Chase, after(2.0));
    let rests = match turns.settle(after(5.0), &NOTHING) {
        Next::At(rests) => rests,
        next => panic!("{next:?}"),
    };
    turns.tend(rests, &NOTHING);
    assert_eq!(turns.word(Act::Chase), Word::Wait);
    assert_eq!(turns.word(Act::Reindeer), Word::Go);
    // (No room under the windows: it does not set out.)
    assert_eq!(turns.settle(rests, &NOTHING), Next::Flying);
    let soon = rests + Duration::from_millis(16);
    turns.tend(soon, &NOTHING);
    assert_eq!(turns.word(Act::Chase), Word::Go);
    assert_eq!(turns.settle(soon, &on(&[Act::Chase])), Next::Nothing);
    // One that waited and has nobody to take its turn any more (whoever
    // booked it let it be) is let go to no one, and holds nothing up
    // either.
    let mut turns = Turns::new(1);
    turns.tend(start, &on(&[Act::Sleigh]));
    turns.due(Act::Penguins, start);
    turns.due(Act::Elf, after(1.0));
    let rests = match turns.settle(after(8.0), &NOTHING) {
        Next::At(rests) => rests,
        next => panic!("{next:?}"),
    };
    turns.tend(rests, &NOTHING);
    assert_eq!(turns.word(Act::Elf), Word::Wait);
    assert_eq!(turns.settle(rests, &NOTHING), Next::Flying);
    turns.tend(soon.max(rests + Duration::from_millis(16)), &NOTHING);
    assert_eq!(turns.word(Act::Elf), Word::Go);
    // And one forgotten by whoever booked it waits no more.
    turns.due(Act::Bird, after(100.0));
    assert!(turns.waits(Act::Bird));
    turns.forget(Act::Bird);
    assert_eq!(turns.word(Act::Bird), Word::Gone);
}

#[test]
fn it_asks_for_a_frame_only_while_something_waits_and_then_for_one() {
    // A day of an ordinary December, as crowded as it gets: something
    // falls due every five minutes or so, now and then two together. The
    // window is drawn when one falls due, when one ends, and when the
    // queue asks: and the queue asks for a frame of its own only when
    // something is waiting, once for each that had to wait and for each
    // pause it waited out, and never frame after frame.
    let mut world = World::new(7);
    let mut asked = 0;
    let mut secs = 0.0;
    let mut count = 0u64;
    let mut waited = 0;
    while secs < 24.0 * 3600.0 {
        let act = Act::ALL[(chance(11, count) * ACTS as f64) as usize % ACTS];
        let lasts = 3.0 + 12.0 * chance(12, count);
        let mut due = vec![(act, lasts)];
        if chance(13, count) < 0.2 {
            due.push((Act::ALL[(act.index() + 3) % ACTS], 6.0));
        }
        world.frame(secs, &due);
        let next = secs + 30.0 + 540.0 * chance(14, count);
        count += 1;
        // Until the next falls due.
        loop {
            let ends = world.ends(secs);
            let wake = world
                .wake
                .filter(|wake| ends.is_none_or(|ends| *wake < ends));
            let frame = [wake, ends].into_iter().flatten().reduce(f64::min);
            let Some(frame) = frame.filter(|frame| *frame < next) else {
                break;
            };
            if wake.is_some() {
                asked += 1;
                assert!(!world.turns.waiting.is_empty(), "{secs}");
                // (Never the next frame but to let one go that may go
                // now.)
                assert!(frame - secs > 0.02 || world.turns.free(world.at(frame)));
            }
            secs = frame;
            world.frame(secs, &[]);
        }
        waited = world
            .log
            .iter()
            .filter(|fate| fate.began.is_some_and(|began| began > fate.due))
            .count();
        secs = next;
    }
    let all = world.log.len();
    assert!(
        world
            .log
            .iter()
            .all(|fate| fate.began.is_some() || fate.twin)
    );
    assert!(waited > 20 && waited < all / 2, "{waited} of {all}");
    assert!(
        asked + 2 >= waited && asked <= 2 * waited,
        "{asked} for {waited}"
    );
    // And with nothing ever due, or one thing at a time, never.
    let mut world = World::new(7);
    for minute in 0..600 {
        let due = [(Act::Reindeer, 15.0)];
        let due: &[(Act, f64)] = if minute % 7 == 0 { &due } else { &[] };
        world.frame(f64::from(minute) * 60.0, due);
        assert_eq!(world.wake, None);
    }
}

#[test]
fn it_says_who_is_on_who_waits_and_when_the_pause_ends() {
    let start = Instant::now();
    let after = |secs: f64| start + Duration::from_secs_f64(secs);
    let mut turns = Turns::new(1);
    assert_eq!(
        turns.describe(start),
        "turns: on=nothing; waiting=none; no pause"
    );
    turns.tend(start, &NOTHING);
    assert_eq!(turns.due(Act::Penguins, start), Word::Go);
    assert_eq!(
        turns.describe(start),
        "turns: on=penguins for 0.0s of 15s at the most (let go, not yet out); waiting=none; no pause"
    );
    turns.settle(start, &on(&[Act::Penguins]));
    turns.due(Act::Elf, after(2.0));
    turns.due(Act::Sleigh, after(3.5));
    assert_eq!(
        turns.describe(after(4.0)),
        "turns: on=penguins for 4.0s of 15s at the most; waiting=[elf 2.0s, sleigh 0.5s] next=sleigh; no pause"
    );
    let rests = match turns.settle(after(9.0), &NOTHING) {
        Next::At(rests) => rests.duration_since(after(9.0)).as_secs_f64(),
        next => panic!("{next:?}"),
    };
    assert_eq!(
        turns.describe(after(10.0)),
        format!(
            "turns: on=nothing; waiting=[elf 8.0s, sleigh 6.5s] next=sleigh; pause ends in {:.1}s",
            rests - 1.0
        )
    );
    // A step can have the pause end sooner, and empty the queue.
    turns.rest(after(10.0), 2.0);
    assert!(turns.describe(after(10.0)).ends_with("pause ends in 2.0s"));
    turns.tend(after(12.0), &NOTHING);
    assert_eq!(turns.word(Act::Sleigh), Word::Go);
    turns.due(Act::Bird, after(12.0));
    turns.settle(after(12.0), &on(&[Act::Sleigh]));
    // (What is on stays on, and is still the queue's own.)
    turns.clear();
    assert_eq!(
        turns.describe(after(13.0)),
        "turns: on=sleigh for 1.0s of 10s at the most; waiting=none; no pause"
    );
}
