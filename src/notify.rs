//! Telling the user that a session waits for them while the app is not in
//! front: a notification, and a count on the Dock icon.
//!
//! What is told, and when, is decided here, where it can be tested; `mac`
//! hands it to the system.

pub mod mac;

use crate::{
    session::SessionId,
    stage::{Status, Tracker},
};

/// What a session is doing, as far as calling for its user goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Call {
    /// Nothing that says: not begun, ended, or no Claude session at all.
    #[default]
    Quiet,
    /// At work: in a turn of its own, or waiting for its subagents.
    Busy,
    /// It has asked something, and goes no further without an answer.
    Asking,
    /// Its work is done and the turn is the user's.
    Done,
}

impl Call {
    pub fn of(tracker: &Tracker) -> Self {
        if tracker.asking() {
            Self::Asking
        } else if tracker.busy() {
            Self::Busy
        } else if tracker.status() == Status::Awaiting {
            Self::Done
        } else {
            Self::Quiet
        }
    }

    /// Whether a session that `was` doing one thing and now does this has
    /// something new to tell its user: it asks something it was not
    /// asking, or it was at work, or stopped at a question, and is done.
    /// One that waits without ever having worked (a new one, left at its
    /// prompt) has not.
    ///
    /// (A question the user puts aside leaves the session done too, but
    /// that they do in the app, in front, where nothing is told.)
    pub(crate) fn begins_waiting(self, was: Self) -> bool {
        match self {
            Self::Asking => was != Self::Asking,
            Self::Done => matches!(was, Self::Busy | Self::Asking),
            Self::Quiet | Self::Busy => false,
        }
    }

    fn waits(self) -> bool {
        matches!(self, Self::Asking | Self::Done)
    }
}

/// Who a notice is about: the session's name, the machine it is on if not
/// this one, and what its conversation is called, if anything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    pub name: String,
    pub machine: Option<String>,
    pub title: Option<String>,
    /// The tool it asks leave to use, when it asks and says which.
    pub tool: Option<String>,
    /// Its turn ended on an error rather than at its end.
    pub failed: bool,
}

/// The most a notification says of a name, of a title and of a tool: all
/// three are a program's to choose, here or on another machine.
const NAME_MOST: usize = 60;
const TITLE_MOST: usize = 100;
const TOOL_MOST: usize = 40;

/// A program's text made fit to show: on one line, with nothing in it
/// that is not for showing, and no longer than `most` characters.
fn shown(text: &str, most: usize) -> String {
    let mut plain = String::new();
    for word in text.split(|ch: char| ch.is_whitespace() || ch.is_control()) {
        if word.is_empty() {
            continue;
        }
        if !plain.is_empty() {
            plain.push(' ');
        }
        plain.push_str(word);
    }
    if plain.chars().count() > most {
        plain = plain.chars().take(most.saturating_sub(1)).collect();
        plain.push('…');
    }
    plain
}

/// One notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub session: SessionId,
    pub title: String,
    pub subtitle: Option<String>,
    pub body: String,
}

impl Notice {
    fn new(session: SessionId, call: Call, about: About) -> Self {
        let name = shown(&about.name, NAME_MOST);
        let title = match &about.machine {
            Some(machine) => format!("{name} on {}", shown(machine, NAME_MOST)),
            None => name,
        };
        let tool = about.tool.as_deref().map(|tool| shown(tool, TOOL_MOST));
        let body = match (call, tool.as_deref()) {
            (Call::Asking, Some("AskUserQuestion")) => "Has a question for you.".to_owned(),
            (Call::Asking, Some("ExitPlanMode")) => "Has a plan for you to look at.".to_owned(),
            (Call::Asking, Some(tool)) if !tool.is_empty() => {
                format!("Asks whether it may use {tool}.")
            }
            (Call::Asking, _) => "Needs an answer from you.".to_owned(),
            _ if about.failed => "Stopped on an error, and waiting for you.".to_owned(),
            _ => "Finished, and waiting for you.".to_owned(),
        };
        Self {
            session,
            title,
            subtitle: about
                .title
                .map(|title| shown(&title, TITLE_MOST))
                .filter(|title| !title.is_empty()),
            body,
        }
    }
}

/// What the system is to be told, in this order: notifications to take
/// away (every one the app ever put up, or those of the sessions named),
/// ones to put up, and the number for the Dock icon if it has changed
/// (none at all for 0).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Orders {
    pub clear: bool,
    pub withdraw: Vec<SessionId>,
    pub post: Vec<Notice>,
    pub badge: Option<usize>,
}

impl Orders {
    fn is_empty(&self) -> bool {
        !self.clear && self.withdraw.is_empty() && self.post.is_empty() && self.badge.is_none()
    }
}

/// The sessions the user has been told of and has not yet come to see,
/// and what is still to be said to the system about them.
#[derive(Debug, Default)]
pub struct Desk {
    unseen: Vec<SessionId>,
    orders: Orders,
    /// The sessions whose notice the system has been handed.
    posted: Vec<SessionId>,
    /// The number the system was last told to show on the Dock icon.
    shown: usize,
}

impl Desk {
    /// A session that `was` doing one thing `now` does another. If it has
    /// begun to wait and that is `wanted` news (the app is not in front,
    /// and the user has not turned this off), it is told of. If it was
    /// told of and waits no more (it was answered from somewhere else, or
    /// went on by itself), what was said is taken back.
    pub fn changed(
        &mut self,
        session: SessionId,
        was: Call,
        now: Call,
        wanted: bool,
        about: impl FnOnce() -> About,
    ) {
        if wanted && now.begins_waiting(was) {
            // One notice for a session: a later one takes the earlier
            // one's place. (One of its own already to be taken away
            // still is, first: the new one is put up after.)
            self.orders.post.retain(|notice| notice.session != session);
            self.orders.post.push(Notice::new(session, now, about()));
            if !self.unseen.contains(&session) {
                self.unseen.push(session);
            }
        } else if !now.waits() {
            self.take_back(session);
        }
    }

    /// The sessions there are now: one told of that is no longer among
    /// them (it was closed) has nothing waiting any more.
    pub fn keep(&mut self, live: impl Fn(SessionId) -> bool) {
        let gone: Vec<SessionId> = self
            .unseen
            .iter()
            .copied()
            .filter(|id| !live(*id))
            .collect();
        for session in gone {
            self.take_back(session);
        }
    }

    /// The user is looking at the app (or wants none of this): nothing is
    /// unseen any more. What was not yet put up is not put up, and what
    /// was is taken away: this copy of the app's own, and no other's.
    pub fn seen(&mut self) {
        self.unseen.clear();
        self.orders.post.clear();
        for session in self.posted.drain(..) {
            if !self.orders.withdraw.contains(&session) {
                self.orders.withdraw.push(session);
            }
        }
    }

    /// The app is opening: whatever a copy of it left up the last time it
    /// ran (it was killed, say) is of sessions nobody can go to.
    pub fn start_over(&mut self) {
        self.seen();
        self.orders.withdraw.clear();
        self.orders.clear = true;
        // Whatever the Dock icon says, it is to say nothing.
        self.orders.badge = Some(0);
    }

    /// The app is closing: its own go, and the Dock icon says nothing of
    /// an app that is not running.
    pub fn close(&mut self) {
        self.seen();
        self.orders.badge = Some(0);
    }

    /// What there is to tell the system since the last time, if anything.
    pub fn take(&mut self) -> Option<Orders> {
        // (A count ordered outright, at opening or closing, is said
        // whether or not it is thought to be a change.)
        if self.unseen.len() != self.shown || self.orders.badge.is_some() {
            self.shown = self.unseen.len();
            self.orders.badge = Some(self.shown);
        }
        if self.orders.is_empty() {
            return None;
        }
        for notice in &self.orders.post {
            if !self.posted.contains(&notice.session) {
                self.posted.push(notice.session);
            }
        }
        Some(std::mem::take(&mut self.orders))
    }

    /// How many sessions wait unseen.
    pub fn unseen(&self) -> usize {
        self.unseen.len()
    }

    fn take_back(&mut self, session: SessionId) {
        if let Some(at) = self.unseen.iter().position(|id| *id == session) {
            self.unseen.remove(at);
            self.orders.post.retain(|notice| notice.session != session);
            // One that never reached the system needs no taking away.
            if let Some(at) = self.posted.iter().position(|id| *id == session) {
                self.posted.remove(at);
                self.orders.withdraw.push(session);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about(name: &str) -> About {
        About {
            name: name.to_owned(),
            ..About::default()
        }
    }

    #[test]
    fn a_session_begins_to_wait_when_its_work_is_done_or_it_asks() {
        use Call::*;
        // Done after work, and a question from anywhere but a question.
        assert!(Done.begins_waiting(Busy));
        assert!(Asking.begins_waiting(Busy));
        assert!(Asking.begins_waiting(Quiet));
        assert!(Asking.begins_waiting(Done));
        // One that stopped at a question and is done after all (it was
        // answered from somewhere else, and that ended its turn).
        assert!(Done.begins_waiting(Asking));
        // Not one that never worked, nor anything that is not waiting.
        assert!(!Done.begins_waiting(Quiet));
        assert!(!Done.begins_waiting(Done));
        assert!(!Asking.begins_waiting(Asking));
        for was in [Quiet, Busy, Asking, Done] {
            assert!(!Busy.begins_waiting(was));
            assert!(!Quiet.begins_waiting(was));
        }
    }

    #[test]
    fn a_notice_says_who_waits_and_for_what() {
        let done = Notice::new(7, Call::Done, about("site"));
        assert_eq!(done.session, 7);
        assert_eq!(done.title, "site");
        assert_eq!(done.subtitle, None);
        assert_eq!(done.body, "Finished, and waiting for you.");
        // On another machine, and with what its conversation is called.
        let far = Notice::new(
            8,
            Call::Done,
            About {
                name: "site".into(),
                machine: Some("mini".into()),
                title: Some("Fix the login page".into()),
                ..About::default()
            },
        );
        assert_eq!(far.title, "site on mini");
        assert_eq!(far.subtitle.as_deref(), Some("Fix the login page"));
        // A title of nothing but spaces is no title.
        let blank = Notice::new(
            8,
            Call::Done,
            About {
                title: Some("  ".into()),
                ..about("site")
            },
        );
        assert_eq!(blank.subtitle, None);
        // What it asks, as far as it says.
        let asks = |tool: Option<&str>| {
            Notice::new(
                1,
                Call::Asking,
                About {
                    tool: tool.map(str::to_owned),
                    ..about("site")
                },
            )
            .body
        };
        assert_eq!(asks(Some("Bash")), "Asks whether it may use Bash.");
        assert_eq!(asks(Some("AskUserQuestion")), "Has a question for you.");
        assert_eq!(asks(Some("ExitPlanMode")), "Has a plan for you to look at.");
        assert_eq!(asks(None), "Needs an answer from you.");
        assert_eq!(asks(Some("  ")), "Needs an answer from you.");
        // A turn that ended on an error is not said to have finished.
        let failed = Notice::new(
            1,
            Call::Done,
            About {
                failed: true,
                ..about("site")
            },
        );
        assert_eq!(failed.body, "Stopped on an error, and waiting for you.");
    }

    #[test]
    fn what_a_program_chose_is_cut_to_size_and_kept_to_one_line() {
        assert_eq!(
            shown("  Fix\tthe\n login\u{7} page ", 100),
            "Fix the login page"
        );
        assert_eq!(shown("abcdef", 6), "abcdef");
        assert_eq!(shown("abcdefg", 6), "abcde…");
        assert_eq!(shown("\u{1b}[31m", 10), "[31m");
        let long = "x".repeat(5000);
        let notice = Notice::new(
            1,
            Call::Asking,
            About {
                name: long.clone(),
                machine: Some(long.clone()),
                title: Some(long.clone()),
                tool: Some(long.clone()),
                failed: false,
            },
        );
        assert!(notice.title.chars().count() <= 2 * NAME_MOST + 4);
        assert_eq!(notice.subtitle.unwrap().chars().count(), TITLE_MOST);
        assert!(notice.body.chars().count() <= TOOL_MOST + 30);
    }

    #[test]
    fn nothing_is_told_while_the_app_is_in_front() {
        let mut desk = Desk::default();
        desk.changed(1, Call::Busy, Call::Done, false, || about("a"));
        desk.changed(2, Call::Busy, Call::Asking, false, || about("b"));
        assert_eq!(desk.take(), None);
        assert_eq!(desk.unseen(), 0);
    }

    #[test]
    fn sessions_that_begin_to_wait_are_told_of_and_counted() {
        let mut desk = Desk::default();
        desk.changed(1, Call::Busy, Call::Done, true, || about("a"));
        desk.changed(2, Call::Busy, Call::Asking, true, || about("b"));
        // One that only went to work is not.
        desk.changed(3, Call::Quiet, Call::Busy, true, || about("c"));
        let orders = desk.take().unwrap();
        assert!(!orders.clear && orders.withdraw.is_empty());
        assert_eq!(
            orders.post.iter().map(|n| n.session).collect::<Vec<_>>(),
            [1, 2]
        );
        assert_eq!(orders.badge, Some(2));
        // Said once.
        assert_eq!(desk.take(), None);
        // The same session asking after it was done is one session still:
        // a new notice, the same count.
        desk.changed(1, Call::Done, Call::Asking, true, || about("a"));
        let orders = desk.take().unwrap();
        assert_eq!(orders.post.len(), 1);
        assert_eq!(orders.badge, None);
        assert_eq!(desk.unseen(), 2);
    }

    #[test]
    fn two_things_from_one_session_before_the_system_hears_are_one_notice() {
        let mut desk = Desk::default();
        desk.changed(1, Call::Busy, Call::Asking, true, || about("a"));
        desk.changed(1, Call::Asking, Call::Busy, true, || about("a"));
        desk.changed(1, Call::Busy, Call::Done, true, || about("a"));
        let orders = desk.take().unwrap();
        assert_eq!(orders.post.len(), 1);
        assert_eq!(orders.post[0].body, "Finished, and waiting for you.");
        // The first never reached the system: there is none to take away.
        assert!(orders.withdraw.is_empty());
        assert_eq!(orders.badge, Some(1));
    }

    #[test]
    fn one_that_goes_on_without_the_user_is_taken_back() {
        let mut desk = Desk::default();
        desk.changed(1, Call::Busy, Call::Asking, true, || about("a"));
        desk.changed(2, Call::Busy, Call::Done, true, || about("b"));
        desk.take();
        // Answered from somewhere else: it is at work again.
        desk.changed(1, Call::Asking, Call::Busy, true, || about("a"));
        let orders = desk.take().unwrap();
        assert_eq!(orders.withdraw, [1]);
        assert!(orders.post.is_empty() && !orders.clear);
        assert_eq!(orders.badge, Some(1));
        // One taken back before the system heard of it is never put up.
        desk.changed(3, Call::Busy, Call::Done, true, || about("c"));
        desk.changed(3, Call::Done, Call::Busy, true, || about("c"));
        assert_eq!(desk.take(), None);
        // One that stopped at a question and is done after all is the
        // same session waiting, with something else to say.
        desk.changed(2, Call::Done, Call::Asking, true, || about("b"));
        desk.take();
        desk.changed(2, Call::Asking, Call::Done, true, || about("b"));
        let orders = desk.take().unwrap();
        assert_eq!(orders.post.len(), 1);
        assert_eq!(orders.post[0].body, "Finished, and waiting for you.");
        assert!(orders.withdraw.is_empty() && orders.badge.is_none());
        assert_eq!(desk.unseen(), 1);
    }

    #[test]
    fn a_closed_session_waits_no_more() {
        let mut desk = Desk::default();
        desk.changed(1, Call::Busy, Call::Done, true, || about("a"));
        desk.changed(2, Call::Busy, Call::Done, true, || about("b"));
        desk.take();
        desk.keep(|id| id == 2);
        let orders = desk.take().unwrap();
        assert_eq!(orders.withdraw, [1]);
        assert_eq!(orders.badge, Some(1));
        desk.keep(|id| id == 2);
        assert_eq!(desk.take(), None);
    }

    #[test]
    fn coming_to_the_front_clears_everything() {
        let mut desk = Desk::default();
        // Nothing to clear, nothing said.
        desk.seen();
        assert_eq!(desk.take(), None);
        desk.changed(1, Call::Busy, Call::Done, true, || about("a"));
        desk.take();
        desk.changed(2, Call::Busy, Call::Asking, true, || about("b"));
        desk.seen();
        let orders = desk.take().unwrap();
        // What was not yet put up is not put up; what was is taken away,
        // by name: another copy of the app may have its own up.
        assert!(!orders.clear && orders.post.is_empty());
        assert_eq!(orders.withdraw, [1]);
        assert_eq!(orders.badge, Some(0));
        // Seen before the system heard of any, there is nothing to say.
        desk.changed(5, Call::Busy, Call::Done, true, || about("e"));
        desk.seen();
        assert_eq!(desk.take(), None);
        assert_eq!(desk.unseen(), 0);
        // And once is enough.
        desk.seen();
        assert_eq!(desk.take(), None);
        // In front, a session finishing changes nothing; behind again,
        // the count starts from none.
        desk.changed(1, Call::Busy, Call::Done, false, || about("a"));
        assert_eq!(desk.take(), None);
        desk.changed(3, Call::Busy, Call::Done, true, || about("c"));
        assert_eq!(desk.take().unwrap().badge, Some(1));
    }

    #[test]
    fn nothing_still_to_be_taken_away_is_lost_by_coming_to_the_front() {
        let mut desk = Desk::default();
        desk.changed(1, Call::Busy, Call::Done, true, || about("a"));
        desk.changed(2, Call::Busy, Call::Done, true, || about("b"));
        desk.take();
        // One goes on by itself, and before the system hears of that the
        // user comes back, twice over.
        desk.changed(1, Call::Done, Call::Busy, true, || about("a"));
        desk.seen();
        desk.seen();
        let orders = desk.take().unwrap();
        assert_eq!(orders.withdraw, [1, 2]);
        assert_eq!(orders.badge, Some(0));
        assert_eq!(desk.take(), None);
    }

    #[test]
    fn opening_takes_everything_away_and_closing_takes_its_own() {
        // Opening: nothing is known of what an earlier run left up, so
        // all of it goes, and the count whatever it was.
        let mut desk = Desk::default();
        desk.start_over();
        let orders = desk.take().unwrap();
        assert!(orders.clear && orders.post.is_empty() && orders.withdraw.is_empty());
        assert_eq!(orders.badge, Some(0));
        assert_eq!(desk.take(), None);
        // Closing, with one up and one not yet: the one is taken away by
        // name (another copy of the app keeps its own), the other never
        // put up, and the count goes.
        desk.changed(1, Call::Busy, Call::Done, true, || about("a"));
        desk.take();
        desk.changed(2, Call::Busy, Call::Done, true, || about("b"));
        desk.close();
        let orders = desk.take().unwrap();
        assert!(!orders.clear && orders.post.is_empty());
        assert_eq!(orders.withdraw, [1]);
        assert_eq!(orders.badge, Some(0));
        assert_eq!(desk.unseen(), 0);
        // Closing with nothing up still clears the count.
        desk.close();
        assert_eq!(desk.take().unwrap().badge, Some(0));
    }

    #[test]
    fn the_count_is_said_only_when_it_changes() {
        let mut desk = Desk::default();
        desk.changed(1, Call::Busy, Call::Done, true, || about("a"));
        desk.changed(1, Call::Done, Call::Busy, true, || about("a"));
        // Up to one and back to none before anyone was told: nothing.
        assert_eq!(desk.take(), None);
        desk.changed(1, Call::Busy, Call::Done, true, || about("a"));
        assert_eq!(desk.take().unwrap().badge, Some(1));
        desk.changed(2, Call::Busy, Call::Done, true, || about("b"));
        desk.changed(2, Call::Done, Call::Busy, true, || about("b"));
        assert_eq!(desk.take(), None);
    }

    #[test]
    fn a_notice_that_was_put_up_and_then_replaced_is_still_taken_away() {
        let mut desk = Desk::default();
        desk.changed(1, Call::Busy, Call::Asking, true, || about("a"));
        desk.take();
        // Answered elsewhere, done, and at work again, all before the
        // system hears any more: the question's notice is still up.
        desk.changed(1, Call::Asking, Call::Busy, true, || about("a"));
        desk.changed(1, Call::Busy, Call::Done, true, || about("a"));
        desk.changed(1, Call::Done, Call::Busy, true, || about("a"));
        let orders = desk.take().unwrap();
        assert_eq!(orders.withdraw, [1]);
        assert!(orders.post.is_empty());
        assert_eq!(orders.badge, Some(0));
    }
}
