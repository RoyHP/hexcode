//! What the screen says and does, and the tune itself, looked at in numbers.

use std::time::Duration;

use sha2::{Digest, Sha256};

use super::{music::FILE, offscreen::Offscreen, xm::Player, *};
use crate::gpu;

/// The tune goes out as its authors made it, whatever else changes.
#[test]
fn the_tune_is_byte_for_byte_its_authors() {
    assert_eq!(FILE.len(), 35_045);
    let sum: String = Sha256::digest(FILE)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(
        sum,
        "170c1a4f945c2730980da5b373177b857e0826313cd60fc16a11c8f62fd1d33e"
    );
}

const RATE: u32 = music::RATE;

/// None where there is no GPU to draw with.
fn gpu() -> Option<Gpu> {
    let gpu = Gpu::new(&gpu::instance(), None);
    gpu.inspect_err(|e| eprintln!("skipped: no GPU here ({e:#})"))
        .ok()
}

fn rendered(seconds: usize) -> (Vec<[f32; 2]>, Vec<Tick>) {
    let module = Module::read(FILE).expect("the tune is read");
    let mut player = Player::new(module.into(), RATE);
    let mut out = vec![[0.0; 2]; seconds * RATE as usize];
    let mut ticks = Vec::new();
    player.play(&mut out, |tick| ticks.push(tick));
    (out, ticks)
}

/// How much there is of a tone in some sound.
fn much_of(tone: f64, sound: &[[f32; 2]]) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    let long = sound.len() as f64;
    for (n, frame) in sound.iter().enumerate() {
        let n = n as f64;
        // (Let in and out gently, so that a tone near by is not taken for it.)
        let part = 0.5 - 0.5 * (std::f64::consts::TAU * n / long).cos();
        let angle = std::f64::consts::TAU * tone * n / f64::from(RATE);
        let level = f64::from(frame[0] + frame[1]) * part;
        re += level * angle.cos();
        im += level * angle.sin();
    }
    re.hypot(im) / long
}

#[test]
fn the_tune_is_heard_as_its_patterns_say() {
    let (out, ticks) = rendered(130);
    // It lasts as many rows of 6 ticks at 128 to the minute as there are, and
    // begins again after that. (There are 17 patterns of 64; in the last of them
    // is no note, and the one before ends early: most of that is left out.)
    let module = Module::read(FILE).unwrap();
    let rows = module.rows();
    assert!((15 * 64..16 * 64).contains(&rows), "{rows}");
    let long = rows as f64 * 6.0 * 2.5 / 128.0;
    let again = ticks.iter().find(|tick| tick.row == rows).unwrap();
    let at = again.frame as f64 / f64::from(RATE);
    assert!((at - long).abs() < 0.001, "{at} for {long}");
    let quiet = &out[again.frame as usize - RATE as usize..again.frame as usize];
    assert!(quiet.iter().flatten().all(|part| part.abs() < 0.001));

    // Of the notes that are held for a while, in many places of it: the tone
    // the pattern says is there, and those a semitone beside it are less.
    let (mut looked, mut right) = (0, 0);
    for row in 0..module.rows() - 24 {
        for (channel, cell) in module.row(row).iter().enumerate() {
            let next = module.row(row + 1)[channel];
            let holds = cell.strikes() && cell.instrument > 0 && module.holds(cell.instrument);
            if !holds || next != xm::Cell::default() || row % 2 != 0 {
                continue;
            }
            let its = |of: &&Tick| of.row == row || of.row == row + 1;
            let its: Vec<&Tick> = ticks.iter().filter(its).collect();
            let pitch = its[0].channels[channel].pitch;
            let same = |tick: &&Tick| tick.channels[channel].pitch == pitch;
            if !its.iter().all(same) {
                continue;
            }
            assert_eq!(pitch, f32::from(cell.note - 1), "{row} {channel}");
            let from = its[0].frame as usize;
            let some = &out[from..from + 11 * 937];
            // (Loops of 32 points; one is of 128 and one of 64.)
            let points = module.length(cell.instrument) as f64;
            let tone = |by: f64| {
                let up = f64::from(pitch) + by - 48.0;
                8363.0 / points * (up / 12.0).exp2()
            };
            looked += 1;
            let there = much_of(tone(0.0), some);
            let beside = much_of(tone(1.0), some).max(much_of(tone(-1.0), some));
            right += u32::from(there > beside);
        }
    }
    println!("{right} of {looked} notes are where they should be");
    // (Another channel may well play the note beside one.)
    assert!(
        looked > 40 && right * 10 >= looked * 9,
        "{right} of {looked}"
    );
}

#[test]
fn the_tune_is_never_too_loud_and_has_no_clicks() {
    let tune = Tune::new().unwrap();
    tune.turn(true);
    let mut out = vec![0i16; 135 * RATE as usize * 2];
    let now = Instant::now();
    for some in out.chunks_mut(3840) {
        tune.fill(some, now);
    }
    let most = out.iter().map(|n| n.unsigned_abs()).max().unwrap();
    let squares: f64 = out.iter().map(|n| f64::from(*n) * f64::from(*n)).sum();
    let mean = (squares / out.len() as f64).sqrt() / 32767.0;
    let still: f64 = out.iter().map(|n| f64::from(*n)).sum::<f64>() / out.len() as f64;
    println!(
        "most {:.1} dB, mean {:.1} dB, off the middle by {:.5}",
        20.0 * (f64::from(most) / 32767.0).log10(),
        20.0 * mean.log10(),
        still / 32767.0
    );
    assert!(most < 26_000, "{most}");
    assert!((-23.0..-17.0).contains(&(20.0 * mean.log10())), "{mean}");
    // (Its waves are not even about the middle: that much is theirs.)
    assert!(still.abs() / 32767.0 < 0.012, "{still}");
    // It comes from nothing, and goes to nothing, over a moment.
    assert!(out[..200].iter().all(|n| n.abs() < 200));
    tune.turn(false);
    let mut last = vec![0i16; RATE as usize * 2];
    tune.fill(&mut last, now);
    let gone = last.len() * 2 / 5;
    assert!(last[..gone / 2].iter().any(|n| *n != 0));
    assert!(last[gone + 8..].iter().all(|n| *n == 0));
    let silent = tune.heard(now);
    tune.fill(&mut last, now);
    assert!(tune.heard(now).is_none() && silent.is_some());
}

#[test]
fn what_is_heard_now_is_what_the_speaker_has_got_to() {
    let tune = Tune::new().unwrap();
    let began = Instant::now();
    assert!(tune.heard(began).is_none());
    tune.turn(true);
    let ms = Duration::from_millis;
    // As the speaker asks: a buffer of 40 ms, heard 80 ms later.
    let mut some = vec![0i16; 1920 * 2];
    for n in 0..25 {
        tune.fill(&mut some, began + ms(80 + 40 * n));
    }
    // A row is 117.1875 ms: half a second after it began to be heard, and not
    // after it was asked for.
    let now = tune.heard(began + ms(580)).unwrap();
    assert!((now.row - 500.0 / 117.1875).abs() < 0.01, "{}", now.row);
    // The ticks since are each said once.
    assert_eq!(now.ticks.len(), 26);
    let now = tune.heard(began + ms(620)).unwrap();
    assert_eq!(now.ticks.len(), 2);
    // Before any of it is heard there is nothing.
    let tune = Tune::new().unwrap();
    tune.turn(true);
    tune.fill(&mut some, began + ms(80));
    assert!(tune.heard(began).is_none());
}

#[test]
fn all_that_is_written_has_its_letters_and_fits() {
    for words in [
        VERSION,
        OWNER,
        CREDIT,
        WORDS,
        "Music on (M)",
        "Music off (M)",
    ] {
        for letter in words.chars() {
            let there = letters::pixels(&letter.to_string());
            assert!(letter == ' ' || !there.is_empty(), "{letter}");
        }
    }
    for words in [VERSION, OWNER, CREDIT] {
        assert!(letters::wide(words) < SIZE.0 as usize - 8, "{words}");
    }
    // Standing still, all the words have room.
    let lines = letters::lines(WORDS, SIZE.0 as usize - 16);
    assert!(
        142 + lines.len() * (letters::LINE - 1) <= SIZE.1 as usize,
        "{}",
        lines.len()
    );
    assert!(crate::links::valid_target(PAGE));
}

/// How light each 16 by 16 points of a picture are, 42 by 28 of them: relative
/// luminance, as the rules on flashes count it.
fn cells(about: &Offscreen, gpu: &Gpu) -> Vec<f32> {
    static LINEAR: std::sync::LazyLock<[f32; 256]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|c| match c as f32 / 255.0 {
            c if c <= 0.03928 => c / 12.92,
            c => ((c + 0.055) / 1.055).powf(2.4),
        })
    });
    let line = &*LINEAR;
    let (w, _, rgba) = about.pixels(gpu).unwrap();
    let mut cells = vec![0.0f32; WIDE * HIGH];
    for (n, [r, g, b, _]) in rgba.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (n % w as usize, n / w as usize);
        cells[y / 8 * WIDE + x / 8] += 0.2126 * line[usize::from(*r)]
            + 0.7152 * line[usize::from(*g)]
            + 0.0722 * line[usize::from(*b)];
    }
    cells.iter().map(|all| all / 64.0).collect()
}

const WIDE: usize = 42;
const HIGH: usize = 28;

/// The pictures in which something turned from darker to lighter by a tenth or
/// more, or back.
fn turns(light: impl Iterator<Item = f32>) -> Vec<usize> {
    let (mut low, mut high, mut up) = (f32::MAX, f32::MIN, None);
    let mut turns = Vec::new();
    for (n, now) in light.enumerate() {
        (low, high) = (low.min(now), high.max(now));
        if now - low >= 0.1 && up != Some(true) {
            (up, low, high) = (Some(true), now, now);
            turns.push(n);
        } else if high - now >= 0.1 && up != Some(false) {
            (up, low, high) = (Some(false), now, now);
            turns.push(n);
        }
        match up {
            Some(true) => low = high,
            Some(false) => high = low,
            None => {}
        }
    }
    turns
}

/// Of every second of a film, `second` pictures of it, and every field of 10
/// degrees in it (341 by 256 points), the most cells that flash more than three
/// times: how many, and the picture that second begins with. WCAG 2.3.1 allows a
/// quarter of the field, which is 85 of them.
fn flicker(film: &[Vec<f32>], second: usize) -> (usize, usize) {
    let mut fast = vec![vec![false; WIDE * HIGH]; film.len()];
    for cell in 0..WIDE * HIGH {
        let turns = turns(film.iter().map(|picture| picture[cell]));
        // (Three flashes are three times lighter and darker again.)
        for seven in turns.windows(7).filter(|some| some[6] - some[0] < second) {
            for fast in &mut fast[seven[6].saturating_sub(second - 1)..=seven[0]] {
                fast[cell] = true;
            }
        }
    }
    let (across, down) = (22, 16);
    let mut most = (0, 0);
    for (from, fast) in fast.iter().enumerate() {
        let mut worst = 0;
        for y in 0..=HIGH - down {
            for x in 0..=WIDE - across {
                let row = |n: usize| fast[(y + n) * WIDE + x..][..across].iter();
                worst = worst.max((0..down).flat_map(row).filter(|fast| **fast).count());
            }
        }
        if worst > most.0 {
            most = (worst, from);
        }
    }
    most
}

/// The most of those there may be: well under what is allowed.
const FEW: usize = 60;

#[test]
fn flashes_are_counted_as_they_should_be() {
    let film = |every: usize| -> Vec<Vec<f32>> {
        let light = |n: usize| [0.1, 0.25][n / every % 2];
        (0..90).map(|n| vec![light(n); WIDE * HIGH]).collect()
    };
    // Five times a second it is every cell of the field, three times none.
    assert_eq!(flicker(&film(3), 30).0, 22 * 16);
    assert_eq!(flicker(&film(5), 30).0, 0);
}

/// Every picture of the whole tune, and on past where it begins again: as they
/// are drawn, before they are made as large as the window, which changes nothing.
#[test]
fn no_large_part_of_it_flickers_anywhere_in_the_tune() {
    let Some(gpu) = gpu() else { return };
    let mut about = Offscreen::new(&gpu, 0.5).unwrap();
    let rows = Module::read(FILE).unwrap().rows() as usize;
    let long = rows * 6 * 5 * 30 / 256 + 5 * 30;
    let film: Vec<Vec<f32>> = (0..long)
        .map(|_| {
            about.next(&gpu);
            cells(&about, &gpu)
        })
        .collect();
    let (most, at) = flicker(&film, 30);
    println!("at the most {most} cells, at {:.1} s", at as f32 / 30.0);
    assert!(most <= FEW, "{most} at {at}");
    // In Low Power Mode every other of them is drawn.
    let half: Vec<Vec<f32>> = film.into_iter().step_by(2).collect();
    let (most, at) = flicker(&half, 15);
    println!("and with half as many {most}, at {:.1} s", at as f32 / 15.0);
    assert!(most <= FEW, "{most} at {at}");
}

/// Nor with M pressed again and again, where there is most in the tune.
#[test]
fn it_does_not_flicker_when_the_tune_is_turned_off_and_on() {
    let Some(gpu) = gpu() else { return };
    for every in [3, 8, 20] {
        let mut about = Some(Offscreen::new(&gpu, 0.5).unwrap());
        Offscreen::step(&mut about, &gpu, "on:51").unwrap();
        let film: Vec<Vec<f32>> = (0..10 * 30)
            .map(|n| {
                if n % every == 0 {
                    Offscreen::step(&mut about, &gpu, "quiet").unwrap();
                }
                let about = about.as_mut().unwrap();
                about.next(&gpu);
                cells(about, &gpu)
            })
            .collect();
        let (most, _) = flicker(&film, 30);
        println!("M every {every} pictures: {most}");
        assert!(most <= FEW, "{most}, every {every}");
    }
}

#[test]
fn a_still_picture_is_the_same_whenever_it_is_looked_at() {
    let Some(gpu) = gpu() else { return };
    let mut about = Offscreen::new(&gpu, 1.0).unwrap();
    let mut still = None;
    Offscreen::step(&mut still, &gpu, "open:1").unwrap();
    Offscreen::step(&mut still, &gpu, "still").unwrap();
    let still = still.as_mut().unwrap();
    let first = still.pixels(&gpu).unwrap().2;
    for _ in 0..40 {
        still.next(&gpu);
        about.next(&gpu);
    }
    assert!(still.pixels(&gpu).unwrap().2 == first);
    let moving = about.pixels(&gpu).unwrap().2;
    about.next(&gpu);
    assert!(about.pixels(&gpu).unwrap().2 != moving);
}

/// What a picture costs: `cargo test measures_the_about_screen -- --ignored
/// --nocapture`.
#[test]
#[ignore = "a measurement"]
fn measures_the_about_screen() {
    let Some(gpu) = gpu() else { return };
    let mut about = Some(Offscreen::new(&gpu, 2.0).unwrap());
    // (With no tune: that is measured by itself.)
    Offscreen::step(&mut about, &gpu, "quiet").unwrap();
    let about = about.as_mut().unwrap();
    let wait = || {
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap()
    };
    for _ in 0..60 {
        about.next(&gpu);
    }
    wait();
    let (began, many) = (Instant::now(), 3000);
    for _ in 0..many {
        about.next(&gpu);
    }
    wait();
    let each = began.elapsed().as_secs_f64() * 1000.0 / f64::from(many);
    println!("a picture: {each:.3} ms, {:.2} % of the time", each * 3.0);
    let tune = Tune::new().unwrap();
    tune.turn(true);
    let (mut some, began) = (vec![0i16; 3840], Instant::now());
    for _ in 0..25 * 60 {
        tune.fill(&mut some, began);
    }
    let share = began.elapsed().as_secs_f64() / 60.0 * 100.0;
    println!("the tune alone: {share:.2} % of one core");
}

/// A dictation would hear it: it is gone at once.
#[test]
fn it_makes_way_at_once_and_goes_slowly_otherwise() {
    let now = Instant::now();
    let frames = |ms: usize| ms * RATE as usize / 1000 * 2;
    for (quick, gone, still) in [(true, 31, 10), (false, 401, 300)] {
        let mut music = music::Music::new(Tune::new().unwrap(), None);
        assert_eq!(music.tend(true, false, now), None);
        let mut some = vec![0i16; frames(3000)];
        music.tune.fill(&mut some, now);
        let rests = music.tend(false, quick, now).unwrap();
        assert!(rests - now >= Duration::from_millis(gone as u64 - 1));
        music.tune.fill(&mut some, now);
        assert!(some[frames(still)..frames(gone)].iter().any(|n| *n != 0));
        assert!(some[frames(gone)..].iter().all(|n| *n == 0));
    }
    // One that is going slowly is hurried on.
    let mut music = music::Music::new(Tune::new().unwrap(), None);
    music.tend(true, false, now);
    let mut some = vec![0i16; frames(1000)];
    music.tune.fill(&mut some, now);
    let slowly = music.tend(false, false, now).unwrap();
    assert!(music.tend(false, true, now).unwrap() < slowly);
    music.tune.fill(&mut some, now);
    assert!(some[frames(31)..].iter().all(|n| *n == 0));
}
