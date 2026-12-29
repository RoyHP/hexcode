//! A right click on a link in a terminal copies it, and a note by the pointer
//! says what was copied.
//!
//! What is a link to a click is one here too, and what is copied is where it
//! goes: the address, not the words it is under; the whole path of a file,
//! without the line after it. More than those can be copied, as nothing comes
//! of it but text the note shows: a path a program declared, and one that is
//! only written there, whose file is on another Mac, or gone, or still to come
//! (see [`crate::links::copied`] and [`crate::session::Session::written_path`]).
//!
//! It is done as the button goes down, and the program in the terminal is told
//! nothing of that click.

use super::*;

/// How long the note stays.
const SAID_FOR: Duration = Duration::from_millis(1800);
const MARK: &str = " \u{2713} Copied ";
/// What is around the words, in points, and how far from the pointer's row that ends.
const PAD: f32 = 5.0;
const CLEAR: f32 = 4.0;
/// How near to the terminal's edges it comes.
const EDGE: f32 = 4.0;
/// The fewest cells what was copied is shown in, whatever the window's width.
const LEAST: usize = 8;

/// What a right click copied, as the note by the pointer says it.
pub(super) struct Said {
    session: SessionId,
    copied: String,
    /// Where the pointer was.
    at: Vec2,
    until: Instant,
    label: Option<Label>,
    /// What is under the words.
    face: TileGpu,
}

/// The terminal a note is in: its middle and its size, how large a label is
/// drawn, and how large a point is.
#[derive(Clone, Copy)]
pub(super) struct Within {
    pub(super) center: Vec2,
    pub(super) size: Vec2,
    pub(super) label_scale: f32,
    pub(super) scale: f32,
}

impl Said {
    pub(super) fn new(session: SessionId, copied: String, at: Vec2, face: TileGpu) -> Self {
        Self {
            session,
            copied,
            at,
            until: Instant::now() + SAID_FOR,
            label: None,
            face,
        }
    }

    /// When the note goes, if it is still there: while it is new, and its session
    /// the one that is shown.
    pub(super) fn until(&self, shown: Option<SessionId>, now: Instant) -> Option<Instant> {
        (now < self.until && shown == Some(self.session)).then_some(self.until)
    }

    /// The glyphs it was drawn from have moved.
    pub(super) fn forget_label(&mut self) {
        self.label = None;
    }

    pub(super) fn draw(
        &mut self,
        term: &mut TermRenderer,
        gpu: &Gpu,
        scene: &Scene,
        encoder: &mut wgpu::CommandEncoder,
        within: Within,
    ) {
        let cell = term.cell_metrics();
        let across = (within.size.x - 2.0 * (PAD + EDGE) * within.scale)
            / (cell.width as f32 * within.label_scale);
        let (cells, cols, words) = cells_of(&self.copied, across as usize);
        if (self.label.as_ref()).is_some_and(|label| label.text == LabelKey::Tag(words.clone())) {
            return;
        }
        let grid = Grid {
            cols,
            rows: 1,
            cell_w: cell.width,
            cell_h: cell.height,
            pad: 0,
            top: 0,
        };
        self.label = Some(signs::note_label(
            term,
            gpu,
            scene,
            encoder,
            vec![cells],
            words,
            grid,
        ));
    }

    /// Where it lies, the words after what is under them: over the pointer, clear of
    /// what is pointed at, or under it where there is no room above; and never past
    /// the terminal's edges.
    pub(super) fn tiles(&self, within: Within) -> Option<[(&TileGpu, TileParams); 2]> {
        let label = self.label.as_ref()?;
        let words = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
            * within.label_scale;
        let size = words + 2.0 * (PAD * within.scale).round();
        let center = place(self.at, size, within).round().extend(0.0);
        let [r, g, b] = BUBBLE_FILL.map(|c| f32::from(c) / 255.0);
        let face = TileParams {
            radius: 7.0 * within.scale,
            border_color: [1.0, 1.0, 1.0, 0.2],
            border_width: within.scale.max(1.0),
            shadow: 0.8,
            icon: Icon::Blank,
            fill: [r, g, b, 1.0],
            ..TileParams::plain(center, size)
        };
        let words = TileParams::plain(center, words);
        Some([(&self.face, face), (&label.tile, words)])
    }

    /// What it says, once it has been drawn.
    #[cfg(test)]
    pub(super) fn words(&self) -> Option<&str> {
        match &self.label.as_ref()?.text {
            LabelKey::Tag(words) => Some(words),
            _ => None,
        }
    }
}

fn place(at: Vec2, size: Vec2, within: Within) -> Vec2 {
    let half = (within.size - size) / 2.0 - EDGE * within.scale;
    let (low, high) = (
        within.center - half.max(Vec2::ZERO),
        within.center + half.max(Vec2::ZERO),
    );
    // (Half a row, which is about as high as its words are, and half of it.)
    let row = size.y - 2.0 * PAD * within.scale;
    let away = (row + size.y) / 2.0 + CLEAR * within.scale;
    let above = at.y - away;
    let y = if above < low.y { at.y + away } else { above };
    Vec2::new(at.x, y).clamp(low, high)
}

/// The note in so many cells, and its words.
fn cells_of(copied: &str, across: usize) -> (Vec<Cell>, u16, String) {
    let mark = crate::session::text_cells(MARK);
    let room = across.min(200).saturating_sub(mark + 1).max(LEAST);
    let words = format!("{MARK}{} ", links::copied_note(copied, room));
    let (mut cells, cols) = labels::chip_cells(&words);
    for cell in cells.iter_mut().filter(|cell| usize::from(cell.x) < mark) {
        cell.fg = labels::RC_COLOR;
    }
    (cells, cols, words)
}

/// What a right click where the pointer is copies of a session's terminal, which has
/// been told where that is. A program that has the mouse keeps the click on words
/// that only look like a path: it may have a menu of its own there. Claude Code has
/// none, and Shift takes the click from any.
pub(super) fn wanted(slot: &Slot, shift: bool) -> Option<String> {
    if let Some(link) = slot.session.pointer_link() {
        return links::copied(&link.target);
    }
    let told = links::to_program(slot.session.wants_mouse(), shift) && !slot.is_claude();
    slot.session.written_path(!told)
}

impl Workspace {
    /// The right button went down in the focused terminal. Returns whether that was
    /// on something to copy, and has been seen to.
    pub(super) fn copy_link(&mut self) -> bool {
        let now = Instant::now();
        // The click that brings the window to the front copies nothing.
        let arriving = |at: Instant| now.duration_since(at) < mouse::FOCUS_GUARD;
        if self.focused_at.is_some_and(arriving) {
            return false;
        }
        self.link_under_pointer(true);
        let shift = self.mods.contains(Mods::SHIFT);
        let Some(slot) = self.active_slot_mut() else {
            return false;
        };
        slot.session.seek_at_press();
        let Some(copied) = wanted(slot, shift) else {
            return false;
        };
        let session = slot.session.id;
        let face = self.scene.create_button(&self.gpu);
        self.said = Some(Said::new(session, copied.clone(), self.mouse, face));
        self.clipboard_out = Some(copied);
        true
    }

    pub(super) fn said_tiles(&self) -> Option<[(&TileGpu, TileParams); 2]> {
        self.said.as_ref()?.tiles(self.said_within())
    }

    /// The focused terminal, as a note in it is placed.
    pub(super) fn said_within(&self) -> Within {
        let pose = self.active_pose();
        Within {
            center: Vec2::new(pose.x, pose.y),
            size: Vec2::new(self.layout.tile.0, self.layout.tile.1) * pose.scale,
            label_scale: self.layout.label_scale,
            scale: self.scale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::popout::Win;
    use crate::workspace::dictating::tests::{Alone, workspace};

    /// A folder with a file in it, and a session there whose program shows some
    /// text, takes the mouse if that says so, and writes out all it is sent.
    struct Desk {
        w: Alone,
        dir: PathBuf,
        to: wgpu::TextureView,
        id: SessionId,
        _target: wgpu::Texture,
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    const TEXT: &str = "read https://example.com/a/page now\\r\\n\
        \\033]8;;https://example.com/far\\033\\\\these words\\033]8;;\\033\\\\ too\\r\\n\
        in src/main.rs:42 and src/gone.rs:7 it is\\r\\n";

    impl Desk {
        fn new(name: &str, first: &str) -> Option<Self> {
            let mut w = workspace()?;
            let dir =
                std::env::temp_dir().join(format!("hexcode-copy-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("src")).unwrap();
            std::fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();
            let dir = dir.canonicalize().unwrap();
            let script = format!("stty raw -echo; printf '{first}{TEXT}'; exec cat -v");
            let argv = ["/bin/sh", "-c", &script].map(str::to_owned).to_vec();
            let cwd = Some(dir.clone());
            let id = w.spawn(Launch::Command { argv, cwd }).unwrap();
            let (target, to) = crate::headless::offscreen_target(w.gpu(), w.viewport);
            w.activate(id);
            let mut desk = Self {
                w,
                dir,
                to,
                id,
                _target: target,
            };
            desk.until("it is", Win::Main);
            Some(desk)
        }

        fn frame(&mut self) {
            self.w.pump();
            self.w.render(&self.to).unwrap();
        }

        /// Until something is written in the terminal.
        fn until(&mut self, text: &str, win: Win) {
            let began = Instant::now();
            while self.w.picture_spot(win, text).is_none() {
                assert!(began.elapsed() < Duration::from_secs(60), "no {text}");
                std::thread::sleep(Duration::from_millis(5));
                self.frame();
            }
        }

        /// A click of the right button on that text: what it copied.
        fn clicks(&mut self, win: Win, text: &str) -> Option<String> {
            let (x, y) = self.w.picture_spot(win, text).unwrap();
            self.w.mouse_move_in(win, x, y);
            self.w.mouse_button_in(win, MouseButton::Right, true);
            self.w.mouse_button_in(win, MouseButton::Right, false);
            self.w.take_clipboard()
        }

        fn copied_all(&mut self, win: Win) {
            let main = self.dir.join("src/main.rs");
            let main = main.to_str().unwrap().to_owned();
            for (text, wanted) in [
                ("example.com/a", Some("https://example.com/a/page")),
                ("these words", Some("https://example.com/far")),
                ("src/main.rs", Some(main.as_str())),
                (":42", Some(main.as_str())),
                ("now", None),
                ("too", None),
            ] {
                assert_eq!(self.clicks(win, text).as_deref(), wanted, "{text}");
            }
            // Nothing is opened by it.
            assert!(self.w.take_links().is_empty() && self.w.take_files().0.is_empty());
            assert!(!self.w.clicks.holding() && !self.w.selecting && !self.w.mouse_captured);
        }
    }

    #[test]
    fn a_right_click_on_a_link_copies_it_and_a_note_says_so_for_a_moment() {
        let Some(mut desk) = Desk::new("main", "") else {
            return;
        };
        desk.copied_all(Win::Main);
        // A path whose file is not there, as it is written.
        let gone = Some("src/gone.rs".to_owned());
        assert_eq!(desk.clicks(Win::Main, "src/gone.rs"), gone);
        // It is said by the pointer from the next frame on, over the terminal.
        desk.frame();
        let within = desk.w.said_within();
        let said = desk.w.said.as_ref().unwrap();
        assert_eq!(said.words(), Some(" \u{2713} Copied src/gone.rs "));
        let [(_, params), (_, words)] = desk.w.said_tiles().unwrap();
        assert!(params.size.cmpgt(words.size).all() && params.center == words.center);
        let at = params.center.truncate();
        assert!((at.y - desk.w.mouse.y).abs() < 2.0 * params.size.y);
        let reach = (within.size - params.size) / 2.0;
        assert!((at - within.center).abs().cmple(reach).all());
        // And is gone after a moment, or with the session.
        desk.w.said.as_mut().unwrap().until = Instant::now();
        desk.frame();
        assert!(desk.w.said.is_none() && desk.w.said_tiles().is_none());
        assert!(desk.clicks(Win::Main, "src/gone.rs").is_some());
        let argv = vec!["/bin/cat".to_owned()];
        let other = desk.w.spawn(Launch::Command { argv, cwd: None }).unwrap();
        desk.w.activate(other);
        desk.frame();
        assert!(desk.w.said.is_none());
        // The click that brings the window to the front copies nothing.
        desk.w.activate(desk.id);
        desk.frame();
        desk.w.focused_at = Some(Instant::now() + Duration::from_secs(60));
        assert_eq!(desk.clicks(Win::Main, "these words"), None);
    }

    #[test]
    fn a_program_that_has_the_mouse_hears_nothing_of_a_click_that_copied() {
        let Some(mut desk) = Desk::new("mouse", "\\033[?1000h\\033[?1006h") else {
            return;
        };
        desk.w.set_window_focused(true);
        desk.w.focused_at = None;
        let heard = |desk: &Desk| desk.w.picture_spot(Win::Main, "[<2;").is_some();
        for text in ["example.com/a", "these words", "src/main.rs"] {
            assert!(desk.clicks(Win::Main, text).is_some(), "{text}");
        }
        // Words that only look like a path are the program's, but with Shift.
        desk.w.set_mods(Mods::SHIFT);
        let gone = Some("src/gone.rs".to_owned());
        assert_eq!(desk.clicks(Win::Main, "src/gone.rs"), gone);
        desk.w.set_mods(Mods::empty());
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(5));
            desk.frame();
        }
        assert!(!heard(&desk));
        assert_eq!(desk.clicks(Win::Main, "src/gone.rs"), None);
        desk.until("[<2;", Win::Main);
    }

    #[test]
    fn a_sessions_own_window_copies_as_the_main_one_does() {
        let Some(mut desk) = Desk::new("own", "") else {
            return;
        };
        let argv = vec!["/bin/cat".to_owned()];
        desk.w.spawn(Launch::Command { argv, cwd: None }).unwrap();
        let (win, size) = (Win::Pop(desk.id), (1400, 900));
        assert!(desk.w.pop_out(desk.id, size, 2.0, 56.0).unwrap());
        let (_own, view) = crate::headless::offscreen_target(desk.w.gpu(), size);
        desk.w.render_popout(desk.id, &view).unwrap();
        desk.copied_all(win);
        assert!(desk.clicks(win, "src/gone.rs").is_some() && desk.w.said.is_none());
        let info = desk.w.render_popout(desk.id, &view).unwrap();
        assert!(
            info.deadline
                .is_some_and(|at| at <= Instant::now() + SAID_FOR)
        );
        let said = |desk: &Desk| desk.w.pops.said(desk.id);
        assert_eq!(
            said(&desk).as_deref(),
            Some(" \u{2713} Copied src/gone.rs ")
        );
        std::thread::sleep(SAID_FOR);
        desk.w.render_popout(desk.id, &view).unwrap();
        assert_eq!(said(&desk), None);
    }

    #[test]
    fn the_note_is_over_the_pointer_and_never_past_the_terminals_edges() {
        let within = Within {
            center: Vec2::new(500.0, 400.0),
            size: Vec2::new(800.0, 600.0),
            label_scale: 1.0,
            scale: 1.0,
        };
        let size = Vec2::new(200.0, 30.0);
        let place = |x: f32, y: f32| place(Vec2::new(x, y), size, within);
        assert_eq!(place(500.0, 400.0), Vec2::new(500.0, 371.0));
        // At the top it is under the pointer; at the sides it stays inside.
        assert_eq!(place(500.0, 110.0), Vec2::new(500.0, 139.0));
        assert_eq!(place(101.0, 690.0), Vec2::new(204.0, 661.0));
        assert_eq!(place(899.0, 690.0).x, 796.0);
        // One that is wider than the terminal is in the middle of it.
        let wide = super::place(Vec2::new(120.0, 400.0), Vec2::new(900.0, 20.0), within);
        assert_eq!(wide.x, 500.0);
    }

    #[test]
    fn the_note_fits_the_window() {
        let long = format!("/work/{}/main.rs", "deep/".repeat(60));
        for across in [0, 12, 30, 90, 400] {
            let (cells, cols, words) = cells_of(&long, across);
            assert_eq!(cells.len(), usize::from(cols));
            let least = crate::session::text_cells(MARK) + 1 + LEAST;
            assert!(usize::from(cols) <= across.clamp(least, 200), "{across}");
            assert!(words.ends_with("main.rs "), "{words}");
            // What it says is green, and what was copied is not.
            assert_eq!(cells[1].fg, labels::RC_COLOR);
            assert_eq!(cells[cells.len() - 2].fg, labels::LABEL_COLOR);
        }
    }
}
