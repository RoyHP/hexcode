//! The tune's player: FastTracker II's Extended Module (XM), as far as the
//! tune of the About screen goes, and exactly as FastTracker II plays that.
//!
//! What it knows: patterns, speed and tempo; linear periods; samples of 8
//! bits, played once or looped forward, one to an instrument; envelopes of
//! volume and of panning with their sustain and loop, and the fade-out; of
//! the volume column setting it and sliding it; and the effects 0 (arpeggio),
//! 1 and 2 (portamento), 3 (tone portamento), 4 (vibrato) and F (speed and
//! tempo). The tune has nothing else in it, and there is nothing else here: a
//! module of another kind (Amiga periods, 16 bits, samples looped there and
//! back) is refused, and an effect not in this list does nothing. A damaged
//! file is refused too, or plays as something else than was meant: it is all
//! plain arithmetic on what was read, and never goes past the end of it.
//!
//! How a sample is read between its points: not smoothed. These are waves of
//! 32 points, drawn as steps, and a line or a curve through them, right for a
//! recording, would take away the edge that is their sound. So a point lasts
//! until the next, and each number that comes out is the mean of what there
//! was in its time: steps as sharp as they can be, without the false tones
//! that taking just the nearest point would give.

use std::sync::Arc;

/// The most channels a module may have, as FastTracker II has it.
pub const CHANNELS: usize = 32;
/// The note that lets a key go.
const KEY_OFF: u8 = 97;
/// Sixteenths of a semitone there are periods for: ten octaves.
const STEPS: i32 = 10 * 12 * 16;
/// One point of a sample, as places in it are counted.
const ONE: u64 = 1 << 32;
/// How a vibrato swings, half of it.
const SWING: [u8; 32] = [
    0, 24, 49, 74, 97, 120, 141, 161, 180, 197, 212, 224, 235, 244, 250, 253, 255, 253, 250, 244,
    235, 224, 212, 197, 180, 161, 141, 120, 97, 74, 49, 24,
];
/// How long a note takes to be let go and another to begin, so that neither
/// clicks: the 200th part of a second.
const QUICK: f32 = 1.0 / 200.0;

/// What a channel is told in a row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub note: u8,
    pub instrument: u8,
    volume: u8,
    effect: u8,
    value: u8,
}

impl Cell {
    /// Whether a note is struck.
    pub fn strikes(&self) -> bool {
        (1..KEY_OFF).contains(&self.note)
    }
}

/// Points of time and height, and where it waits and goes round.
#[derive(Clone, Debug, Default)]
struct Envelope {
    points: Vec<(u16, u8)>,
    sustain: Option<usize>,
    round: Option<(usize, usize)>,
}

#[derive(Clone, Debug, Default)]
struct Instrument {
    points: Vec<i8>,
    /// Where it goes back to from its end, if it does.
    back: Option<usize>,
    volume: u8,
    panning: u8,
    fine: i8,
    relative: i8,
    volumes: Option<Envelope>,
    pannings: Option<Envelope>,
    fade: u16,
}

/// A module, as it was read.
pub struct Module {
    channels: usize,
    speed: u8,
    tempo: u8,
    /// The rows as they are played, from the first to the last: each its
    /// pattern's and its place there, in `cells`.
    rows: Vec<usize>,
    cells: Vec<Cell>,
    instruments: Vec<Instrument>,
}

/// What is left to be read.
struct Rest<'a>(&'a [u8]);

impl<'a> Rest<'a> {
    fn take(&mut self, many: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(many)?;
        self.0 = rest;
        Some(taken)
    }
}

fn two(bytes: &[u8], at: usize) -> Option<usize> {
    let two = bytes.get(at..at + 2)?;
    Some(usize::from(u16::from_le_bytes([two[0], two[1]])))
}

fn four(bytes: &[u8], at: usize) -> Option<usize> {
    Some(two(bytes, at)? | two(bytes, at + 2)? << 16)
}

/// How many rows of rest there are at the most before a tune begins again: some three
/// seconds.
const REST: usize = 24;

impl Module {
    /// Read a module. None if it is none, is cut short, or wants what is not
    /// here.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let mut rest = Rest(bytes);
        let start = rest.take(60)?;
        if !start.starts_with(b"Extended Module: ") || two(start, 58)? != 0x104 {
            return None;
        }
        // (Its length counts itself.)
        let head = rest.take(four(rest.0, 0)?)?;
        let word = |at: usize| two(head, 4 + 2 * at);
        let (positions, channels, patterns) = (word(0)?, word(2)?, word(3)?);
        let (instruments, linear) = (word(4)?, word(5)? & 1 == 1);
        let order = head.get(20..20 + positions)?;
        let fits = (1..=256).contains(&positions)
            && (1..=CHANNELS).contains(&channels)
            && patterns <= 256
            && instruments <= 128;
        if !fits || !linear {
            return None;
        }
        let (mut cells, mut begin) = (Vec::new(), Vec::new());
        for _ in 0..patterns {
            let first = cells.len() / channels;
            let rows = read_pattern(&mut rest, channels, &mut cells)?;
            begin.push(first..first + rows);
        }
        let mut rows = Vec::new();
        for pattern in order {
            rows.extend(begin.get(usize::from(*pattern))?.clone());
        }
        // (It begins again a moment after its last note, however many rows come after that:
        // nothing in them is heard.)
        let quiet = |row: &usize| {
            let cells = &cells[row * channels..(row + 1) * channels];
            cells.iter().all(|cell| (cell.note, cell.volume) == (0, 0))
        };
        let after = rows.iter().rev().take_while(|row| quiet(row)).count();
        if after < rows.len() {
            rows.truncate(rows.len() - after.saturating_sub(REST));
        }
        let instruments = (0..instruments)
            .map(|_| read_instrument(&mut rest))
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            channels,
            speed: word(6)?.clamp(1, 31) as u8,
            tempo: word(7)?.clamp(32, 255) as u8,
            rows,
            cells,
            instruments,
        })
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// How many rows there are from the first to the last.
    pub fn rows(&self) -> u64 {
        self.rows.len() as u64
    }

    /// The row that is played as the `row`th since the start. After the last
    /// comes the first again.
    pub fn row(&self, row: u64) -> &[Cell] {
        let row = self.rows[(row % self.rows()) as usize] * self.channels;
        &self.cells[row..row + self.channels]
    }

    /// Whether what an instrument plays goes on for as long as it is held:
    /// a tone. The others are the drums.
    pub fn holds(&self, instrument: u8) -> bool {
        self.instrument(instrument)
            .is_some_and(|i| i.back.is_some())
    }

    /// How many points there are in an instrument's sample.
    pub fn length(&self, instrument: u8) -> usize {
        self.instrument(instrument).map_or(0, |i| i.points.len())
    }

    fn instrument(&self, number: u8) -> Option<&Instrument> {
        self.instruments.get(usize::from(number).checked_sub(1)?)
    }
}

fn read_pattern(rest: &mut Rest, channels: usize, cells: &mut Vec<Cell>) -> Option<usize> {
    let head = rest.take(four(rest.0, 0)?)?;
    let (rows, packed) = (two(head, 5)?, two(head, 7)?);
    if !(1..=256).contains(&rows) {
        return None;
    }
    let mut packed = Rest(rest.take(packed)?);
    // (With nothing in it, it is empty rows.)
    let empty = packed.0.is_empty();
    for _ in 0..rows * channels {
        let mut cell = [0u8; 5];
        if !empty {
            let first = packed.take(1)?[0];
            let has = |n: usize| first & 0x80 == 0 || first >> n & 1 == 1;
            for (n, part) in cell.iter_mut().enumerate() {
                *part = match first & 0x80 == 0 && n == 0 {
                    true => first,
                    false if has(n) => packed.take(1)?[0],
                    false => 0,
                };
            }
        }
        let [note, instrument, volume, effect, value] = cell;
        cells.push(Cell {
            note,
            instrument,
            volume,
            effect,
            value,
        });
    }
    Some(rows)
}

/// One of an instrument's two envelopes: the first is of its volume.
fn read_envelope(head: &[u8], which: usize) -> Option<Envelope> {
    let (points, about) = (129 + 48 * which, 227 + 3 * which);
    let kind = *head.get(233 + which)?;
    let many = usize::from(*head.get(225 + which)?).min(12);
    if kind & 1 == 0 || many == 0 {
        return None;
    }
    let points = (0..many)
        .map(|n| {
            let (x, y) = (two(head, points + 4 * n)?, two(head, points + 4 * n + 2)?);
            Some((x as u16, y.min(64) as u8))
        })
        .collect::<Option<Vec<_>>>()?;
    let [sustain, from, to] = [0, 1, 2].map(|n| usize::from(head[about + n]));
    Some(Envelope {
        sustain: (kind & 2 != 0 && sustain < many).then_some(sustain),
        round: (kind & 4 != 0 && from <= to && to < many).then_some((from, to)),
        points,
    })
}

fn read_instrument(rest: &mut Rest) -> Option<Instrument> {
    let head = rest.take(four(rest.0, 0)?)?;
    let samples = two(head, 27)?;
    if samples == 0 {
        return Some(Instrument::default());
    }
    if samples > 1 || head.len() < 241 {
        return None;
    }
    let about = rest.take(four(head, 29)?)?;
    let (length, from, round) = (four(about, 0)?, four(about, 4)?, four(about, 8)?);
    let [volume, fine, kind, panning, relative] =
        [12, 13, 14, 15, 16].map(|at| about.get(at).copied());
    // (Not looped or looped forward, and of 8 bits.)
    let looped = match kind? {
        0 => false,
        1 => round > 0,
        _ => return None,
    };
    // Each point is how far it is from the last.
    let mut last = 0i8;
    let mut points: Vec<i8> = rest
        .take(length)?
        .iter()
        .map(|by| {
            last = last.wrapping_add(*by as i8);
            last
        })
        .collect();
    let back = looped.then_some(from);
    if let Some(from) = back {
        // (Nothing after the end of the loop is ever heard.)
        points.truncate(from.checked_add(round)?);
        if from >= points.len() {
            return None;
        }
    }
    Some(Instrument {
        points,
        back,
        volume: volume?.min(64),
        panning: panning?,
        fine: fine? as i8,
        relative: relative? as i8,
        volumes: read_envelope(head, 0),
        pannings: read_envelope(head, 1),
        fade: two(head, 239)? as u16,
    })
}

/// The period of a pitch in sixteenths of a semitone from the lowest C.
fn period(steps: i32) -> i32 {
    (STEPS - steps.clamp(-16, STEPS - 1)) * 4
}

/// How many points of a sample a second a period is.
fn points_a_second(period: i32) -> f64 {
    8363.0 * (f64::from(4608 - period) / 768.0).exp2()
}

/// How far an envelope has got.
#[derive(Clone, Copy, Debug, Default)]
struct Along {
    tick: u16,
    point: usize,
    value: i32,
    by: i32,
}

impl Along {
    fn start() -> Self {
        Self {
            tick: u16::MAX,
            ..Self::default()
        }
    }

    /// The point it is at. (Another instrument's envelope may have fewer.)
    fn at(&self, envelope: &Envelope) -> usize {
        self.point.min(envelope.points.len() - 1)
    }

    /// The key is let go: where it waited it goes on, from the same point.
    fn let_go(&mut self, envelope: &Envelope) {
        let at = envelope.points[self.at(envelope)].0;
        if self.tick >= at {
            self.tick = at.wrapping_sub(1);
        }
    }

    /// A tick further. Its height, in 256ths.
    fn on(&mut self, envelope: &Envelope, held: bool) -> i32 {
        let points = &envelope.points;
        self.point = self.at(envelope);
        self.tick = self.tick.wrapping_add(1);
        if self.tick != points[self.point].0 {
            self.value = (self.value + self.by).clamp(0, 64 * 256);
            return self.value;
        }
        let mut point = self.point;
        self.value = i32::from(points[point].1) << 8;
        if let Some((from, to)) = envelope.round
            && point == to
            && (held || envelope.sustain != Some(point))
        {
            point = from;
            (self.tick, self.value) = (points[from].0, i32::from(points[from].1) << 8);
        }
        self.by = 0;
        let waits = held && envelope.sustain == Some(point);
        if let Some(next) = points.get(point + 1).filter(|_| !waits) {
            let long = i32::from(next.0) - i32::from(points[point].0);
            self.point = point + 1;
            if long > 0 {
                self.by = ((i32::from(next.1) - i32::from(points[point].1)) << 8) / long;
            }
        }
        self.value
    }
}

/// A sample being heard: where in it, how fast, and how loud left and right.
#[derive(Clone, Copy, Debug, Default)]
struct Voice {
    instrument: usize,
    at: usize,
    part: u64,
    step: u64,
    on: bool,
    gain: [f32; 2],
    want: [f32; 2],
    by: [f32; 2],
    left: u32,
}

impl Voice {
    /// Be as loud as that in so many frames.
    fn go(&mut self, want: [f32; 2], frames: u32) {
        let frames = frames.max(1);
        self.want = want;
        self.by = [0, 1].map(|n| (want[n] - self.gain[n]) / frames as f32);
        self.left = frames;
    }

    /// The next frame, on top of what is there.
    fn add(&mut self, instruments: &[Instrument], out: &mut [f32; 2]) {
        if self.left > 0 {
            self.left -= 1;
            self.gain = match self.left {
                0 => self.want,
                _ => [0, 1].map(|n| self.gain[n] + self.by[n]),
            };
        }
        let Some(instrument) = instruments.get(self.instrument).filter(|_| self.on) else {
            return;
        };
        let (mut need, mut sum) = (self.step, 0.0f32);
        while need > 0 {
            let Some(point) = instrument.points.get(self.at) else {
                self.on = false;
                break;
            };
            let some = need.min(ONE - self.part);
            sum += f32::from(*point) * some as f32;
            need -= some;
            self.part += some;
            if self.part == ONE {
                self.part = 0;
                self.at += 1;
                if self.at == instrument.points.len()
                    && let Some(back) = instrument.back
                {
                    self.at = back;
                }
            }
        }
        let level = sum / (self.step as f32 * 128.0);
        out[0] += level * self.gain[0];
        out[1] += level * self.gain[1];
    }
}

/// What a channel is doing.
#[derive(Clone, Debug, Default)]
struct Channel {
    cell: Cell,
    instrument: usize,
    /// The period it is at, and the one it is heard at (an arpeggio and a
    /// vibrato go about it); where a tone portamento goes, and how fast.
    period: i32,
    heard: i32,
    goal: i32,
    glide: i32,
    up: i32,
    down: i32,
    swing: u8,
    swing_by: u8,
    swing_far: i32,
    volume: i32,
    panning: i32,
    held: bool,
    volumes: Along,
    pannings: Along,
    fade: i32,
    voice: Voice,
    /// The note before, on its way out.
    last: Voice,
    struck: bool,
    /// It has to be as loud as it should be at once.
    quick: bool,
}

/// One channel, as it is heard at a moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Heard {
    /// A note was struck with this very tick.
    pub struck: bool,
    pub instrument: u8,
    /// In semitones from the lowest C.
    pub pitch: f32,
    /// How loud, 0 to 1.
    pub level: f32,
}

/// What is played in one tick.
#[derive(Clone, Debug, PartialEq)]
pub struct Tick {
    /// The first of its frames, counted from the start.
    pub frame: u64,
    /// The row, counted from the start (see `Module::row`), and how far
    /// through it is as this begins, 0 to 1.
    pub row: u64,
    pub part: f32,
    pub channels: Vec<Heard>,
}

/// A module being played.
pub struct Player {
    module: Arc<Module>,
    rate: u32,
    speed: u8,
    tempo: u8,
    row: u64,
    tick: u8,
    channels: Vec<Channel>,
    /// How many frames of this tick are left, and the part of one over.
    left: u32,
    over: f64,
    frame: u64,
}

impl Player {
    pub fn new(module: Arc<Module>, rate: u32) -> Self {
        let mut player = Self {
            speed: 0,
            tempo: 0,
            rate,
            row: 0,
            tick: 0,
            channels: Vec::new(),
            left: 0,
            over: 0.0,
            frame: 0,
            module,
        };
        player.anew();
        player
    }

    /// Everything as at the first row, whatever was before.
    fn anew(&mut self) {
        (self.speed, self.tempo) = (self.module.speed, self.module.tempo);
        let fades = |channel: &Channel| {
            let mut last = channel.voice;
            last.go([0.0; 2], (self.rate as f32 * QUICK) as u32);
            last
        };
        let mut last: Vec<Voice> = self.channels.iter().map(fades).collect();
        last.resize(self.module.channels, Voice::default());
        self.channels = last
            .into_iter()
            .map(|last| Channel {
                last,
                ..Channel::default()
            })
            .collect();
    }

    /// Fill `out` with what comes next, left and right by turns, and say each
    /// tick that begins in it.
    pub fn play(&mut self, out: &mut [[f32; 2]], mut say: impl FnMut(Tick)) {
        for frame in out {
            if self.left == 0 {
                say(self.next_tick());
            }
            self.left -= 1;
            self.frame += 1;
            *frame = [0.0; 2];
            for channel in &mut self.channels {
                channel.voice.add(&self.module.instruments, frame);
                channel.last.add(&self.module.instruments, frame);
            }
        }
    }

    fn next_tick(&mut self) -> Tick {
        if self.tick == 0 && self.row > 0 && self.row.is_multiple_of(self.module.rows()) {
            self.anew();
        }
        let row = self.module.row(self.row).to_vec();
        if self.tick == 0 {
            for cell in row.iter().filter(|cell| cell.effect == 0xf) {
                match cell.value {
                    0 => {}
                    1..32 => self.speed = cell.value,
                    tempo => self.tempo = tempo,
                }
            }
        }
        let frames = f64::from(self.rate) * 2.5 / f64::from(self.tempo) + self.over;
        self.over = frames.fract();
        self.left = (frames as u32).max(1);
        let quick = (self.rate as f32 * QUICK) as u32;
        // (FastTracker II counts a row's ticks down.)
        let to_go = self.speed.saturating_sub(self.tick);
        for (channel, cell) in self.channels.iter_mut().zip(&row) {
            channel.struck = false;
            if self.tick == 0 {
                channel.begin(cell, &self.module.instruments, quick);
            } else {
                channel.go_on(to_go, &self.module.instruments);
            }
            channel.sound(&self.module.instruments, self.rate, self.left, quick);
        }
        let said = Tick {
            frame: self.frame,
            row: self.row,
            part: f32::from(self.tick) / f32::from(self.speed),
            channels: self.channels.iter().map(Channel::heard).collect(),
        };
        self.tick += 1;
        if self.tick >= self.speed {
            self.tick = 0;
            self.row += 1;
        }
        said
    }
}

impl Channel {
    /// The first tick of a row.
    fn begin(&mut self, cell: &Cell, instruments: &[Instrument], quick: u32) {
        // An arpeggio or a vibrato that is over leaves the note where it was.
        let swung = self.cell.effect == 4 && cell.effect != 4;
        if swung || (self.cell.effect == 0 && self.cell.value > 0) {
            self.heard = self.period;
        }
        self.cell = *cell;
        if let Some(number) = usize::from(cell.instrument).checked_sub(1) {
            self.instrument = number;
        }
        let empty = Instrument::default();
        let glides = cell.effect == 3;
        if glides && cell.value > 0 {
            self.glide = i32::from(cell.value) * 4;
        }
        if cell.note == KEY_OFF {
            self.let_go(instruments.get(self.voice.instrument).unwrap_or(&empty));
        } else if cell.strikes() && glides {
            // (The key is not struck again: the note goes there.)
            let with = instruments.get(self.voice.instrument).unwrap_or(&empty);
            self.goal = period(with.steps(cell.note));
            self.struck = true;
        } else if cell.strikes() {
            self.strike(cell.note, instruments.get(self.instrument), quick);
        }
        if cell.instrument > 0 {
            let with = instruments.get(self.voice.instrument).unwrap_or(&empty);
            self.volume = i32::from(with.volume);
            self.panning = i32::from(with.panning);
            self.quick = true;
            if cell.note != KEY_OFF {
                self.held = true;
                self.fade = 32768;
                self.swing = 0;
                (self.volumes, self.pannings) = (Along::start(), Along::start());
            }
        }
        match cell.volume {
            volume @ 0x10..=0x50 => {
                self.volume = i32::from(volume - 0x10);
                self.quick = true;
            }
            by @ 0x80..=0x8f => self.louder(-i32::from(by & 15)),
            by @ 0x90..=0x9f => self.louder(i32::from(by & 15)),
            _ => {}
        }
    }

    fn strike(&mut self, note: u8, instrument: Option<&Instrument>, quick: u32) {
        let last = self.voice;
        self.last = last;
        self.last.go([0.0; 2], quick);
        self.voice = Voice {
            instrument: self.instrument,
            on: true,
            ..Voice::default()
        };
        if let Some(instrument) = instrument {
            self.period = period(instrument.steps(note));
            self.heard = self.period;
        }
        (self.quick, self.struck) = (true, true);
    }

    fn let_go(&mut self, instrument: &Instrument) {
        self.held = false;
        match &instrument.volumes {
            Some(envelope) => self.volumes.let_go(envelope),
            None => (self.volume, self.quick) = (0, true),
        }
        // (That of the panning it leaves alone where there is one: a mistake
        // of FastTracker II's that every tune was made with.)
    }

    fn louder(&mut self, by: i32) {
        self.volume = (self.volume + by).clamp(0, 64);
    }

    /// Every other tick of a row.
    fn go_on(&mut self, to_go: u8, instruments: &[Instrument]) {
        match self.cell.volume {
            by @ 0x60..=0x6f => self.louder(-i32::from(by & 15)),
            by @ 0x70..=0x7f => self.louder(i32::from(by & 15)),
            _ => {}
        }
        let value = i32::from(self.cell.value);
        match self.cell.effect {
            0 if value > 0 => {
                // The ticks are counted down, so of a row of six the second
                // plays the last note of the three and the third the middle
                // one.
                let up = match to_go % 3 {
                    0 => 0,
                    1 => value >> 4,
                    _ => value & 15,
                };
                let fine = instruments
                    .get(self.voice.instrument)
                    .map_or(0, |with| i32::from(with.fine) >> 3);
                self.heard = match up {
                    0 => self.period,
                    _ => above(self.period, up, fine),
                };
            }
            1 => {
                self.up = if value > 0 { value * 4 } else { self.up };
                self.period = (self.period - self.up).max(1);
                self.heard = self.period;
            }
            2 => {
                self.down = if value > 0 { value * 4 } else { self.down };
                self.period = (self.period + self.down).min(31999);
                self.heard = self.period;
            }
            3 if self.goal > 0 => {
                let (from, to) = (self.period - self.glide, self.period + self.glide);
                self.period = self.goal.clamp(from, to);
                self.heard = self.period;
            }
            4 => {
                if value & 15 > 0 {
                    self.swing_far = value & 15;
                }
                if value >> 4 > 0 {
                    self.swing_by = (value >> 4) as u8 * 4;
                }
                let far = i32::from(SWING[usize::from(self.swing >> 2 & 31)]);
                let by = (far * self.swing_far) >> 5;
                let down = self.swing < 128;
                self.heard = self.period + if down { by } else { -by };
                self.swing = self.swing.wrapping_add(self.swing_by);
            }
            _ => {}
        }
    }

    /// Have the voice sound as all of that says.
    fn sound(&mut self, instruments: &[Instrument], rate: u32, tick: u32, quick: u32) {
        let Some(with) = instruments.get(self.voice.instrument) else {
            return;
        };
        let steps = points_a_second(self.heard.max(1)) / f64::from(rate);
        self.voice.step = ((steps * ONE as f64) as u64).clamp(1, 64 * ONE);
        if !self.held {
            self.fade = (self.fade - i32::from(with.fade)).max(0);
        }
        let mut loud = self.volume as f32 / 64.0 * self.fade as f32 / 32768.0;
        if let Some(envelope) = &with.volumes {
            loud *= self.volumes.on(envelope, self.held) as f32 / 16384.0;
        }
        let mut side = self.panning as f32;
        if let Some(envelope) = &with.pannings {
            let by = self.pannings.on(envelope, self.held) as f32 / 8192.0 - 1.0;
            side += by * (128.0 - (side - 128.0).abs());
        }
        let side = (side / 256.0).clamp(0.0, 1.0);
        let want = [loud * (1.0 - side).sqrt(), loud * side.sqrt()];
        let frames = if std::mem::take(&mut self.quick) {
            quick
        } else {
            tick
        };
        self.voice.go(want, frames);
    }

    fn heard(&self) -> Heard {
        let [left, right] = self.voice.want;
        Heard {
            struck: self.struck,
            instrument: self.voice.instrument as u8 + 1,
            pitch: (STEPS * 4 - self.heard) as f32 / 64.0,
            level: if self.voice.on {
                left.hypot(right).min(1.0)
            } else {
                0.0
            },
        }
    }
}

impl Instrument {
    /// A note's pitch on it, in sixteenths of a semitone from the lowest C.
    fn steps(&self, note: u8) -> i32 {
        let note = i32::from(note) - 1 + i32::from(self.relative);
        note * 16 + (i32::from(self.fine) >> 3)
    }
}

/// The period so many semitones above the note nearest to one, as an arpeggio
/// has it: a note on its way to another is taken for the nearer of the two,
/// and there is nothing higher than the last B but one step, which every note
/// above it becomes.
fn above(from: i32, semitones: i32, fine: i32) -> i32 {
    let steps = STEPS - from / 4 - fine;
    let nearest = (steps + 7).div_euclid(16) * 16;
    period((nearest + semitones * 16 + fine).min(8 * 12 * 16 - 2))
}

#[cfg(test)]
mod tests;
