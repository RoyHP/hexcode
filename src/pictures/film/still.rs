//! A still picture of a film's beginning, to stand for it by the pointer:
//! the first of its pictures that is not black, as a small file, with what
//! is known of the film. It is made where the film is, by a process apart as
//! everything else that comes of a film (see [`super::child`]), and is all
//! that crosses from another Mac for a preview.

use std::{
    collections::VecDeque,
    io::Write,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use super::{
    About, Kind, Refusal, Source,
    source::Read,
    start::{fill, start},
    wire::{HEAD, Held, Order, Said, Work},
};
use crate::pictures::{
    PREVIEW_SIDE, Stamp,
    apart::{Fault, LOOK_EVERY, PATIENCE, TOO_LONG, memory_of},
};

/// The most memory it may take.
const TOO_MUCH: u64 = 2 << 30;

/// How long whoever decodes a film may owe something, and how much memory it
/// may have.
pub(super) fn limits() -> (Duration, u64) {
    #[cfg(test)]
    if let Some(limits) = super::tests::limits() {
        return limits;
    }
    (TOO_LONG * PATIENCE, TOO_MUCH)
}
/// For how long a film its decoder came to nothing over is refused without
/// another try, and how many are known: a preview that stays up is asked
/// for again and again.
const REFUSED_FOR: Duration = Duration::from_secs(60);
const REFUSED_MOST: usize = 32;

/// What stands for a film.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Still {
    pub about: About,
    /// A JPEG.
    pub file: Vec<u8>,
}

static REFUSED: Mutex<VecDeque<(String, Stamp, Refusal, Instant)>> = Mutex::new(VecDeque::new());

/// Make one, no more than `side` pixels on its longer side, for as long as
/// `wanted` says that it is.
pub fn still(film: &Source, side: u32, wanted: &dyn Fn() -> bool) -> Result<Still, Refusal> {
    let refused = || REFUSED.lock().unwrap_or_else(PoisonError::into_inner);
    let known = {
        let mut refused = refused();
        refused.retain(|(.., at)| at.elapsed() < REFUSED_FOR);
        let same =
            |one: &&(String, Stamp, Refusal, Instant)| one.0 == film.at() && one.1 == film.stamp();
        refused.iter().find(same).map(|one| one.2.clone())
    };
    if let Some(why) = known {
        return Err(why);
    }
    let made = make(film, side.clamp(1, PREVIEW_SIDE), wanted);
    if let Err(why @ Refusal::Undecoded(_)) = &made {
        log::warn!(
            "no still picture of a film of {} bytes: {why:?}",
            film.size()
        );
        let mut refused = refused();
        let now = Instant::now();
        refused.push_back((film.at().to_owned(), film.stamp(), why.clone(), now));
        while refused.len() > REFUSED_MOST {
            refused.pop_front();
        }
    }
    made
}

fn make(film: &Source, side: u32, wanted: &dyn Fn() -> bool) -> Result<Still, Refusal> {
    let fell = |fault: Fault| Refusal::Undecoded(fault.words().to_owned());
    let mut started = start(Kind::Movie, wanted)?;
    let pid = started.child.id();
    let link = &mut started.link;
    let crashed = |_| fell(Fault::Crashed);
    link.set_read_timeout(Some(LOOK_EVERY)).map_err(crashed)?;
    link.set_write_timeout(Some(TOO_LONG * PATIENCE))
        .map_err(crashed)?;
    let room = (side, side);
    let order = Order::Open {
        work: Work::Still,
        size: film.size(),
        room,
    };
    link.write_all(&order.to_bytes()).map_err(crashed)?;
    let mut held = Held::new(Work::Still, film.size(), room);
    let (long, much) = limits();
    let began = Instant::now();
    let mut look = || {
        if !wanted() {
            return Err(Refusal::Lost);
        }
        if began.elapsed() > long {
            return Err(fell(Fault::TooLong));
        }
        match memory_of(pid) > much {
            true => Err(fell(Fault::TooMuch)),
            false => Ok(()),
        }
    };
    let crash = |why: Option<Refusal>| why.unwrap_or_else(|| fell(Fault::Crashed));
    let mut about = None;
    loop {
        let mut head = [0; HEAD];
        fill(link, &mut head, &mut look).map_err(crash)?;
        match held.read(&head).ok_or_else(|| fell(Fault::Crashed))? {
            Said::Want { at, need, most } => {
                let bytes = match film.read(at, need, most) {
                    Read::Bytes(bytes) => bytes,
                    _ => Vec::new(),
                };
                let len = bytes.len() as u32;
                link.write_all(&Order::Bytes { at, len }.to_bytes())
                    .and_then(|()| link.write_all(&bytes))
                    .map_err(crashed)?;
            }
            Said::About {
                size,
                length,
                sound,
                moves,
            } => {
                about = Some(About {
                    size,
                    length,
                    sound,
                    moves,
                });
            }
            Said::Still(len) => {
                let mut file = vec![0; len as usize];
                fill(link, &mut file, &mut look).map_err(crash)?;
                let is_jpeg = crate::pictures::kind_of(&file) == Some("public.jpeg");
                let about = about.filter(|_| is_jpeg);
                let about = about.ok_or_else(|| fell(Fault::Crashed))?;
                return Ok(Still { about, file });
            }
            Said::Not(why) => return Err(why.refusal()),
            _ => return Err(fell(Fault::Crashed)),
        }
    }
}
