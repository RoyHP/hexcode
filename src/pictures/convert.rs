//! A picture of a kind that Claude Code does not take from a file, made
//! into one of a kind that it does, by the system's own decoders and
//! encoders (ImageIO).
//!
//! This is for a picture pasted into a session on another Mac: a program
//! may leave nothing on the clipboard but a TIFF, or a HEIC. It is one
//! function, [`converted`]: a picture's bytes in, a picture's bytes out,
//! and nothing kept between two calls. So it can be run anywhere, in a
//! process of its own as well as here; the one place that calls it is
//! `workspace::pasting::ready`, on the thread that sends what was pasted.
//!
//! The picture is not scaled and nothing is drawn under it: what goes
//! across is the picture that was copied, in its own colours, as large as
//! it was and as see-through as it was.

use std::ffi::c_void;

use super::{DECODED, MAX_PIXELS, Refusal, kind_of};

/// How good the JPEG made of a photograph is, of 1.
const QUALITY: f64 = 0.92;
/// The most pictures in one file that are looked at for the largest.
const PAGES: usize = 16;

type Ref = *const c_void;

/// A table of the system's that is only ever pointed at.
#[repr(C)]
struct Table {
    _nothing: [u8; 0],
}

/// `kCFNumberSInt64Type`, `kCFNumberFloat64Type`.
const NUMBER_I64: isize = 4;
const NUMBER_F64: isize = 6;
/// `kCFStringEncodingUTF8`.
const UTF8: u32 = 0x0800_0100;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: Ref;
    static kCFBooleanFalse: Ref;
    static kCFTypeDictionaryKeyCallBacks: Table;
    static kCFTypeDictionaryValueCallBacks: Table;
    fn CFRelease(object: Ref);
    fn CFDataCreate(allocator: Ref, bytes: *const u8, length: isize) -> Ref;
    fn CFDataCreateMutable(allocator: Ref, capacity: isize) -> Ref;
    fn CFDataGetBytePtr(data: Ref) -> *const u8;
    fn CFDataGetLength(data: Ref) -> isize;
    fn CFDictionaryCreate(
        allocator: Ref,
        keys: *const Ref,
        values: *const Ref,
        count: isize,
        key_callbacks: *const Table,
        value_callbacks: *const Table,
    ) -> Ref;
    fn CFDictionaryGetValue(dictionary: Ref, key: Ref) -> Ref;
    fn CFGetTypeID(object: Ref) -> usize;
    fn CFNumberCreate(allocator: Ref, kind: isize, value: *const c_void) -> Ref;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(number: Ref, kind: isize, value: *mut c_void) -> u8;
    fn CFStringCreateWithCString(
        allocator: Ref,
        text: *const std::ffi::c_char,
        encoding: u32,
    ) -> Ref;
    fn CFEqual(one: Ref, other: Ref) -> u8;
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImageSourceShouldCache: Ref;
    static kCGImageSourceCreateThumbnailFromImageAlways: Ref;
    static kCGImageSourceCreateThumbnailWithTransform: Ref;
    static kCGImageSourceThumbnailMaxPixelSize: Ref;
    static kCGImagePropertyPixelWidth: Ref;
    static kCGImagePropertyPixelHeight: Ref;
    static kCGImagePropertyOrientation: Ref;
    static kCGImagePropertyHasAlpha: Ref;
    static kCGImageDestinationLossyCompressionQuality: Ref;
    fn CGImageSourceCreateWithData(data: Ref, options: Ref) -> Ref;
    fn CGImageSourceGetType(source: Ref) -> Ref;
    fn CGImageSourceGetCount(source: Ref) -> usize;
    fn CGImageSourceCopyPropertiesAtIndex(source: Ref, index: usize, options: Ref) -> Ref;
    fn CGImageSourceCreateThumbnailAtIndex(source: Ref, index: usize, options: Ref) -> Ref;
    fn CGImageDestinationCreateWithData(data: Ref, kind: Ref, count: usize, options: Ref) -> Ref;
    fn CGImageDestinationAddImage(destination: Ref, image: Ref, properties: Ref);
    fn CGImageDestinationAddImageFromSource(
        destination: Ref,
        source: Ref,
        index: usize,
        properties: Ref,
    );
    fn CGImageDestinationFinalize(destination: Ref) -> u8;
}

/// Something of the system's that is let go when this is.
struct Held(Ref);

impl Held {
    /// What a function that makes something gave, or that it is broken if
    /// it gave nothing.
    fn of(object: Ref) -> Result<Self, Refusal> {
        if object.is_null() {
            return Err(Refusal::Broken);
        }
        Ok(Self(object))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: made by a function that hands over what it makes, not
        // null (see `of`), and let go this once.
        unsafe { CFRelease(self.0) }
    }
}

/// The system's text for a name of its own.
fn name(text: &std::ffi::CStr) -> Result<Held, Refusal> {
    // SAFETY: the text ends in a zero, and is copied.
    Held::of(unsafe { CFStringCreateWithCString(std::ptr::null(), text.as_ptr(), UTF8) })
}

/// A dictionary of the system's, for how something is to be done.
fn how(entries: &[(Ref, Ref)]) -> Result<Held, Refusal> {
    let (keys, values): (Vec<Ref>, Vec<Ref>) = entries.iter().copied().unzip();
    // SAFETY: as many keys as values, all of them objects of the system's
    // that are there when this is called; the dictionary holds on to them.
    Held::of(unsafe {
        CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            keys.len() as isize,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        )
    })
}

/// A whole number out of a dictionary, if it is there and is one.
///
/// # Safety
/// `dictionary` is a dictionary and `key` one of the system's keys.
unsafe fn number(dictionary: &Held, key: Ref) -> Option<u64> {
    // SAFETY: by the caller's word; what is got belongs to the
    // dictionary, which is held, and is read as a number only if it is
    // one.
    unsafe {
        let value = CFDictionaryGetValue(dictionary.0, key);
        if value.is_null() || CFGetTypeID(value) != CFNumberGetTypeID() {
            return None;
        }
        let mut out = 0i64;
        let ok = CFNumberGetValue(value, NUMBER_I64, (&raw mut out).cast());
        (ok != 0).then_some(out).and_then(|n| u64::try_from(n).ok())
    }
}

/// What is known of one picture in a file before it is decoded.
struct Page {
    index: usize,
    width: u64,
    height: u64,
    /// How it is to be turned to be the right way up: 1, as it lies.
    turn: u64,
    see_through: bool,
}

/// A picture as Claude Code takes one from a file: the largest in
/// `bytes` (a program may put the same picture there twice, for a display
/// of either sharpness), written out again as a PNG; or as a JPEG if it is
/// a photograph from a camera or a phone, a HEIC with nothing
/// see-through in it, which would be ten times as large as a PNG. Gives
/// the bytes and the system's name for the kind.
pub fn converted(bytes: &[u8]) -> Result<(Vec<u8>, &'static str), Refusal> {
    let kind = kind_of(bytes).ok_or(Refusal::NotPicture)?;
    let length = isize::try_from(bytes.len()).map_err(|_| Refusal::Broken)?;
    objc2::rc::autoreleasepool(|_| {
        // SAFETY: every object asked something of is held here and not
        // null; the bytes are copied; what a property's value is is asked
        // before it is read; and what is read of the data written is read
        // while that is held.
        unsafe {
            let data = Held::of(CFDataCreate(std::ptr::null(), bytes.as_ptr(), length))?;
            let unkept = how(&[(kCGImageSourceShouldCache, kCFBooleanFalse)])?;
            let source = Held::of(CGImageSourceCreateWithData(data.0, unkept.0))?;
            // What the system takes it for is what it would decode it as,
            // whatever it begins as.
            let taken_for = CGImageSourceGetType(source.0);
            let known = !taken_for.is_null()
                && DECODED.iter().any(|kind| {
                    std::ffi::CString::new(*kind)
                        .ok()
                        .and_then(|kind| name(&kind).ok())
                        .is_some_and(|kind| CFEqual(kind.0, taken_for) != 0)
                });
            if !known {
                return Err(Refusal::NotPicture);
            }
            let page = |index: usize| -> Option<Page> {
                let said = CGImageSourceCopyPropertiesAtIndex(source.0, index, unkept.0);
                let said = Held::of(said).ok()?;
                let alpha = CFDictionaryGetValue(said.0, kCGImagePropertyHasAlpha);
                Some(Page {
                    index,
                    width: number(&said, kCGImagePropertyPixelWidth)?,
                    height: number(&said, kCGImagePropertyPixelHeight)?,
                    turn: number(&said, kCGImagePropertyOrientation).unwrap_or(1),
                    see_through: !alpha.is_null() && CFEqual(alpha, kCFBooleanTrue) != 0,
                })
            };
            let page = (0..CGImageSourceGetCount(source.0).min(PAGES))
                .filter_map(page)
                .max_by_key(|page| {
                    // (The first of two as large.)
                    let pixels = page.width.saturating_mul(page.height);
                    (pixels, std::cmp::Reverse(page.index))
                })
                .filter(|page| page.width > 0 && page.height > 0)
                .ok_or(Refusal::Broken)?;
            if page.width.saturating_mul(page.height) > MAX_PIXELS {
                return Err(Refusal::TooManyPixels(page.width, page.height));
            }
            let photograph = kind == "public.heic" && !page.see_through;
            let (made, called) = if photograph {
                ("public.jpeg", c"public.jpeg")
            } else {
                ("public.png", c"public.png")
            };
            let written = Held::of(CFDataCreateMutable(std::ptr::null(), 0))?;
            let called = name(called)?;
            let into = Held::of(CGImageDestinationCreateWithData(
                written.0,
                called.0,
                1,
                std::ptr::null(),
            ))?;
            let quality = QUALITY;
            let quality = Held::of(CFNumberCreate(
                std::ptr::null(),
                NUMBER_F64,
                (&raw const quality).cast(),
            ))?;
            let well = how(&[(kCGImageDestinationLossyCompressionQuality, quality.0)])?;
            if page.turn <= 1 {
                CGImageDestinationAddImageFromSource(into.0, source.0, page.index, well.0);
            } else {
                // One that lies on its side is set upright: not everything
                // that reads a PNG heeds a note saying how it lies.
                let side = page.width.max(page.height) as i64;
                let side = Held::of(CFNumberCreate(
                    std::ptr::null(),
                    NUMBER_I64,
                    (&raw const side).cast(),
                ))?;
                let upright = how(&[
                    (kCGImageSourceCreateThumbnailFromImageAlways, kCFBooleanTrue),
                    (kCGImageSourceCreateThumbnailWithTransform, kCFBooleanTrue),
                    (kCGImageSourceThumbnailMaxPixelSize, side.0),
                    (kCGImageSourceShouldCache, kCFBooleanFalse),
                ])?;
                let image = Held::of(CGImageSourceCreateThumbnailAtIndex(
                    source.0, page.index, upright.0,
                ))?;
                CGImageDestinationAddImage(into.0, image.0, well.0);
            }
            if CGImageDestinationFinalize(into.0) == 0 {
                return Err(Refusal::Broken);
            }
            let (at, length) = (CFDataGetBytePtr(written.0), CFDataGetLength(written.0));
            let length = usize::try_from(length).unwrap_or(0);
            if at.is_null() || length == 0 {
                return Err(Refusal::Broken);
            }
            let made_of_it = std::slice::from_raw_parts(at, length).to_vec();
            // (What was asked for is what was written.)
            if kind_of(&made_of_it) != Some(made) {
                return Err(Refusal::Broken);
            }
            Ok((made_of_it, made))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
