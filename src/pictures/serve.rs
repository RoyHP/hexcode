//! The agent's side of a picture asked for from another machine: the
//! file is found, checked, and sent in pieces, no faster than the app
//! says they arrive.
//!
//! What is asked comes from the app, on the word of text in a terminal
//! that the user clicked or pointed at. Nothing is read but a regular
//! file that is named as a picture, is no larger than is sent, and
//! begins as a picture does (see [`super::open_checked`]); and nothing
//! is ever done with it but sending its bytes, or, for a preview, a
//! small picture made of them, in a process apart (see [`super::apart`]):
//! no file ends the connection it is asked for over.
//!
//! A film is sent as a picture is, and played there as it comes; and for a
//! preview it is a still picture of its beginning that is sent (see
//! [`super::film`]). A Markdown file is sent as it is, and its beginning for a
//! preview (see [`crate::reading`]).

use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use crate::{
    links,
    protocol::{Fetch, Frame, Part, Piece},
    reading,
};

use super::{
    MAX_BYTES, PIECE, Refusal, WINDOW, apart,
    film::{self, Source},
    gaps, open_checked,
};

/// The most pictures read at once for one connection. More are refused:
/// the app asks for two at a time at the most.
const AT_ONCE: usize = 4;
/// How long a picture waits to hear that more of it has arrived before
/// it is given up: the app says so with every piece it takes, and one
/// that says nothing for this long is not taking any.
const PATIENCE: Duration = Duration::from_secs(30);
/// The least a picture is sent at a time, where its connection is slow.
const PIECE_LEAST: usize = 2 * 1024;
/// How many refusals may wait to be said to the app. One more is not
/// said at all, and the app gives that picture up by itself.
const REFUSALS: usize = 8;

/// How one picture's sending is going. Whoever hears from the app tells it;
/// the thread that sends waits on it.
#[derive(Default)]
pub struct Flow {
    state: Mutex<Going>,
    told: Condvar,
}

/// How much of it the app has said arrived, how much may be on its way, and
/// whether it is still wanted.
#[derive(Clone, Copy)]
struct Going {
    got: u64,
    window: u64,
    stopped: bool,
}

impl Default for Going {
    fn default() -> Self {
        Self {
            got: 0,
            window: WINDOW,
            stopped: false,
        }
    }
}

/// How large a piece is sent where so much may be on its way: as large as any
/// where that is all there ever is, and an eighth of it where the
/// connection is slow. Word of one goes back only when all of that has come,
/// and until then nothing takes its place.
pub(crate) fn piece_for(window: u64) -> usize {
    if window >= WINDOW {
        return PIECE;
    }
    ((window / 8) as usize).clamp(PIECE_LEAST, PIECE)
}

impl Flow {
    /// The app says so many bytes have arrived, in all.
    pub fn got(&self, bytes: u64) {
        if let Ok(mut state) = self.state.lock() {
            state.got = state.got.max(bytes);
        }
        self.told.notify_all();
    }

    /// The app says that so much may be on its way: never more than there may
    /// be of any.
    pub fn window(&self, bytes: u64) {
        if let Ok(mut state) = self.state.lock() {
            state.window = bytes.min(WINDOW);
        }
        self.told.notify_all();
    }

    fn piece(&self) -> usize {
        piece_for(self.state.lock().map_or(WINDOW, |state| state.window))
    }

    /// No more of it is wanted.
    pub fn stop(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.stopped = true;
        }
        self.told.notify_all();
    }

    /// Wait until `next` more bytes may be sent after the `sent` there
    /// have been: until no more than the window would be on their way with
    /// them, or nothing else is. False if the picture is no longer wanted, or nothing
    /// is heard of it for `patience`.
    fn room(&self, sent: u64, next: u64, patience: Duration) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        let mut heard = Instant::now();
        loop {
            let Going {
                got,
                window,
                stopped,
            } = *state;
            if stopped {
                return false;
            }
            if (sent + next).saturating_sub(got) <= window || sent <= got {
                return true;
            }
            let left = patience.saturating_sub(heard.elapsed());
            if left.is_zero() {
                return false;
            }
            let Ok((woken, _)) = self.told.wait_timeout(state, left) else {
                return false;
            };
            state = woken;
            if state.got != got {
                heard = Instant::now();
            }
        }
    }

    fn stopped(&self) -> bool {
        self.state.lock().map_or(true, |state| state.stopped)
    }
}

/// Answer one request: the picture in pieces, or why not. `send` hands a
/// frame to the connection and says whether it went; `flow` is told how
/// much the app has taken and whether it still wants the rest. `home`
/// is the home folder here, for a path written from it.
pub fn serve(fetch: &Fetch, home: Option<&Path>, flow: &Flow, send: impl FnMut(Frame) -> bool) {
    serve_within(fetch, home, flow, PATIENCE, send);
}

fn serve_within(
    fetch: &Fetch,
    home: Option<&Path>,
    flow: &Flow,
    patience: Duration,
    mut send: impl FnMut(Frame) -> bool,
) {
    let id = fetch.id;
    let mut say = |part: Part| send(Frame::Picture(Piece { id, part }));
    // The folders the session works in: named in full, or from the home
    // folder (a session is started in `~/…` as often as not). Any other
    // is left out: a path is never looked for from wherever this happens
    // to be running.
    let bases: Vec<PathBuf> = fetch
        .bases
        .iter()
        .filter_map(|base| match (base.strip_prefix('~'), home) {
            (Some(""), Some(home)) => Some(home.to_owned()),
            (Some(rest), Some(home)) => rest.strip_prefix('/').map(|rest| home.join(rest)),
            (Some(_), None) => None,
            (None, _) => Some(PathBuf::from(base)),
        })
        .filter(|base| base.is_absolute())
        .collect();
    let candidates = if fetch.path.is_empty() || fetch.path.contains('\0') {
        Vec::new()
    } else if gaps::any(&fetch.path) {
        // (Not all of it was on the app's screen.)
        match gaps::find(&fetch.path, home, &bases, &|| !flow.stopped()) {
            Ok(path) => vec![path],
            Err(why) => {
                say(Part::Refused(why.code()));
                return;
            }
        }
    } else {
        links::path_candidates(&fetch.path, home, &bases)
    };
    // (A preview is a look nobody clicked for: see `open_checked`.)
    let lightly = fetch.preview > 0;
    // (A picture that stands for a film is made of what is read of it here,
    // a little of it. The film itself is all in the app's memory.)
    let named = gaps::plain(&fetch.path);
    let is_film = film::named_as_film(&named);
    let most = match (is_film, lightly) {
        (false, _) => MAX_BYTES,
        (true, true) => film::MAX_HERE,
        (true, false) => film::MAX_BYTES,
    };
    let opened = match open_checked(&named, &candidates, fetch.most.min(most), lightly) {
        Ok(opened) => opened,
        Err(why) => {
            say(Part::Refused(why.code()));
            return;
        }
    };
    let (whole, modified) = (opened.size, opened.modified);
    // The one the app holds already: nothing of it is sent again.
    if super::same_as(fetch.unless, whole, modified) {
        say(Part::Same);
        return;
    }
    let path = opened.path.to_string_lossy().into_owned();
    let mut about = None;
    // Its first bytes were read to see what it is; the rest follows
    // them, and no more than it was found to hold.
    let mut rest: Box<dyn Read>;
    // (Whether it is still the file it was, while it is sent as it is.)
    let mut same = None;
    let mut size = whole;
    if is_film && lightly {
        let film = Source::here(opened.file, whole, modified, path.clone());
        let still = match film::still(&film, fetch.preview, &|| !flow.stopped()) {
            Ok(still) => still,
            Err(_) if flow.stopped() => return,
            Err(why) => {
                say(Part::Refused(why.code()));
                return;
            }
        };
        size = still.file.len() as u64;
        about = Some(still.about);
        rest = Box::new(std::io::Cursor::new(still.file));
    } else {
        let head = std::io::Cursor::new(opened.head);
        same = film::Same::of(&opened.file, whole).ok();
        rest = Box::new(head.chain(opened.file).take(whole));
    }
    let is_text = reading::named_as_text(&named);
    if lightly && is_text {
        size = whole.min(reading::PREVIEW_BYTES);
        rest = Box::new(rest.take(size));
    }
    if lightly && !is_film && !is_text {
        // For a preview the file is read here and a small picture made
        // of it, which is what crosses: a few tens of kilobytes for a
        // picture of any size. (A file no larger than what would be
        // made of it goes as it is.)
        let mut file = Vec::with_capacity(whole as usize);
        let read = rest.read_to_end(&mut file);
        if read.is_err() || file.len() as u64 != whole {
            let why = Refusal::Failed("it changed while it was read".to_owned());
            say(Part::Refused(why.code()));
            return;
        }
        // (In a process apart, which is ended as soon as the picture is
        // not wanted any more: that too comes back as none.)
        let small = match apart::preview(&file, fetch.preview, &|| !flow.stopped()) {
            Ok(small) => small.unwrap_or(file),
            Err(_) if flow.stopped() => return,
            Err(why) => {
                say(Part::Refused(why.code()));
                return;
            }
        };
        size = small.len() as u64;
        rest = Box::new(std::io::Cursor::new(small));
    }
    let begins = Part::Begins {
        size,
        path,
        modified,
        whole,
        film: about,
    };
    if !say(begins) {
        return;
    }
    let mut sent = 0u64;
    loop {
        let mut piece = vec![0u8; flow.piece()];
        let mut filled = 0;
        while filled < piece.len() {
            match rest.read(&mut piece[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => {
                    say(Part::Refused(Refusal::Failed(e.to_string()).code()));
                    return;
                }
            }
        }
        // (Looked at after it was read, and before any of that is sent: what is
        // sent is all of one file, however long the other is.)
        if same.as_ref().is_some_and(|same| !same.is()) {
            let why = Refusal::Failed("it changed while it was read".to_owned());
            say(Part::Refused(why.code()));
            return;
        }
        if filled == 0 {
            break;
        }
        piece.truncate(filled);
        // No further ahead of what the app has taken than the window:
        // what a slow connection holds of a picture is then never much,
        // and one that is no longer wanted stops at once.
        if !flow.room(sent, filled as u64, patience) {
            if !flow.stopped() {
                let why = Refusal::Failed("nothing was heard of what was sent".to_owned());
                say(Part::Refused(why.code()));
            }
            return;
        }
        sent += filled as u64;
        if !say(Part::Bytes(piece)) {
            return;
        }
    }
    if sent == size {
        say(Part::Ends);
    } else {
        let why = Refusal::Failed("it changed while it was read".to_owned());
        say(Part::Refused(why.code()));
    }
}

/// How a frame is handed to the connection: whether it went.
pub type Out = Arc<dyn Fn(Frame) -> bool + Send + Sync>;

/// Those being read: each by its number, with how its sending goes.
type Reading = Vec<(u64, Arc<Flow>)>;

/// The place one picture has among those being read, given back when this
/// is let go: also when reading or decoding it panicked, and the thread
/// ends there. The app is then told that it is not coming.
struct Place {
    id: u64,
    flow: Arc<Flow>,
    reading: Arc<Mutex<Reading>>,
    refusals: mpsc::SyncSender<Frame>,
}

impl Drop for Place {
    fn drop(&mut self) {
        // (Nothing panics while it holds this lock; if something had,
        // what it holds would still be the list there is.)
        let mut reading = match self.reading.lock() {
            Ok(reading) => reading,
            Err(poisoned) => poisoned.into_inner(),
        };
        reading.retain(|(_, other)| !Arc::ptr_eq(other, &self.flow));
        drop(reading);
        if thread::panicking() {
            let _ = self.refusals.try_send(refusal(self.id, &Refusal::Broken));
        }
    }
}

/// That a picture is not coming, and why, as it is said to the app.
fn refusal(id: u64, why: &Refusal) -> Frame {
    Frame::Picture(Piece {
        id,
        part: Part::Refused(why.code()),
    })
}

/// The pictures being read for one connection: each in a thread of its
/// own, so that neither the session's output nor what the app types
/// waits for a file to be read.
pub struct Server {
    home: Option<PathBuf>,
    send: Out,
    reading: Arc<Mutex<Reading>>,
    /// Refusals to be said by a thread of their own (see `refuse`).
    refusals: mpsc::SyncSender<Frame>,
}

impl Server {
    pub fn new(home: Option<PathBuf>, send: Out) -> Self {
        // (What decodes a picture for a preview is this program, whose
        // file may be gone or another by the time one is asked for.)
        apart::prepare();
        // One thread says every refusal that is not said by a picture's
        // own: whoever asks is the thread that passes on what the app
        // types, which is never kept waiting for its turn to write to
        // the app. (With no thread for it, they are not said, and the
        // app gives those pictures up by itself.)
        let (refusals, waiting) = mpsc::sync_channel::<Frame>(REFUSALS);
        let say = send.clone();
        let work = move || {
            for frame in waiting {
                if !say(frame) {
                    break;
                }
            }
        };
        let _ = thread::Builder::new().name("refusals".into()).spawn(work);
        Self {
            home,
            send,
            reading: Arc::default(),
            refusals,
        }
    }

    /// Say that a picture is not coming. Never waited on: with too many
    /// waiting to be said, it is not said.
    fn refuse(&self, id: u64, why: &Refusal) {
        let _ = self.refusals.try_send(refusal(id, why));
    }

    /// The app asked for a picture, or for no more of one, or said how
    /// much of one has arrived.
    pub fn ask(&self, fetch: Fetch) {
        let Ok(mut reading) = self.reading.lock() else {
            return;
        };
        if fetch.cancel || fetch.got.is_some() {
            for (id, flow) in reading.iter() {
                if *id != fetch.id {
                    continue;
                }
                match fetch.got {
                    Some(got) if !fetch.cancel => {
                        if let Some(window) = fetch.window {
                            flow.window(window);
                        }
                        flow.got(got);
                    }
                    _ => flow.stop(),
                }
            }
            return;
        }
        let id = fetch.id;
        if reading.len() >= AT_ONCE {
            drop(reading);
            self.refuse(id, &Refusal::Busy);
            return;
        }
        let flow = Arc::new(Flow::default());
        if let Some(window) = fetch.window {
            flow.window(window);
        }
        reading.push((id, flow.clone()));
        drop(reading);
        let (home, send) = (self.home.clone(), self.send.clone());
        let place = Place {
            id,
            flow,
            reading: self.reading.clone(),
            refusals: self.refusals.clone(),
        };
        let work = move || serve(&fetch, home.as_deref(), &place.flow, |frame| send(frame));
        if thread::Builder::new()
            .name("picture".into())
            .spawn(work)
            .is_err()
        {
            // (Its place was given back as the work was let go unrun.)
            self.refuse(id, &Refusal::Failed("no thread to read it in".to_owned()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn scratch(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hexcode-serve-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        dir
    }

    /// Something that begins as a PNG and is `len` bytes long.
    fn picture(len: usize) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend((bytes.len()..len).map(|n| (n % 251) as u8));
        bytes
    }

    fn ask(path: &str, bases: &[&Path]) -> Fetch {
        Fetch {
            id: 7,
            cancel: false,
            path: path.to_owned(),
            bases: bases
                .iter()
                .map(|base| base.to_str().unwrap().to_owned())
                .collect(),
            most: MAX_BYTES,
            unless: None,
            got: None,
            window: None,
            preview: 0,
        }
    }

    #[test]
    fn a_path_that_was_cut_off_on_the_apps_screen_is_answered_with_its_file() {
        let dir = std::env::temp_dir().join(format!("hexcode-cut-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("shots")).unwrap();
        let png = include_bytes!("samples/sample.png");
        let file = dir.join("shots/tag-under-the-window.png");
        std::fs::write(&file, png).unwrap();
        let cut = |rows: [&str; 2]| gaps::joined(&rows.map(str::to_owned), true, "");
        let path = cut(["shots/tag-under", "the-window.png"]);
        for (path, bases, home) in [
            (path.clone(), &[dir.as_path()][..], None),
            (format!("~/{path}"), &[], Some(dir.as_path())),
        ] {
            let parts = answer(&ask(&path, bases), home);
            let Some(Part::Begins { path, .. }) = parts.first() else {
                panic!("{parts:?}");
            };
            assert_eq!(Path::new(path), file);
            assert_eq!(parts.last(), Some(&Part::Ends));
        }
        // Two it may be are neither.
        std::fs::write(dir.join("shots/tag-under_the-window.png"), png).unwrap();
        assert_eq!(
            answer(&ask(&path, &[&dir]), None),
            [Part::Refused(Refusal::Unsure.code())]
        );
        let gone = cut(["shots/tag-over", "the-window.png"]);
        assert_eq!(
            answer(&ask(&gone, &[&dir]), None),
            [Part::Refused(Refusal::Missing.code())]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Everything said in answer to a request, by an app that says of
    /// every piece that it arrived.
    fn answer(fetch: &Fetch, home: Option<&Path>) -> Vec<Part> {
        let mut parts = Vec::new();
        let flow = Flow::default();
        let mut got = 0u64;
        serve(fetch, home, &flow, |frame| {
            let Frame::Picture(piece) = frame else {
                panic!("not a piece of a picture");
            };
            assert_eq!(piece.id, fetch.id);
            if let Part::Bytes(bytes) = &piece.part {
                got += bytes.len() as u64;
                flow.got(got);
            }
            parts.push(piece.part);
            true
        });
        parts
    }

    /// The picture an answer holds, put together: its bytes and where it
    /// was found. Panics if the answer is not one whole picture.
    fn whole(parts: &[Part]) -> (Vec<u8>, String) {
        let Some(Part::Begins {
            size, path, whole, ..
        }) = parts.first()
        else {
            panic!("an answer begins by saying what follows: {parts:?}");
        };
        assert_eq!(parts.last(), Some(&Part::Ends));
        let mut bytes = Vec::new();
        for part in &parts[1..parts.len() - 1] {
            let Part::Bytes(piece) = part else {
                panic!("only bytes between the beginning and the end");
            };
            assert!(!piece.is_empty() && piece.len() <= PIECE);
            bytes.extend_from_slice(piece);
        }
        assert_eq!(bytes.len() as u64, *size);
        assert_eq!(size, whole);
        (bytes, path.clone())
    }

    #[test]
    fn a_picture_is_sent_in_pieces_no_frame_of_which_an_older_build_would_choke_on() {
        let dir = scratch("pieces");
        let bytes = picture(3 * PIECE + 1234);
        std::fs::write(dir.join("large.png"), &bytes).unwrap();
        std::fs::write(dir.join("small.png"), picture(40)).unwrap();
        std::fs::write(dir.join("exact.png"), picture(2 * PIECE)).unwrap();
        let parts = answer(&ask("large.png", &[&dir]), None);
        let (got, path) = whole(&parts);
        assert_eq!(got, bytes);
        assert_eq!(Path::new(&path), dir.join("large.png"));
        // Four pieces: three full ones and what is left.
        assert_eq!(parts.len(), 2 + 4);
        assert!(PIECE as u64 <= WINDOW);
        // Every frame of it is small enough that a build which does not
        // know the kind skips it (64 KiB, see `Frame::Unknown`).
        for part in parts {
            let mut wire = Vec::new();
            Frame::Picture(Piece { id: 7, part })
                .write(&mut wire)
                .unwrap();
            assert!(wire.len() - 5 <= 64 * 1024);
        }
        assert_eq!(whole(&answer(&ask("small.png", &[&dir]), None)).0.len(), 40);
        let exact = answer(&ask("exact.png", &[&dir]), None);
        assert_eq!((whole(&exact).0.len(), exact.len()), (2 * PIECE, 2 + 2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_path_is_looked_for_where_the_session_works_and_from_the_home_folder() {
        let dir = scratch("where");
        let (home, work, other) = (dir.join("home"), dir.join("work"), dir.join("other"));
        for folder in [&home, &work, &other] {
            std::fs::create_dir_all(folder.join("shots")).unwrap();
        }
        std::fs::write(home.join("shots/h.png"), picture(100)).unwrap();
        std::fs::write(work.join("shots/w.png"), picture(200)).unwrap();
        std::fs::write(other.join("shots/o.png"), picture(300)).unwrap();
        let found = |path: &str, bases: &[&Path]| {
            let parts = answer(&ask(path, bases), Some(&home));
            match parts.first() {
                Some(Part::Begins { size, .. }) => Ok(*size),
                Some(Part::Refused(why)) => Err(Refusal::from_code(why)),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(found("~/shots/h.png", &[&work]), Ok(100));
        assert_eq!(found("shots/w.png", &[&work, &other]), Ok(200));
        assert_eq!(found("shots/o.png", &[&work, &other]), Ok(300));
        assert_eq!(found("b/shots/w.png", &[&work]), Ok(200));
        // A session started in its home folder, or under it.
        assert_eq!(found("shots/h.png", &[Path::new("~")]), Ok(100));
        assert_eq!(found("h.png", &[Path::new("~/shots")]), Ok(100));
        assert_eq!(
            found("h.png", &[Path::new("~other/shots")]),
            Err(Refusal::Missing)
        );
        let full = work.join("shots/w.png");
        assert_eq!(found(full.to_str().unwrap(), &[]), Ok(200));
        // Nowhere to look, or not there.
        assert_eq!(found("shots/w.png", &[]), Err(Refusal::Missing));
        assert_eq!(found("shots/none.png", &[&work]), Err(Refusal::Missing));
        assert_eq!(found("~other/x.png", &[&work]), Err(Refusal::Missing));
        // A folder not named in full is no place to look from.
        assert_eq!(
            found("shots/w.png", &[Path::new("work")]),
            Err(Refusal::Missing)
        );
        assert_eq!(found("", &[&work]), Err(Refusal::Name));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_the_app_holds_already_is_not_sent_again_while_it_is_the_same_file() {
        let dir = scratch("same");
        std::fs::write(dir.join("a.png"), picture(5000)).unwrap();
        let first = answer(&ask("a.png", &[&dir]), None);
        let Some(Part::Begins { size, modified, .. }) = first.first() else {
            panic!("{first:?}");
        };
        assert_eq!(*size, 5000);
        assert!(*modified > 0);
        let held = Fetch {
            unless: Some((*size, *modified)),
            ..ask("a.png", &[&dir])
        };
        assert_eq!(answer(&held, None), [Part::Same]);
        // Written again, longer: all of it comes.
        std::fs::write(dir.join("a.png"), picture(6000)).unwrap();
        assert_eq!(whole(&answer(&held, None)).0.len(), 6000);
        // And one that is gone is said to be, whatever is held.
        std::fs::remove_file(dir.join("a.png")).unwrap();
        assert_eq!(
            answer(&held, None),
            [Part::Refused(Refusal::Missing.code())]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_is_sent_of_what_is_no_picture_or_too_large() {
        let dir = scratch("refused");
        std::fs::write(
            dir.join("key.png"),
            b"-----BEGIN OPENSSH PRIVATE KEY-----\n",
        )
        .unwrap();
        std::fs::write(dir.join("notes.txt"), picture(64)).unwrap();
        std::fs::write(dir.join("big.png"), picture(5000)).unwrap();
        std::os::unix::fs::symlink(dir.join("key.png"), dir.join("link.png")).unwrap();
        let refused = |fetch: Fetch| {
            let parts = answer(&fetch, None);
            match parts.as_slice() {
                [Part::Refused(why)] => Refusal::from_code(why),
                other => panic!("something was sent: {other:?}"),
            }
        };
        assert_eq!(refused(ask("key.png", &[&dir])), Refusal::NotPicture);
        assert_eq!(refused(ask("link.png", &[&dir])), Refusal::NotPicture);
        assert_eq!(refused(ask("notes.txt", &[&dir])), Refusal::Name);
        assert_eq!(refused(ask(dir.to_str().unwrap(), &[])), Refusal::Name);
        // No more than the app wants, and never more than the agent sends.
        let small = Fetch {
            most: 4999,
            ..ask("big.png", &[&dir])
        };
        assert_eq!(refused(small), Refusal::TooLarge(5000));
        let huge = dir.join("huge.png");
        std::fs::File::create(&huge)
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        let all = Fetch {
            most: u64::MAX,
            ..ask("huge.png", &[&dir])
        };
        assert_eq!(refused(all), Refusal::TooLarge(MAX_BYTES + 1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_no_longer_wanted_or_with_nowhere_to_go_is_sent_no_further() {
        let dir = scratch("stopped");
        std::fs::write(dir.join("long.png"), picture(10 * PIECE)).unwrap();
        let fetch = ask("long.png", &[&dir]);
        // The connection takes two frames and is gone.
        let mut taken = 0;
        serve(&fetch, None, &Flow::default(), |_| {
            taken += 1;
            taken < 2
        });
        assert_eq!(taken, 2);
        // Told to stop after its third frame.
        let flow = Flow::default();
        let mut sent = 0;
        serve(&fetch, None, &flow, |_| {
            sent += 1;
            if sent == 3 {
                flow.stop();
            }
            true
        });
        assert_eq!(sent, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_more_of_a_picture_is_on_its_way_than_the_app_has_room_for() {
        let dir = scratch("window");
        let size = 40 * PIECE;
        std::fs::write(dir.join("long.png"), picture(size)).unwrap();
        let fetch = ask("long.png", &[&dir]);
        let flow = Arc::new(Flow::default());
        let (sent, got) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let ended = Arc::new(Mutex::new(None::<Part>));
        let sender = {
            let (flow, sent, got, ended) = (flow.clone(), sent.clone(), got.clone(), ended.clone());
            thread::spawn(move || {
                serve(&fetch, None, &flow, |frame| {
                    let Frame::Picture(piece) = frame else {
                        panic!("not a piece");
                    };
                    match piece.part {
                        Part::Bytes(bytes) => {
                            let now = sent.fetch_add(bytes.len() as u64, Ordering::SeqCst);
                            // Never further ahead of what was said to
                            // have arrived than the window.
                            let ahead = now + bytes.len() as u64 - got.load(Ordering::SeqCst);
                            assert!(ahead <= WINDOW, "{ahead} bytes on their way");
                        }
                        Part::Begins { .. } => {}
                        other => *ended.lock().unwrap() = Some(other),
                    }
                    true
                });
            })
        };
        let settle = |to: u64| {
            // (As long as it takes the sender to send that much, on a
            // machine with ever so much to do, and then a little, to see
            // that it sends no more.)
            let began = Instant::now();
            while sent.load(Ordering::SeqCst) < to {
                assert!(began.elapsed() < Duration::from_secs(120));
                thread::sleep(Duration::from_millis(5));
            }
            thread::sleep(Duration::from_millis(80));
            sent.load(Ordering::SeqCst)
        };
        // An app that says nothing: the window fills, and that is all.
        let first = WINDOW / PIECE as u64 * PIECE as u64;
        assert_eq!(settle(first), first);
        // It says a piece arrived: one more piece is sent, and no more.
        got.store(PIECE as u64, Ordering::SeqCst);
        flow.got(PIECE as u64);
        assert_eq!(settle(first + PIECE as u64), first + PIECE as u64);
        // It says to stop: nothing more is sent, at once, and nothing
        // more is said.
        flow.stop();
        sender.join().unwrap();
        assert_eq!(sent.load(Ordering::SeqCst), first + PIECE as u64);
        assert_eq!(*ended.lock().unwrap(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_written_over_while_it_is_sent_is_sent_no_further_though_it_is_as_long() {
        let dir = scratch("over");
        let film = [include_bytes!("film/samples/late.mp4"), &[0; 400_000][..]].concat();
        for (name, was) in [("a.mp4", film), ("b.png", picture(400_000))] {
            let path = dir.join(name);
            // Written over with something else, or with the same again; or by
            // nobody.
            for (over, with) in [(true, 9), (true, 0), (false, 0)] {
                std::fs::write(&path, &was).unwrap();
                let long_ago = std::time::SystemTime::now() - Duration::from_secs(60);
                let set = |to| {
                    let file = std::fs::File::options().write(true).open(&path).unwrap();
                    file.set_modified(to).unwrap();
                };
                set(long_ago);
                let fetch = Fetch {
                    most: film::MAX_BYTES,
                    ..ask(name, &[&dir])
                };
                let (mut parts, flow) = (Vec::new(), Flow::default());
                serve(&fetch, None, &flow, |frame| {
                    let Frame::Picture(piece) = frame else {
                        panic!("not a piece");
                    };
                    parts.push(piece.part);
                    let sent = parts.len() as u64 - 1;
                    flow.got(sent * PIECE as u64);
                    if over && sent == 3 {
                        let now: Vec<u8> = was.iter().map(|byte| byte ^ with).collect();
                        std::fs::write(&path, now).unwrap();
                    }
                    true
                });
                let bytes: Vec<u8> = (parts.iter())
                    .filter_map(|part| match part {
                        Part::Bytes(bytes) => Some(&bytes[..]),
                        _ => None,
                    })
                    .flatten()
                    .copied()
                    .collect();
                let last = parts.last().unwrap();
                if over {
                    let why = Refusal::Failed("it changed while it was read".to_owned());
                    assert_eq!(*last, Part::Refused(why.code()), "{name}");
                    assert_eq!(bytes, was[..3 * PIECE], "{name}");
                } else {
                    assert_eq!((last, bytes == was), (&Part::Ends, true), "{name}");
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn on_a_slow_connection_less_of_a_film_is_on_its_way_in_smaller_pieces() {
        let of = |window: u64| (window, piece_for(window));
        let all = [WINDOW, 64 * 1024, 16 * 1024, 6 * 1024, 1024, 0].map(of);
        assert_eq!(
            all.map(|(_, piece)| piece),
            [PIECE, 8192, 2048, 2048, 2048, 2048]
        );
        // Asked for with one, and told of another as it comes.
        let dir = scratch("narrow");
        let mut film = include_bytes!("film/samples/late.mp4").to_vec();
        film.resize(400_000, 0);
        std::fs::write(dir.join("a.mp4"), &film).unwrap();
        let sent = Arc::new(Mutex::new((Vec::<usize>::new(), false)));
        let out: Out = {
            let sent = sent.clone();
            Arc::new(move |frame| {
                let mut sent = sent.lock().unwrap();
                match frame {
                    Frame::Picture(Piece {
                        part: Part::Bytes(bytes),
                        ..
                    }) => sent.0.push(bytes.len()),
                    Frame::Picture(Piece {
                        part: Part::Ends, ..
                    }) => sent.1 = true,
                    _ => {}
                }
                true
            })
        };
        let server = Server::new(None, out);
        server.ask(Fetch {
            most: film::MAX_BYTES,
            window: Some(16 * 1024),
            ..ask("a.mp4", &[&dir])
        });
        let settled = |least: usize| {
            let began = Instant::now();
            let all = || sent.lock().unwrap().0.iter().sum::<usize>();
            while all() < least {
                assert!(began.elapsed() < Duration::from_secs(120), "{least}");
                thread::sleep(Duration::from_millis(5));
            }
            thread::sleep(Duration::from_millis(80));
            (all(), sent.lock().unwrap().0.last().copied())
        };
        assert_eq!(settled(16 * 1024), (16 * 1024, Some(2 * 1024)));
        let tell = |got: usize, window: u64| {
            server.ask(Fetch {
                id: 7,
                got: Some(got as u64),
                window: Some(window),
                ..Fetch::default()
            });
        };
        // (One piece was read already, and waits to be let go: the window is
        // smaller than that by now, and it goes once nothing else is on its
        // way.)
        tell(8 * 1024, 4 * 1024);
        assert_eq!(settled(16 * 1024).0, 16 * 1024);
        tell(16 * 1024, 4 * 1024);
        assert_eq!(settled(20 * 1024).0, 20 * 1024);
        tell(20 * 1024, 4 * 1024);
        assert_eq!(settled(24 * 1024), (24 * 1024, Some(2 * 1024)));
        // It may be made larger again, but never larger than any.
        tell(24 * 1024, u64::MAX);
        let (all, last) = settled(24 * 1024 + WINDOW as usize - PIECE);
        assert!(all - 24 * 1024 <= WINDOW as usize, "{all}");
        assert_eq!(last, Some(PIECE));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_whose_reading_panics_gives_its_place_back_and_is_refused() {
        let dir = scratch("panics");
        std::fs::write(dir.join("a.png"), picture(64)).unwrap();
        let (tell, heard) = mpsc::channel();
        let tell = Mutex::new(tell);
        // (What goes wrong stands in for a decoder that panics: it is in
        // the thread that reads the picture, and nowhere else.)
        let server = Server::new(
            None,
            Arc::new(move |frame| {
                let Frame::Picture(piece) = frame else {
                    panic!("not a piece of a picture");
                };
                let ours = thread::current().name() == Some("picture");
                assert!(!ours || piece.id > 100, "as the test has it");
                tell.lock().unwrap().send((piece.id, piece.part)).is_ok()
            }),
        );
        let wait = Duration::from_secs(120);
        for id in 0..3 * AT_ONCE as u64 {
            server.ask(Fetch {
                id,
                ..ask("a.png", &[&dir])
            });
            // Its place is free by the time the app hears of it.
            assert_eq!(
                heard.recv_timeout(wait).expect("a word of it"),
                (id, Part::Refused(Refusal::Broken.code()))
            );
            assert!(server.reading.lock().unwrap().is_empty());
        }
        // And there is room for one that goes well.
        server.ask(Fetch {
            id: 101,
            ..ask("a.png", &[&dir])
        });
        let (id, first) = heard.recv_timeout(wait).expect("the picture");
        assert!(id == 101 && matches!(first, Part::Begins { .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_nothing_is_heard_of_is_not_waited_on_for_ever() {
        let dir = scratch("silent");
        std::fs::write(dir.join("long.png"), picture(40 * PIECE)).unwrap();
        let fetch = ask("long.png", &[&dir]);
        let mut parts = Vec::new();
        serve_within(
            &fetch,
            None,
            &Flow::default(),
            Duration::from_millis(60),
            |frame| {
                let Frame::Picture(piece) = frame else {
                    panic!("not a piece");
                };
                parts.push(piece.part);
                true
            },
        );
        let bytes: usize = (parts.iter())
            .map(|part| match part {
                Part::Bytes(bytes) => bytes.len(),
                _ => 0,
            })
            .sum();
        assert_eq!(bytes as u64, WINDOW / PIECE as u64 * PIECE as u64);
        let Some(Part::Refused(why)) = parts.last() else {
            panic!("{:?}", parts.last());
        };
        assert!(matches!(Refusal::from_code(why), Refusal::Failed(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn for_a_preview_a_small_picture_is_made_here_and_that_is_what_is_sent() {
        let dir = scratch("preview");
        let large = crate::pictures::decode::tests::png(2400, 1200, |x, y| {
            let n = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)) >> 13;
            [(n % 251) as u8, (x / 10) as u8, (y / 5) as u8, 255]
        });
        std::fs::write(dir.join("large.png"), &large).unwrap();
        let small = crate::pictures::decode::tests::png(8, 8, |_, _| [9, 9, 9, 255]);
        std::fs::write(dir.join("small.png"), &small).unwrap();
        std::fs::write(dir.join("lying.png"), picture(5000)).unwrap();
        let preview = |name: &str| Fetch {
            preview: 600,
            ..ask(name, &[&dir])
        };
        let parts = answer(&preview("large.png"), None);
        let Some(Part::Begins {
            size,
            whole,
            modified,
            ..
        }) = parts.first()
        else {
            panic!("{:?}", parts.first());
        };
        // What crosses is a fraction of the file, and says how long the
        // file is all the same.
        assert_eq!(*whole, large.len() as u64);
        assert!(*size < *whole, "{size} of {whole}");
        let sent: Vec<u8> = (parts.iter())
            .flat_map(|part| match part {
                Part::Bytes(bytes) => bytes.clone(),
                _ => Vec::new(),
            })
            .collect();
        assert_eq!(sent.len() as u64, *size);
        assert_eq!(parts.last(), Some(&Part::Ends));
        let shown = crate::pictures::decode::decode(&sent).expect("a picture");
        assert_eq!((shown.width, shown.height), (600, 300));
        // Held already, by the file's own size and time: not made again.
        let held = Fetch {
            unless: Some((*whole, *modified)),
            ..preview("large.png")
        };
        assert_eq!(answer(&held, None), [Part::Same]);
        // A small file goes as it is; and what the system makes nothing
        // of is refused here, and nothing of it sent.
        let parts = answer(&preview("small.png"), None);
        assert!(matches!(parts.first(), Some(Part::Begins { size, whole, .. }) if size == whole));
        assert_eq!(parts[1], Part::Bytes(small));
        assert_eq!(
            answer(&preview("lying.png"), None),
            [Part::Refused(Refusal::Broken.code())]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_that_crashes_or_holds_up_its_decoder_is_refused_and_the_next_is_sent() {
        use crate::pictures::apart::tests::{crash, that_makes_it, was_given_up};
        let dir = scratch("crashes");
        std::fs::write(dir.join("trap.png"), that_makes_it("trap")).unwrap();
        std::fs::write(dir.join("sleep.png"), that_makes_it("sleep served")).unwrap();
        let good = crate::pictures::decode::tests::png(8, 8, |_, _| [9, 9, 9, 255]);
        std::fs::write(dir.join("good.png"), &good).unwrap();
        let preview = |id: u64, name: &str| Fetch {
            id,
            preview: 600,
            ..ask(name, &[&dir])
        };
        assert_eq!(
            answer(&preview(1, "trap.png"), None),
            [Part::Refused(crash().code())]
        );
        // As many as may be read at once, and none of them ending: each
        // that is no longer wanted gives its place back at once, with
        // nothing said of it.
        let (frames, taken) = mpsc::channel::<Frame>();
        let frames = Mutex::new(frames);
        let server = Server::new(
            None,
            Arc::new(move |frame| frames.lock().is_ok_and(|to| to.send(frame).is_ok())),
        );
        let ids = 1..=AT_ONCE as u64;
        for id in ids.clone() {
            server.ask(preview(id, "sleep.png"));
        }
        // (Long enough to be at them, or not: they are given up all the
        // same.)
        thread::sleep(Duration::from_millis(300));
        assert_eq!(server.reading.lock().unwrap().len(), AT_ONCE);
        let began = Instant::now();
        for id in ids {
            server.ask(Fetch {
                id,
                cancel: true,
                ..Default::default()
            });
        }
        while !server.reading.lock().unwrap().is_empty() {
            assert!(began.elapsed() < Duration::from_secs(120));
            thread::sleep(Duration::from_millis(5));
        }
        // (Not one of them was run until it had had its time.)
        assert!(!was_given_up(&that_makes_it("sleep served"), 600));
        server.ask(preview(99, "good.png"));
        let Ok(Frame::Picture(piece)) = taken.recv_timeout(Duration::from_secs(120)) else {
            panic!("a piece of a picture");
        };
        assert!(piece.id == 99 && matches!(piece.part, Part::Begins { .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_device_or_a_pipe_named_as_a_picture_is_refused_without_being_opened() {
        let dir = scratch("devices");
        std::os::unix::fs::symlink("/dev/zero", dir.join("zero.png")).unwrap();
        std::os::unix::fs::symlink("/dev/null", dir.join("null.png")).unwrap();
        std::os::unix::fs::symlink(dir.join("loop.png"), dir.join("loop.png")).unwrap();
        std::os::unix::fs::symlink(dir.join("nowhere.png"), dir.join("dangling.png")).unwrap();
        let fifo = std::ffi::CString::new(dir.join("pipe.png").to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        let refused = |name: &str| match answer(&ask(name, &[&dir]), None).as_slice() {
            [Part::Refused(why)] => Refusal::from_code(why),
            other => panic!("something was sent: {other:?}"),
        };
        assert_eq!(refused("zero.png"), Refusal::NotFile);
        assert_eq!(refused("null.png"), Refusal::NotFile);
        assert_eq!(refused("pipe.png"), Refusal::NotFile);
        assert_eq!(refused("dangling.png"), Refusal::Missing);
        assert!(matches!(refused("loop.png"), Refusal::Failed(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pictures_are_read_side_by_side_and_one_can_be_stopped_by_its_number() {
        let dir = scratch("server");
        std::fs::write(dir.join("a.png"), picture(3 * PIECE)).unwrap();
        std::fs::write(dir.join("b.png"), picture(2 * PIECE)).unwrap();
        let (frames, taken) = mpsc::channel::<Frame>();
        let frames = Mutex::new(frames);
        let server = Arc::new(Server::new(
            None,
            Arc::new(move |frame| frames.lock().is_ok_and(|to| to.send(frame).is_ok())),
        ));
        let mut first = ask("a.png", &[&dir]);
        first.id = 1;
        let mut second = ask("b.png", &[&dir]);
        second.id = 2;
        server.ask(first);
        server.ask(second);
        // (Stopping one that is not being read stops nothing.)
        server.ask(Fetch {
            id: 99,
            cancel: true,
            ..Default::default()
        });
        let mut got: [Vec<u8>; 2] = [Vec::new(), Vec::new()];
        let mut ended = 0;
        while ended < 2 {
            let frame = taken
                .recv_timeout(Duration::from_secs(120))
                .expect("a frame");
            let Frame::Picture(piece) = frame else {
                panic!("not a piece");
            };
            let which = (piece.id - 1) as usize;
            match piece.part {
                Part::Begins { .. } => {}
                Part::Bytes(bytes) => {
                    got[which].extend(bytes);
                    // (As the app does: said to have arrived.)
                    server.ask(Fetch {
                        id: piece.id,
                        got: Some(got[which].len() as u64),
                        ..Default::default()
                    });
                }
                Part::Ends => ended += 1,
                Part::Same => panic!("nothing was held"),
                Part::Refused(why) => panic!("refused: {why}"),
            }
        }
        assert_eq!(got[0], picture(3 * PIECE));
        assert_eq!(got[1], picture(2 * PIECE));
        // More at once than may be: the rest are refused, each said
        // once, by the one thread there is for that.
        std::fs::write(dir.join("long.png"), picture(40 * PIECE)).unwrap();
        for id in 10..10 + AT_ONCE as u64 + 3 {
            let mut asked = ask("long.png", &[&dir]);
            asked.id = id;
            server.ask(asked);
        }
        let mut busy = Vec::new();
        while busy.len() < 3 {
            let frame = taken
                .recv_timeout(Duration::from_secs(120))
                .expect("a frame");
            if let Frame::Picture(Piece {
                id,
                part: Part::Refused(why),
            }) = frame
            {
                assert_eq!(Refusal::from_code(&why), Refusal::Busy);
                busy.push(id);
            }
        }
        busy.sort_unstable();
        let last = 10 + AT_ONCE as u64;
        assert_eq!(busy, [last, last + 1, last + 2]);
        // (Those on their way are told to stop.)
        for id in 10..last {
            server.ask(Fetch {
                id,
                cancel: true,
                ..Default::default()
            });
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_markdown_file_is_sent_whole_and_for_a_preview_its_beginning() {
        let dir = scratch("text");
        let text = "# One\n\nsome words\n".repeat(5_000);
        std::fs::write(dir.join("the plan.md"), &text).unwrap();
        std::fs::write(dir.join("short.md"), "short").unwrap();
        std::fs::write(dir.join("none.md"), [0u8; 40]).unwrap();
        let large = std::fs::File::create(dir.join("large.md")).unwrap();
        large.set_len(reading::MAX_BYTES + 1).unwrap();
        let fetch = ask("the plan.md", &[&dir]);
        let (bytes, path) = whole(&answer(&fetch, None));
        assert!(bytes == text.as_bytes() && Path::new(&path) == dir.join("the plan.md"));
        let small = |name: &str| Fetch {
            preview: 900,
            ..ask(name, &[&dir])
        };
        let parts = answer(&small("the plan.md"), None);
        let Some(Part::Begins { size, whole, .. }) = parts.first() else {
            panic!("{parts:?}");
        };
        let most = reading::PREVIEW_BYTES;
        assert_eq!((*size, *whole), (most, text.len() as u64));
        let [_, Part::Bytes(bytes), Part::Ends] = parts.as_slice() else {
            panic!("{parts:?}");
        };
        assert_eq!(bytes, &text.as_bytes()[..most as usize]);
        assert_eq!(
            super::tests::whole(&answer(&small("short.md"), None)).0,
            b"short"
        );
        for (name, why) in [
            ("none.md", Refusal::NotText),
            ("large.md", Refusal::TextTooLarge(reading::MAX_BYTES + 1)),
            ("gone.md", Refusal::Missing),
        ] {
            for fetch in [ask(name, &[&dir]), small(name)] {
                assert_eq!(answer(&fetch, None), [Part::Refused(why.code())], "{name}");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    const FILM: &[u8] = include_bytes!("film/samples/sample.mp4");

    #[test]
    fn a_film_is_sent_as_it_is_and_for_a_preview_what_is_known_of_it() {
        let dir = scratch("film");
        std::fs::write(dir.join("a b.mp4"), FILM).unwrap();
        let fetch = ask("a b.mp4", &[&dir]);
        let (bytes, path) = whole(&answer(&fetch, None));
        assert!(bytes == FILM && Path::new(&path) == dir.join("a b.mp4"));
        let small = Fetch {
            preview: 900,
            most: film::MAX_HERE,
            ..fetch
        };
        let parts = answer(&small, None);
        let Part::Begins {
            size,
            whole,
            film: Some(about),
            ..
        } = &parts[0]
        else {
            panic!("{parts:?}");
        };
        assert_eq!(*whole, FILM.len() as u64);
        assert_eq!((about.size, about.length), ((128, 96), 2_000_000));
        assert_eq!(about.sound, film::Sound::Some);
        // (No picture of it is made: see `film::still`.)
        assert_eq!((*size, &parts[1..]), (0, &[Part::Ends][..]));
        // What is none is said to be none, and why.
        std::fs::write(dir.join("a b.mp4"), &FILM[..5000]).unwrap();
        let parts = answer(&small, None);
        let [Part::Refused(why)] = parts.as_slice() else {
            panic!("{parts:?}");
        };
        let why = Refusal::from_code(why).words(None);
        assert_eq!(why, "not played here: not all of it is there");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_film_is_refused_that_is_none_or_too_large_to_be_held() {
        let dir = scratch("no-film");
        std::fs::write(dir.join("none.mp4"), b"#!/bin/sh\necho hello").unwrap();
        // (Nothing is in it, but it is as long as it says it is.)
        let large = std::fs::File::create(dir.join("large.mov")).unwrap();
        std::io::Write::write_all(&mut &large, FILM).unwrap();
        large.set_len(film::MAX_BYTES + 1).unwrap();
        std::fs::create_dir(dir.join("folder.mp4")).unwrap();
        let refused = |name: &str, preview: u32| {
            let fetch = Fetch {
                most: u64::MAX,
                preview,
                ..ask(name, &[&dir])
            };
            match answer(&fetch, None).as_slice() {
                [Part::Refused(why)] => Some(Refusal::from_code(why)),
                _ => None,
            }
        };
        for preview in [0, 900] {
            assert_eq!(refused("none.mp4", preview), Some(Refusal::NotFilm));
            assert_eq!(refused("folder.mp4", preview), Some(Refusal::NotFile));
            assert_eq!(refused("gone.m4v", preview), Some(Refusal::Missing));
        }
        let most = Refusal::FilmTooLarge(film::MAX_BYTES + 1);
        assert_eq!(refused("large.mov", 0), Some(most));
        // One that is too large to be sent has its picture all the same.
        if film::tests::films_here() {
            assert_eq!(refused("large.mov", 900), None);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
