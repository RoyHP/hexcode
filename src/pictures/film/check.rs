//! `hexcode decode-film check`: play the app's own films in a process
//! apart, shut in, as any film is, and say what came of it on this Mac.
//!
//! By itself it has only the GIF played, and the index read of the others.
//! With `all` those are decoded too, by whatever this Mac decodes films with:
//! that is for the machine that builds a release.

use std::{
    io::Write,
    sync::Arc,
    time::{Duration, Instant},
};

use super::{
    Kind, Refusal, Source,
    child::{is_ours, made_of},
    start::{fill, start},
    still::signed,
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
    #[cfg(test)]
    super::tests::may_be_handed(film);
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
    let mut held = Held::new(Work::Play, Kind::of(film), size, room);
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
            Said::AtIt(_) => {}
            Said::Not(why) => return Err(why.refusal()),
            Said::Still(_) => return Err(crashed()),
        }
    }
}

/// What this very process, which is not shut in, makes of one of the app's own
/// films (see `made_of`): in a thread that is not waited for for ever.
pub(super) fn made_here(film: &'static [u8], within: Duration) -> u8 {
    let (tell, told) = std::sync::mpsc::channel();
    #[cfg(test)]
    let real = super::tests::is_real();
    std::thread::spawn(move || {
        #[cfg(test)]
        super::tests::be_real(real);
        let _ = tell.send(made_of(film).unwrap_or(0));
    });
    told.recv_timeout(within).unwrap_or(0)
}

/// The app's own films, by what they are called here.
const FILMS: [(&str, Kind, usize); 3] = [
    ("h264", Kind::Movie, 0),
    ("hevc", Kind::Movie, 1),
    ("gif", Kind::Gif, 0),
];

/// Whether what came of one is as good as it has to be: `shut_in`, by a
/// process apart, and `open`, by this one, which is not shut in (see
/// `child::made_of`).
///
/// What a Mac can decode is its own affair (one in a virtual machine may
/// have no way to decode a film, or wait for one that never comes): it is
/// what this very process makes of the app's own films, and no others, that
/// those that are shut in are held to. And on a macOS the rules were not
/// tried on, where a film may need something they refuse, that is said and
/// is no reason to refuse the build: there it is opened in another player,
/// and never decoded by a process that is not shut in. But a GIF is decoded
/// so on any, or it is this build that is wrong; and so is H.264 on any
/// macOS the rules were tried on (`tried`), whatever else is not.
pub(super) fn is_good(name: &str, shut_in: Option<&Came>, open: u8, tried: bool) -> bool {
    let has_sound = open & 2 != 0;
    let as_good = match shut_in {
        Some(came) => (came.good || open & 1 == 0) && (came.sound > 0 || !has_sound),
        None => open == 0,
    };
    let comes_out = shut_in.is_some_and(|came| came.good);
    match name {
        "gif" => as_good && comes_out,
        "h264" if tried => as_good && comes_out,
        _ => as_good || !tried,
    }
}

/// What the process ends with: nothing, if every film that is to come out
/// does (see [`is_good`]), of all of them or only of those that no decoder
/// for films is asked for.
pub(super) fn check(all: bool) -> i32 {
    let mut failed = false;
    for (name, kind, n) in FILMS {
        let film = kind.samples()[n];
        if kind == Kind::Movie && !all {
            let source = Source::of_bytes(Arc::new(film.to_vec()), 0, String::new());
            let known = signed(&source, &|| true);
            failed |= known.is_err();
            println!(
                "{name:<5} {}",
                match known {
                    Ok(_) => "its index is read; not decoded (that is: check all)".to_owned(),
                    Err(why) => format!("ITS INDEX IS NOT READ ({})", why.words(None)),
                }
            );
            continue;
        }
        let shut_in = plays(film);
        let open = made_here(film, WITHIN);
        let said = match &shut_in {
            Ok(came) if came.good && (came.sound > 0 || open & 2 == 0) => {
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
        let good = is_good(name, shut_in.as_ref().ok(), open, tried_here());
        failed |= !good;
        let here = match open {
            0 => "; nor by a process that is not",
            _ if good && shut_in.is_ok() => "",
            _ => ": BUT IT IS BY A PROCESS THAT IS NOT",
        };
        let here = if shut_in.is_ok() && open == 0 {
            ""
        } else {
            here
        };
        println!("{name:<5} {said}{here}");
    }
    if failed {
        println!("THERE IS SOMETHING WRONG with how films are decoded shut in");
    }
    i32::from(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_that_nothing_decodes_is_good_only_where_that_can_be() {
        let came = |good, sound| Came {
            rules: Rules::Close,
            pictures: 20,
            good,
            sound,
        };
        let (all, silent, odd) = (came(true, 100), came(true, 0), came(false, 100));
        for (name, shut_in, open, tried, good) in [
            ("h264", Some(&all), 3, true, true),
            ("h264", Some(&all), 3, false, true),
            // Neither made anything of it: on a macOS it is known to come out
            // on, that is wrong.
            ("h264", None, 0, true, false),
            ("h264", None, 0, false, true),
            ("h264", Some(&odd), 0, true, false),
            ("hevc", None, 0, true, true),
            // Shut in it is worse than not.
            ("h264", Some(&silent), 3, true, false),
            ("h264", Some(&silent), 1, true, true),
            ("h264", None, 1, true, false),
            ("hevc", None, 1, true, false),
            ("hevc", None, 1, false, true),
            ("hevc", Some(&odd), 1, true, false),
            // A GIF comes out anywhere.
            ("gif", Some(&silent), 1, false, true),
            ("gif", None, 1, false, false),
            ("gif", None, 0, false, false),
        ] {
            let found = is_good(name, shut_in, open, tried);
            assert_eq!(found, good, "{name} {shut_in:?} {open} {tried}");
        }
    }

    #[test]
    fn unless_it_is_told_all_the_check_decodes_no_film_and_passes() {
        assert_eq!(check(false), 0);
    }
}
