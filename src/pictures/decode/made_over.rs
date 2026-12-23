//! A picture of one kind written out again as another, as large as it is,
//! by the system's own decoders and encoders: what is done in a process
//! apart for `convert`, which decides what is made of what.

use super::*;
use crate::pictures::convert::{self, Page};

/// The largest picture in a file, written out again as a file of the kind
/// that [`convert::made_as`] says.
///
/// The picture is not scaled and nothing is drawn under it: it stays in
/// its own colours, as large as it was and as see-through as it was.
pub fn made_over(bytes: &[u8]) -> Result<Vec<u8>, Refusal> {
    #[cfg(test)]
    if !crate::pictures::may_be_tested(crate::pictures::kind_of(bytes)) {
        return Err(Refusal::Broken);
    }
    let kind = crate::pictures::kind_of(bytes).ok_or(Refusal::Broken)?;
    let length = isize::try_from(bytes.len()).map_err(|_| Refusal::Broken)?;
    let _pool = Pool::new();
    // SAFETY: the system's functions are called as they are declared, on
    // what they made, each thing held for as long as what was made from
    // it; `bytes` outlives the data made over it (which is told not to
    // free it); and what a property's value is is asked before it is read.
    unsafe {
        let data = Held::of(CFDataCreateWithBytesNoCopy(
            std::ptr::null(),
            bytes.as_ptr(),
            length,
            kCFAllocatorNull,
        ))
        .ok_or(Refusal::Broken)?;
        let unkept = dictionary(&[(kCGImageSourceShouldCache, kCFBooleanFalse)])?;
        let source =
            Held::of(CGImageSourceCreateWithData(data.0, unkept.0)).ok_or(Refusal::Broken)?;
        // What the system takes it for is what it would decode it as,
        // whatever it begins as.
        let known = super::kind(source.0);
        if !known.is_some_and(|kind| crate::pictures::DECODED.contains(&kind.as_str())) {
            return Err(Refusal::Broken);
        }
        let page = |index: usize| -> Option<Page> {
            let said = CGImageSourceCopyPropertiesAtIndex(source.0, index, unkept.0);
            let said = Held::of(said)?;
            let whole = |key: Ref| number(said.0, key).and_then(|n| u64::try_from(n).ok());
            let alpha = CFDictionaryGetValue(said.0, kCGImagePropertyHasAlpha);
            let colours = CFDictionaryGetValue(said.0, kCGImagePropertyColorModel);
            let grey = !colours.is_null() && CFEqual(colours, kCGImagePropertyColorModelGray) != 0;
            Some(Page {
                index,
                width: whole(kCGImagePropertyPixelWidth)?,
                height: whole(kCGImagePropertyPixelHeight)?,
                turn: whole(kCGImagePropertyOrientation).unwrap_or(1),
                see_through: !alpha.is_null() && CFEqual(alpha, kCFBooleanTrue) != 0,
                deep_grey: grey && whole(kCGImagePropertyDepth).is_some_and(|bits| bits > 8),
            })
        };
        let pages = CGImageSourceGetCount(source.0).min(convert::PAGES);
        let page = convert::largest((0..pages).filter_map(page))?;
        let made = match convert::made_as(kind, &page) {
            "public.jpeg" => c"public.jpeg",
            _ => c"public.png",
        };
        if page.turn <= 1 {
            return written(made, convert::QUALITY, |into, how| {
                CGImageDestinationAddImageFromSource(into, source.0, page.index, how);
            });
        }
        // One that lies on its side is set upright: not everything that
        // reads a PNG heeds a note saying how it lies.
        let side = page.width.max(page.height) as i64;
        let side = Held::of(CFNumberCreate(
            std::ptr::null(),
            NUMBER_I64,
            (&raw const side).cast(),
        ))
        .ok_or(Refusal::Broken)?;
        let upright = dictionary(&[
            (kCGImageSourceCreateThumbnailFromImageAlways, kCFBooleanTrue),
            (kCGImageSourceCreateThumbnailWithTransform, kCFBooleanTrue),
            (kCGImageSourceThumbnailMaxPixelSize, side.0),
            (kCGImageSourceShouldCache, kCFBooleanFalse),
        ])?;
        let image = CGImageSourceCreateThumbnailAtIndex(source.0, page.index, upright.0);
        let image = Held::of(image).ok_or(Refusal::Broken)?;
        written(made, convert::QUALITY, |into, how| {
            CGImageDestinationAddImage(into, image.0, how);
        })
    }
}
