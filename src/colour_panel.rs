//! The system's colour panel, for the editor of a theme of the user's own
//! (see `settings::theme_editor`): Enter on a colour opens it, set to that
//! colour, and as it is moved each colour it shows is sent back and given
//! to the colour it was opened for, at once. Closed, it has said its last.
//!
//! Nothing is asked of it to hear of its changes: it is given a target and
//! an action, as a button would be, and calls them as its colour moves
//! ("continuous"); and its closing is heard of from the notice every
//! window gives when it closes. So while it is shut nothing at all is
//! done for it, and while it is open only what it says.
//!
//! The workspace only asks (`Ask`), and hears (`News`) through the event
//! loop: the panel is the app's, never opened by a test without a window
//! (`--headless`), where a step stands in for what it would say.

use std::sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
};

use objc2::{
    AnyThread, MainThreadMarker, define_class, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol},
    sel,
};
use objc2_foundation::NSString;

use crate::theme::Rgb;

/// What the workspace asks of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Open it, or bring it forward, set to this colour.
    Open(Rgb),
    /// Put it away: what it was opened for is gone.
    Close,
}

/// What the panel has to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// It was moved to this colour.
    Picked(Rgb),
    /// It was closed.
    Closed,
}

/// How to tell the app what the panel says: set once, at the start. It
/// may be called on any thread, and must only pass it on.
static TELL: OnceLock<Box<dyn Fn(News) + Send + Sync>> = OnceLock::new();

define_class!(
    // SAFETY: NSObject has no requirements of a subclass, and this one has
    // nothing to drop.
    #[unsafe(super(NSObject))]
    #[name = "HexCodeColourTarget"]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        /// The panel's colour moved.
        #[unsafe(method(colourChanged:))]
        fn colour_changed(&self, panel: Option<&AnyObject>) {
            if let Some(rgb) = panel.and_then(colour_of) {
                tell(News::Picked(rgb));
            }
        }

        /// The panel is closing.
        #[unsafe(method(panelClosed:))]
        fn panel_closed(&self, _notice: Option<&AnyObject>) {
            tell(News::Closed);
        }
    }
);

fn tell(news: News) {
    if let Some(tell) = TELL.get() {
        tell(news);
    }
}

/// Have what the panel says passed on with `tell`. Called once, by the
/// app with its window.
pub fn install(tell: impl Fn(News) + Send + Sync + 'static) {
    let _ = TELL.set(Box::new(tell));
}

/// A colour component, 0 to 1, as a byte.
fn byte(component: f64) -> u8 {
    (component.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The panel's colour, as sRGB.
fn colour_of(panel: &AnyObject) -> Option<Rgb> {
    let space = AnyClass::get(c"NSColorSpace")?;
    // SAFETY: -[NSColorPanel color] is an NSColor; +[NSColorSpace
    // sRGBColorSpace] a colour space; -[NSColor colorUsingColorSpace:]
    // the colour in it, or nil if it cannot be; its components are
    // CGFloat (f64), and can be asked of a colour in an RGB space. Main
    // thread, where the panel calls its target.
    unsafe {
        let colour: Option<Retained<AnyObject>> = msg_send![panel, color];
        let srgb: Option<Retained<AnyObject>> = msg_send![space, sRGBColorSpace];
        let colour: Option<Retained<AnyObject>> =
            msg_send![&*colour?, colorUsingColorSpace: &*srgb?];
        let colour = colour?;
        let red: f64 = msg_send![&*colour, redComponent];
        let green: f64 = msg_send![&*colour, greenComponent];
        let blue: f64 = msg_send![&*colour, blueComponent];
        Some([byte(red), byte(green), byte(blue)])
    }
}

/// The one target the panel is given, kept for good (the panel does not
/// keep its target).
fn target() -> &'static Retained<Target> {
    static TARGET: OnceLock<Retained<Target>> = OnceLock::new();
    TARGET.get_or_init(|| {
        let this = Target::alloc().set_ivars(());
        // SAFETY: NSObject's `init` on a newly allocated subclass of it.
        unsafe { msg_send![super(this), init] }
    })
}

/// Do what the workspace asks of the panel. Only on the main thread; does
/// nothing anywhere else.
pub fn ask(ask: Ask) {
    if MainThreadMarker::new().is_none() {
        return;
    }
    let (Some(class), Some(colours)) = (AnyClass::get(c"NSColorPanel"), AnyClass::get(c"NSColor"))
    else {
        return;
    };
    let target = target();
    let none: Option<&AnyObject> = None;
    // SAFETY: +[NSColorPanel sharedColorPanel] is the app's one colour
    // panel, made the first time it is asked for. Its target, action,
    // colour and whether it is continuous are set as AppKit documents;
    // its target is taken away before its colour is set, so that setting
    // it is not taken for the user moving it. Main thread.
    unsafe {
        let panel: Retained<AnyObject> = msg_send![class, sharedColorPanel];
        let () = msg_send![&*panel, setTarget: none];
        match ask {
            Ask::Open(rgb) => {
                watch_closing(&panel);
                let [red, green, blue] = rgb.map(|c| f64::from(c) / 255.0);
                let colour: Retained<AnyObject> = msg_send![
                    colours,
                    colorWithSRGBRed: red,
                    green: green,
                    blue: blue,
                    alpha: 1.0f64
                ];
                let () = msg_send![&*panel, setShowsAlpha: false];
                let () = msg_send![&*panel, setContinuous: true];
                let () = msg_send![&*panel, setColor: &*colour];
                let () = msg_send![&*panel, setTarget: &**target];
                let () = msg_send![&*panel, setAction: sel!(colourChanged:)];
                let () = msg_send![&*panel, orderFront: none];
            }
            Ask::Close => {
                let () = msg_send![&*panel, orderOut: none];
            }
        }
    }
}

/// Hear of the panel closing, from the first time it is opened on.
/// `panel` is the shared colour panel; main thread.
fn watch_closing(panel: &AnyObject) {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    let Some(centres) = AnyClass::get(c"NSNotificationCenter") else {
        return;
    };
    if WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    let name = NSString::from_str("NSWindowWillCloseNotification");
    // SAFETY: the default notification centre; the observer is the target,
    // kept for good, so it is never let go while watched. Main thread.
    unsafe {
        let centre: Retained<AnyObject> = msg_send![centres, defaultCenter];
        let () = msg_send![
            &*centre,
            addObserver: &**target(),
            selector: sel!(panelClosed:),
            name: &*name,
            object: panel
        ];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_from_the_panel_is_made_bytes_rounding_and_keeping_in_range() {
        assert_eq!(byte(0.0), 0);
        assert_eq!(byte(1.0), 255);
        assert_eq!(byte(0.5), 128);
        assert_eq!(byte(0x2e as f64 / 255.0), 0x2e);
        // (A wide-gamut colour made sRGB may come out past either end.)
        assert_eq!(byte(-0.1), 0);
        assert_eq!(byte(1.2), 255);
    }
}
