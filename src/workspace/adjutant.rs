//! Adjutant in the workspace: its window, drawn and worked as those of sessions
//! popped out are (see `popout`), and the engine behind it, which runs for as long
//! as Adjutant is switched on, whether or not the window is open.
//!
//! What the window has in hand, what is where in it and what comes of a key or a
//! click are `crate::adjutant`'s, which needs neither a window nor a GPU. Here a
//! page of it is drawn, what is typed and clicked in it is handed on, and what is
//! to be done about it is done: `handing` has a request go to a session and tells
//! the engine how that does, `macs` finds out what there is on every machine.
//!
//! Nothing that is typed, pasted or composed in this window goes to a session, and
//! nothing that is typed in another comes here.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
};

use super::*;
use crate::{
    adjutant::{
        self as engine, Command,
        colours::Colours,
        page::{Mark, Metrics, Page, Span},
        text,
        window::{Act, Window},
    },
    clipboard::Front,
    popout::{Order, Win},
};

pub(super) mod handing;
mod macs;

/// How much larger titles are than the rest.
const TITLE: f32 = 1.18;
/// How many pictures of words are kept at the most, and for how many frames one
/// that is not in sight is.
const WORDS_MOST: usize = 800;
const WORDS_KEPT: u64 = 200;
/// And how many bytes of them there are at the most, but for those in sight. (A long mail
/// on a sharp display comes to hundreds of megabytes, and they would stay for as long as
/// nothing is drawn.)
const WORDS_BYTES: u64 = 64 << 20;

/// Adjutant, while it is switched on.
pub(super) struct Adjutant {
    engine: engine::Adjutant,
    window: Window,
    /// The window's own part, while it is open.
    drawn: Option<Drawn>,
    handing: handing::Handing,
    macs: macs::Macs,
    /// Its window could not be made, which is still to be said: there is no session up to
    /// say it over.
    failed: bool,
}

/// Some words as a picture, and when it was last wanted.
struct Words {
    label: Label,
    used: u64,
}

impl Words {
    fn bytes(&self) -> u64 {
        let surface = &self.label.surface;
        u64::from(surface.width()) * u64::from(surface.height()) * 4
    }
}

/// What the window is drawn with.
struct Drawn {
    viewport: (u32, u32),
    scale: f32,
    top_inset: f32,
    term: TermRenderer,
    title: TermRenderer,
    /// The settings name another font.
    refont: bool,
    /// Every shape there is, whatever its size, is drawn by this.
    shape: TileGpu,
    words: HashMap<u64, Words>,
    frame: u64,
    colours: Colours,
    visible: bool,
    redraw: bool,
    /// The last press on the title bar's row, and whether it was the second of two.
    title_press: Option<(Instant, Vec2)>,
    title_double_click: bool,
    mouse: Vec2,
    mods: Mods,
    scroll: f32,
}

impl Drawn {
    fn metrics(&self) -> Metrics {
        let (cell, title) = (self.term.cell_metrics(), self.title.cell_metrics());
        Metrics {
            scale: self.scale,
            cell: (cell.width as f32, cell.height as f32),
            title: (title.width as f32, title.height as f32),
        }
    }

    fn size(&self) -> (f32, f32) {
        (self.viewport.0 as f32, self.viewport.1 as f32)
    }
}

/// The cells of some rows of words, each in its place, and how many columns they
/// take.
fn cells(rows: &[Vec<Span>]) -> (Vec<Vec<Cell>>, u16) {
    let mut widest = 1u16;
    let rows = rows
        .iter()
        .map(|spans| {
            let mut x = 0u16;
            let mut row = Vec::new();
            for span in spans {
                for glyph in text::glyphs(&span.text) {
                    if glyph.cells == 0 {
                        continue;
                    }
                    let part = &span.text[glyph.from..glyph.to];
                    let mut chars = part.chars();
                    let first = chars.next().unwrap_or(' ');
                    let one = chars.next().is_none();
                    let blank = one && first.is_whitespace();
                    let mut flags = if span.bold { cell_flags::BOLD } else { 0 };
                    if glyph.cells > 1 {
                        flags |= cell_flags::WIDE;
                    }
                    let cell = |x: u16, text: CellText, flags: u8| Cell {
                        x,
                        text,
                        fg: span.ink,
                        bg: span.back,
                        flags,
                        underline: if span.under {
                            UnderlineStyle::Single
                        } else {
                            UnderlineStyle::None
                        },
                        underline_color: span.ink,
                    };
                    if !blank || span.back.is_some() || span.under {
                        let text = match (blank, one) {
                            (true, _) => CellText::None,
                            (_, true) => CellText::Char(first),
                            _ => CellText::Cluster(part.into()),
                        };
                        row.push(cell(x, text, flags));
                        // (What is behind a wide character is behind both its
                        // cells.)
                        if glyph.cells > 1 && (span.back.is_some() || span.under) {
                            row.push(cell(x + 1, CellText::None, 0));
                        }
                    }
                    x = x.saturating_add(glyph.cells);
                }
            }
            widest = widest.max(x);
            row
        })
        .collect();
    (rows, widest)
}

fn solid(rgb: [u8; 3]) -> [f32; 4] {
    let [r, g, b] = rgb.map(|c| f32::from(c) / 255.0);
    [r, g, b, 1.0]
}

impl Drawn {
    fn key(rows: &[Vec<Span>], title: bool) -> u64 {
        let mut hasher = DefaultHasher::new();
        (rows, title).hash(&mut hasher);
        hasher.finish()
    }

    /// Have a picture of every word on the page.
    fn draw_words(
        &mut self,
        page: &Page,
        gpu: &Gpu,
        scene: &Scene,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        self.frame += 1;
        let frame = self.frame;
        let line = self.metrics().line() as u32;
        for mark in &page.marks {
            let Mark::Words { rows, title, .. } = mark else {
                continue;
            };
            let key = Self::key(rows, *title);
            if let Some(words) = self.words.get_mut(&key) {
                words.used = frame;
                continue;
            }
            let term = if *title {
                &mut self.title
            } else {
                &mut self.term
            };
            let cell = term.cell_metrics();
            let (cells, cols) = cells(rows);
            let grid = Grid {
                cols,
                rows: rows.len().max(1) as u16,
                cell_w: cell.width,
                // (Rows of text to be read are further apart than a terminal's.)
                cell_h: if *title { cell.height } else { line },
                pad: 0,
                top: 0,
            };
            let label = note_label(term, gpu, scene, encoder, cells, String::new(), grid);
            self.words.insert(key, Words { label, used: frame });
        }
        let most = self.words.len() > WORDS_MOST;
        self.words
            .retain(|_, words| words.used == frame || (!most && frame - words.used < WORDS_KEPT));
        let mut held: u64 = self.words.values().map(Words::bytes).sum();
        if held <= WORDS_BYTES {
            return;
        }
        let unseen = self.words.iter().filter(|(_, words)| words.used != frame);
        let mut unseen: Vec<(u64, u64)> = unseen.map(|(key, words)| (words.used, *key)).collect();
        // (Those that were wanted the longest ago go first.)
        unseen.sort_unstable();
        for (_, key) in unseen {
            if held <= WORDS_BYTES {
                break;
            }
            held -= self.words.remove(&key).map_or(0, |words| words.bytes());
        }
    }

    /// The page as tiles, back to front.
    fn tiles(&self, page: &Page) -> Vec<(&TileGpu, TileParams)> {
        let lead = ((self.metrics().line() - self.metrics().cell.1) / 2.0).floor();
        let mut tiles = Vec::with_capacity(page.marks.len());
        for mark in &page.marks {
            match mark {
                Mark::Shape {
                    rect,
                    radius,
                    fill,
                    edge,
                    clip,
                } => {
                    if rect.w < 0.5 || rect.h < 0.5 {
                        continue;
                    }
                    let center = Vec3::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0, 0.0);
                    let (ink, width) = edge.unwrap_or(([0; 3], 0.0));
                    tiles.push((
                        &self.shape,
                        TileParams {
                            icon: Icon::Blank,
                            fill: fill.map_or([0.0; 4], solid),
                            radius: radius.min(rect.w / 2.0).min(rect.h / 2.0),
                            border_color: if width > 0.0 { solid(ink) } else { [0.0; 4] },
                            border_width: width,
                            clip: *clip,
                            ..TileParams::plain(center, Vec2::new(rect.w, rect.h))
                        },
                    ));
                }
                Mark::Words {
                    rect,
                    rows,
                    title,
                    clip,
                } => {
                    let Some(words) = self.words.get(&Self::key(rows, *title)) else {
                        continue;
                    };
                    let surface = &words.label.surface;
                    let size = Vec2::new(surface.width() as f32, surface.height() as f32);
                    // (On whole pixels, so that letters are as sharp as they are
                    // drawn.)
                    let top = rect.y + if *title { 0.0 } else { lead };
                    let corner = Vec2::new(rect.x, top).round();
                    let center = (corner + size / 2.0).extend(0.0);
                    tiles.push((
                        &words.label.tile,
                        TileParams {
                            clip: *clip,
                            ..TileParams::plain(center, size)
                        },
                    ));
                }
            }
        }
        tiles
    }
}

impl Workspace {
    // ---- on and off --------------------------------------------------------

    /// Whether Adjutant is switched on.
    pub(super) fn has_adjutant(&self) -> bool {
        self.options.config.adjutant
    }

    /// Start the engine or let it go, as the settings have it. Off, there is
    /// nothing of it: no thread, no window, and nothing is read or written.
    pub(in crate::workspace) fn tend_switch(&mut self) {
        let on = self.has_adjutant();
        if on == self.adjutant.is_some() {
            return;
        }
        self.tags = Default::default();
        self.pops.main_is_stale();
        if !on {
            // (Before it goes: nobody else knows who was asked.)
            self.want_no_last();
            self.drop_handed();
            self.close_adjutant();
            // (Its thread ends as its end of the channel goes.)
            self.adjutant = None;
            return;
        }
        let state = self.options.state_dir.as_deref();
        let engine = engine::start(self.options.made_up, state, self.waker.clone());
        let metrics = Metrics {
            scale: 1.0,
            cell: (8.0, 17.0),
            title: (9.0, 20.0),
        };
        self.adjutant = Some(Box::new(Adjutant {
            engine,
            window: Window::new(metrics, (1.0, 1.0), 0.0),
            drawn: None,
            handing: handing::Handing::default(),
            macs: macs::Macs::default(),
            failed: false,
        }));
        if let Some(adjutant) = &mut self.adjutant {
            adjutant.window.option_as_alt = self.options.option_as_alt;
        }
        self.look_at_macs(true);
        // It was open when the app last went.
        if self.adjutant_was_open() {
            self.pops.ask(Order::OpenAdjutant { quiet: true });
        }
    }

    /// No window could be made for it, or the one there was failed. The main window says
    /// so, over the session that is up there.
    pub fn adjutant_failed(&mut self) {
        self.close_adjutant();
        if let Some(adjutant) = &mut self.adjutant {
            adjutant.failed = true;
        }
        self.say_adjutant_failed();
    }

    fn say_adjutant_failed(&mut self) {
        let failed = self.adjutant.as_ref().is_some_and(|a| a.failed);
        let Some(id) = self.active.filter(|_| failed) else {
            return;
        };
        if let Some(slot) = self.slot_mut(id) {
            slot.note = Some(problem_note("Adjutant's window couldn't open".to_owned()));
            self.pops.touch(id);
            self.pops.main_is_stale();
            if let Some(adjutant) = &mut self.adjutant {
                adjutant.failed = false;
            }
        }
    }

    /// Have all that it has kept deleted, and every sign-in: it is about to be switched
    /// off. (It ends only once that is done.)
    pub(in crate::workspace) fn forget_adjutant(&mut self) {
        self.tell_engine(Command::Forget);
    }

    /// Whether the window was open when the app last went: known from where its
    /// place is kept.
    fn adjutant_was_open(&self) -> bool {
        let dir = self.options.state_dir.as_deref();
        self.remembers() && dir.is_some_and(|dir| dir.join(OPEN_FILE).exists())
    }

    fn keep_open(&self, open: bool) {
        let Some(dir) = self
            .options
            .state_dir
            .as_deref()
            .filter(|_| self.remembers())
        else {
            return;
        };
        let file = dir.join(OPEN_FILE);
        let done = if open {
            std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&file, b""))
        } else {
            match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        };
        if let Err(e) = done {
            log::warn!("could not note whether Adjutant is open: {e}");
        }
    }

    /// Ask for the window, or have it come forward if it is open.
    fn ask_adjutant(&mut self) {
        let Some(adjutant) = &self.adjutant else {
            return;
        };
        if adjutant.drawn.is_some() {
            self.pops.raise(Win::Adjutant);
        } else {
            self.pops.ask(Order::OpenAdjutant { quiet: false });
        }
    }

    /// The key or the button in the main window.
    pub(super) fn show_adjutant(&mut self) {
        if self.has_adjutant() {
            self.tend_switch();
            self.ask_adjutant();
        }
    }

    /// A window is there for it, `viewport` pixels large on a display of `scale`.
    /// False, with nothing changed, if it is not wanted.
    pub fn open_adjutant(
        &mut self,
        viewport: (u32, u32),
        scale: f32,
        top_inset: f32,
    ) -> Result<bool> {
        let font = self.options.font();
        let colours = Colours::of(&self.theme);
        let Some(adjutant) = self.adjutant.as_mut().filter(|a| a.drawn.is_none()) else {
            return Ok(false);
        };
        let drawn = Drawn {
            viewport,
            scale,
            top_inset,
            term: TermRenderer::new(&self.gpu, font.load(scale)?),
            title: TermRenderer::new(&self.gpu, font.load(scale * TITLE)?),
            refont: false,
            shape: self.scene.create_button(&self.gpu),
            words: HashMap::new(),
            frame: 0,
            colours,
            visible: true,
            redraw: true,
            title_press: None,
            title_double_click: false,
            mouse: Vec2::ZERO,
            mods: Mods::empty(),
            scroll: 0.0,
        };
        let window = &mut adjutant.window;
        window.resize(drawn.metrics(), drawn.size(), top_inset);
        let acts = window.choose_first();
        adjutant.drawn = Some(drawn);
        self.adjutant_acts(acts);
        self.keep_open(true);
        self.look_at_macs(true);
        self.adjutant_news();
        Ok(true)
    }

    /// The window closes. Nothing ends: the engine goes on, and what was typed is
    /// kept. If it had the keyboard, that goes to the main window.
    pub fn close_adjutant(&mut self) {
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        if adjutant.drawn.take().is_none() {
            return;
        }
        let acts = adjutant.window.closed();
        adjutant.window.unhand();
        let had = std::mem::take(&mut adjutant.window.focused);
        self.adjutant_acts(acts);
        self.pops.ask(Order::CloseAdjutant);
        if had {
            self.pops.raise(Win::Main);
        }
        self.keep_open(false);
    }

    /// The app is quitting: what was typed last is told, and there is a moment for it to
    /// be written down. (That the window is open stays noted, for the next time.)
    pub(in crate::workspace) fn leave_adjutant(&mut self) {
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let acts = adjutant.window.flush();
        self.adjutant_acts(acts);
        if let Some(adjutant) = self.adjutant.take() {
            adjutant.engine.finish(Duration::from_secs(1));
        }
    }

    #[cfg(test)]
    fn adjutant_open_for_test(&self) -> bool {
        self.adjutant.as_ref().is_some_and(|a| a.drawn.is_some())
    }

    pub(super) fn adjutant_focused(&self) -> bool {
        self.adjutant.as_ref().is_some_and(|a| a.window.focused)
    }

    // ---- drawing -----------------------------------------------------------

    /// Whether the window is to be drawn again though nothing happened in it.
    pub(super) fn adjutant_stale(&mut self) -> bool {
        let drawn = self.adjutant.as_mut().and_then(|a| a.drawn.as_mut());
        drawn.is_some_and(|d| d.visible && std::mem::take(&mut d.redraw))
    }

    pub(super) fn adjutant_touch(&mut self) {
        if let Some(drawn) = self.adjutant.as_mut().and_then(|a| a.drawn.as_mut()) {
            drawn.redraw = true;
        }
    }

    /// Its fonts are out of date, or its colours.
    pub(super) fn adjutant_refont(&mut self) {
        if let Some(drawn) = self.adjutant.as_mut().and_then(|a| a.drawn.as_mut()) {
            drawn.refont = true;
            drawn.redraw = true;
        }
    }

    pub(super) fn adjutant_dress(&mut self) {
        let colours = Colours::of(&self.theme);
        if let Some(drawn) = self.adjutant.as_mut().and_then(|a| a.drawn.as_mut()) {
            drawn.colours = colours;
            drawn.redraw = true;
        }
    }

    pub(super) fn set_adjutant_viewport(
        &mut self,
        viewport: (u32, u32),
        scale: f32,
        top_inset: f32,
    ) -> Result<()> {
        let font = self.options.font();
        let Some(adjutant) = &mut self.adjutant else {
            return Ok(());
        };
        let Some(drawn) = &mut adjutant.drawn else {
            return Ok(());
        };
        if (viewport, scale, top_inset) == (drawn.viewport, drawn.scale, drawn.top_inset) {
            return Ok(());
        }
        if scale != drawn.scale {
            drawn.term = TermRenderer::new(&self.gpu, font.load(scale)?);
            drawn.title = TermRenderer::new(&self.gpu, font.load(scale * TITLE)?);
            drawn.words.clear();
            drawn.refont = false;
        }
        (drawn.viewport, drawn.scale, drawn.top_inset) = (viewport, scale, top_inset);
        drawn.redraw = true;
        (adjutant.window).resize(drawn.metrics(), drawn.size(), top_inset);
        Ok(())
    }

    pub(super) fn render_adjutant(&mut self, target: &wgpu::TextureView) -> Result<FrameInfo> {
        let now = Instant::now();
        let nothing = FrameInfo {
            animating: false,
            deadline: None,
            drawn: false,
        };
        self.tend_adjutant(now);
        // (This may be the frame that was asked for because they are due.)
        self.tend_macs();
        let macs = self
            .macs_due()
            .map(|at| at.max(now + Duration::from_secs(1)));
        let font = self.options.font();
        // (As a session would be started from here: see `handing`.)
        let new_unasked = handing::runs_unasked(&self.choices().quick_args());
        let Self {
            adjutant,
            gpu,
            scene,
            ..
        } = self;
        let Some(Adjutant { window, drawn, .. }) = adjutant.as_deref_mut() else {
            return Ok(nothing);
        };
        let Some(drawn) = drawn else {
            return Ok(nothing);
        };
        if std::mem::take(&mut drawn.refont) {
            match (font.load(drawn.scale), font.load(drawn.scale * TITLE)) {
                (Ok(fonts), Ok(title)) => {
                    drawn.term = TermRenderer::new(gpu, fonts);
                    drawn.title = TermRenderer::new(gpu, title);
                    drawn.words.clear();
                    window.resize(drawn.metrics(), drawn.size(), drawn.top_inset);
                }
                (Err(e), _) | (_, Err(e)) => log::warn!("could not change the font: {e:#}"),
            }
        }
        drawn.redraw = false;
        window.new_unasked = new_unasked;
        window.lay(&drawn.colours, SystemTime::now());
        let page = &window.page;
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        // (Where drawing a word moved the letters of those before it, all of them are
        // drawn once more from where the letters are now.)
        for _ in 0..3 {
            let before = (
                drawn.term.atlas_generation(),
                drawn.title.atlas_generation(),
            );
            drawn.draw_words(page, gpu, scene, &mut encoder);
            let after = (
                drawn.term.atlas_generation(),
                drawn.title.atlas_generation(),
            );
            if before == after {
                break;
            }
            drawn.words.clear();
        }
        let tiles = drawn.tiles(page);
        scene.draw(
            gpu,
            &mut encoder,
            target,
            drawn.viewport,
            engine::colours::GROUND.map(|c| f64::from(c) / 255.0),
            &tiles,
            crate::gpu::WindowKind::Own,
            &[],
        );
        drop(tiles);
        gpu.queue.submit([encoder.finish()]);
        let (_, _, due) = window.tend(now);
        let stale = page_due(&window.page, now);
        let deadline = [due, stale, macs].into_iter().flatten().min();
        Ok(FrameInfo {
            animating: false,
            // (One that cannot be seen asks for no frame.)
            deadline: deadline.filter(|_| drawn.visible),
            drawn: true,
        })
    }

    // ---- word from the engine ----------------------------------------------

    /// Take in what the engine has said, and tell it what it is to know.
    pub(super) fn pump_adjutant(&mut self) {
        self.tend_switch();
        if self.adjutant.is_none() {
            return;
        }
        self.adjutant_news();
        self.tend_macs();
        self.tend_handing();
        self.say_adjutant_failed();
    }

    fn adjutant_news(&mut self) {
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let mut acts = Vec::new();
        let mut news = false;
        let view = adjutant.engine.view();
        if !std::sync::Arc::ptr_eq(&view, &adjutant.window.view) {
            acts.extend(adjutant.window.take_view(view));
            news = true;
        }
        while let Some(event) = adjutant.engine.heard() {
            acts.extend(adjutant.window.heard(event));
            news = true;
        }
        if news {
            self.adjutant_touch();
        }
        self.adjutant_acts(acts);
    }

    /// See to what only time brings about in it.
    fn tend_adjutant(&mut self, now: Instant) {
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let (acts, changed, _) = adjutant.window.tend(now);
        if changed {
            self.adjutant_touch();
        }
        self.adjutant_acts(acts);
    }

    fn tell_engine(&self, command: Command) {
        if let Some(adjutant) = &self.adjutant {
            adjutant.engine.tell(command);
        }
    }

    /// Do what came of a key, a click or a word from the engine. Returns what the
    /// caller has to do about it.
    fn adjutant_acts(&mut self, acts: Vec<Act>) -> KeyOutcome {
        let mut outcome = KeyOutcome::Handled;
        for act in acts {
            match act {
                Act::Tell(command) => self.tell_engine(command),
                Act::Copy(text) => self.clipboard_out = Some(text),
                Act::Paste => outcome = KeyOutcome::Paste,
                // (As a link in a terminal: the host looks at it once more.)
                Act::Browse(link) => {
                    if links::valid_target(&link) {
                        self.links_out.push(link);
                    }
                }
                Act::HandOver {
                    request,
                    target,
                    prompt,
                    files,
                } => self.hand_over(request, target, prompt, files),
                Act::TypeAgain { request, prompt } => self.type_again(request, prompt),
                Act::GoTo(request) => self.go_to_session(request),
                Act::Quit => outcome = KeyOutcome::Quit,
                Act::Close => self.close_adjutant(),
                // (Seen to where the key is at hand.)
                Act::Main => {}
            }
        }
        outcome
    }

    // ---- what is done in it ------------------------------------------------

    /// A key pressed in Adjutant's window. It is for that window, but for a few
    /// shortcuts that are about the app: those bring the main window forward and
    /// are pressed there, as from a session's own window.
    pub(super) fn adjutant_key(&mut self, input: &KeyInput) -> KeyOutcome {
        if is_typing(input) {
            self.last_key = Some(Instant::now());
        }
        // (Return held since it handed a request over is nobody's.)
        if self.return_held(input) {
            return KeyOutcome::Handled;
        }
        if is_typing(input) {
            self.user_acts();
        }
        let Some(adjutant) = &mut self.adjutant else {
            return KeyOutcome::Handled;
        };
        let acts = adjutant.window.key(input);
        self.adjutant_touch();
        if acts.iter().any(|act| matches!(act, Act::Main)) {
            self.pops.raise(Win::Main);
            self.pops.main_is_stale();
            // (Its own key only goes back to where it was pressed first.)
            if input.key == Key::U {
                return KeyOutcome::Handled;
            }
            return self.window_key(input);
        }
        let hands = |act: &Act| matches!(act, Act::HandOver { .. } | Act::GoTo(_));
        if acts.iter().any(hands) {
            self.hold_return(input);
        }
        self.adjutant_acts(acts)
    }

    pub(super) fn adjutant_text(&mut self, text: &str, pasted: bool) {
        self.last_key = Some(Instant::now());
        if let Some(adjutant) = &mut self.adjutant {
            let window = &mut adjutant.window;
            window.compose("", None);
            if pasted {
                window.paste(text);
            } else {
                window.text(text);
            }
            self.adjutant_touch();
        }
    }

    /// Cmd+V there: text goes into the field that has the keyboard, and the
    /// clipboard is not looked at where there is none.
    pub(super) fn adjutant_paste(&mut self, front: &dyn Front) {
        let into = self.adjutant.as_ref().and_then(|a| a.window.typed_into());
        if into.is_some() {
            self.adjutant_text(&front.text(), true);
        }
    }

    pub(super) fn adjutant_compose(&mut self, text: &str, caret: Option<usize>) {
        if !text.is_empty() {
            self.last_key = Some(Instant::now());
        }
        if let Some(adjutant) = &mut self.adjutant {
            adjutant.window.compose(text, caret);
            self.adjutant_touch();
        }
    }

    pub(super) fn adjutant_composing(&self) -> bool {
        self.adjutant
            .as_ref()
            .is_some_and(|a| a.window.is_composing())
    }

    pub(super) fn adjutant_caret(&self) -> Option<[f32; 4]> {
        let adjutant = self.adjutant.as_ref()?;
        adjutant.window.caret().filter(|_| adjutant.window.focused)
    }

    pub(super) fn adjutant_mods(&mut self, mods: Mods) {
        if let Some(drawn) = self.adjutant.as_mut().and_then(|a| a.drawn.as_mut()) {
            drawn.mods = mods;
        }
    }

    pub(super) fn adjutant_mouse_move(&mut self, x: f32, y: f32) -> bool {
        let Some(adjutant) = &mut self.adjutant else {
            return false;
        };
        if let Some(drawn) = &mut adjutant.drawn {
            drawn.mouse = Vec2::new(x, y);
        }
        adjutant.window.moved(x, y)
    }

    pub(super) fn adjutant_mouse_left(&mut self) {
        let left = self.adjutant.as_mut().is_some_and(|a| a.window.left());
        if left {
            self.adjutant_touch();
        }
    }

    pub(super) fn adjutant_mouse_button(&mut self, button: MouseButton, pressed: bool) {
        if button != MouseButton::Left {
            return;
        }
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let Some(drawn) = &mut adjutant.drawn else {
            return;
        };
        let acts = if pressed {
            let extend = drawn.mods.contains(Mods::SHIFT);
            drawn.title_pressed();
            adjutant.window.press(extend)
        } else {
            adjutant.window.release()
        };
        self.adjutant_touch();
        self.adjutant_acts(acts);
    }

    pub(super) fn adjutant_scroll(&mut self, pixels: f32) {
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let Some(drawn) = &mut adjutant.drawn else {
            return;
        };
        // (By whole pixels: letters are drawn on them.)
        drawn.scroll += pixels;
        let by = drawn.scroll.trunc();
        drawn.scroll -= by;
        if by != 0.0 && adjutant.window.scrolled(by) {
            drawn.redraw = true;
        }
    }

    /// How high a line is there, for a wheel.
    pub(super) fn adjutant_line(&self) -> f32 {
        let window = self.adjutant.as_ref().map(|a| &a.window);
        window.map_or(1.0, |w| w.metrics.line())
    }

    pub(super) fn adjutant_set_focused(&mut self, focused: bool) {
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let window = &mut adjutant.window;
        window.focused = focused && adjutant.drawn.is_some();
        let acts = if focused {
            // (What came while nobody looked is on screen now.)
            window.looked()
        } else {
            window.unhand();
            window.left();
            window.flush()
        };
        if let Some(drawn) = &mut adjutant.drawn {
            drawn.visible |= focused;
            drawn.redraw = true;
        }
        self.adjutant_acts(acts);
        if focused {
            self.desk.seen();
        }
    }

    pub(super) fn adjutant_set_visible(&mut self, visible: bool) {
        if let Some(drawn) = self.adjutant.as_mut().and_then(|a| a.drawn.as_mut()) {
            drawn.visible = visible;
            drawn.redraw |= visible;
        }
    }

    pub(super) fn adjutant_title_double_click(&mut self) -> bool {
        let drawn = self.adjutant.as_mut().and_then(|a| a.drawn.as_mut());
        drawn.is_some_and(|d| std::mem::take(&mut d.title_double_click))
    }

    pub(super) fn adjutant_points(&self) -> bool {
        let window = self.adjutant.as_ref().map(|a| &a.window);
        window.is_some_and(Window::points_at_button)
    }

    // ---- diagnostics -------------------------------------------------------

    /// What `dump` says of it: how the window is, and every word in it, in the
    /// order they are drawn.
    pub fn describe_adjutant_window(&self) -> Vec<String> {
        // (Of nothing there is nothing to say.)
        let Some(adjutant) = &self.adjutant else {
            return Vec::new();
        };
        let window = &adjutant.window;
        let Some(drawn) = &adjutant.drawn else {
            return vec!["adjutant: on, its window closed".to_owned()];
        };
        let s = drawn.scale;
        let mut lines = vec![format!(
            "adjutant: size={}x{} scale={s} focused={} visible={} front={:?} chosen={:?} field={:?} words={}",
            (window.size.0 / s).round(),
            (window.size.1 / s).round(),
            window.focused,
            drawn.visible,
            window.front,
            window.chosen,
            window.typed_into(),
            drawn.words.len(),
        )];
        for hit in &window.page.hits {
            if let engine::page::On::Do(does) = &hit.on {
                let r = hit.rect;
                let (x, y) = ((r.x + r.w / 2.0) / s, (r.y + r.h / 2.0) / s);
                lines.push(format!("adjutant button: {does:?} at={x:.0},{y:.0}"));
            }
        }
        for mark in &window.page.marks {
            if let Mark::Words { rows, rect, .. } = mark {
                for row in rows {
                    let words: String = row.iter().map(|span| span.text.as_str()).collect();
                    if !words.trim().is_empty() {
                        let (x, y) = (rect.x / s, rect.y / s);
                        lines.push(format!("adjutant says: {x:.0},{y:.0} {}", words.trim_end()));
                    }
                }
            }
        }
        lines.extend(self.describe_handing());
        lines
    }

    /// For tests: `made-up` puts the projects of three made-up machines into its
    /// chooser in place of what is found, `press:WORDS` presses the button whose
    /// name (see `dump`) begins so, and `show` opens it as the key does.
    pub fn adjutant_step(&mut self, step: &str) -> Result<()> {
        let (what, rest) = step.split_once(':').unwrap_or((step, ""));
        match what {
            "show" => self.show_adjutant(),
            "made-up" => self.made_up_macs(),
            "press" => {
                let Some(adjutant) = &mut self.adjutant else {
                    anyhow::bail!("adjutant:press: it is off");
                };
                let hits = adjutant.window.page.hits.iter().rev();
                let at = hits.into_iter().find_map(|hit| match &hit.on {
                    engine::page::On::Do(does) if format!("{does:?}").starts_with(rest) => {
                        Some((hit.rect.x + hit.rect.w / 2.0, hit.rect.y + hit.rect.h / 2.0))
                    }
                    _ => None,
                });
                let Some((x, y)) = at else {
                    anyhow::bail!("adjutant:press: there is no button {rest:?}");
                };
                self.adjutant_mouse_move(x, y);
                self.adjutant_mouse_button(MouseButton::Left, true);
                self.adjutant_mouse_button(MouseButton::Left, false);
            }
            _ => anyhow::bail!("adjutant:show|made-up|press:<button>"),
        }
        Ok(())
    }
}

/// The file beside the session list that is there while the window is open.
const OPEN_FILE: &str = "adjutant-open";

/// When a page is out of date by itself.
fn page_due(page: &Page, now: Instant) -> Option<Instant> {
    page.stale_in
        .map(|seconds| now + Duration::from_secs(seconds.max(1)))
}

impl Drawn {
    /// A press on the title bar's row, where there is nothing to click: the second
    /// of two quick ones is what the system does for a double click there.
    fn title_pressed(&mut self) {
        let at = self.mouse;
        if at.y >= self.top_inset {
            self.title_press = None;
            return;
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
    }
}

#[cfg(test)]
mod tests;
