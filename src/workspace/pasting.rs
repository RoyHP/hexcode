//! Cmd+V: what is on the clipboard goes where the keyboard is. What a
//! paste is of (text, files, a picture) is worked out in
//! `crate::clipboard`; here is where it goes, and how a picture gets to a
//! session on another machine.
//!
//! In a panel's field, in the find bar and under an open picture a paste
//! is of text, as it always was: a picture is no use there, and is not
//! looked for. In a session, in either column of the main window or in a
//! window of its own:
//!
//! - Text is pasted. Files are dropped (see `drops`).
//! - A picture, in Claude Code on this Mac, is Claude Code's to read: it
//!   is sent an empty paste, which is how a terminal says that something
//!   was pasted that is no text.
//! - A picture, in a session on another machine (Claude Code's or a
//!   shell's), is read here, written to a file, copied to the machine as
//!   a dropped file is, and its path typed. Claude Code attaches a
//!   picture whose path it is given that way.
//!
//! The picture's own file goes as it is if it is of a kind Claude Code
//! takes (`clipboard::taken_as`), and otherwise as one made of it
//! (`pictures::convert`). That, the writing and the sending are done on the
//! thread that sends dropped files, one after another; the user sees at
//! once, on the session's label, that it is on its way.
//!
//! On this Mac the file is in a folder of this run's alone, under the
//! system's temporary one, that only the user can read. It is removed as
//! soon as it has been sent, or could not be; the folder goes when the app
//! quits; and what a run left that was ended and did not quit is cleared
//! away as the next one starts. On the other machine it is with the
//! dropped files, and kept as long as they are (see `remote::upload`).

use std::path::Path;

use super::*;
use crate::{
    clipboard::{self, Clipboard, Paste, Picture, Taker},
    pictures::{Refusal, convert},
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

    /// The folder to write a picture to, and a name for it, which says
    /// nothing but which one of this run's it is. (On the other machine
    /// there is the time before it, as there is for every file: two runs
    /// do not take each other's names.)
    fn next(&mut self) -> Option<(PathBuf, String)> {
        let dir = match &self.dir {
            Some(dir) => dir.clone(),
            None => self.dir.insert(viewer::temp_dir(FOLDER)?).clone(),
        };
        self.count += 1;
        Some((dir, format!("pasted-{}", self.count)))
    }
}

/// Make a pasted picture ready to be sent: a file in `dir`, of a kind that
/// Claude Code takes and named as one. Gives the file, or why there is
/// none.
pub(super) fn ready(picture: Picture, dir: &Path, name: &str) -> Result<PathBuf, String> {
    let (bytes, kind) = match clipboard::taken_as(picture.kind) {
        Some(_) => (picture.bytes, picture.kind),
        None => convert::converted(&picture.bytes).map_err(unmade_words)?,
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
        _ => "it is broken, or not a picture".to_owned(),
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
    pub fn paste_from(&mut self, win: Win, board: &dyn Clipboard) {
        self.pops.news();
        // (Nothing is pasted under an open picture.)
        if self.viewer_over(win) {
            return;
        }
        // A field takes text, and so does what is left of a session that
        // has ended.
        let Some(id) = self.typing_target(win) else {
            return self.paste_in(win, &board.text());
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
            return self.paste_in(win, &board.text());
        }
        // Where nothing can be typed the clipboard is not read either. (The
        // sign of what holds typing back stands out, as for a key.)
        if slot.leave(guard_on, Sent::Typed).is_none() {
            return self.pops.touch(id);
        }
        let machine = slot.machine().cloned();
        let taker = match &machine {
            Some(_) => Taker::There,
            None if slot.is_claude() => Taker::ClaudeHere,
            None => Taker::ShellHere,
        };
        let pasted = match clipboard::paste(board, taker) {
            // As it always was.
            Paste::Text(text) => return self.paste_in(win, &text),
            pasted => pasted,
        };
        self.disarm();
        self.pet_input();
        self.last_key = Some(Instant::now());
        match (pasted, machine) {
            (Paste::Files(files), _) => self.drop_on(id, files),
            (Paste::Picture(picture), Some(machine)) => self.paste_picture(id, machine, picture),
            (Paste::Unsendable(why), _) => self.not_pasted(id, &format!("it {why}")),
            _ => {
                self.put_in(id, Piece::Empty);
            }
        }
        self.pops.touch(id);
    }

    /// Send a picture to a session's machine, to have its path typed there.
    fn paste_picture(&mut self, id: SessionId, machine: Machine, picture: Picture) {
        if !self.room_for(picture.bytes.len() as u64) {
            return self.not_pasted(id, "wait for the pictures on their way");
        }
        let Some((dir, name)) = self.pasting.next() else {
            return self.not_pasted(id, "there is nowhere here to write it");
        };
        let what = drops::What::Picture { picture, dir, name };
        self.send_there(id, machine.host, what);
    }

    /// Say on a session's label why a picture was not pasted into it.
    fn not_pasted(&mut self, id: SessionId, why: &str) {
        if let Some(slot) = self.slot_mut(id) {
            slot.note = Some(problem_note(format!("not pasted: {why}")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::dictating::tests::workspace;
    use super::*;
    use crate::clipboard::Made;
    use std::{os::unix::fs::PermissionsExt, sync::Mutex};

    /// A run has one folder for pasted pictures, and the tests are all in
    /// one run: those that have it made take turns.
    static FOLDER_TURN: Mutex<()> = Mutex::new(());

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
            let file = ready(picture(bytes.clone(), kind), &dir, "pasted-1").unwrap();
            assert_eq!(file, dir.join(name));
            assert_eq!(std::fs::read(&file).unwrap(), bytes);
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
            // Its name goes to the other machine as it is.
            assert_eq!(remote::upload_name(&file), name);
        }
        // One that is not a picture after all leaves nothing behind.
        let before = std::fs::read_dir(&dir).unwrap().count();
        let broken = ready(picture(b"II*\0".to_vec(), "public.tiff"), &dir, "pasted-2");
        assert_eq!(broken, Err("it is broken, or not a picture".to_owned()));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), before);
        // One that cannot be written says so: its name is taken (and what
        // has it stays as it is), or the folder is gone.
        let other = || picture(b"\xff\xd8\xff another".to_vec(), "public.jpeg");
        for dir in [dir.clone(), dir.join("gone")] {
            let why = ready(other(), &dir, "pasted-1").unwrap_err();
            assert!(why.starts_with("it could not be written out here"), "{why}");
        }
        let kept = std::fs::read(dir.join("pasted-1.jpg")).unwrap();
        assert_eq!(kept, b"\xff\xd8\xff more");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_picture_has_a_number_and_the_folder_goes_with_the_run() {
        let _turn = FOLDER_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut pasting = Pasting {
            dir: None,
            count: 0,
        };
        let (dir, one) = pasting.next().unwrap();
        let (same, two) = pasting.next().unwrap();
        assert_eq!((one.as_str(), two.as_str()), ("pasted-1", "pasted-2"));
        assert_eq!(dir, same);
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        std::fs::write(dir.join("pasted-1.png"), b"x").unwrap();
        pasting.clean_up();
        assert!(!dir.exists());
        // (An update that could not be put in place goes on running.)
        let (dir, three) = pasting.next().unwrap();
        assert!(dir.is_dir() && three == "pasted-3");
        pasting.clean_up();
        assert!(!dir.exists());
    }

    /// What was read from a clipboard made up, in order.
    fn asked(board: &Made) -> Vec<String> {
        board.asked.borrow().clone()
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
        let _turn = FOLDER_TURN.lock().unwrap_or_else(|e| e.into_inner());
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
        let by = Instant::now() + Duration::from_secs(20);
        while w.slot(id).unwrap().coming.any() {
            assert!(Instant::now() < by, "nothing came of the pictures");
            thread::sleep(Duration::from_millis(10));
            w.pump();
        }
        let (text, problem) = said(&w).unwrap();
        assert!(problem && text.starts_with("not pasted: "), "{text}");
        let dir = w.pasting.dir.clone().unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        // What cannot be sent is said at once.
        w.paste_from(Win::Main, &Made::picture(b"no picture".to_vec()));
        let (text, _) = said(&w).unwrap();
        assert_eq!(text, "not pasted: it is not a picture that can be read");
        assert!(!w.slot(id).unwrap().coming.any());
        // Closed with one on its way, nothing is made of it.
        w.paste_from(Win::Main, &Made::picture(png()));
        w.remove(id);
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
        for why in [Refusal::Broken, Refusal::NotPicture] {
            assert_eq!(unmade_words(why), "it is broken, or not a picture");
        }
    }
}
