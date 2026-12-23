//! A watch over what the system's decoder is asked to do. It may not come
//! back from a picture. Then nobody waits for it for long: whoever has the
//! film is told, its session is ended, and only when that has had its time
//! does the process go.
//!
//! It is a thread that sleeps while nothing is asked of the decoder, and
//! while something is, wakes no more than once in the time that may take: a
//! film that plays costs it nothing to speak of.

use std::{
    io,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

/// How long the decoder is given to come back by itself once it is given up,
/// and then how long to be ended.
pub(super) const MOMENT: Duration = Duration::from_secs(3);

/// How a decoder that was given up came to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Left {
    /// It came back after all, and was let go of as ever.
    ByItself,
    /// Its session was ended from outside, and that was done.
    Ended,
    /// Neither came of it in time.
    Neither,
}

type Ends = Box<dyn FnOnce() + Send>;

struct State {
    /// Since when something is asked of it, and how long that may take.
    asked: Option<(Instant, Duration)>,
    /// The watch sleeps until it is woken.
    asleep: bool,
    given_up: bool,
    /// Whoever asked has come back since, and has let go of the decoder.
    back: bool,
    ends: Option<Ends>,
}

struct Shared {
    state: Mutex<State>,
    told: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wait for no longer than that for something to be so.
    fn within(&self, time: Duration, done: impl Fn(&State) -> bool) -> bool {
        let state = self.lock();
        let left = |state: &mut State| !done(state);
        let waited = self.told.wait_timeout_while(state, time, left);
        let (state, _) = waited.unwrap_or_else(PoisonError::into_inner);
        done(&state)
    }
}

/// Something was given up while it was asked for: nothing more is to be asked
/// or said by whoever asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct GivenUp;

#[derive(Clone)]
pub(super) struct Watch(Option<Arc<Shared>>);

impl Watch {
    /// None at all: for the app's own films, which somebody else waits for.
    pub fn none() -> Self {
        Self(None)
    }

    /// `tell` is called once, by the watch's own thread, when it gives
    /// something up; and `leave` when there is no more to wait for, which is
    /// to end the process.
    pub fn new(
        tell: impl FnOnce() + Send + 'static,
        leave: impl FnOnce(Left) + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                asked: None,
                asleep: false,
                given_up: false,
                back: false,
                ends: None,
            }),
            told: Condvar::new(),
        });
        let watch = Self(Some(shared.clone()));
        let work = move || {
            look(&shared);
            tell();
            leave(see_off(&shared));
        };
        thread::Builder::new().name("watch".into()).spawn(work)?;
        Ok(watch)
    }

    /// Ask something of the decoder that may take so long. Not done, or not
    /// taken, once anything was given up.
    pub fn within<R>(&self, time: Duration, ask: impl FnOnce() -> R) -> Result<R, GivenUp> {
        let Some(shared) = &self.0 else {
            return Ok(ask());
        };
        {
            let mut state = shared.lock();
            if state.given_up {
                return Err(GivenUp);
            }
            state.asked = Some((Instant::now(), time));
            if std::mem::take(&mut state.asleep) {
                shared.told.notify_all();
            }
        }
        let came = ask();
        let mut state = shared.lock();
        state.asked = None;
        match state.given_up {
            true => Err(GivenUp),
            false => Ok(came),
        }
    }

    /// Said by whoever was told that it was given up, once it has let go of
    /// the decoder: that was the last that is waited for.
    pub fn let_go(&self) {
        if let Some(shared) = &self.0 {
            shared.lock().back = true;
            shared.told.notify_all();
        }
    }

    /// What ends the decoder from outside, from now on.
    pub fn ends_by(&self, ends: Option<Ends>) {
        if let Some(shared) = &self.0 {
            shared.lock().ends = ends;
        }
    }
}

/// Sleep until something takes too long, and give it up.
fn look(shared: &Shared) {
    let mut state = shared.lock();
    loop {
        let left = state
            .asked
            .map(|(since, time)| time.saturating_sub(since.elapsed()));
        state = match left {
            Some(Duration::ZERO) => break,
            Some(left) => {
                let woken = shared.told.wait_timeout(state, left);
                woken.unwrap_or_else(PoisonError::into_inner).0
            }
            None => {
                state.asleep = true;
                let woken = shared.told.wait(state);
                woken.unwrap_or_else(PoisonError::into_inner)
            }
        };
    }
    state.given_up = true;
}

/// See the decoder to its end, as far as that goes.
fn see_off(shared: &Arc<Shared>) -> Left {
    if shared.within(MOMENT, |state| state.back) {
        return Left::ByItself;
    }
    let Some(ends) = shared.lock().ends.take() else {
        return Left::Neither;
    };
    // (By a thread that is not waited for for ever either.)
    let (tell, told) = std::sync::mpsc::channel();
    let end = move || {
        ends();
        let _ = tell.send(());
    };
    let begun = thread::Builder::new().name("ending".into()).spawn(end);
    match begun.is_ok() && told.recv_timeout(MOMENT).is_ok() {
        true => Left::Ended,
        false => Left::Neither,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};

    const LONG: Duration = Duration::from_secs(60);
    const SHORT: Duration = Duration::from_millis(50);

    /// A watch, and what comes of it: that it told, and how it left.
    fn watch() -> (Watch, Receiver<()>, Receiver<Left>) {
        let (tell, told) = channel();
        let (leave, left) = channel();
        let watch = Watch::new(
            move || tell.send(()).unwrap(),
            move |how| leave.send(how).unwrap(),
        );
        (watch.expect("a thread"), told, left)
    }

    #[test]
    fn what_comes_back_in_time_is_taken_however_often() {
        let (watch, told, left) = watch();
        for n in 0..1000 {
            assert_eq!(watch.within(LONG, || n * 2), Ok(n * 2));
        }
        // Time in which nothing is asked counts for nothing.
        let (other, _told, _left) = self::watch();
        assert_eq!(other.within(LONG, || 1), Ok(1));
        thread::sleep(SHORT * 3);
        assert_eq!(watch.within(LONG, || 1), Ok(1));
        assert!(told.try_recv().is_err() && left.try_recv().is_err());
    }

    #[test]
    fn what_does_not_come_back_is_told_first_and_ended_after() {
        let (watch, told, left) = watch();
        let (end, ended) = channel();
        watch.ends_by(Some(Box::new(move || end.send(()).unwrap())));
        // It is stuck until its session is ended.
        let stuck = watch.within(SHORT, || {
            told.recv_timeout(LONG).expect("told while it was stuck");
            assert!(ended.try_recv().is_err(), "given a moment first");
            ended.recv_timeout(LONG).expect("ended");
        });
        assert_eq!(stuck, Err(GivenUp));
        assert_eq!(left.recv_timeout(LONG), Ok(Left::Ended));
        // Nothing is asked after that.
        assert_eq!(watch.within(LONG, || panic!("asked")), Err(GivenUp));
    }

    #[test]
    fn what_comes_back_late_is_not_taken_and_not_ended_from_outside() {
        let (watch, told, left) = watch();
        watch.ends_by(Some(Box::new(|| panic!("it came back by itself"))));
        let late = watch.within(SHORT, || told.recv_timeout(LONG).expect("told"));
        assert_eq!(late, Err(GivenUp));
        // (It has the decoder to let go of first.)
        assert!(left.recv_timeout(SHORT).is_err());
        watch.let_go();
        assert_eq!(left.recv_timeout(LONG), Ok(Left::ByItself));
    }

    #[test]
    fn what_cannot_be_ended_is_left_all_the_same() {
        for ends in [None, Some(Box::new(|| thread::sleep(LONG * 60)) as Ends)] {
            let (watch, _told, left) = watch();
            watch.ends_by(ends);
            let other = watch.clone();
            thread::spawn(move || other.within(SHORT, || thread::sleep(LONG * 60)));
            assert_eq!(left.recv_timeout(LONG), Ok(Left::Neither));
        }
    }
}
