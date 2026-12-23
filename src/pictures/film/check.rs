//! `hexcode decode-film check`: play the app's own films in a process
//! apart, shut in, as any film is, and say what came of it on this Mac.

use std::{
    io::Write,
    time::{Duration, Instant},
};

use super::{
    Kind, Refusal,
    child::{is_ours, made_of},
    start::{fill, start},
    wire::{HEAD, Held, Order, SOUND_FRAME, Said, Work},
};
use crate::pictures::apart::{LOOK_EVERY, Rules};

/// How long one may take.
const WITHIN: Duration = Duration::from_secs(if cfg!(test) { 120 } else { 60 });

/// What came of one of them, decoded shut in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Came {
    pub rules: Rules,
    /// How many of its pictures came, and whether each was the one it is.
    pub pictures: usize,
    pub good: bool,
    /// How many frames of its sound there were.
    pub sound: usize,
}

/// Whether the rules were tried on a macOS like this one (27, or later).
fn tried_here() -> bool {
    let release = crate::dictation::darwin_release().unwrap_or_default();
    let major = release.split('.').next().and_then(|n| n.parse().ok());
    major.is_some_and(|major: u32| major >= 27)
}

/// Play one, from its beginning to its end, as fast as it goes.
pub(super) fn plays(film: &[u8]) -> Result<Came, Refusal> {
    let began = Instant::now();
    let failed = |e: std::io::Error| Refusal::Failed(e.to_string());
    let crashed = || Refusal::Failed("its process came to nothing".to_owned());
    let mut started = start(Kind::of(film), &|| began.elapsed() < WITHIN)?;
    let mut came = Came {
        rules: started.rules,
        pictures: 0,
        good: true,
        sound: 0,
    };
    let link = &mut started.link;
    link.set_read_timeout(Some(LOOK_EVERY)).map_err(failed)?;
    let (size, room) = (film.len() as u64, (4096, 4096));
    let mut held = Held::new(Work::Play, size, room);
    let orders = [
        Order::Open {
            work: Work::Play,
            size,
            room,
        },
        Order::Go {
            turn: 1,
            from: 0,
            room,
            ear: 1,
        },
        Order::More(1000),
        Order::Until(u64::from(u32::MAX)),
    ];
    for order in &orders {
        held.told(order);
        link.write_all(&order.to_bytes()).map_err(failed)?;
    }
    let mut look = || match began.elapsed() < WITHIN {
        true => Ok(()),
        false => Err(Refusal::Failed("it takes too long".to_owned())),
    };
    let mut length = u64::MAX;
    let over = |came: &Came, until: u64, length: u64| came.pictures > 0 && until >= length;
    loop {
        let mut head = [0; HEAD];
        fill(link, &mut head, &mut look).map_err(|why| why.unwrap_or_else(crashed))?;
        let said = held.read(&head).ok_or_else(crashed)?;
        let mut follows = vec![0; said.follows()];
        fill(link, &mut follows, &mut look).map_err(|why| why.unwrap_or_else(crashed))?;
        match said {
            Said::Want { at, need, most } => {
                let rest = film.get(at as usize..).unwrap_or_default();
                let some = match rest.len() >= need as usize {
                    true => &rest[..rest.len().min(most as usize)],
                    false => &[],
                };
                let len = some.len() as u32;
                link.write_all(&Order::Bytes { at, len }.to_bytes())
                    .and_then(|()| link.write_all(some))
                    .map_err(failed)?;
            }
            Said::About { length: all, .. } => length = all,
            Said::Frame { until, .. } => {
                came.pictures += 1;
                came.good &= is_ours(&follows);
                if over(&came, until, length) {
                    return Ok(came);
                }
            }
            Said::Heard { .. } => {
                let sounds = follows.as_chunks::<2>().0.iter();
                let loud = sounds.filter(|two| i16::from_ne_bytes(**two).unsigned_abs() > 100);
                if loud.count() > 0 {
                    came.sound += follows.len() / SOUND_FRAME;
                }
            }
            Said::Not(why) => return Err(why.refusal()),
            Said::Still(_) => return Err(crashed()),
        }
    }
}

/// What the process ends with: nothing, if every film this Mac can decode at
/// all comes out as it is from a process that is shut in.
///
/// What a Mac can decode is its own affair (one in a virtual machine may
/// have no way to decode a film, or wait for one that never comes): it is
/// what this very process, which is not shut in, makes of the app's own
/// films, and no others, that those that are shut in are held to. And on a
/// macOS the rules were not tried on, where a film may need something they
/// refuse, that is said and is no reason to refuse the build: there it is
/// opened in another player, and never decoded by a process that is not shut
/// in. But a GIF is decoded so on any, or it is this build that is wrong.
pub(super) fn check() -> i32 {
    let mut failed = false;
    let films = [
        ("h264", Kind::Movie, 0),
        ("hevc", Kind::Movie, 1),
        ("gif", Kind::Gif, 0),
    ];
    for (name, kind, n) in films {
        let film = kind.samples()[n];
        let shut_in = plays(film);
        // (In a thread that is not waited for for ever.)
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tell.send(made_of(film).unwrap_or(0));
        });
        let open = told.recv_timeout(WITHIN).unwrap_or(0);
        let has_sound = open & 2 != 0;
        let said = match &shut_in {
            Ok(came) if came.good && (came.sound > 0 || !has_sound) => {
                let by = match came.rules {
                    Rules::Close => "shut in",
                    Rules::Wide => "shut in by the wider rules",
                };
                let sound = if came.sound > 0 { " and heard" } else { "" };
                format!("played{sound}, {by}")
            }
            Ok(came) if came.good => "played, but NOT HEARD shut in".to_owned(),
            Ok(_) => "NOT AS IT IS, shut in".to_owned(),
            Err(why) => format!("not played shut in ({})", why.words(None)),
        };
        let as_good = match &shut_in {
            Ok(came) => (came.good || open & 1 == 0) && (came.sound > 0 || !has_sound),
            Err(_) => open == 0,
        };
        let is_gif = kind == Kind::Gif;
        failed |= (!as_good && (is_gif || tried_here())) || (is_gif && open == 0);
        let here = match open {
            0 => "; nor by a process that is not",
            _ if as_good => "",
            _ => ": BUT IT IS BY A PROCESS THAT IS NOT",
        };
        println!("{name:<5} {said}{here}");
    }
    if failed {
        println!("THERE IS SOMETHING WRONG with how films are decoded shut in");
    }
    i32::from(failed)
}
