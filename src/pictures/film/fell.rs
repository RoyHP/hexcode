//! The films their decoder came to nothing over, for as long as the app
//! runs: none of them is begun again by itself, by whatever shows it, nor when
//! there is another file in its place. It waits until somebody asks for it by
//! name once more, by a click ([`forget`]).

use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard, PoisonError},
};

use super::{Refusal, Source};

/// How many are known. (Far more than anyone comes by.)
const MOST: usize = 1000;

type Known = VecDeque<(Place, Refusal)>;

/// Which machine a film is on, if not this one, and where there.
type Place = (Option<String>, String);

static FELL: Mutex<Known> = Mutex::new(VecDeque::new());

fn known() -> MutexGuard<'static, Known> {
    FELL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn is(film: &Source, (host, at): &Place) -> bool {
    film.host() == host.as_deref() && film.at() == at
}

/// Why the film in that place was given up, if one was.
pub fn fell(film: &Source) -> Option<Refusal> {
    let known = known();
    let one = known.iter().find(|(place, _)| is(film, place));
    one.map(|(_, why)| why.clone())
}

/// Somebody has asked for the film in that place: what comes of it now is what
/// is known.
pub fn forget(film: &Source) {
    known().retain(|(place, _)| !is(film, place));
}

/// Nothing came of a film: known from now on, if that was its decoder's doing.
pub(super) fn remember(film: &Source, why: &Refusal) {
    if !matches!(why, Refusal::Undecoded(_)) {
        return;
    }
    log::warn!("a film of {} bytes was given up: {why:?}", film.size());
    forget(film);
    let mut known = known();
    let host = film.host().map(str::to_owned);
    known.push_back(((host, film.at().to_owned()), why.clone()));
    while known.len() > MOST {
        known.pop_front();
    }
}
