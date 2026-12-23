//! What stands for a film by the pointer: what is known of it, from its index
//! alone ([`signed`]); and with [`PICTURED`], a still picture of its beginning
//! too, the first of its pictures that is not black, as a small file. That is
//! made where the film is, by a process apart as everything else that comes of
//! a film (see [`super::child`]), and is all that crosses from another Mac for
//! a preview.

use std::{
    io::Write,
    time::{Duration, Instant},
};

use super::{
    About, Kind, Refusal, Source,
    fell::{fell, remember},
    open::open,
    source::Read,
    start::{fill, start},
    wire::{HEAD, Held, NotPlayed, Order, Said, Work},
};
use crate::pictures::{
    PREVIEW_SIDE,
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

/// Whether a picture is made of a film for what stands for it by the pointer.
/// It is not: a decoder is asked for only by somebody who has a film played,
/// and what is shown for a look is the sign for one and how long it is, which
/// its index says. (Everything that makes and shows one is here, and in the
/// preview: this is all there is to change.)
pub const PICTURED: bool = false;

/// What stands for a film.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Still {
    pub about: About,
    /// A JPEG; nothing, where there is only what is known of it.
    pub file: Vec<u8>,
}

/// What stands for a film: no more than `side` pixels on its longer side,
/// and made for as long as `wanted` says that it is.
pub fn still(film: &Source, side: u32, wanted: &dyn Fn() -> bool) -> Result<Still, Refusal> {
    match PICTURED {
        true => pictured(film, side, wanted),
        false => signed(film, wanted),
    }
}

/// How long it may take to say what a film is, in all. (It is a look nobody
/// clicked for, and others wait for the place it is read in.)
const SIGNED_WITHIN: Duration = Duration::from_millis(300);

/// What is known of a film without a decoder, and no picture: by its index,
/// which is read here.
pub(super) fn signed(film: &Source, wanted: &dyn Fn() -> bool) -> Result<Still, Refusal> {
    // (A test's Mac may stand still for as long as that.)
    let within = SIGNED_WITHIN * if cfg!(test) { 100 } else { 1 };
    signed_within(film, within, wanted)
}

pub(super) fn signed_within(
    film: &Source,
    within: Duration,
    wanted: &dyn Fn() -> bool,
) -> Result<Still, Refusal> {
    let began = Instant::now();
    let mut on = || match wanted() {
        false => Err(Refusal::Lost),
        true if began.elapsed() >= within => Err(Refusal::Failed(
            "its index takes too long to read".to_owned(),
        )),
        true => Ok(()),
    };
    let mut read = |at, need, most| match film.read(at, need, most) {
        Read::Bytes(bytes) => Ok(bytes),
        Read::Changed => Err(Refusal::Failed("it changed while it was read".to_owned())),
        Read::Gone | Read::NotYet => Err(NotPlayed::Short.refusal()),
    };
    let about = open(&mut read, film.size(), &mut on)?.about();
    let about = about.ok_or_else(|| NotPlayed::Broken.refusal())?;
    let file = Vec::new();
    Ok(Still { about, file })
}

/// The same with a picture.
pub(super) fn pictured(
    film: &Source,
    side: u32,
    wanted: &dyn Fn() -> bool,
) -> Result<Still, Refusal> {
    if let Some(why) = fell(film) {
        return Err(why);
    }
    let made = make(film, side.clamp(1, PREVIEW_SIDE), wanted);
    if let Err(why) = &made {
        remember(film, why);
    }
    made
}

fn make(film: &Source, side: u32, wanted: &dyn Fn() -> bool) -> Result<Still, Refusal> {
    let fell = |fault: Fault| Refusal::Undecoded(fault.words().to_owned());
    let mut started = start(Kind::Movie, wanted)?;
    let pid = started.pid();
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
    let mut held = Held::new(Work::Still, Kind::Movie, film.size(), room);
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
                    Read::Changed => {
                        let why = "it changed while it was read";
                        return Err(Refusal::Failed(why.to_owned()));
                    }
                    Read::Gone | Read::NotYet => Vec::new(),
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
            Said::AtIt(_) => {}
            Said::Not(why) => return Err(why.refusal()),
            _ => return Err(fell(Fault::Crashed)),
        }
    }
}
