//! The films their decoder came to nothing over, for as long as the app
//! runs: none of them is tried again by itself, by whatever shows it. (It may
//! be asked for by name once more, by a click; and a file that has changed is
//! another film.)

use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard, PoisonError},
};

use super::{Refusal, Source};
use crate::pictures::Stamp;

/// How many are known. (Far more than anyone comes by.)
const MOST: usize = 1000;

type Known = VecDeque<(String, Stamp, Refusal)>;

static FELL: Mutex<Known> = Mutex::new(VecDeque::new());

fn known() -> MutexGuard<'static, Known> {
    FELL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Why a film was given up before, if it was: that very file.
pub fn fell(film: &Source) -> Option<Refusal> {
    let known = known();
    let same = |one: &&(String, Stamp, Refusal)| one.0 == film.at() && one.1 == film.stamp();
    known.iter().rev().find(same).map(|one| one.2.clone())
}

/// Nothing came of a film: known from now on, if that was its decoder's doing.
pub(super) fn remember(film: &Source, why: &Refusal) {
    if !matches!(why, Refusal::Undecoded(_)) {
        return;
    }
    log::warn!("a film of {} bytes was given up: {why:?}", film.size());
    let mut known = known();
    known.retain(|one| one.0 != film.at() || one.1 != film.stamp());
    known.push_back((film.at().to_owned(), film.stamp(), why.clone()));
    while known.len() > MOST {
        known.pop_front();
    }
}
