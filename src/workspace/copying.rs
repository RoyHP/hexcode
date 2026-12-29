//! A right click on a link in a terminal copies it, and a note by the pointer
//! says what was copied.
//!
//! What is a link to a click is one here too, and what is copied is where it
//! goes: the address, not the words it is under; the whole path of a file,
//! without the line after it. More than those can be copied, as nothing comes
//! of it but text the note shows: a path a program declared, an address no click
//! opens, and a path that is only written there, whose file is on another Mac, or
//! gone, or still to come. All of a path is copied or nothing (see `links::copied`
//! and `links::find_written`).
//!
//! It is done as the button goes down, and the program in the terminal is told
//! nothing of that click.

use super::*;
use crate::links::Copying;

/// How long the note stays.
const SAID_FOR: Duration = Duration::from_millis(1800);
const MARK: &str = " \u{2713} Copied ";
const CUT_OFF: &str = " Not copied: part of this path may be cut off ";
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
    copied: Copying,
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
    pub(super) fn new(session: SessionId, copied: Copying, at: Vec2, face: TileGpu) -> Self {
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
fn cells_of(copied: &Copying, across: usize) -> (Vec<Cell>, u16, String) {
    let across = across.min(200);
    let (words, said, colour) = match copied {
        Copying::Text(text) => {
            let mark = crate::session::text_cells(MARK);
            let room = across.saturating_sub(mark + 1).max(LEAST);
            let words = format!("{MARK}{} ", links::copied_note(text, room));
            (words, mark, labels::RC_COLOR)
        }
        Copying::CutOff => {
            let words: String = CUT_OFF.chars().take(across.max(LEAST)).collect();
            let all = words.len();
            (words, all, labels::PROBLEM_COLOR)
        }
    };
    let (mut cells, cols) = labels::chip_cells(&words);
    for cell in cells.iter_mut().filter(|cell| usize::from(cell.x) < said) {
        cell.fg = colour;
    }
    (cells, cols, words)
}

/// The note in the corner about the link pointed at, in so many cells: where it goes,
/// if its text does not say, and what the right button does, where there is room.
pub(super) fn link_note(link: &links::Link, across: usize) -> Option<String> {
    const HINT: &str = "right-click to copy";
    let room = across.clamp(8, 200) - 2;
    let to = link.masked().then(|| links::note(&link.target, room));
    let hint = to
        .as_ref()
        .map_or(0, |to| crate::session::text_cells(to) + 3)
        + HINT.len()
        <= room;
    let copies = matches!(links::copied(&link.target), Some(Copying::Text(_)));
    match (to, hint && copies) {
        (Some(to), true) => Some(format!(" {to} \u{b7} {HINT} ")),
        (Some(to), false) => Some(format!(" {to} ")),
        (None, true) => Some(format!(" {HINT} ")),
        (None, false) => None,
    }
}

/// What a right click where the pointer is comes to in a session's terminal, which
/// has been told where that is. A program that has the mouse keeps the click on words
/// that are no link: it may have a menu of its own there. Claude Code has none, and
/// Shift takes the click from any.
pub(super) fn wanted(slot: &Slot, shift: bool) -> Option<Copying> {
    let session = &slot.session;
    if let Some(path) = session.declared_path() {
        return Some(Copying::Text(path));
    }
    if let Some(link) = session.pointer_link() {
        return links::copied(&link.target);
    }
    let told = links::to_program(session.wants_mouse(), shift) && !slot.is_claude();
    if told { None } else { session.written_there() }
}

impl Workspace {
    /// The right button went down in the focused terminal. Returns whether that was
    /// on something to copy, and has been seen to.
    pub(super) fn copy_link(&mut self) -> bool {
        // What the last one copied has been read.
        self.said = None;
        // The click that brings the window to the front copies nothing, and nor does
        // one while the left button is down on a link.
        let now = Instant::now();
        let arriving = |at: Instant| now.duration_since(at) < mouse::FOCUS_GUARD;
        if self.focused_at.is_some_and(arriving) || self.clicks.holding() {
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
        if let Copying::Text(text) = &copied {
            self.clipboard_out = Some(text.clone());
        }
        let face = self.scene.create_button(&self.gpu);
        self.said = Some(Said::new(session, copied, self.mouse, face));
        true
    }

    /// The note is gone with its time, its session, and whatever opens over it.
    pub(super) fn tend_said(&mut self, now: Instant) -> Option<Instant> {
        let covered = self.panel_open() || self.viewer_over(crate::popout::Win::Main);
        let until = (self.said.as_ref())
            .filter(|_| !covered)
            .and_then(|said| said.until(self.active, now));
        if until.is_none() {
            self.said = None;
        }
        until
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
        target: wgpu::Texture,
        to: wgpu::TextureView,
        id: SessionId,
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    const TEXT: &str = "read https://example.com/a/page now\\r\\n\
        \\033]8;;https://example.com/far\\033\\\\these words\\033]8;;\\033\\\\ too\\r\\n\
        \\033]8;;file://studio/work/plan.txt\\033\\\\src/main.rs\\033]8;;\\033\\\\ there\\r\\n\
        in ./src/main.rs:42 and src/gone.rs:7 it is\\r\\n";

    impl Desk {
        fn new(name: &str, first: &str) -> Option<Self> {
            let mut w = workspace()?;
            // (No snow, whatever day it is.)
            w.season.keep(None);
            w.options.config.pet = false;
            let dir = format!("hexcode-copy-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(dir);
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
            w.set_window_focused(true);
            w.focused_at = None;
            let mut desk = Self {
                w,
                dir,
                target,
                to,
                id,
            };
            desk.until("it is", Win::Main);
            Some(desk)
        }

        fn frame(&mut self) -> FrameInfo {
            self.w.pump();
            self.w.render(&self.to).unwrap()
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

        fn point(&mut self, win: Win, text: &str) {
            let (x, y) = self.w.picture_spot(win, text).unwrap();
            self.w.mouse_move_in(win, x, y);
        }

        /// A click of the right button on that text: what it copied.
        fn clicks(&mut self, win: Win, text: &str) -> Option<String> {
            self.point(win, text);
            self.w.mouse_button_in(win, MouseButton::Right, true);
            self.w.mouse_button_in(win, MouseButton::Right, false);
            self.w.take_clipboard()
        }

        /// The note there is, which stays now for as long as a test takes.
        fn said(&mut self) -> &mut Said {
            let w = &mut *self.w;
            let own = w.pops.said_mut(self.id);
            let said = own.or(w.said.as_mut()).unwrap();
            said.until = Instant::now() + Duration::from_secs(600);
            said
        }

        fn copied_all(&mut self, win: Win) {
            let main = self.dir.join("src/main.rs");
            let main = main.to_str().unwrap().to_owned();
            for (text, wanted) in [
                ("example.com/a", Some("https://example.com/a/page")),
                ("these words", Some("https://example.com/far")),
                // (Where a program says that goes, and not what the words are.)
                ("src/main.rs there", Some("/work/plan.txt")),
                ("./src/main.rs", Some(main.as_str())),
                (":42", Some(main.as_str())),
                ("src/gone.rs", Some("src/gone.rs")),
                ("now", None),
                ("too", None),
            ] {
                assert_eq!(self.clicks(win, text).as_deref(), wanted, "{text}");
            }
            // Nothing is opened by it, and nothing is under way.
            assert!(self.w.take_links().is_empty() && self.w.take_files().0.is_empty());
            assert!(!self.w.clicks.holding() && !self.w.selecting && !self.w.mouse_captured);
        }

        /// What the program was told of the mouse, once it has been told a mark.
        fn heard(&mut self, mark: &str) -> String {
            self.w.text_in(Win::Main, mark);
            self.until(mark, Win::Main);
            let text = self.w.slot(self.id).unwrap().session.text_near_end(400);
            let said = text.split("it is").nth(1).unwrap();
            said.split_whitespace().collect()
        }
    }

    /// Where two pictures of a window differ: the corners of all of it.
    fn differs(before: &[u8], after: &[u8], width: u32) -> Option<(Vec2, Vec2)> {
        let pixels = before.chunks(4).zip(after.chunks(4)).enumerate();
        let other = pixels.filter(|(_, (a, b))| a != b);
        let at =
            other.map(|(at, _)| Vec2::new((at as u32 % width) as f32, (at as u32 / width) as f32));
        at.fold(None, |all, at| {
            let (from, to) = all.unwrap_or((at, at));
            Some((from.min(at), to.max(at)))
        })
    }

    #[test]
    fn a_right_click_on_a_link_copies_it_and_a_note_says_so_for_a_moment() {
        let Some(mut desk) = Desk::new("main", "") else {
            return;
        };
        desk.copied_all(Win::Main);
        // One that copied nothing has the note of the last gone.
        assert!(desk.w.said.is_none());
        assert!(desk.clicks(Win::Main, "src/gone.rs").is_some());
        let said = " \u{2713} Copied src/gone.rs ";
        desk.said();
        desk.frame();
        assert_eq!(desk.said().words(), Some(said));
        // It is by the pointer, over the terminal.
        let within = desk.w.said_within();
        let [(_, face), (_, words)] = desk.w.said_tiles().unwrap();
        assert!(face.size.cmpgt(words.size).all() && face.center == words.center);
        let at = face.center.truncate();
        assert!((at.y - desk.w.mouse.y).abs() < 2.0 * face.size.y);
        let reach = (within.size - face.size) / 2.0;
        assert!((at - within.center).abs().cmple(reach).all());
        // And gone with its session, or under what opens over it.
        let argv = vec!["/bin/cat".to_owned()];
        let other = desk.w.spawn(Launch::Command { argv, cwd: None }).unwrap();
        desk.w.activate(other);
        desk.frame();
        assert!(desk.w.said.is_none());
        desk.w.activate(desk.id);
        desk.frame();
        assert!(desk.clicks(Win::Main, "src/gone.rs").is_some());
        desk.said();
        desk.w.settings_from_menu();
        desk.frame();
        assert!(desk.w.said.is_none());
    }

    #[test]
    fn the_note_is_seen_and_the_window_is_drawn_without_it_when_its_time_is_up() {
        let Some(mut desk) = Desk::new("seen", "") else {
            return;
        };
        let size = desk.w.viewport;
        let own = (1400, 900);
        for win in [Win::Main, Win::Pop(desk.id)] {
            let mut pop = None;
            if win != Win::Main {
                let argv = vec!["/bin/cat".to_owned()];
                desk.w.spawn(Launch::Command { argv, cwd: None }).unwrap();
                assert!(desk.w.pop_out(desk.id, own, 2.0, 56.0).unwrap());
                pop = Some(crate::headless::offscreen_target(desk.w.gpu(), own));
            }
            let draw = |desk: &mut Desk| match &pop {
                None => desk.frame(),
                Some((_, view)) => desk.w.render_popout(desk.id, view).unwrap(),
            };
            let picture = |desk: &Desk| {
                let target = pop.as_ref().map_or(&desk.target, |(target, _)| target);
                crate::gpu::read_texture(desk.w.gpu(), target).unwrap()
            };
            // The window comes to rest, with the pointer there already.
            desk.point(win, "src/gone.rs");
            let began = Instant::now();
            let mut before = Vec::new();
            loop {
                let still = !draw(&mut desk).animating;
                let now = picture(&desk);
                if still && now == before {
                    break;
                }
                assert!(began.elapsed() < Duration::from_secs(60), "never at rest");
                before = now;
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(desk.clicks(win, "src/gone.rs").is_some());
            let until = desk.said().until;
            draw(&mut desk);
            let width = if pop.is_some() { own.0 } else { size.0 };
            let (from, to) = differs(&before, &picture(&desk), width).expect("no note");
            let mouse = Vec2::from(desk.w.picture_spot(win, "src/gone.rs").unwrap());
            let near = to.x - from.x > 100.0 && to.y < mouse.y && from.y > mouse.y - 100.0;
            assert!(near, "{win:?}: {from} to {to}, and the pointer at {mouse}");
            // It asks to be drawn again when that is over, and is gone then.
            let ends = Instant::now() + Duration::from_millis(400);
            desk.said().until = ends;
            let info = draw(&mut desk);
            assert!(ends < until && info.deadline.is_some_and(|at| at <= ends));
            std::thread::sleep(ends.saturating_duration_since(Instant::now()));
            draw(&mut desk);
            assert!(desk.w.said.is_none() && desk.w.pops.said_mut(desk.id).is_none());
            assert_eq!(differs(&before, &picture(&desk), width), None);
        }
    }

    #[test]
    fn a_program_that_has_the_mouse_hears_nothing_of_a_click_that_copied() {
        let Some(mut desk) = Desk::new("mouse", "\\033[?1000h\\033[?1006h") else {
            return;
        };
        for text in ["example.com/a", "these words", "./src/main.rs"] {
            assert!(desk.clicks(Win::Main, text).is_some(), "{text}");
        }
        // What is no link is the program's, but with Shift.
        desk.w.set_mods(Mods::SHIFT);
        assert!(desk.clicks(Win::Main, "src/gone.rs").is_some());
        desk.w.set_mods(Mods::empty());
        assert_eq!(desk.heard("ONE"), "ONE");
        assert_eq!(desk.clicks(Win::Main, "src/gone.rs"), None);
        let heard = desk.heard("TWO");
        assert_eq!(heard.matches("[<2;").count(), 2, "{heard}");
    }

    #[test]
    fn a_program_hears_of_the_buttons_it_was_told_of_and_of_no_other() {
        let Some(mut desk) = Desk::new("buttons", "\\033[?1000h\\033[?1006h") else {
            return;
        };
        let (left, right) = (MouseButton::Left, MouseButton::Right);
        // The right one goes down on a link, and the left one beside it.
        desk.point(Win::Main, "example.com/a");
        desk.w.mouse_button(right, true);
        assert!(desk.w.take_clipboard().is_some());
        desk.point(Win::Main, "now");
        desk.w.mouse_button(left, true);
        desk.w.mouse_button(right, false);
        desk.w.mouse_button(left, false);
        let heard = desk.heard("ONE");
        assert_eq!(heard.matches("[<").count(), 2, "{heard}");
        assert_eq!(heard.matches("[<0;").count(), 2, "{heard}");
        // Both beside it: each is told of when it goes down and when it comes up.
        desk.w.mouse_button(left, true);
        desk.w.mouse_button(right, true);
        desk.w.mouse_button(left, false);
        assert!(desk.w.mouse_captured);
        desk.w.mouse_button(right, false);
        assert!(!desk.w.mouse_captured);
        let heard = desk.heard("TWO").replace(&heard, "");
        for told in ["[<0;", "[<2;"] {
            assert_eq!(heard.matches(told).count(), 2, "{heard}");
        }
        // The left one is down on a link: the right one copies nothing, and the
        // link is opened as ever.
        desk.point(Win::Main, "example.com/a");
        desk.w.mouse_button(left, true);
        desk.w.mouse_button(right, true);
        assert_eq!(desk.w.take_clipboard(), None);
        desk.w.mouse_button(right, false);
        desk.w.mouse_button(left, false);
        assert_eq!(desk.w.take_links().len(), 1);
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
        desk.said();
        desk.w.render_popout(desk.id, &view).unwrap();
        assert_eq!(desk.said().words(), Some(" \u{2713} Copied src/gone.rs "));
    }

    #[test]
    fn the_click_that_brings_a_window_to_the_front_copies_nothing() {
        let Some(mut desk) = Desk::new("front", "") else {
            return;
        };
        let soon = Some(Instant::now() + Duration::from_secs(600));
        desk.w.focused_at = soon;
        assert_eq!(desk.clicks(Win::Main, "these words"), None);
        let argv = vec!["/bin/cat".to_owned()];
        desk.w.spawn(Launch::Command { argv, cwd: None }).unwrap();
        let (win, size) = (Win::Pop(desk.id), (1400, 900));
        assert!(desk.w.pop_out(desk.id, size, 2.0, 56.0).unwrap());
        let (_own, view) = crate::headless::offscreen_target(desk.w.gpu(), size);
        desk.w.render_popout(desk.id, &view).unwrap();
        desk.w.pops.focused_at(desk.id, soon);
        assert_eq!(desk.clicks(win, "these words"), None);
        desk.w.pops.focused_at(desk.id, None);
        assert!(desk.clicks(win, "these words").is_some());
    }

    #[test]
    fn pointing_at_a_link_says_that_it_can_be_copied_where_there_is_room() {
        let link = |target: &str, shown: &str| links::Link {
            target: target.to_owned(),
            spans: Vec::new(),
            shown: shown.to_owned(),
        };
        let far = link("https://example.com/far", "these words");
        let said = |link: &links::Link, across| link_note(link, across);
        let hint = Some(" https://example.com/far \u{b7} right-click to copy ".to_owned());
        assert_eq!(said(&far, 80), hint);
        assert_eq!(said(&far, 47), hint);
        // Where it goes is said before that.
        let to = Some(" https://example.com/far ".to_owned());
        assert_eq!(said(&far, 46), to);
        let plain = link("https://example.com/far", "https://example.com/far");
        let hint = Some(" right-click to copy ".to_owned());
        assert_eq!(said(&plain, 80), hint);
        assert_eq!(said(&plain, 21), hint);
        assert_eq!(said(&plain, 20), None);
        // Not of one that copies nothing.
        let odd = link("mailto:?subject=Hi", "mailto:?subject=Hi");
        assert_eq!(said(&odd, 80), None);
        let rows = ["shots/tag-under".to_owned(), "the-window.png".to_owned()];
        let path = crate::pictures::gaps::joined(&rows, true, "(3KB)");
        let cut_off = link(&crate::pictures::to_target(&path), "shots/tag-under");
        assert_eq!(said(&cut_off, 80), None);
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
    fn the_note_fits_the_window_and_is_drawn_anew_at_another_scale() {
        let long = format!("/work/{}main.rs", "deep/".repeat(60));
        for across in [0, 12, 30, 90, 400] {
            let (cells, cols, words) = cells_of(&Copying::Text(long.clone()), across);
            assert_eq!(cells.len(), usize::from(cols));
            let least = crate::session::text_cells(MARK) + 1 + LEAST;
            assert!(usize::from(cols) <= across.clamp(least, 200), "{across}");
            assert!(words.ends_with(".rs "), "{words}");
            // What it says is green, and what was copied is not.
            assert_eq!(cells[1].fg, labels::RC_COLOR);
            assert_eq!(cells[cells.len() - 2].fg, labels::LABEL_COLOR);
            let (cells, cols, _) = cells_of(&Copying::CutOff, across);
            assert!(usize::from(cols) <= across.max(LEAST));
            assert!(cells.iter().all(|cell| cell.fg == labels::PROBLEM_COLOR));
        }
        let Some(mut desk) = Desk::new("scale", "") else {
            return;
        };
        assert!(desk.clicks(Win::Main, "these words").is_some());
        desk.said();
        desk.frame();
        let cells = |w: &Workspace| {
            let label = w.said.as_ref().unwrap().label.as_ref().unwrap();
            assert_eq!(label.surface.grid().cell_h, w.term.cell_metrics().height);
            label.surface.height()
        };
        let before = cells(&desk.w);
        let scale = if desk.w.scale > 1.5 { 1.0 } else { 2.0 };
        let (size, inset) = (desk.w.viewport, desk.w.top_inset);
        desk.w.set_viewport(size, scale, inset).unwrap();
        desk.frame();
        assert_ne!(cells(&desk.w), before);
    }
}
