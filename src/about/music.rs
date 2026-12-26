//! The tune as it is heard: played by `xm` into the app's own speaker
//! (`pictures::film::sound`), which asks for the next of it as it goes, a
//! moment before it is heard. So nothing is played ahead, there is no thread
//! but the speaker's, and what is being heard at this moment is known: what
//! was handed over last, less what waits in the speaker's buffers.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use super::xm::{Module, Player, Tick};
use crate::pictures::film::sound::{Ring, Speaker, Speakers};

/// The tune, byte for byte as its authors made it (see the README beside it).
pub const FILE: &[u8] = include_bytes!("../../assets/about/unreeeal_superhero_3.xm");
pub const RATE: u32 = 48_000;
/// How loud it is played: all its channels together stay well under the most
/// there is (a test sees to it), and it is no louder than speech.
const LOUD: f32 = 0.34;
/// How long it takes to come and to go; and to go where it gives way to
/// something else, a dictation, which would hear it: only not so short that it
/// clicks.
const FADE: Duration = Duration::from_millis(400);
const QUICK: Duration = Duration::from_millis(30);
/// How long after that the last of it has left the speaker.
const LEAVES: Duration = Duration::from_millis(160);
/// The most ticks kept for a picture that does not ask for them.
const MOST: usize = 100;

struct Playing {
    player: Player,
    on: bool,
    loud: f32,
    fade: Duration,
    /// What was handed over and is not known to have been heard, and the last
    /// that was.
    said: VecDeque<Tick>,
    last: Option<Tick>,
    /// A frame of it, and when that is heard.
    known: Option<(u64, Instant)>,
    frames: u64,
    room: Vec<[f32; 2]>,
}

/// What is heard at a moment.
pub struct Now {
    /// How many rows it is from the start.
    pub row: f64,
    /// The ticks that began since this was last asked, the last of them the
    /// one that is on.
    pub ticks: Vec<Tick>,
}

/// The tune being played, shared by who plays it and who draws to it.
#[derive(Clone)]
pub struct Tune {
    pub module: Arc<Module>,
    playing: Arc<Mutex<Playing>>,
}

impl Tune {
    pub fn new() -> Option<Self> {
        let module = Arc::new(Module::read(FILE)?);
        let playing = Playing {
            player: Player::new(module.clone(), RATE),
            on: false,
            loud: 0.0,
            fade: FADE,
            said: VecDeque::new(),
            last: None,
            known: None,
            frames: 0,
            room: Vec::new(),
        };
        Some(Self {
            module,
            playing: Arc::new(Mutex::new(playing)),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Playing> {
        self.playing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Have it come, or go.
    pub fn turn(&self, on: bool) {
        self.fade(on, FADE);
    }

    fn fade(&self, on: bool, fade: Duration) {
        let mut playing = self.lock();
        (playing.on, playing.fade) = (on, fade);
    }

    /// Fill `out` with what comes next, which is heard from `when` on. Once it
    /// has gone it stands still where it is.
    pub fn fill(&self, out: &mut [i16], when: Instant) {
        let playing = &mut *self.lock();
        let goal = f32::from(u8::from(playing.on));
        if goal == 0.0 && playing.loud == 0.0 {
            playing.known = None;
            return out.fill(0);
        }
        playing.known = Some((playing.frames, when));
        playing.room.resize(out.len() / 2, [0.0; 2]);
        let said = &mut playing.said;
        playing
            .player
            .play(&mut playing.room, |tick| said.push_back(tick));
        playing.frames += playing.room.len() as u64;
        while playing.said.len() > MOST {
            playing.last = playing.said.pop_front();
        }
        let by = 1.0 / (playing.fade.as_secs_f32() * RATE as f32);
        for (out, frame) in out.as_chunks_mut::<2>().0.iter_mut().zip(&playing.room) {
            playing.loud += (goal - playing.loud).clamp(-by, by);
            *out = frame.map(|part| (part * playing.loud * LOUD * 32767.0) as i16);
        }
    }

    /// What is heard at `now`; None while nothing is.
    pub fn heard(&self, now: Instant) -> Option<Now> {
        let playing = &mut *self.lock();
        // (A speaker that asks for no more plays no more.)
        let (frame, when) = playing
            .known
            .filter(|(_, when)| now.saturating_duration_since(*when) < FADE)?;
        let frames = |time: Duration| (time.as_secs_f64() * f64::from(RATE)) as u64;
        // (`when` is mostly still to come: that much waits in the speaker.)
        let at = (frame + frames(now.saturating_duration_since(when)))
            .checked_sub(frames(when.saturating_duration_since(now)))?;
        let mut ticks = Vec::new();
        while let Some(tick) = playing.said.pop_front_if(|tick| tick.frame <= at) {
            playing.last = Some(tick.clone());
            ticks.push(tick);
        }
        let last = playing.last.as_ref()?;
        let row = |tick: &Tick| tick.row as f64 + f64::from(tick.part);
        let on = playing.said.front().map_or(0.0, |next| {
            let part = at.saturating_sub(last.frame) as f64 / (next.frame - last.frame) as f64;
            (row(next) - row(last)) * part.min(1.0)
        });
        Some(Now {
            row: row(last) + on,
            ticks,
        })
    }
}

/// The tune and what it is heard by. Offscreen and in the tests it is given no
/// speakers, and there is none.
pub struct Music {
    pub tune: Tune,
    speakers: Option<Speakers>,
    speaker: Option<Speaker>,
    /// It is wanted, or going: until then, and whether at once.
    on: bool,
    going: Option<Instant>,
    quick: bool,
}

impl Music {
    pub fn new(tune: Tune, speakers: Option<Speakers>) -> Self {
        Self {
            tune,
            speakers,
            speaker: None,
            on: false,
            going: None,
            quick: false,
        }
    }

    /// Have it play if it is `wanted`, and else go out, `quick` if it is in
    /// the way of something, and the speaker rest once it has. Returns when
    /// that is to be looked at again.
    pub fn tend(&mut self, wanted: bool, quick: bool, now: Instant) -> Option<Instant> {
        // (It may be going already, slowly.)
        let sooner = quick && !self.quick && self.going.is_some();
        if wanted != self.on || sooner {
            self.on = wanted;
            self.quick = quick && !wanted;
            let fade = if self.quick { QUICK } else { FADE };
            self.tune.fade(wanted, fade);
            if !wanted {
                self.going = Some(now + fade + LEAVES);
            } else if self.going.take().is_none() {
                if self.speaker.is_none()
                    && let Some(speakers) = self.speakers
                {
                    let tune = self.tune.clone();
                    let ring = Ring::of(move |out, when| tune.fill(out, when));
                    self.speaker = speakers(RATE, ring);
                }
                self.run(true);
            }
        }
        if self.going.is_some_and(|gone| gone <= now) {
            self.going = None;
            self.run(false);
        }
        self.going
    }

    fn run(&self, on: bool) {
        if let Some(speaker) = &self.speaker {
            speaker.run(on);
        }
    }
}

impl Drop for Music {
    /// The window closes: the tune goes out by itself, and the speaker and all
    /// that was made for it with it.
    fn drop(&mut self) {
        self.tune.turn(false);
        let resting = !self.on && self.going.is_none();
        if let Some(speaker) = self.speaker.take().filter(|_| !resting) {
            let last = move || {
                thread::sleep(FADE + LEAVES);
                drop(speaker);
            };
            let _ = thread::Builder::new().name("about".into()).spawn(last);
        }
    }
}
