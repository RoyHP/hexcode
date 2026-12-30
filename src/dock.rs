//! The app's icon in the Dock wears a Santa hat while it snows, and has
//! Cupid's arrow through it at Valentine's (`arrow`), which goes on and off
//! as the hat does: what is said here of the one is so of the other.
//!
//! While the app runs, until Christmas is over and with the snow turned on,
//! the icon the Dock shows for it is the app's own with a hat put on it
//! (`hat`). With the snow turned off, or once the season is over, the
//! system is told to show the icon from the bundle again; and when the
//! app quits, the Dock goes back to that one by itself, since what is set
//! here lasts only as long as the app runs.
//!
//! The picture is made once, when it is first wanted, from the icon in
//! the app's bundle: nothing of it is kept in the program. It is made on
//! a thread of its own, so that the window does not wait for it; the hat
//! goes on at the first frame after it is ready. Only the app's main
//! thread hands it to the system, and anything that goes wrong on the way
//! leaves the icon as it is, said once in the log.

mod arrow;
pub mod hat;

use std::{cell::Cell, path::PathBuf, sync::OnceLock};

use anyhow::{Context, Result, anyhow, bail};
use hat::Picture;
use objc2::{
    MainThreadMarker, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, AnyObject},
};
use objc2_foundation::NSData;

/// How the icon is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dress {
    /// As it is in the bundle.
    Plain,
    /// With its hat, in the winter.
    Hat,
    /// With Cupid's arrow through it, at Valentine's.
    Arrow,
}

/// (A yes or a no is whether it wears its hat.)
impl From<bool> for Dress {
    fn from(hat: bool) -> Self {
        if hat { Dress::Hat } else { Dress::Plain }
    }
}

/// Whether the icon wears its hat: in the season for snow, with the snow
/// on, unless the config file has the hat off (`"dock_hat": false`: the
/// way to take it off without the snow, should it look wrong in some
/// Dock).
pub fn worn(season: bool, snow: bool, hat: bool) -> bool {
    season && snow && hat
}

/// The largest icon the hat is put on, a side: an icon file has none
/// larger than 1024, and a picture far larger would cost seconds and
/// hundreds of megabytes to wear it.
const LARGEST: u32 = 2048;

/// Where the app's icon is: in its bundle, beside the folder the program
/// is in; or, in a development build run from where it was built, the
/// one it is made from.
fn icon_file() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    let bundled = program.parent()?.parent()?.join("Resources/icon.icns");
    if bundled.is_file() {
        return Some(bundled);
    }
    // (Only there: where the sources are is not written into a build
    // for others.)
    #[cfg(debug_assertions)]
    {
        let built = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging/icon.icns");
        if built.is_file() {
            return Some(built);
        }
    }
    None
}

/// The largest picture in an icon file that is a PNG (the ones `iconutil`
/// makes all are).
fn largest_png(icns: &[u8]) -> Result<&[u8]> {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    if icns.get(..4) != Some(b"icns") {
        bail!("not an icon file");
    }
    let mut best: Option<(u32, &[u8])> = None;
    let mut at = 8;
    while at + 8 <= icns.len() {
        let length = u32::from_be_bytes(icns[at + 4..at + 8].try_into()?) as usize;
        if length < 8 || at + length > icns.len() {
            bail!("an icon file cut short");
        }
        let data = &icns[at + 8..at + length];
        // A PNG says how wide it is straight after its signature.
        if data.starts_with(PNG) && data.len() > 24 {
            let width = u32::from_be_bytes(data[16..20].try_into()?);
            if best.is_none_or(|(most, _)| width > most) {
                best = Some((width, data));
            }
        }
        at += length;
    }
    best.map(|(_, data)| data)
        .ok_or_else(|| anyhow!("no PNG picture in the icon file"))
}

/// A PNG as RGBA.
fn decode(png_data: &[u8]) -> Result<Picture> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_data));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info()?;
    let (width, height) = reader.info().size();
    if width > LARGEST || height > LARGEST {
        bail!("a picture {width}x{height}, larger than {LARGEST} a side");
    }
    let mut buffer = vec![0; reader.output_buffer_size().context("a picture too large")?];
    let info = reader.next_frame(&mut buffer)?;
    let pixels = &buffer[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => (pixels.as_chunks::<3>().0.iter())
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => (pixels.as_chunks::<2>().0.iter())
            .flat_map(|&[grey, alpha]| [grey, grey, grey, alpha])
            .collect(),
        png::ColorType::Grayscale => pixels.iter().flat_map(|v| [*v, *v, *v, 255]).collect(),
        png::ColorType::Indexed => bail!("a picture with a palette left as it was"),
    };
    Ok(Picture {
        width: info.width,
        height: info.height,
        rgba,
    })
}

/// A picture as a PNG.
pub fn encode(picture: &Picture) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, picture.width, picture.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&picture.rgba)?;
    Ok(out)
}

/// The icon in an icon file, with the hat on, as a PNG.
fn make(icns: &[u8]) -> Result<Vec<u8>> {
    dressed(icns, hat::wear)
}

/// The icon in an icon file, dressed so, as a PNG.
fn dressed(icns: &[u8], wear: fn(&Picture) -> Picture) -> Result<Vec<u8>> {
    let icon = decode(largest_png(icns)?)?;
    let bytes = (icon.width as usize)
        .checked_mul(icon.height as usize)
        .and_then(|pixels| pixels.checked_mul(4));
    if icon.width != icon.height || bytes != Some(icon.rgba.len()) {
        bail!("an icon that is not square");
    }
    encode(&wear(&icon))
}

/// The pictures the system is given while the hat is worn, and while the
/// arrow is through the icon, as PNGs, once each has been made; each is
/// made the first time it is asked for. None if it cannot be made (said in
/// the log, that once).
static WITH_HAT: Made = Made::new();
static WITH_ARROW: Made = Made::new();

/// One picture, and whether it has been set to be made.
struct Made {
    picture: OnceLock<Option<Vec<u8>>>,
    started: std::sync::Once,
}

impl Made {
    const fn new() -> Self {
        Self {
            picture: OnceLock::new(),
            started: std::sync::Once::new(),
        }
    }
}

/// Which of them a dress has: none for the plain icon, which the system has
/// itself.
fn made(dress: Dress) -> Option<&'static Made> {
    match dress {
        Dress::Plain => None,
        Dress::Hat => Some(&WITH_HAT),
        Dress::Arrow => Some(&WITH_ARROW),
    }
}

/// The one with the hat, made now if it has not been: for a test's step,
/// which writes it out.
pub fn picture() -> Option<&'static [u8]> {
    picture_of(Dress::Hat)
}

/// The picture for a dress, as `picture`.
fn picture_of(dress: Dress) -> Option<&'static [u8]> {
    made(dress)?
        .picture
        .get_or_init(|| {
            let made = icon_file()
                .ok_or_else(|| anyhow!("the app's icon was not found"))
                .and_then(|file| {
                    let icns =
                        std::fs::read(&file).with_context(|| format!("{}", file.display()))?;
                    match dress {
                        Dress::Arrow => dressed(&icns, arrow::wear),
                        _ => make(&icns),
                    }
                });
            made.map_err(|e| log::warn!("the Dock icon stays as it is: {e:#}"))
                .ok()
        })
        .as_deref()
}

/// The one with the hat if it is ready, as `picture` gives it; if it is
/// not, it is set to be made on a thread of its own and nothing is given
/// yet.
fn picture_ready() -> Option<Option<&'static [u8]>> {
    ready(Dress::Hat)
}

/// The picture for a dress, as `picture_ready`.
fn ready(dress: Dress) -> Option<Option<&'static [u8]>> {
    let of = made(dress)?;
    if let Some(picture) = of.picture.get() {
        return Some(picture.as_deref());
    }
    of.started.call_once(|| {
        let made = std::thread::Builder::new()
            .name("dock icon".into())
            .spawn(move || {
                picture_of(dress);
            });
        if let Err(e) = made {
            log::warn!("the Dock icon stays as it is: {e}");
            let _ = of.picture.set(None);
        }
    });
    None
}

thread_local! {
    /// Whether the system has been told to show a picture of ours (it
    /// shows the bundle's icon until it is), which it was told last, and
    /// whether telling it has failed: then it is not told anything again.
    static WEARING: Cell<bool> = const { Cell::new(false) };
    static SHOWN: Cell<Dress> = const { Cell::new(Dress::Hat) };
    static GAVE_UP: Cell<bool> = const { Cell::new(false) };
}

/// Have the Dock icon shown so; nothing is done if it already is. Only the
/// app itself calls this, on its main thread.
pub fn wear(dress: impl Into<Dress>) {
    let dress = dress.into();
    let shows = if WEARING.get() {
        SHOWN.get()
    } else {
        Dress::Plain
    };
    if shows == dress || GAVE_UP.get() {
        return;
    }
    let ready = match dress {
        Dress::Hat => picture_ready(),
        dress => ready(dress),
    };
    let shown = match dress {
        Dress::Plain => set_icon(None),
        Dress::Hat | Dress::Arrow => match ready {
            // (Not made yet: a later frame puts it on.)
            None => return,
            // (Why there is none has been said.)
            Some(None) => {
                GAVE_UP.set(true);
                return;
            }
            Some(Some(png)) => set_icon(Some(png)),
        },
    };
    match shown {
        Ok(()) => {
            WEARING.set(dress != Dress::Plain);
            SHOWN.set(dress);
        }
        Err(why) => {
            log::warn!("the Dock icon is left as it is: {why}");
            GAVE_UP.set(true);
        }
    }
}

/// A picture as the system has pictures: an NSImage, made from a PNG.
/// (Making one is not bound to the main thread.)
fn image(png_data: &[u8]) -> Result<Retained<AnyObject>, &'static str> {
    let class = AnyClass::get(c"NSImage").ok_or("no NSImage")?;
    let data = NSData::with_bytes(png_data);
    // SAFETY: a new NSImage, made with -initWithData: from the bytes of a
    // picture; it is nil if they are not one.
    let image: Option<Retained<AnyObject>> = unsafe {
        let blank: Allocated<AnyObject> = msg_send![class, alloc];
        msg_send![blank, initWithData: &*data]
    };
    image.ok_or("the system could not read the picture")
}

/// Tell the system which picture to show for the app in the Dock: a PNG,
/// or none for the icon in the bundle.
fn set_icon(png_data: Option<&[u8]>) -> Result<(), &'static str> {
    // AppKit is only ever spoken to from the main thread.
    if MainThreadMarker::new().is_none() {
        return Err("not on the main thread");
    }
    let application = AnyClass::get(c"NSApplication").ok_or("no NSApplication")?;
    // SAFETY: +[NSApplication sharedApplication] takes nothing and returns
    // the app's one application object; this is the main thread.
    let app: Option<Retained<AnyObject>> = unsafe { msg_send![application, sharedApplication] };
    let app = app.ok_or("no application object")?;
    let image = png_data.map(image).transpose()?;
    // SAFETY: applicationIconImage is an NSImage, or nil for the bundle's
    // icon; the app keeps its own reference to it. Main thread.
    unsafe {
        let () = msg_send![&*app, setApplicationIconImage: image.as_deref()];
    }
    Ok(())
}

/// For tests: `icon:PATH` writes the picture the app gives the system
/// while the hat is worn, exactly, as a PNG at PATH, and `arrow:PATH` the
/// one with the arrow through it.
pub fn command(command: &str) -> Result<String> {
    let (png_data, what, path) = match command.split_once(':') {
        Some(("icon", path)) => (picture(), "its hat", path),
        Some(("arrow", path)) => (picture_of(Dress::Arrow), "Cupid's arrow", path),
        _ => bail!("dock:icon:PATH|arrow:PATH"),
    };
    let png_data =
        png_data.ok_or_else(|| anyhow!("dock:{command}: there is no picture (see the log)"))?;
    std::fs::write(path, png_data).with_context(|| format!("write {path}"))?;
    let picture = decode(png_data)?;
    Ok(format!(
        "dock: the icon with {what}, {}x{}, {} bytes, written to {path}",
        picture.width,
        picture.height,
        png_data.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app's icon file, as the bundle has it.
    const ICNS: &[u8] = include_bytes!("../packaging/icon.icns");

    #[test]
    fn the_hat_is_worn_in_the_season_with_the_snow_on_unless_the_file_says_not() {
        assert!(worn(true, true, true));
        for (season, snow, hat) in [
            (true, false, true),
            (false, true, true),
            (false, false, true),
            // Turned off by itself, with the snow on in the season.
            (true, true, false),
            (false, false, false),
        ] {
            assert!(!worn(season, snow, hat), "{season} {snow} {hat}");
        }
        // The config file has it on unless it says otherwise, and an
        // older or newer file that does not know of it is read as on.
        use crate::config::Config;
        use serde_json::json;
        assert!(Config::default().dock_hat);
        assert!(Config::from_json(&json!({})).dock_hat);
        assert!(Config::from_json(&json!({ "dock_hat": true })).dock_hat);
        assert!(!Config::from_json(&json!({ "dock_hat": false })).dock_hat);
        assert!(Config::from_json(&json!({ "dock_hat": "no" })).dock_hat);
        let off = Config::from_json(&json!({ "dock_hat": false, "snow": true }));
        assert!(off.snow && !worn(true, off.snow, off.dock_hat));
    }

    /// An icon file holding one PNG of a size, as `iconutil` would write
    /// it.
    fn icns_of(png_data: &[u8]) -> Vec<u8> {
        let mut entry = b"ic10".to_vec();
        entry.extend((png_data.len() as u32 + 8).to_be_bytes());
        entry.extend(png_data);
        let mut icns = b"icns".to_vec();
        icns.extend((entry.len() as u32 + 8).to_be_bytes());
        icns.extend(entry);
        icns
    }

    #[test]
    fn an_icon_too_large_is_refused_before_it_is_read() {
        // A PNG's header says how large it is; one larger than any icon is
        // refused there, before anything is made the size of it. (Its
        // pixels are not even there: only its header is read.)
        let header = |side: u32| {
            let mut out = Vec::new();
            let mut encoder = png::Encoder::new(&mut out, side, side);
            encoder.set_color(png::ColorType::Rgba);
            let mut writer = encoder.write_header().unwrap();
            writer.write_chunk(png::chunk::IDAT, &[]).unwrap();
            drop(writer);
            out
        };
        for side in [2049, 4096, 32_768, 65_535] {
            let said = make(&icns_of(&header(side))).unwrap_err().to_string();
            assert!(said.contains("larger than 2048"), "{side}: {said}");
        }
        // One as large as may be is worn, and is still that size.
        let icon = Picture {
            width: 2048,
            height: 2048,
            rgba: vec![255; 2048 * 2048 * 4],
        };
        let worn = decode(&make(&icns_of(&encode(&icon).unwrap())).unwrap()).unwrap();
        assert_eq!((worn.width, worn.height), (2048, 2048));
    }

    #[test]
    fn the_largest_picture_in_the_icon_file_is_the_one_the_hat_goes_on() {
        let icon = decode(largest_png(ICNS).unwrap()).unwrap();
        assert_eq!((icon.width, icon.height), (1024, 1024));
        assert!(largest_png(b"nothing").is_err());
        assert!(largest_png(b"icns\0\0\0\x10ic10\0\0\0\xff").is_err());
        assert!(largest_png(b"icns\0\0\0\x08").is_err());
    }

    #[test]
    fn the_icon_with_its_hat_is_the_icon_at_its_size_with_most_of_it_as_it_was() {
        let png_data = make(ICNS).unwrap();
        let worn = decode(&png_data).unwrap();
        let plain = decode(largest_png(ICNS).unwrap()).unwrap();
        assert_eq!((worn.width, worn.height), (plain.width, plain.height));
        assert_ne!(worn.rgba, plain.rgba);
        let pixels = plain.rgba.len() / 4;
        let same = (worn.rgba.as_chunks::<4>().0.iter())
            .zip(plain.rgba.as_chunks::<4>().0)
            .filter(|(a, b)| a == b)
            .count();
        assert!(
            same > pixels * 3 / 4 && same < pixels * 19 / 20,
            "{same} of {pixels}"
        );
        // As it goes in and out of a PNG, nothing changes.
        assert_eq!(decode(&encode(&worn).unwrap()).unwrap(), worn);
    }

    #[test]
    fn off_the_main_thread_nothing_is_asked_of_the_system() {
        // The tests run on threads of their own: the system is told
        // nothing, nothing is kept as told, and nothing panics.
        assert_eq!(set_icon(None), Err("not on the main thread"));
        assert_eq!(
            set_icon(Some(b"not a picture")),
            Err("not on the main thread")
        );
        // Told to take a hat off that it had on, it tries, fails, and
        // tries nothing again.
        WEARING.set(true);
        wear(false);
        assert!(WEARING.get() && GAVE_UP.get());
        wear(true);
        wear(false);
        assert!(WEARING.get() && GAVE_UP.get());
    }

    #[test]
    fn the_picture_is_made_aside_and_is_there_once_it_is_ready() {
        let start = std::time::Instant::now();
        let ready = loop {
            if let Some(ready) = picture_ready() {
                break ready;
            }
            assert!(start.elapsed() < std::time::Duration::from_secs(30));
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(ready, picture());
        // A test is no app in its bundle: only a development build finds
        // the icon it is made from, and the others have none to wear.
        assert_eq!(ready.is_some(), cfg!(debug_assertions));
        assert!(ready.is_none_or(|png| png.starts_with(b"\x89PNG")));
    }

    #[test]
    fn the_system_can_read_the_picture_it_is_given() {
        let image = image(&make(ICNS).unwrap()).unwrap();
        // SAFETY: asking an NSImage whether it holds a picture it can draw.
        let valid: bool = unsafe { msg_send![&*image, isValid] };
        assert!(valid);
        assert!(super::image(b"not a picture").is_err());
    }

    #[test]
    fn the_arrow_is_a_picture_of_its_own_and_one_dress_takes_the_place_of_the_other() {
        let with_hat = make(ICNS).unwrap();
        let with_arrow = dressed(ICNS, arrow::wear).unwrap();
        assert_ne!(with_hat, with_arrow);
        assert!(image(&with_arrow).is_ok());
        let of = |hat: bool| Dress::from(hat);
        assert_eq!((of(true), of(false)), (Dress::Hat, Dress::Plain));
        assert_eq!(picture_of(Dress::Plain), None);
        if cfg!(debug_assertions) {
            assert_ne!(picture(), picture_of(Dress::Arrow));
        }
        // What the system shows already it is not told again, and this
        // thread, which is not the app's, may tell it nothing.
        WEARING.set(true);
        SHOWN.set(Dress::Arrow);
        wear(Dress::Arrow);
        assert!(!GAVE_UP.get());
        wear(Dress::Plain);
        assert!(GAVE_UP.get());
    }

    #[test]
    fn a_dock_step_says_what_it_wants_or_is_a_mistake() {
        for mistake in ["", "icon", "picture:/x.png"] {
            assert!(command(mistake).is_err(), "{mistake:?}");
        }
    }
}
