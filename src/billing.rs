//! Who pays for a session, and what is done about one the Claude plan does
//! not cover.
//!
//! Two things say how a session is paid for. Claude Code says how it is
//! signed in, when the status-line helper asks it (see `protocol`); and the
//! helper works the rest out from what Claude Code reports with each
//! answer. They are put together here, apart from the window, where it can
//! be tested: what a session is billed as, what is said about that, and the
//! guard that holds typing back from a session billed per token until the
//! user has said to go on.

use std::time::{Duration, Instant};

use crate::{hooks::Billing, protocol};

/// How a session is signed in, as the status-line helper says it after
/// asking Claude Code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Auth {
    /// Nobody is signed in.
    Nobody,
    /// A Claude subscription: a login, or a long-lived token of one.
    Subscription,
    /// An API key, given outright or fetched by a helper.
    Key,
    /// A cloud provider: Bedrock, Vertex or Foundry.
    Cloud,
    /// There is an API key in the session's environment, and the user has
    /// told Claude Code not to use it: whatever the session runs on, it
    /// is not that key.
    KeyDeclined,
}

impl Auth {
    /// Read the helper's word for it. A word not known here says nothing:
    /// it is from a newer version, and guessing at it could call a
    /// subscription an API key.
    pub fn from_word(word: &str) -> Option<Self> {
        match word {
            protocol::AUTH_NONE => Some(Self::Nobody),
            protocol::AUTH_CLAUDE_AI | protocol::AUTH_OAUTH_TOKEN => Some(Self::Subscription),
            protocol::AUTH_API_KEY | protocol::AUTH_API_KEY_HELPER => Some(Self::Key),
            protocol::AUTH_THIRD_PARTY => Some(Self::Cloud),
            protocol::AUTH_KEY_DECLINED => Some(Self::KeyDeclined),
            _ => None,
        }
    }
}

/// What a session's usage is billed as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Billed {
    /// Covered by a subscription plan.
    Plan,
    /// A subscription past its plan's limits, drawing on paid usage
    /// credits (or, with those switched off, on nothing).
    Credits,
    /// Per token, with an API key: Claude Code says so.
    Key,
    /// Per token, through a cloud provider: Claude Code says so.
    Cloud,
    /// Per token as far as can be worked out, which is not far: Claude
    /// Code has not said how it is signed in, and its reports show no
    /// subscription. A guess, which is said as one and never acted on.
    Unsure,
    /// Nobody is signed in: nothing is billed, and nothing works.
    SignedOut,
}

/// What one report from a session says of how it is paid for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// How the session is signed in, where Claude Code was asked: not by
    /// a helper older than the asking, nor when it could not be asked.
    pub auth: Option<Auth>,
    /// The helper has heard Claude Code say, earlier in this run of it,
    /// that it was signed in with a subscription.
    pub subscribed_before: bool,
    /// What the helper worked out from what Claude Code reports.
    pub inferred: Option<Billing>,
    /// The report carries a subscription's usage windows, which only a
    /// subscriber's session is sent.
    pub windows: bool,
}

/// What is known of how a session is paid for: what it is billed as now,
/// and what of its past bears on reading its next report.
///
/// Neither source can be believed alone. Claude Code reports an API key
/// that is in the environment whether or not it uses it; and its reports
/// go on carrying a subscription's usage windows after a session has
/// stopped using the subscription. So what a session said before counts.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ledger {
    /// Claude Code has said the session was signed in with a subscription.
    said_subscription: bool,
    /// The session has been seen on a subscription: a report showed its
    /// usage windows, or the helper had worked out as much from them.
    seen_subscription: bool,
    billed: Option<Billed>,
}

impl Ledger {
    /// What the session is billed as, as of its last report. Nothing for
    /// one that has said nothing to go on.
    pub fn billed(&self) -> Option<Billed> {
        self.billed
    }

    /// Take in a report, and say what the session is billed as now: the
    /// one place where that is decided.
    ///
    /// - Claude Code says a subscription: the plan, or credits if that
    ///   was worked out (which of the two it says nowhere).
    /// - It says an API key or a cloud provider, having said a
    ///   subscription before: per token. The session changed part way,
    ///   and the usage windows its reports may still carry are old.
    /// - It has said an API key or a cloud provider all along: per token,
    ///   until the session is seen on a subscription. A key is reported
    ///   that Claude Code may not be using; the windows show that it is
    ///   not. From then on the session is on the subscription, and stays
    ///   so when a report comes without windows.
    /// - A key the user declined: the subscription if the session has
    ///   been seen on one, and otherwise not known yet.
    /// - Nobody signed in: that.
    /// - No word from Claude Code (an older helper on another Mac, or
    ///   `claude` could not be asked): as worked out from the reports,
    ///   which for an API key is a guess, and is called one.
    pub fn take(&mut self, report: Report) -> Option<Billed> {
        let before = self.said_subscription || report.subscribed_before;
        let seen = self.seen_subscription
            || report.windows
            || matches!(report.inferred, Some(Billing::Plan | Billing::Credits));
        let subscription = match report.inferred {
            Some(Billing::Credits) => Billed::Credits,
            _ => Billed::Plan,
        };
        self.billed = match report.auth {
            Some(Auth::Subscription) => Some(subscription),
            Some(Auth::Key | Auth::Cloud) if seen && !before => Some(subscription),
            Some(Auth::Key) => Some(Billed::Key),
            Some(Auth::Cloud) => Some(Billed::Cloud),
            Some(Auth::KeyDeclined) => seen.then_some(subscription),
            Some(Auth::Nobody) => Some(Billed::SignedOut),
            None => match report.inferred {
                None => None,
                Some(Billing::Api) if !seen => Some(Billed::Unsure),
                Some(_) => Some(subscription),
            },
        };
        self.said_subscription = before || report.auth == Some(Auth::Subscription);
        self.seen_subscription = seen;
        self.billed
    }
}

impl Billed {
    /// Whether the session is known to be billed per token: what typing
    /// is held back for. Not a guess that it is, which may be wrong, and
    /// a session on its plan must not be held back. Not credits, which
    /// some switch on to use and others switch off, so that nothing can
    /// be spent. Nor signed out, where `/login` has to be typed.
    pub fn held(self) -> bool {
        matches!(self, Self::Key | Self::Cloud)
    }

    /// Whether it is billed per token, known or guessed.
    pub fn per_token(self) -> bool {
        self.held() || self == Self::Unsure
    }

    /// Whether the session's cost is worth saying: it is being paid for,
    /// or may be, beyond the plan.
    pub fn costs(self) -> bool {
        self.per_token() || self == Self::Credits
    }

    /// The word for it on the chip in a session's label, in full and in
    /// short. None within the plan, which is not remarked on.
    pub fn chip(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Plan => None,
            Self::Credits => Some(("credits", "credits")),
            Self::Key | Self::Cloud | Self::Unsure => Some(("API", "API")),
            Self::SignedOut => Some(("not signed in", "no login")),
        }
    }

    /// What is said of it on a preview in the stack, the fullest form
    /// first: a preview has room for a few words, and a small one for
    /// fewer.
    pub fn mark(self) -> &'static [&'static str] {
        match self {
            Self::Plan => &[],
            Self::Credits => &["on paid credits", "paid credits", "credits"],
            Self::Key | Self::Cloud => &["billed per token", "per token", "API"],
            Self::Unsure => &["not on your plan?", "per token?", "API?"],
            Self::SignedOut => &["not signed in", "no login"],
        }
    }

    /// What is said of it above the session's terminal, the fullest form
    /// first, for a window with room for less; a form may be of two lines,
    /// with a line break between them. `machine` is the Mac the session is
    /// on, if not this one. Nothing within the plan.
    ///
    /// On credits it says two things. Someone who has switched credits on
    /// is paying; for someone who has switched them off the session
    /// spends nothing and simply stops answering, and they are owed the
    /// reason. A guess is worded as one.
    pub fn banner(self, machine: Option<&str>) -> Vec<String> {
        let (lead, more): (&str, &[&str]) = match self {
            Self::Plan => return Vec::new(),
            Self::Unsure => {
                let session = match machine {
                    Some(machine) => format!("This session on {machine}"),
                    None => "This session".to_owned(),
                };
                return vec![
                    format!(
                        "{session} does not seem to be on your Claude plan: it may be \
                         billed per token."
                    ),
                    format!("{session} does not seem to be on your Claude plan."),
                    "Not on your Claude plan?".to_owned(),
                ];
            }
            Self::Key => (
                "Billed per token",
                &[
                    "this session is using an API key, not your Claude plan.",
                    "an API key, not your Claude plan",
                ],
            ),
            Self::Cloud => (
                "Billed per token",
                &[
                    "this session is using a cloud provider, not your Claude plan.",
                    "a cloud provider, not your Claude plan",
                ],
            ),
            Self::Credits => (
                "On paid credits",
                &[
                    "this session is past your plan's limits. If credits are off for \
                     the account, it will not answer until the limits reset.",
                    "this session is past your plan's limits.\nIf credits are off for \
                     the account, it will not answer until the limits reset.",
                    "past your plan's limits.\nWith credits off, no answers until the \
                     limits reset.",
                    "past your plan's limits",
                ],
            ),
            Self::SignedOut => (
                "Not signed in",
                &["run /login in this session.", "run /login"],
            ),
        };
        let lead = match machine {
            Some(machine) => format!("{lead} on {machine}"),
            None => lead.to_owned(),
        };
        more.iter()
            .map(|more| format!("{lead}: {more}"))
            .chain([lead.clone()])
            .collect()
    }
}

/// What the overlay over a session that typing is held back from says:
/// that it is, and why; and after the button, where to turn the check off
/// (someone who only ever uses an API key would meet it on every session).
/// Why and where are said in fewer words in a narrow window.
pub const HELD_TITLE: &str = "Typing is held back";
pub const HELD_WHY: [&str; 3] = [
    "This session is billed per token, not to your Claude plan.",
    "This session is billed per token.",
    "Billed per token.",
];
/// The button that lets typing through, with the key that does the same.
pub const HELD_BUTTON: &str = "Type here anyway  ⌘↩";
pub const HELD_FOOT: [&str; 3] = [
    "Settings (⌘,) can turn this check off",
    "Settings (⌘,) turns this off",
    "Off in Settings (⌘,)",
];

/// How long the overlay stands out after something typed was held back,
/// so that it is plain why nothing happened.
const STRESS: Duration = Duration::from_millis(600);

/// Leave to send a session's program something the user did. Every way a
/// session has of sending such a thing takes one, and the only way to come
/// by one is to ask the session's [`Guard`]: so nothing typed, pasted,
/// dropped or clicked can reach a program that typing is held back from,
/// by any path, without the guard having been asked.
#[derive(Clone, Copy, Debug)]
pub struct Leave(());

/// What it is that the user did, for which leave to send it is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sent {
    /// Something the user would expect to see arrive: a key, text, a
    /// paste, a click. Held back, it is counted, and what holds it stands
    /// out for a moment.
    Typed,
    /// Something nobody would miss: a key let go, the pointer moving.
    Passing,
    /// Escape or Ctrl+C, which stop what a program is doing. They pass
    /// whatever is held back: a session must not go on spending for want
    /// of a way to stop it (the work was begun before typing was held
    /// back, or from somewhere else).
    Interrupt,
}

/// What stands between the user's typing and a session billed per token.
/// While such a session has not been accepted, nothing the user does is
/// sent to its program but what interrupts it.
///
/// Accepting is for the session, and for as long as it stays billed per
/// token: once it is seen billed any other way, the guard is up again the
/// next time it is billed per token. It is kept nowhere but here, so a
/// session is asked about again after the app restarts.
#[derive(Clone, Copy, Debug, Default)]
pub struct Guard {
    accepted: bool,
    /// When something was last held back, and how many things have been.
    held_at: Option<Instant>,
    held: u32,
}

impl Guard {
    /// Take in what the session is billed as now. When that is not known
    /// (before a session's first report, or between two) nothing changes:
    /// not knowing is no sign that it has gone back to the plan. Nor does
    /// a guess that it is billed per token undo what was said of it when
    /// that was known.
    pub fn see(&mut self, billed: Option<Billed>) {
        if billed.is_some_and(|billed| !billed.per_token()) {
            self.accepted = false;
        }
    }

    /// Whether typing is held back from a session billed as `billed`, the
    /// setting for the guard being `on`.
    pub fn raised(&self, billed: Option<Billed>, on: bool) -> bool {
        on && !self.accepted && billed.is_some_and(Billed::held)
    }

    /// The user has said to go on. Returns whether there was anything to
    /// accept.
    pub fn accept(&mut self, billed: Option<Billed>, on: bool) -> bool {
        let raised = self.raised(billed, on);
        if raised {
            self.accepted = true;
            self.held_at = None;
        }
        raised
    }

    /// Leave to send the session's program something the user did at
    /// `now`, or none while typing is held back.
    pub fn leave(
        &mut self,
        billed: Option<Billed>,
        on: bool,
        what: Sent,
        now: Instant,
    ) -> Option<Leave> {
        if what == Sent::Interrupt || !self.raised(billed, on) {
            return Some(Leave(()));
        }
        if what == Sent::Typed {
            self.held_at = Some(now);
            self.held = self.held.saturating_add(1);
        }
        None
    }

    /// Whether the user has accepted the session as it is billed now.
    pub fn accepted(&self) -> bool {
        self.accepted
    }

    /// How many things have been held back, for diagnostics.
    pub fn held(&self) -> u32 {
        self.held
    }

    /// How much the overlay stands out at `now`, from 1 just after
    /// something was held back to 0 a moment later.
    pub fn stress(&self, now: Instant) -> f32 {
        let Some(at) = self.held_at else { return 0.0 };
        let age = now.saturating_duration_since(at);
        (1.0 - age.as_secs_f32() / STRESS.as_secs_f32()).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_a_session_is_signed_in_is_read_from_the_helpers_word_for_it() {
        assert_eq!(Auth::from_word("none"), Some(Auth::Nobody));
        assert_eq!(Auth::from_word("claude.ai"), Some(Auth::Subscription));
        assert_eq!(Auth::from_word("oauth_token"), Some(Auth::Subscription));
        assert_eq!(Auth::from_word("api_key"), Some(Auth::Key));
        assert_eq!(Auth::from_word("api_key_helper"), Some(Auth::Key));
        assert_eq!(Auth::from_word("third_party"), Some(Auth::Cloud));
        assert_eq!(Auth::from_word("key_declined"), Some(Auth::KeyDeclined));
        // Every word the helper may send is one that is understood.
        for word in protocol::AUTH_WORDS {
            assert!(Auth::from_word(word).is_some(), "{word}");
        }
        // Anything else says nothing, and least of all an API key.
        for word in ["", "API_KEY", "apikey", "console", "claude.ai "] {
            assert_eq!(Auth::from_word(word), None, "{word:?}");
        }
    }

    /// A report: how Claude Code says it is signed in, what was worked
    /// out, and whether the usage windows are in it.
    fn report(auth: Option<Auth>, inferred: Option<Billing>, windows: bool) -> Report {
        Report {
            auth,
            inferred,
            windows,
            subscribed_before: false,
        }
    }

    /// What a session is billed as after each of some reports in turn.
    fn billed_through(reports: &[Report]) -> Vec<Option<Billed>> {
        let mut ledger = Ledger::default();
        reports.iter().map(|report| ledger.take(*report)).collect()
    }

    const KEY: Option<Auth> = Some(Auth::Key);
    const CLOUD: Option<Auth> = Some(Auth::Cloud);
    const SUBSCRIPTION: Option<Auth> = Some(Auth::Subscription);
    const DECLINED: Option<Auth> = Some(Auth::KeyDeclined);
    const PLAN: Option<Billing> = Some(Billing::Plan);
    const CREDITS: Option<Billing> = Some(Billing::Credits);
    const API: Option<Billing> = Some(Billing::Api);

    #[test]
    fn on_a_subscription_plan_or_credits_is_as_worked_out() {
        for windows in [false, true] {
            let of = |inferred| Ledger::default().take(report(SUBSCRIPTION, inferred, windows));
            assert_eq!(of(PLAN), Some(Billed::Plan));
            assert_eq!(of(CREDITS), Some(Billed::Credits));
            // An API key worked out from the windows' absence is not one,
            // and before the first answer nothing is worked out at all.
            assert_eq!(of(API), Some(Billed::Plan));
            assert_eq!(of(None), Some(Billed::Plan));
        }
    }

    #[test]
    fn an_api_key_from_the_start_is_billed_per_token_until_a_subscription_is_seen() {
        for (auth, billed) in [(KEY, Billed::Key), (CLOUD, Billed::Cloud)] {
            // Before any answer, and after answers with no usage windows.
            let went = billed_through(&[
                report(auth, None, false),
                report(auth, API, false),
                report(auth, API, false),
            ]);
            assert_eq!(went, [Some(billed); 3]);
        }
        // A key in the environment is reported whether or not it is used.
        // The windows show that it is not: the session is on its plan,
        // and stays there through reports that come without them,
        // whatever the helper makes of those.
        let went = billed_through(&[
            report(KEY, None, false),
            report(KEY, PLAN, true),
            report(KEY, PLAN, false),
            report(KEY, API, false),
            report(KEY, None, false),
            report(KEY, CREDITS, true),
            report(KEY, API, false),
        ]);
        assert_eq!(
            went,
            [
                Some(Billed::Key),
                Some(Billed::Plan),
                Some(Billed::Plan),
                Some(Billed::Plan),
                Some(Billed::Plan),
                Some(Billed::Credits),
                Some(Billed::Plan),
            ]
        );
        // The helper had worked out a subscription before the app was
        // there to see the windows: that counts as having seen them.
        assert_eq!(
            billed_through(&[report(KEY, PLAN, false), report(KEY, API, false)]),
            [Some(Billed::Plan); 2]
        );
    }

    #[test]
    fn a_session_that_changes_to_an_api_key_part_way_is_billed_per_token() {
        // On the subscription, with its usage windows; then Claude Code
        // says an API key, while its reports go on carrying the windows
        // they had and the helper goes on working out a plan from them.
        let went = billed_through(&[
            report(SUBSCRIPTION, PLAN, true),
            report(KEY, PLAN, true),
            report(KEY, CREDITS, true),
            report(KEY, PLAN, false),
            report(KEY, API, false),
            report(CLOUD, PLAN, true),
        ]);
        assert_eq!(
            went,
            [
                Some(Billed::Plan),
                Some(Billed::Key),
                Some(Billed::Key),
                Some(Billed::Key),
                Some(Billed::Key),
                Some(Billed::Cloud),
            ]
        );
        // Signed in to the subscription again, and off it again.
        let went = billed_through(&[
            report(SUBSCRIPTION, PLAN, true),
            report(KEY, PLAN, true),
            report(SUBSCRIPTION, PLAN, true),
            report(KEY, PLAN, true),
        ]);
        assert_eq!(
            went[1..],
            [Some(Billed::Key), Some(Billed::Plan), Some(Billed::Key)]
        );
        // The app was not there when it was on the subscription (it was
        // restarted since), but the helper was, and says so.
        let told = Report {
            subscribed_before: true,
            ..report(KEY, PLAN, true)
        };
        assert_eq!(
            billed_through(&[told, report(KEY, PLAN, true)]),
            [Some(Billed::Key); 2]
        );
        // Without that, the same reports read as a key that is not used.
        assert_eq!(
            billed_through(&[report(KEY, PLAN, true)]),
            [Some(Billed::Plan)]
        );
    }

    #[test]
    fn a_declined_api_key_is_never_billed_per_token() {
        // Until an answer shows the subscription, it is not known what
        // the session runs on: nothing is said of it.
        let went = billed_through(&[
            report(DECLINED, None, false),
            report(DECLINED, API, false),
            report(DECLINED, PLAN, true),
            report(DECLINED, API, false),
            report(DECLINED, CREDITS, true),
        ]);
        assert_eq!(
            went,
            [
                None,
                None,
                Some(Billed::Plan),
                Some(Billed::Plan),
                Some(Billed::Credits),
            ]
        );
        assert!(went.iter().flatten().all(|billed| !billed.per_token()));
    }

    #[test]
    fn nobody_signed_in_is_that_whatever_the_reports_carry() {
        for inferred in [None, PLAN, CREDITS, API] {
            for windows in [false, true] {
                let billed = Ledger::default().take(report(Some(Auth::Nobody), inferred, windows));
                assert_eq!(billed, Some(Billed::SignedOut));
            }
        }
    }

    #[test]
    fn with_no_word_from_claude_code_a_session_is_billed_as_was_worked_out() {
        // What an agent on another Mac that has not been brought up to
        // date still sends, and what there is when `claude` cannot be
        // asked.
        assert_eq!(
            billed_through(&[
                report(None, None, false),
                report(None, PLAN, true),
                report(None, CREDITS, true),
                // Having seen a subscription, the windows' absence is not
                // taken for an API key.
                report(None, API, false),
            ]),
            [
                None,
                Some(Billed::Plan),
                Some(Billed::Credits),
                Some(Billed::Plan),
            ]
        );
        // Never having seen one, it is taken for one, as a guess.
        assert_eq!(
            billed_through(&[report(None, API, false), report(None, PLAN, true)]),
            [Some(Billed::Unsure), Some(Billed::Plan)]
        );
    }

    #[test]
    fn what_is_only_worked_out_never_holds_typing_back() {
        // Whatever the helper works out, with no word from Claude Code:
        // marked it may be, held back never.
        for inferred in [None, PLAN, CREDITS, API] {
            for windows in [false, true] {
                for seen_before in [false, true] {
                    let mut ledger = Ledger::default();
                    if seen_before {
                        ledger.take(report(None, PLAN, true));
                    }
                    let billed = ledger.take(report(None, inferred, windows));
                    let mut guard = Guard::default();
                    guard.see(billed);
                    assert!(!guard.raised(billed, true), "{inferred:?} {windows}");
                    assert!(billed.is_none_or(|billed| !billed.held()));
                }
            }
        }
        assert!(Billed::Unsure.per_token() && Billed::Unsure.costs());
        assert!(!Billed::Unsure.held());
    }

    #[test]
    fn only_a_session_known_to_be_billed_per_token_is_one_typing_is_held_back_for() {
        for billed in [Billed::Key, Billed::Cloud] {
            assert!(
                billed.held() && billed.per_token() && billed.costs(),
                "{billed:?}"
            );
        }
        assert!(!Billed::Credits.held() && !Billed::Credits.per_token());
        assert!(Billed::Credits.costs());
        for billed in [Billed::Plan, Billed::SignedOut] {
            assert!(!billed.held() && !billed.per_token() && !billed.costs());
        }
    }

    #[test]
    fn what_is_said_of_a_session_names_its_state_and_its_machine() {
        assert!(Billed::Plan.banner(None).is_empty());
        assert!(Billed::Plan.mark().is_empty() && Billed::Plan.chip().is_none());
        assert_eq!(
            Billed::Key.banner(None),
            [
                "Billed per token: this session is using an API key, not your Claude plan.",
                "Billed per token: an API key, not your Claude plan",
                "Billed per token",
            ]
        );
        assert_eq!(
            Billed::Cloud.banner(Some("mini"))[0],
            "Billed per token on mini: this session is using a cloud provider, not your Claude plan."
        );
        // A guess is worded as one, on the window and on the preview.
        assert_eq!(
            Billed::Unsure.banner(None),
            [
                "This session does not seem to be on your Claude plan: it may be billed per token.",
                "This session does not seem to be on your Claude plan.",
                "Not on your Claude plan?",
            ]
        );
        assert_eq!(
            Billed::Unsure.banner(Some("mini"))[1],
            "This session on mini does not seem to be on your Claude plan."
        );
        assert!(
            Billed::Unsure
                .mark()
                .iter()
                .all(|words| words.ends_with('?'))
        );
        // Credits may be switched on to be used, or off so that nothing
        // can be spent: what is said fits both.
        let credits = Billed::Credits.banner(Some("mini"));
        assert_eq!(
            credits[0],
            "On paid credits on mini: this session is past your plan's limits. If credits \
             are off for the account, it will not answer until the limits reset."
        );
        // Where that does not fit on a line it is said on two, and in
        // fewer words before the second thing is left out.
        assert_eq!(
            credits[1].lines().collect::<Vec<_>>(),
            [
                "On paid credits on mini: this session is past your plan's limits.",
                "If credits are off for the account, it will not answer until the limits reset.",
            ]
        );
        assert_eq!(
            credits[2].lines().nth(1),
            Some("With credits off, no answers until the limits reset.")
        );
        assert_eq!(credits.last().unwrap(), "On paid credits on mini");
        assert_eq!(
            Billed::SignedOut.banner(None)[0],
            "Not signed in: run /login in this session."
        );
        // Each form is shorter than the one before, down to a few words.
        for billed in [
            Billed::Credits,
            Billed::Key,
            Billed::Cloud,
            Billed::Unsure,
            Billed::SignedOut,
        ] {
            for forms in [billed.banner(None), billed.banner(Some("mini"))] {
                // (As wide as its longest line.)
                let wide = |form: &String| form.lines().map(str::len).max().unwrap_or(0);
                assert!(forms.windows(2).all(|pair| wide(&pair[0]) > wide(&pair[1])));
                assert!(forms.iter().all(|form| form.lines().count() <= 2));
                assert!(forms.last().unwrap().len() <= 24, "{forms:?}");
            }
            let mark = billed.mark();
            assert!(mark.windows(2).all(|pair| pair[0].len() > pair[1].len()));
            assert!(mark.last().unwrap().len() <= 8, "{mark:?}");
            assert!(billed.chip().is_some());
        }
        // What the overlay says comes in shorter forms too.
        for forms in [HELD_WHY, HELD_FOOT] {
            assert!(forms.windows(2).all(|pair| pair[0].len() > pair[1].len()));
            assert!(forms[2].chars().count() <= HELD_BUTTON.chars().count());
        }
    }

    #[test]
    fn typing_is_held_back_from_a_session_billed_per_token_until_it_is_accepted() {
        let now = Instant::now();
        for billed in [Billed::Key, Billed::Cloud] {
            let billed = Some(billed);
            let mut guard = Guard::default();
            guard.see(billed);
            assert!(guard.raised(billed, true), "{billed:?}");
            assert!(guard.leave(billed, true, Sent::Typed, now).is_none());
            assert!(guard.leave(billed, true, Sent::Passing, now).is_none());
            // Only what was meant to arrive is counted.
            assert_eq!(guard.held(), 1);
            assert!(guard.accept(billed, true));
            assert!(guard.accepted() && !guard.raised(billed, true));
            assert!(guard.leave(billed, true, Sent::Typed, now).is_some());
            assert_eq!(guard.held(), 1);
            // Nothing more to accept.
            assert!(!guard.accept(billed, true));
        }
    }

    #[test]
    fn what_interrupts_a_program_passes_whatever_is_held_back() {
        let now = Instant::now();
        let key = Some(Billed::Key);
        let mut guard = Guard::default();
        guard.see(key);
        assert!(guard.leave(key, true, Sent::Interrupt, now).is_some());
        // It is not counted as held back, makes nothing stand out, and
        // accepts nothing: what is typed next is held as before.
        assert_eq!(guard.held(), 0);
        assert_eq!(guard.stress(now), 0.0);
        assert!(guard.raised(key, true));
        assert!(guard.leave(key, true, Sent::Typed, now).is_none());
    }

    #[test]
    fn typing_is_never_held_back_on_the_plan_on_credits_signed_out_or_on_a_guess() {
        let now = Instant::now();
        let free = [
            None,
            Some(Billed::Plan),
            Some(Billed::Credits),
            Some(Billed::SignedOut),
            Some(Billed::Unsure),
        ];
        for billed in free {
            let mut guard = Guard::default();
            guard.see(billed);
            assert!(!guard.raised(billed, true), "{billed:?}");
            assert!(guard.leave(billed, true, Sent::Typed, now).is_some());
            assert_eq!(guard.held(), 0);
            // And there is nothing to accept.
            assert!(!guard.accept(billed, true) && !guard.accepted());
        }
    }

    #[test]
    fn a_session_accepted_is_asked_about_again_once_it_has_been_billed_otherwise() {
        let key = Some(Billed::Key);
        let mut guard = Guard::default();
        guard.see(key);
        assert!(guard.accept(key, true));
        // More of the same, and a report or two with nothing known, change
        // nothing; nor does it matter which kind of per token it is, or
        // that for a while it is only a guess (Claude Code could not be
        // asked).
        for seen in [key, None, Some(Billed::Cloud), Some(Billed::Unsure), None] {
            guard.see(seen);
            assert!(!guard.raised(key, true), "{seen:?}");
        }
        // Back on the plan, and off it again.
        guard.see(Some(Billed::Plan));
        guard.see(key);
        assert!(guard.raised(key, true));
        assert!(guard.accept(key, true));
        // From credits to an API key: the guard is up, having been down
        // all the while the session was on credits.
        guard.see(Some(Billed::Credits));
        assert!(!guard.raised(Some(Billed::Credits), true));
        guard.see(key);
        assert!(guard.raised(key, true));
        assert!(guard.accept(key, true));
        // Signed out and in again with a key.
        guard.see(Some(Billed::SignedOut));
        guard.see(key);
        assert!(guard.raised(key, true));
    }

    #[test]
    fn with_the_setting_off_nothing_is_held_back() {
        let now = Instant::now();
        let key = Some(Billed::Key);
        let mut guard = Guard::default();
        guard.see(key);
        assert!(!guard.raised(key, false));
        assert!(guard.leave(key, false, Sent::Typed, now).is_some());
        assert_eq!(guard.held(), 0);
        // Nothing was accepted by that: switched on again, it is up.
        assert!(!guard.accept(key, false));
        assert!(guard.raised(key, true));
    }

    #[test]
    fn the_overlay_stands_out_for_a_moment_after_something_is_held_back() {
        let now = Instant::now();
        let key = Some(Billed::Key);
        let mut guard = Guard::default();
        assert_eq!(guard.stress(now), 0.0);
        // Not for what nobody would miss.
        assert!(guard.leave(key, true, Sent::Passing, now).is_none());
        assert_eq!(guard.stress(now), 0.0);
        assert!(guard.leave(key, true, Sent::Typed, now).is_none());
        assert_eq!(guard.stress(now), 1.0);
        let half = guard.stress(now + STRESS / 2);
        assert!((0.4..0.6).contains(&half), "{half}");
        assert_eq!(guard.stress(now + STRESS), 0.0);
        assert_eq!(guard.stress(now + STRESS * 10), 0.0);
        // Once accepted there is nothing to stand out.
        assert!(guard.leave(key, true, Sent::Typed, now).is_none());
        guard.accept(key, true);
        assert_eq!(guard.stress(now), 0.0);
    }
}
