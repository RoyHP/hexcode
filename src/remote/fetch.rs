//! Pictures asked of a session's machine, over the connection the
//! session has: what is being fetched, put together piece by piece, and
//! told to whoever asked.
//!
//! What arrives is from another machine, and is held to what was asked:
//! no more bytes than a picture may have, none before it is said how
//! many are coming, and none after that many have come. Whoever asked
//! always hears how it ended, whatever becomes of the connection, the
//! session or this link (see [`Reply`]), and can say that it is no
//! longer wanted ([`Ask::stop`]): the agent is then told to send no more
//! of it.
//!
//! The agent is told of every piece that it arrived (`Fetch::got`), and
//! sends no more than a little past that (`pictures::WINDOW`): so a
//! picture is never far ahead of the session's own output on a slow
//! connection, however much ssh would hold in hand.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use crate::{
    pictures::{MAX_BYTES, Refusal, Stamp, gaps},
    protocol::{FETCH_BASES_MAX, FETCH_PATH_MAX, Fetch, Frame, Part, Piece},
};

/// How long a picture being fetched may go with nothing more of it
/// coming before it is given up.
pub const QUIET_MOST: Duration = Duration::from_secs(20);
/// How long one may take in all, however steadily it comes: a picture of
/// the most bytes there may be, over a slow connection, comes sooner.
pub const WHOLE_MOST: Duration = Duration::from_secs(10 * 60);
/// How many are fetched at once over one connection; any more wait
/// their turn, the latest asked for first (it is the one being looked
/// at).
const AT_ONCE: usize = 2;
/// How many may wait. One more, and the longest waiting is given up.
const WAITING_MOST: usize = 8;
/// How often, at the most, it is told how far a picture has come.
const TOLD_EVERY: Duration = Duration::from_millis(120);

/// What is heard of a picture that was asked for.
#[derive(Debug, PartialEq, Eq)]
pub enum News {
    /// So much of it has come, of so much.
    Coming { got: u64, of: u64 },
    /// All of it: where it is on that machine, its bytes, when it was
    /// last changed there and how long the file is (longer than the
    /// bytes, for a preview: they are a small picture made of it).
    Here {
        path: String,
        bytes: Vec<u8>,
        modified: u64,
        whole: u64,
    },
    /// It is the one held already ([`Ask::unless`]): nothing was sent.
    Same,
    /// It is not coming, and why.
    Not(Refusal),
}

/// Whoever asked for a picture, to be told of it. Told how it ended
/// exactly once: if this is let go with nothing said, that the picture
/// was lost on the way.
pub struct Reply(Option<Box<dyn FnMut(News) + Send>>);

impl Reply {
    pub fn new(tell: impl FnMut(News) + Send + 'static) -> Self {
        Self(Some(Box::new(tell)))
    }

    /// How far it has come.
    fn coming(&mut self, got: u64, of: u64) {
        if let Some(tell) = &mut self.0 {
            tell(News::Coming { got, of });
        }
    }

    /// How it ended. Nothing is said after this.
    pub fn end(mut self, news: News) {
        if let Some(mut tell) = self.0.take() {
            tell(news);
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        if let Some(mut tell) = self.0.take() {
            tell(News::Not(Refusal::Lost));
        }
    }
}

/// A picture to fetch: its path as written in the session's terminal,
/// the folders the session works in there, and whom to tell.
pub struct Ask {
    pub path: String,
    pub bases: Vec<String>,
    /// The size and time of a copy held already: a file that is still
    /// that one is not fetched again.
    pub unless: Option<Stamp>,
    /// Not the file but a small picture made of it there, no more than
    /// so many pixels on its longer side: for a preview. Nothing, for
    /// the file.
    pub preview: u32,
    /// Set by whoever asked when the picture is no longer wanted: the
    /// fetch is given up within a second or so.
    pub stop: Arc<AtomicBool>,
    pub reply: Reply,
}

/// What can be asked of the connection as it is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// There is none, or its agent has not answered yet.
    Down,
    /// Its agent is from before pictures could be asked of it.
    Old,
    /// Its agent is from before it could find the file of a path that has
    /// something missing (see `pictures::gaps`).
    Whole,
    Ready,
}

/// One being fetched.
struct Fetching {
    id: u64,
    reply: Reply,
    stop: Arc<AtomicBool>,
    /// How many bytes are coming, where the file is, when it was last
    /// changed and how long it is, once said.
    begun: Option<(u64, String, u64, u64)>,
    bytes: Vec<u8>,
    /// When it was asked for, when more of it last came, and when it
    /// was last told how far it had come.
    asked: Instant,
    heard: Instant,
    told: Instant,
}

/// The pictures being fetched over one link, and those that wait.
#[derive(Default)]
pub struct Fetches {
    next: u64,
    going: Vec<Fetching>,
    waiting: Vec<Ask>,
}

impl Fetches {
    /// A picture is asked for. Returns what is to be sent to the agent
    /// for it now, if anything.
    pub fn ask(&mut self, mut ask: Ask, line: Line, now: Instant) -> Option<Frame> {
        // (No path is as long as that, and nothing that long is sent;
        // nor are more folders than are looked in.)
        if ask.path.len() > FETCH_PATH_MAX {
            ask.reply.end(News::Not(Refusal::Name));
            return None;
        }
        ask.bases.retain(|base| base.len() <= FETCH_PATH_MAX);
        ask.bases.truncate(FETCH_BASES_MAX);
        // (As it stands the path may be another file's, or none's.)
        if line == Line::Whole && gaps::any(&ask.path) {
            ask.reply.end(News::Not(Refusal::OldAgent));
            return None;
        }
        match line {
            Line::Down => ask.reply.end(News::Not(Refusal::Offline)),
            Line::Old => ask.reply.end(News::Not(Refusal::OldAgent)),
            Line::Whole | Line::Ready if self.going.len() < AT_ONCE => {
                return Some(self.send(ask, now));
            }
            Line::Whole | Line::Ready => {
                self.waiting.push(ask);
                if self.waiting.len() > WAITING_MOST {
                    let longest = self.waiting.remove(0);
                    longest.reply.end(News::Not(Refusal::Busy));
                }
            }
        }
        None
    }

    fn send(&mut self, ask: Ask, now: Instant) -> Frame {
        self.next += 1;
        let id = self.next;
        self.going.push(Fetching {
            id,
            reply: ask.reply,
            stop: ask.stop,
            begun: None,
            bytes: Vec::new(),
            asked: now,
            heard: now,
            told: now,
        });
        Frame::Fetch(Fetch {
            id,
            cancel: false,
            path: ask.path,
            bases: ask.bases,
            most: MAX_BYTES,
            unless: ask.unless,
            got: None,
            preview: ask.preview,
        })
    }

    /// The next of those that wait, if there is room for it now. (One
    /// that is no longer wanted is not asked for at all.)
    fn next_waiting(&mut self, now: Instant) -> Option<Frame> {
        while self.going.len() < AT_ONCE {
            let ask = self.waiting.pop()?;
            if ask.stop.load(Ordering::SeqCst) {
                continue;
            }
            return Some(self.send(ask, now));
        }
        None
    }

    /// Give one up: whoever asked is told why, and the agent is told to
    /// send no more of it.
    fn give_up(&mut self, at: usize, why: Refusal) -> Frame {
        let gone = self.going.swap_remove(at);
        gone.reply.end(News::Not(why));
        Frame::Fetch(Fetch {
            id: gone.id,
            cancel: true,
            ..Default::default()
        })
    }

    /// A piece of one arrived. Returns what is to be sent to the agent
    /// because of it: that it is to stop sending one that went wrong,
    /// and the request for the next that waited.
    pub fn piece(&mut self, piece: Piece, now: Instant) -> Vec<Frame> {
        let mut out = Vec::new();
        // (One given up already, or never asked for: nothing.)
        let Some(at) = self.going.iter().position(|one| one.id == piece.id) else {
            return out;
        };
        let one = &mut self.going[at];
        match piece.part {
            Part::Begins { size, .. } if size > MAX_BYTES => {
                out.push(self.give_up(at, Refusal::TooLarge(size)));
            }
            Part::Begins { .. } if one.begun.is_some() => {
                out.push(self.give_up(at, Refusal::Failed("it was sent twice".to_owned())));
            }
            Part::Begins {
                size,
                path,
                modified,
                whole,
            } => {
                one.heard = now;
                one.begun = Some((size, path, modified, whole));
                one.bytes.reserve_exact(size as usize);
                one.reply.coming(0, size);
            }
            Part::Bytes(bytes) => match &one.begun {
                Some((size, ..)) if one.bytes.len() as u64 + bytes.len() as u64 <= *size => {
                    // (Only bytes are something heard of it: a piece
                    // with none in it does not keep it from being given
                    // up as gone quiet.)
                    if !bytes.is_empty() {
                        one.heard = now;
                    }
                    one.bytes.extend_from_slice(&bytes);
                    if now.saturating_duration_since(one.told) >= TOLD_EVERY {
                        one.told = now;
                        one.reply.coming(one.bytes.len() as u64, *size);
                    }
                    // The agent is told that so much has arrived: it
                    // sends no more than a little past that.
                    out.push(Frame::Fetch(Fetch {
                        id: one.id,
                        got: Some(one.bytes.len() as u64),
                        ..Default::default()
                    }));
                }
                _ => {
                    let why = Refusal::Failed("more came than was said".to_owned());
                    out.push(self.give_up(at, why));
                }
            },
            Part::Ends => {
                let done = self.going.swap_remove(at);
                let news = match done.begun {
                    Some((size, path, modified, whole)) if done.bytes.len() as u64 == size => {
                        News::Here {
                            path,
                            bytes: done.bytes,
                            modified,
                            whole,
                        }
                    }
                    _ => News::Not(Refusal::Failed("not all of it came".to_owned())),
                };
                done.reply.end(news);
            }
            Part::Same => {
                let done = self.going.swap_remove(at);
                done.reply.end(News::Same);
            }
            Part::Refused(why) => {
                let done = self.going.swap_remove(at);
                done.reply.end(News::Not(Refusal::from_code(&why)));
            }
        }
        out.extend(self.next_waiting(now));
        out
    }

    /// Give up those that are no longer wanted, those nothing more has
    /// come of for too long, and those that have taken too long in all.
    /// Returns what is to be sent to the agent: that it is to stop, for
    /// each, and the requests for those that waited.
    pub fn overdue(&mut self, now: Instant) -> Vec<Frame> {
        let mut out = Vec::new();
        let why = |one: &Fetching| {
            if one.stop.load(Ordering::SeqCst) {
                Some(Refusal::Lost)
            } else if now.saturating_duration_since(one.heard) > QUIET_MOST
                || now.saturating_duration_since(one.asked) > WHOLE_MOST
            {
                Some(Refusal::NoAnswer)
            } else {
                None
            }
        };
        while let Some((at, why)) =
            (self.going.iter().enumerate()).find_map(|(at, one)| why(one).map(|why| (at, why)))
        {
            out.push(self.give_up(at, why));
        }
        // (Nor does one wait that is no longer wanted.)
        let (unwanted, waiting): (Vec<Ask>, Vec<Ask>) =
            (self.waiting.drain(..)).partition(|ask| ask.stop.load(Ordering::SeqCst));
        self.waiting = waiting;
        for ask in unwanted {
            ask.reply.end(News::Not(Refusal::Lost));
        }
        while let Some(frame) = self.next_waiting(now) {
            out.push(frame);
        }
        out
    }

    /// Whether any is on its way.
    #[cfg(test)]
    pub fn any(&self) -> bool {
        !self.going.is_empty()
    }

    /// The connection is gone: so is every picture on its way over it,
    /// and none that waited will be asked for.
    pub fn lose(&mut self, why: &Refusal) {
        for one in self.going.drain(..) {
            one.reply.end(News::Not(why.clone()));
        }
        for ask in self.waiting.drain(..) {
            ask.reply.end(News::Not(why.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    type Heard = Arc<Mutex<Vec<News>>>;

    fn ask(path: &str) -> (Ask, Heard) {
        let heard: Heard = Arc::default();
        let to = heard.clone();
        let ask = Ask {
            path: path.to_owned(),
            bases: vec!["/work".to_owned()],
            unless: None,
            preview: 0,
            stop: Arc::default(),
            reply: Reply::new(move |news| to.lock().unwrap().push(news)),
        };
        (ask, heard)
    }

    fn heard(of: &Heard) -> Vec<News> {
        std::mem::take(&mut *of.lock().unwrap())
    }

    fn id_of(frame: &Frame) -> u64 {
        match frame {
            Frame::Fetch(fetch) if !fetch.cancel => fetch.id,
            other => panic!("not a request: {other:?}"),
        }
    }

    fn cancels(frames: &[Frame]) -> Vec<u64> {
        frames
            .iter()
            .filter_map(|frame| match frame {
                Frame::Fetch(fetch) if fetch.cancel => Some(fetch.id),
                _ => None,
            })
            .collect()
    }

    fn piece(id: u64, part: Part) -> Piece {
        Piece { id, part }
    }

    fn begins(size: u64) -> Part {
        Part::Begins {
            size,
            path: "/work/a.png".to_owned(),
            modified: 77,
            whole: size,
        }
    }

    #[test]
    fn a_picture_is_put_together_from_its_pieces_and_told_once() {
        let mut fetches = Fetches::default();
        let now = Instant::now();
        let (asked, told) = ask("a.png");
        let frame = fetches.ask(asked, Line::Ready, now).expect("a request");
        let Frame::Fetch(fetch) = &frame else {
            panic!("{frame:?}");
        };
        assert_eq!((fetch.path.as_str(), fetch.most), ("a.png", MAX_BYTES));
        assert_eq!(fetch.bases, ["/work"]);
        let id = fetch.id;
        assert!(fetches.piece(piece(id, begins(5)), now).is_empty());
        // Of every piece the agent is told that it arrived, and how much
        // has in all.
        let got = |frames: Vec<Frame>| match frames.as_slice() {
            [
                Frame::Fetch(Fetch {
                    id: of,
                    got: Some(got),
                    cancel: false,
                    ..
                }),
            ] if *of == id => *got,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            got(fetches.piece(piece(id, Part::Bytes(vec![1, 2, 3])), now)),
            3
        );
        // (How far it has come is not told whoever asked with every
        // piece.)
        let later = now + TOLD_EVERY;
        assert_eq!(
            got(fetches.piece(piece(id, Part::Bytes(vec![4, 5])), later)),
            5
        );
        assert!(fetches.piece(piece(id, Part::Ends), later).is_empty());
        assert_eq!(
            heard(&told),
            [
                News::Coming { got: 0, of: 5 },
                News::Coming { got: 5, of: 5 },
                News::Here {
                    path: "/work/a.png".to_owned(),
                    bytes: vec![1, 2, 3, 4, 5],
                    modified: 77,
                    whole: 5,
                }
            ]
        );
        // Nothing more is heard of it, whatever comes under its number.
        assert!(
            fetches
                .piece(piece(id, Part::Bytes(vec![9])), later)
                .is_empty()
        );
        assert!(fetches.piece(piece(id, Part::Ends), later).is_empty());
        fetches.lose(&Refusal::Lost);
        assert!(heard(&told).is_empty());
    }

    #[test]
    fn nothing_is_asked_that_is_longer_than_a_path_can_be() {
        let mut fetches = Fetches::default();
        let now = Instant::now();
        let (mut asked, told) = ask("a.png");
        asked.path = format!("{}.png", "a".repeat(FETCH_PATH_MAX));
        assert!(fetches.ask(asked, Line::Ready, now).is_none());
        assert_eq!(heard(&told), [News::Not(Refusal::Name)]);
        let (mut asked, _told) = ask("a.png");
        asked.bases = (0..20).map(|n| format!("/work/{n}")).collect();
        asked.bases.insert(1, "b".repeat(FETCH_PATH_MAX + 1));
        let Some(Frame::Fetch(fetch)) = fetches.ask(asked, Line::Ready, now) else {
            panic!("a request");
        };
        assert_eq!(fetch.bases.len(), FETCH_BASES_MAX);
        assert_eq!(fetch.bases[1], "/work/1");
    }

    #[test]
    fn what_the_agent_refuses_is_said_as_it_said_it() {
        let mut fetches = Fetches::default();
        let now = Instant::now();
        let (asked, told) = ask("a.png");
        let id = id_of(&fetches.ask(asked, Line::Ready, now).unwrap());
        let refused = Part::Refused("too-large:31457280".to_owned());
        assert!(fetches.piece(piece(id, refused), now).is_empty());
        assert_eq!(heard(&told), [News::Not(Refusal::TooLarge(31_457_280))]);
    }

    #[test]
    fn a_connection_that_is_down_or_an_agent_from_before_is_said_at_once() {
        let mut fetches = Fetches::default();
        let now = Instant::now();
        let (asked, told) = ask("a.png");
        assert!(fetches.ask(asked, Line::Down, now).is_none());
        assert_eq!(heard(&told), [News::Not(Refusal::Offline)]);
        let (asked, told) = ask("a.png");
        assert!(fetches.ask(asked, Line::Old, now).is_none());
        assert_eq!(heard(&told), [News::Not(Refusal::OldAgent)]);
        // Nothing is left waiting for either.
        assert!(fetches.overdue(now + QUIET_MOST * 2).is_empty());
    }

    #[test]
    fn an_agent_that_cannot_find_a_path_cut_off_is_not_asked_for_one() {
        let cut = |covered| gaps::joined(&["shots/a".to_owned(), "b.png".to_owned()], covered, "");
        let mut fetches = Fetches::default();
        let now = Instant::now();
        let mut asked_as = |path: &str, line: Line| {
            let (mut asked, told) = ask("a.png");
            asked.path = path.to_owned();
            match fetches.ask(asked, line, now) {
                Some(Frame::Fetch(fetch)) => {
                    let ends = Part::Ends;
                    let _ = fetches.piece(piece(fetch.id, ends), now);
                    Ok(fetch.path)
                }
                _ => Err(heard(&told)),
            }
        };
        assert_eq!(asked_as(&cut(true), Line::Ready), Ok(cut(true)));
        for covered in [true, false] {
            let old = Err(vec![News::Not(Refusal::OldAgent)]);
            assert_eq!(asked_as(&cut(covered), Line::Whole), old);
        }
        let whole = "shots/ab.png";
        assert_eq!(asked_as(whole, Line::Whole), Ok(whole.into()));
    }

    #[test]
    fn what_another_machine_sends_is_held_to_what_was_asked_and_said() {
        let now = Instant::now();
        // Each of these is given up, and the agent told to stop.
        let said_more = || Refusal::Failed("more came than was said".to_owned());
        let wrong: Vec<(Vec<Part>, Refusal)> = vec![
            // Larger than any picture is.
            (
                vec![begins(MAX_BYTES + 1)],
                Refusal::TooLarge(MAX_BYTES + 1),
            ),
            // Bytes before it is said how many.
            (vec![Part::Bytes(vec![1])], said_more()),
            // More bytes than were said.
            (vec![begins(2), Part::Bytes(vec![1, 2, 3])], said_more()),
            (
                vec![begins(2), Part::Bytes(vec![1, 2]), Part::Bytes(vec![3])],
                said_more(),
            ),
            (
                vec![begins(2), begins(3)],
                Refusal::Failed("it was sent twice".to_owned()),
            ),
        ];
        for (parts, why) in wrong {
            let mut fetches = Fetches::default();
            let (asked, told) = ask("a.png");
            let id = id_of(&fetches.ask(asked, Line::Ready, now).unwrap());
            let mut sent = Vec::new();
            for part in &parts {
                sent.extend(fetches.piece(piece(id, part.clone()), now));
            }
            assert_eq!(cancels(&sent), [id], "{parts:?}");
            let said = heard(&told);
            assert_eq!(said.last(), Some(&News::Not(why)), "{parts:?}");
        }
        // Fewer bytes than were said, and then its end: not a picture.
        let mut fetches = Fetches::default();
        let (asked, told) = ask("a.png");
        let id = id_of(&fetches.ask(asked, Line::Ready, now).unwrap());
        fetches.piece(piece(id, begins(4)), now);
        fetches.piece(piece(id, Part::Bytes(vec![1])), now);
        fetches.piece(piece(id, Part::Ends), now);
        assert_eq!(
            heard(&told).last(),
            Some(&News::Not(Refusal::Failed("not all of it came".to_owned())))
        );
    }

    #[test]
    fn a_picture_nothing_is_heard_of_is_given_up_and_one_still_coming_is_not() {
        let mut fetches = Fetches::default();
        let now = Instant::now();
        let (quiet, quiet_told) = ask("quiet.png");
        let (busy, busy_told) = ask("busy.png");
        let quiet_id = id_of(&fetches.ask(quiet, Line::Ready, now).unwrap());
        let busy_id = id_of(&fetches.ask(busy, Line::Ready, now).unwrap());
        fetches.piece(piece(busy_id, begins(100)), now);
        assert!(fetches.overdue(now + QUIET_MOST).is_empty());
        // Something of one comes; nothing of the other.
        let later = now + QUIET_MOST;
        fetches.piece(piece(busy_id, Part::Bytes(vec![0; 10])), later);
        let sent = fetches.overdue(later + Duration::from_secs(1));
        assert_eq!(cancels(&sent), [quiet_id]);
        assert_eq!(heard(&quiet_told), [News::Not(Refusal::NoAnswer)]);
        assert!(
            !heard(&busy_told)
                .iter()
                .any(|news| matches!(news, News::Not(_)))
        );
        // And then nothing of that one either.
        let sent = fetches.overdue(later + QUIET_MOST + Duration::from_secs(1));
        assert_eq!(cancels(&sent), [busy_id]);
        assert_eq!(heard(&busy_told), [News::Not(Refusal::NoAnswer)]);
    }

    #[test]
    fn no_more_are_fetched_at_once_than_may_be_and_the_latest_asked_goes_first() {
        let mut fetches = Fetches::default();
        let now = Instant::now();
        let mut told = Vec::new();
        let mut sent = Vec::new();
        for n in 0..AT_ONCE + 3 {
            let (asked, heard) = ask(&format!("{n}.png"));
            told.push(heard);
            sent.extend(fetches.ask(asked, Line::Ready, now));
        }
        assert_eq!(sent.len(), AT_ONCE);
        let first = id_of(&sent[0]);
        // One ends: the latest of those that wait is asked for.
        let next = fetches.piece(piece(first, Part::Refused("missing".to_owned())), now);
        let [Frame::Fetch(fetch)] = next.as_slice() else {
            panic!("{next:?}");
        };
        assert_eq!(fetch.path, format!("{}.png", AT_ONCE + 2));
        // The connection goes: every one of them hears of it, once.
        fetches.lose(&Refusal::Lost);
        let ends: Vec<usize> = told
            .iter()
            .map(|heard| {
                (heard.lock().unwrap().iter())
                    .filter(|news| matches!(news, News::Not(_)))
                    .count()
            })
            .collect();
        assert_eq!(ends, vec![1; AT_ONCE + 3]);
        // Too many waiting: the longest waiting is given up.
        let mut fetches = Fetches::default();
        let mut told = Vec::new();
        for n in 0..AT_ONCE + WAITING_MOST + 1 {
            let (asked, heard) = ask(&format!("{n}.png"));
            told.push(heard);
            fetches.ask(asked, Line::Ready, now);
        }
        assert_eq!(heard(&told[AT_ONCE]), [News::Not(Refusal::Busy)]);
        assert!(heard(&told[AT_ONCE + 1]).is_empty());
    }

    #[test]
    fn a_picture_no_longer_wanted_is_given_up_and_the_agent_told_to_stop() {
        let mut fetches = Fetches::default();
        let now = Instant::now();
        let (first, first_told) = ask("first.png");
        let (second, _second_told) = ask("second.png");
        let (third, third_told) = ask("third.png");
        let (fourth, fourth_told) = ask("fourth.png");
        let (stop_first, stop_third) = (first.stop.clone(), third.stop.clone());
        let first_id = id_of(&fetches.ask(first, Line::Ready, now).unwrap());
        fetches.ask(second, Line::Ready, now);
        // (Two wait their turn.)
        assert!(fetches.ask(third, Line::Ready, now).is_none());
        assert!(fetches.ask(fourth, Line::Ready, now).is_none());
        assert!(fetches.overdue(now).is_empty());
        stop_first.store(true, Ordering::SeqCst);
        stop_third.store(true, Ordering::SeqCst);
        let sent = fetches.overdue(now);
        // The one on its way is stopped; of those that waited, the one
        // still wanted is asked for and the other never is.
        assert_eq!(cancels(&sent), [first_id]);
        let asked: Vec<&str> = sent
            .iter()
            .filter_map(|frame| match frame {
                Frame::Fetch(fetch) if !fetch.cancel => Some(fetch.path.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(asked, ["fourth.png"]);
        assert_eq!(heard(&first_told), [News::Not(Refusal::Lost)]);
        assert_eq!(heard(&third_told), [News::Not(Refusal::Lost)]);
        assert!(heard(&fourth_told).is_empty());
        assert!(fetches.any());
    }

    #[test]
    fn a_copy_held_already_is_said_to_be_the_same_and_nothing_comes() {
        let mut fetches = Fetches::default();
        let now = Instant::now();
        let (mut asked, told) = ask("a.png");
        asked.unless = Some((5, 77));
        let frame = fetches.ask(asked, Line::Ready, now).unwrap();
        let Frame::Fetch(fetch) = &frame else {
            panic!("{frame:?}");
        };
        assert_eq!(fetch.unless, Some((5, 77)));
        assert!(fetches.piece(piece(fetch.id, Part::Same), now).is_empty());
        assert_eq!(heard(&told), [News::Same]);
        assert!(!fetches.any());
    }

    #[test]
    fn pieces_with_nothing_in_them_do_not_keep_a_picture_from_being_given_up() {
        let mut fetches = Fetches::default();
        let now = Instant::now();
        let (asked, told) = ask("a.png");
        let id = id_of(&fetches.ask(asked, Line::Ready, now).unwrap());
        fetches.piece(piece(id, begins(100)), now);
        // An empty piece every few seconds, for ever.
        let mut at = now;
        let mut sent = Vec::new();
        for _ in 0..10 {
            at += Duration::from_secs(5);
            fetches.piece(piece(id, Part::Bytes(Vec::new())), at);
            sent.extend(fetches.overdue(at));
        }
        assert_eq!(cancels(&sent), [id]);
        assert_eq!(heard(&told).last(), Some(&News::Not(Refusal::NoAnswer)));
        // And one that comes steadily, a byte at a time, is given up
        // once it has taken too long in all.
        let (asked, told) = ask("slow.png");
        let id = id_of(&fetches.ask(asked, Line::Ready, now).unwrap());
        fetches.piece(piece(id, begins(1_000_000)), now);
        let mut at = now;
        let mut sent = Vec::new();
        while at < now + WHOLE_MOST + Duration::from_secs(30) && sent.is_empty() {
            at += Duration::from_secs(10);
            fetches.piece(piece(id, Part::Bytes(vec![0])), at);
            sent.extend(fetches.overdue(at));
        }
        assert_eq!(cancels(&sent), [id]);
        assert!(at > now + WHOLE_MOST);
        assert_eq!(heard(&told).last(), Some(&News::Not(Refusal::NoAnswer)));
    }

    #[test]
    fn whoever_asked_hears_of_a_picture_that_was_dropped_on_the_way() {
        let (asked, told) = ask("a.png");
        drop(asked);
        assert_eq!(heard(&told), [News::Not(Refusal::Lost)]);
        let mut fetches = Fetches::default();
        let (asked, told) = ask("a.png");
        fetches.ask(asked, Line::Ready, Instant::now());
        drop(fetches);
        assert_eq!(heard(&told), [News::Not(Refusal::Lost)]);
    }
}
