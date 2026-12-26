//! Settings… in the app's menu in the menu bar, and About there.
//!
//! winit makes the menu itself once the app has finished launching: About,
//! Services, Hide, Quit. It is left as it is, and Settings… is put in
//! after About, between separators, where every Mac app has it, with ⌘,
//! beside it. About stays where it is and is called what it was, but opens
//! the app's own screen (`crate::about`) in place of the system's panel.
//!
//! Chosen with the pointer, it asks the app, through its event loop, to
//! bring the main window forward with the settings open in it
//! (`Workspace::settings_from_menu`). The system calls the item from its
//! own code, not the app's: nothing here touches what the app keeps, it
//! only asks.
//!
//! The key beside it is another matter. Cmd+, has always been the
//! window's: in the main window it opens the settings and closes them
//! again, and in a session's own window it brings the main one forward
//! with them. A key with Cmd is offered first to the views of the window
//! that has the keyboard and then to the menu, and winit's views take
//! none: so an item showing the key is given it before the window is, and
//! when one of the app's windows has the keyboard the item hands the key
//! straight back, the same event, to the view that would
//! have had it, and the window does with it what it always did. Only when
//! none of them has the keyboard (they are all put away in the Dock) does
//! the key do what the menu does. And should the app's windows not be
//! known by their view, the item shows no key at all, and the key stays
//! the windows' as it was.
//!
//! An Edit menu goes in after the app's, with Start Dictation… and Emoji
//! & Symbols in it. Start Dictation… is the app's own dictation
//! (`crate::dictation`): chosen, it asks the app, through its event loop
//! as Settings… does, to begin one in the window that has the keyboard,
//! or to stop the one that is on; while one is, the item says Stop
//! Dictation, which it is given as AppKit asks whether it can be chosen
//! (`validateMenuItem:`), before the menu is shown. Emoji & Symbols is the system's own,
//! which types into the window that has the keyboard (see `system_text`
//! for how its text gets there; the item goes in only when it can).
//! Nothing in the menu has a key: every key with Cmd stays the window's,
//! as above (dictation's key is the windows' too, and may be changed in
//! the settings, so the menu does not show one), and the system's key for
//! the viewer (Fn+E) is the system's, not the menu's. AppKit would put
//! items of its own for both into a menu called Edit, Emoji & Symbols
//! with a key beside it, and so it is told not to (`prepare`): they are
//! there once, as they are made here.

use std::{
    ffi::{CStr, c_void},
    ptr::NonNull,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use objc2::{
    AnyThread, MainThreadMarker, define_class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol, Sel},
    sel,
};
use objc2_foundation::NSString;

/// What the item is called.
const TITLE: &str = "Settings…";
/// The Edit menu, and what is in it: the app's own dictation, and the
/// system's viewer of emoji and symbols with what that item asks of the
/// app (which the system does).
const EDIT: &str = "Edit";
const DICTATION: &str = "Start Dictation…";
const DICTATION_ON: &str = "Stop Dictation";
const EMOJI: (&str, &CStr) = ("Emoji & Symbols", c"orderFrontCharacterPalette:");
/// What has AppKit leave the Edit menu alone: set to yes, it puts in
/// neither item of its own.
const NO_AUTOMATIC_ITEMS: [&str; 2] = [
    "NSDisabledDictationMenuItem",
    "NSDisabledCharacterPaletteMenuItem",
];
/// The key beside it, with Cmd: a menu item's own key is Cmd and this.
const KEY: &str = ",";
/// An NSEvent of a key going down (`NSEventTypeKeyDown`).
const KEY_DOWN: usize = 10;
/// Cmd held, in an NSEvent's modifier flags (`NSEventModifierFlagCommand`).
const COMMAND: usize = 1 << 20;

/// How to ask the app for the settings: set once, when the item goes in.
static ASK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
/// How to ask the app for its About screen.
static ABOUT: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
/// How to ask the app to begin a dictation, or stop the one that is on.
static DICTATE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
/// Whether a dictation is on, as the app last said.
static DICTATING: AtomicBool = AtomicBool::new(false);
/// The kind of view winit draws the app's windows in, the main one's and
/// every session's own alike: a key pressed in one of those is the app's.
static VIEWS: OnceLock<&'static AnyClass> = OnceLock::new();

/// What is done when the item is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The key is handed back to the window that has the keyboard, which
    /// does with it what it always has.
    Window,
    /// The main window comes forward with the settings open in it.
    Settings,
}

/// What choosing the item does: `by_key` if it was chosen with its key
/// rather than the pointer, `ours` if one of the app's windows has the
/// keyboard.
pub fn route(by_key: bool, ours: bool) -> Route {
    if by_key && ours {
        Route::Window
    } else {
        Route::Settings
    }
}

/// Whether the event the item was chosen by is its key going down: a key
/// with Cmd. (The menu has matched it with the item already, on whatever
/// keyboard layout, where the comma may be another key. Chosen from the
/// menu with the keyboard, the item comes with Return or Space and no
/// Cmd, which is no key for any window.)
fn by_key(kind: usize, flags: usize) -> bool {
    kind == KEY_DOWN && flags & COMMAND != 0
}

/// What an entry of the menu is, as far as finding the item's place goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    About,
    Separator,
    Other,
}

/// Where the item goes: before the entry at `at` (or last), with a
/// separator before it and after it if there is none there already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    at: usize,
    line_before: bool,
    line_after: bool,
}

/// Where the item goes in a menu of these entries: after About and the
/// separator under it, with a separator under it too; at the top if
/// there is no About.
fn place(entries: &[Entry]) -> Place {
    let (at, line_before) = match entries.iter().position(|e| *e == Entry::About) {
        Some(about) if entries.get(about + 1) == Some(&Entry::Separator) => (about + 2, false),
        Some(about) => (about + 1, true),
        None => (0, false),
    };
    let line_after = entries.get(at).is_some_and(|e| *e != Entry::Separator);
    Place {
        at,
        line_before,
        line_after,
    }
}

define_class!(
    // SAFETY: NSObject has no requirements of a subclass, and this one has
    // nothing to drop.
    #[unsafe(super(NSObject))]
    #[name = "HexCodeMenuTarget"]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        /// Settings… was chosen.
        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            chosen();
        }

        /// About was chosen.
        #[unsafe(method(openAbout:))]
        fn open_about(&self, _sender: Option<&AnyObject>) {
            if let Some(ask) = ABOUT.get() {
                ask();
            }
        }

        /// Start Dictation… was chosen: the app is asked, and does it.
        #[unsafe(method(dictate:))]
        fn dictate(&self, _sender: Option<&AnyObject>) {
            if let Some(ask) = DICTATE.get() {
                ask();
            }
        }

        /// AppKit asks, of each of the app's own items, whether it can be
        /// chosen, as the menu it is in is about to be shown. Each always
        /// can; and dictation's is given the name of what it does now.
        #[unsafe(method(validateMenuItem:))]
        fn validate(&self, item: Option<&AnyObject>) -> bool {
            if let Some(item) = item {
                name(item, DICTATING.load(Ordering::Relaxed));
            }
            true
        }
    }
);

/// What dictation's item is called.
fn dictation_title(on: bool) -> &'static str {
    if on { DICTATION_ON } else { DICTATION }
}

/// Name an item of the app's for what it does, if it is dictation's.
fn name(item: &AnyObject, on: bool) {
    // SAFETY: what AppKit asks about is a menu item (or anything else
    // that has an action): its action is a selector or none, and one
    // whose action is dictation's is the menu item made below, which
    // takes a string for its title.
    unsafe {
        let action: Option<Sel> = msg_send![item, action];
        if action == Some(dictate_action()) {
            let title = NSString::from_str(dictation_title(on));
            let () = msg_send![item, setTitle: &*title];
        }
    }
}

/// Whether a dictation is on, for the item's name when the menu is next
/// shown. (Told each time the app is about to wait: it costs nothing.)
pub fn dictating(on: bool) {
    DICTATING.store(on, Ordering::Relaxed);
}

/// What the menus' own items call: kept for good, since an item does not
/// keep its target.
fn target() -> &'static Retained<Target> {
    static TARGET: OnceLock<Retained<Target>> = OnceLock::new();
    TARGET.get_or_init(|| {
        let this = Target::alloc().set_ivars(());
        // SAFETY: NSObject's `init` on a newly allocated subclass of it.
        unsafe { msg_send![super(this), init] }
    })
}

/// The selector the item calls on its target.
fn action() -> Sel {
    sel!(openSettings:)
}

/// The one About calls on it.
fn about_action() -> Sel {
    sel!(openAbout:)
}

/// And the one Start Dictation… calls on it.
fn dictate_action() -> Sel {
    sel!(dictate:)
}

/// The kind of view winit draws the app's windows in, once it is known
/// (see `install`).
pub fn views() -> Option<&'static AnyClass> {
    VIEWS.get().copied()
}

/// Before the app has finished launching: tell AppKit not to put items
/// of its own into the Edit menu (see the top of this file). Only for
/// this run of the app: nothing is written down.
pub fn prepare() {
    let Some(class) = AnyClass::get(c"NSUserDefaults") else {
        return;
    };
    let (Some(numbers), Some(dictionaries)) =
        (AnyClass::get(c"NSNumber"), AnyClass::get(c"NSDictionary"))
    else {
        return;
    };
    // SAFETY: the app's defaults, a number, and a dictionary of one
    // entry made of a string and that number, each an object or nil;
    // `registerDefaults:` takes a dictionary, and keeps what it is given
    // in memory, as the defaults of the defaults.
    unsafe {
        let defaults: Option<Retained<AnyObject>> = msg_send![class, standardUserDefaults];
        let yes: Option<Retained<AnyObject>> = msg_send![numbers, numberWithBool: true];
        let (Some(defaults), Some(yes)) = (defaults, yes) else {
            return;
        };
        for key in NO_AUTOMATIC_ITEMS {
            let key = NSString::from_str(key);
            let one: Option<Retained<AnyObject>> =
                msg_send![dictionaries, dictionaryWithObject: &*yes, forKey: &*key];
            if let Some(one) = one {
                let () = msg_send![&*defaults, registerDefaults: &*one];
            }
        }
    }
}

/// The app's one application object. Only ever on the main thread.
fn application(_: MainThreadMarker) -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"NSApplication")?;
    // SAFETY: +[NSApplication sharedApplication] takes nothing and returns
    // the app's one application object; this is the main thread.
    unsafe { msg_send![class, sharedApplication] }
}

/// Put Settings… into the app's menu, once; `view` is the view of the
/// main window, and `ask` has the app open the settings, `about` its
/// About screen (they may be called on any thread, and must only ask).
///
/// Called once the event loop runs and the main window is made: winit
/// has made its menu by then.
pub fn install(
    view: Option<NonNull<c_void>>,
    ask: impl Fn() + Send + Sync + 'static,
    about: impl Fn() + Send + Sync + 'static,
) {
    static DONE: AtomicBool = AtomicBool::new(false);
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    if DONE.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = ASK.set(Box::new(ask));
    let _ = ABOUT.set(Box::new(about));
    if let Some(view) = view {
        // SAFETY: the main window's NSView, alive as long as the window,
        // which outlives this call; only its class is asked for: the one
        // it says it is (an object watched for changes is of a class made
        // for it at run time, and still says it is of its own).
        let class: Option<&'static AnyClass> = unsafe {
            let view: &AnyObject = view.cast().as_ref();
            msg_send![view, class]
        };
        if let Some(class) = class {
            let _ = VIEWS.set(class);
        }
    }
    if let Err(why) = put_in(mtm) {
        log::warn!("no Settings… in the menu: {why}");
    }
}

/// Put the Edit menu into the menu bar, once. `dictate` has the app
/// begin a dictation or stop the one that is on (it may be called on any
/// thread, and must only ask); `emoji` is whether what the system's
/// viewer types reaches the sessions (see `system_text`): its item goes
/// in only then.
pub fn install_edit(emoji: bool, dictate: impl Fn() + Send + Sync + 'static) {
    static DONE: AtomicBool = AtomicBool::new(false);
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    if DONE.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = DICTATE.set(Box::new(dictate));
    if let Err(why) = put_in_edit(mtm, emoji) {
        log::warn!("no Edit menu: {why}");
    }
}

/// Put the Edit menu into the menu bar, after the app's menu.
fn put_in_edit(mtm: MainThreadMarker, emoji: bool) -> Result<(), &'static str> {
    let app = application(mtm).ok_or("no application object")?;
    let menus = AnyClass::get(c"NSMenu").ok_or("no NSMenu")?;
    let items = AnyClass::get(c"NSMenuItem").ok_or("no NSMenuItem")?;
    let title = NSString::from_str(EDIT);
    let none = NSString::from_str("");
    // SAFETY: the menu bar is an object or nil; a new NSMenu with a
    // title, and new NSMenuItems with a title, an action or none, and no
    // key, each made as AppKit makes them; the item in the bar holds the
    // menu, and each menu keeps what is put in it. The app's own item is
    // aimed at a target kept for good. With no target, an item's action
    // goes to whatever has the keyboard and on up to the app, which
    // answers the viewer's. The index is at most the count of items.
    // Main thread.
    unsafe {
        let bar: Option<Retained<AnyObject>> = msg_send![&*app, mainMenu];
        let bar = bar.ok_or("no menu bar")?;
        let blank: Allocated<AnyObject> = msg_send![menus, alloc];
        let menu: Retained<AnyObject> = msg_send![blank, initWithTitle: &*title];
        {
            let title = NSString::from_str(DICTATION);
            let blank: Allocated<AnyObject> = msg_send![items, alloc];
            let item: Retained<AnyObject> = msg_send![
                blank,
                initWithTitle: &*title,
                action: dictate_action(),
                keyEquivalent: &*none
            ];
            let () = msg_send![&*item, setTarget: &**target()];
            let () = msg_send![&*menu, addItem: &*item];
        }
        if emoji {
            let (title, action) = EMOJI;
            let title = NSString::from_str(title);
            let action = Sel::register(action);
            let blank: Allocated<AnyObject> = msg_send![items, alloc];
            let item: Retained<AnyObject> =
                msg_send![blank, initWithTitle: &*title, action: action, keyEquivalent: &*none];
            let () = msg_send![&*menu, addItem: &*item];
        }
        let blank: Allocated<AnyObject> = msg_send![items, alloc];
        let holder: Retained<AnyObject> = msg_send![
            blank,
            initWithTitle: &*title,
            action: None::<Sel>,
            keyEquivalent: &*none
        ];
        let () = msg_send![&*holder, setSubmenu: &*menu];
        let count: isize = msg_send![&*bar, numberOfItems];
        let () = msg_send![&*bar, insertItem: &*holder, atIndex: count.min(1)];
    }
    Ok(())
}

fn put_in(mtm: MainThreadMarker) -> Result<(), &'static str> {
    let app = application(mtm).ok_or("no application object")?;
    // SAFETY: the main menu, the app menu's item in it, and the app menu
    // itself are each an object or nil. Main thread.
    let menu: Retained<AnyObject> = unsafe {
        let bar: Option<Retained<AnyObject>> = msg_send![&*app, mainMenu];
        let bar = bar.ok_or("no menu bar")?;
        let count: isize = msg_send![&*bar, numberOfItems];
        if count < 1 {
            return Err("an empty menu bar");
        }
        let first: Option<Retained<AnyObject>> = msg_send![&*bar, itemAtIndex: 0isize];
        let first = first.ok_or("no app menu")?;
        let menu: Option<Retained<AnyObject>> = msg_send![&*first, submenu];
        menu.ok_or("no app menu")?
    };
    // SAFETY: each index is below the count of items; an item's action
    // is a selector or none. Main thread.
    let entries: Vec<Entry> = unsafe {
        let count: isize = msg_send![&*menu, numberOfItems];
        (0..count)
            .map(|index| {
                let item: Retained<AnyObject> = msg_send![&*menu, itemAtIndex: index];
                let separator: bool = msg_send![&*item, isSeparatorItem];
                let action: Option<Sel> = msg_send![&*item, action];
                if separator {
                    Entry::Separator
                } else if action == Some(sel!(orderFrontStandardAboutPanel:)) {
                    // (The same item, which calls on the app from now on.)
                    let () = msg_send![&*item, setTarget: &**target()];
                    let () = msg_send![&*item, setAction: about_action()];
                    Entry::About
                } else {
                    Entry::Other
                }
            })
            .collect()
    };
    let place = place(&entries);

    let target = target();
    let class = AnyClass::get(c"NSMenuItem").ok_or("no NSMenuItem")?;
    let title = NSString::from_str(TITLE);
    // Without the windows' view to hand it back to, the key would be the
    // menu's alone: the item shows none.
    let key = NSString::from_str(if VIEWS.get().is_some() { KEY } else { "" });
    // SAFETY: a new NSMenuItem with a title, an action and a key (with
    // Cmd, as an item's key is unless told otherwise), aimed at a target
    // kept above; separators are the system's own. The menu keeps what is
    // inserted in it. Indexes are at most the count of items. Main thread.
    unsafe {
        let blank: Allocated<AnyObject> = msg_send![class, alloc];
        let item: Retained<AnyObject> =
            msg_send![blank, initWithTitle: &*title, action: action(), keyEquivalent: &*key];
        let () = msg_send![&*item, setTarget: &**target];
        let mut at = place.at as isize;
        for (line, there) in [
            (place.line_before, None),
            (true, Some(&item)),
            (place.line_after, None),
        ] {
            if !line {
                continue;
            }
            let entry: Retained<AnyObject> = match there {
                Some(item) => item.clone(),
                None => msg_send![class, separatorItem],
            };
            let () = msg_send![&*menu, insertItem: &*entry, atIndex: at];
            at += 1;
        }
    }
    Ok(())
}

/// The item was chosen: hand its key back to the window that has the
/// keyboard, or ask the app for the settings.
fn chosen() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(app) = application(mtm) else {
        return;
    };
    // SAFETY: the event being dealt with, the key window and its first
    // responder are each an object or nil; an event's type and modifier
    // flags are NSUInteger. Main thread.
    let (event, responder) = unsafe {
        let event: Option<Retained<AnyObject>> = msg_send![&*app, currentEvent];
        let event = event.filter(|event| {
            let kind: usize = msg_send![&**event, type];
            if kind != KEY_DOWN {
                return false;
            }
            let flags: usize = msg_send![&**event, modifierFlags];
            by_key(kind, flags)
        });
        let window: Option<Retained<AnyObject>> = msg_send![&*app, keyWindow];
        let responder: Option<Retained<AnyObject>> = match &window {
            Some(window) => msg_send![&**window, firstResponder],
            None => None,
        };
        (event, responder)
    };
    let responder = responder.filter(|responder| {
        VIEWS.get().is_some_and(|views| {
            // SAFETY: asking an object whether it is of a class.
            unsafe { msg_send![&**responder, isKindOfClass: *views] }
        })
    });
    match (
        route(event.is_some(), responder.is_some()),
        event,
        responder,
    ) {
        (Route::Window, Some(event), Some(responder)) => {
            // SAFETY: winit's view, given the key-down event it would have
            // had, as the system gives it one. Main thread.
            unsafe {
                let () = msg_send![&*responder, keyDown: &*event];
            }
        }
        _ => {
            if let Some(ask) = ASK.get() {
                ask();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::DefinedClass;

    #[test]
    fn the_key_stays_the_windows_and_the_menu_opens_the_settings() {
        // Pressed in one of the app's windows: the window's, as it always
        // was (it closes the settings as well as opening them).
        assert_eq!(route(true, true), Route::Window);
        // Pressed with none of them in front: the menu's.
        assert_eq!(route(true, false), Route::Settings);
        // Chosen with the pointer: the menu's, whatever has the keyboard.
        assert_eq!(route(false, true), Route::Settings);
        assert_eq!(route(false, false), Route::Settings);
    }

    #[test]
    fn only_a_key_going_down_with_cmd_is_the_items_key() {
        assert!(by_key(KEY_DOWN, COMMAND));
        // (Whatever else is held: the menu has matched it already.)
        assert!(by_key(KEY_DOWN, COMMAND | 1 << 17));
        // Return or Space from the menu opened with the keyboard, or a
        // click: not the key, so nothing is handed to a window.
        assert!(!by_key(KEY_DOWN, 0));
        assert!(!by_key(KEY_DOWN + 1, COMMAND));
        assert!(!by_key(2, 0));
    }

    #[test]
    fn the_item_goes_after_about_between_separators() {
        use Entry::{About, Other, Separator};
        // winit's menu: About, a separator, Services, Hide, Hide Others,
        // Show All, a separator, Quit. It goes after the first separator,
        // with one of its own under it.
        let winit = [
            About, Separator, Other, Other, Other, Other, Separator, Other,
        ];
        assert_eq!(
            place(&winit),
            Place {
                at: 2,
                line_before: false,
                line_after: true
            }
        );
        // No separator under About: one goes in above it too.
        assert_eq!(
            place(&[About, Other, Other]),
            Place {
                at: 1,
                line_before: true,
                line_after: true
            }
        );
        // A separator under where it goes already: no second one.
        assert_eq!(
            place(&[About, Separator, Separator, Other]),
            Place {
                at: 2,
                line_before: false,
                line_after: false
            }
        );
        // About last: nothing under it to keep apart from.
        assert_eq!(
            place(&[Other, About]),
            Place {
                at: 2,
                line_before: true,
                line_after: false
            }
        );
        // No About at all: at the top.
        assert_eq!(
            place(&[Other, Separator, Other]),
            Place {
                at: 0,
                line_before: false,
                line_after: true
            }
        );
        assert_eq!(
            place(&[]),
            Place {
                at: 0,
                line_before: false,
                line_after: false
            }
        );
    }

    #[test]
    fn the_app_answers_what_the_edit_menu_asks_of_it() {
        // An item with no target is enabled while something in the chain
        // from the keyboard's view up answers it: the app answers the
        // viewer's. (The class only: nothing here starts AppKit. The
        // items themselves, and that they have no keys, can only be seen
        // in the menu bar: AppKit's menus are made on the main thread.)
        let app = AnyClass::get(c"NSApplication").unwrap();
        let (title, action) = EMOJI;
        let action = Sel::register(action);
        assert!(app.instance_method(action).is_some(), "{title}");
    }

    #[test]
    fn start_dictation_is_the_apps_own_and_not_the_systems() {
        // The item is aimed at the app's own target, which answers it,
        // and what it calls is not the system's dictation.
        let answers: bool = unsafe { msg_send![&**target(), respondsToSelector: dictate_action()] };
        assert!(answers);
        assert_ne!(dictate_action(), sel!(startDictation:));
        assert_eq!(dictation_title(false), "Start Dictation…");
        // Chosen before the app has said how to ask it: nothing happens.
        if DICTATE.get().is_none() {
            let () = unsafe { msg_send![&**target(), dictate: None::<&AnyObject>] };
        }
    }

    define_class!(
        /// What stands in for a menu item, which is made on the main
        /// thread only: it has an action and takes a title.
        // SAFETY: NSObject has no requirements of a subclass, and this one
        // has nothing to drop.
        #[unsafe(super(NSObject))]
        #[name = "HexCodeMenuItemStandIn"]
        #[ivars = (Option<Sel>, std::cell::RefCell<String>)]
        struct Item;

        impl Item {
            #[unsafe(method(action))]
            fn action(&self) -> Option<Sel> {
                self.ivars().0
            }

            #[unsafe(method(setTitle:))]
            fn set_title(&self, title: &NSString) {
                *self.ivars().1.borrow_mut() = title.to_string();
            }
        }
    );

    #[test]
    fn dictations_item_is_named_for_what_it_does_and_the_others_are_left_alone() {
        let item = |action: Sel| -> Retained<Item> {
            let this = Item::alloc().set_ivars((Some(action), "as it was".to_owned().into()));
            // SAFETY: NSObject's `init` on a newly allocated subclass.
            unsafe { msg_send![super(this), init] }
        };
        let title = |item: &Item| item.ivars().1.borrow().clone();
        let dictation = item(dictate_action());
        name(&dictation, true);
        assert_eq!(title(&dictation), "Stop Dictation");
        name(&dictation, false);
        assert_eq!(title(&dictation), "Start Dictation…");
        let settings = item(action());
        name(&settings, true);
        assert_eq!(title(&settings), "as it was");
        // The way AppKit asks: every item can always be chosen.
        for item in [&dictation, &settings] {
            // SAFETY: the target's own method, given an object.
            let can: bool = unsafe { msg_send![&**target(), validateMenuItem: &**item] };
            assert!(can);
        }
    }

    #[test]
    fn the_target_can_be_made_and_answers_the_item() {
        // The class is put together when first used: a mistake in how it
        // is declared would end the app as it opens. (Nothing here starts
        // AppKit: the target is a plain object.)
        let this = Target::alloc().set_ivars(());
        // SAFETY: NSObject's `init` on a newly allocated subclass of it.
        let target: Retained<Target> = unsafe { msg_send![super(this), init] };
        for action in [action(), about_action()] {
            // SAFETY: asking an object whether it answers to a message.
            let answers: bool = unsafe { msg_send![&*target, respondsToSelector: action] };
            assert!(answers);
        }
    }
}
