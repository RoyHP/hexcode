//! Decoding a picture's bytes, by the system's own decoders (ImageIO).
//!
//! This is done in a process apart, started for the one picture, and
//! never in the app or the agent themselves: see [`super::apart`], which
//! is how either has a picture decoded.
//!
//! Nothing is added to the app for this: the frameworks are the system's,
//! and are called through the few functions declared here. A picture is
//! decoded to the size it is kept at (see [`super::MAX_SIDE`]), the
//! right way up, in sRGB, over a chequered ground where it is
//! see-through. Only its first frame is decoded.
//!
//! The pixels are taken from the system's picture into memory of the
//! app's own ([`straight`]), and not by drawing the picture: what the
//! system draws it keeps a copy of, decoded, for as long as it sees fit
//! (64 MB for each of the largest pictures kept here, twice over, up to
//! two gigabytes, which it gives up only when memory is short). Drawing
//! is still what is done with a picture the other way makes nothing of:
//! as the system scales it ([`thumbnail`]), or, for one too thin for the
//! system to scale, as it is stored ([`too_thin`]).
//!
//! The bytes may be anything: whatever the system makes nothing of comes
//! back as a refusal, and nothing here trusts a size the file states
//! beyond asking the system for a picture no larger than is kept.

mod made_over;
pub mod moving;

use std::ffi::{CStr, c_void};

pub use made_over::made_over;

use super::{MAX_PIXELS, MAX_SIDE, Pixels, Refusal, kept_side};

/// A picture decoded, ready to be drawn.
#[derive(Debug, PartialEq, Eq)]
pub struct Decoded {
    /// How large the picture is, in its own pixels, the right way up.
    pub width: u32,
    pub height: u32,
    /// How large it is kept: the same, or scaled down to the budget.
    pub kept: (u32, u32),
    /// Its pixels as kept: RGBA, a row after another from the top, with
    /// nothing see-through left in it.
    pub rgba: Pixels,
}

type Ref = *const c_void;

/// A table of the system's that is only ever pointed at.
#[repr(C)]
struct Table {
    _nothing: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

/// `kCFNumberSInt64Type`.
const NUMBER_I64: isize = 4;
/// `kCFNumberFloat64Type`.
const NUMBER_F64: isize = 6;
/// How good the small picture made for a preview is, of 1: it is looked
/// at small, and for a moment.
const PREVIEW_QUALITY: f64 = 0.7;
/// `kCGImageAlphaPremultipliedLast`: red, green, blue, then how solid.
const RGBA_PREMULTIPLIED: u32 = 1;
/// `kCGInterpolationHigh`.
const INTERPOLATION_HIGH: i32 = 3;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFAllocatorNull: Ref;
    static kCFBooleanTrue: Ref;
    static kCFBooleanFalse: Ref;
    static kCFTypeDictionaryKeyCallBacks: Table;
    static kCFTypeDictionaryValueCallBacks: Table;
    fn CFRelease(object: Ref);
    fn CFRetain(object: Ref) -> Ref;
    fn CFDataCreateWithBytesNoCopy(
        allocator: Ref,
        bytes: *const u8,
        length: isize,
        deallocator: Ref,
    ) -> Ref;
    fn CFDictionaryCreate(
        allocator: Ref,
        keys: *const Ref,
        values: *const Ref,
        count: isize,
        key_callbacks: *const Table,
        value_callbacks: *const Table,
    ) -> Ref;
    fn CFDictionaryGetValue(dictionary: Ref, key: Ref) -> Ref;
    fn CFNumberCreate(allocator: Ref, kind: isize, value: *const c_void) -> Ref;
    fn CFNumberGetValue(number: Ref, kind: isize, value: *mut c_void) -> u8;
    fn CFNumberGetTypeID() -> usize;
    fn CFDataCreateMutable(allocator: Ref, capacity: isize) -> Ref;
    fn CFDataGetBytePtr(data: Ref) -> *const u8;
    fn CFDataGetLength(data: Ref) -> isize;
    fn CFStringCreateWithCString(
        allocator: Ref,
        text: *const std::ffi::c_char,
        encoding: u32,
    ) -> Ref;
    fn CFGetTypeID(object: Ref) -> usize;
    fn CFEqual(one: Ref, other: Ref) -> u8;
    fn CFStringGetCString(
        text: Ref,
        buffer: *mut std::ffi::c_char,
        room: isize,
        encoding: u32,
    ) -> u8;
}

/// `kCFStringEncodingUTF8`.
const UTF8: u32 = 0x0800_0100;

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImageSourceCreateThumbnailFromImageAlways: Ref;
    static kCGImageSourceCreateThumbnailWithTransform: Ref;
    static kCGImageSourceThumbnailMaxPixelSize: Ref;
    static kCGImageSourceShouldCache: Ref;
    static kCGImageSourceSubsampleFactor: Ref;
    fn CGImageSourceCreateImageAtIndex(source: Ref, index: usize, options: Ref) -> Ref;
    static kCGImagePropertyPixelWidth: Ref;
    static kCGImagePropertyPixelHeight: Ref;
    static kCGImagePropertyOrientation: Ref;
    fn CGImageSourceCreateWithData(data: Ref, options: Ref) -> Ref;
    fn CGImageSourceGetType(source: Ref) -> Ref;
    fn CGImageSourceGetCount(source: Ref) -> usize;
    fn CGImageSourceCopyPropertiesAtIndex(source: Ref, index: usize, options: Ref) -> Ref;
    fn CGImageSourceCreateThumbnailAtIndex(source: Ref, index: usize, options: Ref) -> Ref;
    static kCGImageDestinationLossyCompressionQuality: Ref;
    fn CGImageDestinationCreateWithData(data: Ref, kind: Ref, count: usize, options: Ref) -> Ref;
    fn CGImageDestinationAddImage(destination: Ref, image: Ref, properties: Ref);
    fn CGImageDestinationAddImageFromSource(
        destination: Ref,
        source: Ref,
        index: usize,
        properties: Ref,
    );
    static kCGImagePropertyHasAlpha: Ref;
    static kCGImagePropertyDepth: Ref;
    static kCGImagePropertyColorModel: Ref;
    static kCGImagePropertyColorModelGray: Ref;
    fn CGImageDestinationFinalize(destination: Ref) -> u8;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: Ref;
    fn CGImageGetWidth(image: Ref) -> usize;
    fn CGImageGetHeight(image: Ref) -> usize;
    fn CGImageGetAlphaInfo(image: Ref) -> u32;
    fn CGDataProviderCreateWithData(
        info: *mut c_void,
        data: *const c_void,
        size: usize,
        release: *const c_void,
    ) -> Ref;
    fn CGImageCreate(
        width: usize,
        height: usize,
        bits_per_component: usize,
        bits_per_pixel: usize,
        bytes_per_row: usize,
        space: Ref,
        bitmap_info: u32,
        provider: Ref,
        decode: *const f64,
        interpolated: bool,
        intent: i32,
    ) -> Ref;
    fn CGColorSpaceCreateWithName(name: Ref) -> Ref;
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: Ref,
        bitmap_info: u32,
    ) -> Ref;
    fn CGContextSetInterpolationQuality(context: Ref, quality: i32);
    fn CGContextDrawImage(context: Ref, rect: CGRect, image: Ref);
}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

/// `vImage_Buffer`: pixels somewhere, so many rows of so many.
#[repr(C)]
struct Buffer {
    data: *mut c_void,
    height: usize,
    width: usize,
    row_bytes: usize,
}

/// `vImage_CGImageFormat`: how pixels are laid out and in what colours.
#[repr(C)]
struct Format {
    bits_per_component: u32,
    bits_per_pixel: u32,
    space: Ref,
    bitmap_info: u32,
    version: u32,
    decode: *const f64,
    intent: i32,
}

/// `kvImageNoAllocate`: the pixels go where the caller says.
const INTO_WHAT_IS_GIVEN: u32 = 512;
/// `kvImageHighQualityResampling`.
const SCALED_WELL: u32 = 32;
/// `kCGImageAlphaNoneSkipLast`: red, green, blue, and a byte of nothing.
const RGBX: u32 = 5;

#[link(name = "Accelerate", kind = "framework")]
unsafe extern "C" {
    fn vImageBuffer_InitWithCGImage(
        buffer: *mut Buffer,
        format: *mut Format,
        ground: *const f64,
        image: Ref,
        flags: u32,
    ) -> isize;
    fn vImageScale_ARGB8888(
        from: *const Buffer,
        to: *const Buffer,
        room: *mut c_void,
        flags: u32,
    ) -> isize;
}

/// What the system's functions set aside to let go later is let go when
/// this is: a thread of the app's own has nothing else that does it,
/// and a decoded picture is tens of megabytes to be left lying.
struct Pool(*mut c_void);

impl Pool {
    fn new() -> Self {
        // SAFETY: takes nothing; what it gives is handed back once, by
        // `drop`, on the thread that got it (a `Pool` is not `Send`).
        Self(unsafe { objc_autoreleasePoolPush() })
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        // SAFETY: what `new` got, on its thread, this once.
        unsafe { objc_autoreleasePoolPop(self.0) }
    }
}

/// Something of the system's that is let go when this is.
struct Held(Ref);

impl Held {
    /// What a function that makes something gave: nothing, if it gave
    /// nothing. (Nothing is then held for so much as a moment: letting
    /// go of nothing, `CFRelease` of null, ends the process.)
    fn of(object: Ref) -> Option<Self> {
        if object.is_null() {
            return None;
        }
        Some(Self(object))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: made by a function that hands over what it makes, not
        // null (see `of`), and let go this once.
        unsafe { CFRelease(self.0) }
    }
}

/// A whole number out of a dictionary of the system's, if it is there
/// and is one.
///
/// # Safety
/// `dictionary` is a dictionary and `key` one of the system's keys.
unsafe fn number(dictionary: Ref, key: Ref) -> Option<i64> {
    // SAFETY: by the caller's word; what is got belongs to the
    // dictionary, and is only read while that is held.
    let value = unsafe { CFDictionaryGetValue(dictionary, key) };
    if value.is_null() {
        return None;
    }
    // SAFETY: `value` is an object of the system's, and is asked only
    // what kind it is; only if it is a number is it read as one, into
    // the kind asked for.
    unsafe {
        if CFGetTypeID(value) != CFNumberGetTypeID() {
            return None;
        }
        let mut out = 0i64;
        let ok = CFNumberGetValue(value, NUMBER_I64, (&raw mut out).cast());
        (ok != 0).then_some(out)
    }
}

/// What the system takes a picture's bytes for: its name for the kind
/// (`public.png`...), if it takes them for anything.
///
/// # Safety
/// `source` is an image source.
unsafe fn kind(source: Ref) -> Option<String> {
    // SAFETY: by the caller's word; the name belongs to the source, and
    // is copied out here while that is held.
    unsafe {
        let name = CGImageSourceGetType(source);
        if name.is_null() {
            return None;
        }
        let mut text = [0u8; 128];
        if CFStringGetCString(name, text.as_mut_ptr().cast(), text.len() as isize, UTF8) == 0 {
            return None;
        }
        let end = text.iter().position(|byte| *byte == 0)?;
        std::str::from_utf8(&text[..end]).ok().map(str::to_owned)
    }
}

/// The ground a see-through picture is shown over: squares of two
/// greys, so that what is see-through is seen to be, and a picture of
/// any colour stands out from it.
const SQUARE: usize = 8;
const GREYS: [u8; 2] = [0x9a, 0x6c];

/// The grey of the ground at a pixel.
fn ground_at(x: usize, y: usize) -> u8 {
    GREYS[(x / SQUARE + y / SQUARE) % 2]
}

/// The ground alone, as large as a picture: what one is drawn over.
fn chequered(width: usize, height: usize) -> Option<Pixels> {
    let mut ground = Pixels::new(width * height * 4)?;
    for (at, pixel) in ground.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let grey = ground_at(at % width, at / width);
        *pixel = [grey, grey, grey, 0xff];
    }
    Some(ground)
}

/// A picture's bytes opened by the system: what both decoding and
/// making a preview begin with.
struct Source {
    /// How large the picture is, the right way up.
    width: u64,
    height: u64,
    /// Which way up it is stored, as the system numbers the eight ways
    /// (1 is the right way up; from 5 on it lies on its side).
    turn: i64,
    /// Which of its pictures is decoded: the first, but for one that moves
    /// (see [`moving`]).
    frame: usize,
    source: Held,
    /// (What the source was made over, held for as long as it is.)
    _data: Held,
}

/// Open a picture's bytes. Nothing of a kind that is not shown, and
/// nothing that states more pixels than are decoded.
///
/// # Safety
/// `bytes` outlives what is returned.
unsafe fn source(bytes: &[u8]) -> Result<Source, Refusal> {
    if bytes.is_empty() || isize::try_from(bytes.len()).is_err() {
        return Err(Refusal::Broken);
    }
    #[cfg(test)]
    if !super::may_be_tested(super::kind_of(bytes)) {
        return Err(Refusal::Broken);
    }
    // SAFETY: the system's functions are called as they are declared,
    // with what they made or with null where they take nothing; each
    // thing made is held for as long as what was made from it, and
    // `bytes` outlives the data made over it by the caller's word (the
    // data is told not to free it).
    unsafe {
        let data = Held::of(CFDataCreateWithBytesNoCopy(
            std::ptr::null(),
            bytes.as_ptr(),
            bytes.len() as isize,
            kCFAllocatorNull,
        ))
        .ok_or(Refusal::Broken)?;
        let source = Held::of(CGImageSourceCreateWithData(data.0, std::ptr::null()))
            .ok_or(Refusal::Broken)?;
        // Only the kinds that are shown are decoded: what the system
        // takes the bytes for is what it would decode them as, whatever
        // they are called and however they begin.
        if !kind(source.0).is_some_and(|kind| super::DECODED.contains(&kind.as_str())) {
            return Err(Refusal::Broken);
        }
        if CGImageSourceGetCount(source.0) == 0 {
            return Err(Refusal::Broken);
        }
        // How large it says it is, and which way up: to refuse one too
        // large before any of it is decoded.
        let stated = Held::of(CGImageSourceCopyPropertiesAtIndex(
            source.0,
            0,
            std::ptr::null(),
        ))
        .and_then(|properties| {
            let width = number(properties.0, kCGImagePropertyPixelWidth)?;
            let height = number(properties.0, kCGImagePropertyPixelHeight)?;
            let turn = number(properties.0, kCGImagePropertyOrientation).unwrap_or(1);
            let (width, height) = (u64::try_from(width).ok()?, u64::try_from(height).ok()?);
            Some(if turn >= 5 {
                (height, width, turn)
            } else {
                (width, height, turn)
            })
        });
        let (width, height, turn) = stated.ok_or(Refusal::Broken)?;
        if width == 0 || height == 0 {
            return Err(Refusal::Broken);
        }
        if width.saturating_mul(height) > MAX_PIXELS
            || width > u64::from(u32::MAX)
            || height > u64::from(u32::MAX)
        {
            return Err(Refusal::TooManyPixels(width, height));
        }
        Ok(Source {
            width,
            height,
            turn,
            frame: 0,
            source,
            _data: data,
        })
    }
}

/// The system's own picture of a source, no larger than `side` on its
/// longer side and the right way up: what is drawn, where the pixels
/// cannot be had [`straight`]. Never more than the first frame.
///
/// # Safety
/// `from` is a source [`source`] gave.
unsafe fn thumbnail(from: &Source, side: u32) -> Result<Held, Refusal> {
    // SAFETY: as in `source`.
    unsafe {
        let most = side.clamp(1, MAX_SIDE);
        let side = i64::from(kept_side(from.width, from.height, most));
        let side = Held::of(CFNumberCreate(
            std::ptr::null(),
            NUMBER_I64,
            (&raw const side).cast(),
        ))
        .ok_or(Refusal::Broken)?;
        let keys = [
            kCGImageSourceCreateThumbnailFromImageAlways,
            kCGImageSourceCreateThumbnailWithTransform,
            kCGImageSourceThumbnailMaxPixelSize,
        ];
        let values = [kCFBooleanTrue, kCFBooleanTrue, side.0];
        let options = Held::of(CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            keys.len() as isize,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        ))
        .ok_or(Refusal::Broken)?;
        let image = Held::of(CGImageSourceCreateThumbnailAtIndex(
            from.source.0,
            from.frame,
            options.0,
        ))
        .ok_or(Refusal::Broken)?;
        let (kept_w, kept_h) = (CGImageGetWidth(image.0), CGImageGetHeight(image.0));
        let most = most as usize;
        if kept_w == 0 || kept_h == 0 || kept_w > most || kept_h > most {
            return Err(Refusal::Broken);
        }
        Ok(image)
    }
}

/// A picture's pixels in memory of the app's own: RGBA in sRGB, a row
/// after another from the top, the right way up, each colour already
/// weighted by how solid the pixel is.
struct Plain {
    pixels: Pixels,
    width: usize,
    height: usize,
}

/// Whether a picture is so long and thin that with `longest` pixels on
/// its longer side, scaled or not, its shorter one comes to two or less.
/// The system makes nothing of some of those (a HEIC's sides it takes to
/// even numbers, and none may be left; older systems do so even where
/// there is nothing to scale), so [`thumbnail`] is no way to have one.
fn too_thin(from: &Source, longest: usize) -> bool {
    let (longer, shorter) = (from.width.max(from.height), from.width.min(from.height));
    let longest = (longest as u64).min(longer);
    shorter.saturating_mul(longest) <= longer.saturating_mul(2)
}

/// Whether nothing came of the system's picture, though no more was said
/// of it: one that is solid all over and left no mark in `pixels` was not
/// decoded.
///
/// # Safety
/// `image` is a picture of the system's.
unsafe fn left_no_mark(image: Ref, pixels: &Pixels) -> bool {
    // SAFETY: by the caller's word.
    let solid = unsafe { solid(image) };
    solid && (pixels.as_chunks::<4>().0.iter()).all(|pixel| pixel[3] == 0)
}

/// Whether a picture says that it is solid all over (0, 5 and 6), and not
/// how solid each pixel is (1 to 4, and 7).
///
/// # Safety
/// `image` is a picture of the system's.
unsafe fn solid(image: Ref) -> bool {
    // SAFETY: by the caller's word.
    matches!(unsafe { CGImageGetAlphaInfo(image) }, 0 | 5 | 6)
}

/// The system's picture, `width` by `height`, as pixels in memory of the
/// app's own, by drawing it as large as it is. None if nothing came of
/// it.
///
/// # Safety
/// `image` is a picture of the system's, of that size.
unsafe fn drawn_whole(image: Ref, width: usize, height: usize) -> Option<Pixels> {
    let nothing = Pixels::new(width * height * 4)?;
    // SAFETY: by the caller's word; there are four bytes to each pixel.
    let pixels = unsafe { drawn(image, nothing) }.ok()?;
    // SAFETY: by the caller's word.
    (!unsafe { left_no_mark(image, &pixels) }).then_some(pixels)
}

/// A source's pixels, no larger than `side` on the longer side, taken
/// straight from the system's decoder and scaled and turned here. None
/// where the system will not hand them over so, or says anything of
/// the picture that does not agree with what it said before: the
/// picture is then drawn ([`thumbnail`]). One too thin for that is drawn
/// here ([`drawn_whole`]), and scaled as the others are.
///
/// # Safety
/// `from` is a source [`source`] gave.
unsafe fn straight(from: &Source, side: u32) -> Option<Plain> {
    // SAFETY: the system's functions are called as they are declared,
    // on what they made; the buffers handed to them are the pixels'
    // own, as large as they are said to be, and outlive the calls.
    unsafe {
        let most = side.clamp(1, MAX_SIDE);
        let longest = kept_side(from.width, from.height, most) as usize;
        // A large picture is asked for at a half, a quarter or an
        // eighth where that is still no smaller than is kept: the
        // decoders that can then never make the whole of it. (One that
        // cannot gives the whole, which is scaled below.)
        let stated = from.width.max(from.height);
        let by = [8i64, 4, 2]
            .into_iter()
            .find(|by| stated / by.unsigned_abs() >= longest as u64);
        let by = match by {
            Some(by) => Some(Held::of(CFNumberCreate(
                std::ptr::null(),
                NUMBER_I64,
                (&raw const by).cast(),
            ))?),
            None => None,
        };
        let keys = [kCGImageSourceShouldCache, kCGImageSourceSubsampleFactor];
        let values = [
            kCFBooleanFalse,
            by.as_ref().map_or(std::ptr::null(), |by| by.0),
        ];
        let options = Held::of(CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            if by.is_some() { 2 } else { 1 },
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        ))?;
        let image = CGImageSourceCreateImageAtIndex(from.source.0, from.frame, options.0);
        let image = Held::of(image)?;
        let (width, height) = (CGImageGetWidth(image.0), CGImageGetHeight(image.0));
        if width == 0 || height == 0 || (width as u64).saturating_mul(height as u64) > MAX_PIXELS {
            return None;
        }
        // (It is as it is stored, not yet turned: of the shape that
        // was stated, or this is not the way to take it.)
        let (stored_w, stored_h) = if from.turn >= 5 {
            (from.height, from.width)
        } else {
            (from.width, from.height)
        };
        let (across, down) = (width as u64 * stored_h, height as u64 * stored_w);
        if across.abs_diff(down) > stored_w + stored_h {
            return None;
        }
        let mut whole = Pixels::new(width * height * 4)?;
        let space = Held::of(CGColorSpaceCreateWithName(kCGColorSpaceSRGB))?;
        let mut format = Format {
            bits_per_component: 8,
            bits_per_pixel: 32,
            space: space.0,
            bitmap_info: RGBA_PREMULTIPLIED,
            version: 0,
            decode: std::ptr::null(),
            intent: 0,
        };
        let mut all = Buffer {
            data: whole.as_mut_ptr().cast(),
            height,
            width,
            row_bytes: width * 4,
        };
        let failed = vImageBuffer_InitWithCGImage(
            &raw mut all,
            &raw mut format,
            std::ptr::null(),
            image.0,
            INTO_WHAT_IS_GIVEN,
        );
        if failed != 0
            || (all.width, all.height, all.row_bytes) != (width, height, width * 4)
            || left_no_mark(image.0, &whole)
        {
            // (The pixels of some are not to be had so: a HEIC's of ten
            // bits to the colour. And where the system could not reach
            // what it decodes with, it does not always say so.)
            if !too_thin(from, longest) {
                return None;
            }
            drop(whole);
            whole = drawn_whole(image.0, width, height)?;
            all = Buffer {
                data: whole.as_mut_ptr().cast(),
                height,
                width,
                row_bytes: width * 4,
            };
        }
        drop(image);
        let longer = width.max(height);
        if longer <= longest {
            return upright(whole, width, height, from.turn);
        }
        let scaled = |side: usize| ((side * longest + longer / 2) / longer).max(1);
        let (small_w, small_h) = (scaled(width), scaled(height));
        let mut small = Pixels::new(small_w * small_h * 4)?;
        let to = Buffer {
            data: small.as_mut_ptr().cast(),
            height: small_h,
            width: small_w,
            row_bytes: small_w * 4,
        };
        let failed = vImageScale_ARGB8888(
            &raw const all,
            &raw const to,
            std::ptr::null_mut(),
            SCALED_WELL,
        );
        if failed != 0 {
            return None;
        }
        drop(whole);
        upright(small, small_w, small_h, from.turn)
    }
}

/// Pixels as they are stored, turned the right way up: `turn` is which
/// of the eight ways they lie, as the system numbers them.
fn upright(pixels: Pixels, width: usize, height: usize, turn: i64) -> Option<Plain> {
    if pixels.len() != width * height * 4 {
        return None;
    }
    if !(2..=8).contains(&turn) {
        return Some(Plain {
            pixels,
            width,
            height,
        });
    }
    let (w, h) = (width, height);
    let (turned_w, turned_h) = if turn >= 5 { (h, w) } else { (w, h) };
    let mut turned = Pixels::new(turned_w * turned_h * 4)?;
    let stored = pixels.as_chunks::<4>().0;
    for (at, pixel) in turned.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (at % turned_w, at / turned_w);
        // Where in what is stored the pixel at (x, y) is.
        let (from_x, from_y) = match turn {
            2 => (w - 1 - x, y),
            3 => (w - 1 - x, h - 1 - y),
            4 => (x, h - 1 - y),
            5 => (y, x),
            6 => (y, h - 1 - x),
            7 => (w - 1 - y, h - 1 - x),
            _ => (w - 1 - y, x),
        };
        *pixel = stored[from_y * w + from_x];
    }
    Some(Plain {
        pixels: turned,
        width: turned_w,
        height: turned_h,
    })
}

/// A picture's pixels over the chequered ground: nothing see-through
/// is left in them.
fn grounded(mut plain: Plain) -> Pixels {
    let width = plain.width.max(1);
    for (at, pixel) in plain.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let solid = u32::from(pixel[3]);
        if solid == 255 {
            continue;
        }
        let grey = u32::from(ground_at(at % width, at / width));
        let under = (grey * (255 - solid) + 127) / 255;
        for colour in &mut pixel[..3] {
            *colour = (u32::from(*colour) + under).min(255) as u8;
        }
        pixel[3] = 255;
    }
    plain.pixels
}

/// Decode a picture's bytes: see the top of this file. Never more than
/// its first frame, and never larger than the budget.
#[cfg(test)]
pub fn decode(bytes: &[u8]) -> Result<Decoded, Refusal> {
    decode_to(bytes, MAX_SIDE)
}

/// Decode a picture's bytes to no more than `side` pixels on its longer
/// side (and never more than the budget): as [`decode`], for a picture
/// that is only to be shown small.
pub fn decode_to(bytes: &[u8], side: u32) -> Result<Decoded, Refusal> {
    decoded(bytes, side, true)
}

/// As [`decode_to`]; `straight` is whether the pixels are taken from
/// the system's decoder where they can be (they are: a test says no, to
/// hold the two ways to the same picture).
fn decoded(bytes: &[u8], side: u32, straight_first: bool) -> Result<Decoded, Refusal> {
    let _pool = Pool::new();
    // SAFETY: `bytes` outlives what is opened of it, which goes when
    // this returns.
    unsafe { decoded_from(&source(bytes)?, side, straight_first) }
}

/// The same, of one that has been opened: the picture its `frame` says.
///
/// # Safety
/// `from` is a source [`source`] gave.
unsafe fn decoded_from(from: &Source, side: u32, straight_first: bool) -> Result<Decoded, Refusal> {
    let _pool = Pool::new();
    // SAFETY: by the caller's word; the system's functions are called as
    // they are declared, on what `source` made, and the context that draws
    // into the pixels goes before the pixels are given back.
    unsafe {
        let (width, height) = (from.width as u32, from.height as u32);
        if straight_first && let Some(plain) = straight(from, side) {
            return Ok(Decoded {
                width,
                height,
                kept: (plain.width as u32, plain.height as u32),
                rgba: grounded(plain),
            });
        }
        let image = thumbnail(from, side)?;
        let (kept_w, kept_h) = (CGImageGetWidth(image.0), CGImageGetHeight(image.0));
        // (One that is solid all over needs no ground, and is drawn on
        // nothing: that it left no mark is then seen, and said, and not
        // shown as a picture of the ground.)
        let ground = if solid(image.0) {
            Pixels::new(kept_w * kept_h * 4)
        } else {
            chequered(kept_w, kept_h)
        };
        let rgba = drawn(image.0, ground.ok_or(Refusal::Broken)?)?;
        if left_no_mark(image.0, &rgba) {
            return Err(Refusal::Broken);
        }
        Ok(Decoded {
            width,
            height,
            kept: (kept_w as u32, kept_h as u32),
            rgba,
        })
    }
}

/// A picture drawn over a ground as large as it is (RGBA, a row after
/// another from the top): the ground, with the picture on it.
///
/// # Safety
/// `image` is a picture of the system's, and `ground` holds four bytes
/// for each of its pixels.
unsafe fn drawn(image: Ref, mut ground: Pixels) -> Result<Pixels, Refusal> {
    // SAFETY: by the caller's word; the context that draws into the
    // ground goes before the ground is given back.
    unsafe {
        let (width, height) = (CGImageGetWidth(image), CGImageGetHeight(image));
        if ground.len() != width * height * 4 {
            return Err(Refusal::Broken);
        }
        let space =
            Held::of(CGColorSpaceCreateWithName(kCGColorSpaceSRGB)).ok_or(Refusal::Broken)?;
        let context = Held::of(CGBitmapContextCreate(
            ground.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            space.0,
            RGBA_PREMULTIPLIED,
        ))
        .ok_or(Refusal::Broken)?;
        CGContextSetInterpolationQuality(context.0, INTERPOLATION_HIGH);
        let all = CGRect {
            origin: CGPoint { x: 0.0, y: 0.0 },
            size: CGSize {
                width: width as f64,
                height: height as f64,
            },
        };
        CGContextDrawImage(context.0, all, image);
        drop(context);
        Ok(ground)
    }
}

/// A small picture made of a picture's bytes, for a preview: see
/// [`made_small`]. This is what is sent from another machine for a
/// preview, in the place of the file. None where the file itself is as
/// small as what would be made of it: then it is the file that is sent.
pub fn preview(bytes: &[u8], side: u32) -> Result<Option<Vec<u8>>, Refusal> {
    let small = made_small(bytes, side)?;
    // (No smaller than the file: the file will do, and is the picture as
    // it is.)
    Ok((small.len() < bytes.len()).then_some(small))
}

/// A picture made small: no more than `side` pixels on its longer side,
/// the right way up, written out again as a file of its own (a PNG if it
/// is see-through anywhere, and otherwise a JPEG).
pub fn made_small(bytes: &[u8], side: u32) -> Result<Vec<u8>, Refusal> {
    let _pool = Pool::new();
    // SAFETY: as in `decoded`; the pixels a picture is made over
    // outlive it (`plain` is let go after `image`); the text handed
    // over as the kind's name ends in a zero, and what is read of the
    // data written is read while the data is held.
    unsafe {
        let from = source(bytes)?;
        let plain = straight(&from, side);
        let (image, see_through) = match &plain {
            Some(plain) => {
                // (Most screenshots may be see-through and are not
                // anywhere: those go as JPEGs, a fraction of the size.)
                let pixels = plain.pixels.as_chunks::<4>().0;
                let see_through = pixels.iter().any(|pixel| pixel[3] != 255);
                let space = Held::of(CGColorSpaceCreateWithName(kCGColorSpaceSRGB))
                    .ok_or(Refusal::Broken)?;
                let provider = Held::of(CGDataProviderCreateWithData(
                    std::ptr::null_mut(),
                    plain.pixels.as_ptr().cast(),
                    plain.pixels.len(),
                    std::ptr::null(),
                ))
                .ok_or(Refusal::Broken)?;
                let image = Held::of(CGImageCreate(
                    plain.width,
                    plain.height,
                    8,
                    32,
                    plain.width * 4,
                    space.0,
                    if see_through {
                        RGBA_PREMULTIPLIED
                    } else {
                        RGBX
                    },
                    provider.0,
                    std::ptr::null(),
                    false,
                    0,
                ))
                .ok_or(Refusal::Broken)?;
                (image, see_through)
            }
            None => {
                let image = thumbnail(&from, side)?;
                // (Whether one that may be see-through is, anywhere, is
                // found out by drawing it on nothing; and whether there is
                // anything in one that may not be.)
                let (width, height) = (CGImageGetWidth(image.0), CGImageGetHeight(image.0));
                let nothing = Pixels::new(width * height * 4).ok_or(Refusal::Broken)?;
                let on_nothing = drawn(image.0, nothing)?;
                if left_no_mark(image.0, &on_nothing) {
                    return Err(Refusal::Broken);
                }
                let pixels = on_nothing.as_chunks::<4>().0;
                let see_through = !solid(image.0) && pixels.iter().any(|pixel| pixel[3] != 255);
                (image, see_through)
            }
        };
        let name = if see_through {
            c"public.png"
        } else {
            c"public.jpeg"
        };
        written(name, PREVIEW_QUALITY, |into, how| {
            CGImageDestinationAddImage(into, image.0, how);
        })
    }
}

/// A picture written out as a file of the kind the system calls `name`,
/// pressed as well as `quality` says (of 1) if it is a kind that is. `add`
/// puts the picture in: it is told where to, and how.
///
/// # Safety
/// `add` puts in a picture of the system's, by a function that takes these
/// two.
unsafe fn written(
    name: &CStr,
    quality: f64,
    add: impl FnOnce(Ref, Ref),
) -> Result<Vec<u8>, Refusal> {
    // SAFETY: as in `source`; the name ends in a zero, and what is read of
    // the data written is read while the data is held.
    unsafe {
        let kind = CFStringCreateWithCString(std::ptr::null(), name.as_ptr(), UTF8);
        let kind = Held::of(kind).ok_or(Refusal::Broken)?;
        let written = Held::of(CFDataCreateMutable(std::ptr::null(), 0)).ok_or(Refusal::Broken)?;
        let destination = Held::of(CGImageDestinationCreateWithData(
            written.0,
            kind.0,
            1,
            std::ptr::null(),
        ))
        .ok_or(Refusal::Broken)?;
        let quality = Held::of(CFNumberCreate(
            std::ptr::null(),
            NUMBER_F64,
            (&raw const quality).cast(),
        ))
        .ok_or(Refusal::Broken)?;
        let how = dictionary(&[(kCGImageDestinationLossyCompressionQuality, quality.0)])?;
        add(destination.0, how.0);
        if CGImageDestinationFinalize(destination.0) == 0 {
            return Err(Refusal::Broken);
        }
        let (at, len) = (CFDataGetBytePtr(written.0), CFDataGetLength(written.0));
        if at.is_null() || len <= 0 {
            return Err(Refusal::Broken);
        }
        Ok(std::slice::from_raw_parts(at, len as usize).to_vec())
    }
}

/// A dictionary of the system's, for how something is to be done.
///
/// # Safety
/// The keys and values are objects of the system's.
unsafe fn dictionary(entries: &[(Ref, Ref)]) -> Result<Held, Refusal> {
    let (keys, values): (Vec<Ref>, Vec<Ref>) = entries.iter().copied().unzip();
    // SAFETY: as many keys as values, by the caller's word objects of the
    // system's; the dictionary holds on to them.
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
    .ok_or(Refusal::Broken)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A PNG of the given size, each pixel as `pixel` has it (RGBA).
    pub(crate) fn png(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                pixels.extend(pixel(x, y));
            }
        }
        let mut writer = encoder.write_header().expect("a PNG header");
        writer.write_image_data(&pixels).expect("PNG pixels");
        drop(writer);
        out
    }

    fn pixel(picture: &Decoded, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * picture.kept.0 + x) * 4) as usize;
        [
            picture.rgba[at],
            picture.rgba[at + 1],
            picture.rgba[at + 2],
            picture.rgba[at + 3],
        ]
    }

    fn near(a: [u8; 4], b: [u8; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3)
    }

    #[test]
    fn a_picture_is_decoded_the_right_way_up_in_its_own_colours() {
        // Red on the left, blue on the right; the top row green.
        let bytes = png(6, 4, |x, y| match (x, y) {
            (_, 0) => [0, 255, 0, 255],
            (x, _) if x < 3 => [255, 0, 0, 255],
            _ => [0, 0, 255, 255],
        });
        let picture = decode(&bytes).expect("a picture");
        assert_eq!((picture.width, picture.height), (6, 4));
        assert_eq!(picture.kept, (6, 4));
        assert_eq!(picture.rgba.len(), 6 * 4 * 4);
        assert!(near(pixel(&picture, 0, 0), [0, 255, 0, 255]));
        assert!(near(pixel(&picture, 5, 0), [0, 255, 0, 255]));
        assert!(near(pixel(&picture, 0, 3), [255, 0, 0, 255]));
        assert!(near(pixel(&picture, 5, 3), [0, 0, 255, 255]));
    }

    #[test]
    fn what_is_see_through_shows_the_chequered_ground_and_nothing_stays_see_through() {
        let bytes = png(32, 32, |x, _| {
            if x < 16 {
                [0, 0, 0, 0]
            } else {
                [200, 100, 50, 255]
            }
        });
        let picture = decode(&bytes).expect("a picture");
        assert!(picture.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        // Two greys on the see-through half, the picture's colour on the
        // other.
        let (a, b) = (pixel(&picture, 2, 2), pixel(&picture, 10, 2));
        assert!(a[0] == a[1] && a[1] == a[2] && b[0] == b[1] && b[1] == b[2]);
        assert_ne!(a, b);
        assert!(near(pixel(&picture, 24, 24), [200, 100, 50, 255]));
    }

    /// A picture written again as a TIFF that says which way up it
    /// lies (the pixels stay as they are: only the word is added).
    fn lying(picture: &[u8], turn: i64) -> Vec<u8> {
        // SAFETY: the system's functions are called as they are
        // declared, on what they made, each held until this returns.
        unsafe {
            let from = source(picture).expect("a picture");
            let image = Held::of(CGImageSourceCreateImageAtIndex(
                from.source.0,
                0,
                std::ptr::null(),
            ))
            .expect("its picture");
            let kind = Held::of(CFStringCreateWithCString(
                std::ptr::null(),
                c"public.tiff".as_ptr(),
                UTF8,
            ))
            .expect("a name");
            let written = Held::of(CFDataCreateMutable(std::ptr::null(), 0)).expect("data");
            let destination = Held::of(CGImageDestinationCreateWithData(
                written.0,
                kind.0,
                1,
                std::ptr::null(),
            ))
            .expect("somewhere to write");
            let turn = Held::of(CFNumberCreate(
                std::ptr::null(),
                NUMBER_I64,
                (&raw const turn).cast(),
            ))
            .expect("a number");
            let keys = [kCGImagePropertyOrientation];
            let values = [turn.0];
            let how = Held::of(CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                1,
                &raw const kCFTypeDictionaryKeyCallBacks,
                &raw const kCFTypeDictionaryValueCallBacks,
            ))
            .expect("a dictionary");
            CGImageDestinationAddImage(destination.0, image.0, how.0);
            assert_ne!(CGImageDestinationFinalize(destination.0), 0);
            let (at, len) = (CFDataGetBytePtr(written.0), CFDataGetLength(written.0));
            std::slice::from_raw_parts(at, len as usize).to_vec()
        }
    }

    #[test]
    fn the_pixels_taken_straight_are_the_picture_as_it_is_drawn_whichever_way_up() {
        // Every pixel its own colour, and nothing the same turned over.
        let stored = png(6, 4, |x, y| {
            [40 * x as u8, 60 * y as u8, 200 - 30 * x as u8, 255]
        });
        for turn in 1..=8 {
            let bytes = lying(&stored, turn);
            let taken = decoded(&bytes, MAX_SIDE, true).expect("taken straight");
            let drawn = decoded(&bytes, MAX_SIDE, false).expect("drawn");
            let on_its_side = turn >= 5;
            let size = if on_its_side { (4, 6) } else { (6, 4) };
            assert_eq!((taken.width, taken.height), size, "turn {turn}");
            assert_eq!(taken.kept, size, "turn {turn}");
            assert_eq!(
                (drawn.width, drawn.height, drawn.kept),
                (size.0, size.1, size)
            );
            for y in 0..size.1 {
                for x in 0..size.0 {
                    let (a, b) = (pixel(&taken, x, y), pixel(&drawn, x, y));
                    assert!(near(a, b), "turn {turn} at {x},{y}: {a:?} and {b:?}");
                }
            }
            // (And not by both being wrong the same way: the corner
            // stored first is where each way up puts it.)
            let first = [0, 0, 200, 255];
            let (right, bottom) = (size.0 - 1, size.1 - 1);
            let corner = match turn {
                1 | 5 => (0, 0),
                2 | 6 => (right, 0),
                3 | 7 => (right, bottom),
                _ => (0, bottom),
            };
            let found = pixel(&taken, corner.0, corner.1);
            assert!(near(found, first), "turn {turn}: {found:?}");
        }
        // See-through over the ground, the same both ways; and a large
        // one scaled to the same size both ways.
        let half = png(32, 24, |x, y| [200, 40, 10 * (y as u8 % 20), 8 * x as u8]);
        let (taken, drawn) = (
            decoded(&half, MAX_SIDE, true).expect("taken straight"),
            decoded(&half, MAX_SIDE, false).expect("drawn"),
        );
        for y in 0..24 {
            for x in 0..32 {
                let (a, b) = (pixel(&taken, x, y), pixel(&drawn, x, y));
                assert!(near(a, b), "at {x},{y}: {a:?} and {b:?}");
                assert_eq!(a[3], 255);
            }
        }
        let large = lying(&png(700, 300, |x, _| [x as u8, 9, 9, 255]), 6);
        let (taken, drawn) = (
            decoded(&large, 100, true).expect("taken straight"),
            decoded(&large, 100, false).expect("drawn"),
        );
        assert_eq!((taken.width, taken.height), (300, 700));
        assert_eq!(taken.kept, drawn.kept);
        assert_eq!(taken.kept.1, 100);
        // (The ways up themselves, with nothing of the system's.)
        let mut six = Pixels::new(6 * 4).expect("memory");
        six.copy_from_slice(&[
            1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, //
            4, 4, 4, 4, 5, 5, 5, 5, 6, 6, 6, 6,
        ]);
        let turned = upright(six, 3, 2, 6).expect("turned");
        assert_eq!((turned.width, turned.height), (2, 3));
        let firsts: Vec<u8> = turned
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[0])
            .collect();
        assert_eq!(firsts, [4, 1, 5, 2, 6, 3]);
        assert!(upright(Pixels::new(8).expect("memory"), 3, 2, 6).is_none());
    }

    /// Run a test in a process of its own, for what might end the
    /// process: that is then this test failing, and not the end of the
    /// whole run. Returns whether this is that process, and the test is
    /// to be done here. `name` is the test's.
    fn alone(name: &str) -> bool {
        alone_in(module_path!(), name)
    }

    /// As [`alone`], for a test in another file: `module` is the test's.
    pub(crate) fn alone_in(module: &str, name: &str) -> bool {
        const TOLD: &str = "HEXCODE_TEST_ALONE";
        if std::env::var(TOLD).is_ok_and(|told| told == name) {
            return true;
        }
        let path = format!("{module}::{name}");
        // (The names of tests are without the crate's.)
        let path = path.split_once("::").expect("a path").1;
        let ran = std::process::Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", path, "--nocapture"])
            .env(TOLD, name)
            .output()
            .expect("this program run again");
        let said = String::from_utf8_lossy(&ran.stdout);
        let told = String::from_utf8_lossy(&ran.stderr);
        // (A signal is a system call that ended the process.)
        assert!(ran.status.success(), "{}\n{said}\n{told}", ran.status);
        assert!(said.contains("1 passed"), "it was not run: {said}");
        false
    }

    #[test]
    fn nothing_made_is_nothing_held_and_nothing_is_let_go_of() {
        if alone("nothing_made_is_nothing_held_and_nothing_is_let_go_of") {
            assert!(Held::of(std::ptr::null()).is_none());
        }
    }

    /// A HEIC of ten bits to the colour, written by the system: red
    /// where it begins and blue where it ends, along its longer side,
    /// and lying as `turn` says. None if the system will not write one, or is
    /// not to be asked.
    fn heic(width: usize, height: usize, turn: i64) -> Option<Vec<u8>> {
        if !crate::pictures::may_be_tested(Some("public.heic")) {
            return None;
        }
        let mut pixels: Vec<u16> = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                let first = if width >= height {
                    x < width / 2
                } else {
                    y < height / 2
                };
                pixels.extend(if first {
                    [u16::MAX, 0, 0, u16::MAX]
                } else {
                    [0, 0, u16::MAX, u16::MAX]
                });
            }
        }
        // SAFETY: the system's functions are called as they are
        // declared, on what they made, each held until this returns; the
        // pixels outlive the picture made over them.
        unsafe {
            let space = Held::of(CGColorSpaceCreateWithName(kCGColorSpaceSRGB))?;
            let provider = Held::of(CGDataProviderCreateWithData(
                std::ptr::null_mut(),
                pixels.as_ptr().cast(),
                pixels.len() * 2,
                std::ptr::null(),
            ))?;
            // (The sixteen bits of each the way round they are in
            // memory here: `kCGBitmapByteOrder16Little`.)
            let image = Held::of(CGImageCreate(
                width,
                height,
                16,
                64,
                width * 8,
                space.0,
                RGBX | 0x1000,
                provider.0,
                std::ptr::null(),
                false,
                0,
            ))?;
            let kind = Held::of(CFStringCreateWithCString(
                std::ptr::null(),
                c"public.heic".as_ptr(),
                UTF8,
            ))?;
            let written = Held::of(CFDataCreateMutable(std::ptr::null(), 0))?;
            let destination = Held::of(CGImageDestinationCreateWithData(
                written.0,
                kind.0,
                1,
                std::ptr::null(),
            ))?;
            let turn = Held::of(CFNumberCreate(
                std::ptr::null(),
                NUMBER_I64,
                (&raw const turn).cast(),
            ))?;
            let keys = [kCGImagePropertyOrientation];
            let values = [turn.0];
            let how = Held::of(CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                1,
                &raw const kCFTypeDictionaryKeyCallBacks,
                &raw const kCFTypeDictionaryValueCallBacks,
            ))?;
            CGImageDestinationAddImage(destination.0, image.0, how.0);
            if CGImageDestinationFinalize(destination.0) == 0 {
                return None;
            }
            let (at, len) = (CFDataGetBytePtr(written.0), CFDataGetLength(written.0));
            Some(std::slice::from_raw_parts(at, len as usize).to_vec())
        }
    }

    #[test]
    fn a_picture_too_thin_for_the_system_to_scale_is_shown_all_the_same() {
        if !alone("a_picture_too_thin_for_the_system_to_scale_is_shown_all_the_same") {
            return;
        }
        // (Whether HEICs are decoded at all is the system's: one in a
        // virtual machine may have no way to.)
        if decode(include_bytes!("thin/64x48.heic")).is_err() {
            return crate::pictures::no_heic();
        }
        // Each way of decoding one, to the sides that are asked for and
        // to the smallest there are. `ends` is whether it ends in blue
        // and not in red.
        let held_to = |what: &str, bytes: &[u8], (w, h): (u32, u32), blue: bool| {
            for side in [PREVIEW, MAX_SIDE, 2, 1] {
                let what = format!("{what} to {side}");
                let picture = decode_to(bytes, side).unwrap_or_else(|e| panic!("{what}: {e:?}"));
                assert_eq!((picture.width, picture.height), (w, h), "{what}");
                let longer = side.min(w.max(h));
                assert_eq!(picture.kept.0.max(picture.kept.1), longer, "{what}");
                assert!(picture.kept.0.min(picture.kept.1) >= 1, "{what}");
                // The system's own way with it: a picture or none, and
                // no end of the process.
                let _ = decoded(bytes, side, false);
                // And what is sent of it for a preview is the same.
                let sent = preview(bytes, side).unwrap_or_else(|e| panic!("{what}: {e:?}"));
                if let Some(sent) = &sent {
                    assert_eq!(
                        decode(sent).expect("a picture").kept,
                        picture.kept,
                        "{what}"
                    );
                }
                if longer < PREVIEW {
                    continue;
                }
                let (red, other) = if blue { (0, 2) } else { (2, 0) };
                let pixels = picture.rgba.as_chunks::<4>().0;
                for (pixel, most) in [(pixels[0], red), (pixels[pixels.len() - 1], other)] {
                    let strong = (0..3).max_by_key(|c| pixel[*c]);
                    assert_eq!(strong, Some(most), "{what}: {pixel:?}");
                }
            }
        };
        const PREVIEW: u32 = super::super::PREVIEW_SIDE;
        held_to("a row", include_bytes!("thin/5000x1.heic"), (5000, 1), true);
        held_to(
            "a column",
            include_bytes!("thin/1x5000.heic"),
            (1, 5000),
            false,
        );
        // (Of 11 rows, 1.98 are left to scale to: none, by the system.)
        let rows = include_bytes!("thin/5000x11.heic");
        let small = decode_to(rows, PREVIEW).expect("a picture");
        assert_eq!((small.width, small.height), (5000, 11));
        assert!(matches!(small.kept, (PREVIEW, 1 | 2)), "{:?}", small.kept);
        assert!(preview(rows, PREVIEW).is_ok());
        // Older systems decode and write HEICs in ways of their own, and
        // may show fewer of these: there it is enough that each is a
        // picture or is refused, and that none ends the process.
        let release = crate::dictation::darwin_release().expect("a release");
        let known = crate::dictation::new_enough(&release);
        let held_to = |what: &str, bytes: &[u8], size: (u32, u32), blue: bool| {
            if known {
                return held_to(what, bytes, size, blue);
            }
            for side in [PREVIEW, MAX_SIDE, 2, 1] {
                for ours in [true, false] {
                    if let Err(refusal) = decoded(bytes, side, ours) {
                        println!("{what} to {side}, ours {ours}: {refusal:?}");
                    }
                }
                let _ = preview(bytes, side);
            }
        };
        // The sizes about where the system stops, and each way up.
        for (w, h) in [
            (901, 1),
            (950, 2),
            (1800, 3),
            (1800, 4),
            (4098, 2),
            (4500, 9),
            (4500, 10),
            (5000, 2),
            (5000, 12),
            (8192, 3),
            (8192, 4),
        ] {
            for (w, h) in [(w, h), (h, w)] {
                let Some(bytes) = heic(w, h, 1) else {
                    println!("no HEIC is written here");
                    return;
                };
                held_to(&format!("{w} by {h}"), &bytes, (w as u32, h as u32), true);
            }
        }
        for turn in 1..=8 {
            let bytes = heic(5000, 1, turn).expect("a HEIC, as before");
            let size = if turn >= 5 { (1, 5000) } else { (5000, 1) };
            let blue = matches!(turn, 1 | 4 | 5 | 6);
            held_to(&format!("turn {turn}"), &bytes, size, blue);
        }
    }

    #[test]
    fn a_picture_larger_than_the_budget_is_scaled_down_as_it_is_decoded() {
        let side = super::super::MAX_SIDE;
        let bytes = png(side + 904, 10, |x, _| {
            if x < (side + 904) / 2 {
                [255, 255, 255, 255]
            } else {
                [0, 0, 0, 255]
            }
        });
        let picture = decode(&bytes).expect("a picture");
        assert_eq!((picture.width, picture.height), (side + 904, 10));
        assert_eq!(picture.kept.0, side);
        assert!((7..=9).contains(&picture.kept.1), "{:?}", picture.kept);
        assert_eq!(
            picture.rgba.len(),
            (picture.kept.0 * picture.kept.1 * 4) as usize
        );
        assert!(near(pixel(&picture, 10, 4), [255, 255, 255, 255]));
        assert!(near(pixel(&picture, side - 10, 4), [0, 0, 0, 255]));
    }

    #[test]
    fn a_picture_for_a_preview_is_decoded_small_and_made_small_to_send() {
        // 3000 by 1500, noisy enough not to press to nothing.
        let bytes = png(3000, 1500, |x, y| {
            let n = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)) >> 13;
            [(n % 251) as u8, (x / 12) as u8, (y / 6) as u8, 255]
        });
        let small = decode_to(&bytes, 900).expect("a picture");
        assert_eq!((small.width, small.height), (3000, 1500));
        assert_eq!(small.kept, (900, 450));
        assert_eq!(small.rgba.len(), 900 * 450 * 4);
        // Never larger than the budget, whatever is asked; and one that
        // is smaller than is asked stays as it is.
        assert_eq!(decode_to(&bytes, u32::MAX).unwrap().kept, (3000, 1500));
        assert_eq!(decode_to(&bytes, 0).unwrap().kept.0, 1);
        // What is sent for a preview: a file of its own, much smaller,
        // that is the same picture small.
        let sent = preview(&bytes, 900)
            .expect("a picture")
            .expect("made smaller");
        // (Noise presses badly: this is as large as one comes.)
        assert!(
            sent.len() < bytes.len(),
            "{} of {}",
            sent.len(),
            bytes.len()
        );
        assert_eq!(super::super::kind_of(&sent), Some("public.jpeg"));
        let back = decode(&sent).expect("a picture");
        assert_eq!((back.width, back.height), (900, 450));
        // One that is see-through stays so: a PNG.
        let clear = png(1200, 800, |x, y| {
            let n = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)) >> 13;
            [(n % 251) as u8, 9, 9, if x < 600 { 0 } else { 255 }]
        });
        let sent = preview(&clear, 300).unwrap().expect("made smaller");
        assert_eq!(super::super::kind_of(&sent), Some("public.png"));
        assert_eq!(decode(&sent).unwrap().kept, (300, 200));
        // A file as small as what would be made of it is sent itself.
        let tiny = png(8, 8, |_, _| [1, 2, 3, 255]);
        assert_eq!(preview(&tiny, 900), Ok(None));
        // And what is no picture is refused here as anywhere.
        assert_eq!(preview(b"#!/bin/sh\n", 900), Err(Refusal::Broken));
        assert_eq!(decode_to(b"", 900).err(), Some(Refusal::Broken));
    }

    #[test]
    fn a_webp_is_decoded_by_the_system_too() {
        // One pixel, lossless: the smallest there is.
        let webp = [
            82, 73, 70, 70, 26, 0, 0, 0, 87, 69, 66, 80, 86, 80, 56, 76, 13, 0, 0, 0, 47, 0, 0, 0,
            16, 7, 16, 17, 17, 136, 136, 254, 7, 0,
        ];
        assert!(super::super::begins_as_picture(&webp));
        let picture = decode(&webp).expect("a picture");
        assert_eq!(
            (picture.width, picture.height, picture.kept),
            (1, 1, (1, 1))
        );
        assert_eq!(picture.rgba.len(), 4);
        assert_eq!(picture.rgba[3], 255);
    }

    #[test]
    fn what_is_broken_or_no_picture_is_refused_and_nothing_panics() {
        let whole = png(8, 8, |_, _| [1, 2, 3, 255]);
        // Cut short at every length, and with bytes turned over: either a
        // picture comes of it or a refusal does.
        for cut in 0..whole.len() {
            let _ = decode(&whole[..cut]);
        }
        assert_eq!(decode(&whole[..20]).err(), Some(Refusal::Broken));
        for at in (0..whole.len()).step_by(3) {
            let mut bent = whole.clone();
            bent[at] ^= 0xff;
            let _ = decode(&bent);
        }
        assert_eq!(decode(b"").err(), Some(Refusal::Broken));
        assert_eq!(
            decode(b"#!/bin/sh\necho not a picture\n").err(),
            Some(Refusal::Broken)
        );
        assert_eq!(decode(&[0u8; 4096]).err(), Some(Refusal::Broken));
        // Begins as a PNG and is nothing after.
        let mut lying = b"\x89PNG\r\n\x1a\n".to_vec();
        lying.extend([0x5a; 600]);
        assert_eq!(decode(&lying).err(), Some(Refusal::Broken));
    }

    #[test]
    fn a_picture_with_too_many_pixels_is_refused_before_it_is_decoded() {
        // 12000 by 11000, a bit to the pixel and all of them black: a
        // few kilobytes that would decode to half a gigabyte.
        let (width, height) = (12_000u32, 11_000u32);
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::One);
        let mut writer = encoder.write_header().expect("a PNG header");
        let row = (width as usize).div_ceil(8);
        writer
            .write_image_data(&vec![0u8; row * height as usize])
            .expect("PNG pixels");
        drop(writer);
        assert!(bytes.len() < 200 * 1024, "{}", bytes.len());
        assert_eq!(
            decode(&bytes).err(),
            Some(Refusal::TooManyPixels(12_000, 11_000))
        );
        // One that only says it is that large, and holds a pixel, is
        // refused one way or the other.
        let mut lying = png(1, 1, |_, _| [0, 0, 0, 255]);
        lying[16..20].copy_from_slice(&60000u32.to_be_bytes());
        lying[20..24].copy_from_slice(&60000u32.to_be_bytes());
        // (The header's checksum, made right again.)
        let crc = crc32(&lying[12..29]);
        lying[29..33].copy_from_slice(&crc.to_be_bytes());
        assert!(decode(&lying).is_err());
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
}
