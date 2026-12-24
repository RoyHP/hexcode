//! Cmd+V: what is on the clipboard goes where the keyboard is. What a
//! paste is of (text, files, a picture) is worked out in
//! `crate::clipboard`; here is where it goes, and how a picture is made
//! ready for a session on another machine. How it gets there, and into the
//! session, is in `drops`.
//!
//! In a panel's field, in the find bar and under an open picture a paste
//! is of text, as it always was: a picture is no use there, and is not
//! looked for. In a session, in either column of the main window or in a
//! window of its own:
//!
//! - Text is pasted. Files are dropped (see `drops`).
//! - A picture, in Claude Code on this Mac, is Claude Code's to read: it
//!   is sent an empty paste, which is how a terminal says that something
//!   was pasted that is no text. (Not while it has its prompt in an editor,
//!   to which an empty paste may be anything: in vim it deletes what is
//!   selected.)
//! - A picture, in a session on another machine (Claude Code's or a
//!   shell's), is read here, written to a file, copied to the machine as
//!   a dropped file is, and its path typed. Claude Code attaches a
//!   picture whose path it is given that way.
//!
//! The picture's own file goes as it is if it is of a kind Claude Code
//! takes (`clipboard::taken_as`), and otherwise as one made of it
//! (`pictures::convert`). None of it, from reading the clipboard on, is
//! done on the window's thread; the user sees at once, on the session's
//! label, that a picture is on its way.
//!
//! On this Mac the file is in a folder of this run's alone, under the
//! system's temporary one, that only the user can read. It is removed as
//! soon as it has been sent, or could not be; the folder goes when the app
//! quits; and what a run left that was ended and did not quit is cleared
//! away as the next one starts. On the other machine it is with the
//! dropped files, and kept as long as they are (see `remote::upload`).

use std::{
    path::Path,
    sync::{Arc, Condvar, Mutex, PoisonError},
};

use super::*;
use crate::{
    clipboard::{self, Front, Look, Picture, Taker},
    pictures::{Refusal, bytes_words, convert},
    popout::Win,
};

/// How the folder pasted pictures are written to is named, before the
/// number of the process whose it is.
const FOLDER: &str = "hexcode-pasted-";

/// What is kept of the pictures pasted in this run.
pub(super) struct Pasting {
    /// The folder they are written to on their way, once there has been
    /// one.
    dir: Option<PathBuf>,
    /// How many there have been: the next one's number is one more.
    count: u32,
}

impl Pasting {
    pub(super) fn new() -> Self {
        viewer::sweep_temp(&std::env::temp_dir(), FOLDER);
        Self {
            dir: None,
            count: 0,
        }
    }

    /// Clear away what was written on its way to other machines.
    pub(super) fn clean_up(&mut self) {
        if let Some(dir) = self.dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// A name for the next picture, which says nothing but which one of
    /// this run's it is. (On the other machine there is the time before
    /// it, as there is for every file: two runs do not take each other's
    /// names.)
    pub(super) fn called(&mut self) -> String {
        self.count += 1;
        format!("pasted-{}", self.count)
    }

    /// The folder to write a picture to.
    ///
    /// The system clears out what has lain in its temporary folder for some
    /// days, and an app may be open for longer: gone, it is made again.
    pub(super) fn folder(&mut self) -> Option<PathBuf> {
        let there = self.dir.take().filter(|dir| dir.is_dir());
        self.dir = there.or_else(|| viewer::temp_dir(FOLDER));
        self.dir.clone()
    }
}

/// Make a pasted picture ready to be sent: a file in `dir`, of a kind that
/// Claude Code takes and named as one. Gives the file, or why there is
/// none. One that is made over waits for those before it, and is given up,
/// waiting or not, once it is no longer `wanted`.
pub(super) fn ready(
    picture: Picture,
    dir: &Path,
    name: &str,
    wanted: &dyn Fn() -> bool,
) -> Result<PathBuf, String> {
    let (bytes, kind) = match clipboard::taken_as(picture.kind) {
        Some(_) => (picture.bytes, picture.kind),
        None => convert::converted(&picture.bytes, wanted).map_err(unmade_words)?,
    };
    let ending = clipboard::taken_as(kind).ok_or("it is of a kind Claude does not take")?;
    let file = dir.join(format!("{name}.{ending}"));
    write_new(&file, &bytes)
        .map_err(|e| format!("it could not be written out here: {e}").to_lowercase())?;
    Ok(file)
}

/// Why no picture could be made of what was on the clipboard.
fn unmade_words(why: Refusal) -> String {
    match why {
        Refusal::TooManyPixels(width, height) => {
            format!("it has too many pixels: {width} \u{d7} {height}")
        }
        Refusal::TooLarge(bytes) => format!(
            "it is too large: {} ({} at most)",
            bytes_words(bytes),
            bytes_words(convert::MOST_BYTES)
        ),
        // (In the words of whoever did not get anywhere with it: the
        // process it is decoded in came to nothing over it, or was never
        // there.)
        Refusal::Undecoded(how) if !how.is_empty() => how,
        Refusal::Failed(how) if !how.is_empty() => format!("it could not be read: {how}"),
        Refusal::Lost => UNWANTED.to_owned(),
        _ => "it is broken, or not a picture".to_owned(),
    }
}

/// Why Claude Code is not told to read the clipboard: what it would be told
/// is a key to an editor, and in vim one that deletes what is selected.
pub(super) const EDITING: &str = "an editor has Claude's prompt";

/// (Said of a lot whose session has closed, and so never seen.)
const UNWANTED: &str = "it is no longer wanted";

/// A pasted picture made ready to be sent (see [`ready`]), if it is
/// `wanted` still, and there is something to be seen in it.
pub(super) fn prepared(
    picture: Picture,
    dir: &Path,
    name: &str,
    wanted: &dyn Fn() -> bool,
) -> Result<PathBuf, String> {
    if !wanted() {
        return Err(UNWANTED.to_owned());
    }
    let made = clipboard::taken_as(picture.kind).is_none();
    let file = ready(picture, dir, name, wanted)?;
    let why = if !wanted() {
        UNWANTED
    } else if made && nothing_in(&file) {
        "it is broken: there is nothing in it"
    } else {
        return Ok(file);
    };
    let _ = std::fs::remove_file(&file);
    Err(why.to_owned())
}

/// Whether a PNG that was made here is see-through all over. The system
/// makes one like that of a picture whose pixels are not there, and says
/// nothing of it. (One that was see-through all over to begin with is no
/// loss: there is nothing to see in it either.)
fn nothing_in(file: &Path) -> bool {
    let Ok(file) = std::fs::File::open(file) else {
        return false;
    };
    let file = std::io::BufReader::new(file);
    let Ok(mut reader) = png::Decoder::new(file).read_info() else {
        return false;
    };
    let (colour, depth) = reader.output_color_type();
    // Each pixel, and where in it is how solid it is: its last number.
    let bytes = if depth == png::BitDepth::Sixteen {
        2
    } else {
        1
    };
    let (each, solid) = match colour {
        png::ColorType::Rgba => (4 * bytes, 3 * bytes),
        png::ColorType::GrayscaleAlpha => (2 * bytes, bytes),
        _ => return false,
    };
    // (Nearly always it is the first pixel that has something in it, and
    // no more is read.)
    while let Ok(Some(row)) = reader.next_row() {
        let pixels = row.data().chunks_exact(each);
        if pixels
            .into_iter()
            .any(|p| p[solid..].iter().any(|byte| *byte != 0))
        {
            return false;
        }
    }
    true
}

/// An answer that may come soon enough to be waited for, or else later:
/// whoever has it is told whether anybody still waits.
pub(super) struct Soon<T>(Arc<(Mutex<Came<T>>, Condvar)>);

pub(super) struct Answer<T>(Arc<(Mutex<Came<T>>, Condvar)>);

enum Came<T> {
    NotYet,
    Here(T),
    /// Nobody waits any more.
    TooLate,
}

impl<T> Soon<T> {
    pub(super) fn new() -> (Self, Answer<T>) {
        let both = Arc::new((Mutex::new(Came::NotYet), Condvar::new()));
        (Self(both.clone()), Answer(both))
    }

    /// Give the answer to whoever waits; back it comes, if nobody does.
    pub(super) fn tell(self, answer: T) -> Option<T> {
        let mut came = self.0.0.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*came, Came::TooLate) {
            return Some(answer);
        }
        *came = Came::Here(answer);
        self.0.1.notify_all();
        None
    }
}

impl<T> Answer<T> {
    /// The answer, if it comes within this long. After that it is too late
    /// for it.
    pub(super) fn within(self, wait: Duration) -> Option<T> {
        let came = self.0.0.lock().unwrap_or_else(PoisonError::into_inner);
        let waiting = |came: &mut Came<T>| matches!(came, Came::NotYet);
        let mut came = match self.0.1.wait_timeout_while(came, wait, waiting) {
            Ok((came, _)) => came,
            Err(poisoned) => poisoned.into_inner().0,
        };
        match std::mem::replace(&mut *came, Came::TooLate) {
            Came::Here(answer) => Some(answer),
            _ => None,
        }
    }
}

/// Write a file that is not there yet, for the user alone to read. One
/// that cannot be written whole (the disk is full) is not left lying.
fn write_new(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let mut open = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(file)?;
    open.write_all(bytes).inspect_err(|_| {
        let _ = std::fs::remove_file(file);
    })
}

impl Workspace {
    /// The user pressed Cmd+V in a window, with this on the clipboard.
    /// This is the one place that looks at it, and it is looked at for
    /// nothing else.
    pub fn paste_from(&mut self, win: Win, front: &dyn Front) {
        self.pops.news();
        self.user_acts();
        if win == Win::Adjutant {
            return self.adjutant_paste(front);
        }
        // (Nothing is pasted under an open picture, but into the find bar of a
        // Markdown file's page.)
        if self.viewer_over(win) {
            if self.viewer.finds_in(win) {
                self.paste_in(win, &front.text());
            }
            return;
        }
        // A field takes text, and so does what is left of a session that
        // has ended.
        let Some(id) = self.typing_target(win) else {
            return self.paste_in(win, &front.text());
        };
        // The session these keys were meant for has just gone: a paste is
        // dropped with the rest of the typing.
        if win == Win::Main && self.typing_dropped() {
            return;
        }
        let guard_on = self.options.config.billing_guard;
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        if slot.missing {
            // (A notice, in the place of a session that is not there.)
            return self.paste_in(win, &front.text());
        }
        // Where nothing can be typed the clipboard is not read either. (The
        // sign of what holds typing back stands out, as for a key.)
        if slot.leave(guard_on, Sent::Typed).is_none() {
            return self.pops.touch(id);
        }
        let taker = match slot.machine() {
            Some(_) => Taker::There,
            None if slot.is_claude() => Taker::ClaudeHere,
            None => Taker::ShellHere,
        };
        let look = match clipboard::look(front, taker) {
            // As it always was.
            Look::Text(text) => return self.paste_in(win, &text),
            look => look,
        };
        let editing = slot.session.editing();
        self.disarm();
        self.pet_input();
        self.last_key = Some(Instant::now());
        match look {
            Look::Read { picture } => self.read_for(id, front, taker, picture),
            _ if editing => self.not_pasted(id, EDITING),
            _ => {
                self.put_in(id, Piece::Empty(Instant::now()));
            }
        }
        self.pops.touch(id);
    }

    /// Say on a session's label why a picture was not pasted into it.
    pub(super) fn not_pasted(&mut self, id: SessionId, why: &str) {
        if let Some(slot) = self.slot_mut(id) {
            slot.note = Some(problem_note(format!("not pasted: {why}")));
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::dictating::tests::workspace;
    use super::*;
    use crate::clipboard::Made;
    use std::{os::unix::fs::PermissionsExt, sync::MutexGuard};

    /// A run has one folder for pasted pictures, and the tests are all in
    /// one run: those that have it made take turns.
    pub(in crate::workspace) fn folder_turn() -> MutexGuard<'static, ()> {
        static TURN: Mutex<()> = Mutex::new(());
        TURN.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn folder(test: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("hexcode-pasting-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A small PNG, by another hand than the system's.
    fn png() -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, 2, 1);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[1, 2, 3, 4, 5, 6]).unwrap();
        writer.finish().unwrap();
        out
    }

    #[test]
    fn a_picture_of_a_kind_claude_code_takes_is_sent_as_it_is_for_the_user_alone_to_read() {
        let dir = folder("ready");
        let picture = |bytes: Vec<u8>, kind| Picture { bytes, kind };
        for (bytes, kind, name) in [
            (png(), "public.png", "pasted-1.png"),
            (b"\xff\xd8\xff more".to_vec(), "public.jpeg", "pasted-1.jpg"),
            (
                b"GIF89a more".to_vec(),
                "com.compuserve.gif",
                "pasted-1.gif",
            ),
        ] {
            let file = ready(picture(bytes.clone(), kind), &dir, "pasted-1", &|| true).unwrap();
            assert_eq!(file, dir.join(name));
            assert_eq!(std::fs::read(&file).unwrap(), bytes);
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
            // Its name goes to the other machine as it is.
            assert_eq!(remote::upload_name(&file), name);
        }
        // One that is not a picture after all leaves nothing behind.
        let before = std::fs::read_dir(&dir).unwrap().count();
        let broken = picture(b"II*\0".to_vec(), "public.tiff");
        let broken = ready(broken, &dir, "pasted-2", &|| true);
        assert_eq!(broken, Err("it is broken, or not a picture".to_owned()));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), before);
        // One that cannot be written says so: its name is taken (and what
        // has it stays as it is), or the folder is gone.
        let other = || picture(b"\xff\xd8\xff another".to_vec(), "public.jpeg");
        for dir in [dir.clone(), dir.join("gone")] {
            let why = ready(other(), &dir, "pasted-1", &|| true).unwrap_err();
            assert!(why.starts_with("it could not be written out here"), "{why}");
        }
        let kept = std::fs::read(dir.join("pasted-1.jpg")).unwrap();
        assert_eq!(kept, b"\xff\xd8\xff more");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_picture_has_a_number_and_the_folder_goes_with_the_run() {
        let _turn = folder_turn();
        let mut pasting = Pasting {
            dir: None,
            count: 0,
        };
        let names = [pasting.called(), pasting.called()];
        assert_eq!(names, ["pasted-1", "pasted-2"]);
        let dir = pasting.folder().unwrap();
        assert_eq!(pasting.folder().as_ref(), Some(&dir));
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        std::fs::write(dir.join("pasted-1.png"), b"x").unwrap();
        pasting.clean_up();
        assert!(!dir.exists());
        // (An update that could not be put in place goes on running.)
        let dir = pasting.folder().unwrap();
        assert!(dir.is_dir() && pasting.called() == "pasted-3");
        // The system has cleared its temporary folder out since: it is made
        // again, as it was.
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(pasting.folder().as_ref() == Some(&dir) && dir.is_dir());
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        pasting.clean_up();
        assert!(!dir.exists());
    }

    /// What was read from a clipboard made up, in order.
    fn asked(board: &Made) -> Vec<String> {
        board.asked.lock().unwrap().clone()
    }

    #[test]
    fn a_picture_goes_nowhere_but_into_a_session_and_is_not_read_for_anything_else() {
        let Some(mut w) = workspace() else {
            return;
        };
        let id = w.active.unwrap();
        // A shell on this Mac: nothing, as ever.
        let board = Made::picture(png());
        w.paste_from(Win::Main, &board);
        assert!(asked(&board).is_empty());
        assert!(w.slot(id).unwrap().note.is_none());
        // The find bar takes text, and of files their names.
        w.find_open();
        w.paste_from(Win::Main, &board);
        assert_eq!(asked(&board), ["text"]);
        let files = Made::files(vec!["/w/a chart.png".into()]);
        w.paste_from(Win::Main, &files);
        assert_eq!(asked(&files), ["text"]);
        assert!(w.slot(id).unwrap().note.is_none());
        w.find_in(Win::Main, "");
        // A panel too.
        w.open_prompts();
        let board = Made::picture(png());
        w.paste_from(Win::Main, &board);
        assert_eq!(asked(&board), ["text"]);
        w.prompts = None;
        // Typing that is dropped takes the paste with it, unread.
        let now = Instant::now();
        w.keys_quiet = Some((now + KEYS_QUIET_MOST, now + KEYS_QUIET_MOST));
        let board = Made::text("words");
        w.paste_from(Win::Main, &board);
        assert!(asked(&board).is_empty());
        w.keys_quiet = None;
        w.paste_from(Win::Main, &board);
        assert_eq!(asked(&board), ["text"]);
    }

    #[test]
    fn a_picture_for_another_machine_is_on_its_way_at_once_and_says_if_it_did_not_get_there() {
        let _turn = folder_turn();
        let Some(mut w) = workspace() else {
            return;
        };
        // (Its ssh is a program that only fails.)
        let there = Launch::Remote {
            machine: Machine {
                name: "mini".to_owned(),
                host: "mini".to_owned(),
            },
            dir: "/w".to_owned(),
            args: Vec::new(),
            shell: false,
        };
        let id = w.spawn(there).unwrap();
        assert_eq!(w.typing_target(Win::Main), Some(id));
        let said = |w: &Workspace| {
            let note = w.slot(id).unwrap().note.clone();
            note.map(|note| (note.text, note.problem))
        };
        let on_its_way = "sending picture\u{2026}".to_owned();
        w.paste_from(Win::Main, &Made::picture(png()));
        assert_eq!(said(&w), Some((on_its_way, false)));
        w.paste_from(Win::Main, &Made::picture(png()));
        let both = "sending 2 pictures\u{2026}".to_owned();
        assert_eq!(said(&w), Some((both, false)));
        // An update waits for them.
        assert!(w.slot(id).unwrap().coming.any());
        // They do not get there. It is said, nothing waits to be typed,
        // and nothing of them is left here.
        let by = Instant::now() + Duration::from_secs(600);
        while w.slot(id).unwrap().coming.any() {
            assert!(Instant::now() < by, "nothing came of the pictures");
            thread::sleep(Duration::from_millis(10));
            w.pump();
        }
        let (text, problem) = said(&w).unwrap();
        assert!(problem && text.starts_with("not pasted: "), "{text}");
        let dir = w.pasting.dir.clone().unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        // What cannot be sent is said too.
        w.paste_from(Win::Main, &Made::picture(b"no picture".to_vec()));
        while w.slot(id).unwrap().coming.any() {
            assert!(Instant::now() < by, "nothing came of what is no picture");
            thread::sleep(Duration::from_millis(5));
            w.pump();
        }
        let (text, _) = said(&w).unwrap();
        assert_eq!(text, "not pasted: it is not a picture that can be read");
        // No more than so many are on their way at once.
        let slow = Made::picture(png());
        let not_yet = slow.held_up.clone();
        let not_yet = not_yet.lock().unwrap();
        for _ in 0..9 {
            w.paste_from(Win::Main, &slow);
        }
        let (text, _) = said(&w).unwrap();
        assert_eq!(text, "not pasted: wait for the pictures on their way");
        // Closed with one on its way, nothing is made of it.
        w.paste_from(Win::Main, &Made::picture(png()));
        w.remove(id);
        drop(not_yet);
        thread::sleep(Duration::from_millis(200));
        w.pump();
        assert!(w.slot(id).is_none());
        w.shutdown();
        assert!(!dir.exists());
    }

    #[test]
    fn why_a_picture_could_not_be_made_ready_is_said_in_plain_words() {
        assert_eq!(
            unmade_words(Refusal::TooManyPixels(20_000, 10_000)),
            "it has too many pixels: 20000 \u{d7} 10000"
        );
        assert_eq!(
            unmade_words(Refusal::TooLarge(230 * 1024 * 1024)),
            "it is too large: 230.0 MB (200.0 MB at most)"
        );
        let crashed = Refusal::Undecoded("the decoder crashed on it".to_owned());
        assert_eq!(unmade_words(crashed), "the decoder crashed on it");
        for why in [Refusal::Broken, Refusal::NotPicture] {
            assert_eq!(unmade_words(why), "it is broken, or not a picture");
        }
        // Whoever makes them says it in its own words, where it has some.
        let slow = Refusal::Undecoded("it takes too long".to_owned());
        assert_eq!(unmade_words(slow), "it takes too long");
        let unread = Refusal::Failed("the decoder could not be started".to_owned());
        assert_eq!(
            unmade_words(unread),
            "it could not be read: the decoder could not be started"
        );
        for why in [
            Refusal::Undecoded(String::new()),
            Refusal::Failed(String::new()),
        ] {
            assert_eq!(unmade_words(why), "it is broken, or not a picture");
        }
    }

    #[test]
    fn a_picture_with_nothing_in_it_is_known_for_that() {
        let dir = folder("nothing");
        let write = |name: &str, colour: png::ColorType, pixels: &[u8]| {
            let file = dir.join(name);
            let out = std::fs::File::create(&file).unwrap();
            let mut encoder = png::Encoder::new(out, 2, 2);
            encoder.set_color(colour);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(pixels).unwrap();
            writer.finish().unwrap();
            file
        };
        let (rgba, grey) = (png::ColorType::Rgba, png::ColorType::GrayscaleAlpha);
        assert!(nothing_in(&write("blank", rgba, &[0; 16])));
        assert!(nothing_in(&write(
            "white",
            grey,
            &[255, 0, 255, 0, 255, 0, 255, 0]
        )));
        // One pixel that can be seen is something, wherever it is.
        let mut last = [0; 16];
        last[15] = 1;
        assert!(!nothing_in(&write("last", rgba, &last)));
        assert!(!nothing_in(&write("solid", png::ColorType::Rgb, &[0; 12])));
        assert!(!nothing_in(&dir.join("gone")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_whose_session_has_closed_is_not_made_ready_and_leaves_nothing() {
        let dir = folder("unwanted");
        let picture = || Picture {
            bytes: png(),
            kind: "public.png",
        };
        let left = || std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(
            prepared(picture(), &dir, "pasted-1", &|| false),
            Err(UNWANTED.to_owned())
        );
        // Closed while it was made.
        let asked = std::cell::Cell::new(0);
        let once = || asked.replace(asked.get() + 1) == 0;
        assert!(prepared(picture(), &dir, "pasted-1", &once).is_err());
        assert_eq!(left(), 0);
        let file = prepared(picture(), &dir, "pasted-1", &|| true).unwrap();
        assert!(file.is_file() && left() == 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_answer_is_given_to_whoever_waits_or_comes_back() {
        let (soon, answer) = Soon::new();
        let teller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            soon.tell(1)
        });
        assert_eq!(answer.within(Duration::from_secs(600)), Some(1));
        assert_eq!(teller.join().unwrap(), None);
        // Nobody waits, or no longer.
        let (soon, answer) = Soon::new();
        assert_eq!(answer.within(Duration::ZERO), None);
        assert_eq!(soon.tell(2), Some(2));
        // It was there before anybody did.
        let (soon, answer) = Soon::new();
        assert_eq!(soon.tell(3), None);
        assert_eq!(answer.within(Duration::ZERO), Some(3));
    }
}
