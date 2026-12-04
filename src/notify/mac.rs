//! Handing notifications and the Dock count to macOS.
//!
//! Only the app in its bundle can: the system keeps what an app may show
//! by the bundle's identifier, and has no notification centre at all for a
//! bare program (asking for one there ends the program). So everything
//! here does nothing unless this is the bundled app, which is also what
//! keeps it out of tests, the offscreen runs and the agent on other
//! machines.

use std::sync::{Mutex, OnceLock};

use block2::RcBlock;
use objc2::{
    AnyThread, define_class, msg_send,
    rc::Retained,
    runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSArray, NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationDefaultActionIdentifier, UNNotificationPresentationOptions,
    UNNotificationRequest, UNNotificationResponse, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

use super::Orders;
use crate::session::SessionId;

/// What a session's notification is known to the system by: this, the
/// number of the process, and the session's own. Sessions are numbered
/// from one each time the app runs, so without the process's number a
/// notification left up by an earlier run (one that was killed, say), or
/// put up by another copy of the app, would pass for one of this run's.
const PREFIX: &str = "session-";

/// The session whose notification was clicked, until the app takes it.
static CLICKED: Mutex<Option<SessionId>> = Mutex::new(None);
/// How to have the app look at `CLICKED`: a click comes from the system,
/// not from anything the app is waiting on.
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

fn identifier(session: SessionId) -> String {
    format!("{PREFIX}{}-{session}", std::process::id())
}

/// The session a notification of this run is about; none for anyone
/// else's.
fn session_of(identifier: &str) -> Option<SessionId> {
    let (process, session) = identifier.strip_prefix(PREFIX)?.split_once('-')?;
    (process.parse() == Ok(std::process::id())).then_some(())?;
    session.parse().ok()
}

define_class!(
    // SAFETY: NSObject has no requirements of a subclass, and this one has
    // nothing to drop.
    #[unsafe(super(NSObject))]
    #[name = "HexCodeNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// A notification is due while the app is the one in front. The
        /// system then shows none unless told to, and the app can be in
        /// front with its window not in use (put away in the Dock, say):
        /// that is the only time one is put up at all, so it is shown.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            show: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            show.call((
                UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,
            ));
        }

        /// A notification was clicked (or dismissed): note whose, and
        /// have the app look.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &block2::DynBlock<dyn Fn()>,
        ) {
            // (Only a click on it: dismissing one calls for nothing.)
            // SAFETY: a constant string of the system's.
            let clicked = unsafe { UNNotificationDefaultActionIdentifier };
            if response.actionIdentifier().isEqualToString(clicked) {
                let identifier = response.notification().request().identifier().to_string();
                if let Some(session) = session_of(&identifier) {
                    if let Ok(mut clicked) = CLICKED.lock() {
                        *clicked = Some(session);
                    }
                    if let Some(wake) = WAKE.get() {
                        wake();
                    }
                }
            }
            done.call(());
        }
    }
);

/// The system's notification centre, if this is the app in its bundle.
fn center() -> Option<Retained<UNUserNotificationCenter>> {
    static BUNDLED: OnceLock<bool> = OnceLock::new();
    BUNDLED
        .get_or_init(|| NSBundle::mainBundle().bundleIdentifier().is_some())
        .then(UNUserNotificationCenter::currentNotificationCenter)
}

/// Ask the user's leave to show notifications and a count on the Dock
/// icon (the system asks once, and remembers), and listen for clicks on
/// them: `wake` is called when there is one to take.
pub fn start(wake: impl Fn() + Send + Sync + 'static) {
    let Some(center) = center() else {
        log::debug!("no notifications: not running as the bundled app");
        return;
    };
    let _ = WAKE.set(Box::new(wake));
    // The centre does not keep its delegate alive: this does, for good.
    static DELEGATE: OnceLock<Retained<Delegate>> = OnceLock::new();
    let delegate = DELEGATE.get_or_init(|| {
        let this = Delegate::alloc().set_ivars(());
        // SAFETY: NSObject's `init` on a newly allocated subclass of it.
        unsafe { msg_send![super(this), init] }
    });
    center.setDelegate(Some(ProtocolObject::from_ref(&**delegate)));
    let asked = RcBlock::new(|granted: Bool, error: *mut NSError| {
        // SAFETY: the system passes an error or null.
        match unsafe { error.as_ref() } {
            Some(error) => log::warn!("notifications: {}", error.localizedDescription()),
            None if !granted.as_bool() => log::info!("notifications are turned off for the app"),
            None => {}
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Badge,
        &asked,
    );
}

/// The session whose notification the user clicked, once.
pub fn take_clicked() -> Option<SessionId> {
    CLICKED.lock().ok()?.take()
}

/// Tell the system what there is to tell.
pub fn carry_out(orders: &Orders) {
    let Some(center) = center() else {
        return;
    };
    if orders.clear {
        center.removeAllDeliveredNotifications();
        center.removeAllPendingNotificationRequests();
    }
    if !orders.withdraw.is_empty() {
        let identifiers: Vec<Retained<NSString>> = orders
            .withdraw
            .iter()
            .map(|session| NSString::from_str(&identifier(*session)))
            .collect();
        let identifiers = NSArray::from_retained_slice(&identifiers);
        center.removeDeliveredNotificationsWithIdentifiers(&identifiers);
        center.removePendingNotificationRequestsWithIdentifiers(&identifiers);
    }
    for notice in &orders.post {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&notice.title));
        if let Some(subtitle) = &notice.subtitle {
            content.setSubtitle(&NSString::from_str(subtitle));
        }
        content.setBody(&NSString::from_str(&notice.body));
        // With no trigger it is shown at once; one already up for the
        // same session is replaced.
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&identifier(notice.session)),
            &content,
            None,
        );
        let added = RcBlock::new(|error: *mut NSError| {
            // SAFETY: the system passes an error or null.
            if let Some(error) = unsafe { error.as_ref() } {
                log::debug!("notification not shown: {}", error.localizedDescription());
            }
        });
        center.addNotificationRequest_withCompletionHandler(&request, Some(&added));
    }
    if let Some(count) = orders.badge {
        center.setBadgeCount_withCompletionHandler(count as isize, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notification_is_known_by_its_session() {
        let me = std::process::id();
        assert_eq!(identifier(42), format!("session-{me}-42"));
        assert_eq!(session_of(&identifier(42)), Some(42));
        assert_eq!(session_of(&identifier(u64::MAX)), Some(u64::MAX));
        // One left up by another run of the app, or put up by another
        // copy of it, is not one of this run's, whatever its number.
        assert_eq!(
            session_of(&format!("session-{}-42", me.wrapping_add(1))),
            None
        );
        // Nor is anything else.
        for other in [
            "",
            "session-",
            "session-42",
            "session-x-42",
            &format!("session-{me}-"),
            &format!("session-{me}-x"),
            &format!("session-{me}--1"),
            &format!("sessions-{me}-42"),
        ] {
            assert_eq!(session_of(other), None, "{other:?}");
        }
    }

    #[test]
    fn outside_the_bundled_app_nothing_is_asked_of_the_system() {
        // The tests are no app: there is no centre, and nothing here
        // reaches for one (to ask would end the program).
        assert!(center().is_none());
        start(|| {});
        carry_out(&Orders {
            clear: true,
            withdraw: vec![1],
            post: vec![super::super::Notice {
                session: 2,
                title: "site".into(),
                subtitle: Some("Fix the login page".into()),
                body: "Finished, and waiting for you.".into(),
            }],
            badge: Some(1),
        });
        assert_eq!(take_clicked(), None);
    }

    #[test]
    fn the_delegate_can_be_made() {
        // The class is put together when first used: a mistake in how it
        // is declared would end the app at its first notification.
        let this = Delegate::alloc().set_ivars(());
        // SAFETY: NSObject's `init` on a newly allocated subclass of it.
        let delegate: Retained<Delegate> = unsafe { msg_send![super(this), init] };
        let object: &ProtocolObject<dyn UNUserNotificationCenterDelegate> =
            ProtocolObject::from_ref(&*delegate);
        // SAFETY: asking an object whether it answers to a message.
        let answers: bool = unsafe {
            msg_send![
                object,
                respondsToSelector: objc2::sel!(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:)
            ]
        };
        assert!(answers);
        // SAFETY: as above.
        let answers: bool = unsafe {
            msg_send![
                object,
                respondsToSelector: objc2::sel!(userNotificationCenter:willPresentNotification:withCompletionHandler:)
            ]
        };
        assert!(answers);
    }

    #[test]
    fn what_a_notification_says_can_be_put_together() {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str("site on mini"));
        content.setSubtitle(&NSString::from_str("Fix the login page"));
        content.setBody(&NSString::from_str("Finished, and waiting for you."));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&identifier(7)),
            &content,
            None,
        );
        assert_eq!(session_of(&request.identifier().to_string()), Some(7));
        assert_eq!(request.content().title().to_string(), "site on mini");
        assert_eq!(
            request.content().body().to_string(),
            "Finished, and waiting for you."
        );
    }
}
