//! A picture put on the system's clipboard, in one form or several, each
//! under the system's name for its kind: the file itself where it is of
//! a kind apps take from the clipboard, and its pixels as a TIFF, which
//! every app that takes pictures takes. And what is on the clipboard read
//! from it ([`Board`]), for a paste. (What is made of that is in
//! `crate::clipboard`.)

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use objc2::{
    msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyClass, AnyObject},
};
use objc2_foundation::{NSArray, NSData, NSString};

use crate::clipboard::{File, Files};

/// The kind a file on the clipboard is under, the kind an address is (of a
/// page, or of the picture that was copied from one), and text.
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
/// Asking for the kinds, and how many times it was written to, reads
/// nothing of what is there. All else does: it is what macOS may ask the
/// user about, and what is waited for until whoever put it there has it
/// ready. So it is only done in a process of its own (see
/// `clipboard::apart`), which has the one other reason that AppKit does
/// not say a pasteboard may be used by two threads at once, as it would be
/// if one were left waiting while the window asked for the kinds.
pub struct Board(Retained<AnyObject>);

impl Board {
    /// The clipboard.
    pub fn general() -> Option<Self> {
        general().map(Self)
    }

    /// A pasteboard of a test's own, by its name.
    #[cfg(test)]
    pub fn named(name: &str) -> Option<Self> {
        let class = AnyClass::get(c"NSPasteboard")?;
        let name = NSString::from_str(name);
        // SAFETY: the class has the method, which takes a name and gives
        // the pasteboard of that name.
        let board: Option<Retained<AnyObject>> =
            unsafe { msg_send![class, pasteboardWithName: &*name] };
        board.map(Self)
    }

    /// How many times something was put on it: another number, and what is
    /// on it is not what was.
    pub fn count(&self) -> isize {
        // SAFETY: a pasteboard has the method: it takes nothing and gives
        // a whole number.
        unsafe { msg_send![&*self.0, changeCount] }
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

    /// The text on it, if there is any.
    pub fn text(&self) -> Option<String> {
        self.string(TEXT)
    }

    /// The things on it, as many as there are by now.
    fn items(&self) -> Option<Retained<NSArray<AnyObject>>> {
        // SAFETY: a pasteboard has the method: it takes nothing, and
        // gives a list of the things on it, or nothing.
        unsafe { msg_send![&*self.0, pasteboardItems] }
    }

    /// The files on it, once all of them are: when many were copied, they
    /// go on arriving after it counts as written to, and nothing says that
    /// the last has. So they are read until there are as many a moment
    /// later. None if that never comes.
    pub fn files(&self, most: usize) -> Option<Files> {
        let there = || self.items().map_or(0, |items| items.len());
        all_there(|| self.files_by_now(most), there)
    }

    /// The files on it, in their order, each with the text that is there
    /// for it (the Finder puts its name), and the text of what is there and
    /// is no file. If there are more than `most`, only how many.
    fn files_by_now(&self, most: usize) -> Files {
        let Some(items) = self.items() else {
            return Files::default();
        };
        let count = items.len();
        if count > most {
            return Files {
                count,
                ..Files::default()
            };
        }
        let mut found = Files {
            count,
            ..Files::default()
        };
        let (file, text) = (NSString::from_str(FILE), NSString::from_str(TEXT));
        for item in items.iter() {
            let string = |kind: &NSString| {
                // SAFETY: each is a thing on a pasteboard, which gives
                // what it holds of a kind as text by this method, or
                // nothing.
                let held: Option<Retained<NSString>> =
                    unsafe { msg_send![&*item, stringForType: kind] };
                held
            };
            let beside = string(&text).map(|text| text.to_string());
            let beside = beside.unwrap_or_default();
            match string(&file).and_then(|url| file_path(&url)) {
                Some(path) => {
                    // (Asked only where the text is not its name: it is
                    // another look at the disk.)
                    let own = (path.file_name()).is_some_and(|n| n.to_string_lossy() == beside);
                    let asked = !own && !beside.is_empty();
                    found.files.push(File {
                        shown: asked.then(|| shown(&path)).flatten(),
                        path,
                        beside,
                    });
                }
                None if !beside.is_empty() => {
                    found.other.push_str(&beside);
                    found.other.push('\n');
                }
                None => {}
            }
        }
        found
    }
}

/// The files that are read, once there are as many a moment later: read
/// again until there are, and given up after a while.
///
/// The longer they take to arrive, the longer may be between two of them: of
/// a thousand, on a Mac with much else to do, up to a seventh of a second;
/// of a hundred, a few thousandths. A few are not waited for as long: that
/// would be felt at each paste of one.
fn all_there(mut read: impl FnMut() -> Files, there: impl Fn() -> usize) -> Option<Files> {
    const TRIES: usize = 100;
    const FEW: usize = 50;
    (0..TRIES).find_map(|_| {
        let found = read();
        let moment = if found.count > FEW { 150 } else { 20 };
        std::thread::sleep(Duration::from_millis(moment));
        (found.count > 0 && found.count == there()).then_some(found)
    })
}

/// What the Finder calls a file, where that is not its name.
fn shown(path: &Path) -> Option<String> {
    let class = AnyClass::get(c"NSFileManager")?;
    let whole = NSString::from_str(path.to_str()?);
    // SAFETY: the class has the one method, which takes nothing and gives
    // the one there is; and that has the other, which takes a path and
    // gives the name it is shown under.
    let name: Option<Retained<NSString>> = unsafe {
        let files: Option<Retained<AnyObject>> = msg_send![class, defaultManager];
        msg_send![&*files?, displayNameAtPath: &*whole]
    };
    let name = name?.to_string();
    let same = path
        .file_name()
        .is_some_and(|own| own.to_string_lossy() == name);
    (!same).then_some(name)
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
pub(crate) mod tests {
    use super::*;

    /// A pasteboard of a test's own, never the clipboard: made under a
    /// name nothing else has, and let go at the end.
    pub(crate) struct Own(Board);

    impl Own {
        pub(crate) fn new() -> Self {
            use std::sync::atomic::{AtomicU32, Ordering};
            static MADE: AtomicU32 = AtomicU32::new(0);
            // (Not by the system's way of making one under a name of its
            // own: that is the time, and two tests that ask at the same
            // moment are given the same one.)
            let number = MADE.fetch_add(1, Ordering::SeqCst);
            let name = format!("hexcode-test-{}-{number}", std::process::id());
            Self(Board::named(&name).expect("a pasteboard"))
        }

        pub(crate) fn board(&self) -> &Board {
            &self.0
        }

        /// What another process finds it by.
        pub(crate) fn name(&self) -> String {
            // SAFETY: a pasteboard has a name, which this method gives.
            let name: Retained<NSString> = unsafe { msg_send![&*self.0.0, name] };
            name.to_string()
        }

        pub(crate) fn put(&self, forms: &[(&str, Vec<u8>)]) {
            assert!(put_on(&self.0.0, forms));
        }

        /// Put things on it, each of so many kinds with text for each.
        pub(crate) fn hold(&self, things: &[&[(&str, &str)]]) {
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
    fn a_picture_put_on_a_pasteboard_is_there_as_a_tiff() {
        let own = Own::new();
        let png = b"\x89PNG\r\n\x1a\n and what would be the rest of a picture".to_vec();
        let tiff = b"II*\0 and what would be the rest of another".to_vec();
        own.put(&[("public.png", png.clone()), ("public.tiff", tiff.clone())]);
        let held = |kind: &str| own.0.held(kind, 1000);
        assert_eq!(held("public.png"), Held::Bytes(png));
        assert_eq!(held("public.tiff"), Held::Bytes(tiff));
        // Another put takes the place of all that was there.
        own.put(&[("public.tiff", b"II*\0".to_vec())]);
        assert_eq!(held("public.tiff"), Held::Bytes(b"II*\0".to_vec()));
        assert_eq!(held("public.png"), Held::Nothing);
        // (Nothing to put is nothing put.)
        assert!(!put_on(&own.0.0, &[]));
    }

    #[test]
    fn what_is_on_a_pasteboard_is_read_by_kind_and_no_more_than_was_asked_for() {
        let own = Own::new();
        assert!(own.0.kinds().is_empty());
        assert_eq!(own.0.held("public.png", 100), Held::Nothing);
        assert_eq!(own.0.files_by_now(10), Files::default());
        // (Files that never come are waited for, and then said not to have.)
        assert_eq!(own.0.files(10), None);
        assert_eq!((own.0.address(), own.0.text()), (None, None));
        let count = own.0.count();
        let png = b"\x89PNG\r\n\x1a\n and the rest".to_vec();
        own.put(&[("public.png", png.clone())]);
        // (What was on it once is known from what is by the count.)
        assert_ne!(own.0.count(), count);
        assert_eq!(own.0.count(), Board::named(&own.name()).unwrap().count());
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
        let (one, two) = (dir.join("a chart.png"), dir.join("two\nlines .txt"));
        for file in [&one, &two] {
            std::fs::write(file, b"x").unwrap();
        }
        let url = |path: &Path, by_number: bool| -> String {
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
            &[(FILE, &numbered), (TEXT, "two\nlines .txt")],
            // (Something that is no file is no file.)
            &[(ADDRESS, "https://example.com/a.png"), (TEXT, "a page")],
        ]);
        let found = own.0.files(3).unwrap();
        // (What the system shows a line break as is its own affair.)
        let read = |file: &File| (file.path.clone(), file.beside.clone());
        let both = [
            (one, "a chart.png".to_owned()),
            (two, "two\nlines .txt".to_owned()),
        ];
        assert_eq!(found.count, 3);
        assert_eq!(found.files.iter().map(read).collect::<Vec<_>>(), both);
        assert_eq!(found.other, "a page\n");
        // More than are asked for: how many, and no more is read.
        let many = own.0.files(2).unwrap();
        assert_eq!((many.count, many.files.len()), (3, 0));
        // An address is read as one, and is not a file.
        own.hold(&[&[(ADDRESS, "https://example.com/a.png")]]);
        let address = own.0.address();
        assert_eq!(address.as_deref(), Some("https://example.com/a.png"));
        assert!(own.0.files_by_now(10).files.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_is_still_arriving_is_read_again_until_it_has_all_come() {
        use std::cell::Cell;
        let of = |count| Files {
            count,
            ..Files::default()
        };
        // Three more come after each time they are read, until there are ten.
        let (there, reads) = (Cell::new(0), Cell::new(0));
        let read = || {
            reads.set(reads.get() + 1);
            of(there.replace((there.get() + 3).min(10)))
        };
        assert_eq!(all_there(read, || there.get()), Some(of(10)));
        assert_eq!(reads.get(), 5);
        // None is there yet, the first time; and what never stops coming, or
        // never comes, is said not to have.
        let late = Cell::new(0);
        let read = || of(late.replace(late.get() + 1) / 2);
        assert_eq!(all_there(read, || late.get() / 2), Some(of(1)));
        let on = Cell::new(0);
        let read = || of(on.replace(on.get() + 1));
        assert_eq!(all_there(read, || on.get()), None);
        assert_eq!(all_there(|| of(0), || 0), None);
        // Between two of many there may be some time, which is waited for.
        let read_at = Cell::new(None);
        let read = || {
            read_at.set(Some(std::time::Instant::now()));
            of(51)
        };
        let quiet = Cell::new(Duration::ZERO);
        let there = || {
            quiet.set(read_at.get().unwrap().elapsed());
            51
        };
        assert_eq!(all_there(read, there), Some(of(51)));
        assert!(quiet.get() >= Duration::from_millis(150));
    }

    #[test]
    fn each_test_has_a_pasteboard_to_itself_however_many_ask_at_once() {
        let names = std::thread::scope(|scope| {
            let ask = || Own::new().name();
            let asked: Vec<_> = (0..8).map(|_| scope.spawn(ask)).collect();
            let names = asked.into_iter().map(|name| name.join().unwrap());
            names.collect::<std::collections::HashSet<String>>()
        });
        assert_eq!(names.len(), 8);
    }

    #[test]
    fn a_file_is_known_by_what_the_finder_calls_it_too() {
        // (A package's ending is hidden, whatever the language.)
        let dir = std::env::temp_dir().join(format!("hexcode-shown-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("plain")).unwrap();
        assert_eq!(shown(&dir.join("plain")), None);
        // One that is not there is called by its name.
        assert_eq!(shown(&dir.join("gone.png")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
