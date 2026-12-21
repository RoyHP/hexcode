//! A picture put on the system's clipboard, in one form or several, each
//! under the system's name for its kind: the file itself where it is of
//! a kind apps take from the clipboard, and its pixels as a TIFF, which
//! every app that takes pictures takes.

use objc2::{
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject},
};
use objc2_foundation::{NSData, NSString};

/// Put a picture on the clipboard in the place of what is there: each
/// of its `forms`, a kind (`public.png`...) and the bytes. Returns
/// whether all of them were put there.
pub fn put(forms: &[(&str, Vec<u8>)]) -> bool {
    let Some(class) = AnyClass::get(c"NSPasteboard") else {
        return false;
    };
    // SAFETY: the class has the method, which takes nothing and gives
    // the one clipboard there is, or nothing.
    let board: Option<Retained<AnyObject>> = unsafe { msg_send![class, generalPasteboard] };
    board.is_some_and(|board| put_on(&board, forms))
}

/// Put a picture on a pasteboard, in the place of what is there.
fn put_on(board: &AnyObject, forms: &[(&str, Vec<u8>)]) -> bool {
    // SAFETY: `board` is a pasteboard, which has the method: it takes
    // nothing and gives a whole number.
    let _: isize = unsafe { msg_send![board, clearContents] };
    let mut all = !forms.is_empty();
    for (kind, bytes) in forms {
        let data = NSData::with_bytes(bytes);
        let kind = NSString::from_str(kind);
        // SAFETY: a pasteboard takes data and the name of its kind by
        // this method, and says whether it took them.
        let took: bool = unsafe { msg_send![board, setData: &*data, forType: &*kind] };
        all &= took;
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_put_on_a_pasteboard_is_there_as_a_tiff() {
        // A pasteboard of the test's own, never the clipboard: made
        // under a name nothing else has, and let go at the end.
        let class = AnyClass::get(c"NSPasteboard").expect("the pasteboard class");
        // SAFETY: the class has the method, which takes nothing and
        // gives a pasteboard.
        let board: Retained<AnyObject> = unsafe { msg_send![class, pasteboardWithUniqueName] };
        let png = b"\x89PNG\r\n\x1a\n and what would be the rest of a picture".to_vec();
        let tiff = b"II*\0 and what would be the rest of another".to_vec();
        assert!(put_on(
            &board,
            &[("public.png", png.clone()), ("public.tiff", tiff.clone())]
        ));
        let held = |kind: &str| -> Option<Vec<u8>> {
            let kind = NSString::from_str(kind);
            // SAFETY: a pasteboard gives the data it holds of a kind, or
            // nothing.
            let held: Option<Retained<NSData>> = unsafe { msg_send![&*board, dataForType: &*kind] };
            held.map(|data| data.to_vec())
        };
        assert_eq!(held("public.png"), Some(png));
        assert_eq!(held("public.tiff"), Some(tiff));
        // Another put takes the place of all that was there.
        assert!(put_on(&board, &[("public.tiff", b"II*\0".to_vec())]));
        assert_eq!(held("public.tiff"), Some(b"II*\0".to_vec()));
        assert_eq!(held("public.png"), None);
        // (Nothing to put is nothing put.)
        assert!(!put_on(&board, &[]));
        // SAFETY: a pasteboard is let go by this method, which takes
        // nothing and gives nothing.
        let () = unsafe { msg_send![&*board, releaseGlobally] };
    }
}
