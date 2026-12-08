//! Text the system puts into one of the app's windows without a key
//! being pressed: dictation, the Emoji & Symbols viewer, and anything
//! else that types for the user.
//!
//! winit's view takes text from the system through
//! `insertText:replacementRange:`, and passes it on only as the end of
//! something an input method was composing (with text marked as being
//! composed, it is `Ime::Commit`). Text inserted with nothing marked is
//! dropped, on the grounds that it is the text of a key, which
//! `KeyboardInput` carries already: and so it is while a key is being
//! pressed. But dictation, and the viewer of emoji and symbols, insert
//! their text with nothing marked and with no key being pressed, and
//! that text went nowhere.
//!
//! So the method is replaced, at run time, in winit's view class (the one
//! `menu` learns from the main window) by one that calls winit's own
//! first, exactly as before, and then hands on the text winit dropped
//! when it was not a key's: nothing was marked as being composed when it
//! came, and no key was going down. To know the second for certain,
//! `keyDown:` is wrapped too, by one that only notes that a key is being
//! dealt with while winit's own runs. So:
//!
//! - A key typed comes with `keyDown:`, and its text with
//!   `KeyboardInput`: the text inserted while it is dealt with is never
//!   handed on here.
//! - What an input method composes comes marked, and winit commits it:
//!   inserted while something is marked, it is never handed on here.
//! - Anything else inserted is handed on here, and winit dropped it;
//!   but for two kinds, kept back to be sure nothing comes twice. Text
//!   that is to take the place of text there already (an accent chosen
//!   with the pointer for the letter held down): what is there has gone
//!   to the program already and cannot be taken back, and the two would
//!   be typed together. And text that comes just after a key went down,
//!   though outside its `keyDown:` (an input method that commits a moment
//!   after the key): the key's own text may have gone already. (The app's
//!   current event is the last one taken from the queue, not one being
//!   dealt with: it stays a key going down until another comes, and the
//!   microphone key is often the system's alone. So it counts only while
//!   it is a tenth of a second old at most: text dictated after typing is
//!   not taken for the late text of the last key.)
//!
//! And one thing is put right in winit's view. winit commits what was
//! marked without unmarking it, and leaves itself waiting for the key
//! that committed it, which it swallows: right for a key that commits
//! (Return, to choose Japanese), but a commit with no key (a candidate
//! clicked, the window losing the keyboard while something is composed,
//! dictation that marks its words first) left the next Return, Backspace,
//! arrow or Ctrl+C swallowed. After such a commit, and only outside a
//! key, the view is told that nothing is marked any more, as an input
//! method tells it (`setMarkedText:` with nothing): winit forgets the
//! marked text and waits for nothing, and says so as an empty
//! `Ime::Preedit`, the end of what was composed. (Not `unmarkText`, which
//! would also have the input method throw away anything it is still
//! composing after a part of it was committed.)
//!
//! Each piece of text goes, once, to the window whose view it was
//! inserted into, through the event loop (`take` gives what has come,
//! and the app is woken for it) and then the same way as text an input
//! method commits.
//!
//! Should either method not be found in winit's view as it is expected
//! (another version of winit, say), neither is replaced, and the app is
//! as it was without this.

use std::{
    cell::Cell,
    ffi::CStr,
    panic::AssertUnwindSafe,
    sync::{Mutex, OnceLock},
};

use objc2::{
    Encode, Encoding, msg_send,
    runtime::{AnyClass, AnyObject, Imp, Method, Sel},
    sel,
};
use objc2_foundation::NSString;

/// A range of characters, as the system passes one (`NSRange`).
#[repr(C)]
#[derive(Clone, Copy)]
struct Range {
    location: usize,
    length: usize,
}

// SAFETY: two words, as the system's NSRange is, and named as it is.
unsafe impl Encode for Range {
    const ENCODING: Encoding = Encoding::Struct("_NSRange", &[usize::ENCODING, usize::ENCODING]);
}

/// winit's `insertText:replacementRange:` and `keyDown:`, as they were.
type InsertText = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, Range);
type KeyDown = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);

static INSERT_TEXT: OnceLock<InsertText> = OnceLock::new();
static KEY_DOWN: OnceLock<KeyDown> = OnceLock::new();

/// What each method's arguments are, as the runtime writes them (with
/// the sizes and places it may put between them taken out): the text
/// and the range, and the event.
const INSERT_TEXT_TYPES: &str = "v@:@{_NSRange=QQ}";
const KEY_DOWN_TYPES: &str = "v@:@";

/// No place at all (`NSNotFound`): a range at it replaces nothing.
const NOT_FOUND: usize = isize::MAX as usize;
/// An NSEvent of a key going down (`NSEventTypeKeyDown`).
const KEY_DOWN_EVENT: usize = 10;
/// How long after a key went down text may still be its, in seconds.
const KEY_LATE: f64 = 0.1;

/// Text inserted and not yet taken, with the view it was inserted into.
static INSERTED: Mutex<Vec<(usize, String)>> = Mutex::new(Vec::new());
/// How the app is woken for it: set once, when the methods are replaced.
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

thread_local! {
    /// How many keys are being dealt with by winit's views just now (one,
    /// or none: a key's handling may hand a key on, as Settings… does).
    static KEYS: Cell<u32> = const { Cell::new(0) };
}

/// What is known of text inserted, as it comes.
#[derive(Clone, Copy, Debug, Default)]
struct Came {
    /// Something was marked as being composed: winit commits it.
    marked: bool,
    /// The keys winit's views were dealing with (see `KEYS`).
    keys: u32,
    /// A key went down just before (see `just_after_key`).
    key_event: bool,
    /// It was to take the place of text there already.
    replaces: bool,
}

/// Whether text inserted is to be handed on: winit dropped it, it was no
/// key's, and nothing would come twice of it (see the top of this file).
fn hand_on(came: Came) -> bool {
    !came.marked && came.keys == 0 && !came.key_event && !came.replaces
}

/// Whether a range of the text there names some of it to replace.
fn replaces(range: Range) -> bool {
    range.location != NOT_FOUND && range.length > 0
}

/// Whether the app's current event, of the kind `kind` and taken from
/// the queue at `at`, is a key that went down just before `now` (both in
/// seconds since the Mac started). It is the last event taken, whenever
/// that was, and not one being dealt with: an old one is no key's.
fn just_after_key(kind: usize, at: f64, now: f64) -> bool {
    kind == KEY_DOWN_EVENT && now - at <= KEY_LATE
}

/// Whether a key went down just now: see `just_after_key`. None did,
/// before there is an application object.
///
/// # Safety
///
/// Main thread.
unsafe fn key_event() -> bool {
    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        static NSApp: *mut AnyObject;
    }
    let Some(processes) = AnyClass::get(c"NSProcessInfo") else {
        return false;
    };
    // SAFETY: the app's one application object, or null before it is
    // made; its current event is an event or nil, an event's type an
    // NSUInteger and its time an NSTimeInterval; the process's info is
    // an object, and the time since the Mac started an NSTimeInterval,
    // counted as an event's is. Main thread.
    unsafe {
        let Some(app) = NSApp.as_ref() else {
            return false;
        };
        let event: *mut AnyObject = msg_send![app, currentEvent];
        let Some(event) = event.as_ref() else {
            return false;
        };
        let kind: usize = msg_send![event, type];
        let at: f64 = msg_send![event, timestamp];
        let info: *mut AnyObject = msg_send![processes, processInfo];
        let Some(info) = info.as_ref() else {
            return false;
        };
        let now: f64 = msg_send![info, systemUptime];
        just_after_key(kind, at, now)
    }
}

/// A type encoding with the sizes and places taken out, as written in
/// `INSERT_TEXT_TYPES`.
fn bare(types: &str) -> String {
    types.chars().filter(|c| !c.is_ascii_digit()).collect()
}

/// Replace winit's two methods in its view class `views`, once; `wake`
/// has the app look at what `take` gives (it may be called on any
/// thread, and must only ask). Returns whether they were replaced.
///
/// # Safety
///
/// The main thread, before any of the class's views is sent text or a
/// key: its methods are changed under it.
pub unsafe fn install(views: &'static AnyClass, wake: impl Fn() + Send + Sync + 'static) -> bool {
    if WAKE.set(Box::new(wake)).is_err() {
        return false;
    }
    let found = (
        own_method(views, sel!(insertText:replacementRange:), INSERT_TEXT_TYPES),
        own_method(views, sel!(keyDown:), KEY_DOWN_TYPES),
    );
    let (Some(insert), Some(key)) = found else {
        log::warn!("dictation and other text from the system will not reach the sessions");
        return false;
    };
    // SAFETY: each method was found in winit's view class itself, with
    // the arguments these functions take (checked above): its old
    // implementation is kept, to be called with the same arguments,
    // before the new one is in. The new ones do what the old ones did,
    // and only note or copy besides. The class's methods are changed on
    // the main thread, before any text could come: winit's views are
    // only ever sent these on the main thread.
    unsafe {
        let old = insert.implementation();
        let _ = INSERT_TEXT.set(std::mem::transmute::<Imp, InsertText>(old));
        let old = key.implementation();
        let _ = KEY_DOWN.set(std::mem::transmute::<Imp, KeyDown>(old));
        key.set_implementation(std::mem::transmute::<KeyDown, Imp>(key_down));
        insert.set_implementation(std::mem::transmute::<InsertText, Imp>(insert_text));
    }
    true
}

/// A method of the class's own (not one it has from NSView or above,
/// which every view shares), if its arguments are `types`.
fn own_method(class: &'static AnyClass, sel: Sel, types: &str) -> Option<&'static Method> {
    let method: &'static Method = class
        .instance_methods()
        .iter()
        .copied()
        .find(|method| method.name() == sel)?;
    // SAFETY: a method of a class is there for good; its encoding is a
    // C string the runtime keeps, or null.
    let encoding = unsafe {
        let encoding = objc2::ffi::method_getTypeEncoding(method);
        if encoding.is_null() {
            return None;
        }
        CStr::from_ptr(encoding).to_str().ok()?
    };
    (bare(encoding) == types).then_some(method)
}

/// What has been inserted since last asked, each with the view (its
/// address) it was inserted into, in the order it came.
pub fn take() -> Vec<(usize, String)> {
    std::mem::take(&mut *INSERTED.lock().unwrap_or_else(|e| e.into_inner()))
}

/// In place of winit's `keyDown:`: winit's, noted as a key being dealt
/// with while it runs.
unsafe extern "C-unwind" fn key_down(view: *mut AnyObject, cmd: Sel, event: *mut AnyObject) {
    /// The note is taken away however winit's comes back.
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            KEYS.with(|keys| keys.set(keys.get().saturating_sub(1)));
        }
    }
    let Some(original) = KEY_DOWN.get() else {
        return;
    };
    KEYS.with(|keys| keys.set(keys.get() + 1));
    let _done = Done;
    // SAFETY: winit's own, with what it was sent.
    unsafe { original(view, cmd, event) }
}

/// In place of winit's `insertText:replacementRange:`: winit's, and then
/// the text handed on if winit dropped it and it was no key's.
unsafe extern "C-unwind" fn insert_text(
    view: *mut AnyObject,
    cmd: Sel,
    string: *mut AnyObject,
    range: Range,
) {
    let Some(original) = INSERT_TEXT.get() else {
        return;
    };
    // Asked before winit's runs, which may clear what is marked. (Nothing
    // here may unwind into the system: a panic is caught, and the text
    // is not handed on.)
    let (keep, unmark) = std::panic::catch_unwind(AssertUnwindSafe(|| {
        if view.is_null() || string.is_null() {
            return (None, false);
        }
        // SAFETY: winit's view, which answers this (it is the system's
        // way of asking it); main thread.
        let marked: bool = unsafe { msg_send![&*view, hasMarkedText] };
        let came = Came {
            marked,
            keys: KEYS.with(Cell::get),
            // SAFETY: main thread, as the system calls this.
            key_event: unsafe { key_event() },
            replaces: replaces(range),
        };
        // SAFETY: the text inserted, which the system passes as either
        // kind of string; asked which it is before it is read.
        let text = unsafe { text_of(&*string) };
        let unmark = unmark_after(came, text.as_deref());
        (text.filter(|_| hand_on(came)), unmark)
    }))
    .unwrap_or((None, false));
    // SAFETY: winit's own, with what it was sent.
    unsafe { original(view, cmd, string, range) };
    if unmark {
        let _ = std::panic::catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: winit's view, alive while the system talks to it;
            // main thread.
            unsafe { unmark_view(&*view) }
        }));
    }
    if let Some(text) = keep.filter(|text| !text.is_empty()) {
        INSERTED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((view as usize, text));
        if let Some(wake) = WAKE.get() {
            wake();
        }
    }
}

/// Whether winit's view is to be told that nothing is marked after text
/// `text` came as `came` (see the top of this file): winit committed what
/// was marked (something was, and the text does not begin with a
/// control, which winit leaves be), and no key is being dealt with, whose
/// handling winit sees to itself.
fn unmark_after(came: Came, text: Option<&str>) -> bool {
    let control = text.is_some_and(|text| text.chars().next().is_some_and(char::is_control));
    came.marked && came.keys == 0 && text.is_some() && !control
}

/// Tell winit's view that nothing is marked, as an input method does
/// when what it composed is gone: an empty `setMarkedText:`.
///
/// # Safety
///
/// `view` must be one of winit's views (or one that answers as they do),
/// and this the main thread.
unsafe fn unmark_view(view: &AnyObject) {
    // SAFETY: the view answers these, as every view the system types into
    // does; its input context is an object or nil. winit's asks for the
    // input context, and does not take its being missing well: without
    // one, nothing is done. Main thread.
    unsafe {
        let context: *mut AnyObject = msg_send![view, inputContext];
        if context.is_null() {
            return;
        }
        let nothing = NSString::from_str("");
        let none = Range {
            location: 0,
            length: 0,
        };
        let nowhere = Range {
            location: NOT_FOUND,
            length: 0,
        };
        let () = msg_send![
            view,
            setMarkedText: &*nothing,
            selectedRange: none,
            replacementRange: nowhere
        ];
    }
}

/// The text of a string, plain or attributed; None for anything else.
///
/// # Safety
///
/// `string` must be an object, and this the main thread.
unsafe fn text_of(string: &AnyObject) -> Option<String> {
    let plain = AnyClass::get(c"NSString")?;
    let attributed = AnyClass::get(c"NSAttributedString")?;
    // SAFETY: asking an object whether it is of a class, and an
    // attributed string for its plain text, which it always has.
    unsafe {
        let text: &AnyObject = if msg_send![string, isKindOfClass: attributed] {
            let text: *mut AnyObject = msg_send![string, string];
            text.as_ref()?
        } else {
            string
        };
        let is_plain: bool = msg_send![text, isKindOfClass: plain];
        if !is_plain {
            return None;
        }
        let text: &NSString = &*(text as *const AnyObject).cast::<NSString>();
        Some(text.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_text_winit_dropped_and_no_key_typed_is_handed_on() {
        // Dictation, an emoji chosen: nothing marked, no key.
        assert!(hand_on(Came::default()));
        // A key typed: its text comes with the key.
        assert!(!hand_on(Came {
            keys: 1,
            ..Came::default()
        }));
        // An input method's text: winit commits it.
        assert!(!hand_on(Came {
            marked: true,
            ..Came::default()
        }));
        // Committed a moment after its key, while the key going down is
        // still the event: the key's text may have gone already.
        assert!(!hand_on(Came {
            key_event: true,
            ..Came::default()
        }));
        // To take the place of what has gone to the program already.
        assert!(!hand_on(Came {
            replaces: true,
            ..Came::default()
        }));
    }

    #[test]
    fn only_a_key_that_went_down_just_now_counts() {
        let now = 5000.0;
        // A key that went down a moment ago: text now may be its.
        assert!(just_after_key(KEY_DOWN_EVENT, now - 0.02, now));
        assert!(just_after_key(KEY_DOWN_EVENT, now, now));
        // The last event taken, long since: typing, then the microphone
        // key the system keeps, then words. They are not the key's.
        assert!(!just_after_key(KEY_DOWN_EVENT, now - 3.0, now));
        assert!(!just_after_key(KEY_DOWN_EVENT, now - 0.2, now));
        // A key let go, a click: no key's.
        assert!(!just_after_key(KEY_DOWN_EVENT + 1, now, now));
        assert!(!just_after_key(1, now, now));
    }

    #[test]
    fn the_view_is_unmarked_only_after_a_commit_with_no_key() {
        let marked = Came {
            marked: true,
            ..Came::default()
        };
        // A candidate clicked, the keyboard gone while composing.
        assert!(unmark_after(marked, Some("日本")));
        // A key that commits: winit sees to it, with the key.
        let in_key = Came { keys: 1, ..marked };
        assert!(!unmark_after(in_key, Some("日本")));
        // Nothing was marked: nothing was committed.
        assert!(!unmark_after(Came::default(), Some("words")));
        // A control, which winit does not commit; or no text at all.
        assert!(!unmark_after(marked, Some("\n")));
        assert!(!unmark_after(marked, None));
    }

    #[test]
    fn only_a_range_of_some_text_is_a_replacement() {
        let range = |location, length| Range { location, length };
        assert!(!replaces(range(NOT_FOUND, 0)));
        // (Some say nowhere with a length.)
        assert!(!replaces(range(NOT_FOUND, 3)));
        // A place, and nothing there to replace: an insertion.
        assert!(!replaces(range(4, 0)));
        assert!(replaces(range(4, 1)));
    }

    #[test]
    fn the_methods_are_known_by_their_arguments() {
        // As the runtime may write them, sizes and places and all.
        assert_eq!(bare("v40@0:8@16{_NSRange=QQ}24"), INSERT_TEXT_TYPES);
        assert_eq!(bare("v24@0:8@16"), KEY_DOWN_TYPES);
        assert_eq!(bare(INSERT_TEXT_TYPES), INSERT_TEXT_TYPES);
        assert_ne!(bare("v@:@"), INSERT_TEXT_TYPES);
    }

    #[test]
    fn text_comes_out_of_either_kind_of_string() {
        use objc2::rc::{Allocated, Retained};

        // (Foundation's objects; nothing here starts AppKit.)
        let plain = NSString::from_str("hello there");
        // SAFETY: an object, on this thread.
        let text = unsafe { text_of(&plain) };
        assert_eq!(text.as_deref(), Some("hello there"));
        let class = AnyClass::get(c"NSAttributedString").unwrap();
        let words = NSString::from_str("spoken words");
        // SAFETY: a new attributed string made from a plain one, as
        // Foundation makes them.
        let attributed: Retained<AnyObject> = unsafe {
            let blank: Allocated<AnyObject> = msg_send![class, alloc];
            msg_send![blank, initWithString: &*words]
        };
        // SAFETY: as above.
        let text = unsafe { text_of(&attributed) };
        assert_eq!(text.as_deref(), Some("spoken words"));
        let not = objc2::runtime::NSObject::new();
        // SAFETY: as above.
        assert_eq!(unsafe { text_of(&not) }, None);
    }

    mod view {
        //! A stand-in for winit's view: a plain object with the same
        //! three methods, which are replaced as winit's are. (Nothing
        //! here starts AppKit or opens a window.)

        use std::sync::{
            Mutex,
            atomic::{AtomicBool, Ordering},
        };

        use objc2::{
            AnyThread, define_class, msg_send,
            rc::Retained,
            runtime::{AnyObject, NSObject, NSObjectProtocol},
        };
        use objc2_foundation::NSString;

        use super::super::{Range, text_of};

        /// Whether the stand-in has text marked as being composed.
        pub static MARKED: AtomicBool = AtomicBool::new(false);
        /// What its own `insertText:replacementRange:` was given.
        pub static GIVEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
        /// What its own `setMarkedText:…` was given.
        pub static MARKS: Mutex<Vec<String>> = Mutex::new(Vec::new());

        /// Where nothing is to be replaced.
        const NOWHERE: Range = Range {
            location: usize::MAX,
            length: 0,
        };

        define_class!(
            // SAFETY: NSObject has no requirements of a subclass, and
            // this one has nothing to drop.
            #[unsafe(super(NSObject))]
            #[name = "HexCodeStandInTextView"]
            pub struct StandIn;

            unsafe impl NSObjectProtocol for StandIn {}

            impl StandIn {
                #[unsafe(method(hasMarkedText))]
                fn has_marked_text(&self) -> bool {
                    MARKED.load(Ordering::SeqCst)
                }

                /// As winit's: what is marked is what it is given.
                #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
                fn set_marked_text(&self, string: &AnyObject, _selected: Range, _range: Range) {
                    // SAFETY: an object, on this thread.
                    let text = unsafe { text_of(string) }.unwrap_or_default();
                    MARKED.store(!text.is_empty(), Ordering::SeqCst);
                    MARKS.lock().unwrap().push(text);
                }

                /// Any object will do: it is only asked whether there is
                /// one.
                #[unsafe(method(inputContext))]
                fn input_context(&self) -> *mut AnyObject {
                    (self as *const Self).cast_mut().cast()
                }

                #[unsafe(method(insertText:replacementRange:))]
                fn insert_text(&self, string: &AnyObject, _range: Range) {
                    // SAFETY: an object, on this thread.
                    let text = unsafe { text_of(string) }.unwrap_or_default();
                    GIVEN.lock().unwrap().push(text);
                }

                /// As winit's does, through the system: the key's text
                /// is inserted while it is dealt with.
                #[unsafe(method(keyDown:))]
                fn key_down(&self, _event: &AnyObject) {
                    let typed = NSString::from_str("k");
                    // SAFETY: its own method, with a string and a range.
                    unsafe {
                        let () = msg_send![self, insertText: &*typed, replacementRange: NOWHERE];
                    }
                }
            }
        );

        pub fn new() -> Retained<StandIn> {
            let this = StandIn::alloc().set_ivars(());
            // SAFETY: NSObject's `init` on a newly allocated subclass of it.
            unsafe { msg_send![super(this), init] }
        }

        /// Insert text into it, as the system does.
        pub fn insert(view: &StandIn, text: &str) {
            let text = NSString::from_str(text);
            // SAFETY: its method, with a string and a range.
            unsafe {
                let () = msg_send![view, insertText: &*text, replacementRange: NOWHERE];
            }
        }

        /// Insert text into it in the place of the last character, as an
        /// accent chosen for a letter held down is.
        pub fn replace(view: &StandIn, text: &str) {
            let text = NSString::from_str(text);
            let last = Range {
                location: 4,
                length: 1,
            };
            // SAFETY: its method, with a string and a range.
            unsafe {
                let () = msg_send![view, insertText: &*text, replacementRange: last];
            }
        }

        /// Press a key in it, as the system does.
        pub fn key(view: &StandIn) {
            let event = NSObject::new();
            // SAFETY: its method, with an object.
            unsafe {
                let () = msg_send![view, keyDown: &*event];
            }
        }
    }

    #[test]
    fn text_from_the_system_is_handed_on_once_and_a_keys_never() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        use objc2::ClassType;

        static WOKEN: AtomicUsize = AtomicUsize::new(0);
        // SAFETY: nothing else sends the stand-in anything, and nothing
        // else here uses its class.
        let replaced = unsafe {
            install(view::StandIn::class(), || {
                WOKEN.fetch_add(1, Ordering::SeqCst);
            })
        };
        assert!(replaced);
        let stand_in = view::new();
        let address = &*stand_in as *const view::StandIn as usize;
        let given = || std::mem::take(&mut *view::GIVEN.lock().unwrap());

        // Dictation: nothing marked, no key. The view's own method has
        // it, as before, and it is handed on, once, with the view, and
        // the app is woken for it.
        view::insert(&stand_in, "spoken words");
        assert_eq!(given(), ["spoken words"]);
        assert_eq!(take(), [(address, "spoken words".to_owned())]);
        assert_eq!(take(), []);
        assert_eq!(WOKEN.load(Ordering::SeqCst), 1);

        // A key: its text is inserted while it is dealt with, and is the
        // key's alone.
        view::key(&stand_in);
        assert_eq!(given(), ["k"]);
        assert_eq!(take(), []);

        // And once it has been dealt with, text from the system is
        // handed on again.
        view::insert(&stand_in, "more");
        assert_eq!(take(), [(address, "more".to_owned())]);

        let marks = || std::mem::take(&mut *view::MARKS.lock().unwrap());

        // An input method's text committed with a key, something marked:
        // winit commits it, and sees to what is marked itself.
        view::MARKED.store(true, Ordering::SeqCst);
        view::key(&stand_in);
        assert_eq!(given(), ["more", "k"]);
        assert_eq!(take(), []);
        assert_eq!(marks(), Vec::<String>::new());
        assert!(view::MARKED.load(Ordering::SeqCst));

        // Committed with no key (a candidate clicked): winit commits it,
        // it is not handed on here, and the view is told that nothing is
        // marked any more, so that the next key is not swallowed.
        view::insert(&stand_in, "日本");
        assert_eq!(given(), ["日本"]);
        assert_eq!(take(), []);
        assert_eq!(marks(), [""]);
        assert!(!view::MARKED.load(Ordering::SeqCst));

        // Nothing at all: nothing handed on, nothing woken for.
        view::insert(&stand_in, "");
        assert_eq!(take(), []);
        assert_eq!(WOKEN.load(Ordering::SeqCst), 2);

        // An accent chosen for the letter there: the view has it, and it
        // is not handed on.
        view::replace(&stand_in, "é");
        assert_eq!(given(), ["", "é"]);
        assert_eq!(take(), []);
    }
}
