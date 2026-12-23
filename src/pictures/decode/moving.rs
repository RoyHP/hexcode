//! Decoding what moves, by the system's own decoders: the pictures of a
//! film (VideoToolbox), its sound (AudioToolbox) and the pictures of an
//! animated GIF (ImageIO).
//!
//! As everything in [`super`], this is only ever called in a process apart
//! (see `pictures::film::child`). Where the pictures and the sound are in a
//! film is not found out by the system but read from its index here
//! (`pictures::film::index`), so that nothing is asked of its services but
//! to decode one picture after another, which is what a HEIC asks of them
//! too.

use std::{
    collections::VecDeque,
    ffi::c_void,
    sync::{Mutex, PoisonError},
};

use super::{
    Buffer, CFDictionaryGetValue, CFEqual, CFGetTypeID, CFNumberCreate, CFNumberGetTypeID,
    CFNumberGetValue, CGColorSpaceCreateWithName, CGDataProviderCreateWithData, CGImageCreate,
    CGImageDestinationAddImage, CGImageSourceCopyPropertiesAtIndex, CGImageSourceGetCount, Decoded,
    Held, NUMBER_F64, NUMBER_I64, Pixels, Pool, Ref, Source, UTF8, decoded_from, dictionary,
    kCGColorSpaceSRGB, source, written,
};
use crate::pictures::{
    Refusal,
    film::{MOST_ACROSS, MOST_KEPT, MOST_PIXELS, index::SECOND, wire::NotPlayed},
};

/// `CMTime`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Time {
    value: i64,
    scale: i32,
    flags: u32,
    epoch: i64,
}

impl Time {
    /// None: when a picture is shown is known here, and not the decoder's
    /// business.
    const NONE: Self = Self {
        value: 0,
        scale: 0,
        flags: 0,
        epoch: 0,
    };
}

/// `CMSampleTimingInfo`.
#[repr(C)]
struct Timing {
    lasts: Time,
    shown: Time,
    decoded: Time,
}

/// `VTDecompressionOutputCallbackRecord`.
#[repr(C)]
struct Told {
    call: extern "C" fn(*mut c_void, *mut c_void, i32, u32, Ref, Time, Time),
    with: *mut c_void,
}

/// `AudioStreamBasicDescription`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Stream {
    rate: f64,
    kind: u32,
    flags: u32,
    packet_bytes: u32,
    packet_frames: u32,
    frame_bytes: u32,
    channels: u32,
    channel_bits: u32,
    reserved: u32,
}

/// `AudioBufferList`, of one buffer.
#[repr(C)]
struct Buffers {
    many: u32,
    /// (The buffer begins where a pointer may.)
    _room: u32,
    channels: u32,
    len: u32,
    data: *mut c_void,
}

/// `AudioStreamPacketDescription`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Packet {
    at: i64,
    frames: u32,
    len: u32,
}

/// `CMVideoDimensions`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Sides {
    width: i32,
    height: i32,
}

/// `CGSize`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
    width: f64,
    height: f64,
}

type Feeds = extern "C" fn(Ref, *mut u32, *mut Buffers, *mut *mut Packet, *mut c_void) -> i32;

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    static kCMSoundDescriptionFlavor_ISOFamily: Ref;
    static kCMFormatDescriptionExtension_TransferFunction: Ref;
    fn CMVideoFormatDescriptionCreateFromBigEndianImageDescriptionData(
        allocator: Ref,
        data: *const u8,
        len: usize,
        encoding: u32,
        flavor: Ref,
        out: *mut Ref,
    ) -> i32;
    fn CMVideoFormatDescriptionGetDimensions(format: Ref) -> Sides;
    fn CMVideoFormatDescriptionGetPresentationDimensions(
        format: Ref,
        with_pixels_shape: u8,
        with_clean_aperture: u8,
    ) -> Size;
    fn CMFormatDescriptionGetExtension(format: Ref, key: Ref) -> Ref;
    fn CMAudioFormatDescriptionCreateFromBigEndianSoundDescriptionData(
        allocator: Ref,
        data: *const u8,
        len: usize,
        flavor: Ref,
        out: *mut Ref,
    ) -> i32;
    fn CMAudioFormatDescriptionGetStreamBasicDescription(format: Ref) -> *const Stream;
    fn CMAudioFormatDescriptionGetMagicCookie(format: Ref, len: *mut usize) -> *const u8;
    fn CMBlockBufferCreateWithMemoryBlock(
        allocator: Ref,
        memory: *const c_void,
        room: usize,
        memory_allocator: Ref,
        memory_source: Ref,
        from: usize,
        len: usize,
        flags: u32,
        out: *mut Ref,
    ) -> i32;
    fn CMBlockBufferReplaceDataBytes(from: *const u8, to: Ref, at: usize, len: usize) -> i32;
    fn CMSampleBufferCreateReady(
        allocator: Ref,
        data: Ref,
        format: Ref,
        samples: isize,
        timings: isize,
        timing: *const Timing,
        sizes: isize,
        size: *const usize,
        out: *mut Ref,
    ) -> i32;
}

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    static kCVPixelBufferPixelFormatTypeKey: Ref;
    static kCVPixelBufferWidthKey: Ref;
    static kCVPixelBufferHeightKey: Ref;
    static kCVImageBufferTransferFunction_ITU_R_2100_HLG: Ref;
    static kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ: Ref;
    static kCVImageBufferTransferFunction_ITU_R_709_2: Ref;
    static kCVImageBufferColorPrimaries_ITU_R_709_2: Ref;
    static kCVImageBufferYCbCrMatrix_ITU_R_709_2: Ref;
    fn CVPixelBufferLockBaseAddress(image: Ref, flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(image: Ref, flags: u64) -> i32;
    fn CVPixelBufferGetBaseAddress(image: Ref) -> *const u8;
    fn CVPixelBufferGetBytesPerRow(image: Ref) -> usize;
    fn CVPixelBufferGetPixelFormatType(image: Ref) -> u32;
    fn CVPixelBufferGetWidth(image: Ref) -> usize;
    fn CVPixelBufferGetHeight(image: Ref) -> usize;
}

#[link(name = "VideoToolbox", kind = "framework")]
unsafe extern "C" {
    static kVTDecompressionPropertyKey_PixelTransferProperties: Ref;
    static kVTPixelTransferPropertyKey_DestinationColorPrimaries: Ref;
    static kVTPixelTransferPropertyKey_DestinationTransferFunction: Ref;
    static kVTPixelTransferPropertyKey_DestinationYCbCrMatrix: Ref;
    fn VTDecompressionSessionCreate(
        allocator: Ref,
        format: Ref,
        decoder: Ref,
        image: Ref,
        told: *const Told,
        out: *mut Ref,
    ) -> i32;
    fn VTDecompressionSessionDecodeFrame(
        session: Ref,
        sample: Ref,
        flags: u32,
        with: *mut c_void,
        info: *mut u32,
    ) -> i32;
    fn VTDecompressionSessionInvalidate(session: Ref);
    fn VTSessionSetProperty(session: Ref, key: Ref, value: Ref) -> i32;
}

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioConverterNew(from: *const Stream, to: *const Stream, out: *mut Ref) -> i32;
    fn AudioConverterDispose(converter: Ref) -> i32;
    fn AudioConverterReset(converter: Ref) -> i32;
    fn AudioConverterSetProperty(converter: Ref, what: u32, len: u32, value: *const c_void) -> i32;
    fn AudioConverterFillComplexBuffer(
        converter: Ref,
        feed: Feeds,
        with: *mut c_void,
        packets: *mut u32,
        out: *mut Buffers,
        described: *mut Packet,
    ) -> i32;
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImagePropertyGIFDictionary: Ref;
    static kCGImagePropertyGIFUnclampedDelayTime: Ref;
    static kCGImagePropertyGIFDelayTime: Ref;
}

#[link(name = "Accelerate", kind = "framework")]
unsafe extern "C" {
    fn vImageRotate90_ARGB8888(
        from: *const Buffer,
        to: *const Buffer,
        quarters: u8,
        ground: *const u8,
        flags: u32,
    ) -> isize;
}

const fn letters(four: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*four)
}

/// `kCVPixelFormatType_32BGRA`: a byte each of blue, green, red and how
/// solid it is. It is what a film's pictures are sent as.
const BGRA: u32 = letters(b"BGRA");
/// `kCMBlockBufferAssureMemoryNowFlag`.
const WITH_MEMORY: u32 = 1;
/// `kCVPixelBufferLock_ReadOnly`.
const ONLY_READ: u64 = 1;
/// `kVTDecodeFrame_DoNotOutputFrame`.
const NOT_WANTED: u32 = 2;
/// `kCGBitmapByteOrder32Little` and `kCGImageAlphaNoneSkipFirst`: pixels as
/// they are in [`BGRA`], with how solid they are left out.
const BGRX: u32 = 2 << 12 | 6;
/// How good the still picture made of a film is, of 1.
const STILL_QUALITY: f64 = 0.7;

/// How large a film's picture is kept for so much room: all of it in there,
/// in its shape, no larger than it is, and of no more pixels than one is
/// sent with.
pub fn kept_in(size: (u32, u32), room: (u32, u32)) -> (u32, u32) {
    let (w, h) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let by = (f64::from(room.0.max(1)) / w)
        .min(f64::from(room.1.max(1)) / h)
        .min((MOST_KEPT as f64 / (w * h)).sqrt())
        .min(1.0);
    // (Down, so that it is never a pixel more than it may be.)
    let side = |side: f64, most: u32| ((side * by).floor() as u32).clamp(1, most.max(1));
    (side(w, size.0.min(room.0)), side(h, size.1.min(room.1)))
}

/// The decoder makes nothing of a picture: the film is given up, and it is
/// given no other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused;

/// What decodes the pictures of a film.
pub struct Pictures {
    format: Held,
    kind: [u8; 4],
    /// As it is shown: upright, with its pixels square.
    size: (u32, u32),
    turns: u8,
    session: Option<Session>,
}

/// The system's decoder, for pictures of one size.
struct Session {
    session: Held,
    /// As they are stored: not turned yet.
    kept: (u32, u32),
    /// Where the decoder puts what it has decoded. (In a box: the decoder
    /// has where it is.)
    shots: Box<Shots>,
}

/// What the decoder has said: the pictures it has decoded, each with its
/// number; and that there was one it makes nothing of.
#[derive(Default)]
struct Came {
    shots: Vec<(usize, Held)>,
    refused: bool,
}

type Shots = Mutex<Came>;

/// A session, to be ended by another thread than the one that uses it: for
/// when that does not come back from it.
pub struct Ender(Held);

// SAFETY: a session of the system's may be ended by any thread.
unsafe impl Send for Ender {}

impl Ender {
    pub fn end(self) {
        // SAFETY: a session that is held here, and so still there.
        unsafe { VTDecompressionSessionInvalidate(self.0.0) };
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: a session of the system's, not used after this; what it
        // has the address of goes after it.
        unsafe { VTDecompressionSessionInvalidate(self.session.0) };
    }
}

/// A picture decoded, as the system has it.
pub struct Shot {
    image: Held,
    turns: u8,
}

// SAFETY: a picture of the system's may be held, read and let go by any
// thread, and is one's at a time.
unsafe impl Send for Shot {}

extern "C" fn decoded(
    with: *mut c_void,
    n: *mut c_void,
    status: i32,
    _: u32,
    image: Ref,
    _: Time,
    _: Time,
) {
    // SAFETY: `with` is the `Shots` the session was made with, which
    // outlives it; the picture is the system's, and held on to here for as
    // long as it is wanted.
    unsafe {
        let told = &*with.cast::<Shots>();
        let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
        told.refused |= status != 0;
        if status == 0
            && !image.is_null()
            && let Some(image) = Held::of(super::CFRetain(image))
        {
            told.shots.push((n as usize, image));
        }
    }
}

impl Pictures {
    /// `entry` is what the film's index says of its pictures (see
    /// `index::Track`), of this kind.
    pub fn new(entry: &[u8], kind: [u8; 4], turns: u8) -> Result<Self, NotPlayed> {
        let _pool = Pool::new();
        let mut format = std::ptr::null();
        // SAFETY: the bytes are read during the call, as many as there are
        // said to be; what is made is held.
        let format = unsafe {
            CMVideoFormatDescriptionCreateFromBigEndianImageDescriptionData(
                std::ptr::null(),
                entry.as_ptr(),
                entry.len(),
                UTF8,
                std::ptr::null(),
                &raw mut format,
            );
            Held::of(format).ok_or(NotPlayed::Broken)?
        };
        // SAFETY: a description of the system's, of pictures.
        let (stored, square) = unsafe {
            (
                CMVideoFormatDescriptionGetDimensions(format.0),
                CMVideoFormatDescriptionGetPresentationDimensions(format.0, 1, 0),
            )
        };
        let side = |n: i32| u32::try_from(n).ok().filter(|n| *n > 0);
        let (w, h) = side(stored.width)
            .zip(side(stored.height))
            .ok_or(NotPlayed::Broken)?;
        if u64::from(w) * u64::from(h) > MOST_PIXELS || w.max(h) > MOST_ACROSS {
            return Err(NotPlayed::TooManyPixels(w, h));
        }
        // (With pixels that are not square it is wider than it is stored, or
        // higher; by no more than makes sense.)
        let shown = |side: f64, stored: u32| {
            let near = side >= 1.0 && side <= f64::from(stored) * 8.0;
            let side = if near { side.round() as u32 } else { stored };
            side.min(MOST_ACROSS)
        };
        let (w, h) = (shown(square.width, w), shown(square.height, h));
        Ok(Self {
            format,
            kind,
            size: if turns % 2 == 1 { (h, w) } else { (w, h) },
            turns: turns % 4,
            session: None,
        })
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Have the pictures come as large as they are kept in so much room.
    /// The next to be decoded has to be one that can be by itself.
    pub fn begin(&mut self, room: (u32, u32)) -> Result<(), NotPlayed> {
        let (w, h) = kept_in(self.size, room);
        let kept = if self.turns % 2 == 1 { (h, w) } else { (w, h) };
        // (A test has a film decoded by the system on the machines that build
        // and nowhere else, whatever it is a test of.)
        #[cfg(test)]
        if !crate::pictures::on_a_build_machine() {
            return Err(NotPlayed::Broken);
        }
        self.session = None;
        self.session = Some(self.session(kept)?);
        Ok(())
    }

    /// What ends its session, from another thread.
    pub fn ender(&self) -> Option<Ender> {
        let session = self.session.as_ref()?;
        // SAFETY: a session that is held.
        Held::of(unsafe { super::CFRetain(session.session.0) }).map(Ender)
    }

    fn session(&self, kept: (u32, u32)) -> Result<Session, NotPlayed> {
        let _pool = Pool::new();
        let broken = |_: Refusal| NotPlayed::Broken;
        let shots: Box<Shots> = Box::default();
        // SAFETY: the system's functions are called as they are declared,
        // with what they made or null where they take nothing; what the
        // session has the address of is in a box, and is let go after it.
        unsafe {
            let pixels = numbered(i64::from(BGRA)).ok_or(NotPlayed::Broken)?;
            let width = numbered(kept.0.into()).ok_or(NotPlayed::Broken)?;
            let height = numbered(kept.1.into()).ok_or(NotPlayed::Broken)?;
            let image = dictionary(&[
                (kCVPixelBufferPixelFormatTypeKey, pixels.0),
                (kCVPixelBufferWidthKey, width.0),
                (kCVPixelBufferHeightKey, height.0),
            ])
            .map_err(broken)?;
            let told = Told {
                call: decoded,
                with: (&raw const *shots).cast_mut().cast(),
            };
            let mut session = std::ptr::null();
            let status = VTDecompressionSessionCreate(
                std::ptr::null(),
                self.format.0,
                std::ptr::null(),
                image.0,
                &raw const told,
                &raw mut session,
            );
            // (From here on it is ended before it is let go, whatever else.)
            let made = Held::of(session).map(|session| Session {
                session,
                kept,
                shots,
            });
            let made = made.filter(|_| status == 0);
            let made = made.ok_or(NotPlayed::Kind(self.kind))?;
            let session = &made.session;
            // What is brighter than white in a film made for that is made
            // over into what a window shows.
            let curve = CMFormatDescriptionGetExtension(
                self.format.0,
                kCMFormatDescriptionExtension_TransferFunction,
            );
            let bright = [
                kCVImageBufferTransferFunction_ITU_R_2100_HLG,
                kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ,
            ];
            if !curve.is_null() && bright.iter().any(|one| CFEqual(curve, *one) != 0) {
                let plain = dictionary(&[
                    (
                        kVTPixelTransferPropertyKey_DestinationColorPrimaries,
                        kCVImageBufferColorPrimaries_ITU_R_709_2,
                    ),
                    (
                        kVTPixelTransferPropertyKey_DestinationTransferFunction,
                        kCVImageBufferTransferFunction_ITU_R_709_2,
                    ),
                    (
                        kVTPixelTransferPropertyKey_DestinationYCbCrMatrix,
                        kCVImageBufferYCbCrMatrix_ITU_R_709_2,
                    ),
                ])
                .map_err(broken)?;
                // (Refused, it comes as it is.)
                VTSessionSetProperty(
                    session.0,
                    kVTDecompressionPropertyKey_PixelTransferProperties,
                    plain.0,
                );
            }
            Ok(made)
        }
    }

    /// Decode the picture of number `n`, whose bytes these are. What comes
    /// of it, and maybe of one before it, with the number of each: nothing,
    /// if it is not `wanted`, and only there for those after it. One that is
    /// refused is the last: its session is ended there and then.
    pub fn decode(
        &mut self,
        bytes: &[u8],
        n: usize,
        wanted: bool,
    ) -> Result<Vec<(usize, Shot)>, Refused> {
        let _pool = Pool::new();
        let session = self.session.as_ref().ok_or(Refused)?;
        // SAFETY: as in `session`. The bytes are copied into memory of the
        // system's own, as many as there is room for in it; and as it is not
        // told that it may do so later, the decoder has said what came of the
        // picture when the call is over.
        let status = unsafe {
            let mut block = std::ptr::null();
            CMBlockBufferCreateWithMemoryBlock(
                std::ptr::null(),
                std::ptr::null(),
                bytes.len(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                bytes.len(),
                WITH_MEMORY,
                &raw mut block,
            );
            let block = Held::of(block).ok_or(Refused)?;
            if CMBlockBufferReplaceDataBytes(bytes.as_ptr(), block.0, 0, bytes.len()) != 0 {
                return Err(Refused);
            }
            let timing = Timing {
                lasts: Time::NONE,
                shown: Time::NONE,
                decoded: Time::NONE,
            };
            let (len, mut sample) = (bytes.len(), std::ptr::null());
            CMSampleBufferCreateReady(
                std::ptr::null(),
                block.0,
                self.format.0,
                1,
                1,
                &raw const timing,
                1,
                &raw const len,
                &raw mut sample,
            );
            let sample = Held::of(sample).ok_or(Refused)?;
            VTDecompressionSessionDecodeFrame(
                session.session.0,
                sample.0,
                if wanted { 0 } else { NOT_WANTED },
                n as *mut c_void,
                std::ptr::null_mut(),
            )
        };
        let told = {
            let mut told = session.shots.lock().unwrap_or_else(PoisonError::into_inner);
            std::mem::take(&mut *told)
        };
        let kept = session.kept;
        // (Only as large as it was to be: what is sent is held to that.)
        let shots = (told.shots.into_iter())
            .filter(|(_, image)| {
                // SAFETY: a picture of the system's.
                let (kind, size) = unsafe {
                    (
                        CVPixelBufferGetPixelFormatType(image.0),
                        (
                            CVPixelBufferGetWidth(image.0),
                            CVPixelBufferGetHeight(image.0),
                        ),
                    )
                };
                kind == BGRA && size == (kept.0 as usize, kept.1 as usize)
            })
            .map(|(n, image)| {
                let turns = self.turns;
                (n, Shot { image, turns })
            });
        let came = what_came(status, told.refused, shots.collect(), n, wanted);
        if came.is_err() {
            self.session = None;
        }
        came
    }
}

/// What came of a picture, by what the call said and what was handed over
/// before it was over, each with its number. One that is wanted is there by
/// then, or it is refused, whatever is said: the system hands it over before
/// it comes back.
pub fn what_came<T>(
    status: i32,
    refused: bool,
    shots: Vec<(usize, T)>,
    n: usize,
    wanted: bool,
) -> Result<Vec<(usize, T)>, Refused> {
    let there = shots.iter().any(|(of, _)| *of == n);
    match status == 0 && !refused && (there || !wanted) {
        true => Ok(shots),
        false => Err(Refused),
    }
}

impl Shot {
    /// How large it is, upright.
    pub fn size(&self) -> (u32, u32) {
        // SAFETY: a picture of the system's.
        let (w, h) = unsafe {
            (
                CVPixelBufferGetWidth(self.image.0) as u32,
                CVPixelBufferGetHeight(self.image.0) as u32,
            )
        };
        if self.turns % 2 == 1 { (h, w) } else { (w, h) }
    }

    /// Hand its pixels to `take`, upright, a row after another from the top
    /// and four bytes to each ([`BGRA`]): all at once or in parts. `turned`
    /// is room to turn one in, kept from one to the next. False if they are
    /// not to be had, or not taken.
    pub fn pixels(&self, turned: &mut Option<Pixels>, mut take: impl FnMut(&[u8]) -> bool) -> bool {
        let (w, h) = self.size();
        let (across, down) = match self.turns % 2 {
            1 => (h as usize, w as usize),
            _ => (w as usize, h as usize),
        };
        let row = across * 4;
        // SAFETY: the picture is held still while its pixels are read, and
        // has so many rows of so many bytes; and what one is turned into has
        // room for all of it.
        unsafe {
            if CVPixelBufferLockBaseAddress(self.image.0, ONLY_READ) != 0 {
                return false;
            }
            let base = CVPixelBufferGetBaseAddress(self.image.0);
            let stride = CVPixelBufferGetBytesPerRow(self.image.0);
            let took = if base.is_null() || stride < row {
                false
            } else if self.turns != 0 {
                let len = row * down;
                if turned.as_ref().is_none_or(|room| room.len() != len) {
                    *turned = Pixels::new(len);
                }
                turned.as_mut().is_some_and(|room| {
                    let from = Buffer {
                        data: base.cast_mut().cast(),
                        height: down,
                        width: across,
                        row_bytes: stride,
                    };
                    let to = Buffer {
                        data: room.as_mut_ptr().cast(),
                        height: h as usize,
                        width: w as usize,
                        row_bytes: w as usize * 4,
                    };
                    let black = [0u8, 0, 0, 255];
                    // (It counts them to the left.)
                    let left = 4 - self.turns;
                    let failed = vImageRotate90_ARGB8888(
                        &raw const from,
                        &raw const to,
                        left,
                        black.as_ptr(),
                        0,
                    );
                    failed == 0 && take(room)
                })
            } else if stride == row {
                take(std::slice::from_raw_parts(base, row * down))
            } else {
                (0..down).all(|y| take(std::slice::from_raw_parts(base.add(y * stride), row)))
            };
            CVPixelBufferUnlockBaseAddress(self.image.0, ONLY_READ);
            took
        }
    }
}

/// A number of the system's.
fn numbered(n: i64) -> Option<Held> {
    // SAFETY: the number is read during the call.
    Held::of(unsafe { CFNumberCreate(std::ptr::null(), NUMBER_I64, (&raw const n).cast()) })
}

/// A picture as it is sent of a film, `size` large, as a file: a JPEG.
pub fn pressed(pixels: &[u8], size: (u32, u32)) -> Result<Vec<u8>, Refusal> {
    let _pool = Pool::new();
    let (w, h) = (size.0 as usize, size.1 as usize);
    if pixels.is_empty() || pixels.len() != w * h * 4 {
        return Err(Refusal::Broken);
    }
    // SAFETY: as in `made_small`; the pixels outlive the picture made over
    // them, and are as many as there are said to be.
    unsafe {
        let space =
            Held::of(CGColorSpaceCreateWithName(kCGColorSpaceSRGB)).ok_or(Refusal::Broken)?;
        let provider = Held::of(CGDataProviderCreateWithData(
            std::ptr::null_mut(),
            pixels.as_ptr().cast(),
            pixels.len(),
            std::ptr::null(),
        ))
        .ok_or(Refusal::Broken)?;
        let image = Held::of(CGImageCreate(
            w,
            h,
            8,
            32,
            w * 4,
            space.0,
            BGRX,
            provider.0,
            std::ptr::null(),
            false,
            0,
        ))
        .ok_or(Refusal::Broken)?;
        written(c"public.jpeg", STILL_QUALITY, |into, how| {
            CGImageDestinationAddImage(into, image.0, how);
        })
    }
}

// ---- sound -----------------------------------------------------------------

/// `kAudioFormatLinearPCM`.
const PLAIN_SOUND: u32 = letters(b"lpcm");
/// `kAudioFormatFlagIsSignedInteger` and `kAudioFormatFlagIsPacked`.
const WHOLE_NUMBERS: u32 = 4 | 8;
/// `kAudioConverterDecompressionMagicCookie`.
const COOKIE: u32 = letters(b"dmgc");
/// The most channels sound has that is played.
const MOST_CHANNELS: u32 = 16;
/// How many frames of sound are taken from the decoder at a time.
const AT_A_TIME: u32 = 4096;
/// How many packets there are to be before any are, unless there are no
/// more: with that many it never has to be told that there is none for now,
/// which it takes for the end.
pub const PACKETS: usize = 24;

/// What decodes the sound of a film.
pub struct Listener {
    converter: Ref,
    rate: u32,
    channels: usize,
    feeding: Feeding,
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: made by `new`, and let go this once.
        unsafe { AudioConverterDispose(self.converter) };
    }
}

/// The packets the decoder is given, one after another.
#[derive(Default)]
struct Feeding {
    left: VecDeque<Vec<u8>>,
    /// The one it has. (It reads it until it asks for the next, which may be
    /// long after the call it was given in.)
    now: Vec<u8>,
    described: Packet,
}

extern "C" fn feeds(
    _: Ref,
    packets: *mut u32,
    into: *mut Buffers,
    described: *mut *mut Packet,
    with: *mut c_void,
) -> i32 {
    // SAFETY: `with` is the `Feeding` of the listener this is called for,
    // which outlives the call, and is nobody else's meanwhile; the rest is
    // the converter's, to be filled in.
    unsafe {
        let feeding = &mut *with.cast::<Feeding>();
        feeding.now = feeding.left.pop_front().unwrap_or_default();
        let len = feeding.now.len() as u32;
        (*into).many = 1;
        (*into).len = len;
        (*into).data = feeding.now.as_mut_ptr().cast();
        // (None, and nothing wrong, is that there are no more.)
        *packets = u32::from(len > 0);
        if !described.is_null() {
            feeding.described = Packet {
                at: 0,
                frames: 0,
                len,
            };
            *described = &raw mut feeding.described;
        }
        0
    }
}

impl Listener {
    /// `entry` is what the film's index says of its sound; `quicktime`,
    /// whether the film is one of QuickTime's own, which has that in another
    /// form. None if it is not sound that is decoded here.
    pub fn new(entry: &[u8], quicktime: bool) -> Option<Self> {
        let _pool = Pool::new();
        // SAFETY: as in `Pictures::new`; what is read of the description is
        // read while it is held, and no more of it than it says there is.
        unsafe {
            let flavor = match quicktime {
                true => std::ptr::null(),
                false => kCMSoundDescriptionFlavor_ISOFamily,
            };
            let mut format = std::ptr::null();
            CMAudioFormatDescriptionCreateFromBigEndianSoundDescriptionData(
                std::ptr::null(),
                entry.as_ptr(),
                entry.len(),
                flavor,
                &raw mut format,
            );
            let format = Held::of(format)?;
            let from = CMAudioFormatDescriptionGetStreamBasicDescription(format.0);
            let from = *from.as_ref()?;
            // (Sound that is not pressed is in samples of a few bytes each,
            // and not in packets.)
            if from.kind == PLAIN_SOUND
                || !(8_000.0..=96_000.0).contains(&from.rate)
                || !(1..=MOST_CHANNELS).contains(&from.channels)
            {
                return None;
            }
            let to = Stream {
                kind: PLAIN_SOUND,
                flags: WHOLE_NUMBERS,
                packet_bytes: 2 * from.channels,
                packet_frames: 1,
                frame_bytes: 2 * from.channels,
                channel_bits: 16,
                reserved: 0,
                ..from
            };
            let mut converter = std::ptr::null();
            if AudioConverterNew(&raw const from, &raw const to, &raw mut converter) != 0
                || converter.is_null()
            {
                return None;
            }
            let made = Self {
                converter,
                rate: from.rate as u32,
                channels: from.channels as usize,
                feeding: Feeding::default(),
            };
            let mut len = 0;
            let cookie = CMAudioFormatDescriptionGetMagicCookie(format.0, &raw mut len);
            if !cookie.is_null() && len > 0 {
                AudioConverterSetProperty(made.converter, COOKIE, len as u32, cookie.cast());
            }
            Some(made)
        }
    }

    /// How many frames of it there are to a second.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// What comes next is not what follows.
    pub fn begin(&mut self) {
        // SAFETY: a converter of the system's.
        unsafe { AudioConverterReset(self.converter) };
        self.feeding.left.clear();
    }

    /// How many packets it has and has not decoded.
    pub fn waiting(&self) -> usize {
        self.feeding.left.len()
    }

    /// Give it the next packet.
    pub fn give(&mut self, packet: Vec<u8>) {
        if !packet.is_empty() {
            self.feeding.left.push_back(packet);
        }
    }

    /// Decode some of what it has: left and right by turns, two numbers to a
    /// frame. Nothing, once that was all.
    pub fn take(&mut self) -> Vec<i16> {
        let _pool = Pool::new();
        let mut some = vec![0i16; AT_A_TIME as usize * self.channels];
        let mut into = Buffers {
            many: 1,
            _room: 0,
            channels: self.channels as u32,
            len: (some.len() * 2) as u32,
            data: some.as_mut_ptr().cast(),
        };
        let mut frames = AT_A_TIME;
        // SAFETY: the buffer has room for as many frames as are asked for,
        // and what it is fed from outlives the converter.
        unsafe {
            AudioConverterFillComplexBuffer(
                self.converter,
                feeds,
                (&raw mut self.feeding).cast(),
                &raw mut frames,
                &raw mut into,
                std::ptr::null_mut(),
            );
        }
        let made = (frames.min(AT_A_TIME) as usize) * self.channels;
        let made = some[..made].chunks_exact(self.channels);
        made.flat_map(mixed).collect()
    }
}

/// What is heard left and right of a frame of so many channels. (Of more
/// than two, all of them on both sides: nobody watches a film here for where
/// its sound comes from.)
fn mixed(channels: &[i16]) -> [i16; 2] {
    match channels {
        [] => [0, 0],
        [one] => [*one, *one],
        [left, right] => [*left, *right],
        all => {
            let sum: i32 = all.iter().map(|one| i32::from(*one)).sum();
            [(sum / 2).clamp(i16::MIN.into(), i16::MAX.into()) as i16; 2]
        }
    }
}

// ---- an animated GIF -------------------------------------------------------

/// The most pictures that are gone through of a GIF.
const MOST_PICTURES: usize = 20_000;
/// How long a picture of a GIF is shown that says it is not, or for less
/// than anybody could see: as every browser has it.
const UNSAID: u64 = SECOND / 10;
const LEAST: f64 = 0.011;

/// A GIF, opened.
pub struct Gif<'a> {
    source: Source,
    /// When each of its pictures is over.
    ends: Vec<u64>,
    /// (What it was opened over.)
    _bytes: &'a [u8],
}

impl<'a> Gif<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self, Refusal> {
        let _pool = Pool::new();
        // SAFETY: the bytes outlive what is opened of them, by the lifetime
        // of this; the dictionaries belong to what is held while they are
        // read.
        unsafe {
            let source = source(bytes)?;
            let many = CGImageSourceGetCount(source.source.0).clamp(1, MOST_PICTURES);
            let mut now = 0;
            let ends = (0..many).map(|n| {
                let said = Held::of(CGImageSourceCopyPropertiesAtIndex(
                    source.source.0,
                    n,
                    std::ptr::null(),
                ));
                let said = said.and_then(|said| {
                    let gif = CFDictionaryGetValue(said.0, kCGImagePropertyGIFDictionary);
                    if gif.is_null() {
                        return None;
                    }
                    let unclamped = seconds(gif, kCGImagePropertyGIFUnclampedDelayTime);
                    unclamped.or_else(|| seconds(gif, kCGImagePropertyGIFDelayTime))
                });
                now += match said {
                    Some(time) if time > LEAST && time < 3600.0 => (time * SECOND as f64) as u64,
                    _ => UNSAID,
                };
                now
            });
            let ends = ends.collect();
            Ok(Self {
                source,
                ends,
                _bytes: bytes,
            })
        }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.source.width as u32, self.source.height as u32)
    }

    pub fn ends(&self) -> &[u64] {
        &self.ends
    }

    /// One of its pictures, for so much room, as a film's are sent.
    pub fn picture(&mut self, n: usize, room: (u32, u32)) -> Result<Decoded, Refusal> {
        let (w, h) = kept_in(self.size(), room);
        self.source.frame = n;
        // SAFETY: opened by `new`, over bytes that are still there.
        let mut picture = unsafe { decoded_from(&self.source, w.max(h), true)? };
        for pixel in picture.rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Ok(picture)
    }
}

/// A number of seconds out of a dictionary of the system's.
///
/// # Safety
/// As for `number`.
unsafe fn seconds(dictionary: Ref, key: Ref) -> Option<f64> {
    // SAFETY: by the caller's word; as in `number`.
    unsafe {
        let value = CFDictionaryGetValue(dictionary, key);
        if value.is_null() || CFGetTypeID(value) != CFNumberGetTypeID() {
            return None;
        }
        let mut out = 0f64;
        (CFNumberGetValue(value, NUMBER_F64, (&raw mut out).cast()) != 0).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_that_was_wanted_and_is_not_there_was_refused_whatever_is_said_of_it() {
        for (status, refused, shots, wanted, taken) in [
            (0, false, vec![(7, ())], true, true),
            // One before it may come with it.
            (0, false, vec![(6, ()), (7, ())], true, true),
            (0, false, vec![], false, true),
            // Nothing is said to be wrong, and there is none; or another.
            (0, false, vec![], true, false),
            (0, false, vec![(6, ())], true, false),
            (-12_909, false, vec![(7, ())], true, false),
            (0, true, vec![(7, ())], true, false),
            (0, true, vec![], false, false),
        ] {
            let said = format!("{status} {refused} {shots:?} {wanted}");
            let came = what_came(status, refused, shots.clone(), 7, wanted);
            assert_eq!(came, if taken { Ok(shots) } else { Err(Refused) }, "{said}");
        }
    }
}
