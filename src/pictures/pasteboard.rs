//! A picture put on the system's clipboard, in one form or several, each
//! under the system's name for its kind: the file itself where it is of
//! a kind apps take from the clipboard, and its pixels as a TIFF, which
//! every app that takes pictures takes. And what is on the clipboard read
//! from it ([`Board`]), for a paste: which kinds of thing, and of those
//! the files named there or a picture's bytes. (What is made of that is
//! in `crate::clipboard`; text is not read here.)

use std::path::PathBuf;

use objc2::{
    msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyClass, AnyObject},
};
use objc2_foundation::{NSArray, NSData, NSString};

/// The kind a file on the clipboard is under, and the kind an address is
/// (of a page, or of the picture that was copied from one).
const FILE: &str = "public.file-url";
const ADDRESS: &str = "public.url";
const TEXT: &str = "public.utf8-plain-text";

/// The one clipboard there is.
fn general() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"NSPasteboard")?;
    // SAFETY: the class has the method, which takes nothing and gives
    // the one clipboard there is, or nothing.
    unsafe { msg_send![class, generalPasteboard] }
}

/// Put a picture on the clipboard in the place of what is there: each
/// of its `forms`, a kind (`public.png`...) and the bytes. Returns
/// whether all of them were put there.
pub fn put(forms: &[(&str, Vec<u8>)]) -> bool {
    general().is_some_and(|board| put_on(&board, forms))
}

/// What a pasteboard has of a kind that was asked of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    /// Nothing of that kind.
    Nothing,
    /// So many bytes, which is more than was asked for: they are not
    /// taken.
    TooLarge(u64),
    Bytes(Vec<u8>),
}

/// A pasteboard, to read what is on it.
///
/// Asking for the kinds reads nothing of what is there. All else does,
/// and is what macOS may ask the user about (see `crate::clipboard`).
pub struct Board(Retained<AnyObject>);

impl Board {
    /// The clipboard.
    pub fn general() -> Option<Self> {
        general().map(Self)
    }

    /// The kinds of what is on it, by the system's names for them.
    pub fn kinds(&self) -> Vec<String> {
        // SAFETY: a pasteboard has the method: it takes nothing, and
        // gives a list of names, or nothing.
        let kinds: Option<Retained<NSArray<NSString>>> = unsafe { msg_send![&*self.0, types] };
        kinds.map_or_else(Vec::new, |kinds| {
            kinds.iter().map(|kind| kind.to_string()).collect()
        })
    }

    /// What it has of a kind, if that is no more than `most` bytes.
    pub fn held(&self, kind: &str, most: u64) -> Held {
        // (What the system gives is let go here, once it is copied: the
        // picture of a whole screen is sixty megabytes and more.)
        autoreleasepool(|_| {
            let kind = NSString::from_str(kind);
            // SAFETY: a pasteboard gives the data it holds of a kind by
            // this method, or nothing.
            let data: Option<Retained<NSData>> =
                unsafe { msg_send![&*self.0, dataForType: &*kind] };
            match data {
                None => Held::Nothing,
                Some(data) if data.len() as u64 > most => Held::TooLarge(data.len() as u64),
                Some(data) => Held::Bytes(data.to_vec()),
            }
        })
    }

    fn string(&self, kind: &str) -> Option<String> {
        let kind = NSString::from_str(kind);
        // SAFETY: a pasteboard gives what it holds of a kind as text by
        // this method, or nothing.
        let text: Option<Retained<NSString>> =
            unsafe { msg_send![&*self.0, stringForType: &*kind] };
        text.map(|text| text.to_string())
    }

    /// The address on it, if there is one: of a page, or of a picture
    /// copied from one.
    pub fn address(&self) -> Option<String> {
        self.string(ADDRESS)
    }

    /// The files on it, in their order, by their paths; and the text that
    /// is there beside them (the Finder puts their names).
    pub fn files(&self) -> (Vec<PathBuf>, String) {
        // SAFETY: a pasteboard has the method: it takes nothing, and
        // gives a list of the things on it, or nothing.
        let items: Option<Retained<NSArray<AnyObject>>> =
            unsafe { msg_send![&*self.0, pasteboardItems] };
        let kind = NSString::from_str(FILE);
        let files = items.map_or_else(Vec::new, |items| {
            items
                .iter()
                .filter_map(|item| {
                    // SAFETY: each is a thing on a pasteboard, which gives
                    // what it holds of a kind as text by this method, or
                    // nothing.
                    let url: Option<Retained<NSString>> =
                        unsafe { msg_send![&*item, stringForType: &*kind] };
                    file_path(&*url?)
                })
                .collect()
        });
        (files, self.string(TEXT).unwrap_or_default())
    }
}

/// The path of the file an address is of; none if it is not a file's.
/// The Finder writes some by the file's number on its disk
/// (`file:///.file/id=…`), which only the system can follow.
fn file_path(url: &NSString) -> Option<PathBuf> {
    let class = AnyClass::get(c"NSURL")?;
    // SAFETY: the class makes an address of text by this method, or
    // gives nothing; what it makes has the methods asked of it, which
    // take nothing and give a yes or no, another address or nothing, and
    // text or nothing.
    let path: Option<Retained<NSString>> = unsafe {
        let url: Option<Retained<AnyObject>> = msg_send![class, URLWithString: url];
        let url = url?;
        let is_file: bool = msg_send![&*url, isFileURL];
        if !is_file {
            return None;
        }
        let by_path: Option<Retained<AnyObject>> = msg_send![&*url, filePathURL];
        msg_send![&*by_path?, path]
    };
    let path = PathBuf::from(path?.to_string());
    path.is_absolute().then_some(path)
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

    /// A pasteboard of the test's own, never the clipboard, let go at
    /// the end.
    struct Own(Board);

    impl Own {
        fn new() -> Self {
            let class = AnyClass::get(c"NSPasteboard").expect("the pasteboard class");
            // SAFETY: the class has the method, which takes nothing and
            // gives a pasteboard.
            Self(Board(unsafe { msg_send![class, pasteboardWithUniqueName] }))
        }

        /// Put things on it, each of so many kinds with text for each.
        fn hold(&self, things: &[&[(&str, &str)]]) {
            let class = AnyClass::get(c"NSPasteboardItem").expect("the class of a thing on one");
            let items: Vec<Retained<AnyObject>> = things
                .iter()
                .map(|kinds| {
                    // SAFETY: the class makes one by this method, and it
                    // takes text and the name of its kind by the other.
                    unsafe {
                        let item: Retained<AnyObject> = msg_send![class, new];
                        for (kind, text) in *kinds {
                            let (kind, text) = (NSString::from_str(kind), NSString::from_str(text));
                            let took: bool = msg_send![&*item, setString: &*text, forType: &*kind];
                            assert!(took);
                        }
                        item
                    }
                })
                .collect();
            let items = NSArray::from_retained_slice(&items);
            // SAFETY: a pasteboard is emptied by the one method and takes
            // a list of things by the other.
            unsafe {
                let _: isize = msg_send![&*self.0.0, clearContents];
                let took: bool = msg_send![&*self.0.0, writeObjects: &*items];
                assert!(took);
            }
        }
    }

    impl Drop for Own {
        fn drop(&mut self) {
            // SAFETY: a pasteboard is let go by this method, which takes
            // nothing and gives nothing.
            let () = unsafe { msg_send![&*self.0.0, releaseGlobally] };
        }
    }

    #[test]
    fn what_is_on_a_pasteboard_is_read_by_kind_and_no_more_than_was_asked_for() {
        let own = Own::new();
        assert!(own.0.kinds().is_empty());
        assert_eq!(own.0.held("public.png", 100), Held::Nothing);
        assert_eq!(own.0.files(), (Vec::new(), String::new()));
        assert_eq!(own.0.address(), None);
        let png = b"\x89PNG\r\n\x1a\n and the rest".to_vec();
        assert!(put_on(&own.0.0, &[("public.png", png.clone())]));
        assert!(own.0.kinds().iter().any(|kind| kind == "public.png"));
        assert!(!own.0.kinds().iter().any(|kind| kind == TEXT));
        let long = png.len() as u64;
        assert_eq!(own.0.held("public.png", long), Held::Bytes(png));
        assert_eq!(own.0.held("public.png", long - 1), Held::TooLarge(long));
        assert_eq!(own.0.held("public.jpeg", long), Held::Nothing);
    }

    #[test]
    fn files_copied_in_the_finder_are_read_as_paths_whichever_way_they_are_named() {
        let dir = std::env::temp_dir().join(format!("hexcode-board-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // (As the system itself names it: the temporary folder is reached
        // by a link.)
        let dir = dir.canonicalize().unwrap();
        let (one, two) = (dir.join("a chart.png"), dir.join("caf\u{e9}.txt"));
        for file in [&one, &two] {
            std::fs::write(file, b"x").unwrap();
        }
        let url = |path: &std::path::Path, by_number: bool| -> String {
            let class = AnyClass::get(c"NSURL").unwrap();
            let path = NSString::from_str(path.to_str().unwrap());
            // SAFETY: the class makes a file's address of a path by this
            // method, and an address gives one by the file's number, and
            // its text, by the others.
            unsafe {
                let mut url: Retained<AnyObject> = msg_send![class, fileURLWithPath: &*path];
                if by_number {
                    url = msg_send![&*url, fileReferenceURL];
                }
                let text: Retained<NSString> = msg_send![&*url, absoluteString];
                text.to_string()
            }
        };
        let (plain, numbered) = (url(&one, false), url(&two, true));
        assert!(plain.ends_with("a%20chart.png"), "{plain}");
        assert!(numbered.starts_with("file:///.file/id="), "{numbered}");
        let own = Own::new();
        own.hold(&[
            &[(FILE, &plain), (TEXT, "a chart.png")],
            &[(FILE, &numbered), (TEXT, "caf\u{e9}.txt")],
            // (Something that is no file is no file.)
            &[(ADDRESS, "https://example.com/a.png")],
        ]);
        let (files, text) = own.0.files();
        let same = |a: &std::path::Path, b: &std::path::Path| {
            // (One letter may be written two ways in a file's name.)
            assert_eq!(a.canonicalize().unwrap(), b.canonicalize().unwrap());
        };
        assert_eq!(files.len(), 2);
        same(&files[0], &one);
        same(&files[1], &two);
        assert!(
            text.contains("a chart.png") && text.contains("caf\u{e9}.txt"),
            "{text:?}"
        );
        // An address is read as one, and is not a file.
        own.hold(&[&[(ADDRESS, "https://example.com/a.png")]]);
        assert_eq!(
            own.0.address().as_deref(),
            Some("https://example.com/a.png")
        );
        assert!(own.0.files().0.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
