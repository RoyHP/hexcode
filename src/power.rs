//! Whether the Mac is in Low Power Mode, which its user turns on (or has it turned on by
//! itself on battery) to have what is not needed left out: the snow hangs still then (see
//! `workspace::sky`).
//!
//! The system tells when it changes, on any thread; it is asked on the main one.

use std::sync::{
    OnceLock,
    atomic::{
        AtomicBool,
        Ordering::{AcqRel, Relaxed, Release},
    },
};

use objc2::{
    AllocAnyThread, DefinedClass, define_class, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol},
    sel,
};
use objc2_foundation::NSString;

static LOW: AtomicBool = AtomicBool::new(false);
/// It may have changed since the system was last asked.
static CHANGED: AtomicBool = AtomicBool::new(false);
/// Has the app `look`.
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Whether it is: the system is asked if it has said since that this changed. Called on the
/// main thread. (Nobody watches offscreen and in tests: it is not then, but as `set`.)
pub fn look() -> bool {
    if CHANGED.swap(false, AcqRel) {
        LOW.store(ask(), Relaxed);
    }
    LOW.load(Relaxed)
}

/// For tests: it is, or is not any more.
pub fn set(low: bool) {
    LOW.store(low, Relaxed);
}

/// It may have changed: the app is to look.
fn changed() {
    CHANGED.store(true, Release);
    if let Some(wake) = WAKE.get() {
        wake();
    }
}

define_class!(
    // SAFETY: NSObject has no rules for those that come of it, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "HexCodePowerWatch"]
    #[ivars = ()]
    struct Watch;

    unsafe impl NSObjectProtocol for Watch {}

    impl Watch {
        /// (On whichever thread the system tells it.)
        #[unsafe(method(powerChanged:))]
        fn power_changed(&self, _notice: Option<&AnyObject>) {
            let _ = self.ivars();
            changed();
        }
    }
);

/// Ask the system.
fn ask() -> bool {
    let Some(processes) = AnyClass::get(c"NSProcessInfo") else {
        return false;
    };
    // SAFETY: the process's info is an object that is there for good and may be asked on any
    // thread; `isLowPowerModeEnabled` takes nothing and is a BOOL (macOS 12 and later, and
    // this app needs a later one).
    unsafe {
        let info: Option<Retained<AnyObject>> = msg_send![processes, processInfo];
        info.is_some_and(|info| msg_send![&*info, isLowPowerModeEnabled])
    }
}

/// Look, and hear of it from now on: `wake` is called whenever it changes, on any thread.
/// Called once, by the app with its window.
pub fn watch(wake: impl Fn() + Send + Sync + 'static) {
    static WATCH: OnceLock<Retained<Watch>> = OnceLock::new();
    if WAKE.set(Box::new(wake)).is_err() {
        return;
    }
    let Some(centres) = AnyClass::get(c"NSNotificationCenter") else {
        return;
    };
    let watch = WATCH.get_or_init(|| {
        let this = Watch::alloc().set_ivars(());
        // SAFETY: NSObject's `init` on a newly allocated subclass of it.
        unsafe { msg_send![super(this), init] }
    });
    let name = NSString::from_str("NSProcessInfoPowerStateDidChangeNotification");
    let none: Option<&AnyObject> = None;
    // SAFETY: the default notification centre; whoever is told is kept for good.
    unsafe {
        let centre: Retained<AnyObject> = msg_send![centres, defaultCenter];
        let () = msg_send![
            &*centre,
            addObserver: &**watch,
            selector: sel!(powerChanged:),
            name: &*name,
            object: none
        ];
    }
    changed();
}
