//! A picture of a kind that Claude Code does not take from a file, made
//! into one of a kind that it does.
//!
//! This is for a picture pasted into a session on another Mac: a program
//! may leave nothing on the clipboard but a TIFF, or a HEIC. The one place
//! that calls it is `workspace::pasting::ready`, on a thread that each
//! thing pasted has of its own.
//!
//! One is made over at a time, in the whole of the app, however many are
//! pasted at once and into however many sessions: each may take several
//! gigabytes on the way. They go in the order they came, and one whose
//! session has closed is given up, whether it is being made or waits for its
//! turn. One that takes very long holds up no more than itself: the next
//! goes beside it after a while.
//!
//! What is here decides and checks: which picture of a file is taken, what
//! is made of it, what is too large, and that what came back is what was
//! asked for. The making is the system's, and is done in a process apart
//! (`apart`, and there `decode::made_over`), as all decoding is: what is
//! on the clipboard may have come from anywhere.

use std::{
    collections::VecDeque,
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use super::{MAX_PIXELS, Refusal, apart, kind_of};

/// How good the JPEG made of a photograph is, of 1.
pub(super) const QUALITY: f64 = 0.92;
/// The most pictures in one file that are looked at for the largest.
pub(super) const PAGES: usize = 16;
/// The longest file that is made over, and the longest that is made: what
/// may be read of a picture on the clipboard, and what may be sent.
pub const MOST_BYTES: u64 = crate::clipboard::PICTURE_MOST;

/// What is known of one picture in a file before it is decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Page {
    pub index: usize,
    pub width: u64,
    pub height: u64,
    /// How it is to be turned to be the right way up: 1, as it lies.
    pub turn: u64,
    pub see_through: bool,
    /// Whether it is in greys alone, with more than eight bits to each. The
    /// system gets those wrong as it writes a JPEG: their white comes out
    /// green (macOS 27).
    pub deep_grey: bool,
}

/// The picture that is taken of those in a file: the largest (a program
/// may put the same picture there twice, for a display of either
/// sharpness), and the first of two as large. Refused, if it has more
/// pixels than are ever decoded.
pub(super) fn largest(pages: impl Iterator<Item = Page>) -> Result<Page, Refusal> {
    let page = pages
        .max_by_key(|page| {
            let pixels = page.width.saturating_mul(page.height);
            (pixels, std::cmp::Reverse(page.index))
        })
        .filter(|page| page.width > 0 && page.height > 0)
        .ok_or(Refusal::Broken)?;
    if page.width.saturating_mul(page.height) > MAX_PIXELS {
        return Err(Refusal::TooManyPixels(page.width, page.height));
    }
    Ok(page)
}

/// What a picture is made into, being this page of a file that begins as
/// `kind` does: a PNG; or a JPEG if it is a photograph from a camera or a
/// phone, a HEIC with nothing see-through in it, which would be ten times
/// as large as a PNG.
pub(super) fn made_as(kind: &str, page: &Page) -> &'static str {
    if kind == "public.heic" && !page.see_through && !page.deep_grey {
        "public.jpeg"
    } else {
        "public.png"
    }
}

/// Whether a picture that begins as `made` does may be what was made of
/// one that begins as `kind` does.
pub(super) fn may_be_made_of(kind: &str, made: &str) -> bool {
    made == "public.png" || (made == "public.jpeg" && kind == "public.heic")
}

/// Those that wait for their turn to be made over, by their numbers in the
/// order they came; and before them the one that is, with when it began, or
/// two, if the first is slow.
struct Turns {
    line: Mutex<Line>,
    moved: Condvar,
    /// After so long one is slow, and the next goes beside it.
    slow: Duration,
}

type Line = VecDeque<(u64, Option<Instant>)>;

static TURNS: Turns = Turns::new(Duration::from_secs(30));

/// How often one that waits is asked after: whether it still is wanted.
const LOOK_EVERY: Duration = Duration::from_millis(50);

/// The turn of one, from when it asked for it until this is let go.
struct Turn<'a>(&'a Turns, u64);

impl Turns {
    const fn new(slow: Duration) -> Self {
        Self {
            line: Mutex::new(VecDeque::new()),
            moved: Condvar::new(),
            slow,
        }
    }

    fn line(&self) -> MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wait to be the only one, or the one beside a slow one. None, if
    /// what it is for is no longer `wanted` before that.
    fn wait(&self, wanted: &dyn Fn() -> bool) -> Option<Turn<'_>> {
        let mut line = self.line();
        // (The last there is keeps its place until it is let go: no two in
        // the line have the same number.)
        let number = line.back().map_or(0, |(number, _)| number + 1);
        line.push_back((number, None));
        drop(line);
        // (From here on its place is given up whatever happens.)
        let turn = Turn(self, number);
        while wanted() {
            let mut line = self.line();
            let slow = |(_, began): &(u64, Option<Instant>)| {
                began.is_some_and(|began| began.elapsed() >= self.slow)
            };
            let may = match line.iter().position(|(one, _)| *one == number) {
                Some(0) => true,
                Some(1) => line.front().is_some_and(slow),
                _ => false,
            };
            if let Some(own) = line.iter_mut().find(|(one, _)| may && *one == number) {
                own.1 = Some(Instant::now());
                return Some(turn);
            }
            let _ = self.moved.wait_timeout(line, LOOK_EVERY);
        }
        None
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.line().retain(|(number, _)| *number != self.1);
        self.0.moved.notify_all();
    }
}

/// A picture as Claude Code takes one from a file, made of another. Gives
/// the bytes and the system's name for the kind.
///
/// It waits until no other is being made over (see [`Turns`]). `wanted` is asked again and
/// again whether the picture still is; once it is not, it is given up there
/// and then, waiting or not (and is [`Refusal::Lost`]).
pub fn converted(
    bytes: &[u8],
    wanted: &dyn Fn() -> bool,
) -> Result<(Vec<u8>, &'static str), Refusal> {
    let kind = kind_of(bytes).ok_or(Refusal::NotPicture)?;
    if bytes.len() as u64 > MOST_BYTES {
        return Err(Refusal::TooLarge(bytes.len() as u64));
    }
    let turn = TURNS.wait(wanted).ok_or(Refusal::Lost)?;
    let made = apart::made_over(bytes, wanted)?;
    drop(turn);
    // (What was asked for is what came, or it is not sent.)
    match kind_of(&made) {
        Some(as_kind) if may_be_made_of(kind, as_kind) => Ok((made, as_kind)),
        _ => Err(Refusal::Broken),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn converted(bytes: &[u8]) -> Result<(Vec<u8>, &'static str), Refusal> {
        super::converted(bytes, &|| true)
    }

    /// A TIFF of one picture or several, each so large, all of one colour
    /// (red, green, blue, how solid), lying as `turn` says.
    fn tiff(pages: &[(u32, u32)], colour: [u8; 4], turn: u16) -> Vec<u8> {
        let mut out = b"II*\0".to_vec();
        out.extend_from_slice(&0u32.to_le_bytes());
        let mut link = 4;
        for &(width, height) in pages {
            let pixels = out.len() as u32;
            for _ in 0..width * height {
                out.extend_from_slice(&colour);
            }
            let bits = out.len() as u32;
            for _ in 0..4 {
                out.extend_from_slice(&8u16.to_le_bytes());
            }
            let table = out.len() as u32;
            out[link..link + 4].copy_from_slice(&table.to_le_bytes());
            let entries: [(u16, u16, u32, u32); 11] = [
                (256, 4, 1, width),
                (257, 4, 1, height),
                (258, 3, 4, bits),
                (259, 3, 1, 1),
                (262, 3, 1, 2),
                (273, 4, 1, pixels),
                (274, 3, 1, u32::from(turn)),
                (277, 3, 1, 4),
                (278, 4, 1, height),
                (279, 4, 1, width * height * 4),
                // (How solid it is, not mixed into the colours.)
                (338, 3, 1, 2),
            ];
            out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
            for (tag, kind, count, value) in entries {
                out.extend_from_slice(&tag.to_le_bytes());
                out.extend_from_slice(&kind.to_le_bytes());
                out.extend_from_slice(&count.to_le_bytes());
                out.extend_from_slice(&value.to_le_bytes());
            }
            link = out.len();
            out.extend_from_slice(&0u32.to_le_bytes());
        }
        out
    }

    /// A PNG read by another hand than the system's: its size and its
    /// first pixel.
    fn read(png: &[u8]) -> (u32, u32, Vec<u8>) {
        let mut reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        let each = info.buffer_size() / (info.width * info.height) as usize;
        (info.width, info.height, pixels[..each].to_vec())
    }

    #[test]
    fn a_tiff_becomes_a_png_as_large_and_as_see_through_as_it_was() {
        let (png, kind) = converted(&tiff(&[(30, 20)], [200, 40, 10, 255], 1)).unwrap();
        assert_eq!(kind, "public.png");
        let (width, height, pixel) = read(&png);
        assert_eq!((width, height), (30, 20));
        assert_eq!(&pixel[..3], [200, 40, 10]);
        // See-through stays so: nothing is put under it.
        let (png, _) = converted(&tiff(&[(8, 8)], [0, 0, 0, 0], 1)).unwrap();
        let (_, _, pixel) = read(&png);
        assert_eq!(pixel, [0, 0, 0, 0]);
    }

    #[test]
    fn of_several_in_one_file_the_largest_is_taken_and_one_on_its_side_is_set_upright() {
        // (As an app writes a picture for a plain display and for a sharp
        // one.)
        let two = tiff(&[(10, 5), (20, 10)], [1, 2, 3, 255], 1);
        let (png, _) = converted(&two).unwrap();
        assert_eq!((read(&png).0, read(&png).1), (20, 10));
        // (6: its top is on its right.)
        let (png, _) = converted(&tiff(&[(20, 10)], [1, 2, 3, 255], 6)).unwrap();
        assert_eq!((read(&png).0, read(&png).1), (10, 20));
    }

    #[test]
    fn a_heic_becomes_a_jpeg_and_only_a_heic_may() {
        let photograph = include_bytes!("samples/tiled.heic");
        match converted(photograph) {
            Ok((made, kind)) => {
                assert_eq!((kind, kind_of(&made)), ("public.jpeg", Some("public.jpeg")));
            }
            // (Whether HEICs are decoded at all is the system's.)
            Err(why) => println!("no HEIC is decoded here: {why:?}"),
        }
        // One in greys with ten bits to each keeps its white. (There are
        // Macs that decode some HEICs and not others, and older systems
        // have ways of their own with them.)
        let release = crate::dictation::darwin_release().expect("a release");
        match converted(include_bytes!("samples/gray.heic")) {
            Ok((made, kind)) => {
                assert_eq!(kind, "public.png");
                let (width, height, pixel) = read(&made);
                assert_eq!((width, height), (32, 24));
                let white = pixel.iter().all(|part| *part > 250);
                assert!(
                    white || !crate::dictation::new_enough(&release),
                    "{pixel:?}"
                );
            }
            Err(why) => println!("no grey HEIC is decoded here: {why:?}"),
        }
        let page = Page {
            index: 0,
            width: 8,
            height: 8,
            turn: 1,
            see_through: false,
            deep_grey: false,
        };
        assert_eq!(made_as("public.heic", &page), "public.jpeg");
        assert_eq!(made_as("public.tiff", &page), "public.png");
        let clear = Page {
            see_through: true,
            ..page.clone()
        };
        let grey = Page {
            deep_grey: true,
            ..page
        };
        assert_eq!(made_as("public.heic", &clear), "public.png");
        assert_eq!(made_as("public.heic", &grey), "public.png");
        assert!(may_be_made_of("public.heic", "public.jpeg"));
        assert!(may_be_made_of("public.tiff", "public.png"));
        assert!(!may_be_made_of("public.tiff", "public.jpeg"));
        assert!(!may_be_made_of("public.heic", "public.tiff"));
    }

    #[test]
    fn one_longer_than_is_ever_looked_at_is_made_over_all_the_same() {
        // (3000 by 2300, four bytes to the pixel: over 25 MB.)
        let bytes = tiff(&[(3000, 2300)], [200, 40, 10, 255], 1);
        assert!(bytes.len() as u64 > crate::pictures::MAX_BYTES);
        let (png, kind) = converted(&bytes).unwrap();
        assert_eq!(kind, "public.png");
        let (width, height, pixel) = read(&png);
        assert_eq!((width, height), (3000, 2300));
        assert_eq!(&pixel[..3], [200, 40, 10]);
        // Longer than may be sent, it is not so much as read.
        let mut long = b"II*\0".to_vec();
        long.resize(MOST_BYTES as usize + 1, 0);
        assert_eq!(converted(&long), Err(Refusal::TooLarge(MOST_BYTES + 1)));
    }

    #[test]
    fn one_that_crashes_what_makes_it_over_is_refused_and_that_is_all() {
        use crate::pictures::apart::tests::{crash, that_makes_it};
        assert_eq!(converted(&that_makes_it("trap convert")), Err(crash()));
        assert!(converted(&tiff(&[(3, 2)], [1, 2, 3, 255], 1)).is_ok());
    }

    #[test]
    fn one_is_made_over_at_a_time_and_one_that_is_not_wanted_waits_no_longer() {
        use crate::pictures::apart::tests::{has_started, seen_off, that_makes_it, was_given_up};
        use std::sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
            mpsc,
        };
        // One that would be made over for minutes: `at_it` is heard of when a
        // child has been started for it. (Other tests have pictures made
        // over too, and it may have to wait for those.)
        let endless = that_makes_it("nap convert");
        let good = tiff(&[(3, 2)], [1, 2, 3, 255], 1);
        // (No longer wanted either if anything here falls over: this waits
        // for it.)
        struct Unwanted<'a>(&'a AtomicBool);
        impl Drop for Unwanted<'_> {
            fn drop(&mut self) {
                self.0.store(false, SeqCst);
            }
        }
        let wanted = AtomicBool::new(true);
        let (at_it, begun) = mpsc::channel();
        let done = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            let (endless, wanted, done) = (&endless, &wanted, &done);
            // (`at_it` goes with it: nothing is waited for once it has ended.)
            let first = scope.spawn(move || {
                let still = || {
                    if has_started() {
                        let _ = at_it.send(());
                    }
                    wanted.load(SeqCst)
                };
                let came = super::converted(endless, &still);
                done.fetch_add(1, SeqCst);
                seen_off();
                came
            });
            let unwanted = Unwanted(wanted);
            begun.recv().expect("asked after once it was begun");
            // Those that come now wait, and start nothing. Each is given up
            // as soon as nobody wants it, before the first has ended.
            for n in 1..4 {
                let asked = std::cell::Cell::new(0);
                let still = || {
                    asked.set(asked.get() + 1);
                    assert!(asked.get() < 100, "it is waited for all the same");
                    asked.get() <= n
                };
                assert_eq!(super::converted(&good, &still), Err(Refusal::Lost));
                assert_eq!((asked.get(), seen_off()), (n + 1, 0));
            }
            assert_eq!(done.load(SeqCst), 0);
            // One that is wanted has its turn when the first has gone, which
            // is ended there and then.
            let next = scope.spawn(|| super::converted(&good, &|| true));
            drop(unwanted);
            assert_eq!(next.join().unwrap().map(|made| made.1), Ok("public.png"));
            assert_eq!(first.join().unwrap(), Err(Refusal::Lost));
        });
        assert!(!was_given_up(&endless, 0));
        // They go in the order they came, whichever looks first.
        let turns = Turns::new(Duration::from_secs(3600));
        let order = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            let first = turns.wait(&|| true).unwrap();
            let waits = |n: usize| turns.line().len() == n;
            for n in 1..5 {
                let (turns, order) = (&turns, &order);
                scope.spawn(move || {
                    let _turn = turns.wait(&|| true).unwrap();
                    order.lock().unwrap().push(n);
                });
                while !waits(n + 1) {
                    std::thread::yield_now();
                }
            }
            assert!(order.lock().unwrap().is_empty());
            drop(first);
        });
        assert_eq!(order.into_inner().unwrap(), [1, 2, 3, 4]);
        assert!(turns.line().is_empty());
    }

    #[test]
    fn one_that_takes_very_long_does_not_hold_up_all_the_others() {
        let turns = Turns::new(Duration::ZERO);
        let first = turns.wait(&|| true).unwrap();
        // The next goes beside it, and no more than that one.
        let second = turns.wait(&|| true).unwrap();
        let looks = std::cell::Cell::new(0);
        let few = || {
            looks.set(looks.get() + 1);
            looks.get() < 4
        };
        assert!(turns.wait(&few).is_none());
        // With either gone there is room again.
        drop(first);
        let third = turns.wait(&|| true).unwrap();
        drop(second);
        let fourth = turns.wait(&|| true).unwrap();
        drop((third, fourth));
        assert!(turns.line().is_empty());
        // Before it is slow, nobody does.
        let turns = Turns::new(Duration::from_secs(3600));
        let _first = turns.wait(&|| true).unwrap();
        looks.set(0);
        assert!(turns.wait(&few).is_none());
    }

    #[test]
    fn what_is_no_picture_or_a_broken_one_is_refused() {
        assert_eq!(converted(b""), Err(Refusal::NotPicture));
        assert_eq!(converted(b"no picture at all"), Err(Refusal::NotPicture));
        // It begins as one, and that is all there is of it.
        assert!(converted(b"II*\0").is_err());
        let whole = tiff(&[(30, 20)], [9, 9, 9, 255], 1);
        assert!(converted(&whole[..40]).is_err());
        // More pixels than are ever decoded: refused before any of it is.
        // (All of them black, at a bit each.)
        let (width, height) = (12_000u32, 11_000u32);
        let mut vast = Vec::new();
        let mut encoder = png::Encoder::new(&mut vast, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::One);
        let mut writer = encoder.write_header().unwrap();
        let row = (width as usize).div_ceil(8);
        writer
            .write_image_data(&vec![0u8; row * height as usize])
            .unwrap();
        drop(writer);
        assert_eq!(
            converted(&vast),
            Err(Refusal::TooManyPixels(12_000, 11_000))
        );
    }
}
