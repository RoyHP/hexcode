//! The player held to numbers, on modules of a few rows made here. (Nothing is
//! heard: what comes out is looked at.)

use super::*;

const RATE: u32 = 48_000;
const C4: u8 = 49;

/// An instrument with one sample.
#[derive(Clone)]
struct Sound {
    points: Vec<i8>,
    back: Option<(u32, u32)>,
    volume: u8,
    fine: i8,
    relative: i8,
    /// Its points, where it waits, and where it goes round.
    volumes: Vec<(u16, u16)>,
    waits: Option<u8>,
    round: Option<(u8, u8)>,
    fade: u16,
}

/// A wave of 32 points, half up and half down, looped.
fn square() -> Sound {
    Sound {
        points: (0..32).map(|n| if n < 16 { 64 } else { -64 }).collect(),
        back: Some((0, 32)),
        volume: 64,
        fine: 0,
        relative: 0,
        volumes: Vec::new(),
        waits: None,
        round: None,
        fade: 0,
    }
}

impl Sound {
    fn bytes(&self) -> Vec<u8> {
        let mut head = vec![0u8; 263];
        head[..4].copy_from_slice(&263u32.to_le_bytes());
        head[27] = 1;
        head[29] = 40;
        for (n, (x, y)) in self.volumes.iter().enumerate() {
            head[129 + 4 * n..][..2].copy_from_slice(&x.to_le_bytes());
            head[131 + 4 * n..][..2].copy_from_slice(&y.to_le_bytes());
        }
        head[225] = self.volumes.len() as u8;
        head[227] = self.waits.unwrap_or(0);
        (head[228], head[229]) = self.round.unwrap_or((0, 0));
        head[233] = u8::from(!self.volumes.is_empty())
            | u8::from(self.waits.is_some()) << 1
            | u8::from(self.round.is_some()) << 2;
        head[239..241].copy_from_slice(&self.fade.to_le_bytes());
        let (from, long) = self.back.unwrap_or((0, 0));
        for word in [self.points.len() as u32, from, long] {
            head.extend(word.to_le_bytes());
        }
        let kind = u8::from(self.back.is_some());
        head.extend([
            self.volume,
            self.fine as u8,
            kind,
            128,
            self.relative as u8,
            0,
        ]);
        head.extend([0; 22]);
        let mut last = 0i8;
        head.extend(self.points.iter().map(|point| {
            let by = point.wrapping_sub(last);
            last = *point;
            by as u8
        }));
        head
    }
}

/// A module of one pattern, `rows` of one channel each: note, instrument,
/// volume, effect and what goes with it.
fn made(speed: u16, tempo: u16, rows: &[[u8; 5]], sounds: &[Sound]) -> Vec<u8> {
    let mut out = b"Extended Module: ".to_vec();
    out.extend([b' '; 20]);
    out.push(0x1a);
    out.extend([b' '; 20]);
    out.extend(0x104u16.to_le_bytes());
    out.extend(276u32.to_le_bytes());
    for word in [1, 0, 1, 1, sounds.len() as u16, 1, speed, tempo] {
        out.extend(word.to_le_bytes());
    }
    out.extend([0; 256]);
    out.extend(9u32.to_le_bytes());
    out.push(0);
    out.extend((rows.len() as u16).to_le_bytes());
    let mut packed = Vec::new();
    for row in rows {
        // (By turns as it is and with what is nothing left out.)
        if row[0] > 0 && packed.len() % 2 == 0 {
            packed.extend(row);
        } else {
            let there = (0..5).filter(|n| row[*n] > 0);
            packed.push(there.clone().fold(0x80, |all, n| all | 1 << n));
            packed.extend(there.map(|n| row[n]));
        }
    }
    out.extend((packed.len() as u16).to_le_bytes());
    out.extend(packed);
    out.extend(sounds.iter().flat_map(Sound::bytes));
    out
}

fn play(bytes: &[u8], frames: usize) -> (Vec<[f32; 2]>, Vec<Tick>) {
    let mut player = Player::new(Arc::new(Module::read(bytes).unwrap()), RATE);
    let (mut out, mut ticks) = (vec![[0.0; 2]; frames], Vec::new());
    // (By pieces of no even size: where one ends is nothing to it.)
    for some in out.chunks_mut(777) {
        player.play(some, |tick| ticks.push(tick));
    }
    (out, ticks)
}

/// How often a second it goes from below to above.
fn often(out: &[[f32; 2]]) -> f32 {
    let ups: Vec<usize> = (1..out.len())
        .filter(|n| out[n - 1][0] < 0.0 && out[*n][0] >= 0.0)
        .collect();
    let (first, last) = (ups[0], ups[ups.len() - 1]);
    (ups.len() - 1) as f32 * RATE as f32 / (last - first) as f32
}

fn pitches(ticks: &[Tick]) -> Vec<f32> {
    ticks.iter().map(|tick| tick.channels[0].pitch).collect()
}

fn levels(ticks: &[Tick]) -> Vec<f32> {
    ticks.iter().map(|tick| tick.channels[0].level).collect()
}

#[test]
fn a_note_is_as_high_as_it_should_be() {
    // C-4 is 8363 points a second, by twelfths of an octave from there.
    for (note, relative, fine, semitones) in [
        (C4, 0, 0, 0.0),
        (C4 + 9, 0, 0, 9.0),
        (C4 - 12, 0, 0, -12.0),
        (C4, 7, 0, 7.0),
        (C4, 0, 64, 0.5),
        (C4, -12, -128, -13.0),
    ] {
        let sound = Sound {
            relative,
            fine,
            ..square()
        };
        let module = made(6, 125, &[[note, 1, 0, 0, 0]; 1], &[sound]);
        // (One row is 5760 frames; it is struck again with each.)
        let long = made(31, 32, &[[note, 1, 0, 0, 0]], &[]);
        assert!(Module::read(&long).is_some());
        let (out, _) = play(&module, 5700);
        let want = 8363.0 / 32.0 * (semitones / 12.0f32).exp2();
        let heard = often(&out);
        assert!((heard / want - 1.0).abs() < 0.004, "{heard} for {want}");
    }
}

#[test]
fn speed_and_tempo_are_kept_to_the_frame() {
    let rows = [
        [C4, 1, 0, 0, 0],
        [0, 0, 0, 0xf, 3],
        [0, 0, 0, 0xf, 150],
        [0; 5],
    ];
    let (_, ticks) = play(&made(6, 125, &rows, &[square()]), 20_000);
    let of = |row: u64| -> Vec<u64> {
        let its = ticks.iter().filter(|tick| tick.row == row);
        its.map(|tick| tick.frame).collect()
    };
    // 125 is 50 ticks a second.
    assert_eq!(of(0), [0, 960, 1920, 2880, 3840, 4800]);
    assert_eq!(of(1), [5760, 6720, 7680]);
    // 150 is 60 a second.
    assert_eq!(of(2), [8640, 9440, 10240]);
    // It begins again after the last, with everything as it was at first.
    assert_eq!(of(3)[0], 11040);
    assert_eq!(of(4), [13440, 14400, 15360, 16320, 17280, 18240]);
    // Where a tick is not a whole number of frames, none is lost.
    let (_, ticks) = play(&made(6, 128, &[[0; 5]; 4], &[square()]), 96_000);
    assert_eq!(ticks[64].frame, 60_000);
}

#[test]
fn an_arpeggio_has_the_order_fasttracker_plays_it_in() {
    let rows = [[C4, 1, 0, 0, 0x47], [0; 5]];
    let (_, ticks) = play(&made(6, 125, &rows, &[square()]), 11_000);
    let base = f32::from(C4 - 1);
    let up = |by: f32| base + by;
    // The three from the last: of six, the second is the last of them.
    assert_eq!(
        pitches(&ticks)[..7],
        [
            up(0.0),
            up(7.0),
            up(4.0),
            up(0.0),
            up(7.0),
            up(4.0),
            up(0.0)
        ]
    );
    let (_, ticks) = play(&made(4, 125, &rows, &[square()]), 3800);
    assert_eq!(pitches(&ticks), [up(0.0), up(0.0), up(7.0), up(4.0)]);
}

#[test]
fn notes_slide_and_swing_and_come_to_rest() {
    let base = f32::from(C4 - 1);
    // Down by 16 sixty-fourths of a semitone four times over, each tick but
    // the first; and with nothing said, as before.
    let rows = [[C4, 1, 0, 2, 16], [0, 0, 0, 2, 0]];
    let (_, ticks) = play(&made(3, 125, &rows, &[square()]), 5700);
    let down = [0.0, 1.0, 2.0, 2.0, 3.0, 4.0].map(|by| base - by);
    assert_eq!(pitches(&ticks), down);
    // To another note, without striking it, and no further.
    let rows = [[C4, 1, 0, 0, 0], [C4 + 2, 0, 0, 3, 16], [0, 0, 0, 3, 0]];
    let (_, ticks) = play(&made(3, 125, &rows, &[square()]), 8600);
    let to = [0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 2.0, 2.0, 2.0].map(|by| base + by);
    assert_eq!(pitches(&ticks), to);
    // About a note and back to it.
    let rows = [[C4, 1, 0, 4, 0x88], [0; 5]];
    let (_, ticks) = play(&made(6, 125, &rows, &[square()]), 6700);
    let swung = pitches(&ticks);
    // (The first is a half that goes down, and begins at nothing.)
    assert_eq!((swung[0], swung[1], swung[6]), (base, base, base));
    let most = swung
        .iter()
        .fold(0.0f32, |most, p| most.max((p - base).abs()));
    // 255 at the most, times 8, over 32: 63 of 64 of a semitone.
    assert!((0.9..1.0).contains(&most), "{most}");
}

#[test]
fn the_volume_column_sets_and_slides() {
    let rows = [
        [C4, 1, 0x30, 0, 0],
        [0, 0, 0x64, 0, 0],
        [0, 0, 0x82, 0, 0],
        [0, 0, 0x50, 0, 0],
        [0, 0, 0x10, 0, 0],
    ];
    let (_, ticks) = play(&made(3, 125, &rows, &[square()]), 14_300);
    let of = |volume: f32| volume / 64.0;
    let want = [32, 32, 32, 32, 28, 24, 22, 22, 22, 64, 64, 64, 0, 0, 0];
    for (level, want) in levels(&ticks).iter().zip(want) {
        assert!((level - of(want as f32)).abs() < 1e-4, "{level} for {want}");
    }
}

#[test]
fn an_envelope_waits_for_the_key_and_goes_round() {
    let sound = Sound {
        volumes: vec![(0, 64), (2, 32), (6, 16)],
        waits: Some(0),
        round: Some((1, 2)),
        ..square()
    };
    let rows = [[C4, 1, 0, 0, 0], [KEY_OFF, 0, 0, 0, 0], [0; 5], [0; 5]];
    let (_, ticks) = play(&made(4, 125, &rows, std::slice::from_ref(&sound)), 15_300);
    let heights = levels(&ticks)
        .into_iter()
        .map(|l| (l * 64.0).round() as i32);
    // Held it waits at 64. Let go it is at 32 in two ticks, at 16 in four
    // more, and there goes back to where it was 32, again and again.
    let want = [
        64, 64, 64, 64, 64, 48, 32, 28, 24, 20, 32, 28, 24, 20, 32, 28,
    ];
    assert_eq!(heights.collect::<Vec<_>>(), want);
    // And with a fade-out it is gone in that many ticks.
    let sound = Sound {
        volumes: vec![(0, 64), (100, 64)],
        fade: 8192,
        ..sound
    };
    let sound = Sound {
        waits: Some(0),
        round: None,
        ..sound
    };
    let (out, ticks) = play(&made(4, 125, &rows, &[sound]), 15_300);
    let heights = levels(&ticks)
        .into_iter()
        .map(|l| (l * 64.0).round() as i32);
    let want = [64, 64, 64, 64, 48, 32, 16, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(heights.collect::<Vec<_>>(), want);
    assert!(out[9000..].iter().all(|frame| *frame == [0.0; 2]));
    // With no envelope at all, letting go is silence.
    let (_, ticks) = play(&made(4, 125, &rows, &[square()]), 5000);
    assert_eq!(levels(&ticks)[3..5], [1.0, 0.0]);
}

#[test]
fn a_sample_goes_round_without_a_gap_or_ends() {
    // A tone at exactly one point a frame: what comes out is the sample.
    let points: Vec<i8> = (0..48).map(|n| n * 2 - 40).collect();
    let steps = f64::from(RATE) / 8363.0;
    let near = (steps.log2() * 12.0 * 16.0).round() as i32;
    let (relative, fine) = ((near / 16) as i8, (near % 16 * 8) as i8);
    let looped = Sound {
        points: points.clone(),
        back: Some((16, 32)),
        relative,
        fine,
        ..square()
    };
    let (out, _) = play(&made(31, 32, &[[C4, 1, 0, 0, 0]], &[looped]), 40_000);
    // From where it is as loud as it gets, it is the same again every 32
    // points; and its steps are no larger than the sample's own.
    let step = points_a_second(period(48 * 16 + near)) / f64::from(RATE);
    let at = |n: f64| out[(n / step) as usize][0];
    let side = 0.5f32.sqrt() / 128.0;
    for n in 1000..1200 {
        let point = points[16 + (n - 16) % 32];
        let heard = at(n as f64 + 0.5) / side;
        let about = (heard - f32::from(point)).abs();
        assert!(about < 34.0, "{n}: {heard} for {point}");
    }
    let most = |out: &[[f32; 2]]| {
        let by = out.windows(2).map(|two| (two[1][0] - two[0][0]).abs());
        by.fold(0.0f32, f32::max)
    };
    assert!(most(&out[1000..]) <= 62.5 * side);
    // Not looped, it is over after its last point.
    let once = Sound {
        points,
        back: None,
        relative,
        fine,
        ..square()
    };
    let (out, _) = play(&made(31, 32, &[[C4, 1, 0, 0, 0]], &[once]), 2000);
    assert!(out[40] != [0.0; 2] && out[60..].iter().all(|frame| *frame == [0.0; 2]));
}

#[test]
fn a_wave_faster_than_can_be_heard_is_nothing_and_not_a_false_tone() {
    // Far more than a point a frame: what comes out is their mean.
    let high = Sound {
        relative: 60,
        ..square()
    };
    let (out, _) = play(&made(31, 32, &[[C4 + 12, 1, 0, 0, 0]], &[high]), 9000);
    let mean = out[1000..].iter().map(|frame| frame[0]).sum::<f32>() / 8000.0;
    assert!(mean.abs() < 0.01, "{mean}");
}

#[test]
fn no_file_however_damaged_does_harm() {
    let round = Sound {
        volumes: vec![(0, 64), (2, 32), (6, 16)],
        waits: Some(0),
        round: Some((1, 2)),
        fade: 100,
        ..square()
    };
    let rows = [
        [C4, 1, 0x30, 0, 0x47],
        [C4, 2, 0x64, 3, 9],
        [KEY_OFF, 0, 0x82, 4, 0xa1],
        [90, 1, 0, 2, 0xff],
        [1, 2, 0, 1, 0xff],
    ];
    let small = made(3, 125, &rows, &[round, square()]);
    let try_it = |bytes: &[u8]| {
        let Some(module) = Module::read(bytes) else {
            return false;
        };
        let mut player = Player::new(Arc::new(module), RATE);
        let mut out = [[0.0; 2]; 4000];
        player.play(&mut out, |_| {});
        assert!(out.iter().flatten().all(|part| part.is_finite()));
        true
    };
    assert!(try_it(&small));
    // Cut short anywhere.
    for end in 0..small.len() {
        assert!(!try_it(&small[..end]), "{end}");
    }
    // Any byte of it another, and several at once.
    let mut chance = 1u64;
    let mut next = |most: usize| {
        chance = chance
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (chance >> 33) as usize % most
    };
    let mut read = 0;
    for at in 0..small.len() {
        for to in [0, 1, 0x7f, 0x80, 0xff] {
            let mut bytes = small.clone();
            bytes[at] = to;
            read += u32::from(try_it(&bytes));
        }
    }
    for _ in 0..3000 {
        let mut bytes = small.clone();
        for _ in 0..1 + next(6) {
            let at = next(bytes.len());
            bytes[at] = next(256) as u8;
        }
        read += u32::from(try_it(&bytes));
    }
    // (Most of them can be read, and were played.)
    assert!(read > 3000, "{read}");
}

/// A note may be struck on an instrument that was named in a row before it, and
/// goes on in that one's envelope from where the last one's was: which may have
/// had more points.
#[test]
fn an_envelope_with_fewer_points_than_the_last_is_not_gone_past() {
    let long = Sound {
        volumes: (0..12).map(|n| (n, 64)).collect(),
        ..square()
    };
    let short = Sound {
        volumes: vec![(0, 64), (100, 64)],
        ..square()
    };
    let rows = [
        [C4, 1, 0, 0, 0],
        [0, 2, 0, 0, 0],
        [0; 5],
        [0; 5],
        [C4, 0, 0, 0, 0],
        [KEY_OFF, 0, 0, 0, 0],
    ];
    play(&made(6, 125, &rows, &[long.clone(), short.clone()]), 40_000);
    // And whatever is struck on whichever of three, in whatever order.
    let sounds = [long, short, square()];
    let mut chance = 7u64;
    let mut next = |most: u64| {
        chance = chance
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        ((chance >> 33) % most) as u8
    };
    for _ in 0..300 {
        let rows: Vec<[u8; 5]> = (0..24)
            .map(|_| {
                let note = [0, KEY_OFF, 1 + next(96), C4][usize::from(next(4))];
                [note, next(6), next(255), next(16), next(255)]
            })
            .collect();
        let (out, _) = play(&made(3, 250, &rows, &sounds), 24_000);
        assert!(out.iter().flatten().all(|part| part.is_finite()));
    }
}
