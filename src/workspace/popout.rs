//! Sessions in windows of their own, as the workspace keeps and draws
//! them (see `popout` for the idea, and for what of it needs no window).
//!
//! A session that is popped out keeps everything it is: its program, its
//! status, its place in the stack. What changes is where it is drawn. Its
//! terminal gets a grid fitted to its own window and a picture of its own
//! there, drawn with fonts loaded for that window's display, which may
//! have pixels of another size than the main window's. The picture the
//! main window has of it is left as it was, and shown set back in the
//! stack; nothing is drawn into that one again until the session comes
//! back.
//!
//! Each window has a frame of its own. The main window's frame does all
//! it ever did, and leaves the picture of a popped-out session alone; the
//! frame of a session's own window brings that session's picture up to
//! date as it prints, sees to what only time changes about it (its bar
//! drawing back, a note that has been up long enough), and draws nothing
//! else. So either window can be out of sight, or closed to the Dock,
//! and the other is none the worse; and neither is drawn for what only
//! the other shows.
//!
//! What a session's own window shows around the terminal: one bar across
//! the top in the colour of its status, the session's label in the title
//! bar's row, the tag for the prompts under it, and over it whatever the
//! main window would lay over it (the sign of no connection, what holds
//! typing back, the prompt picker, the session's options: `options`).
//! The find bar is there too, in the terminal's top right (`find`). None
//! of the winter things, and no pet.
//!
//! The pointer, the keyboard, what is selected and what is held are kept
//! for each window apart: a press in one is never finished in another.

use super::*;
use crate::links::Copying;
use crate::popout::{self, Bar, KeyRoute, Order, Place, Seats, Stop, Win};

mod buttons;
mod find;
mod options;

use find::PopFind;

/// How much the preview of a session that is in a window of its own is
/// set back in the stack.
const POPPED_DIM: f32 = 0.62;
/// How far the title in a session's own window is set back while another
/// window has the keyboard.
const UNFOCUSED_DIM: f32 = 0.4;
/// The edge of the terminal there, with the keyboard and without.
const EDGE: (f32, f32) = (0.34, 0.13);

/// What the pointer is over in a session's own window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PopHover {
    None,
    /// The tag under the terminal that opens the prompts, and the one
    /// after it that opens the session's options.
    Tag,
    OptionsTag,
    /// The tag after those, which starts and stops dictation.
    DictateTag,
    /// What holds typing back, and the button in it.
    Guard,
    GuardButton,
    /// The find bar: its field or one of its buttons.
    Find(search::Part),
}

/// Some words and what they are written on: how that is drawn, the words,
/// and how they are.
type Written<'a> = (TileParams, &'a Label, TileParams);

/// What a session's own window shows of the session besides what it
/// prints: when this changes, the window is drawn again.
#[derive(Clone, Debug, PartialEq)]
struct Face {
    text: LabelText,
    status: Status,
    expiry: Option<Instant>,
    on_agents: bool,
    offline: bool,
    unlinked: Option<Vec<String>>,
    billing: Vec<String>,
    guarded: bool,
    exited: bool,
    waiting: usize,
}

/// A session's own window, as the workspace keeps it.
pub(super) struct PopOut {
    session: SessionId,
    viewport: (u32, u32),
    scale: f32,
    top_inset: f32,
    /// Fonts and glyphs for this window's display.
    term: TermRenderer,
    /// The settings name another font: the ones here are out of date.
    refont: bool,
    place: Place,
    /// The terminal's picture at this window's grid, and what draws it.
    surface: TermSurface,
    tile: TileGpu,
    /// The bar across the top: what is left of it, the line under that,
    /// and the faint line that shows how long it was.
    bar: [TileGpu; 3],
    title: Option<Label>,
    tag: Option<Label>,
    waiting: Option<Label>,
    link_note: Option<Label>,
    /// What a right click on a link here copied, said for a moment.
    said: Option<copying::Said>,
    /// What lies over the terminal: the sign of no connection with its
    /// line, the line about billing, and what holds typing back.
    unlinked: TileGpu,
    unlinked_note: Option<Label>,
    unlinked_face: TileGpu,
    billing_note: Option<Label>,
    billing_face: TileGpu,
    guard_note: Option<Label>,
    guard_face: TileGpu,
    guard_button: TileGpu,
    /// The prompt picker, while it is open here, and its picture.
    prompts: Option<Picker>,
    /// The session's options, while they are open here. They are drawn
    /// in the picker's picture: only one of the two is ever open.
    options: Option<SessionOptions>,
    options_tag: Option<Label>,
    /// The tag that starts and stops dictation, and whether it was drawn
    /// lit; and the panel of a dictation that is on here (see
    /// `dictating`).
    dictate_tag: Option<(Label, bool)>,
    dictation: dictating::Picture,
    /// The find bar, while it is open here, and the keys that went down
    /// in it.
    find: Option<PopFind>,
    find_held: Vec<Key>,
    panel: Option<LauncherGpu>,
    panel_dirty: bool,
    backdrop: TileGpu,
    /// The sign on its preview in the main window's stack.
    sign: TileGpu,
    mouse: Vec2,
    mouse_inside: bool,
    mods: Mods,
    /// A press went to the session's program and its release is owed;
    /// the buttons of those presses; a drag is selecting text.
    captured: bool,
    held: Vec<MouseButton>,
    selecting: bool,
    clicks: links::Clicks,
    hover: PopHover,
    scroll_accum: f32,
    aside_accum: f32,
    /// The key whose press closed the picker, or let typing through:
    /// what is left of that press is nobody's.
    swallow: Option<Key>,
    title_press: Option<(Instant, Vec2)>,
    title_double_click: bool,
    focused: bool,
    focused_at: Option<Instant>,
    visible: bool,
    /// A file whose path was clicked here, and when it is to be opened.
    file_pending: Option<(links::FileTarget, Instant)>,
    /// Something it shows has changed since it was last drawn.
    redraw: bool,
    face: Option<Face>,
    last: Option<(FrameInfo, Instant)>,
    /// What the bar showed when last drawn, for diagnostics.
    shown: Bar,
}

/// The sessions that are in windows of their own, and what goes with
/// them.
pub(super) struct Pops {
    list: Vec<PopOut>,
    /// What is asked of whoever keeps the windows, in the order asked.
    orders: Vec<Order>,
    /// The button under a preview's close button that pops its session
    /// out, or brings it back. It is drawn whenever that close button is.
    button: TileGpu,
    /// The close button that waits for its second press, what it says
    /// beside itself (and the glyphs that was drawn from), and the button
    /// of a session the mouse went down on and has not yet been let go.
    armed: popout::Armed,
    armed_note: Option<(Label, u64)>,
    pressed: Option<Hover>,
    /// The session whose preview was drawn with the pointer on it in the
    /// main window's last picture, its buttons with it: they show only
    /// under the pointer, and take a press only once they have been seen.
    seen: std::cell::Cell<Option<SessionId>>,
    /// The preview of a session that is out, pressed before it was seen
    /// so: letting go there does nothing (see `popout::click_waits`).
    cold: Option<SessionId>,
    /// Something done in a session's own window changed what the main
    /// window shows.
    main_stale: bool,
    /// Something happened that may have changed what a session's own
    /// window says of it: looked into when the windows are next seen to
    /// (`take_redraws`), and not on every turn of the event loop.
    faces_stale: bool,
    /// The key of a shortcut that moved the keyboard to another window
    /// and may still be down.
    held: popout::Held,
    /// Cmd+W has just brought a session back: see `popout::Back`. And
    /// which session.
    back: popout::Back,
    back_was: Option<SessionId>,
    /// When a session last came back from a window of its own, or went
    /// with it.
    left_at: Option<Instant>,
    /// What is typed in a session's own window is dropped for a moment:
    /// the session whose window had the keyboard has just gone.
    quiet: popout::Quiet,
    /// What the main window says where a session would be, when every
    /// session is in a window of its own; and the state of the glyphs it
    /// was drawn from.
    away: Option<(Label, u64)>,
}

/// What the main window says then: why there is nothing there, and how
/// to have something there again.
const AWAY: [&str; 2] = [
    "Every session is in a window of its own.",
    "Click one in the stack to go to it; close its window to have it back here.",
];

impl Pops {
    pub(super) fn new(scene: &Scene, gpu: &Gpu) -> Self {
        Self {
            list: Vec::new(),
            orders: Vec::new(),
            button: scene.create_button(gpu),
            armed: popout::Armed::default(),
            armed_note: None,
            pressed: None,
            seen: std::cell::Cell::new(None),
            cold: None,
            main_stale: false,
            faces_stale: false,
            held: popout::Held::default(),
            back: popout::Back::default(),
            back_was: None,
            left_at: None,
            quiet: None,
            away: None,
        }
    }

    /// Whether a session is in a window of its own.
    pub(super) fn has(&self, id: SessionId) -> bool {
        self.list.iter().any(|pop| pop.session == id)
    }

    pub(super) fn len(&self) -> usize {
        self.list.len()
    }

    /// The note of a right click in a session's own window.
    #[cfg(test)]
    pub(super) fn said_mut(&mut self, id: SessionId) -> Option<&mut copying::Said> {
        self.get_mut(id)?.said.as_mut()
    }

    /// Say when a session's own window came to the front.
    #[cfg(test)]
    pub(super) fn focused_at(&mut self, id: SessionId, at: Option<Instant>) {
        self.get_mut(id).unwrap().focused_at = at;
    }

    fn get(&self, id: SessionId) -> Option<&PopOut> {
        self.list.iter().find(|pop| pop.session == id)
    }

    fn get_mut(&mut self, id: SessionId) -> Option<&mut PopOut> {
        self.list.iter_mut().find(|pop| pop.session == id)
    }

    /// Whether a session's own window can be seen; None if it has none.
    pub(super) fn visible(&self, id: SessionId) -> Option<bool> {
        self.get(id).map(|pop| pop.visible)
    }

    /// Every window is to be drawn again, the main one too: what is in
    /// them all has changed (another theme).
    pub(super) fn redraw_all(&mut self) {
        self.main_stale = true;
        for pop in &mut self.list {
            pop.redraw = true;
        }
    }

    /// As if a session's own window had been drawn as it is now; and
    /// whether it is to be drawn again.
    #[cfg(test)]
    pub(super) fn drawn_for_test(&mut self, id: SessionId) {
        for pop in self.list.iter_mut().filter(|pop| pop.session == id) {
            pop.redraw = false;
        }
    }

    #[cfg(test)]
    pub(super) fn redraws(&self, id: SessionId) -> bool {
        self.list.iter().any(|pop| pop.session == id && pop.redraw)
    }

    /// The session in the window that has the keyboard, if that is one of these.
    pub(super) fn with_the_keyboard(&self) -> Option<SessionId> {
        let pop = self.list.iter().find(|pop| pop.focused)?;
        Some(pop.session)
    }

    /// Whether a session's own window has the keyboard.
    pub(super) fn focused(&self, id: SessionId) -> bool {
        self.get(id).is_some_and(|pop| pop.focused)
    }

    /// Whether what is typed in a session's own window goes to its
    /// session: the window has the keyboard, and no picker, options or
    /// find bar there takes it.
    pub(super) fn takes_typing(&self, id: SessionId) -> bool {
        self.get(id).is_some_and(|pop| {
            pop.focused && pop.prompts.is_none() && pop.options.is_none() && pop.find.is_none()
        })
    }

    /// Where the terminal's picture is in a session's own window: its
    /// top left corner, in the window's pixels.
    pub(super) fn term_corner(&self, id: SessionId) -> Option<Vec2> {
        let pop = self.get(id)?;
        Some(pop.center() - pop.tile_size() / 2.0)
    }

    /// A session's own window as the picture viewer draws over it.
    pub(super) fn canvas(&self, id: SessionId) -> Option<viewer::Canvas> {
        let pop = self.get(id)?;
        Some(viewer::Canvas {
            win: Win::Pop(id),
            viewport: pop.viewport,
            scale: pop.scale,
            top_inset: pop.top_inset,
        })
    }

    /// Where the pointer is in a session's own window, in its pixels.
    pub(super) fn pointer(&self, id: SessionId) -> Option<Vec2> {
        self.get(id).map(|pop| pop.mouse)
    }

    /// What is left of a key's press in a session's own window is
    /// nobody's: the press closed something there.
    pub(super) fn swallow(&mut self, id: SessionId, key: Key) {
        if let Some(pop) = self.get_mut(id) {
            pop.swallow = Some(key);
        }
    }

    /// The scale of the display a session's own window is on.
    pub(super) fn scale_of(&self, id: SessionId) -> Option<f32> {
        self.get(id).map(|pop| pop.scale)
    }

    /// How large the terminal's picture is in a session's own window.
    pub(super) fn term_size(&self, id: SessionId) -> Option<Vec2> {
        self.get(id).map(PopOut::tile_size)
    }

    /// What `dump` says of dictation in a session's own window: where its
    /// tag for it is (`live`: whether that is lit as things are now), and
    /// the panel of one that is on there.
    pub(super) fn describe_dictation(
        &self,
        id: SessionId,
        live: bool,
        shown: Option<&dictating::Shown>,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        let Some(pop) = self.get(id) else {
            return lines;
        };
        let s = pop.scale;
        if let Some((tag, params)) = pop.dictate_tag_params() {
            let said = match &tag.text {
                LabelKey::Tag(text) => text.as_str(),
                _ => "",
            };
            let drawn = pop
                .dictate_tag
                .as_ref()
                .is_some_and(|(_, lit)| *lit == live);
            lines.push(format!(
                "dictation button: {said:?} at={:.0},{:.0} size={:.0}x{:.0} in session {id}'s own window{}",
                (params.center.x - params.size.x / 2.0) / s,
                (params.center.y - params.size.y / 2.0) / s,
                params.size.x / s,
                params.size.y / s,
                if drawn { "" } else { " (as last drawn)" }
            ));
        }
        if let Some(shown) = shown {
            let said = pop.dictation.describe(shown, pop.term.cell_metrics());
            lines.push(format!(
                "dictation panel: {said} in session {id}'s own window"
            ));
        }
        lines
    }

    /// A session's own window, if it has one, is to be drawn again: what
    /// its session shows has changed.
    pub(super) fn touch(&mut self, id: SessionId) {
        if let Some(pop) = self.get_mut(id) {
            pop.redraw = true;
        }
    }

    /// A session has printed something (`changed`), or changed what its
    /// label shows of its title (`retitled`); `hidden` is whether its
    /// preview is out of sight in the main window. Its own window, if it
    /// has one, is to be drawn again. Returns whether the main window is.
    pub(super) fn output(
        &mut self,
        id: SessionId,
        changed: bool,
        retitled: bool,
        hidden: bool,
    ) -> bool {
        let pop = self.get_mut(id);
        let draws = popout::output_draws(changed, retitled, hidden, pop.is_some());
        if let Some(pop) = pop.filter(|_| draws.pop) {
            pop.redraw = true;
        }
        draws.main
    }

    /// The session's own window, if it has one, is no longer wanted.
    pub(super) fn close(&mut self, id: SessionId) -> Option<PopOut> {
        let at = self.list.iter().position(|pop| pop.session == id)?;
        self.orders.push(Order::Close(id));
        self.main_stale = true;
        self.left_at = Some(Instant::now());
        Some(self.list.remove(at))
    }

    pub(super) fn raise(&mut self, win: Win) {
        self.orders.push(Order::Raise(win));
    }

    /// Ask something of whoever keeps the windows, once.
    pub(super) fn ask(&mut self, order: Order) {
        if !self.orders.contains(&order) {
            self.orders.push(order);
        }
    }

    /// The main window is to be drawn again.
    pub(super) fn main_is_stale(&mut self) {
        self.main_stale = true;
    }

    /// Something happened that the windows may have to say: a session
    /// reported something, or something was done in a window.
    pub(super) fn news(&mut self) {
        self.faces_stale = true;
    }

    /// Whether a key that did something just now is the rest of a
    /// shortcut that moved the keyboard between windows: see `Held`.
    pub(super) fn held_drops(&mut self, input: &KeyInput) -> bool {
        let up = input.action == KeyAction::Release;
        self.held.drops(input.key, up, Instant::now())
    }

    /// How much has been asked of whoever keeps the windows: more after
    /// a key than before it means the key moved a window.
    pub(super) fn asked(&self) -> usize {
        self.orders.len()
    }

    /// A key was seen to: if it went down and a window was opened,
    /// closed or brought forward for it, it does nothing more in any
    /// window until it has come up.
    pub(super) fn key_done(&mut self, input: &KeyInput, asked_before: usize) {
        if input.action == KeyAction::Press
            && self.orders.len() > asked_before
            && !is_modifier(input.key)
        {
            // Where the keyboard goes for it: the window brought forward
            // last, or the one that is to open.
            let to = self.orders[asked_before..]
                .iter()
                .rev()
                .find_map(|order| match order {
                    Order::Raise(win) => Some(*win),
                    Order::Open(id) => Some(Win::Pop(*id)),
                    Order::OpenAdjutant { .. } => Some(Win::Adjutant),
                    Order::Close(_) | Order::CloseAdjutant => None,
                });
            self.held.moved(input.key, to, Instant::now());
        }
    }

    /// A key closed the About screen, which is none of these windows: held,
    /// it does nothing in the one that has the keyboard next.
    pub(super) fn about_closed_by(&mut self, key: Key) {
        let now = Instant::now();
        self.held.moved(key, None, now);
        if key == Key::W {
            self.back.came(now);
        }
    }

    /// The window `from` says Cmd is down, or no longer.
    pub(super) fn cmd(&mut self, from: Win, mods: Mods) {
        self.held.cmd(from, mods.contains(Mods::SUPER));
    }

    /// The session Cmd+W brought back last.
    pub(super) fn back_was(&self) -> Option<SessionId> {
        self.back_was
    }

    /// Whether a key in the main window is the second Cmd+W of two, the
    /// first of which brought a session back; or, `exited` being whether
    /// that session's program has ended, the Enter or Escape that would
    /// dismiss what is left of it: see `popout::Back`.
    pub(super) fn back_drops(&mut self, input: &KeyInput, exited: bool) -> bool {
        if input.action != KeyAction::Press {
            return false;
        }
        let cmd = input.mods.contains(Mods::SUPER);
        let again = popout::undoes_coming_back(input.key, cmd, exited);
        self.back
            .drops(again, is_modifier(input.key), Instant::now())
    }

    /// How long ago a session last came back from a window of its own.
    pub(super) fn back_ago(&self) -> Option<Duration> {
        self.left_at.map(|at| at.elapsed())
    }

    /// The main window's picture is being put together: no preview is
    /// in it yet with the pointer on it.
    pub(super) fn button_begins(&self) {
        self.seen.set(None);
    }

    /// The fonts the windows draw with are out of date.
    pub(super) fn refont(&mut self) {
        self.away = None;
        self.armed_note = None;
        for pop in &mut self.list {
            pop.refont = true;
            pop.redraw = true;
        }
    }

    /// The button that pops a session out.
    pub(super) fn button(&self) -> &TileGpu {
        &self.button
    }

    /// The sign on a popped-out session's preview.
    pub(super) fn sign(&self, id: SessionId) -> Option<&TileGpu> {
        self.get(id).map(|pop| &pop.sign)
    }
}

/// A chip of text in a picture of its own: one row, in `fg` on `face`
/// (or on nothing).
fn chip_label(
    term: &mut TermRenderer,
    gpu: &Gpu,
    scene: &Scene,
    encoder: &mut wgpu::CommandEncoder,
    text: &str,
    fg: [u8; 3],
    face: Option<[u8; 3]>,
) -> Label {
    let cell = term.cell_metrics();
    let mut x = 0;
    let mut cells = Vec::new();
    for c in text.chars() {
        let width = char_cells(c);
        cells.push(Cell {
            x,
            text: if c == ' ' {
                CellText::None
            } else {
                CellText::Char(c)
            },
            fg,
            bg: face,
            flags: if width == 2 { cell_flags::WIDE } else { 0 },
            underline: UnderlineStyle::None,
            underline_color: fg,
        });
        x += width;
    }
    let grid = Grid {
        cols: x.max(1),
        rows: 1,
        cell_w: cell.width,
        cell_h: cell.height,
        pad: 0,
        top: 0,
    };
    note_label(
        term,
        gpu,
        scene,
        encoder,
        vec![cells],
        text.to_owned(),
        grid,
    )
}

/// Lines of text in a picture of their own, each in the middle of its
/// row.
fn lines_label(
    term: &mut TermRenderer,
    gpu: &Gpu,
    scene: &Scene,
    encoder: &mut wgpu::CommandEncoder,
    lines: &[&str],
    fg: [u8; 3],
) -> Label {
    let cell = term.cell_metrics();
    let cols = lines
        .iter()
        .map(|line| crate::session::text_cells(line))
        .max()
        .unwrap_or(1)
        .max(1);
    let rows = lines
        .iter()
        .map(|line| {
            let mut x = ((cols - crate::session::text_cells(line)) / 2) as u16;
            let mut cells = Vec::new();
            for c in line.chars() {
                let width = char_cells(c);
                if c != ' ' {
                    cells.push(Cell {
                        x,
                        text: CellText::Char(c),
                        fg,
                        bg: None,
                        flags: if width == 2 { cell_flags::WIDE } else { 0 },
                        underline: UnderlineStyle::None,
                        underline_color: fg,
                    });
                }
                x += width;
            }
            cells
        })
        .collect();
    let grid = Grid {
        cols: cols as u16,
        rows: lines.len() as u16,
        cell_w: cell.width,
        cell_h: cell.height,
        pad: 0,
        top: 0,
    };
    note_label(term, gpu, scene, encoder, rows, lines.join(" / "), grid)
}

/// What the drawing of one frame of a session's own window is given.
/// A session's label and the count of others waiting, as they go on a
/// title line of `line` cells in its own window: the label with whatever
/// has to give way taken out of it or cut short beforehand, and the
/// count's words, empty if it is not said. (A label laid out for the main
/// window lets the percentage go before it cuts the title below a line's
/// worth; here, where the line is the only one there is, the title is
/// cut first.)
fn title_text(mut text: LabelText, waiting: usize, line: usize) -> (LabelText, String) {
    use crate::session::text_cells;
    let words = popout::waiting_words(waiting);
    // What the label keeps to the right of name and title whatever
    // happens, counted as the label counts it: the chip of another
    // machine before them; and after them what is being paid (in short),
    // the percentage, and three cells before each.
    let chip = text.chip.as_ref().map_or(0, |(machine, doing, _)| {
        text_cells(machine) + doing.map_or(0, |doing| text_cells(doing) + 1) + 3
    });
    let paid = text
        .paid
        .as_ref()
        .map_or(0, |(_, short)| text_cells(short) + 3);
    let meter = text.meter().map_or(0, |(meter, _)| text_cells(&meter) + 3);
    let fixed = chip + paid + meter;
    let left = text_cells(&text.name) + text.title.as_ref().map_or(0, |t| text_cells(t) + 3);
    let details: Vec<usize> = text.details.iter().map(|d| text_cells(d)).collect();
    let plan = popout::title_line(line, left, fixed, text_cells(&words), &details);
    match plan.detail {
        Some(first) => drop(text.details.drain(..first)),
        None => text.details.clear(),
    }
    if let Some(cells) = plan.cut {
        // What the percentage is of is said only beside a whole title.
        text.cap = None;
        cut_title(&mut text, cells);
    }
    (text, if plan.count { words } else { String::new() })
}

/// Cut a label's name and title to `cells` cells between them, with an
/// ellipsis where it was cut: the title first, and the name only when
/// there is no room for a title at all.
fn cut_title(text: &mut LabelText, cells: usize) {
    use crate::session::{char_cells, text_cells};
    let cut = |words: &str, room: usize| -> String {
        let mut out = String::new();
        let mut used = 1;
        for c in words.chars() {
            used += usize::from(char_cells(c));
            if used > room {
                break;
            }
            out.push(c);
        }
        format!("{}…", out.trim_end())
    };
    let name = text_cells(&text.name);
    match &text.title {
        Some(title) if cells >= name + 3 + 2 => {
            if name + 3 + text_cells(title) > cells {
                text.title = Some(cut(title, cells - name - 3));
            }
        }
        _ => {
            text.title = None;
            if name > cells {
                text.name = cut(&text.name, cells);
            }
        }
    }
}

/// The session a file dropped on the main window is for, from what is
/// under the point it was dropped at: the session whose window, preview
/// or buttons that is; None where it is on none of those, and the
/// session with the keyboard takes it. (A preview's buttons are part of
/// the preview: a file let go over one of them was aimed at the preview.)
pub(super) fn dropped_on(under: Option<Hover>) -> Option<SessionId> {
    match under? {
        Hover::Pane(id)
        | Hover::Stack(id)
        | Hover::StackClose(id)
        | Hover::StackPop(id)
        | Hover::Guard(id)
        | Hover::GuardButton(id) => Some(id),
        _ => None,
    }
}

struct FrameCtx<'a> {
    now: Instant,
    clock: f32,
    guard_on: bool,
    /// How many other sessions wait for an answer, and when the first of
    /// them stops counting as waiting.
    waiting: usize,
    waiting_until: Option<Instant>,
    files_out: &'a mut Vec<links::FileTarget>,
    /// The picture viewer, which may be open over this window.
    viewer: &'a mut viewer::Viewer,
    /// What the tag for dictation says here, the panel of a dictation
    /// that is on here, and when that next needs seeing to.
    dictate: dictating::TagWords,
    dictation: Option<dictating::Shown>,
    dictation_due: Option<Instant>,
}

impl PopOut {
    fn new(
        gpu: &Gpu,
        scene: &Scene,
        session: SessionId,
        term: TermRenderer,
        (viewport, scale, top_inset): ((u32, u32), f32, f32),
    ) -> Self {
        let place = Place::new(
            viewport,
            scale,
            top_inset,
            TITLE_BUTTONS * scale,
            term.cell_metrics(),
        );
        let surface = term.create_surface(gpu, place.grid, false);
        let tile = scene.create_tile(gpu, &surface.view);
        let button = || scene.create_button(gpu);
        Self {
            session,
            viewport,
            scale,
            top_inset,
            term,
            refont: false,
            place,
            surface,
            tile,
            bar: [button(), button(), button()],
            title: None,
            tag: None,
            waiting: None,
            link_note: None,
            said: None,
            unlinked: button(),
            unlinked_note: None,
            unlinked_face: button(),
            billing_note: None,
            billing_face: button(),
            guard_note: None,
            guard_face: button(),
            guard_button: button(),
            prompts: None,
            options: None,
            options_tag: None,
            dictate_tag: None,
            dictation: dictating::Picture::default(),
            find: None,
            find_held: Vec::new(),
            panel: None,
            panel_dirty: false,
            backdrop: button(),
            sign: button(),
            mouse: Vec2::ZERO,
            mouse_inside: false,
            mods: Mods::empty(),
            captured: false,
            held: Vec::new(),
            selecting: false,
            clicks: links::Clicks::default(),
            hover: PopHover::None,
            scroll_accum: 0.0,
            aside_accum: 0.0,
            swallow: None,
            title_press: None,
            title_double_click: false,
            focused: false,
            focused_at: None,
            visible: true,
            file_pending: None,
            redraw: true,
            face: None,
            last: None,
            shown: popout::bar(Glow::NONE, false),
        }
    }

    /// Every label is to be drawn again: the glyphs they were drawn from
    /// have moved, or are another size.
    fn forget_labels(&mut self) {
        self.title = None;
        self.tag = None;
        self.waiting = None;
        self.link_note = None;
        if let Some(said) = &mut self.said {
            said.forget_label();
        }
        self.unlinked_note = None;
        self.billing_note = None;
        self.guard_note = None;
        self.options_tag = None;
        self.dictate_tag = None;
        self.dictation.forget();
        self.panel = None;
        if let Some(find) = &mut self.find {
            find.forget();
        }
    }

    /// Lay the window out for the size it has now.
    fn lay_out(&mut self) {
        self.place = Place::new(
            self.viewport,
            self.scale,
            self.top_inset,
            TITLE_BUTTONS * self.scale,
            self.term.cell_metrics(),
        );
        self.forget_labels();
        self.fit_picker();
        self.redraw = true;
    }

    fn tile_size(&self) -> Vec2 {
        Vec2::new(self.place.tile.0, self.place.tile.1)
    }

    fn center(&self) -> Vec2 {
        Vec2::new(self.place.center.0, self.place.center.1)
    }

    /// How many cells across there are for what is said above the
    /// terminal about how the session is billed.
    fn billing_cols(&self) -> usize {
        let room = self.place.tile.0 - 48.0 * self.scale;
        self.place
            .label_cols(room, self.term.cell_metrics())
            .clamp(4, 200)
            .saturating_sub(4)
    }

    /// What is said above the terminal about how the session is billed,
    /// in the fullest words this window has room for.
    fn billing_words(&self, slot: &Slot) -> Option<String> {
        let most = self.billing_cols();
        let forms = slot.billing_note();
        fitting_form(&forms, most)
            .filter(|_| most >= 8)
            .map(str::to_owned)
    }

    /// The grid the session's terminal is to have here: the window's,
    /// less a row at the top for each line said above it.
    fn wanted_grid(&self, slot: &Slot) -> Grid {
        let lines = self
            .billing_words(slot)
            .map_or(0, |words| words.lines().count());
        self.place.grid.with_clear_rows(lines as u16)
    }

    /// Give the session the grid it is to have here, if that is not the
    /// one its picture has. Returns whether it was changed.
    fn fit(&mut self, slot: &mut Slot, gpu: &Gpu, scene: &Scene, force: bool) -> bool {
        let grid = self.wanted_grid(slot);
        if !force && self.surface.grid() == grid {
            return false;
        }
        slot.session.resize(grid);
        self.surface = self.term.create_surface(gpu, grid, false);
        self.tile = scene.create_tile(gpu, &self.surface.view);
        slot.session.invalidate();
        self.redraw = true;
        true
    }

    /// Position within the terminal's picture, if `point` is on it (or
    /// `clamp` is set, for drags that left it).
    fn term_point(&self, point: Vec2, clamp: bool) -> Option<Vec2> {
        let size = self.tile_size();
        let local = point - (self.center() - size / 2.0);
        let inside = local.cmpge(Vec2::ZERO).all() && local.cmplt(size).all();
        if inside {
            Some(local)
        } else if clamp {
            Some(local.clamp(Vec2::ZERO, size - Vec2::ONE))
        } else {
            None
        }
    }

    // ---- what lies over the terminal -----------------------------------

    /// The sign of no connection, and the line under it with what that is
    /// written on: together in the middle of the terminal.
    fn unlinked_params(&self, slot: &Slot) -> Option<(TileParams, Option<Written<'_>>)> {
        slot.unlinked()?;
        let s = self.scale;
        let tile = self.tile_size();
        let at = self.center();
        let size = (UNLINKED_WINDOW * s).min(tile.min_element() * 0.4).round();
        if size < 1.0 {
            return None;
        }
        let gap = (10.0 * s).round();
        let pad = (UNLINKED_NOTE_PAD * s).round();
        let note = self
            .unlinked_note
            .as_ref()
            .map(|label| {
                let extent = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
                    * self.place.label_scale;
                let rows = f32::from(label.surface.grid().rows.max(1));
                (label, extent, extent.y / rows)
            })
            .filter(|&(_, extent, _)| {
                extent.x + 2.0 * pad.x <= tile.x - 2.0 * pad.x
                    && size + gap + extent.y + 2.0 * pad.y <= tile.y - 2.0 * pad.y
            });
        // Sign and first line together are in the middle; the reason,
        // which comes a moment later as a second line, moves nothing.
        let centred = size + note.map_or(0.0, |(_, _, row)| gap + row + 2.0 * pad.y);
        let whole = size + note.map_or(0.0, |(_, extent, _)| gap + extent.y + 2.0 * pad.y);
        let top = at.y - centred / 2.0;
        let [r, g, b] = CHIP_OFFLINE.map(|c| f32::from(c) / 255.0);
        let face = UNLINKED_FACE.map(|c| f32::from(c) / 255.0);
        let sign = TileParams {
            radius: (size * 0.28).round(),
            border_color: [r, g, b, 0.55],
            border_width: (size * 0.04).round().max(s.max(1.0)),
            glow_radius: 8.0 * s,
            shadow: 0.8,
            accent_color: [r, g, b],
            icon: Icon::Unlinked,
            fill: [face[0], face[1], face[2], 1.0],
            ..TileParams::plain(
                Vec2::new(at.x, top + size / 2.0).round().extend(0.0),
                Vec2::splat(size),
            )
        };
        let note = note.map(|(label, extent, _)| {
            let center = Vec2::new(at.x, top + whole - pad.y - extent.y / 2.0)
                .round()
                .extend(0.0);
            let under = TileParams {
                radius: (7.0 * s).round(),
                border_color: [r, g, b, 0.4],
                border_width: s.max(1.0),
                glow_radius: 8.0 * s,
                shadow: 0.8,
                icon: Icon::Blank,
                fill: [face[0], face[1], face[2], 1.0],
                ..TileParams::plain(center, extent + 2.0 * pad)
            };
            (under, label, TileParams::plain(center, extent))
        });
        Some((sign, note))
    }

    /// The line above the terminal while the plan does not cover the
    /// session: what it is written on, the words, and where they go, in
    /// the rows kept clear for it. None until those rows are there.
    fn billing_params(&self, slot: &Slot) -> Option<Written<'_>> {
        let label = self.billing_note.as_ref()?;
        let billed = slot.billed().filter(|billed| !billed.mark().is_empty())?;
        let grid = self.surface.grid();
        let tile = self.tile_size();
        let at = self.center();
        let extent = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
            * self.place.label_scale;
        let inset = (grid.pad as f32 / 2.0).round();
        let band = Vec2::new(tile.x - 2.0 * inset, grid.top as f32);
        if extent.x > band.x || extent.y > band.y {
            return None;
        }
        let center = Vec2::new(at.x, at.y - tile.y / 2.0 + inset + band.y / 2.0)
            .round()
            .extend(0.0);
        let [r, g, b] = billing_color(billed).map(|c| f32::from(c) / 255.0);
        let under = TileParams {
            radius: (5.0 * self.scale).round(),
            icon: Icon::Blank,
            fill: [r, g, b, 1.0],
            ..TileParams::plain(center, band)
        };
        Some((under, label, TileParams::plain(center, extent)))
    }

    /// What holds typing back from the session, over the middle of the
    /// terminal: its face, the button in it, and the words with where
    /// they go. None while the sign of no connection is there instead.
    fn guard_params(
        &self,
        slot: &Slot,
        guard_on: bool,
        now: Instant,
    ) -> Option<(TileParams, TileParams, &Label, TileParams)> {
        if !slot.guarded(guard_on) || slot.unlinked().is_some() {
            return None;
        }
        let label = self.guard_note.as_ref()?;
        let s = self.scale;
        let tile = self.tile_size();
        let extent = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
            * self.place.label_scale;
        let pad = (GUARD_NOTE_PAD * s).round();
        let size = extent + 2.0 * pad;
        if size.x > tile.x - 2.0 * pad.x || size.y > tile.y - 2.0 * pad.y {
            return None;
        }
        let center = self.center().round();
        let stress = slot.guard.stress(now);
        let [r, g, b] = PAID_COLOR.map(|c| f32::from(c) / 255.0);
        let dark = UNLINKED_FACE.map(|c| f32::from(c) / 255.0);
        let face = TileParams {
            radius: (10.0 * s).round(),
            border_color: [r, g, b, 0.6 + 0.4 * stress],
            border_width: (s * (1.5 + 2.5 * stress)).round().max(1.0),
            glow_color: [r, g, b, 0.9 * stress],
            glow_radius: 16.0 * s,
            shadow: 0.8,
            icon: Icon::Blank,
            fill: [dark[0], dark[1], dark[2], 1.0],
            ..TileParams::plain(center.extend(0.0), size)
        };
        let grid = label.surface.grid();
        let row = extent.y / f32::from(grid.rows.max(1));
        let cell = extent.x / f32::from(grid.cols.max(1));
        let cells = crate::session::text_cells(billing::HELD_BUTTON).min(usize::from(grid.cols));
        let lift = if self.hover == PopHover::GuardButton {
            0.12
        } else {
            0.0
        };
        let button = TileParams {
            radius: (6.0 * s).round(),
            icon: Icon::Blank,
            fill: [r + lift, g + lift, b + lift, 1.0],
            ..TileParams::plain(
                Vec2::new(
                    center.x,
                    center.y - extent.y / 2.0 + row * (GUARD_BUTTON_ROW as f32 + 0.5),
                )
                .round()
                .extend(0.0),
                Vec2::new(cells as f32 * cell + 3.0 * cell, row * 1.9).round(),
            )
        };
        Some((
            face,
            button,
            label,
            TileParams::plain(center.extend(0.0), extent),
        ))
    }

    /// Where the tag for the prompts goes: under the terminal's
    /// bottom-left corner, as in the main window.
    fn tag_params(&self) -> Option<(&Label, TileParams)> {
        let tag = self.tag.as_ref()?;
        let p = &self.place;
        let size =
            Vec2::new(tag.surface.width() as f32, tag.surface.height() as f32) * p.label_scale;
        let (left, top) = p.origin();
        let center = Vec2::new(
            left + size.x / 2.0 + 6.0 * self.scale,
            top + p.tile.1 + p.label_gap + size.y / 2.0,
        );
        Some((
            tag,
            TileParams {
                radius: 4.0 * self.scale,
                dim: if self.hover == PopHover::Tag {
                    0.0
                } else {
                    0.3
                },
                ..TileParams::plain(center.round().extend(0.0), size)
            },
        ))
    }

    /// Where the tag for the session's options goes: after the tag for
    /// the prompts.
    fn options_tag_params(&self) -> Option<(&Label, TileParams)> {
        let tag = self.options_tag.as_ref()?;
        let p = &self.place;
        let size =
            Vec2::new(tag.surface.width() as f32, tag.surface.height() as f32) * p.label_scale;
        let (left, top) = p.origin();
        let gap = 6.0 * self.scale;
        let from = self.tag_params().map_or(left + gap, |(_, prompts)| {
            prompts.center.x + prompts.size.x / 2.0 + gap
        });
        let center = Vec2::new(
            from + size.x / 2.0,
            top + p.tile.1 + p.label_gap + size.y / 2.0,
        );
        Some((
            tag,
            TileParams {
                radius: 4.0 * self.scale,
                dim: if self.hover == PopHover::OptionsTag {
                    0.0
                } else {
                    0.3
                },
                ..TileParams::plain(center.round().extend(0.0), size)
            },
        ))
    }

    /// Where the tag for dictation goes: after the other two.
    fn dictate_tag_params(&self) -> Option<(&Label, TileParams)> {
        let (tag, _) = self.dictate_tag.as_ref()?;
        let p = &self.place;
        let size =
            Vec2::new(tag.surface.width() as f32, tag.surface.height() as f32) * p.label_scale;
        let (left, top) = p.origin();
        let gap = 6.0 * self.scale;
        let end = |(_, tag): (&Label, TileParams)| tag.center.x + tag.size.x / 2.0 + gap;
        let from = (self.options_tag_params().map(end))
            .or_else(|| self.tag_params().map(end))
            .unwrap_or(left + gap);
        let center = Vec2::new(
            from + size.x / 2.0,
            top + p.tile.1 + p.label_gap + size.y / 2.0,
        );
        Some((
            tag,
            TileParams {
                radius: 4.0 * self.scale,
                dim: if self.hover == PopHover::DictateTag {
                    0.0
                } else {
                    0.3
                },
                ..TileParams::plain(center.round().extend(0.0), size)
            },
        ))
    }

    /// What the tag says, in the room there is under the terminal.
    fn tag_text(&self) -> &'static str {
        match self
            .place
            .label_cols(self.place.tile.0, self.term.cell_metrics())
        {
            n if n >= 16 => " prompts ⌘P ",
            n if n >= 6 => " ⌘P ",
            _ => "",
        }
    }

    /// What is under a point, buttons first.
    fn hover_at(&self, slot: &Slot, point: Vec2, guard_on: bool) -> PopHover {
        // The find bar lies over the terminal and whatever is said there.
        if let Some(part) = self.find_at(point) {
            return PopHover::Find(part);
        }
        if let Some((_, params)) = self.tag_params()
            && on_tile(point, &params)
        {
            return PopHover::Tag;
        }
        if let Some((_, params)) = self.options_tag_params()
            && on_tile(point, &params)
        {
            return PopHover::OptionsTag;
        }
        if let Some((_, params)) = self.dictate_tag_params()
            && on_tile(point, &params)
        {
            return PopHover::DictateTag;
        }
        if let Some((face, button, ..)) = self.guard_params(slot, guard_on, Instant::now()) {
            if on_tile(point, &button) {
                return PopHover::GuardButton;
            }
            if on_tile(point, &face) {
                return PopHover::Guard;
            }
        }
        PopHover::None
    }

    // ---- links ---------------------------------------------------------

    /// Tell the terminal where the pointer is, as far as links go.
    /// Returns whether the link under the pointer changed.
    fn point_link(&mut self, slot: &mut Slot, fresh: bool) -> bool {
        let idle = self.mouse_inside
            && !self.panel_up()
            && self.hover == PopHover::None
            && !self.selecting
            && !self.captured;
        // What the sign of no connection hides is not to be clicked.
        let under_sign = self.unlinked_params(slot).is_some_and(|(sign, note)| {
            on_tile(self.mouse, &sign)
                || note.is_some_and(|(under, ..)| on_tile(self.mouse, &under))
        });
        let at = (idle && !under_sign)
            .then(|| self.term_point(self.mouse, false))
            .flatten()
            .map(<(f32, f32)>::from);
        if at.is_some() {
            slot.session.set_file_bases(slot.file_bases());
        }
        slot.session.point_at(at, fresh)
    }

    /// The left button went down in the terminal. On a link the press is
    /// kept back, to see whether it is a click.
    fn press_link(&mut self, slot: &mut Slot, button: MouseButton) -> links::Press {
        if button != MouseButton::Left || self.term_point(self.mouse, false).is_none() {
            return links::Press::Ordinary;
        }
        // The click that brings the window to the front opens nothing.
        let now = Instant::now();
        let arriving = self
            .focused_at
            .is_some_and(|at| now.duration_since(at) < FOCUS_GUARD);
        self.point_link(slot, true);
        slot.session.seek_at_press();
        let link = slot.session.pointer_link().cloned().filter(|_| !arriving);
        let shift = self.mods.contains(Mods::SHIFT);
        let slop = links::CLICK_SLOP * self.scale;
        let press = self
            .clicks
            .press(now, self.mouse.into(), slop, link.as_ref(), shift);
        if press == links::Press::Twice {
            // A double click selects the word: the file its first click
            // was on is not opened.
            self.file_pending = None;
        }
        press
    }

    /// The right button went down in the terminal: what that comes to, if it was on
    /// something to copy.
    fn copy_link(&mut self, slot: &mut Slot, face: impl FnOnce() -> TileGpu) -> Option<Copying> {
        // As in the main window: see `Workspace::copy_link`.
        self.said = None;
        let now = Instant::now();
        let arriving = |at: Instant| now.duration_since(at) < FOCUS_GUARD;
        if self.focused_at.is_some_and(arriving) || self.clicks.holding() {
            return None;
        }
        self.point_link(slot, true);
        slot.session.seek_at_press();
        let copied = copying::wanted(slot, self.mods.contains(Mods::SHIFT))?;
        let said = copying::Said::new(self.session, copied.clone(), self.mouse, face());
        self.said = Some(said);
        Some(copied)
    }

    /// The terminal, as a note in it is placed.
    fn said_within(&self) -> copying::Within {
        copying::Within {
            center: self.center(),
            size: self.tile_size(),
            label_scale: self.place.label_scale,
            scale: self.scale,
        }
    }

    fn said_tiles(&self) -> Option<[(&TileGpu, TileParams); 2]> {
        self.said.as_ref()?.tiles(self.said_within())
    }

    /// The left button came up with a press kept back on a link. Returns
    /// true if that was all there was to it.
    fn release_link(
        &mut self,
        slot: &mut Slot,
        guard_on: bool,
        links_out: &mut Vec<String>,
    ) -> bool {
        if self.panel_up() {
            self.clicks.cancel();
            return true;
        }
        self.point_link(slot, true);
        let link = slot.session.pointer_link().cloned();
        let shift = self.mods.contains(Mods::SHIFT);
        let slop = links::CLICK_SLOP * self.scale;
        let now = Instant::now();
        match self
            .clicks
            .release(now, self.mouse.into(), slop, link.as_ref(), shift)
        {
            links::Released::Open(target) => {
                match links::FileTarget::from_target(&target) {
                    Some(file) => self.file_pending = Some((file, now + FILE_OPEN_AFTER)),
                    None => links_out.push(target),
                }
                true
            }
            links::Released::Deliver(from) => {
                self.terminal_press(slot, MouseButton::Left, from.into(), false, guard_on);
                false
            }
            links::Released::Free => false,
        }
    }

    /// A press in the terminal, at a point in the window: it goes to the
    /// program if that asked for the mouse, and otherwise starts a
    /// selection. `twice`: see the main window's.
    fn terminal_press(
        &mut self,
        slot: &mut Slot,
        button: MouseButton,
        point: Vec2,
        twice: bool,
        guard_on: bool,
    ) {
        let mods = self.mods;
        let Some(local) = self.term_point(point, false) else {
            return;
        };
        let press = MouseInput {
            action: MouseAction::Press,
            button: Some(button),
            mods,
            x: local.x,
            y: local.y,
        };
        let leave = if links::to_program(slot.session.wants_mouse(), mods.contains(Mods::SHIFT)) {
            slot.leave(guard_on, Sent::Typed)
        } else {
            None
        };
        if leave.is_some() {
            if twice {
                slot.session.mouse(press, leave);
                slot.session.mouse(
                    MouseInput {
                        action: MouseAction::Release,
                        ..press
                    },
                    leave,
                );
            }
            if slot.session.mouse(press, leave) && !self.held.contains(&button) {
                self.held.push(button);
            }
            self.captured = !self.held.is_empty();
        } else if button == MouseButton::Left {
            if twice {
                slot.session.select_press(local.x, local.y);
                slot.session.select_release(local.x, local.y);
            }
            slot.session.select_press(local.x, local.y);
            self.selecting = true;
        }
    }

    /// A press of the left button: whether it is on the title bar's row,
    /// and the second of a double click there.
    fn title_pressed(&mut self) -> bool {
        let at = self.mouse;
        let empty = !self.panel_up() || self.panel_cell(at).is_none();
        if !(empty && self.mouse_inside && (0.0..self.top_inset).contains(&at.y)) {
            self.title_press = None;
            return false;
        }
        let now = Instant::now();
        let second = self.title_press.take().is_some_and(|(then, was)| {
            now.duration_since(then) < DOUBLE_CLICK
                && was.distance(at) <= DOUBLE_CLICK_REACH * self.scale
        });
        if second {
            self.title_double_click = true;
        } else {
            self.title_press = Some((now, at));
        }
        second
    }

    /// Forget whatever the pointer was doing: the picker is taking over.
    fn panel_opened(&mut self) {
        self.panel_dirty = true;
        self.hover = PopHover::None;
        self.clicks.cancel();
        self.captured = false;
        self.held.clear();
        self.selecting = false;
        self.redraw = true;
    }

    // ---- the prompt picker ---------------------------------------------

    /// Lay the picker out for this window: at the size of the window's
    /// text, as wide and as long as there is room for. (Shrunk to fit, as
    /// a panel in the main window is, it could not be read in a narrow
    /// window on a display of single scale, which is where these windows
    /// are meant to go.)
    fn fit_picker(&mut self) {
        let cell = self.term.cell_metrics();
        let pad = 2.0 * (10.0 * self.scale).round();
        let room = Vec2::new(self.viewport.0 as f32, self.viewport.1 as f32) * 0.94 - pad;
        let cols = (room.x / cell.width as f32).floor().max(1.0) as u16;
        let rows = (room.y / cell.height as f32).floor().max(1.0) as u16;
        if let Some(picker) = &mut self.prompts {
            picker.fit(cols, rows);
            self.panel_dirty = true;
        }
    }

    /// Size and placement of the picker: its grid, top-left corner, and
    /// the factor it is shrunk by when the window is too small even for
    /// the least it can be laid out in.
    fn panel_geometry(&self) -> Option<(Grid, Vec2, f32)> {
        let (cols, rows) = match (&self.prompts, &self.options) {
            (Some(panel), _) => (panel.cols(), panel.rows()),
            (None, Some(panel)) => (session_options::COLS, panel.rows()),
            (None, None) => return None,
        };
        let cell = self.term.cell_metrics();
        let grid = Grid {
            cols,
            rows,
            cell_w: cell.width,
            cell_h: cell.height,
            pad: (10.0 * self.scale).round() as u32,
            top: 0,
        };
        let size = Vec2::new(
            (u32::from(grid.cols) * grid.cell_w + 2 * grid.pad) as f32,
            (u32::from(grid.rows) * grid.cell_h + 2 * grid.pad) as f32,
        );
        let view = Vec2::new(self.viewport.0 as f32, self.viewport.1 as f32);
        // The options are laid out at one width, and take all the window
        // has for them rather than be shrunk in one that holds them.
        if self.prompts.is_none() {
            let (fit, origin) = popout::options_fit(view.into(), size.into(), self.scale);
            return Some((grid, origin.into(), fit));
        }
        let fit = (view * 0.94 / size).min_element().min(1.0);
        let origin = ((view - size * fit) / 2.0).floor();
        Some((grid, origin, fit))
    }

    /// The picker's cell under a point, if the point is on the picker.
    fn panel_cell(&self, point: Vec2) -> Option<(u16, u16)> {
        let (grid, origin, fit) = self.panel_geometry()?;
        let pad = Vec2::splat(grid.pad as f32);
        let local = (point - origin) / fit - pad;
        let size = Vec2::new(
            (u32::from(grid.cols) * grid.cell_w) as f32,
            (u32::from(grid.rows) * grid.cell_h) as f32,
        );
        if local.cmplt(-pad).any() || local.cmpge(size + pad).any() {
            return None;
        }
        let col = (local.x / grid.cell_w as f32)
            .floor()
            .clamp(0.0, f32::from(grid.cols - 1));
        let row = (local.y / grid.cell_h as f32)
            .floor()
            .clamp(0.0, f32::from(grid.rows - 1));
        Some((col as u16, row as u16))
    }

    /// Draw the picker's picture again if what it shows changed.
    fn draw_panel(&mut self, gpu: &Gpu, scene: &Scene, encoder: &mut wgpu::CommandEncoder) {
        let Some((grid, _, _)) = self.panel_geometry() else {
            self.panel = None;
            return;
        };
        if self.panel.as_ref().is_none_or(|g| g.surface.grid() != grid) {
            let surface = self.term.create_surface(gpu, grid, false);
            let tile = scene.create_tile(gpu, &surface.view);
            self.panel = Some(LauncherGpu { surface, tile });
            self.panel_dirty = true;
        }
        if !std::mem::take(&mut self.panel_dirty) {
            return;
        }
        if let (Some(picker), Some(panel)) = (&mut self.prompts, &mut self.panel) {
            self.term
                .draw(gpu, encoder, &mut panel.surface, picker.frame());
        } else if let (Some(options), Some(panel)) = (&mut self.options, &mut self.panel) {
            self.term
                .draw(gpu, encoder, &mut panel.surface, options.frame());
        }
    }

    /// The dimmed backdrop and the picker, drawn over everything.
    fn panel_tiles(&self) -> Option<[(&TileGpu, TileParams); 2]> {
        let (_, origin, fit) = self.panel_geometry()?;
        let panel = self.panel.as_ref()?;
        let view = Vec2::new(self.viewport.0 as f32, self.viewport.1 as f32);
        let size = Vec2::new(panel.surface.width() as f32, panel.surface.height() as f32) * fit;
        let backdrop = TileParams {
            icon: Icon::Blank,
            fill: [0.0, 0.0, 0.0, 0.55],
            ..TileParams::plain((view / 2.0).extend(0.0), view)
        };
        let params = TileParams {
            radius: 12.0 * self.scale,
            border_color: [1.0, 1.0, 1.0, 0.18],
            border_width: self.scale.max(1.0),
            glow_radius: 40.0 * self.scale,
            shadow: 1.0,
            ..TileParams::plain((origin + size / 2.0).extend(0.0), size)
        };
        Some([(&self.backdrop, backdrop), (&panel.tile, params)])
    }

    // ---- drawing -------------------------------------------------------

    /// Draw the labels that are missing or out of date.
    fn draw_labels(
        &mut self,
        slot: &Slot,
        gpu: &Gpu,
        scene: &Scene,
        encoder: &mut wgpu::CommandEncoder,
        ctx: &FrameCtx,
    ) {
        let cell = self.term.cell_metrics();
        let one_row = Grid {
            cols: 1,
            rows: 1,
            cell_w: cell.width,
            cell_h: cell.height,
            pad: 0,
            top: 0,
        };
        let p = self.place;
        // The title's line: the session's label, as above a window in
        // the main one, and at its right end how many other sessions wait
        // for an answer (the stack that shows them is in another window,
        // which may not be in sight). What gives way to what as the
        // window narrows is `popout::title_line`'s to say.
        let line = p.label_cols(p.title_right - p.title_left, cell);
        let (text, waiting) = title_text(slot.label_text(), ctx.waiting, line);
        if waiting.is_empty() {
            self.waiting = None;
        } else if self.waiting.as_ref().is_none_or(|l| l.text != waiting) {
            self.waiting = Some(chip_label(
                &mut self.term,
                gpu,
                scene,
                encoder,
                &waiting,
                WAITING_COLOR,
                None,
            ));
        }
        let cols = line.saturating_sub(crate::session::text_cells(&waiting));
        if cols < 4 {
            self.title = None;
        } else {
            let grid = Grid {
                cols: cols.min(300) as u16,
                ..one_row
            };
            if !self
                .title
                .as_ref()
                .is_some_and(|l| l.text == text && l.surface.grid() == grid)
            {
                self.title = Some(session_label(
                    &mut self.term,
                    gpu,
                    scene,
                    encoder,
                    &text,
                    grid,
                    false,
                ));
            }
        }
        // The tag under the terminal.
        // (None for what is left of a session that has ended: there is
        // nothing to type a prompt into.)
        let tag = if slot.exited {
            String::new()
        } else {
            self.tag_text().to_owned()
        };
        if tag.is_empty() {
            self.tag = None;
        } else if self.tag.as_ref().is_none_or(|l| l.text != tag) {
            self.tag = Some(chip_label(
                &mut self.term,
                gpu,
                scene,
                encoder,
                &tag,
                LABEL_COLOR,
                Some(TAG_FACE),
            ));
        }
        // The tag for the session's options after it, for a session that
        // has some to change.
        let said = popout::options_tag(p.label_cols(p.tile.0, cell), Workspace::has_options(slot))
            .to_owned();
        if said.is_empty() {
            self.options_tag = None;
        } else if self.options_tag.as_ref().is_none_or(|l| l.text != said) {
            self.options_tag = Some(chip_label(
                &mut self.term,
                gpu,
                scene,
                encoder,
                &said,
                LABEL_COLOR,
                Some(TAG_FACE),
            ));
        }
        // And the tag for dictation after that: in full where all three
        // fit in full, lit while a dictation is on here. (None for what
        // is left of a session that has ended.)
        let cols = p.label_cols(p.tile.0, cell);
        let said = if slot.exited {
            String::new()
        } else {
            let full = 30 + ctx.dictate.full.chars().count() + 2;
            ctx.dictate.fit(cols, full, 28).to_owned()
        };
        let live = ctx.dictate.live;
        if said.is_empty() {
            self.dictate_tag = None;
        } else if (self.dictate_tag.as_ref()).is_none_or(|(l, lit)| l.text != said || *lit != live)
        {
            let (fg, face) = if live {
                (dictating::LIVE_TEXT, dictating::LIVE_FACE)
            } else {
                (LABEL_COLOR, TAG_FACE)
            };
            let tag = chip_label(&mut self.term, gpu, scene, encoder, &said, fg, Some(face));
            self.dictate_tag = Some((tag, live));
        }
        // Over the terminal while the connection is down: what is
        // happening, in no more cells than fit across with room to spare.
        let across = p
            .label_cols(p.tile.0 - 48.0 * self.scale, cell)
            .clamp(4, 200);
        let wide_enough = across >= 14;
        match slot.unlinked_note().filter(|_| wide_enough) {
            Some(lines) => {
                let cells = |line: &String| crate::session::text_cells(line);
                let longest = lines.iter().map(cells).max().unwrap_or(0);
                let most = across.saturating_sub(6).max(4);
                let grid = Grid {
                    cols: longest.clamp(1, most) as u16,
                    rows: lines.len() as u16,
                    ..one_row
                };
                let text = lines.join("\n");
                if !self
                    .unlinked_note
                    .as_ref()
                    .is_some_and(|l| l.text == text && l.surface.grid() == grid)
                {
                    self.unlinked_note = Some(note_label(
                        &mut self.term,
                        gpu,
                        scene,
                        encoder,
                        unlinked_note_rows(&lines, usize::from(grid.cols)),
                        text,
                        grid,
                    ));
                }
            }
            None => self.unlinked_note = None,
        }
        // Above the terminal while the plan does not cover the session.
        match self.billing_words(slot) {
            Some(words) => {
                let most = self.billing_cols();
                let color = slot.billed().map_or(PAID_COLOR, billing_color);
                let lines: Vec<(&str, NoteStyle)> = words
                    .lines()
                    .map(|line| (line, NoteStyle::bold(CHIP_TEXT)))
                    .collect();
                let grid = Grid {
                    cols: lines_cells(&words).clamp(1, most) as u16,
                    rows: lines.len() as u16,
                    ..one_row
                };
                let key = format!("{words}\n{color:?}");
                if !self
                    .billing_note
                    .as_ref()
                    .is_some_and(|l| l.text == key && l.surface.grid() == grid)
                {
                    self.billing_note = Some(note_label(
                        &mut self.term,
                        gpu,
                        scene,
                        encoder,
                        note_rows(&lines, usize::from(grid.cols)),
                        key,
                        grid,
                    ));
                }
            }
            None => self.billing_note = None,
        }
        // Over the middle of the terminal while typing is held back.
        if slot.guarded(ctx.guard_on) && wide_enough {
            let most = across.saturating_sub(10).max(4);
            let lines = guard_lines(most);
            let cells = |(line, _): &(&str, NoteStyle)| crate::session::text_cells(line);
            let longest = lines.iter().map(cells).max().unwrap_or(0);
            let grid = Grid {
                cols: longest.clamp(1, most) as u16,
                rows: lines.len() as u16,
                ..one_row
            };
            if !self
                .guard_note
                .as_ref()
                .is_some_and(|l| l.surface.grid() == grid)
            {
                self.guard_note = Some(note_label(
                    &mut self.term,
                    gpu,
                    scene,
                    encoder,
                    note_rows(&lines, usize::from(grid.cols)),
                    lines.map(|(line, _)| line).join("\n"),
                    grid,
                ));
            }
        } else {
            self.guard_note = None;
        }
        let within = self.said_within();
        if let Some(said) = &mut self.said {
            said.draw(&mut self.term, gpu, scene, encoder, within);
        }
        // Where the link pointed at goes, when its text does not say.
        let wanted = slot.session.pointer_link().and_then(|link| {
            let room = p.label_cols(p.tile.0 - 12.0 * self.scale, cell);
            copying::link_note(link, room)
        });
        match wanted {
            None => self.link_note = None,
            Some(text) if self.link_note.as_ref().is_some_and(|l| l.text == text) => {}
            Some(text) => {
                let (cells, cols) = chip_cells(&text);
                let grid = Grid { cols, ..one_row };
                self.link_note = Some(note_label(
                    &mut self.term,
                    gpu,
                    scene,
                    encoder,
                    vec![cells],
                    text,
                    grid,
                ));
            }
        }
    }

    /// The bar across the top, as tiles: a faint line as long as the
    /// window is wide while some of the bar has gone, what is left of
    /// the bar with its glow under it, and the line along its lower edge
    /// where that says something of its own.
    fn bar_tiles(&self, bar: Bar) -> Vec<(&TileGpu, TileParams)> {
        if bar.level <= 0.0 {
            return Vec::new();
        }
        let p = &self.place;
        let width = self.viewport.0 as f32;
        let [r, g, b] = bar.color;
        let mut tiles = Vec::new();
        if bar.progress < 1.0 {
            tiles.push((
                &self.bar[2],
                TileParams {
                    icon: Icon::Blank,
                    fill: [r, g, b, 0.16 * bar.level],
                    ..TileParams::plain(
                        Vec3::new(width / 2.0, p.bar_h / 2.0, 0.0),
                        Vec2::new(width, p.bar_h),
                    )
                },
            ));
        }
        let left = (width * bar.progress).round();
        if left < 1.0 {
            return tiles;
        }
        tiles.push((
            &self.bar[0],
            TileParams {
                icon: Icon::Blank,
                fill: [r, g, b, bar.level],
                glow_color: [r, g, b, 0.5 * bar.level],
                glow_radius: p.bar_glow,
                ..TileParams::plain(
                    Vec3::new(left / 2.0, p.bar_h / 2.0, 0.0),
                    Vec2::new(left, p.bar_h),
                )
            },
        ));
        if let Some([r, g, b]) = bar.edge {
            let line = (p.bar_h / 3.0).round().max(1.0);
            tiles.push((
                &self.bar[1],
                TileParams {
                    icon: Icon::Blank,
                    fill: [r, g, b, 1.0],
                    ..TileParams::plain(
                        Vec3::new(left / 2.0, p.bar_h - line / 2.0, 0.0),
                        Vec2::new(left, line),
                    )
                },
            ));
        }
        tiles
    }

    /// Everything the window shows, back to front.
    fn tiles(
        &self,
        slot: &Slot,
        bar: Bar,
        guard_on: bool,
        now: Instant,
    ) -> Vec<(&TileGpu, TileParams)> {
        let s = self.scale;
        let p = &self.place;
        let mut tiles: Vec<(&TileGpu, TileParams)> = Vec::new();
        let window = TileParams {
            radius: pane_radius(s, 1.0),
            border_color: [1.0, 1.0, 1.0, if self.focused { EDGE.0 } else { EDGE.1 }],
            border_width: s.max(1.0),
            glow_radius: 30.0 * s,
            shadow: 1.0,
            // A session whose connection is down shows its last screen,
            // visibly set back; so does one typing is held back from.
            dim: if slot.offline() {
                0.45
            } else if slot.guarded(guard_on) {
                0.3
            } else {
                0.0
            },
            ..TileParams::plain(self.center().extend(0.0), self.tile_size())
        };
        if self.surface.has_content() {
            tiles.push((&self.tile, window));
            // What was found is lit over the terminal.
            tiles.extend(self.find_marks(&window));
        }
        if let Some(note) = &self.link_note {
            let size = Vec2::new(note.surface.width() as f32, note.surface.height() as f32)
                * p.label_scale;
            let (left, top) = p.origin();
            let inset = 6.0 * s;
            let bottom = top + p.tile.1 - inset - size.y / 2.0;
            let crowded = self.mouse.y > bottom - 2.5 * size.y;
            let y = if crowded {
                top + inset + size.y / 2.0
            } else {
                bottom
            };
            let center = Vec2::new(left + inset + size.x / 2.0, y);
            tiles.push((
                &note.tile,
                TileParams {
                    radius: 4.0 * s,
                    ..TileParams::plain(center.round().extend(0.0), size)
                },
            ));
        }
        if let Some((sign, note)) = self.unlinked_params(slot) {
            tiles.push((&self.unlinked, sign));
            if let Some((under, label, words)) = note {
                tiles.push((&self.unlinked_face, under));
                tiles.push((&label.tile, words));
            }
        }
        if let Some((under, label, words)) = self.billing_params(slot) {
            tiles.push((&self.billing_face, under));
            tiles.push((&label.tile, words));
        }
        if let Some((face, button, label, words)) = self.guard_params(slot, guard_on, now) {
            tiles.push((&self.guard_face, face));
            tiles.push((&self.guard_button, button));
            tiles.push((&label.tile, words));
        }
        tiles.extend(self.bar_tiles(bar));
        // The title's line: the label from where the window's own
        // buttons end, and the count of those waiting at the right.
        let quiet = if self.focused { 0.0 } else { UNFOCUSED_DIM };
        if let Some(label) = &self.title {
            let size = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
                * p.label_scale;
            let center = Vec2::new(p.title_left + size.x / 2.0, p.title_y);
            tiles.push((
                &label.tile,
                TileParams {
                    dim: quiet,
                    ..TileParams::plain(center.round().extend(0.0), size)
                },
            ));
        }
        if let Some(label) = &self.waiting {
            let size = Vec2::new(label.surface.width() as f32, label.surface.height() as f32)
                * p.label_scale;
            // Straight after the label, whose last cell is the one
            // before the count's own space: the gap is the same at every
            // width. (At the right end of the line when there is no
            // label.)
            let left = match &self.title {
                Some(title) => p.title_left + title.surface.width() as f32 * p.label_scale,
                None => p.title_right - size.x,
            };
            let center = Vec2::new(left + size.x / 2.0, p.title_y);
            tiles.push((
                &label.tile,
                TileParams {
                    dim: quiet,
                    ..TileParams::plain(center.round().extend(0.0), size)
                },
            ));
        }
        if let Some((tag, params)) = self.tag_params() {
            tiles.push((&tag.tile, params));
        }
        if let Some((tag, params)) = self.options_tag_params() {
            tiles.push((&tag.tile, params));
        }
        if let Some((tag, params)) = self.dictate_tag_params() {
            tiles.push((&tag.tile, params));
        }
        tiles.extend(self.find_params());
        // What a dictation has heard, at the session's cursor.
        tiles.extend(self.dictation.tile(self.scale));
        tiles.extend(self.panel_tiles().into_iter().flatten());
        tiles
    }

    /// Draw one frame of the window into `target`.
    fn frame(
        &mut self,
        slot: &mut Slot,
        gpu: &Gpu,
        scene: &Scene,
        target: &wgpu::TextureView,
        ctx: FrameCtx,
    ) -> Result<FrameInfo> {
        let now = ctx.now;
        let mut animating = false;
        let mut deadline: Option<Instant> = None;
        let mut sooner = |t: Instant| deadline = Some(deadline.map_or(t, |d: Instant| d.min(t)));
        self.redraw = false;
        // Something newly said above the terminal, or no longer: the
        // terminal is shorter or longer by those rows.
        animating |= self.fit(slot, gpu, scene, false);
        self.redraw = false;
        // What only time changes. (The main window's frame does the same
        // for every session it shows; it may not be drawing.)
        animating |= slot.tracker.expire_agents(now);
        match slot.note.as_ref().and_then(|note| note.until) {
            Some(until) if now >= until => {
                slot.note = slot.coming.note();
                animating = true;
            }
            Some(until) => sooner(until),
            None => {}
        }
        if let Some(expiry) = slot.tracker.agents_expiry() {
            sooner(expiry);
        }
        animating |= slot.guard.stress(now) > 0.0;
        // The bar: steady, and drawn again now and then while it draws
        // back.
        let bar = popout::bar(slot.tracker.glow(now, ctx.clock), slot.offline());
        if bar.counting {
            sooner(now + COUNTDOWN_INTERVAL);
        }
        if let Some(expiry) = slot.tracker.glow_expiry()
            && expiry > now
        {
            sooner(expiry);
        }
        if let Some(until) = ctx.waiting_until {
            sooner(until);
        }
        if let Some(at) = ctx.dictation_due {
            sooner(at);
        }
        self.shown = bar;
        // What a right click copied is said for a moment.
        let covered = self.panel_up() || ctx.viewer.open_in(Win::Pop(self.session));
        let until = (self.said.as_ref())
            .filter(|_| !covered)
            .and_then(|said| said.until(Some(self.session), now));
        match until {
            Some(until) => sooner(until),
            None => self.said = None,
        }
        // A file whose path was clicked is opened once it is plain that
        // the click was not the first of two.
        match self.file_pending.take() {
            Some((file, due)) if now >= due => ctx.files_out.push(file),
            Some((file, due)) => {
                sooner(due);
                self.file_pending = Some((file, due));
            }
            None => {}
        }
        // Text moves under a still pointer: another link, or none, may
        // be under it now.
        self.hover = if self.mouse_inside && !self.panel_up() {
            self.hover_at(slot, self.mouse, ctx.guard_on)
        } else {
            PopHover::None
        };
        self.point_link(slot, false);
        // A picture's path that was clicked, or that the pointer rests
        // on: the viewer's, and its preview's.
        let canvas = viewer::Canvas {
            win: Win::Pop(self.session),
            viewport: self.viewport,
            scale: self.scale,
            top_inset: self.top_inset,
        };
        let corner = self.center() - self.tile_size() / 2.0;
        if let Some(at) = slot.session.seek(now) {
            sooner(at);
        }
        if let Some(at) = ctx.viewer.tend(canvas.win, Some(&*slot), corner, now) {
            sooner(at);
        }

        // What is being looked for is looked for again in what has been
        // printed since, now or in a moment.
        if self.find.is_some()
            && let Some(at) = slot.session.search_tick(now)
        {
            sooner(at);
        }

        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let atlas_before = self.term.atlas_generation();
        // The terminal's picture, as soon as it has changed: this is the
        // session being read.
        debug_assert_eq!(popout::pace(false, true), popout::Pace::Full);
        if slot.session.needs_frame() {
            match slot.session.take_frame()? {
                // Held by synchronized output: more output will wake us,
                // and the timeout guards against a stuck application.
                None => sooner(now + Duration::from_millis(50)),
                Some(mut frame) => {
                    let mut usable = true;
                    if !self.term.accepts(&self.surface, &frame) {
                        slot.session.invalidate();
                        match slot.session.take_frame()? {
                            Some(full) => frame = full,
                            None => usable = false,
                        }
                    }
                    if usable && !self.term.is_noop(&self.surface, &frame) {
                        self.term.draw(gpu, &mut encoder, &mut self.surface, frame);
                    }
                }
            }
        }
        self.draw_find(slot, gpu, scene, &mut encoder);
        self.draw_labels(slot, gpu, scene, &mut encoder, &ctx);
        let dictation = ctx.dictation.as_ref();
        self.dictation
            .draw(&mut self.term, gpu, scene, &mut encoder, dictation);
        self.draw_panel(gpu, scene, &mut encoder);
        ctx.viewer
            .draw(canvas, &mut self.term, gpu, scene, &mut encoder);
        if self.term.atlas_generation() != atlas_before {
            // Glyph positions moved: the terminal and every label must
            // be drawn again.
            self.forget_labels();
            ctx.viewer.forget_labels();
            self.panel_dirty = true;
            slot.session.invalidate();
            animating = true;
            // The labels and an open picker are drawn again here and now,
            // from the glyphs where they are now, so that this frame is
            // not without them. (Should that move the glyphs once more,
            // they wait for the next frame after all.)
            let moved = self.term.atlas_generation();
            self.draw_find(slot, gpu, scene, &mut encoder);
            self.draw_labels(slot, gpu, scene, &mut encoder, &ctx);
            self.dictation
                .draw(&mut self.term, gpu, scene, &mut encoder, dictation);
            self.draw_panel(gpu, scene, &mut encoder);
            ctx.viewer
                .draw(canvas, &mut self.term, gpu, scene, &mut encoder);
            if self.term.atlas_generation() != moved {
                self.forget_labels();
                ctx.viewer.forget_labels();
                self.panel_dirty = true;
            }
        }

        let mut tiles = self.tiles(slot, bar, ctx.guard_on, now);
        // (An open picture, or the preview of one, over all of it.)
        tiles.extend(ctx.viewer.tiles(canvas));
        // (And what a right click copied over that.)
        tiles.extend(self.said_tiles().into_iter().flatten());
        let clear = BACKGROUND.map(|c| f64::from(c) / 255.0);
        scene.draw(
            gpu,
            &mut encoder,
            target,
            self.viewport,
            clear,
            &tiles,
            crate::gpu::WindowKind::Own,
            &[],
        );
        drop(tiles);
        gpu.queue.submit([encoder.finish()]);
        if !self.surface.has_content() {
            sooner(now + Duration::from_millis(16));
        }
        let info = FrameInfo {
            animating,
            deadline,
            drawn: true,
        };
        self.last = Some((info, now));
        Ok(info)
    }
}

impl Workspace {
    // ---- which sessions are where --------------------------------------

    /// What is asked of whoever keeps the windows since this was last
    /// taken: windows to open, to close and to bring forward.
    pub fn take_window_orders(&mut self) -> Vec<Order> {
        std::mem::take(&mut self.pops.orders)
    }

    /// The sessions that are in windows of their own.
    pub fn popouts(&self) -> Vec<SessionId> {
        self.pops.list.iter().map(|pop| pop.session).collect()
    }

    /// The window a session is to be looked for in.
    pub fn window_of(&self, id: SessionId) -> Win {
        if self.pops.has(id) {
            Win::Pop(id)
        } else {
            Win::Main
        }
    }

    /// What the system is to call a session's own window: the session's
    /// name, and its title if it has one.
    pub fn session_title(&self, id: SessionId) -> Option<String> {
        let slot = self.slot(id)?;
        Some(match slot.title() {
            Some(title) => format!("{} · {title}", slot.name),
            None => slot.name.clone(),
        })
    }

    /// Whether a session can be popped out: it is there, is not out
    /// already, and is not on its way to being started again (the
    /// session that takes its place then would have no window to take).
    pub fn may_pop_out(&self, id: SessionId) -> bool {
        !self.pops.has(id) && self.slot(id).is_some_and(|slot| slot.restart.is_none())
    }

    /// A session is going away altogether: its own window, if it has
    /// one, closes with it. If that window had the keyboard, the keyboard
    /// goes to the main window, said outright: left to the system it
    /// would go to whichever window was used last, another session's own
    /// perhaps, where a half-typed Enter would land in a session that was
    /// never meant. The main window is where the session's place was, the
    /// one window there always is, and where what is typed next is
    /// already dropped until the typing pauses; it is dropped in every
    /// other window too, for as long.
    pub(super) fn pop_gone(&mut self, id: SessionId) {
        let Some(pop) = self.pops.close(id) else {
            return;
        };
        self.pop_find_left(&pop);
        if pop.focused {
            self.keyboard_to_main();
        }
    }

    /// The window that had the keyboard is going, under the typist's
    /// hands: the main window takes the keyboard, and what is typed next
    /// is dropped in every window until the typing pauses.
    fn keyboard_to_main(&mut self) {
        let now = Instant::now();
        self.pops.quiet = Some((now + KEYS_QUIET, now + KEYS_QUIET_MOST));
        self.keys_quiet = Some((now + KEYS_QUIET, now + KEYS_QUIET_MOST));
        self.pops.raise(Win::Main);
    }

    /// A session's own window is closing with a mouse button down in it:
    /// the button's coming up will never be heard there. What it was
    /// doing ends here, where the pointer last was: a program that was
    /// sent the press is sent the release, and a selection being dragged
    /// out is dropped (half made, and about to be laid over text set out
    /// for another size of window). Nothing of it is carried to the main
    /// window.
    fn let_go(&mut self, pop: &PopOut) {
        let guard_on = self.options.config.billing_guard;
        let Some(slot) = self.slot_mut(pop.session) else {
            return;
        };
        let Some(local) = pop.term_point(pop.mouse, true) else {
            return;
        };
        if pop.selecting {
            slot.session.select_release(local.x, local.y);
            slot.session.clear_selection();
        } else if pop.captured {
            for button in &pop.held {
                let leave = slot.leave(guard_on, Sent::Passing);
                slot.session.mouse(
                    MouseInput {
                        action: MouseAction::Release,
                        button: Some(*button),
                        mods: pop.mods,
                        x: local.x,
                        y: local.y,
                    },
                    leave,
                );
            }
        }
    }

    /// Whether a session's own window can be seen.
    pub fn popout_seen(&self, id: SessionId) -> bool {
        self.pops.visible(id) == Some(true)
    }

    /// For tests: `ready` has an update downloaded and waiting to go in,
    /// as far as the workspace can tell, and `click` is the user saying
    /// not to wait for a good moment.
    pub fn update_command(&mut self, command: &str) -> Result<()> {
        match command {
            "ready" => {
                self.updater = Some(Updater::pretend_ready(self.waker.clone()));
                self.tags = Default::default();
            }
            "click" => match &mut self.updater {
                Some(updater) => updater.click(),
                None => anyhow::bail!("update:click: no update is ready"),
            },
            _ => anyhow::bail!("update:ready | update:click"),
        }
        Ok(())
    }

    /// The session Cmd+J goes to from a session's own window, and the
    /// one at a place in the stack: where a key ends is known before any
    /// window is brought forward for it.
    fn key_target(&self, route: KeyRoute) -> Option<SessionId> {
        match route {
            KeyRoute::Show(place) => self.stack.get(place).copied(),
            KeyRoute::Jump => self.next_to_jump(),
            _ => None,
        }
    }

    /// Ask for a window for a session: the button and the key do this.
    /// The session leaves the main window when the window is there.
    pub(super) fn ask_pop_out(&mut self, id: SessionId) {
        if self.may_pop_out(id) && !self.pops.orders.contains(&Order::Open(id)) {
            self.pops.orders.push(Order::Open(id));
        }
    }

    /// Whether a session can be seen at full size now: in the main
    /// window, or in a window of its own that is in sight.
    pub(super) fn in_view(&self, id: SessionId) -> bool {
        popout::in_view(self.column_of(id).is_some(), self.pops.visible(id))
    }

    /// Whether the app is in front: one of its windows has the keyboard.
    pub(super) fn in_front(&self) -> bool {
        popout::in_front(
            self.window_focused || self.adjutant_focused(),
            self.pops.list.iter().map(|pop| pop.focused),
        )
    }

    /// A window is there for a session, `viewport` pixels large on a
    /// display of `scale`: the session leaves the main window for it.
    /// Returns false, with nothing changed, if the session cannot be
    /// popped out.
    pub fn pop_out(
        &mut self,
        id: SessionId,
        viewport: (u32, u32),
        scale: f32,
        top_inset: f32,
    ) -> Result<bool> {
        if !self.may_pop_out(id) {
            return Ok(false);
        }
        let term = TermRenderer::new(&self.gpu, self.options.font().load(scale)?);
        // It leaves the main window first: whoever is below it in the
        // stack takes its place there, as when a session is closed.
        if self.column_of(id).is_some() {
            if self.active == Some(id) {
                self.clicks.cancel();
                self.mouse_captured = false;
                self.mouse_held.clear();
                self.selecting = false;
            }
            let was = self.active;
            let seats = popout::vacate(
                Seats {
                    active: self.active,
                    second: self.second,
                    focus_right: self.focus_right,
                },
                &self.stack,
                id,
                |other| self.slot(other).is_some() && !self.pops.has(other),
            );
            debug_assert!(!seats.holds(id));
            (self.active, self.second, self.focus_right) =
                (seats.active, seats.second, seats.focus_right);
            if self.active != was {
                let focused = self.window_focused;
                if let Some(slot) = self.active_slot_mut() {
                    slot.session.set_focused(focused);
                }
            }
        }
        if self.held_in == Some(id) {
            self.clicks.cancel();
            self.held_in = None;
        }
        let mut pop = PopOut::new(
            &self.gpu,
            &self.scene,
            id,
            term,
            (viewport, scale, top_inset),
        );
        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.session.id == id) {
            // Its window in the main one goes at once: nothing is left
            // there to shrink back into the stack.
            slot.pane = None;
            slot.session.set_focused(false);
            slot.session.point_at(None, false);
            pop.fit(slot, &self.gpu, &self.scene, true);
        }
        self.pops.list.push(pop);
        debug_assert!(!self.pops.has(id) || self.column_of(id).is_none());
        self.fill_second();
        self.find_follow();
        self.state_dirty = true;
        self.pops.main_stale = true;
        Ok(true)
    }

    /// Bring a session back from its own window into the main one.
    /// Nothing of it ends. If its window had the keyboard it takes the
    /// focused window's place there and the main window comes forward; if
    /// not, it goes back to its place in the stack and nothing comes
    /// forward (see `popout::comes_back`). Returns false if it was not
    /// out.
    pub fn pop_in(&mut self, id: SessionId) -> bool {
        let Some(pop) = self.pops.close(id) else {
            return false;
        };
        self.pop_find_left(&pop);
        self.let_go(&pop);
        self.restore_picture(id);
        let back = popout::comes_back(pop.focused, self.active.is_some());
        if back.shown {
            self.show_back(id);
        }
        // (With two windows on and one of them empty, it has that one:
        // nothing is moved for it and no keyboard.)
        self.fill_second();
        if back.raise {
            self.pops.raise(Win::Main);
        }
        self.state_dirty = true;
        true
    }

    /// Show a session that has come back in the main window. A prompt
    /// picker open there was opened for the session shown until now: it
    /// closes, rather than put its prompt into this one.
    fn show_back(&mut self, id: SessionId) {
        if self.active != Some(id) {
            self.prompts = None;
        }
        self.activate(id);
    }

    /// Give a session that is back in the main window the grid and the
    /// picture it has there. (The picture it left behind may have been
    /// drawn for another size of window, or with other fonts.)
    fn restore_picture(&mut self, id: SessionId) {
        let Some(grid) = self.slot(id).map(|slot| self.slot_grid(slot)) else {
            return;
        };
        let Some(slot) = self.slots.iter_mut().find(|slot| slot.session.id == id) else {
            return;
        };
        slot.session.resize(grid);
        slot.surface = self.term.create_surface(&self.gpu, grid, false);
        slot.tile = self.scene.create_tile(&self.gpu, &slot.surface.view);
        slot.pane_tile = self.scene.create_tile(&self.gpu, &slot.surface.view);
        slot.session.point_at(None, false);
        slot.session.set_focused(false);
        slot.session.invalidate();
        slot.last_draw = None;
    }

    /// A session that is to be started again comes back to the main
    /// window first, and is shown there: the one that takes its place
    /// takes it where it can be seen, not unseen in the stack. Its window
    /// goes, and with it the keyboard if it had that.
    pub(super) fn pop_back_for_restart(&mut self, id: SessionId) {
        let Some(pop) = self.pops.close(id) else {
            return;
        };
        self.pop_find_left(&pop);
        self.let_go(&pop);
        self.restore_picture(id);
        self.show_back(id);
        self.keyboard_to_main();
    }

    /// Move focus on to the next thing on screen: the main window's other
    /// column, then each session in a window of its own, and round again.
    pub(super) fn focus_around(&mut self, from: Win) {
        let two = self.split && self.active.is_some() && self.second.is_some();
        let columns = match (self.active, two) {
            (None, _) => 0,
            (Some(_), false) => 1,
            (Some(_), true) => 2,
        };
        let here = match from {
            Win::Main | Win::Adjutant => Stop::Column(usize::from(two && self.focus_right)),
            Win::Pop(id) => Stop::Pop(id),
        };
        match popout::around(columns, &self.popouts(), here) {
            Some(Stop::Column(column)) => {
                let wanted = if two && column != usize::from(self.focus_right) {
                    self.second
                } else {
                    self.active
                };
                if let Some(id) = wanted.filter(|id| Some(*id) != self.active) {
                    self.activate(id);
                }
                if from != Win::Main {
                    self.pops.raise(Win::Main);
                    self.pops.main_stale = true;
                }
            }
            Some(Stop::Pop(id)) => self.pops.raise(Win::Pop(id)),
            None => {}
        }
    }

    /// How many sessions other than `id` wait for an answer, and when
    /// the first of them stops counting (its glow goes out).
    fn waiting_elsewhere(&self, id: SessionId, now: Instant) -> (usize, Option<Instant>) {
        let waiting = self.slots.iter().filter(|slot| {
            slot.session.id != id
                && !slot.exited
                && slot.rank(now) == 0
                && !slot.tracker.waiting_on_agents()
        });
        let until = waiting
            .clone()
            .filter_map(|slot| slot.tracker.glow_expiry())
            .filter(|at| *at > now)
            .min();
        (waiting.count(), until)
    }

    /// What a session's own window shows of it besides what it prints.
    fn face_of(&self, id: SessionId, now: Instant) -> Option<Face> {
        let slot = self.slot(id)?;
        Some(Face {
            text: slot.label_text(),
            status: slot.tracker.status(),
            expiry: slot.tracker.glow_expiry(),
            on_agents: slot.tracker.waiting_on_agents(),
            offline: slot.offline(),
            unlinked: slot.unlinked_note(),
            billing: slot.billing_note(),
            guarded: slot.guarded(self.options.config.billing_guard),
            exited: slot.exited,
            waiting: self.waiting_elsewhere(id, now).0,
        })
    }

    /// The windows that are to be drawn again though nothing happened in
    /// them: a session's own, because the session printed something or
    /// what the window says of it changed; the main one, because of
    /// something done in another. Asked after whatever happens.
    pub fn take_redraws(&mut self) -> Vec<Win> {
        // (A theme tried or kept just now has every window drawn again.)
        self.tend_theme();
        let mut due = Vec::new();
        if std::mem::take(&mut self.pops.main_stale) {
            due.push(Win::Main);
        }
        // What each window says of its session is worked out again only
        // when something has happened that may have changed it: this is
        // asked on every turn of the event loop.
        let stale = std::mem::take(&mut self.pops.faces_stale);
        let now = Instant::now();
        for at in 0..self.pops.list.len() {
            // One that cannot be seen is not drawn for what nobody would
            // see: it is drawn when it comes back into sight.
            if !self.pops.list[at].visible {
                continue;
            }
            let id = self.pops.list[at].session;
            let face = stale.then(|| self.face_of(id, now));
            let pop = &mut self.pops.list[at];
            let changed = face.as_ref().is_some_and(|face| *face != pop.face);
            if let Some(face) = face {
                pop.face = face;
            }
            if std::mem::take(&mut pop.redraw) || changed {
                due.push(Win::Pop(id));
            }
        }
        if self.adjutant_stale() {
            due.push(Win::Adjutant);
        }
        due
    }

    /// A session's own window and the session, together.
    fn pop_parts(&mut self, id: SessionId) -> Option<(&mut PopOut, &mut Slot)> {
        let pop = self.pops.list.iter_mut().find(|pop| pop.session == id)?;
        let slot = self.slots.iter_mut().find(|slot| slot.session.id == id)?;
        Some((pop, slot))
    }

    // ---- drawing -------------------------------------------------------

    /// Whether the main window has no session to show because every one
    /// is in a window of its own.
    fn all_away(&self) -> bool {
        self.active.is_none() && self.pops.len() > 0
    }

    /// Draw what the main window says then, if it is to be said and is
    /// not drawn yet (or was drawn from glyphs that have since moved).
    pub(super) fn draw_away(&mut self, encoder: &mut wgpu::CommandEncoder) {
        if !self.all_away() {
            self.pops.away = None;
            return;
        }
        let glyphs = self.term.atlas_generation();
        if self.pops.away.as_ref().is_some_and(|(_, of)| *of == glyphs) {
            return;
        }
        let label = lines_label(
            &mut self.term,
            &self.gpu,
            &self.scene,
            encoder,
            &AWAY,
            LABEL_COLOR,
        );
        self.pops.away = Some((label, glyphs));
    }

    /// Where it is said: in the middle of where a session would be, made
    /// smaller if that is narrower than the words.
    pub(super) fn away_params(&self) -> Option<(&Label, TileParams)> {
        let (label, _) = self.pops.away.as_ref().filter(|_| self.all_away())?;
        let l = &self.layout;
        let size =
            Vec2::new(label.surface.width() as f32, label.surface.height() as f32) * l.label_scale;
        // Over all the room sessions would have: both columns, when two
        // windows are on.
        let (first, second) = (Vec2::from(l.centers[0]), Vec2::from(l.centers[1]));
        let (middle, room) = if self.split {
            (
                (first + second) / 2.0,
                (second.x - first.x).abs() + l.tile.0,
            )
        } else {
            (first, l.tile.0)
        };
        let fit = (room * 0.92 / size.x).min(1.0);
        Some((
            label,
            TileParams {
                dim: 0.25,
                ..TileParams::plain(middle.round().extend(0.0), (size * fit).round())
            },
        ))
    }

    /// How much of its picture a session's tile shows. All of it, but
    /// for the preview of a session that is in a window of its own: that
    /// picture is the one it had when it left, and the main window's
    /// previews may have other proportions since (two windows on, or the
    /// window another size). It is cropped to them, not squeezed.
    pub(super) fn popped_crop(&self, slot: &Slot) -> Vec2 {
        if !self.pops.has(slot.session.id) {
            return Vec2::ONE;
        }
        let picture = (slot.surface.width() as f32, slot.surface.height() as f32);
        popout::crop(picture, self.layout.tile).into()
    }

    /// How the preview of a session is set back in the stack while it is
    /// in a window of its own.
    pub(super) fn popped_dim(&self, slot: &Slot, dim: f32) -> f32 {
        if self.pops.has(slot.session.id) {
            dim.max(POPPED_DIM)
        } else {
            dim
        }
    }

    /// The sign on the preview of a session that is in a window of its
    /// own, for a preview at `pose`: the picture on the button that sent
    /// it there, in the middle.
    pub(super) fn popped_sign_params(
        &self,
        slot: &Slot,
        pose: Pose,
    ) -> Option<(&TileGpu, TileParams)> {
        let sign = self.pops.sign(slot.session.id)?;
        let l = &self.layout;
        let preview = Vec2::new(l.tile.0, l.tile.1) * pose.scale;
        let size = (26.0 * self.scale).min(preview.min_element() * 0.5).round();
        if size < 6.0 {
            return None;
        }
        Some((
            sign,
            TileParams {
                radius: (size * 0.28).round(),
                border_color: [1.0, 1.0, 1.0, 0.22],
                border_width: self.scale.max(1.0),
                icon: Icon::PopOut,
                fill: [0.10, 0.11, 0.14, 0.92],
                ..TileParams::plain(
                    Vec2::new(pose.x, pose.y).round().extend(pose.z),
                    Vec2::splat(size),
                )
            },
        ))
    }

    /// The size of a session's own window changed, or it is on a display
    /// with another scale.
    pub fn set_popout_viewport(
        &mut self,
        id: SessionId,
        viewport: (u32, u32),
        scale: f32,
        top_inset: f32,
    ) -> Result<()> {
        let font = self.options.font();
        let Self {
            pops,
            slots,
            gpu,
            scene,
            ..
        } = self;
        let Some(pop) = pops.list.iter_mut().find(|pop| pop.session == id) else {
            return Ok(());
        };
        if viewport == pop.viewport && scale == pop.scale && top_inset == pop.top_inset {
            return Ok(());
        }
        // A new scale means a new font size, and with it new glyphs that
        // every picture here must be drawn from again.
        let rescaled = scale != pop.scale;
        if rescaled {
            pop.term = TermRenderer::new(gpu, font.load(scale)?);
            pop.refont = false;
        }
        (pop.viewport, pop.scale, pop.top_inset) = (viewport, scale, top_inset);
        pop.lay_out();
        if let Some(slot) = slots.iter_mut().find(|slot| slot.session.id == id) {
            pop.fit(slot, gpu, scene, rescaled);
        }
        Ok(())
    }

    /// Draw a session's own window into `target`.
    pub fn render_popout(
        &mut self,
        id: SessionId,
        target: &wgpu::TextureView,
    ) -> Result<FrameInfo> {
        self.tend_composing();
        let now = Instant::now();
        // A dictation that is on is seen to, and what this window is to
        // show of it worked out.
        let dictation_due = self.tend_dictating(now);
        let dictate = self.dictation_tag(Win::Pop(id));
        let dictation = self.dictation_shown(Win::Pop(id));
        let clock = now.duration_since(self.epoch).as_secs_f32();
        let guard_on = self.options.config.billing_guard;
        let (waiting, waiting_until) = self.waiting_elsewhere(id, now);
        let face = self.face_of(id, now);
        let font = self.options.font();
        let Self {
            pops,
            slots,
            gpu,
            scene,
            files_out,
            viewer,
            ..
        } = self;
        let nothing = FrameInfo {
            animating: false,
            deadline: None,
            drawn: false,
        };
        let Some(pop) = pops.list.iter_mut().find(|pop| pop.session == id) else {
            return Ok(nothing);
        };
        let Some(slot) = slots.iter_mut().find(|slot| slot.session.id == id) else {
            return Ok(nothing);
        };
        // Another font in the settings is in use here too, at once. One
        // that cannot be loaded leaves the one there is.
        if std::mem::take(&mut pop.refont) {
            match font.load(pop.scale) {
                Ok(fonts) => {
                    pop.term = TermRenderer::new(gpu, fonts);
                    pop.lay_out();
                    pop.fit(slot, gpu, scene, true);
                }
                Err(e) => log::warn!("could not change the font: {e:#}"),
            }
        }
        pop.face = face;
        let visible = pop.visible;
        let info = pop.frame(
            slot,
            gpu,
            scene,
            target,
            FrameCtx {
                now,
                clock,
                guard_on,
                waiting,
                waiting_until,
                files_out,
                viewer,
                dictate,
                dictation,
                dictation_due,
            },
        )?;
        // A window that cannot be seen asks for no frame to come: the app
        // does not wake to count down where nobody looks. It is drawn
        // when it is back in sight (`set_visible_in`).
        Ok(if visible { info } else { nothing })
    }

    // ---- input ---------------------------------------------------------

    /// Open the prompt picker in a session's own window.
    fn open_prompts_in(&mut self, id: SessionId) {
        if !self.pops.has(id) || self.slot(id).is_none_or(|slot| slot.exited) {
            return;
        }
        let problem = self.reload_config();
        let mut picker = Picker::new(self.options.config.prompts.clone());
        if let Some(problem) = problem {
            picker.set_note(problem);
        }
        if let Some(pop) = self.pops.get_mut(id) {
            pop.prompts = Some(picker);
            pop.fit_picker();
            pop.panel_opened();
        }
    }

    /// What the picker in a session's own window came to.
    fn apply_prompts_in(&mut self, id: SessionId, action: picker::Action) {
        match action {
            picker::Action::None => {}
            picker::Action::Close => {
                if let Some(pop) = self.pops.get_mut(id) {
                    pop.prompts = None;
                }
            }
            picker::Action::Insert(text) => {
                // Into this window's session, and no other. Enter stays
                // with the user: nothing in the prompt may submit it.
                if let Some(pop) = self.pops.get_mut(id) {
                    pop.prompts = None;
                    self.put_in(id, Piece::Prompt(text));
                }
            }
            picker::Action::Add(prompt) => {
                self.options.config.prompts.push(prompt.clone());
                if let Some(path) = &self.options.config_path
                    && let Err(e) = Config::add_prompt(path, &prompt)
                    && let Some(picker) = self.pops.get_mut(id).and_then(|pop| pop.prompts.as_mut())
                {
                    picker.set_note(format!("{e:#}"));
                }
            }
            picker::Action::EditFile => {
                if let Some(pop) = self.pops.get_mut(id) {
                    pop.prompts = None;
                }
                if let Some(path) = self.options.config_path.clone() {
                    match Config::ensure_exists(&path) {
                        Ok(()) => self.open_request = Some(path),
                        Err(e) => log::error!("could not create the config file: {e:#}"),
                    }
                }
            }
        }
        if let Some(pop) = self.pops.get_mut(id) {
            pop.panel_dirty = true;
            pop.redraw = true;
        }
    }

    /// A key pressed in a session's own window.
    fn pop_key(&mut self, id: SessionId, input: &KeyInput) -> KeyOutcome {
        let Some(pop) = self.pops.get_mut(id) else {
            return KeyOutcome::Handled;
        };
        pop.redraw = true;
        if pop.swallow == Some(input.key) {
            match input.action {
                KeyAction::Press => pop.swallow = None,
                KeyAction::Release => {
                    pop.swallow = None;
                    return KeyOutcome::Handled;
                }
                _ => return KeyOutcome::Handled,
            }
        }
        // A picture open over the window has its keys.
        if let Some(outcome) = self.viewer_key(Win::Pop(id), input) {
            return outcome;
        }
        let Some(pop) = self.pops.get_mut(id) else {
            return KeyOutcome::Handled;
        };
        // A key that went down in the find bar: letting it go is no news
        // to anyone, and held on after the bar has closed (Escape, which
        // interrupts Claude; Enter) it types nothing.
        if let Some(held) = pop.find_held.iter().position(|key| *key == input.key) {
            match input.action {
                // Down again: it came up while nobody was looking.
                KeyAction::Press => {
                    pop.find_held.swap_remove(held);
                }
                KeyAction::Release => {
                    pop.find_held.swap_remove(held);
                    return KeyOutcome::Handled;
                }
                _ if pop.find.is_none() => return KeyOutcome::Handled,
                _ => {}
            }
        }
        if let Some(picker) = &mut pop.prompts {
            // The picker takes the keyboard while it is open.
            if is_typing(input) {
                self.last_key = Some(Instant::now());
            }
            if input.mods.contains(Mods::SUPER) && input.action == KeyAction::Press {
                match input.key {
                    Key::Q => return KeyOutcome::Quit,
                    Key::V => return KeyOutcome::Paste,
                    Key::W | Key::P => {
                        pop.prompts = None;
                        pop.swallow = Some(input.key);
                        return KeyOutcome::Handled;
                    }
                    _ => {}
                }
            }
            let action = picker.key(input);
            self.apply_prompts_in(id, action);
            let closed = self.pops.get(id).is_none_or(|pop| pop.prompts.is_none());
            if closed
                && input.action == KeyAction::Press
                && let Some(pop) = self.pops.get_mut(id)
            {
                pop.swallow = Some(input.key);
            }
            return KeyOutcome::Handled;
        }
        let (options, find) = (pop.options.is_some(), pop.find.is_some());
        match popout::front(false, options, find) {
            popout::Front::Options => return self.pop_options_key(id, input),
            popout::Front::Find => {
                if let Some(outcome) = self.pop_find_key(id, input) {
                    if input.action == KeyAction::Press
                        && let Some(pop) = self.pops.get_mut(id)
                        && !pop.find_held.contains(&input.key)
                    {
                        pop.find_held.push(input.key);
                    }
                    return outcome;
                }
            }
            popout::Front::Picker | popout::Front::Session => {}
        }
        // Dictation's own key, and what stops or gives up a dictation
        // that is on here, before anything else (see `dictating`).
        if self.dictation_key(Win::Pop(id), input) {
            return KeyOutcome::Handled;
        }
        match popout::key_route(input) {
            KeyRoute::Session => self.pop_session_key(id, input),
            KeyRoute::Quit => return KeyOutcome::Quit,
            KeyRoute::Paste => return KeyOutcome::Paste,
            KeyRoute::Copy => {
                let text = self.slot(id).and_then(|slot| slot.session.selection_text());
                if text.as_ref().is_some_and(|text| !text.is_empty()) {
                    self.clipboard_out = text;
                }
            }
            KeyRoute::Back => {
                // (Cmd+W again, in the main window by then, is the same
                // wish and not one to end the session.)
                if self.pop_in(id) && input.key == Key::W {
                    self.pops.back.came(Instant::now());
                    self.pops.back_was = Some(id);
                }
            }
            KeyRoute::Prompts => self.open_prompts_in(id),
            KeyRoute::Find => self.pop_find_open(id),
            KeyRoute::FindAgain { older } => self.pop_find_again(id, older),
            KeyRoute::FindSelection => self.pop_find_selection(id),
            KeyRoute::Options => {
                self.open_options_in(id);
            }
            KeyRoute::Accept => {
                // (The rest of this key press is not for the session.)
                if self.accept_guard(id)
                    && let Some(pop) = self.pops.get_mut(id)
                {
                    pop.swallow = Some(input.key);
                }
            }
            KeyRoute::Around => self.focus_around(Win::Pop(id)),
            // To a session, wherever it is: only the window it is in
            // comes forward, and none when there is no such session.
            route @ (KeyRoute::Show(_) | KeyRoute::Jump) => {
                let to = self.key_target(route);
                let popped = to.is_some_and(|to| self.pops.has(to));
                match popout::raised_for(Win::Pop(id), to, popped) {
                    Some(Win::Main) => {
                        self.pops.raise(Win::Main);
                        self.pops.main_stale = true;
                        return self.window_key(input);
                    }
                    Some(win) => self.pops.raise(win),
                    None => {}
                }
            }
            // A new session beside this window's: where this one is, and
            // shown in the main window, which comes forward. (With a
            // panel open there the key is the panel's, as it would be
            // pressed there.)
            KeyRoute::Beside { shell } if !self.panel_open() => {
                self.pops.raise(Win::Main);
                self.pops.main_stale = true;
                self.new_session_like(Some(id), shell);
            }
            KeyRoute::Changes if !self.panel_open() => {
                self.pops.raise(Win::Main);
                self.pops.main_stale = true;
                self.open_changes_of(id);
                self.swallow = Some(input.key);
            }
            // (Off, Adjutant has no key.)
            KeyRoute::Main if input.key == Key::U && !self.has_adjutant() => {}
            KeyRoute::Main | KeyRoute::Changes | KeyRoute::Beside { .. } => {
                self.pops.raise(Win::Main);
                self.pops.main_stale = true;
                return self.window_key(input);
            }
            KeyRoute::Nothing => {}
        }
        KeyOutcome::Handled
    }

    /// A key that is typing, for the session in the window it was
    /// pressed in.
    fn pop_session_key(&mut self, id: SessionId, input: &KeyInput) {
        let modifier_only = is_modifier(input.key);
        let pressed = input.action == KeyAction::Press && !modifier_only;
        let now = Instant::now();
        // A session whose own window had the keyboard has just gone: what
        // is typed is dropped here too until the typing pauses, whichever
        // window the keyboard came to.
        let typing = is_typing(input);
        if popout::quiet_drops(&mut self.pops.quiet, now, typing, KEYS_QUIET) {
            return;
        }
        if typing {
            self.last_key = Some(now);
            self.letters_come(id, input.typed());
        }
        let guard_on = self.options.config.billing_guard;
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        if slot.exited {
            // Nothing is running any more. Enter or Escape dismisses what
            // is left, and the window with it; but not in the moment
            // after the program went.
            let settled = slot
                .exited_at
                .is_none_or(|at| now.saturating_duration_since(at) >= KEYS_QUIET_MOST / 2);
            if pressed
                && settled
                && matches!(input.key, Key::Enter | Key::NumpadEnter | Key::Escape)
            {
                // The rest of this key press comes up in the main
                // window, and is not for the session there.
                self.swallow = Some(input.key);
                self.remove(id);
            }
            return;
        }
        if self.key_meets_prompt(id, input) {
            return;
        }
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        let held = Mods::SHIFT | Mods::CTRL | Mods::ALT | Mods::SUPER;
        let held = input.mods & held;
        let interrupts = (input.key == Key::Escape && held.is_empty())
            || (input.key == Key::C && held == Mods::CTRL);
        let what = if interrupts {
            Sent::Interrupt
        } else if input.action != KeyAction::Release && !modifier_only {
            Sent::Typed
        } else {
            Sent::Passing
        };
        let Some(leave) = slot.leave(guard_on, what) else {
            return;
        };
        let mut answered = false;
        if pressed {
            let ctrl = input.mods.contains(Mods::CTRL);
            let kind = match input.key {
                Key::Escape => UserKey::Cancel,
                Key::C if ctrl => UserKey::Cancel,
                Key::Enter | Key::NumpadEnter => UserKey::Confirm,
                Key::Digit0
                | Key::Digit1
                | Key::Digit2
                | Key::Digit3
                | Key::Digit4
                | Key::Digit5
                | Key::Digit6
                | Key::Digit7
                | Key::Digit8
                | Key::Digit9 => UserKey::Confirm,
                _ => UserKey::Other,
            };
            if !slot.offline() {
                answered = slot.tracker.on_user_key(kind, now);
            }
        }
        slot.session.key(input, leave);
        // (Its preview in the stack glows as it did until this.)
        self.pops.main_stale |= answered;
    }

    /// The pointer moved in a session's own window. Returns whether the
    /// window is to be drawn again.
    fn pop_mouse_move(&mut self, id: SessionId, x: f32, y: f32) -> bool {
        let guard_on = self.options.config.billing_guard;
        // (Under an open picture the pointer is on nothing.)
        let covered = self.viewer_over(Win::Pop(id));
        let dragged = covered && self.viewer_dragged(Win::Pop(id), Vec2::new(x, y));
        let Some((pop, slot)) = self.pop_parts(id) else {
            return false;
        };
        pop.mouse = Vec2::new(x, y);
        pop.mouse_inside = !covered;
        if covered {
            // (What it was on when the picture opened is let go, once.)
            let was_on = pop.hover != PopHover::None || slot.session.pointer_link().is_some();
            return dragged || was_on;
        }
        let at = pop.panel_cell(pop.mouse);
        if let Some(picker) = &mut pop.prompts {
            let changed = picker.hover(at);
            pop.panel_dirty |= changed;
            return changed;
        }
        if let Some(panel) = &mut pop.options {
            let changed = panel.hover(at);
            pop.panel_dirty |= changed;
            return changed;
        }
        // A press kept back on a link: still a click, or by now a drag.
        let mut relinked = false;
        if pop.clicks.holding() {
            relinked = pop.point_link(slot, false);
            let link = slot.session.pointer_link().cloned();
            let slop = links::CLICK_SLOP * pop.scale;
            match pop.clicks.moved(pop.mouse.into(), slop, link.as_ref()) {
                links::Moved::Waiting => return relinked,
                links::Moved::Deliver(from) => {
                    pop.terminal_press(slot, MouseButton::Left, from.into(), false, guard_on);
                }
                links::Moved::Free => {}
            }
        }
        if pop.selecting {
            if let Some(local) = pop.term_point(pop.mouse, true) {
                slot.session.select_drag(local.x, local.y);
            }
            return true;
        }
        // Over the find bar the pointer is the bar's: the program under
        // it hears nothing of it, and no link under it is pointed at.
        if !pop.captured
            && let Some(part) = pop.find_at(pop.mouse)
        {
            let hover = PopHover::Find(part);
            let changed = hover != pop.hover;
            pop.hover = hover;
            let linked = pop.point_link(slot, false);
            return changed || linked || relinked;
        }
        if let Some(local) = pop.term_point(pop.mouse, pop.captured) {
            // A held button travels with the motion, or programs see a
            // plain move instead of a drag.
            let leave = slot.leave(guard_on, Sent::Passing);
            slot.session.mouse(
                MouseInput {
                    action: MouseAction::Motion,
                    button: pop.held.last().copied(),
                    mods: pop.mods,
                    x: local.x,
                    y: local.y,
                },
                leave,
            );
        }
        let hover = pop.hover_at(slot, pop.mouse, guard_on);
        let changed = hover != pop.hover;
        pop.hover = hover;
        let linked = pop.point_link(slot, false);
        // (The pointer coming to a picture's path is what its preview
        // comes of.)
        let stirred = self.viewer_stirred(Win::Pop(id));
        changed || linked || relinked || stirred
    }

    /// A mouse button went down or came up in a session's own window.
    fn pop_mouse_button(&mut self, id: SessionId, button: MouseButton, pressed: bool) {
        let guard_on = self.options.config.billing_guard;
        if !pressed && self.pop_release_told(id, button) {
            return;
        }
        if self.viewer_button(Win::Pop(id), button, pressed) {
            return;
        }
        let Self {
            pops,
            slots,
            links_out,
            clipboard_out,
            scene,
            gpu,
            ..
        } = self;
        let Some(pop) = pops.list.iter_mut().find(|pop| pop.session == id) else {
            return;
        };
        let Some(slot) = slots.iter_mut().find(|slot| slot.session.id == id) else {
            return;
        };
        pop.redraw = true;
        if pressed {
            // (It is down anew: that it came up before went astray.)
            pop.held.retain(|held| *held != button);
            pop.captured = !pop.held.is_empty();
        }
        // A press kept back on a link is let go: a click on the link,
        // which opens it, or not one after all.
        if button == MouseButton::Left
            && !pressed
            && pop.clicks.holding()
            && pop.release_link(slot, guard_on, links_out)
        {
            // (A click on a picture's path is the viewer's.)
            self.viewer_clicks(Win::Pop(id));
            return;
        }
        if pop.prompts.is_some() {
            if pressed && button == MouseButton::Left {
                pop.title_pressed();
                // A click outside the picker dismisses it.
                let action = match pop.panel_cell(pop.mouse) {
                    Some((col, row)) => pop
                        .prompts
                        .as_mut()
                        .map_or(picker::Action::None, |picker| picker.click(col, row)),
                    None => picker::Action::Close,
                };
                self.apply_prompts_in(id, action);
            }
            return;
        }
        if pop.options.is_some() {
            if pressed && button == MouseButton::Left {
                pop.title_pressed();
                self.pop_options_click(id);
            }
            return;
        }
        if pressed {
            if button == MouseButton::Left {
                // A press still kept back had its release go astray.
                pop.clicks.cancel();
                if pop.title_pressed() {
                    return;
                }
                match pop.hover_at(slot, pop.mouse, guard_on) {
                    PopHover::Tag => {
                        self.open_prompts_in(id);
                        return;
                    }
                    PopHover::OptionsTag => {
                        self.open_options_in(id);
                        return;
                    }
                    PopHover::DictateTag => {
                        self.dictation_pressed(Win::Pop(id));
                        return;
                    }
                    PopHover::GuardButton => {
                        self.accept_guard(id);
                        return;
                    }
                    // A click beside the button, on what holds the typing
                    // back, is not one on what is under that.
                    PopHover::Guard => return,
                    PopHover::Find(part) => {
                        match part {
                            search::Part::Field => {}
                            search::Part::Older => self.pop_find_step(id, true),
                            search::Part::Newer => self.pop_find_step(id, false),
                            search::Part::Close => self.pop_find_close(id),
                        }
                        return;
                    }
                    PopHover::None => {}
                }
            }
            if button == MouseButton::Right
                && let Some(copied) = pop.copy_link(slot, || scene.create_button(gpu))
            {
                if let Copying::Text(text) = copied {
                    *clipboard_out = Some(text);
                }
                return;
            }
            let twice = match pop.press_link(slot, button) {
                links::Press::Held => return,
                links::Press::Twice => true,
                links::Press::Ordinary => false,
            };
            pop.terminal_press(slot, button, pop.mouse, twice, guard_on);
        } else if pop.selecting && button == MouseButton::Left {
            pop.selecting = false;
            if let Some(local) = pop.term_point(pop.mouse, true) {
                slot.session.select_release(local.x, local.y);
            }
        }
    }

    /// As in the main window: a button came up that the program was told went down.
    fn pop_release_told(&mut self, id: SessionId, button: MouseButton) -> bool {
        let guard_on = self.options.config.billing_guard;
        let Some((pop, slot)) = self.pop_parts(id) else {
            return false;
        };
        let Some(at) = pop.held.iter().position(|held| *held == button) else {
            return false;
        };
        pop.held.remove(at);
        pop.captured = !pop.held.is_empty();
        pop.redraw = true;
        if let Some(local) = pop.term_point(pop.mouse, true) {
            let leave = slot.leave(guard_on, Sent::Passing);
            let release = MouseInput {
                action: MouseAction::Release,
                button: Some(button),
                mods: pop.mods,
                x: local.x,
                y: local.y,
            };
            slot.session.mouse(release, leave);
        }
        true
    }

    /// How high a line of a session's own window is, in physical pixels.
    pub(super) fn pop_line(&self, id: SessionId) -> f32 {
        let pop = self.pops.get(id);
        pop.map_or(1.0, |pop| pop.surface.grid().cell_h as f32)
    }

    /// Whether the pointer is on the terminal in a session's own window.
    pub(super) fn pop_on_terminal(&self, id: SessionId) -> bool {
        let pop = self.pops.get(id).filter(|pop| !pop.panel_up());
        pop.is_some_and(|pop| pop.term_point(pop.mouse, false).is_some())
    }

    /// Scroll the program in a session's own window sideways.
    pub(super) fn pop_aside(&mut self, id: SessionId, pixels: f32, line: f32) {
        let guard_on = self.options.config.billing_guard;
        let Some((pop, slot)) = self.pop_parts(id) else {
            return;
        };
        if pop.panel_up() {
            return;
        }
        let Some(at) = pop.term_point(pop.mouse, false) else {
            return;
        };
        let steps = super::aside::whole(&mut pop.aside_accum, pixels, line);
        let leave = slot.leave(guard_on, Sent::Passing);
        let mods = pop.mods;
        slot.session.scroll_aside(steps, at.x, at.y, mods, leave);
        pop.redraw = true;
    }

    /// Scroll a session's own window by a distance in physical pixels.
    fn pop_scroll(&mut self, id: SessionId, pixels: f32) {
        let guard_on = self.options.config.billing_guard;
        if self.viewer_over(Win::Pop(id)) {
            self.viewer_scroll(Win::Pop(id), pixels);
            return;
        }
        let Some((pop, slot)) = self.pop_parts(id) else {
            return;
        };
        if pop.panel_up() {
            return;
        }
        let cell_h = pop.surface.grid().cell_h as f32;
        let Some(local) = pop.term_point(pop.mouse, false) else {
            return;
        };
        pop.scroll_accum += pixels;
        let lines = (pop.scroll_accum / cell_h).trunc();
        if lines == 0.0 {
            return;
        }
        pop.scroll_accum -= lines * cell_h;
        // (Held back from the program, the wheel still scrolls what the
        // terminal itself keeps.)
        let leave = slot.leave(guard_on, Sent::Passing);
        slot.session
            .scroll(lines as i32, local.x, local.y, pop.mods, leave);
        pop.redraw = true;
    }

    /// Text typed or pasted into a session's own window: into the picker
    /// while it is open there, and otherwise into the session.
    fn pop_text(&mut self, id: SessionId, text: &str, pasted: bool) {
        let now = Instant::now();
        let open = self.pops.get(id).is_some_and(|pop| pop.prompts.is_some());
        // (Dropped with the keys, after the session they were for went;
        // what is typed into the picker is the picker's.)
        if !open && !pasted && popout::quiet_drops(&mut self.pops.quiet, now, true, KEYS_QUIET) {
            return;
        }
        self.last_key = Some(now);
        let Some((pop, slot)) = self.pop_parts(id) else {
            return;
        };
        pop.redraw = true;
        if let Some(picker) = &mut pop.prompts {
            picker.text(text);
            pop.panel_dirty = true;
            return;
        }
        // The session's options take no typing. The find bar takes all
        // of it: typed, pasted or composed, it is something to look for.
        match popout::front(false, pop.options.is_some(), pop.find.is_some()) {
            popout::Front::Options => return,
            popout::Front::Find => {
                self.pop_find_typed(id, text);
                return;
            }
            popout::Front::Picker | popout::Front::Session => {}
        }
        if slot.exited {
            return;
        }
        let text = text.to_owned();
        let piece = if pasted {
            Piece::Pasted(text)
        } else {
            Piece::Text(text)
        };
        self.put_in(id, piece);
    }

    // ---- by window -----------------------------------------------------
    //
    // What happens in one of the app's windows, said with the window it
    // happened in: the main window's own entry points, or those of a
    // session's own.

    pub fn key_in(&mut self, win: Win, input: &KeyInput) -> KeyOutcome {
        match win {
            Win::Main => self.key(input),
            Win::Pop(id) => {
                self.pops.news();
                // (The rest of a shortcut that moved the keyboard here.)
                if self.pops.held_drops(input) || self.return_held(input) {
                    return KeyOutcome::Handled;
                }
                if is_typing(input) {
                    self.user_acts();
                }
                let asked = self.pops.asked();
                let outcome = self.pop_key(id, input);
                self.pops.key_done(input, asked);
                outcome
            }
            Win::Adjutant => {
                self.pops.news();
                if self.pops.held_drops(input) {
                    return KeyOutcome::Handled;
                }
                let asked = self.pops.asked();
                let outcome = self.adjutant_key(input);
                self.pops.key_done(input, asked);
                outcome
            }
        }
    }

    /// Text that arrives whole, from an input method, dictation or the
    /// like (see `text`).
    pub fn text_in(&mut self, win: Win, text: &str) {
        self.pops.news();
        self.user_acts();
        // (Under an open picture nothing is typed into the session. A Markdown
        // file's page has a find bar, which takes it.)
        if self.viewer_over(win) {
            self.end_composing(win);
            return self.viewer.put_in_find(win, &crate::compose::typed(text));
        }
        match win {
            Win::Main => self.text(text),
            Win::Pop(id) => {
                self.end_composing(win);
                let text = crate::compose::typed(text);
                if !text.is_empty() {
                    self.pop_text(id, &text, false);
                }
            }
            Win::Adjutant => self.adjutant_text(text, false),
        }
    }

    /// Text pasted in a window. (What is on the clipboard may be more than
    /// that: see `paste_from`.)
    pub fn paste_in(&mut self, win: Win, text: &str) {
        self.pops.news();
        // (Nothing is typed into a session under an open picture: see
        // `text_in`.)
        if self.viewer_over(win) {
            return self.viewer.put_in_find(win, text);
        }
        match win {
            Win::Main => self.paste(text),
            Win::Pop(id) => self.pop_text(id, text, true),
            Win::Adjutant => self.adjutant_text(text, true),
        }
    }

    pub fn set_mods_in(&mut self, win: Win, mods: Mods) {
        match win {
            Win::Main => self.set_mods(mods),
            Win::Pop(id) => {
                self.pops.cmd(win, mods);
                if let Some(pop) = self.pops.get_mut(id) {
                    pop.mods = mods;
                }
            }
            Win::Adjutant => {
                self.pops.cmd(win, mods);
                self.adjutant_mods(mods);
            }
        }
    }

    /// The pointer moved. Returns whether the window is to be drawn again.
    pub fn mouse_move_in(&mut self, win: Win, x: f32, y: f32) -> bool {
        match win {
            Win::Main => self.mouse_move(x, y),
            Win::Pop(id) => self.pop_mouse_move(id, x, y),
            Win::Adjutant => self.adjutant_mouse_move(x, y),
        }
    }

    /// The pointer left the window.
    pub fn mouse_left_in(&mut self, win: Win) {
        self.pops.news();
        match win {
            Win::Main => self.mouse_left(),
            Win::Pop(id) => {
                if let Some((pop, slot)) = self.pop_parts(id) {
                    pop.mouse_inside = false;
                    pop.hover = PopHover::None;
                    pop.point_link(slot, false);
                    if let Some(picker) = &mut pop.prompts {
                        pop.panel_dirty |= picker.hover(None);
                    }
                    if let Some(panel) = &mut pop.options {
                        pop.panel_dirty |= panel.hover(None);
                    }
                    pop.redraw = true;
                }
            }
            Win::Adjutant => self.adjutant_mouse_left(),
        }
    }

    pub fn mouse_button_in(&mut self, win: Win, button: MouseButton, pressed: bool) {
        self.pops.news();
        if pressed {
            // (Something else was done since Cmd+W brought a session
            // back: the next Cmd+W is meant.)
            self.pops.back = popout::Back::default();
        }
        if pressed && win != Win::Main {
            self.user_acts();
        }
        match win {
            Win::Main => self.mouse_button(button, pressed),
            Win::Pop(id) => self.pop_mouse_button(id, button, pressed),
            Win::Adjutant => self.adjutant_mouse_button(button, pressed),
        }
    }

    /// A mouse wheel turned by so many notches.
    pub fn wheel_in(&mut self, win: Win, notches: f32) {
        self.pops.news();
        match win {
            Win::Main => self.wheel(notches),
            Win::Pop(id) => {
                let line = self
                    .pops
                    .get(id)
                    .map_or(0.0, |pop| pop.surface.grid().cell_h as f32);
                self.pop_scroll(id, notches * 3.0 * line);
            }
            Win::Adjutant => self.adjutant_scroll(notches * 3.0 * self.adjutant_line()),
        }
    }

    /// Scroll by a distance in physical pixels.
    pub fn scroll_in(&mut self, win: Win, pixels: f32) {
        self.pops.news();
        match win {
            Win::Main => self.scroll(pixels),
            Win::Pop(id) => self.pop_scroll(id, pixels),
            Win::Adjutant => self.adjutant_scroll(pixels),
        }
    }

    /// Files were dropped on a window. On a session's own they are for
    /// that session, wherever in the window they were dropped; with the
    /// picker open there, for nobody.
    pub fn drop_files_in(&mut self, win: Win, at: Option<(f32, f32)>, paths: Vec<PathBuf>) {
        self.pops.news();
        // (Nothing is typed into a session under an open picture.)
        if self.viewer_over(win) {
            return;
        }
        match win {
            Win::Main => self.drop_files(at, paths),
            Win::Pop(id) => {
                let free = self.pops.get(id).is_some_and(|pop| !pop.panel_up());
                if free && !paths.is_empty() {
                    self.drop_on(id, paths);
                    if let Some(pop) = self.pops.get_mut(id) {
                        pop.redraw = true;
                    }
                }
            }
            // (Nothing there takes a file, and no session gets it instead.)
            Win::Adjutant => {}
        }
    }

    /// A window has the keyboard, or has it no longer.
    pub fn set_focused_in(&mut self, win: Win, focused: bool) {
        self.pops.news();
        match win {
            Win::Main => self.set_window_focused(focused),
            Win::Pop(id) => {
                let Some((pop, slot)) = self.pop_parts(id) else {
                    return;
                };
                if focused && !pop.focused {
                    pop.focused_at = Some(Instant::now());
                }
                // (A window with the keyboard is one that can be seen,
                // whatever was last heard of that.)
                pop.visible |= focused;
                pop.focused = focused;
                pop.redraw = true;
                let lost = !focused;
                if !focused {
                    // Whatever was held is let go where it is.
                    pop.clicks.cancel();
                    // And the pointer is on nothing here any more: a
                    // window without the keyboard hears nothing of where
                    // it moves, and what it was last over would stay lit.
                    pop.mouse_inside = false;
                    pop.hover = PopHover::None;
                    pop.point_link(slot, false);
                    if let Some(picker) = &mut pop.prompts {
                        pop.panel_dirty |= picker.hover(None);
                    }
                    if let Some(panel) = &mut pop.options {
                        pop.panel_dirty |= panel.hover(None);
                    }
                }
                slot.session.set_focused(focused);
                if focused {
                    // What waited unseen is seen now: also in the main window,
                    // where it was marked unread.
                    self.desk.seen();
                    self.pops.main_is_stale();
                } else {
                    self.end_composing(win);
                }
                if lost {
                    // A dictation here stops with the keyboard's going.
                    self.dictation_unseen();
                }
            }
            Win::Adjutant => self.adjutant_set_focused(focused),
        }
    }

    /// A window has come into sight, or gone out of it.
    pub fn set_visible_in(&mut self, win: Win, visible: bool) {
        self.pops.news();
        match win {
            Win::Main => self.set_window_visible(visible),
            Win::Pop(id) => {
                self.viewer.seen(win, visible);
                if let Some(pop) = self.pops.get_mut(id) {
                    pop.visible = visible;
                    pop.redraw |= visible;
                }
                if !visible {
                    self.dictation_unseen();
                }
            }
            Win::Adjutant => self.adjutant_set_visible(visible),
        }
    }

    pub fn set_viewport_in(
        &mut self,
        win: Win,
        viewport: (u32, u32),
        scale: f32,
        top_inset: f32,
    ) -> Result<()> {
        match win {
            Win::Main => self.set_viewport(viewport, scale, top_inset),
            Win::Pop(id) => self.set_popout_viewport(id, viewport, scale, top_inset),
            Win::Adjutant => self.set_adjutant_viewport(viewport, scale, top_inset),
        }
    }

    /// Draw a window into `target`.
    pub fn render_in(&mut self, win: Win, target: &wgpu::TextureView) -> Result<FrameInfo> {
        match win {
            Win::Main => self.render(target),
            Win::Pop(id) => self.render_popout(id, target),
            Win::Adjutant => self.render_adjutant(target),
        }
    }

    /// Whether a window's title bar has been double-clicked since last
    /// asked.
    pub fn take_title_double_click_in(&mut self, win: Win) -> bool {
        match win {
            Win::Main => self.take_title_double_click(),
            Win::Pop(id) => self
                .pops
                .get_mut(id)
                .is_some_and(|pop| std::mem::take(&mut pop.title_double_click)),
            Win::Adjutant => self.adjutant_title_double_click(),
        }
    }

    /// Whether the pointer in a window is to be shown as a pointing
    /// hand: it is on a link (or, in the main window, on a present).
    pub fn pointing_in(&self, win: Win) -> bool {
        match win {
            Win::Main => self.over_link() || self.over_present(),
            Win::Pop(id) => {
                let on_link = |slot: &Slot| slot.session.pointer_link().is_some();
                self.pops.has(id)
                    && (self.viewer.points_at_link(win) || self.slot(id).is_some_and(on_link))
            }
            Win::Adjutant => self.adjutant_points(),
        }
    }

    // ---- diagnostics ---------------------------------------------------

    /// One line for each session in a window of its own.
    pub(super) fn describe_popouts(&self) -> Vec<String> {
        let now = Instant::now();
        self.pops
            .list
            .iter()
            .map(|pop| {
                let s = pop.scale;
                let grid = pop.surface.grid();
                let bar = pop.shown;
                let color = |c: [f32; 3]| {
                    if c == crate::stage::GREEN {
                        "green"
                    } else if c == crate::stage::ORANGE {
                        "orange"
                    } else {
                        "other"
                    }
                };
                let bar = if bar.level <= 0.0 {
                    "none".to_owned()
                } else {
                    format!(
                        "{}{} level={:.2} left={:.2}",
                        color(bar.color),
                        bar.edge
                            .map(|edge| format!("/{}", color(edge)))
                            .unwrap_or_default(),
                        bar.level,
                        bar.progress
                    )
                };
                let title = self.session_title(pop.session).unwrap_or_default();
                let label = match pop.title.as_ref().map(|label| &label.text) {
                    Some(LabelKey::Session(text)) => {
                        let cols = usize::from(pop.title.as_ref().map_or(0, |l| l.surface.grid().cols));
                        let cells = label_rows(text, cols, false);
                        let mut line = vec![' '; cols];
                        for cell in cells.iter().flatten() {
                            if let (CellText::Char(c), Some(at)) =
                                (&cell.text, line.get_mut(usize::from(cell.x)))
                            {
                                *at = *c;
                            }
                        }
                        let line: String = line.into_iter().collect();
                        line.split_whitespace().collect::<Vec<_>>().join(" ")
                    }
                    _ => String::new(),
                };
                let said = |label: Option<&Label>| match label.map(|l| &l.text) {
                    Some(LabelKey::Tag(key)) => key.trim().to_owned(),
                    _ => String::new(),
                };
                let lines = |label: Option<&Label>| match label.map(|l| &l.text) {
                    Some(LabelKey::Tag(key)) => key.lines().collect::<Vec<_>>().join(" / "),
                    _ => String::new(),
                };
                let mut line = format!(
                    "popout: session {} size={}x{} scale={} grid={}x{} focused={} visible={} bar={bar} title={title:?} label={label:?}",
                    pop.session,
                    (pop.viewport.0 as f32 / s).round(),
                    (pop.viewport.1 as f32 / s).round(),
                    s,
                    grid.cols,
                    grid.rows,
                    pop.focused,
                    pop.visible,
                );
                if let Some(label) = &pop.waiting {
                    line.push_str(&format!(" others={:?}", said(Some(label))));
                }
                if let Some((_, params)) = pop.tag_params() {
                    let at = params.center / s;
                    line.push_str(&format!(" tag={:.0},{:.0}", at.x, at.y));
                }
                if let Some((_, params)) = pop.options_tag_params() {
                    let at = params.center / s;
                    line.push_str(&format!(" options_tag={:.0},{:.0}", at.x, at.y));
                }
                if let Some(slot) = self.slot(pop.session) {
                    let on = self.options.config.billing_guard;
                    if let Some((_, button, ..)) = pop.guard_params(slot, on, now) {
                        let at = button.center / s;
                        line.push_str(&format!(" held_back button={:.0},{:.0}", at.x, at.y));
                    }
                    if pop.billing_params(slot).is_some() {
                        // (What it was drawn from: its lines, then its
                        // colour.)
                        let key = lines(pop.billing_note.as_ref());
                        let words = key.rsplit_once(" / ").map_or("", |(words, _)| words);
                        line.push_str(&format!(" banner={words:?}"));
                    }
                    if let Some((sign, note)) = pop.unlinked_params(slot) {
                        let at = sign.center / s;
                        line.push_str(&format!(
                            " unlinked={:.0}@{:.0},{:.0}",
                            sign.size.x / s,
                            at.x,
                            at.y
                        ));
                        if note.is_some() {
                            line.push_str(&format!(" note={:?}", lines(pop.unlinked_note.as_ref())));
                        }
                    }
                    if let Some(link) = slot.session.pointer_link() {
                        line.push_str(&format!(" link={}", link.target));
                    }
                }
                if pop.prompts.is_some() {
                    line.push_str(" prompt picker: open");
                }
                if pop.options.is_some() {
                    line.push_str(" session options: open");
                    if let Some((_, at, fit)) = pop.panel_geometry() {
                        line.push_str(&format!(" at={:.0},{:.0} drawn at {fit:.2}", at.x / s, at.y / s));
                    }
                }
                if let Some((info, drawn)) = pop.last {
                    let wake = info.deadline.map_or("none".to_owned(), |at| {
                        format!("{}ms", at.saturating_duration_since(drawn).as_millis())
                    });
                    line.push_str(&format!(" frame: animating={} wake={wake}", info.animating));
                }
                // The find bar and the options open in this window, as
                // the main window's are described.
                let mut more = Vec::new();
                if let Some(slot) = self.slot(pop.session) {
                    more.extend(pop.describe_find(slot));
                }
                if let Some(panel) = &pop.options {
                    let id = pop.session;
                    more.extend(
                        panel
                            .describe()
                            .into_iter()
                            .map(|said| format!("session {id}'s own window: {said}")),
                    );
                }
                for said in more {
                    line.push('\n');
                    line.push_str(&said);
                }
                line
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_dropped_on_a_previews_buttons_is_for_that_previews_session() {
        // On a window or a preview, or on either of a preview's buttons:
        // the session that is there, whichever has the keyboard.
        for under in [
            Hover::Pane(7),
            Hover::Stack(7),
            Hover::StackClose(7),
            Hover::StackPop(7),
            Hover::Guard(7),
            Hover::GuardButton(7),
        ] {
            assert_eq!(dropped_on(Some(under)), Some(7), "{under:?}");
        }
        // On nothing that is a session's, or nowhere known: nobody's in
        // particular (the session with the keyboard takes it).
        assert_eq!(dropped_on(Some(Hover::None)), None);
        assert_eq!(dropped_on(Some(Hover::NewButton)), None);
        assert_eq!(dropped_on(None), None);
    }

    fn label(title: &str) -> LabelText {
        LabelText {
            chip: None,
            name: "storefront".into(),
            lead: String::new(),
            title: Some(title.into()),
            problem: false,
            context: Some(38),
            cap: None,
            details: vec!["Opus 5.5 · high".into(), "Opus 5.5".into()],
            paid: Some(("API · $1.20".into(), "API".into())),
            unsigned: false,
            rc: false,
            agents: 0,
            unread: false,
        }
    }

    #[test]
    fn a_narrow_title_line_keeps_the_percentage_and_says_the_count_in_words_or_not_at_all() {
        use crate::session::text_cells;
        let whole = label("Fix cart total rounding");
        let left = text_cells(&whole.name) + 3 + text_cells("Fix cart total rounding");
        // Room for everything: nothing is taken out.
        let (text, waiting) = title_text(whole.clone(), 2, 120);
        assert_eq!(text, whole);
        assert_eq!(waiting, " 2 waiting ");
        // Every width down to nothing: the count is whole words or
        // nothing, and what is left of name and title fits beside what
        // stays.
        for line in 0..120 {
            let (text, waiting) = title_text(whole.clone(), 2, line);
            assert!(waiting.is_empty() || waiting == " 2 waiting ", "{line}");
            if !waiting.is_empty() {
                // (Said only beside a title that is whole.)
                assert_eq!(text.title, whole.title, "{line}");
            }
            let now = text_cells(&text.name) + text.title.as_ref().map_or(0, |t| text_cells(t) + 3);
            assert!(now <= left, "{line}");
            assert!(text.details.len() <= whole.details.len());
        }
        // Narrow: no count, no model, the title cut and the name whole.
        let (text, waiting) = title_text(whole.clone(), 2, 36);
        assert_eq!(waiting, "");
        assert!(text.details.is_empty());
        assert_eq!(text.name, "storefront");
        assert!(text.title.as_ref().is_some_and(|t| t.ends_with('…')));
        assert_eq!(text.context, Some(38));
    }
}
