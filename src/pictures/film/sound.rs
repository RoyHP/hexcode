//! A film's sound, once it has been decoded: numbers, which are kept here
//! until it is their time ([`Heard`]), and what plays them ([`Speaker`]).
//!
//! It is decoded where the pictures are, in the process apart, which has no
//! way to be heard and needs none. What comes here is no more than how far
//! to move a loudspeaker, whatever file it is of, and is played by the app
//! as any app plays sound. The pictures' clock says what is to be heard
//! when: where the two part, the sound is what gives.
//!
//! Nothing is played unless whoever has the film was given a way to
//! ([`Speakers`]): the window's app is, and nothing else. Offscreen and in
//! the tests there is none.

use std::{
    collections::VecDeque,
    ffi::c_void,
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};

use super::index::SECOND;

/// The most sound that may wait to be heard, in frames: ten seconds of the
/// fastest there is, where no more than two are ever asked for ahead.
const MOST_WAITING: usize = 96_000 * 10;
/// By how much what is heard may be off the pictures before it is put
/// right, and how far ahead of being heard it is asked for.
const OFF_BY: i64 = (SECOND / 16) as i64;
const BUFFERS: usize = 3;
const EACH: Duration = Duration::from_millis(40);

/// Where a film is: at a time in it, and since when it has gone on from
/// there, if it does. Times are in millionths of a second.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clock {
    pub at: u64,
    pub since: Option<Instant>,
}

impl Clock {
    pub fn now(&self, now: Instant) -> u64 {
        let gone = self.since.map(|since| now.saturating_duration_since(since));
        self.at + gone.map_or(0, |gone| u64::try_from(gone.as_micros()).unwrap_or(0))
    }

    /// Stand still where it is.
    pub fn stop(&mut self, now: Instant) {
        *self = Self {
            at: self.now(now),
            since: None,
        };
    }

    pub fn go(&mut self, now: Instant) {
        self.since.get_or_insert(now);
    }
}

/// Some sound, from then on: left and right by turns.
struct Piece {
    at: u64,
    frames: Vec<i16>,
}

/// What makes sound as it is asked for: fills what it is given, which is heard
/// from that moment on.
type Maker = Box<dyn FnMut(&mut [i16], Instant) + Send>;

/// The sound that has come and has not been heard.
#[derive(Default)]
pub struct Heard {
    /// It does not come at all but is made then, and there is no clock (the
    /// tune of the About screen).
    maker: Option<Maker>,
    rate: u32,
    pieces: VecDeque<Piece>,
    waiting: usize,
    pub clock: Clock,
    #[cfg(test)]
    told: Option<Instant>,
}

/// Shared by who hears it from the child, who plays it, and who has the
/// film.
#[derive(Clone, Default)]
pub struct Ring(Arc<Mutex<Heard>>);

impl Ring {
    /// One whose sound is made as it is asked for.
    pub fn of(maker: impl FnMut(&mut [i16], Instant) + Send + 'static) -> Self {
        let maker: Maker = Box::new(maker);
        Self(Arc::new(Mutex::new(Heard {
            maker: Some(maker),
            ..Heard::default()
        })))
    }

    pub fn lock(&self) -> MutexGuard<'_, Heard> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Heard {
    /// Some more came. False if that is more than makes sense.
    pub fn push(&mut self, at: u64, rate: u32, frames: Vec<i16>) -> bool {
        if self.rate != rate {
            self.clear();
            self.rate = rate;
        }
        self.waiting += frames.len() / 2;
        self.pieces.push_back(Piece { at, frames });
        self.waiting <= MOST_WAITING
    }

    /// Nothing of what there is is to be heard.
    pub fn clear(&mut self) {
        self.pieces.clear();
        self.waiting = 0;
    }

    /// What time it is; in a test, what it is told that it is.
    fn time(&self) -> Instant {
        #[cfg(test)]
        if let Some(told) = self.told {
            return told;
        }
        Instant::now()
    }

    /// How many frames there are to a second, once any have come.
    pub fn rate(&self) -> Option<u32> {
        (self.rate > 0).then_some(self.rate)
    }

    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.waiting
    }

    fn lasts(&self, frames: usize) -> u64 {
        frames as u64 * SECOND / u64::from(self.rate.max(1))
    }

    /// Let go of what should have been heard by then.
    pub fn past(&mut self, then: u64) {
        while let Some(first) = self.pieces.front()
            && first.at.saturating_add(self.lasts(first.frames.len() / 2)) <= then
        {
            self.waiting -= first.frames.len() / 2;
            self.pieces.pop_front();
        }
    }

    /// Fill `out` with what is to be heard from the moment `when` on, and
    /// with silence where there is nothing. What follows what was heard
    /// last does so without a break, for as long as that is not off the
    /// pictures by more than anyone notices.
    pub fn fill(&mut self, out: &mut [i16], when: Instant) {
        if let Some(make) = &mut self.maker {
            return make(out, when);
        }
        out.fill(0);
        if self.clock.since.is_none() || self.rate == 0 {
            return;
        }
        let wanted = self.clock.now(when);
        self.past(wanted.saturating_sub(OFF_BY as u64));
        let Some(first) = self.pieces.front() else {
            return;
        };
        // (An hour off is as good as any time.)
        let hour = 3600 * i128::from(SECOND);
        let off = (i128::from(first.at) - i128::from(wanted)).clamp(-hour, hour) as i64;
        let frames = |micros: i64| (micros * i64::from(self.rate) / SECOND as i64) as usize;
        let mut into = 0;
        if off > OFF_BY {
            // (Not yet: silence until it is.)
            into = frames(off).min(out.len() / 2) * 2;
        } else if off < -OFF_BY {
            self.skip(frames(-off));
        }
        while into < out.len()
            && let Some(first) = self.pieces.front_mut()
        {
            let take = first.frames.len().min(out.len() - into);
            out[into..into + take].copy_from_slice(&first.frames[..take]);
            into += take;
            self.skip(take / 2);
        }
    }

    /// Go past so many frames of what is first.
    fn skip(&mut self, mut frames: usize) {
        while frames > 0
            && let Some(first) = self.pieces.front_mut()
        {
            let there = first.frames.len() / 2;
            let take = frames.min(there);
            self.waiting -= take;
            frames -= take;
            if take == there {
                self.pieces.pop_front();
                continue;
            }
            first.frames.drain(..take * 2);
            let lasts = take as u64 * SECOND / u64::from(self.rate.max(1));
            first.at = first.at.saturating_add(lasts);
        }
    }
}

/// What makes something that plays sound: given how many frames there are
/// to a second and where they are.
pub type Speakers = fn(u32, Ring) -> Option<Speaker>;

/// Something that plays what is in a [`Ring`], while it is on. It plays
/// nothing more once it is let go.
pub struct Speaker(mpsc::Sender<bool>);

impl Speaker {
    /// The system's own way to play sound, by the device the user has
    /// chosen. What it does is done in a thread of its own: to begin may
    /// take a while where that device has to be woken.
    pub fn system(rate: u32, ring: Ring) -> Option<Self> {
        let (tell, told) = mpsc::channel::<bool>();
        let work = move || {
            let mut queue: Option<Queue> = None;
            while let Ok(mut on) = told.recv() {
                // (The last that was said is what counts.)
                while let Ok(then) = told.try_recv() {
                    on = then;
                }
                if on && queue.is_none() {
                    queue = Queue::new(rate, ring.clone()).filter(Queue::start);
                } else if !on {
                    queue = None;
                }
            }
        };
        let thread = thread::Builder::new().name("film sound".into());
        thread.spawn(work).ok()?;
        Some(Self(tell))
    }

    pub fn run(&self, on: bool) {
        let _ = self.0.send(on);
    }
}

/// `AudioStreamBasicDescription`.
#[repr(C)]
struct Stream {
    rate: f64,
    kind: u32,
    flags: u32,
    packet_bytes: u32,
    packet_frames: u32,
    frame_bytes: u32,
    channels: u32,
    channel_bits: u32,
    reserved: u32,
}

impl Stream {
    /// Left and right by turns, two bytes each.
    fn plain(rate: u32) -> Self {
        Self {
            rate: rate.into(),
            kind: u32::from_be_bytes(*b"lpcm"),
            // `kAudioFormatFlagIsSignedInteger`, `kAudioFormatFlagIsPacked`.
            flags: 4 | 8,
            packet_bytes: 4,
            packet_frames: 1,
            frame_bytes: 4,
            channels: 2,
            channel_bits: 16,
            reserved: 0,
        }
    }
}

/// `AudioQueueBuffer`, as far as it is used here.
#[repr(C)]
struct Room {
    most: u32,
    data: *mut c_void,
    len: u32,
}

type Queued = *mut c_void;

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioQueueNewOutput(
        format: *const Stream,
        call: extern "C" fn(*mut c_void, Queued, *mut Room),
        with: *mut c_void,
        run_loop: *const c_void,
        mode: *const c_void,
        flags: u32,
        out: *mut Queued,
    ) -> i32;
    fn AudioQueueAllocateBuffer(queue: Queued, len: u32, out: *mut *mut Room) -> i32;
    fn AudioQueueEnqueueBuffer(
        queue: Queued,
        buffer: *mut Room,
        packets: u32,
        described: *const c_void,
    ) -> i32;
    fn AudioQueueStart(queue: Queued, when: *const c_void) -> i32;
    fn AudioQueueDispose(queue: Queued, now: u8) -> i32;
}

/// The system's queue of sound to be played, which asks for more as it goes.
struct Queue {
    queue: Queued,
    rooms: Vec<*mut Room>,
    /// (What it is filled from: the queue has where it is.)
    ring: Box<Ring>,
}

/// The queue wants a buffer filled again.
extern "C" fn wants(with: *mut c_void, queue: Queued, room: *mut Room) {
    // SAFETY: `with` is the ring of the queue this is called for, which goes
    // after the queue does; the buffer is the queue's, handed over to be
    // filled, and has room for as much as it says.
    unsafe {
        let ring = &*with.cast::<Ring>();
        #[cfg(test)]
        if let Some(told) = &mut ring.lock().told {
            *told += EACH;
        }
        // (Those that were filled before it are heard first.)
        fill(ring, &mut *room, EACH * (BUFFERS as u32 - 1));
        AudioQueueEnqueueBuffer(queue, room, 0, std::ptr::null());
    }
}

/// Fill a buffer with what is to be heard that long from now, once those
/// before it have been.
///
/// # Safety
/// `room` is a buffer of a queue's.
unsafe fn fill(ring: &Ring, room: &mut Room, ahead: Duration) {
    // SAFETY: by the caller's word it has room for so many bytes, in which
    // there are whole numbers of two.
    let out = unsafe {
        std::slice::from_raw_parts_mut(room.data.cast::<i16>(), { room.most as usize / 4 * 2 })
    };
    let mut heard = ring.lock();
    let now = heard.time();
    heard.fill(out, now + ahead);
    room.len = (out.len() * 2) as u32;
}

impl Queue {
    fn new(rate: u32, ring: Ring) -> Option<Self> {
        let ring = Box::new(ring);
        let mut made = Self {
            queue: std::ptr::null_mut(),
            rooms: Vec::new(),
            ring,
        };
        // SAFETY: called as they are declared; the ring is in a box, and
        // outlives the queue, which is disposed of first.
        unsafe {
            let format = Stream::plain(rate);
            let failed = AudioQueueNewOutput(
                &raw const format,
                wants,
                (&raw const *made.ring).cast_mut().cast(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                &raw mut made.queue,
            );
            if failed != 0 || made.queue.is_null() {
                return None;
            }
            let len = (u128::from(rate) * EACH.as_micros() / 1_000_000) as u32 * 4;
            for _ in 0..BUFFERS {
                let mut room = std::ptr::null_mut();
                if AudioQueueAllocateBuffer(made.queue, len, &raw mut room) != 0 || room.is_null() {
                    return None;
                }
                made.rooms.push(room);
            }
        }
        Some(made)
    }

    /// Begin to play. False if it cannot.
    fn start(&self) -> bool {
        // SAFETY: the buffers are the queue's, and are handed back to it
        // filled.
        unsafe {
            for (n, room) in self.rooms.iter().enumerate() {
                fill(&self.ring, &mut **room, EACH * n as u32);
                AudioQueueEnqueueBuffer(self.queue, *room, 0, std::ptr::null());
            }
            AudioQueueStart(self.queue, std::ptr::null()) == 0
        }
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        if !self.queue.is_null() {
            // SAFETY: made by `new`, and let go this once, with its buffers;
            // no more is asked for by it when this has returned.
            unsafe { AudioQueueDispose(self.queue, 1) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second of sound at 1000 frames, each its own number.
    fn ring(from: u64, first: i16, many: i16) -> Heard {
        let mut heard = Heard::default();
        let frames = (first..first + many).flat_map(|n| [n, -n]).collect();
        assert!(heard.push(from, 1000, frames));
        heard
    }

    fn left(out: &[i16]) -> Vec<i16> {
        assert!(out.as_chunks::<2>().0.iter().all(|[l, r]| *l == -*r));
        out.iter().step_by(2).copied().collect()
    }

    #[test]
    fn what_is_heard_is_what_belongs_to_the_picture_there_is() {
        let now = Instant::now();
        let mut out = [9i16; 40];
        let mut heard = ring(0, 1, 1000);
        // Nothing while the film stands still.
        heard.fill(&mut out, now);
        assert_eq!(out, [0; 40]);
        heard.clock.go(now);
        heard.fill(&mut out, now);
        assert_eq!(left(&out), (1..21).collect::<Vec<i16>>());
        // A moment early or late, it goes on without a break.
        heard.fill(&mut out, now + Duration::from_millis(50));
        assert_eq!(left(&out), (21..41).collect::<Vec<i16>>());
        heard.fill(&mut out, now + Duration::from_millis(10));
        assert_eq!(left(&out), (41..61).collect::<Vec<i16>>());
        // Far off, it is put right: what is late is not heard at all.
        heard.fill(&mut out, now + Duration::from_millis(500));
        assert_eq!(left(&out), (501..521).collect::<Vec<i16>>());
        assert_eq!(heard.waiting(), 480);
        // And what is early is waited for.
        let mut heard = ring(SECOND, 1, 100);
        heard.clock.go(now);
        heard.fill(&mut out, now);
        assert_eq!(out, [0; 40]);
        heard.fill(&mut out, now + Duration::from_millis(910));
        assert_eq!(out, [0; 40]);
        assert_eq!(heard.waiting(), 100);
        heard.fill(&mut out, now + Duration::from_millis(990));
        assert_eq!(left(&out), (1..21).collect::<Vec<i16>>());
        // With none left there is silence.
        heard.fill(&mut out, now + Duration::from_secs(9));
        assert_eq!((out, heard.waiting()), ([0; 40], 0));
    }

    #[test]
    fn sound_that_is_said_to_be_at_no_time_there_is_does_no_harm() {
        let now = Instant::now();
        for at in [u64::MAX, u64::MAX / 2, i64::MAX as u64, 1 << 60] {
            let mut heard = ring(at, 1, 100);
            heard.clock.go(now);
            let mut out = [9i16; 40];
            heard.fill(&mut out, now + Duration::from_secs(5));
            assert_eq!(out, [0; 40], "it is not its time yet");
            heard.past(at);
            heard.skip(50);
            heard.past(u64::MAX);
        }
    }

    #[test]
    fn no_more_sound_waits_than_makes_sense() {
        let mut heard = Heard::default();
        let second = vec![0i16; 2 * 96_000];
        let took = (0..100).take_while(|n| heard.push(n * SECOND, 96_000, second.clone()));
        assert_eq!(took.count(), MOST_WAITING / 96_000);
        // What is past is let go, whether or not anybody hears it.
        heard.past(5 * SECOND);
        assert_eq!(heard.waiting(), (MOST_WAITING / 96_000 + 1 - 5) * 96_000);
        // Of another rate it is other sound.
        assert!(heard.push(0, 48_000, vec![0; 200]));
        assert_eq!((heard.waiting(), heard.rate()), (100, Some(48_000)));
        heard.clear();
        assert_eq!(heard.waiting(), 0);
    }

    /// The system's queue is played into memory here, by its own way of
    /// doing that (`AudioQueueSetOfflineRenderFormat`): no device has any
    /// part in it, and it is not begun if that is refused. (And what is in
    /// it would hardly be heard.)
    #[test]
    fn the_systems_queue_plays_what_is_there_into_memory() {
        #[repr(C)]
        struct When {
            sample: f64,
            rest: [u64; 6],
            flags: u32,
            reserved: u32,
        }
        #[link(name = "AudioToolbox", kind = "framework")]
        unsafe extern "C" {
            fn AudioQueueSetOfflineRenderFormat(
                queue: Queued,
                format: *const Stream,
                layout: *const c_void,
            ) -> i32;
            fn AudioQueueOfflineRender(
                queue: Queued,
                when: *const When,
                room: *mut Room,
                frames: u32,
            ) -> i32;
        }
        let ring = Ring::default();
        // (By a time of its own, which goes on by a buffer with each that the
        // queue has played: how long any of this takes here is nothing to it.)
        let began = Instant::now();
        let frames: Vec<i16> = (0..48_000i32)
            .flat_map(|n| [(n % 7 + 1) as i16, (n % 5 + 1) as i16])
            .collect();
        {
            let mut heard = ring.lock();
            assert!(heard.push(0, 48_000, frames.clone()));
            heard.clock.go(began);
            heard.told = Some(began);
        }
        let Some(queue) = Queue::new(48_000, ring.clone()) else {
            eprintln!("this Mac has no queue of sound: not tested");
            return;
        };
        let format = Stream::plain(48_000);
        // SAFETY: as declared; the queue and its buffers are there until the
        // end of this.
        let heard = unsafe {
            let layout: [u32; 3] = [101 << 16 | 2, 0, 0];
            let refused = AudioQueueSetOfflineRenderFormat(
                queue.queue,
                &raw const format,
                layout.as_ptr().cast(),
            );
            if refused != 0 {
                eprintln!("it cannot be played into memory ({refused}): not tested");
                return;
            }
            assert!(queue.start());
            let mut room = std::ptr::null_mut();
            assert_eq!(
                AudioQueueAllocateBuffer(queue.queue, 4 * 4096, &raw mut room),
                0
            );
            let mut heard: Vec<i16> = Vec::new();
            let mut at = 0.0;
            for n in 0..40 {
                let when = When {
                    sample: at,
                    rest: [0; 6],
                    flags: 1,
                    reserved: 0,
                };
                let many = if n == 0 { 0 } else { 1024 };
                let failed = AudioQueueOfflineRender(queue.queue, &raw const when, room, many);
                assert_eq!(failed, 0);
                let got = (*room).len as usize / 2;
                heard.extend(std::slice::from_raw_parts((*room).data.cast::<i16>(), got));
                at += f64::from(many);
                if n % 10 == 0 {
                    thread::sleep(Duration::from_millis(150));
                }
            }
            heard
        };
        // Stretches of it, as it was, one frame after another. (Here it is
        // asked for as fast as it can be, and a busy Mac may not have the next
        // of it there in time: not all of it is without a gap.)
        const STRETCH: usize = 4096;
        let begins = heard.iter().position(|n| *n != 0).expect("some of it");
        let mut stretches = heard[begins..].as_chunks::<STRETCH>().0.iter();
        let there = stretches.any(|some| frames.windows(STRETCH).any(|frames| frames == some));
        assert!(there, "{:?}", &heard[begins..][..40]);
        // It is let go, and nothing is asked of the ring after that.
        drop(queue);
        let waiting = ring.lock().waiting();
        thread::sleep(EACH * 2);
        assert_eq!(ring.lock().waiting(), waiting);
    }
}
