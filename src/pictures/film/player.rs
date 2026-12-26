//! A film being played: the process apart that decodes it, what has come of
//! it, and the clock that says which of its pictures is shown.
//!
//! The child is told how many pictures there is room for ([`AHEAD`]), and
//! sends no more until some have been shown. So a film that is paused, or
//! whose window cannot be seen, stands still at both ends: the child waits
//! to be told of room, and its threads here for word of it. While it plays,
//! whoever draws it is told when the next picture is due
//! ([`Player::tend`]), and woken for nothing but what they wait for.
//!
//! Two threads see to a film. One hears what the child says and puts it
//! where it is looked for; the other tells the child what it is to do, gives
//! it the parts of the file it asks for as soon as they are there, and ends
//! it when something is owed and does not come. Neither the window nor
//! whoever fetches the film ever waits for either.
//!
//! A child that dies, hangs, sends what it was not asked for or takes too
//! much memory is a film that could not be played, and no more than that.
//! Its pictures cross by the socket: a picture of 1080p in half a
//! millisecond, and nothing is shared that one side could change while the
//! other reads it.

use std::{
    collections::VecDeque,
    io::{Read as _, Write as _},
    os::unix::net::UnixStream,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use super::{
    About, Kind, Refusal, Sound, Source,
    index::SECOND,
    sound::{Clock, Ring, Speaker, Speakers},
    source::Read,
    start::{Started, in_haste, start},
    still::limits,
    wire::{HEAD, Held, Order, SOUND_FRAME, Said, Work},
};
use crate::pictures::{
    Pixels,
    apart::{Fault, memory_of},
};

/// How many pictures there is room for ahead of the one shown.
const AHEAD: u32 = 5;
/// How often a child that owes something is looked at.
const LOOKED_AT: Duration = Duration::from_millis(500);
/// How many parts of the file the child may ask for with nothing coming of
/// any: more than there are pictures between two that can be decoded by
/// themselves.
const MOST_ASKED: u32 = 20_000;
/// And how many pieces of sound may come that are not wanted any more, with no
/// picture between them.
const MOST_LATE: u32 = 1000;
/// How much of a film there is to be ahead, once it has run into the end of
/// what has come of it, before it goes on: so long, by what a second of it
/// takes. (Or all the rest. It would stand again after a few pictures.)
const RESERVE: u64 = 3 * SECOND;
/// How long the room a film has is as it is before the film is decoded for
/// it anew: a window being resized is another size with every frame.
const SETTLED: Duration = Duration::from_millis(400);
/// How far ahead of what is heard there is to be sound, and by how much
/// less before more is asked for.
const SOUND_AHEAD: u64 = 2 * SECOND;
const SOUND_LESS: u64 = SECOND;

type Waker = Arc<dyn Fn() + Send + Sync>;

/// One of its pictures: blue, green, red and a byte more to a pixel.
pub struct Frame {
    pub size: (u32, u32),
    pub pixels: Pixels,
    at: u64,
    until: u64,
}

/// What the two threads and whoever has the film know of it.
struct State {
    orders: VecDeque<Order>,
    /// The part of the file the child asked for last, if it has not got it.
    want: Option<(u64, u32, u32)>,
    held: Held,
    about: Option<About>,
    /// The turn the film is in (see `Order::Go`), and the pictures that have
    /// come of it.
    turn: u32,
    frames: VecDeque<Frame>,
    /// The number its sound is asked for by, another each time that is;
    /// none, while it is not wanted. And the last there was.
    ear: u32,
    ears: u32,
    /// Memory for the next.
    spare: Vec<Pixels>,
    /// Whoever has the film waits for what comes next.
    hungry: bool,
    /// Since when the child has owed something, and nothing came.
    since: Option<Instant>,
    /// The process, once there is one.
    pid: Option<u32>,
    /// And the one there was, when there is none any more.
    #[cfg(test)]
    had: Option<u32>,
    link: Option<UnixStream>,
    /// Nothing more comes of it, and why.
    ended: Option<Refusal>,
    /// Nobody has it any more.
    closed: bool,
    /// The child has said its last: there is nobody to tell anything.
    over: bool,
}

struct Shared {
    state: Mutex<State>,
    told: Condvar,
    /// How long the child may owe something, and how much memory it may
    /// have.
    limits: (Duration, u64),
    ring: Ring,
    source: Arc<Source>,
    wake: Waker,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn tell(&mut self, order: Order) {
        self.held.told(&order);
        self.orders.push_back(order);
    }

    /// Whether the child is to send something it has not sent.
    fn owes(&self) -> bool {
        self.about.is_none() || self.held.owed > 0
    }

    /// Have its sound come from anew, if it is `wanted`: the number of it.
    fn listen(&mut self, wanted: bool) -> u32 {
        self.ears += u32::from(wanted);
        self.ear = if wanted { self.ears } else { 0 };
        self.ear
    }

    fn give_back(&mut self, pixels: Pixels) {
        if self.spare.len() <= AHEAD as usize {
            self.spare.push(pixels);
        }
    }
}

/// A film that is looked at.
pub struct Player {
    shared: Arc<Shared>,
    room: (u32, u32),
    /// The room there is now, where that is another, and since when.
    resized: Option<((u32, u32), Instant)>,
    clock: Clock,
    /// The user has it stand still; its window cannot be seen.
    paused: bool,
    unseen: bool,
    /// The pictures have run out, and the clock waits for the next.
    waits: bool,
    /// How much of the file there is to be before it goes on.
    reserve: u64,
    /// The turn has begun and none of its pictures has come; and where it is
    /// to go once one has, if it was moved on meanwhile.
    turning: bool,
    then: Option<u64>,
    /// When the picture shown is over.
    until: u64,
    /// A picture that is to be shown and has not been drawn yet.
    fresh: Option<Frame>,
    sound_on: bool,
    /// Until when the child was told to send its sound.
    asked: u64,
    speakers: Option<Speakers>,
    /// What plays it, and whether it was told to.
    speaker: Option<(Speaker, bool)>,
    /// How many pictures were shown, and how many had their time go by
    /// before they could be.
    pub shown: u64,
    pub missed: u64,
    /// How many times the clock had to wait for one.
    pub stood: u64,
    /// When it was begun, and how long the first picture took to be there.
    begun: Instant,
    first: Option<Duration>,
}

impl Player {
    /// Play a film from its beginning, its pictures no larger than there is
    /// `room` for. `wake` is called when something came of it that is waited
    /// for. Without `speakers` nothing of it is ever heard.
    pub fn new(
        source: Arc<Source>,
        kind: Kind,
        room: (u32, u32),
        speakers: Option<Speakers>,
        wake: Waker,
    ) -> Self {
        let mut state = State {
            orders: VecDeque::new(),
            want: None,
            held: Held::new(Work::Play, kind, source.size(), room),
            about: None,
            turn: 0,
            frames: VecDeque::new(),
            ear: 0,
            ears: 0,
            spare: Vec::new(),
            hungry: true,
            since: None,
            pid: None,
            #[cfg(test)]
            had: None,
            link: None,
            ended: None,
            closed: false,
            over: false,
        };
        state.tell(Order::Open {
            work: Work::Play,
            size: source.size(),
            room,
        });
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            told: Condvar::new(),
            limits: limits(),
            ring: Ring::default(),
            source,
            wake,
        });
        // (Whoever fetches it says when more has come. It keeps nothing of
        // this alive.)
        let more = Arc::downgrade(&shared);
        shared.source.tell(Some(Arc::new(move || {
            if let Some(shared) = more.upgrade() {
                let wants = shared.lock().want.is_some();
                if wants {
                    shared.told.notify_all();
                }
            }
        })));
        let work = shared.clone();
        let run = move || {
            in_haste();
            let why = played(&work, kind).err();
            let mut state = work.lock();
            (state.pid, state.link) = (None, None);
            let closed = state.closed;
            if let Some(why) = why.filter(|_| !closed) {
                super::fell::remember(&work.source, &why);
                state.ended = Some(why);
            }
            drop(state);
            if !closed {
                (work.wake)();
            }
        };
        if thread::Builder::new()
            .name("film".into())
            .spawn(run)
            .is_err()
        {
            shared.lock().ended = Some(Refusal::Failed("no thread to play it in".to_owned()));
        }
        let mut player = Self {
            shared,
            room,
            resized: None,
            clock: Clock::default(),
            paused: false,
            unseen: false,
            waits: false,
            reserve: 0,
            turning: false,
            then: None,
            until: 0,
            fresh: None,
            sound_on: false,
            asked: 0,
            speakers,
            speaker: None,
            shown: 0,
            missed: 0,
            stood: 0,
            begun: Instant::now(),
            first: None,
        };
        player.turn(0);
        player
    }

    /// What is known of it, once it is.
    pub fn about(&self) -> Option<About> {
        self.shared.lock().about
    }

    /// Why nothing more comes of it, if nothing does.
    pub fn ended(&self) -> Option<Refusal> {
        self.shared.lock().ended.clone()
    }

    /// The number of the process that decodes it.
    #[cfg(test)]
    pub fn pid(&self) -> Option<u32> {
        self.shared.lock().pid
    }

    /// The same once it is there, though it may have ended since.
    #[cfg(test)]
    pub fn had_pid(&self) -> Option<u32> {
        self.shared.lock().had
    }

    fn runs(&self) -> bool {
        !self.paused && !self.unseen
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Whether it would go on, and has nothing to go on with.
    pub fn is_waiting(&self) -> bool {
        self.waits || self.turning
    }

    pub fn is_heard(&self) -> bool {
        self.sound_on
    }

    /// Whether its sound is what is to be heard now: also in the moments it has nothing to
    /// go on with, or is being moved to another place.
    pub fn sounds(&self) -> bool {
        self.sound_on && self.runs() && self.ended().is_none()
    }

    /// Where in the film it is.
    pub fn place(&self, now: Instant) -> u64 {
        let length = self.about().map_or(0, |about| about.length).max(1);
        match (self.then, self.turning) {
            (Some(then), _) => then.min(length),
            // (Moved to its very end it is there, and not at the beginning.)
            (None, true) => self.clock.at.min(length),
            (None, false) => self.clock.now(now) % length,
        }
    }

    /// Have the clock go on, or stand still, as things are now.
    fn set_clock(&mut self, now: Instant) {
        let on = self.runs() && !self.waits && !self.turning;
        match on {
            true => self.clock.go(now),
            false => self.clock.stop(now),
        }
        self.shared.ring.lock().clock = self.clock;
        let on = on && self.sound_on;
        if let Some((speaker, was)) = self.speaker.as_mut().filter(|(_, was)| *was != on) {
            speaker.run(on);
            *was = on;
        }
    }

    pub fn pause(&mut self, paused: bool, now: Instant) {
        self.paused = paused;
        self.set_clock(now);
    }

    /// Its window can be seen, or not: it does not play on in one that
    /// cannot.
    pub fn seen(&mut self, seen: bool, now: Instant) {
        if self.unseen == seen {
            self.unseen = !seen;
            self.set_clock(now);
        }
    }

    /// Turn its sound on, or off.
    pub fn hear(&mut self, on: bool, now: Instant) {
        if self.about().is_none_or(|about| about.sound != Sound::Some) || on == self.sound_on {
            return;
        }
        let from = self.clock.now(now);
        (self.sound_on, self.asked) = (on, 0);
        {
            let mut state = self.shared.lock();
            let ear = state.listen(on);
            state.tell(Order::Hear { ear, from });
        }
        // (What came of before that is nothing any more, and no more of it
        // is taken.)
        self.shared.ring.lock().clear();
        self.shared.told.notify_all();
        self.set_clock(now);
    }

    /// Go to a place in it. (Moved on while it is on its way to one, it goes
    /// to the last it was moved to as soon as it has come to that: so what
    /// is dragged along shows something as it goes.)
    pub fn seek(&mut self, to: u64, now: Instant) {
        let Some(about) = self.about().filter(|about| about.moves) else {
            return;
        };
        let to = to.min(about.length.saturating_sub(1));
        if self.turning {
            self.then = Some(to);
            return;
        }
        self.turn(to);
        self.set_clock(now);
    }

    fn turn(&mut self, from: u64) {
        (self.turning, self.waits, self.then) = (true, false, None);
        self.reserve = 0;
        self.clock = Clock {
            at: from,
            since: None,
        };
        (self.until, self.asked) = (from, 0);
        let mut state = self.shared.lock();
        state.turn += 1;
        while let Some(frame) = state.frames.pop_front() {
            state.give_back(frame.pixels);
        }
        let (turn, ear) = (state.turn, state.listen(self.sound_on));
        state.tell(Order::Go {
            turn,
            from,
            room: self.room,
            ear,
        });
        state.tell(Order::More(AHEAD));
        state.hungry = true;
        drop(state);
        self.shared.ring.lock().clear();
        self.shared.told.notify_all();
    }

    /// There is so much room for it now. Whether that is news, and it is to
    /// be tended for it.
    pub fn resize(&mut self, room: (u32, u32), now: Instant) -> bool {
        if room == self.room {
            self.resized = None;
            return false;
        }
        let other = self.resized.is_none_or(|(was, _)| was != room);
        if other {
            self.resized = Some((room, now));
        }
        other
    }

    /// Have the picture that is due be the one shown, if there is another.
    /// Returns when the next is, if that is known: when something is waited
    /// for, whoever has the film is woken as it comes.
    pub fn tend(&mut self, now: Instant) -> Option<Instant> {
        let mut due = None;
        if let Some((room, since)) = self.resized {
            let about = self.about();
            let kept = |(w, h): (u32, u32)| {
                let size = about.map(|about| about.size);
                size.map(|size| crate::pictures::fit(size, (w as f32, h as f32), 1.0))
            };
            if about.is_none() {
                // (How large it comes to be is not known yet.)
            } else if kept(room) == kept(self.room) {
                (self.room, self.resized) = (room, None);
            } else if now < since + SETTLED {
                due = Some(since + SETTLED);
            } else if !self.turning {
                (self.room, self.resized) = (room, None);
                let place = self.place(now);
                self.turn(place);
            }
        }
        let shared = self.shared.clone();
        let mut state = shared.lock();
        let length = state.about.map_or(1, |about| about.length.max(1));
        let mut taken = 0;
        let got = shared.source.got();
        let filling = self.waits && got < self.reserve;
        while let Some(next) = state.frames.front() {
            let place = self.clock.now(now);
            // (The first of a turn is shown as it comes, and the next after a
            // wait goes on from there.)
            let is_due =
                self.turning || (self.runs() && !filling && (self.waits || next.at <= place));
            if !is_due {
                break;
            }
            let Some(frame) = state.frames.pop_front() else {
                break;
            };
            taken += 1;
            if self.turning {
                self.clock.at = self.clock.at.max(frame.at);
            } else if self.waits {
                self.clock = Clock {
                    at: self.clock.at.max(frame.at),
                    since: None,
                };
            }
            if self.turning || self.waits {
                (self.turning, self.waits) = (false, false);
                if self.runs() && self.then.is_none() {
                    self.clock.go(now);
                }
            }
            self.until = frame.until;
            self.first.get_or_insert_with(|| self.begun.elapsed());
            self.shown += 1;
            if let Some(missed) = self.fresh.replace(frame) {
                self.missed += 1;
                self.shown -= 1;
                state.give_back(missed.pixels);
            }
        }
        if taken > 0 {
            state.tell(Order::More(taken));
            shared.told.notify_all();
        }
        let moves = state.about.is_none_or(|about| about.moves);
        state.hungry = state.frames.is_empty() && (moves || self.turning);
        let next = state.frames.front().map(|next| next.at);
        drop(state);
        if let Some(then) = self.then.filter(|_| !self.turning) {
            self.turn(then);
        }
        let place = self.clock.now(now);
        if moves && next.is_none() && !self.turning && !self.waits && place >= self.until {
            // (It stands where the last picture ends, and not where it would
            // have been.)
            self.waits = true;
            self.stood += 1;
            let size = shared.source.size();
            let ahead = u128::from(size) * u128::from(RESERVE) / u128::from(length);
            self.reserve = got.saturating_add(ahead as u64).min(size);
            self.clock = Clock {
                at: self.until,
                since: None,
            };
        }
        self.set_clock(now);
        self.listen(now);
        if self.clock.since.is_some() {
            let after = |at: u64| now + Duration::from_micros(at.saturating_sub(place));
            // The next picture; or where this one ends, to see that there is
            // none. And with each second, for the time to be said.
            let picture = after(next.unwrap_or(self.until));
            let second = SECOND - place % length % SECOND;
            let first = picture.min(after(place + second));
            due = Some(due.map_or(first, |due: Instant| due.min(first)));
        }
        due
    }

    /// See to what is heard.
    fn listen(&mut self, now: Instant) {
        let place = self.clock.now(now);
        let mut heard = self.shared.ring.lock();
        // (Kept no longer than it may be heard, whether or not it is.)
        heard.past(place.saturating_sub(SECOND / 2));
        let rate = heard.rate();
        drop(heard);
        // (A good while ahead, whatever the pictures do: one may stay for
        // minutes, and is heard all the while.)
        if self.sound_on && self.clock.since.is_some() && self.asked < place + SOUND_LESS {
            self.asked = place + SOUND_AHEAD;
            self.shared.lock().tell(Order::Until(self.asked));
            self.shared.told.notify_all();
        }
        if self.sound_on
            && self.speaker.is_none()
            && let Some((rate, speakers)) = rate.zip(self.speakers)
        {
            let speaker = speakers(rate, self.shared.ring.clone());
            self.speaker = speaker.map(|speaker| (speaker, false));
            // (Asked once: a Mac with nothing to hear by has none later.)
            self.speakers = None;
            self.set_clock(now);
        }
    }

    /// The picture to be shown, if it is another than was last drawn.
    pub fn fresh(&mut self) -> Option<Frame> {
        self.fresh.take()
    }

    /// One that has been drawn: its memory is used again.
    pub fn drawn(&self, frame: Frame) {
        self.shared.lock().give_back(frame.pixels);
    }

    /// Say something of it, for diagnostics.
    pub fn describe(&self, now: Instant) -> String {
        let state = self.shared.lock();
        let about = state.about.map_or("nothing known yet".to_owned(), |about| {
            let (w, h) = about.size;
            format!("{w}x{h} length={}us sound={:?}", about.length, about.sound)
        });
        let (waiting, ended) = (state.frames.len(), state.ended.clone());
        let pid = state.pid;
        drop(state);
        format!(
            "{about} at={}us {} heard={} shown={} missed={} stood={} first={} waiting={waiting} process={}{}",
            self.place(now),
            match (self.paused, self.unseen, self.is_waiting()) {
                (true, ..) => "paused",
                (_, true, _) => "unseen",
                (.., true) => "waits",
                _ => "plays",
            },
            match (self.sound_on, &self.speaker) {
                (true, Some(_)) => "yes",
                (true, None) => "by nobody",
                (false, _) => "no",
            },
            self.shown,
            self.missed,
            self.stood,
            self.first
                .map_or("none".to_owned(), |took| format!("{}ms", took.as_millis())),
            pid.map_or("none".to_owned(), |pid| pid.to_string()),
            ended.map_or(String::new(), |why| format!(" ended: {}", why.words(None))),
        )
    }

    #[cfg(test)]
    pub(super) fn ring(&self) -> &Ring {
        &self.shared.ring
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.source.tell(None);
        self.shared.ring.lock().clear();
        let mut state = self.shared.lock();
        state.closed = true;
        end(&state);
        drop(state);
        self.shared.told.notify_all();
    }
}

/// Have the process end, if there is one: it is told nothing more, and lets go
/// of what decodes before it does (see `start::Started`).
fn end(state: &State) {
    if let Some(link) = &state.link {
        let _ = link.shutdown(std::net::Shutdown::Both);
    }
}

/// See a film played: start the child and hear it, until it ends or nobody
/// has the film any more. Why it ended, if that was not how.
fn played(shared: &Shared, kind: Kind) -> Result<(), Refusal> {
    let wanted = || !shared.lock().closed;
    let mut started = start(kind, &wanted)?;
    let failed = |e: std::io::Error| Refusal::Failed(e.to_string());
    let link = started.link.try_clone().map_err(failed)?;
    link.set_write_timeout(Some(shared.limits.0))
        .map_err(failed)?;
    {
        let mut state = shared.lock();
        state.link = Some(started.link.try_clone().map_err(failed)?);
        (state.pid, state.since) = (Some(started.pid()), Some(Instant::now()));
        #[cfg(test)]
        {
            state.had = state.pid;
        }
        if state.closed {
            return Ok(());
        }
    }
    log::debug!(
        "a film is decoded by {} ({:?})",
        started.pid(),
        started.rules
    );
    let pid = started.pid();
    // (It is seen off once it is known what came of the film, which waits for
    // nothing.)
    thread::scope(|scope| {
        let teller = thread::Builder::new().name("film orders".into());
        let teller = teller
            .spawn_scoped(scope, || see_to(shared, link, pid))
            .map_err(failed)?;
        let came = hear(shared, &mut started);
        // (Whatever it was, nothing more is told it.)
        let mut state = shared.lock();
        end(&state);
        state.pid = None;
        state.over = true;
        drop(state);
        shared.told.notify_all();
        let ended = teller.join().unwrap_or(None);
        if let Some(Ended::By(Fault::TooMuch)) = ended {
            // (What takes all there is is not left to it for long.)
            started.grace = GRACE_OF_MUCH;
        }
        match (shared.lock().closed, ended, came) {
            (true, ..) => Ok(()),
            (_, Some(Ended::By(fault)), _) => Err(Refusal::Undecoded(fault.words().to_owned())),
            // (Read again, it is the new one.)
            (_, Some(Ended::Changed), _) => {
                Err(Refusal::Failed("it changed while it was read".to_owned()))
            }
            (.., came) => Err(came),
        }
    })
}

/// How long one that takes too much memory is given to end by itself.
const GRACE_OF_MUCH: Duration = Duration::from_secs(1);

/// What a film was ended for from here.
#[derive(Clone, Copy, Debug)]
enum Ended {
    By(Fault),
    /// Its file is another now.
    Changed,
}

/// Hear what the child says, until there is nothing more to hear: why.
fn hear(shared: &Shared, started: &mut Started) -> Refusal {
    let link = &mut started.link;
    let crashed = || Refusal::Undecoded(Fault::Crashed.words().to_owned());
    let (mut asked, mut late) = (0, 0);
    loop {
        let mut head = [0; HEAD];
        if link.read_exact(&mut head).is_err() {
            return crashed();
        }
        let mut state = shared.lock();
        let Some(said) = state.held.read(&head) else {
            return crashed();
        };
        asked = match said {
            Said::Want { .. } if asked < MOST_ASKED => asked + 1,
            Said::Want { .. } => return crashed(),
            _ => 0,
        };
        match said {
            Said::Want { at, need, most } => {
                state.want = Some((at, need, most));
                drop(state);
                shared.told.notify_all();
            }
            Said::About {
                size,
                length,
                sound,
                moves,
            } => {
                state.about = Some(About {
                    size,
                    length,
                    sound,
                    moves,
                });
                state.since = Some(Instant::now());
                drop(state);
                (shared.wake)();
            }
            Said::Frame {
                turn,
                at,
                until,
                kept,
            } => {
                let len = said.follows();
                let spare = (state.spare.pop()).filter(|pixels| pixels.len() == len);
                drop(state);
                let Some(mut pixels) = spare.or_else(|| Pixels::new(len)) else {
                    return Refusal::Failed("there is no memory for it".to_owned());
                };
                if link.read_exact(&mut pixels).is_err() {
                    return crashed();
                }
                let mut state = shared.lock();
                state.since = Some(Instant::now());
                late = 0;
                // (One of before it was moved is nothing any more.)
                if turn != state.turn {
                    state.give_back(pixels);
                    continue;
                }
                state.frames.push_back(Frame {
                    size: kept,
                    pixels,
                    at,
                    until,
                });
                // (A film of one picture has none after it.)
                if state.about.is_some_and(|about| !about.moves) {
                    state.held.owed = 0;
                }
                let hungry = std::mem::take(&mut state.hungry);
                drop(state);
                if hungry {
                    (shared.wake)();
                }
            }
            Said::Heard {
                ear,
                at,
                rate,
                many,
            } => {
                drop(state);
                let mut bytes = vec![0; many as usize * SOUND_FRAME];
                if link.read_exact(&mut bytes).is_err() {
                    return crashed();
                }
                // (Looked at only now, and until it is there: whoever has the
                // film may have turned it off, or moved on, meanwhile.)
                let state = shared.lock();
                if ear != state.ear {
                    late += 1;
                    if late > MOST_LATE {
                        return crashed();
                    }
                    continue;
                }
                let frames = bytes.as_chunks::<2>().0.iter();
                let frames = frames.map(|two| i16::from_ne_bytes(*two)).collect();
                let mut heard = shared.ring.lock();
                let first = heard.rate().is_none();
                if !heard.push(at, rate, frames) {
                    return crashed();
                }
                drop(heard);
                drop(state);
                if first {
                    (shared.wake)();
                }
            }
            // (It is on its way to where it was told to go, however long that
            // is; each time it says so it is further.)
            Said::AtIt(_) => state.since = Some(Instant::now()),
            Said::Still(_) => return crashed(),
            Said::Not(why) => return why.refusal(),
        }
    }
}

/// Tell the child what it is to do, and give it what it asks for, until
/// nobody has the film. What it was ended for, if it was from here.
fn see_to(shared: &Shared, mut link: UnixStream, pid: u32) -> Option<Ended> {
    in_haste();
    let mut state = shared.lock();
    let mut looked = Instant::now();
    // Since when it waits for a part of the file that has not come: that is
    // none of its doing.
    let mut idle: Option<Instant> = None;
    loop {
        if state.closed || state.over {
            return None;
        }
        if let Some(order) = state.orders.pop_front() {
            // (It owes nothing while it was told of no room.)
            if matches!(order, Order::More(_)) && state.since.is_none() {
                state.since = Some(Instant::now());
            }
            drop(state);
            let told = link.write_all(&order.to_bytes());
            state = shared.lock();
            if told.is_err() {
                end(&state);
                return None;
            }
            continue;
        }
        if let Some((at, need, most)) = state.want {
            drop(state);
            let read = shared.source.read(at, need, most);
            let bytes = match read {
                Read::Bytes(bytes) => Some(bytes),
                Read::Gone => Some(Vec::new()),
                Read::NotYet => None,
                Read::Changed => {
                    end(&shared.lock());
                    return Some(Ended::Changed);
                }
            };
            if let Some(bytes) = bytes {
                let mut now = shared.lock();
                // (It may have asked for another part meanwhile.)
                if now.want == Some((at, need, most)) {
                    now.want = None;
                }
                if idle.take().is_some() {
                    now.since = Some(Instant::now());
                }
                drop(now);
                let len = bytes.len() as u32;
                let gave = link
                    .write_all(&Order::Bytes { at, len }.to_bytes())
                    .and_then(|()| link.write_all(&bytes));
                state = shared.lock();
                if gave.is_err() {
                    end(&state);
                    return None;
                }
                continue;
            }
            state = shared.lock();
            idle.get_or_insert_with(Instant::now);
            let turned = state.want != Some((at, need, most)) || !state.orders.is_empty();
            if turned || state.closed || state.over {
                continue;
            }
            // (More of it may have come since it was looked for.)
            if !matches!(shared.source.read(at, need, need), Read::NotYet) {
                continue;
            }
            state = shared
                .told
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
            continue;
        }
        if !state.owes() {
            state.since = None;
            state = shared
                .told
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
            continue;
        }
        let since = *state.since.get_or_insert_with(Instant::now);
        let fault = if since.elapsed() > shared.limits.0 {
            Some(Fault::TooLong)
        } else if looked.elapsed() >= LOOKED_AT {
            looked = Instant::now();
            (memory_of(pid) > shared.limits.1).then_some(Fault::TooMuch)
        } else {
            None
        };
        if fault.is_some() {
            end(&state);
            return fault.map(Ended::By);
        }
        state = shared
            .told
            .wait_timeout(state, LOOKED_AT)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
}
