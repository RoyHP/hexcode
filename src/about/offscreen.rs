//! The About screen with no window and no loudspeaker: for pictures of it, and
//! for looking at what the tune comes to in numbers. The picture goes by the
//! same player as in the app; only the time is made up.

use std::{
    fs::File,
    io::{BufWriter, Write},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};

use super::{
    PICTURES, Screen, Spot,
    music::{RATE, Tune},
};
use crate::{
    gpu::{Gpu, TEXTURE_FORMAT, about::SIZE, read_texture},
    headless::offscreen_target,
};

/// How many frames of sound there are to a picture.
const EACH: usize = RATE as usize / PICTURES as usize;

pub struct Offscreen {
    screen: Screen,
    tune: Tune,
    target: (wgpu::Texture, wgpu::TextureView),
    size: (u32, u32),
    began: Instant,
    pictures: u32,
}

impl Offscreen {
    pub fn new(gpu: &Gpu, scale: f32) -> Result<Self> {
        let size = [SIZE.0, SIZE.1].map(|side| (side as f32 * 2.0 * scale).round() as u32);
        let tune = Tune::new().context("the tune cannot be read")?;
        tune.turn(true);
        Ok(Self {
            screen: Screen::new(gpu, TEXTURE_FORMAT, Some(tune.clone())),
            tune,
            target: offscreen_target(gpu, (size[0], size[1])),
            size: (size[0], size[1]),
            began: Instant::now(),
            pictures: 0,
        })
    }

    /// The next picture, and the sound that belongs to it.
    pub fn next(&mut self, gpu: &Gpu) -> Vec<i16> {
        let now = self.began + Duration::from_secs_f64(f64::from(self.pictures) / PICTURES);
        let mut sound = vec![0; EACH * 2];
        self.tune.fill(&mut sound, now);
        self.screen.draw(gpu, &self.target.1, self.size.0, now);
        self.pictures += 1;
        sound
    }

    pub fn pixels(&self, gpu: &Gpu) -> Result<(u32, u32, Vec<u8>)> {
        let pixels = read_texture(gpu, &self.target.0)?;
        Ok((self.size.0, self.size.1, pixels))
    }

    /// `about:open[:SCALE]` opens it, and `about:close` closes it. `about:on:SECS`
    /// has it go on for so long, `about:quiet` turns its tune off or on,
    /// `about:still` has it stand still or move, `about:point:credit|sound|none`
    /// points at that. `about:film:FILE:SECS` has it go on and writes its
    /// pictures there, raw, thirty a second, and its sound beside them as
    /// FILE.wav; `about:tune:FILE:SECS` writes the tune alone.
    pub fn step(open: &mut Option<Self>, gpu: &Gpu, step: &str) -> Result<()> {
        let (what, rest) = step.split_once(':').unwrap_or((step, ""));
        if what == "tune" {
            let (file, seconds) = rest.rsplit_once(':').context("about:tune:<file>:<secs>")?;
            let tune = Tune::new().context("the tune cannot be read")?;
            tune.turn(true);
            let mut sound = vec![0; (seconds.parse::<f64>()? * f64::from(RATE)) as usize * 2];
            for some in sound.chunks_mut(EACH * 2) {
                tune.fill(some, Instant::now());
            }
            return write_wav(file, &sound);
        }
        if what == "open" {
            let scale = if rest.is_empty() { 2.0 } else { rest.parse()? };
            let mut about = Self::new(gpu, scale)?;
            about.next(gpu);
            *open = Some(about);
            return Ok(());
        }
        let Some(about) = open else {
            bail!("about:{what}: it is not open");
        };
        match what {
            "close" => *open = None,
            "on" => {
                for _ in 0..(rest.parse::<f64>()? * PICTURES) as u32 {
                    about.next(gpu);
                }
            }
            "quiet" => {
                about.screen.quiet = !about.screen.quiet;
                about.tune.turn(!about.screen.quiet);
                about.next(gpu);
            }
            "still" => {
                about.screen.still = !about.screen.still;
                about.next(gpu);
            }
            "point" => {
                about.screen.hover = match rest {
                    "credit" => Some(Spot::Credit),
                    "sound" => Some(Spot::Sound),
                    _ => None,
                };
                about.next(gpu);
            }
            "film" => {
                let (file, seconds) = rest.rsplit_once(':').context("about:film:<file>:<secs>")?;
                let mut film = BufWriter::new(File::create(file)?);
                let mut sound = Vec::new();
                for _ in 0..(seconds.parse::<f64>()? * PICTURES) as u32 {
                    sound.extend(about.next(gpu));
                    film.write_all(&about.pixels(gpu)?.2)?;
                }
                film.flush()?;
                write_wav(&format!("{file}.wav"), &sound)?;
            }
            _ => bail!("about:open|close|on|quiet|still|point|film|tune"),
        }
        Ok(())
    }
}

/// Sound as a file, left and right by turns.
fn write_wav(file: &str, sound: &[i16]) -> Result<()> {
    let bytes = sound.len() as u32 * 2;
    let mut out = BufWriter::new(File::create(file).with_context(|| format!("create {file}"))?);
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + bytes).to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    for half in [1u16, 2] {
        out.write_all(&half.to_le_bytes())?;
    }
    out.write_all(&RATE.to_le_bytes())?;
    out.write_all(&(RATE * 4).to_le_bytes())?;
    for half in [4u16, 16] {
        out.write_all(&half.to_le_bytes())?;
    }
    out.write_all(b"data")?;
    out.write_all(&bytes.to_le_bytes())?;
    out.write_all(bytemuck::cast_slice(sound))?;
    Ok(out.flush()?)
}
