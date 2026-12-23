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
//! connection, however much ssh would hold in hand. (Of a film, which may
//! come for minutes, less where the connection is slow: see
//! [`super::window`].)
//!
//! A film is fetched the same way, and handed over as it begins to come
//! ([`News::Begins`]), to be played while the rest of it does: what has come
//! is put where whoever plays it reads it (`pictures::film::Source`). (A
//! Markdown file is fetched as a picture is, and is no longer than one that is
//! laid out may be.)

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use super::window::{self, Window};
use crate::{
    pictures::{
        MAX_BYTES, Refusal, Stamp,
        film::{self, Source},
        gaps,
    },
    protocol::{Can, FETCH_BASES_MAX, FETCH_PATH_MAX, Fetch, Frame, Part, Piece},
    reading,
};

/// How long a picture being fetched may go with nothing more of it
/// coming before it is given up.
pub const QUIET_MOST: Duration = Duration::from_secs(20);
/// How long one may take in all, however steadily it comes: a picture of
/// the most bytes there may be, over a slow connection, comes sooner.
pub const WHOLE_MOST: Duration = Duration::from_secs(10 * 60);
/// And a film: the largest there may be comes within that at half a megabit
/// a second, which is slower than any is played.
pub const FILM_MOST: Duration = Duration::from_secs(60 * 60);
/// How many are fetched at once over one connection; any more wait
/// their turn, the latest asked for first (it is the one being looked
/// at).
const AT_ONCE: usize = 2;
/// How many may wait. One more, and the longest waiting is given up.
const WAITING_MOST: usize = 8;
/// How often, at the most, it is told how far a picture has come.
const TOLD_EVERY: Duration = Duration::from_millis(120);

/// What is heard of a picture that was asked for.
#[derive(Debug)]
#[cfg_attr(test, derive(PartialEq, Eq))]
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
        /// What is known of the film it is a picture of, if it is of one.
        film: Option<film::About>,
    },
    /// It is a film, and has begun to come: here is where.
    Begins(Arc<Source>),
    /// All of the film has.
    Whole,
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

    /// A film has begun to come.
    fn begins(&mut self, film: Arc<Source>) {
        if let Some(tell) = &mut self.0 {
            tell(News::Begins(film));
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
    /// Its agent is from before films could be asked of it.
    Still,
    /// Its agent is from before Markdown files could be.
    Seen,
    Ready,
}

impl Line {
    /// The line to an agent that says it can do so much, once it has answered.
    pub fn to(agent: Option<Can>) -> Self {
        match agent {
            None => Line::Down,
            Some(Can {
                pictures: false, ..
            }) => Line::Old,
            Some(Can { joins: false, .. }) => Line::Whole,
            Some(Can { films: false, .. }) => Line::Still,
            Some(Can { texts: false, .. }) => Line::Seen,
            Some(_) => Line::Ready,
        }
    }
}

/// What is said of what is coming, once it begins to.
struct Begun {
    size: u64,
    path: String,
    modified: u64,
    whole: u64,
    film: Option<film::About>,
}

/// One being fetched.
struct Fetching {
    id: u64,
    reply: Reply,
    stop: Arc<AtomicBool>,
    /// Whether it is a film, to be played as it comes; and where that is
    /// put, once it does.
    plays: bool,
    /// Whether it is a Markdown file.
    reads: bool,
    film: Option<Arc<Source>>,
    window: Window,
    begun: Option<Begun>,
    bytes: Vec<u8>,
    /// When it was asked for, when more of it last came, and when it
    /// was last told how far it had come.
    asked: Instant,
    heard: Instant,
    told: Instant,
}

impl Fetching {
    /// The most bytes there may be of it, and how long it may take.
    fn most(&self) -> (u64, Duration) {
        match self.plays {
            true => (film::MAX_BYTES, FILM_MOST),
            false if self.reads => (reading::MAX_BYTES, WHOLE_MOST),
            false => (MAX_BYTES, WHOLE_MOST),
        }
    }

    fn got(&self) -> u64 {
        let film = self.film.as_ref();
        film.map_or(self.bytes.len() as u64, |film| film.got())
    }

    /// How it ended, for whoever asked.
    fn end(mut self, news: News) {
        std::mem::replace(&mut self.reply, Reply(None)).end(news);
    }

    /// Put some of it with what has come. False if there is no room for it.
    fn take(&mut self, bytes: &[u8]) -> bool {
        match &self.film {
            Some(film) => film.push(bytes),
            None => {
                self.bytes.extend_from_slice(bytes);
                true
            }
        }
    }
}

impl Drop for Fetching {
    /// (Whoever plays what there is of it is not left waiting for the rest.)
    fn drop(&mut self) {
        if let Some(film) = &self.film {
            film.end();
        }
    }
}

/// Whether what is asked for is a film, to be played: and not a picture, or
/// the picture that stands for a film.
fn plays(ask: &Ask) -> bool {
    ask.preview == 0 && film::named_as_film(&gaps::plain(&ask.path))
}

/// Whether it is a Markdown file, or the beginning of one.
fn reads(ask: &Ask) -> bool {
    reading::named_as_text(&gaps::plain(&ask.path))
}

/// The pictures being fetched over one link, and those that wait.
#[derive(Default)]
pub struct Fetches {
    next: u64,
    going: Vec<Fetching>,
    waiting: Vec<Ask>,
    /// How long a word takes there and back over the connection, as far as
    /// that is known.
    pub quickest: Option<Duration>,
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
        let film = film::named_as_film(&gaps::plain(&ask.path));
        if film && matches!(line, Line::Whole | Line::Still) {
            ask.reply.end(News::Not(Refusal::OldAgent));
            return None;
        }
        if reads(&ask) && matches!(line, Line::Whole | Line::Still | Line::Seen) {
            ask.reply.end(News::Not(Refusal::OldAgent));
            return None;
        }
        match line {
            Line::Down => ask.reply.end(News::Not(Refusal::Offline)),
            Line::Old => ask.reply.end(News::Not(Refusal::OldAgent)),
            _ if self.going.len() < AT_ONCE => return Some(self.send(ask, now)),
            Line::Whole | Line::Still | Line::Seen | Line::Ready => {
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
        let (plays, reads) = (plays(&ask), reads(&ask));
        self.going.push(Fetching {
            id,
            reply: ask.reply,
            stop: ask.stop,
            plays,
            reads,
            film: None,
            window: Window::new(now),
            begun: None,
            bytes: Vec::new(),
            asked: now,
            heard: now,
            told: now,
        });
        Frame::Fetch(Fetch {
            id,
            cancel: false,
            bases: ask.bases,
            // (Of a film the agent makes a picture whatever its size.)
            most: match (plays, film::named_as_film(&gaps::plain(&ask.path))) {
                (true, _) => film::MAX_BYTES,
                (_, true) => film::MAX_HERE,
                _ if reads => reading::MAX_BYTES,
                _ => MAX_BYTES,
            },
            path: ask.path,
            unless: ask.unless,
            got: None,
            window: plays.then_some(window::START),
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
        let id = gone.id;
        gone.end(News::Not(why));
        Frame::Fetch(Fetch {
            id,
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
        let quickest = self.quickest;
        let one = &mut self.going[at];
        match piece.part {
            Part::Begins { size, .. } if size > one.most().0 => {
                let why = match one.plays {
                    true => Refusal::FilmTooLarge(size),
                    false if one.reads => Refusal::TextTooLarge(size),
                    false => Refusal::TooLarge(size),
                };
                out.push(self.give_up(at, why));
            }
            Part::Begins { .. } if one.begun.is_some() => {
                out.push(self.give_up(at, Refusal::Failed("it was sent twice".to_owned())));
            }
            Part::Begins {
                size,
                path,
                modified,
                whole,
                film,
            } => {
                one.heard = now;
                one.window.begins(now);
                match one.plays {
                    true => {
                        let film = Arc::new(Source::coming(size, modified, path.clone()));
                        one.film = Some(film.clone());
                        one.reply.begins(film);
                    }
                    false => {
                        one.bytes.reserve_exact(size as usize);
                        one.reply.coming(0, size);
                    }
                }
                one.begun = Some(Begun {
                    size,
                    path,
                    modified,
                    whole,
                    film,
                });
            }
            Part::Bytes(bytes) => {
                let size = one.begun.as_ref().map(|begun| begun.size);
                let fits = size.is_some_and(|size| one.got() + bytes.len() as u64 <= size);
                if !fits || !one.take(&bytes) {
                    let why = match fits {
                        true => "there is no memory for it",
                        false => "more came than was said",
                    };
                    out.push(self.give_up(at, Refusal::Failed(why.to_owned())));
                    out.extend(self.next_waiting(now));
                    return out;
                }
                // (Only bytes are something heard of it: a piece
                // with none in it does not keep it from being given
                // up as gone quiet.)
                if !bytes.is_empty() {
                    one.heard = now;
                }
                let got = one.got();
                if now.saturating_duration_since(one.told) >= TOLD_EVERY {
                    one.told = now;
                    one.reply.coming(got, size.unwrap_or(0));
                }
                // The agent is told that so much has arrived: it
                // sends no more than a little past that.
                out.push(Frame::Fetch(Fetch {
                    id: one.id,
                    got: Some(got),
                    window: one.plays.then(|| one.window.came(got, quickest, now)),
                    ..Default::default()
                }));
            }
            Part::Ends => {
                let mut done = self.going.swap_remove(at);
                let got = done.got();
                let news = match done.begun.take().filter(|begun| begun.size == got) {
                    Some(_) if done.plays => News::Whole,
                    Some(begun) => News::Here {
                        path: begun.path,
                        bytes: std::mem::take(&mut done.bytes),
                        modified: begun.modified,
                        whole: begun.whole,
                        film: begun.film,
                    },
                    None => News::Not(Refusal::Failed("not all of it came".to_owned())),
                };
                done.end(news);
            }
            Part::Same => {
                self.going.swap_remove(at).end(News::Same);
            }
            Part::Refused(why) => {
                let why = Refusal::from_code(&why);
                self.going.swap_remove(at).end(News::Not(why));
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
                || now.saturating_duration_since(one.asked) > one.most().1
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
            one.end(News::Not(why.clone()));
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
            film: None,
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
                    film: None,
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

    fn begins_film(size: u64) -> Part {
        Part::Begins {
            size,
            path: "/work/a.mp4".to_owned(),
            modified: 77,
            whole: size,
            film: None,
        }
    }

    #[test]
    fn a_markdown_file_is_held_to_its_own_bound_and_not_asked_of_an_agent_from_before() {
        let now = Instant::now();
        let mut fetches = Fetches::default();
        for path in ["docs/a.md", "~/b.MARKDOWN"] {
            for preview in [0, 900] {
                for line in [Line::Whole, Line::Still, Line::Seen, Line::Old] {
                    let (mut asked, told) = ask(path);
                    asked.preview = preview;
                    assert_eq!(fetches.ask(asked, line, now), None);
                    assert_eq!(heard(&told), [News::Not(Refusal::OldAgent)]);
                }
            }
        }
        // (Pictures and films still are.)
        for path in ["a.png", "a.mp4"] {
            assert!(fetches.ask(ask(path).0, Line::Seen, now).is_some());
        }
        let mut fetches = Fetches::default();
        let (asked, told) = ask("docs/a.md");
        let frame = fetches.ask(asked, Line::Ready, now).unwrap();
        let Frame::Fetch(fetch) = &frame else {
            panic!("{frame:?}");
        };
        let most = reading::MAX_BYTES;
        assert_eq!((fetch.most, fetch.window), (most, None));
        let id = fetch.id;
        let sent = fetches.piece(piece(id, begins(most + 1)), now);
        assert_eq!(cancels(&sent), [id]);
        assert_eq!(heard(&told), [News::Not(Refusal::TextTooLarge(most + 1))]);
    }

    #[test]
    fn a_film_is_handed_over_as_it_begins_and_filled_as_it_comes() {
        let mut fetches = Fetches::default();
        let now = Instant::now();
        let (asked, told) = ask("a.mp4");
        let frame = fetches.ask(asked, Line::Ready, now).unwrap();
        let Frame::Fetch(fetch) = &frame else {
            panic!("{frame:?}");
        };
        assert_eq!((fetch.most, fetch.preview), (film::MAX_BYTES, 0));
        let id = fetch.id;
        assert!(fetches.piece(piece(id, begins_film(5)), now).is_empty());
        let news = heard(&told);
        let [News::Begins(film)] = news.as_slice() else {
            panic!("{news:?}");
        };
        assert_eq!((film.size(), film.got(), film.at()), (5, 0, "/work/a.mp4"));
        // Every piece of it is said to have arrived, as a picture's is.
        for (bytes, all) in [(vec![1, 2, 3], 3), (vec![4, 5], 5)] {
            let sent = fetches.piece(piece(id, Part::Bytes(bytes)), now);
            let said = |frame: &Frame| matches!(frame, Frame::Fetch(f) if f.got == Some(all));
            assert!(sent.len() == 1 && said(&sent[0]), "{sent:?}");
            assert_eq!(film.got(), all);
        }
        fetches.piece(piece(id, Part::Ends), now);
        assert_eq!(heard(&told), [News::Whole]);
        assert_eq!(
            film.read(0, 5, 9),
            crate::pictures::film::Read::Bytes(vec![1, 2, 3, 4, 5])
        );
    }

    #[test]
    fn a_film_is_held_to_its_own_bounds_and_nobody_waits_for_one_given_up() {
        let now = Instant::now();
        let mut fetches = Fetches::default();
        let (asked, told) = ask("a.mp4");
        let id = id_of(&fetches.ask(asked, Line::Ready, now).unwrap());
        let large = film::MAX_BYTES + 1;
        let sent = fetches.piece(piece(id, begins_film(large)), now);
        assert_eq!(cancels(&sent), [id]);
        assert_eq!(heard(&told), [News::Not(Refusal::FilmTooLarge(large))]);
        // However it is given up, whoever plays it knows that there is no
        // more of it to come.
        for how in 0..5 {
            let (asked, told) = ask("a.mp4");
            let stop = asked.stop.clone();
            let id = id_of(&fetches.ask(asked, Line::Ready, now).unwrap());
            fetches.piece(piece(id, begins_film(5)), now);
            let Some(News::Begins(film)) = heard(&told).pop() else {
                panic!("it began");
            };
            fetches.piece(piece(id, Part::Bytes(vec![1, 2])), now);
            assert_eq!(film.read(0, 3, 3), crate::pictures::film::Read::NotYet);
            match how {
                0 => drop(fetches.piece(piece(id, Part::Bytes(vec![0; 4])), now)),
                1 => fetches.lose(&Refusal::Lost),
                2 => drop(fetches.overdue(now + QUIET_MOST + Duration::from_secs(1))),
                3 => {
                    stop.store(true, Ordering::SeqCst);
                    fetches.overdue(now);
                }
                _ => drop(std::mem::take(&mut fetches)),
            }
            assert_eq!(
                film.read(0, 3, 3),
                crate::pictures::film::Read::Gone,
                "{how}"
            );
            assert!(matches!(heard(&told).as_slice(), [News::Not(_)]), "{how}");
        }
        // What had come by then is still there to be shown.
        let (asked, told) = ask("a.mp4");
        let id = id_of(&fetches.ask(asked, Line::Ready, now).unwrap());
        fetches.piece(piece(id, begins_film(5)), now);
        let Some(News::Begins(film)) = heard(&told).pop() else {
            panic!("it began");
        };
        fetches.piece(piece(id, Part::Bytes(vec![1, 2])), now);
        fetches.lose(&Refusal::Lost);
        let there = crate::pictures::film::Read::Bytes(vec![1, 2]);
        assert_eq!((film.got(), film.read(0, 2, 9)), (2, there));
        // One may take longer than a picture, as long as it comes.
        let (asked, told) = ask("a.mp4");
        let id = id_of(&fetches.ask(asked, Line::Ready, now).unwrap());
        fetches.piece(piece(id, begins_film(1_000_000)), now);
        let mut at = now;
        let mut sent = Vec::new();
        while sent.is_empty() {
            at += Duration::from_secs(10);
            fetches.piece(piece(id, Part::Bytes(vec![0])), at);
            sent.extend(fetches.overdue(at));
        }
        assert!(at > now + FILM_MOST && at < now + FILM_MOST * 2);
        assert_eq!(heard(&told).last(), Some(&News::Not(Refusal::NoAnswer)));
    }

    #[test]
    fn what_an_agent_can_be_asked_goes_by_what_it_says_it_can() {
        let says = |pictures, joins, films, texts| {
            Line::to(Some(Can {
                pictures,
                joins,
                films,
                texts,
            }))
        };
        let can = |pictures, joins, films| says(pictures, joins, films, true);
        assert_eq!(Line::to(None), Line::Down);
        assert_eq!(can(true, true, true), Line::Ready);
        assert_eq!(says(true, true, true, false), Line::Seen);
        assert_eq!(says(true, true, false, false), Line::Still);
        assert_eq!(can(true, true, false), Line::Still);
        assert_eq!(can(true, false, false), Line::Whole);
        assert_eq!(can(false, false, false), Line::Old);
        // (No agent says these; nothing is asked of one that does.)
        assert_eq!(can(false, true, true), Line::Old);
        assert_eq!(can(true, false, true), Line::Whole);
    }

    #[test]
    fn the_agent_is_told_how_much_of_a_film_may_be_on_its_way_and_of_a_picture_nothing() {
        let now = Instant::now();
        // A film of which fifty thousand bytes come a second, over a link
        // that takes a hundredth of one there and back; and a picture so.
        for (path, begins) in [("a.mp4", begins_film(1 << 20)), ("a.png", begins(1 << 20))] {
            let mut fetches = Fetches {
                quickest: Some(Duration::from_millis(10)),
                ..Fetches::default()
            };
            let (asked, _told) = ask(path);
            let frame = fetches.ask(asked, Line::Ready, now).unwrap();
            let Frame::Fetch(fetch) = &frame else {
                panic!("{frame:?}");
            };
            let plays = path == "a.mp4";
            assert_eq!(fetch.window, plays.then_some(window::START));
            let id = fetch.id;
            fetches.piece(piece(id, begins), now);
            let mut last = None;
            for n in 1..20 {
                let at = now + Duration::from_millis(60) * n;
                let sent = fetches.piece(piece(id, Part::Bytes(vec![0; 3000])), at);
                let [Frame::Fetch(fetch)] = sent.as_slice() else {
                    panic!("{sent:?}");
                };
                assert_eq!(fetch.got, Some(3000 * u64::from(n)));
                last = fetch.window;
            }
            // (Or less, while it is looked at how long a word takes.)
            assert_eq!(last.is_some(), plays, "{path}");
            assert!(last.is_none_or(|last| last <= window::LEAST), "{last:?}");
        }
    }

    #[test]
    fn an_agent_from_before_films_is_not_asked_for_one_and_that_is_said() {
        let now = Instant::now();
        for line in [Line::Whole, Line::Still] {
            let mut fetches = Fetches::default();
            for preview in [0, 900] {
                let (mut asked, told) = ask("a.mov");
                asked.preview = preview;
                assert!(fetches.ask(asked, line, now).is_none(), "{line:?}");
                assert_eq!(heard(&told), [News::Not(Refusal::OldAgent)]);
            }
            // It is asked for pictures as ever.
            let (asked, _told) = ask("a.png");
            assert!(fetches.ask(asked, line, now).is_some());
        }
    }
}
