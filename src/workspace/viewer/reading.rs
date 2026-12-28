//! A Markdown file in the viewer: the page it is laid out on, what is written
//! under it, its keys, what the pointer does on it, and going from one file to
//! another by a link and back.
//!
//! A file is read as a picture is, and goes and is kept as one
//! ([`super::Viewer`]): it is a [`Picture`] with nothing to draw but a text.
//! That is laid out for the width there is on a thread of its own, here and
//! for a preview alike, and the page has it with the next frame; until then,
//! and while the window is being made wider, what there was stays. What is on
//! the page and what a key does there is `reading::sheet`'s to know.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};

use glam::Vec2;

use super::{
    Asked, Canvas, Faces, MARGIN, Named, News, Open, Picture, State, Viewer, keys_words,
    lines_cells,
};
use crate::{
    changes::shown,
    dirs,
    font::CellMetrics,
    gpu::{Gpu, Icon, Scene, TermRenderer, TermSurface, TileParams, scene::TileGpu},
    links,
    pictures::{self, Refusal, Stamp},
    popout::Win,
    reading::{
        self, COLS_MOST, Doc, Laid, Leads, PREVIEW_BYTES,
        colours::Colours,
        leads,
        sheet::{self, Place, SIDE, Sheet},
    },
    search,
    session::{Cursor, CursorShape, Frame, Grid, Key, KeyAction, KeyInput, Mods, Session},
    workspace::{CAP_COLOR, LABEL_COLOR, NoteStyle, PROBLEM_COLOR, TITLE_COLOR, find::FIND_PAD},
};

/// The most cells a preview takes, across and down.
const PREVIEW: (u16, u16) = (64, 15);
/// The room between a page and what is written under it, in points.
const GAP: f32 = 12.0;
/// How wide the bar beside a page is, in points.
const BAR: f32 = 4.0;

/// What a page is laid out of, and how: which file, for how many cells across,
/// and whether as it is written.
#[derive(Clone)]
struct Of {
    doc: Arc<Doc>,
    cols: u16,
    raw: bool,
}

impl PartialEq for Of {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.doc, &other.doc) && (self.cols, self.raw) == (other.cols, other.raw)
    }
}

/// A page that is being laid out.
struct Laying {
    of: Of,
    stop: Arc<AtomicBool>,
    done: mpsc::Receiver<Laid>,
}

impl Drop for Laying {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Where to go in a file, once it is laid out.
pub(super) enum Go {
    Line(u32),
    Back(Place),
}

/// A file one came from by a link, and where in it one was.
struct Left {
    list: Vec<Named>,
    index: usize,
    place: Place,
    raw: bool,
}

/// A file as it is open, or pointed at. (Of anything else, nothing but where
/// one came from.)
#[derive(Default)]
pub(super) struct Page {
    sheet: Option<Sheet>,
    /// What the sheet is of.
    of: Option<Of>,
    laying: Option<Laying>,
    raw: bool,
    pub(super) go: Option<Go>,
    trail: Vec<Left>,
    /// The page as it was last drawn, and whether it is to be drawn again.
    drawn: Option<(TermSurface, TileGpu)>,
    stale: bool,
    /// The find bar, the same.
    bar: Option<(search::Bar, TermSurface, TileGpu)>,
    /// How far it was scrolled that did not come to a row yet, in pixels.
    scrolled: f32,
    row: f32,
}

impl Page {
    pub(super) fn tile(&self) -> Option<&TileGpu> {
        self.drawn.as_ref().map(|(_, tile)| tile)
    }

    pub(super) fn size(&self) -> Option<Vec2> {
        let (surface, _) = self.drawn.as_ref()?;
        Some(Vec2::new(surface.width() as f32, surface.height() as f32))
    }

    /// How much memory it takes, about: the file itself is not counted.
    pub(super) fn weight(&self) -> usize {
        self.sheet.as_ref().map_or(0, Sheet::weight)
    }

    /// The glyphs moved, or the colours changed.
    pub(super) fn forget(&mut self) {
        (self.stale, self.bar) = (true, None);
    }

    /// Whether there is a file to go back to.
    pub(super) fn has_trail(&self) -> bool {
        !self.trail.is_empty()
    }

    /// The same page of nothing, that knows where one came from.
    pub(super) fn anew(&mut self) {
        let trail = std::mem::take(&mut self.trail);
        *self = Self {
            trail,
            ..Self::default()
        };
    }

    /// Have a file on the page, laid out for so many cells across and no more
    /// than so many down: if it is not, or not so, that is seen to on a
    /// thread, which has the viewer woken when it is done. There is one at a
    /// time: one that is not wanted any more is told to stop, and the next
    /// begins when it has.
    fn tend(
        &mut self,
        doc: &Arc<Doc>,
        (cols, most): (u16, u16),
        wake: impl FnOnce() + Send + 'static,
    ) {
        if let Some(laying) = &self.laying {
            match laying.done.try_recv() {
                Ok(laid) => {
                    let of = laying.of.clone();
                    self.take(of, laid, most);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) if laying.stop.load(Ordering::SeqCst) => {
                    self.laying = None;
                }
                // (Whoever laid it out came to grief over it: then it is
                // shown as it is written; and if it was, as it was before.)
                Err(mpsc::TryRecvError::Disconnected) => {
                    let of = laying.of.clone();
                    self.laying = None;
                    if of.raw {
                        self.of = Some(of);
                    }
                    self.raw = true;
                }
            }
        }
        let wanted = Of {
            doc: doc.clone(),
            cols,
            raw: self.raw,
        };
        match &self.laying {
            Some(laying) if laying.of != wanted => laying.stop.store(true, Ordering::SeqCst),
            None if self.of.as_ref() != Some(&wanted) => {
                self.laying = Laying::begin(wanted, wake);
            }
            _ => {}
        }
        if let Some(sheet) = &mut self.sheet {
            let rows = sheet.height().clamp(1, usize::from(most.max(1)));
            self.stale |= sheet.fit(rows as u16);
        }
    }

    fn take(&mut self, of: Of, laid: Laid, most: u16) {
        self.laying = None;
        let laid = Arc::new(laid);
        match &mut self.sheet {
            Some(sheet) => sheet.put(of.doc.clone(), laid),
            None => self.sheet = Some(Sheet::new(of.doc.clone(), laid, most)),
        }
        if let (Some(go), Some(sheet)) = (self.go.take(), &mut self.sheet) {
            // (Of so many rows as there will be.)
            sheet.fit(sheet.height().clamp(1, usize::from(most.max(1))) as u16);
            match go {
                Go::Line(line) => drop(sheet.go(reading::line_at(&of.doc.source, line))),
                Go::Back(place) => sheet.go_back(place),
            }
        }
        (self.of, self.stale) = (Some(of), true);
    }

    /// Draw the page, if there is one and it is not as it was drawn.
    fn draw(
        &mut self,
        colours: &Colours,
        term: &mut TermRenderer,
        gpu: &Gpu,
        scene: &Scene,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        let Some(sheet) = &self.sheet else {
            self.drawn = None;
            return;
        };
        let cell = term.cell_metrics();
        let frame = sheet.frame(colours);
        let grid = Grid {
            cols: sheet.cols(),
            rows: frame.rows,
            cell_w: cell.width,
            cell_h: cell.height,
            pad: pad(&cell),
            top: 0,
        };
        self.row = cell.height as f32;
        let same = |drawn: &(TermSurface, TileGpu)| drawn.0.grid() == grid;
        if !self.drawn.as_ref().is_some_and(same) {
            let surface = term.create_surface(gpu, grid, false);
            let tile = scene.create_tile(gpu, &surface.view);
            (self.drawn, self.stale) = (Some((surface, tile)), true);
        }
        if let Some((surface, _)) = &mut self.drawn
            && std::mem::take(&mut self.stale)
        {
            term.draw(gpu, encoder, surface, frame);
        }
    }

    /// The same of the find bar, over a page so many pixels across.
    fn draw_bar(
        &mut self,
        (wide, scale): (f32, f32),
        term: &mut TermRenderer,
        gpu: &Gpu,
        scene: &Scene,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        let bar = (self.sheet.as_ref()).and_then(|sheet| {
            let (input, status) = sheet.find_bar()?;
            let cell = term.cell_metrics();
            let pad = (FIND_PAD * scale).round();
            let room = (wide - 4.0 * pad) / cell.width.max(1) as f32;
            let cols = search::bar_cols(room.max(0.0) as usize, &status)?;
            let grid = Grid {
                cols,
                rows: 1,
                cell_w: cell.width,
                cell_h: cell.height,
                pad: pad as u32,
                top: 0,
            };
            Some((search::bar(input, &status, cols, None), grid))
        });
        let Some((bar, grid)) = bar else {
            self.bar = None;
            return;
        };
        let same = |(drawn, surface, _): &(search::Bar, TermSurface, TileGpu)| {
            *drawn == bar && surface.grid() == grid
        };
        if self.bar.as_ref().is_some_and(same) {
            return;
        }
        let frame = Frame {
            rows: 1,
            full: true,
            changed: (0..).zip(bar.rows.iter().take(1).cloned()).collect(),
            bg: search::BAR_FILL,
            cursor: Some(Cursor {
                x: bar.cursor,
                y: 0,
                shape: CursorShape::Bar,
                color: LABEL_COLOR,
                text: None,
            }),
            composing: None,
        };
        let mut surface = term.create_surface(gpu, grid, false);
        term.draw(gpu, encoder, &mut surface, frame);
        let tile = scene.create_tile(gpu, &surface.view);
        self.bar = Some((bar, surface, tile));
    }

    /// What it says of itself in a `dump`, and the rows in sight.
    fn describe(&self, what: &str) -> Vec<String> {
        let Some(sheet) = &self.sheet else {
            return Vec::new();
        };
        let of = self.of.as_ref();
        let mut lines = vec![format!(
            "{what}: {} rows for {} cells{}{}{}{}",
            sheet.height(),
            of.map_or(0, |of| of.cols),
            if sheet.is_raw() { " as written" } else { "" },
            sheet
                .part()
                .map(|part| format!(" at {part}%"))
                .unwrap_or_default(),
            (sheet.pointed())
                .map(|to| format!(" pointed={to:?}"))
                .unwrap_or_default(),
            match self.trail.len() {
                0 => String::new(),
                back => format!(" back={back}"),
            },
        )];
        lines.extend(sheet.lines().into_iter().map(|line| format!("| {line}")));
        if let Some((bar, _, _)) = &self.bar {
            lines.push(format!("{what} find bar: {}", bar.text(0)));
        }
        lines
    }
}

impl Laying {
    /// Lay a file out on a thread. None, if there is none to be had: it is
    /// tried again with the next frame there is.
    fn begin(of: Of, wake: impl FnOnce() + Send + 'static) -> Option<Self> {
        /// Has the viewer woken however the thread ends.
        struct Wake<F: FnOnce()>(Option<F>);
        impl<F: FnOnce()> Drop for Wake<F> {
            fn drop(&mut self) {
                if let Some(wake) = self.0.take() {
                    wake();
                }
            }
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (tell, done) = mpsc::channel();
        let (its, stopped) = (of.clone(), stop.clone());
        let work = move || {
            let _wake = Wake(Some(wake));
            // (Dropped before that is: what there is to hear is there then.)
            let tell = tell;
            if let Some(laid) = reading::lay(&its.doc, its.cols, its.raw, &stopped) {
                let _ = tell.send(laid);
            }
        };
        let begun = thread::Builder::new().name("page".into()).spawn(work);
        begun.is_ok().then_some(Self { of, stop, done })
    }
}

/// The border around the cells of a page.
fn pad(cell: &CellMetrics) -> u32 {
    cell.width + cell.width / 4
}

/// A file that was read, taken apart: `whole` is how long it is (longer than
/// `bytes`, where those are only its beginning).
pub(super) fn taken(
    bytes: Vec<u8>,
    at: String,
    (whole, modified): Stamp,
    small: bool,
    keep_file: bool,
    stop: &AtomicBool,
) -> Result<Picture, Refusal> {
    let file = keep_file.then(|| Arc::new(bytes.clone()));
    let mut bytes = bytes;
    if small {
        // (No more than there is room for in a preview.)
        bytes.truncate(PREVIEW_BYTES as usize);
    }
    let doc = reading::read(bytes, small, &|| !stop.load(Ordering::SeqCst))?;
    Ok(Picture {
        size: (0, 0),
        kept: (0, 0),
        levels: Vec::new(),
        bytes: whole,
        modified,
        file,
        at,
        film: None,
        moves: None,
        text: Some(Arc::new(doc)),
    })
}

/// The file that is open, if it is one and has been read.
fn doc_of(state: &State) -> Option<&Arc<Doc>> {
    match state {
        State::Ready(picture) => picture.text.as_ref(),
        _ => None,
    }
}

/// Whether the file is there to be opened in an editor, though it is not shown.
fn is_there(open: &Open) -> bool {
    let named = &open.list[open.index];
    let there = matches!(
        open.state,
        State::Failed(Refusal::TextTooLarge(_) | Refusal::NotText)
    );
    there && named.host.is_none() && !pictures::gaps::any(&named.path)
}

/// The lines under a file: its name, what there is to say of it, and the keys;
/// or, while the pointer is on a link, where that goes. None, if what is open
/// is none.
pub(super) fn caption_lines(open: &Open, cols: usize) -> Option<Vec<(String, NoteStyle)>> {
    if !open.list[open.index].reads() {
        return None;
    }
    let sheet = open.page.sheet.as_ref();
    let mut about: Vec<String> = Vec::new();
    let mut style = NoteStyle::plain(TITLE_COLOR);
    match &open.state {
        State::Ready(picture) => {
            about.push(pictures::bytes_words(picture.bytes));
            about.extend(sheet.and_then(Sheet::part).map(|part| format!("{part}%")));
            if sheet.is_some_and(Sheet::is_raw) {
                about.push("as it is written".to_owned());
            }
            if picture.text.as_ref().is_some_and(|doc| doc.lossy) {
                about.push("not all of it is UTF-8".to_owned());
            }
        }
        State::Failed(why) => {
            about.push(why.words(open.machine.as_deref()));
            style = NoteStyle::plain(PROBLEM_COLOR);
        }
        state => about.push(super::loading_words(state)),
    }
    if open.list.len() > 1 {
        about.push(format!("{} of {}", open.index + 1, open.list.len()));
    }
    if let (Some(machine), false) = (&open.machine, matches!(open.state, State::Failed(_))) {
        about.push(format!("on {machine}"));
    }
    let last = match sheet.and_then(Sheet::pointed) {
        Some(to) => (link_words(to, cols), NoteStyle::plain(LABEL_COLOR)),
        None => (keys(open, cols), NoteStyle::plain(CAP_COLOR)),
    };
    Some(vec![
        (open.name(), NoteStyle::bold(LABEL_COLOR)),
        (about.join("  \u{b7}  "), style),
        last,
    ])
}

/// Where a link goes, in so many cells.
fn link_words(to: &str, cols: usize) -> String {
    let said = shown(to);
    match leads(to) {
        Leads::Web(to) => links::note(&to, cols),
        Leads::Nowhere => {
            let after = "  \u{b7}  not opened from here";
            let room = cols.saturating_sub(lines_cells(after));
            let said = crate::changes::canvas::cut(&said, room as u16);
            format!("{said}{after}")
        }
        _ => crate::changes::canvas::cut_front(&said, cols as u16),
    }
}

fn keys(open: &Open, cols: usize) -> String {
    let sheet = open.page.sheet.as_ref();
    let raw = sheet.is_some_and(Sheet::is_raw);
    let plain = doc_of(&open.state).is_some_and(|doc| doc.plain);
    let picked = sheet.is_some_and(Sheet::has_picked);
    let copy = open.list[open.index].host.is_some();
    let shown: [(bool, [&str; 4]); 7] = [
        super::back_words(open),
        super::others_words(open),
        (
            sheet.is_some() && !plain,
            match raw {
                true => ["R: laid out", "R: laid out", "R laid out", "R"],
                false => ["R: as it is written", "R: as written", "R as written", "R"],
            },
        ),
        (
            sheet.is_some(),
            ["Cmd+F: find", "Cmd+F: find", "\u{2318}F find", "\u{2318}F"],
        ),
        (
            sheet.is_some() || is_there(open),
            match copy {
                true => [
                    "Return: open a copy in the editor",
                    "Return: a copy in the editor",
                    "\u{23ce} copy in editor",
                    "\u{23ce}",
                ],
                false => [
                    "Return: open in the editor",
                    "Return: editor",
                    "\u{23ce} editor",
                    "\u{23ce}",
                ],
            },
        ),
        (
            sheet.is_some(),
            match picked {
                true => ["Cmd+C: copy", "Cmd+C: copy", "\u{2318}C copy", "\u{2318}C"],
                false => [
                    "Cmd+C: copy all of it",
                    "Cmd+C: copy all",
                    "\u{2318}C copy all",
                    "\u{2318}C",
                ],
            },
        ),
        super::CLOSE_WORDS,
    ];
    keys_words(&shown, cols, true)
}

impl Viewer {
    /// The terminals are in another theme, and so are the pages.
    pub(in crate::workspace) fn dress(&mut self, theme: &crate::theme::Theme) {
        self.colours = Colours::of(theme);
        if let Some(open) = &mut self.open {
            open.page.forget();
        }
        if let Some(preview) = &mut self.preview {
            preview.page.forget();
        }
    }

    /// The room there is for a page, with what is written under it: its top
    /// and how large it is.
    fn page_room(canvas: Canvas, cell: &CellMetrics) -> (f32, Vec2) {
        let margin = MARGIN * canvas.scale;
        let top = margin.max(canvas.top_inset + 8.0 * canvas.scale);
        let under = 3.0 * cell.height as f32 + GAP * canvas.scale + margin;
        let view = Vec2::new(canvas.viewport.0 as f32, canvas.viewport.1 as f32);
        (top, Vec2::new(view.x - 2.0 * margin, view.y - top - under))
    }

    /// Have what is shown in a window of a Markdown file laid out for that,
    /// and drawn.
    pub(super) fn draw_pages(
        &mut self,
        canvas: Canvas,
        term: &mut TermRenderer,
        gpu: &Gpu,
        scene: &Scene,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        let cell = term.cell_metrics();
        let (_, room) = Self::page_room(canvas, &cell);
        let around = 2.0 * pad(&cell) as f32;
        let cells = |room: Vec2| {
            // (What is beside the text is the page's, and not the text's.)
            let across = (room.x - around) / cell.width.max(1) as f32 - f32::from(2 * SIDE);
            let down = (room.y - around) / cell.height.max(1) as f32;
            (across.max(1.0) as u16, down.max(1.0) as u16)
        };
        let waking = || {
            let (news, waker) = (self.news.0.clone(), self.waker.clone());
            move || {
                let _ = news.send(News::Moved);
                waker();
            }
        };
        let (wake, wake_too) = (waking(), waking());
        if let Some(open) = self.open.as_mut().filter(|open| open.win == canvas.win) {
            match doc_of(&open.state) {
                Some(doc) => {
                    let (cols, rows) = cells(room);
                    let page = &mut open.page;
                    page.tend(doc, (cols.min(COLS_MOST), rows), wake);
                    page.draw(&self.colours, term, gpu, scene, encoder);
                    let wide = page.size().map_or(0.0, |size| size.x);
                    page.draw_bar((wide, canvas.scale), term, gpu, scene, encoder);
                }
                None if open.page.sheet.is_some() || open.page.laying.is_some() => {
                    open.page.anew();
                }
                None => {}
            }
        }
        if let Some(preview) = (self.preview.as_mut()).filter(|on| on.win == canvas.win) {
            match preview.state.as_ref().and_then(doc_of) {
                Some(doc) => {
                    let (cols, rows) = cells(room);
                    let room = (cols.min(PREVIEW.0), rows.min(PREVIEW.1));
                    preview.page.tend(doc, room, wake_too);
                    let page = &mut preview.page;
                    page.draw(&self.colours, term, gpu, scene, encoder);
                }
                None => preview.page = Page::default(),
            }
        }
    }

    /// Where the page is in a window, and how large: its middle and its size.
    pub(super) fn page_place(&self, canvas: Canvas) -> Option<(Vec2, Vec2)> {
        let open = self.open.as_ref().filter(|open| open.win == canvas.win)?;
        doc_of(&open.state)?;
        let size = open.page.size()?;
        let margin = MARGIN * canvas.scale;
        let top = margin.max(canvas.top_inset + 8.0 * canvas.scale);
        let caption = (open.caption.as_ref()).map_or(0.0, |label| label.surface.height() as f32);
        let bottom = canvas.viewport.1 as f32 - margin - caption - GAP * canvas.scale;
        let middle = Vec2::new(canvas.viewport.0 as f32 / 2.0, (top + bottom) / 2.0);
        // (On whole pixels, for its letters to be as sharp as a session's.)
        Some(((middle - size / 2.0).round() + size / 2.0, size))
    }

    /// The bar beside the page, that says which part of it is in sight; and
    /// the find bar over it.
    pub(super) fn page_tiles<'a>(
        &'a self,
        canvas: Canvas,
        faces: &'a Faces,
    ) -> Vec<(&'a TileGpu, TileParams)> {
        let mut tiles = Vec::new();
        let (Some((center, size)), Some(open)) = (self.page_place(canvas), &self.open) else {
            return tiles;
        };
        let s = canvas.scale;
        let page = &open.page;
        if let Some((from, part)) = page.sheet.as_ref().and_then(Sheet::bar) {
            let wide = (BAR * s).round();
            let room = size.y - 4.0 * wide;
            let high = (room * part).max(24.0 * s).min(room);
            // (All the way down where the last row is in sight.)
            let down = (from / (1.0 - part).max(f32::EPSILON)).min(1.0);
            let y = center.y - room / 2.0 + (room - high) * down + high / 2.0;
            let x = center.x + size.x / 2.0 - 1.5 * wide;
            let [r, g, b] = self.colours.text.map(|c| f32::from(c) / 255.0);
            tiles.push((
                &faces.line[0],
                TileParams {
                    icon: Icon::Blank,
                    fill: [r, g, b, 0.32],
                    radius: wide / 2.0,
                    ..TileParams::plain(Vec2::new(x, y).extend(0.0), Vec2::new(wide, high))
                },
            ));
        }
        if let Some((_, surface, tile)) = &page.bar {
            let own = Vec2::new(surface.width() as f32, surface.height() as f32);
            let middle = Self::bar_corner((center, size), own, s) + own / 2.0;
            tiles.push((
                tile,
                TileParams {
                    radius: 6.0 * s,
                    border_color: [1.0, 1.0, 1.0, 0.2],
                    border_width: s.max(1.0),
                    glow_radius: 10.0 * s,
                    shadow: 0.9,
                    ..TileParams::plain(middle.extend(0.0), own)
                },
            ));
        }
        tiles
    }

    /// Where the find bar begins: in the upper right corner of the page.
    fn bar_corner((center, size): (Vec2, Vec2), own: Vec2, scale: f32) -> Vec2 {
        let inset = 8.0 * scale;
        let corner = center + Vec2::new(size.x, -size.y) / 2.0;
        (corner + Vec2::new(-inset - own.x, inset)).round()
    }

    // ---- the pointer ---------------------------------------------------------------

    /// The cell of the page at a point of its window, which may be above or
    /// below those there are; and whether it is on the page at all.
    fn page_cell(&self, canvas: Canvas, at: Vec2) -> Option<((u16, i32), bool)> {
        let (center, size) = self.page_place(canvas)?;
        let page = &self.open.as_ref()?.page;
        let (surface, _) = page.drawn.as_ref()?;
        let grid = surface.grid();
        let from = center - size / 2.0;
        let on_it = at.cmpge(from).all() && at.cmplt(from + size).all();
        let cell = Vec2::new(grid.cell_w as f32, grid.cell_h as f32);
        let local = ((at - from - Vec2::splat(grid.pad as f32)) / cell).floor();
        let col = local.x.clamp(0.0, f32::from(grid.cols - 1)) as u16;
        Some(((col, local.y as i32), on_it))
    }

    /// The left button went down at a point of a window. Whether that was on
    /// the page there.
    pub(super) fn press_page(&mut self, canvas: Canvas, at: Vec2, now: Instant) -> bool {
        let Some(((col, row), true)) = self.page_cell(canvas, at) else {
            return false;
        };
        let place = self.page_place(canvas);
        let Some(open) = &mut self.open else {
            return false;
        };
        let page = &mut open.page;
        page.stale = true;
        let Some(sheet) = &mut page.sheet else {
            return true;
        };
        if let (Some((bar, surface, _)), Some(place)) = (&page.bar, place) {
            let own = Vec2::new(surface.width() as f32, surface.height() as f32);
            let local = at - Self::bar_corner(place, own, canvas.scale);
            if local.cmpge(Vec2::ZERO).all() && local.cmplt(own).all() {
                let grid = surface.grid();
                let col = (local.x - grid.pad as f32) / grid.cell_w.max(1) as f32;
                match bar.part_at(col.max(0.0) as u16, 0) {
                    search::Part::Older => sheet.find_step(true),
                    search::Part::Newer => sheet.find_step(false),
                    search::Part::Close => drop(sheet.find_close()),
                    search::Part::Field => {}
                }
                return true;
            }
        }
        let row = row.clamp(0, i32::from(u16::MAX)) as u16;
        sheet.press(col, row, now);
        self.dragging = Some(canvas.win);
        true
    }

    /// The pointer moved over a page, with the button down that went down
    /// there or not. Whether anything is to be drawn; none, if no page is open.
    pub(super) fn move_on_page(&mut self, canvas: Canvas, at: Vec2, held: bool) -> Option<bool> {
        let cell = self.page_cell(canvas, at);
        let open = self.open.as_mut().filter(|open| open.win == canvas.win)?;
        let page = &mut open.page;
        let sheet = page.sheet.as_mut()?;
        let ((col, row), on_it) = cell?;
        let changed = match held {
            true => sheet.drag(col, row),
            false => {
                let on = u16::try_from(row).ok().filter(|_| on_it);
                sheet.hover(on.map(|row| (col, row)))
            }
        };
        page.stale |= changed;
        Some(changed)
    }

    /// The button was let go that went down on the page.
    pub(super) fn release_page(&mut self, canvas: Canvas, at: Vec2) -> sheet::Asked {
        let cell = self.page_cell(canvas, at);
        let sheet = self.open.as_mut().and_then(|open| open.page.sheet.as_mut());
        match (sheet, cell) {
            (Some(sheet), Some(((col, row), _))) => {
                sheet.release(col, row.clamp(0, i32::from(u16::MAX)) as u16)
            }
            _ => sheet::Asked::Nothing,
        }
    }

    /// Scroll the page that is open in a window by so many pixels. Whether
    /// that is anywhere else.
    pub(super) fn scroll_page(&mut self, win: Win, pixels: f32) -> bool {
        let Some(open) = self.open.as_mut().filter(|open| open.win == win) else {
            return false;
        };
        let page = &mut open.page;
        let Some(sheet) = page.sheet.as_mut().filter(|_| page.row > 0.0) else {
            return false;
        };
        page.scrolled += pixels;
        let rows = (page.scrolled / page.row).trunc();
        page.scrolled -= rows * page.row;
        let moved = rows != 0.0 && sheet.scroll(rows as i64);
        page.stale |= moved;
        if moved {
            open.after.read_on(Instant::now());
        }
        moved
    }

    /// Whether the pointer is on a link of the page that is open in a window,
    /// and one that a click opens.
    pub(in crate::workspace) fn points_at_link(&self, win: Win) -> bool {
        let open = self.open.as_ref().filter(|open| open.win == win);
        let sheet = open.and_then(|open| open.page.sheet.as_ref());
        let to = sheet.and_then(Sheet::pointed);
        to.is_some_and(|to| leads(to) != Leads::Nowhere)
    }

    // ---- keys -------------------------------------------------------------------------

    /// A key, if it is one of the page that is open: none, if it is not.
    pub(super) fn page_key(&mut self, input: &KeyInput) -> Option<Asked> {
        let open = self.open.as_mut()?;
        let cmd = input.mods.contains(Mods::SUPER);
        let back = match input.key {
            Key::Backspace => !cmd,
            Key::BracketLeft => cmd,
            _ => false,
        };
        let page = &mut open.page;
        if let Some(sheet) = &mut page.sheet
            && let Some(asked) = sheet.key(input)
        {
            page.stale = true;
            if asked == sheet::Asked::Nothing {
                open.after.read_on(Instant::now());
            }
            return Some(Asked::Page(asked));
        }
        if back && input.action == KeyAction::Press && page.has_trail() {
            return Some(Asked::Page(sheet::Asked::Back));
        }
        // (Up and down go nowhere while it is still to come.)
        let own = matches!(input.key, Key::ArrowUp | Key::ArrowDown);
        (own && open.list[open.index].reads()).then_some(Asked::Nothing)
    }

    /// Whether something is looked for in the page that is open in a window:
    /// what is typed there goes to its find bar.
    pub(in crate::workspace) fn finds_in(&self, win: Win) -> bool {
        let open = self.open.as_ref().filter(|open| open.win == win);
        let sheet = open.and_then(|open| open.page.sheet.as_ref());
        sheet.is_some_and(|sheet| sheet.find_bar().is_some())
    }

    /// Text that was composed or pasted in a window: for the find bar of the
    /// page there, if that is open, and for nothing else.
    pub(in crate::workspace) fn put_in_find(&mut self, win: Win, text: &str) {
        let Some(open) = self.open.as_mut().filter(|open| open.win == win) else {
            return;
        };
        if let Some(sheet) = &mut open.page.sheet
            && sheet.find_put(text)
        {
            open.page.stale = true;
            open.after.read_on(Instant::now());
        }
    }

    /// Show the file as it is written, or as it is meant again.
    fn turn_page(&mut self) {
        if let Some(open) = &mut self.open
            && doc_of(&open.state).is_some_and(|doc| !doc.plain)
        {
            open.page.raw = !open.page.raw;
        }
    }

    // ---- from one file to another --------------------------------------------------------

    /// Open what a link in the file that is open leads to, in its place.
    fn follow(&mut self, path: &str, session: Option<&Session>, now: Instant) {
        let Some(open) = &mut self.open else { return };
        let State::Ready(picture) = &open.state else {
            return;
        };
        let from = PathBuf::from(&picture.at);
        let folder = from.parent().map(PathBuf::from).unwrap_or_default();
        let here = &open.list[open.index];
        let named = match &here.host {
            Some(host) => Named {
                host: Some(host.clone()),
                path: path.to_owned(),
                bases: vec![folder.to_string_lossy().into_owned()],
                small: false,
            },
            None => {
                // (Whether it is there is found out where it is read, and not
                // here: the disk it is on may not answer.)
                let all = links::path_candidates(path, dirs::home().as_deref(), &[folder]);
                let Some(path) = all.first().and_then(|path| path.to_str()) else {
                    return;
                };
                Named {
                    host: None,
                    path: path.to_owned(),
                    bases: Vec::new(),
                    small: false,
                }
            }
        };
        let left = Left {
            list: std::mem::replace(&mut open.list, vec![named]),
            index: std::mem::take(&mut open.index),
            place: open
                .page
                .sheet
                .as_ref()
                .map(Sheet::place)
                .unwrap_or_default(),
            raw: open.page.raw,
        };
        open.page.trail.push(left);
        open.page.anew();
        self.show_named(session, now);
    }

    /// Go back to the file one came from, to where one was in it.
    fn go_back(&mut self, session: Option<&Session>, now: Instant) {
        let Some(open) = &mut self.open else { return };
        let Some(left) = open.page.trail.pop() else {
            return;
        };
        (open.list, open.index) = (left.list, left.index);
        open.page.anew();
        (open.page.raw, open.page.go) = (left.raw, Some(Go::Back(left.place)));
        self.show_named(session, now);
    }

    /// Do what was asked of the page. Returns what is to be done elsewhere:
    /// what is to be copied, and the address to be opened.
    pub(super) fn page_asked(
        &mut self,
        asked: sheet::Asked,
        session: Option<&Session>,
        now: Instant,
    ) -> (Option<String>, Option<String>) {
        match asked {
            sheet::Asked::Nothing | sheet::Asked::Paste => {}
            sheet::Asked::Copy(text) => return (Some(text), None),
            sheet::Asked::Turn => self.turn_page(),
            sheet::Asked::Back => self.go_back(session, now),
            sheet::Asked::Follow(link) => {
                let sheet = (self.open.as_mut()).and_then(|open| open.page.sheet.as_mut());
                let Some(sheet) = sheet else {
                    return (None, None);
                };
                match sheet.doc().link(link).map_or(Leads::Nowhere, leads) {
                    Leads::Web(to) => return (None, Some(to)),
                    Leads::Here(name) => {
                        if let Some(at) = sheet.doc().head(&name) {
                            sheet.go(at);
                        }
                    }
                    Leads::File(path) => self.follow(&path, session, now),
                    Leads::Nowhere => {}
                }
            }
        }
        (None, None)
    }

    /// The file to open in the editor, if a Markdown file is open, and the
    /// line to open it at: the one that is at the top, if it is not the first.
    /// None, if there is none to open.
    pub(super) fn text_to_open(&mut self) -> Option<Option<(PathBuf, Option<u32>)>> {
        let open = self.open.as_ref()?;
        let named = &open.list[open.index];
        if !named.reads() {
            return None;
        }
        let State::Ready(picture) = &open.state else {
            let there = is_there(open).then(|| (PathBuf::from(&named.path), None));
            return Some(there);
        };
        let sheet = open.page.sheet.as_ref();
        let place = sheet.map_or(0, |sheet| sheet.place().at);
        let doc = picture.text.clone();
        let line = doc.filter(|_| place > 0);
        let line = line.map(|doc| reading::line_of(&doc.source, place));
        let path = match picture.file.clone() {
            None => Some(PathBuf::from(&picture.at)),
            Some(file) => {
                let at = picture.at.clone();
                self.place_for(&at).filter(|path| write_copy(path, &file))
            }
        };
        Some(path.map(|path| (path, line)))
    }

    pub(super) fn describe_page(&self) -> Vec<String> {
        let open = self
            .open
            .as_ref()
            .map(|open| open.page.describe("viewer page"));
        let preview = self.preview.as_ref();
        let preview = preview.map(|preview| preview.page.describe("preview page"));
        open.into_iter().chain(preview).flatten().collect()
    }
}

/// Write a copy of a file that is on another Mac, for the editor. It cannot be
/// written to: what is changed in it would go nowhere, and an editor says so.
fn write_copy(path: &std::path::Path, file: &[u8]) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::remove_file(path);
    let read_only = std::fs::Permissions::from_mode(0o400);
    let wrote = std::fs::write(path, file);
    let wrote = wrote.and_then(|()| std::fs::set_permissions(path, read_only));
    if let Err(e) = &wrote {
        log::warn!("a file could not be written to be opened: {e}");
    }
    wrote.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        session::MouseButton,
        workspace::{
            Launch, Phase, Workspace,
            dictating::tests::{Alone, workspace},
            viewer::{After, Over, Reel, TEMP_PREFIX, caption_lines},
        },
    };
    use std::{fs, time::Duration};

    /// (Long, for a machine with too much to do.)
    const LONG: Duration = Duration::from_secs(240);
    const PLAN: &str = "# The plan\n\nSee [the notes](notes.md), [a shot](../shots/a.png), \
                        [the web](https://example.org/a), [code](main.rs) and [below](#below).\n\n";

    fn scratch(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hexcode-reads-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("docs")).expect("a scratch folder");
        fs::create_dir_all(dir.join("shots")).expect("a scratch folder");
        fs::canonicalize(&dir).expect("its real path")
    }

    fn png() -> Vec<u8> {
        crate::pictures::decode::tests::png(8, 6, |_, _| [200, 0, 0, 255])
    }

    fn long() -> String {
        let lines: String = (1..=300).map(|n| format!("line {n}\n\n")).collect();
        format!("{PLAN}{lines}## Below\n\nthe end\n")
    }

    /// A window with a session in it that has written `lines` in a project's
    /// folder, and somebody at it.
    struct Desk {
        w: Alone,
        view: wgpu::TextureView,
        dir: PathBuf,
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    impl Desk {
        /// None on a machine with nothing to draw by.
        fn new(test: &str, lines: &str) -> Option<Self> {
            let mut w = workspace()?;
            let dir = scratch(test);
            fs::write(dir.join("docs/plan.md"), long()).unwrap();
            fs::write(
                dir.join("docs/notes.md"),
                "# Notes\n\nBack to [it](plan.md).\n",
            )
            .unwrap();
            fs::write(dir.join("shots/a.png"), png()).unwrap();
            let print = format!("printf '{lines}\\r\\nthat is all'; cat");
            let launch = Launch::Command {
                argv: vec!["/bin/sh".to_owned(), "-c".to_owned(), print],
                cwd: Some(dir.clone()),
            };
            let id = w.spawn(launch).unwrap();
            w.activate(id);
            let view = crate::headless::offscreen_target(&w.gpu, (1000, 700)).1;
            let mut desk = Self { w, view, dir };
            desk.until("what it writes", |w| {
                let slot = w.slot(id).unwrap();
                slot.session.text_cell("that is all").is_some()
            });
            desk.until("its place", |w| {
                w.picture_spot(Win::Main, "that is").is_some()
            });
            Some(desk)
        }

        fn frame(&mut self) -> Option<Instant> {
            self.w.pump();
            self.w.render_in(Win::Main, &self.view).unwrap().deadline
        }

        /// Frames as they come, until something is so.
        fn until(&mut self, what: &str, done: impl Fn(&Workspace) -> bool) {
            let began = Instant::now();
            while !done(&self.w) {
                assert!(began.elapsed() < LONG, "{what}: {:#?}", self.said());
                self.frame();
                thread::sleep(Duration::from_millis(4));
            }
        }

        fn said(&self) -> Vec<String> {
            self.w.describe_viewer()
        }

        fn click(&mut self, text: &str) {
            let at = self.w.picture_spot(Win::Main, text).expect("in sight");
            self.press(at.into());
        }

        fn press(&mut self, at: Vec2) {
            self.w.mouse_move_in(Win::Main, at.x, at.y);
            self.w.mouse_button_in(Win::Main, MouseButton::Left, true);
            self.w.mouse_button_in(Win::Main, MouseButton::Left, false);
        }

        /// Have a file open, by a click on its path.
        fn open(&mut self, path: &str, says: &str) {
            self.click(path);
            self.shows(says);
        }

        fn shows(&mut self, says: &str) {
            self.until(says, |w| rows(w).iter().any(|row| row.contains(says)));
        }

        /// Where some words are on the page that is open.
        fn words(&self, words: &str) -> Vec2 {
            let rows = rows(&self.w);
            let row = rows.iter().position(|row| row.contains(words));
            let row = row.unwrap_or_else(|| panic!("no {words:?} in {rows:#?}"));
            let col = rows[row][..rows[row].find(words).unwrap()].chars().count();
            let canvas = self.w.main_canvas();
            let (center, size) = self.w.viewer.page_place(canvas).expect("a page");
            let open = self.w.viewer.open.as_ref().unwrap();
            let grid = open.page.drawn.as_ref().unwrap().0.grid();
            let cell = Vec2::new(grid.cell_w as f32, grid.cell_h as f32);
            let into = Vec2::new(col as f32 + 0.5, row as f32 + 0.5) * cell;
            center - size / 2.0 + Vec2::splat(grid.pad as f32) + into
        }

        fn key(&mut self, key: Key, mods: Mods) {
            let input = KeyInput {
                key,
                mods,
                action: KeyAction::Press,
                text: None,
                unshifted: None,
                consumed_mods: Mods::empty(),
            };
            self.w.key_in(Win::Main, &input);
        }

        fn caption(&self) -> Vec<String> {
            let open = self.w.viewer.open.as_ref().expect("open");
            let lines = caption_lines(open, 200, Instant::now()).into_iter();
            lines.map(|(line, _)| line).collect()
        }
    }

    /// The rows in sight of the page that is open.
    fn rows(w: &Workspace) -> Vec<String> {
        let open = w.viewer.open.as_ref();
        let sheet = open.and_then(|open| open.page.sheet.as_ref());
        sheet.map(Sheet::lines).unwrap_or_default()
    }

    #[test]
    fn a_markdown_file_opens_and_is_stepped_to_among_the_pictures_and_goes_to_the_editor() {
        let lines = "docs/plan.md shots/a.png\\r\\n[file] docs/notes.md (30B)";
        let Some(mut desk) = Desk::new("open", lines) else {
            return;
        };
        desk.open("docs/plan.md", "The plan");
        let said = desk.caption();
        assert_eq!(said[0], "plan.md");
        assert!(said[1].starts_with("3.") && said[1].contains(" KB  \u{b7}  0%  \u{b7}  1 of 3"));
        for key in [
            "Left/Right: the others",
            "R: as it is written",
            "Return: open in the editor",
            "Cmd+C: copy all of it",
            "Esc: close",
        ] {
            assert!(said[2].contains(key), "{said:?}");
        }
        // Up and Down go through it, and Left and Right to the others.
        desk.key(Key::ArrowDown, Mods::empty());
        desk.key(Key::End, Mods::empty());
        assert!(desk.caption()[1].contains("100%"));
        desk.key(Key::ArrowRight, Mods::empty());
        assert_eq!(desk.caption()[0], "a.png");
        assert!(rows(&desk.w).is_empty());
        desk.key(Key::ArrowDown, Mods::empty());
        desk.shows("Notes");
        assert!(desk.caption()[1].contains("3 of 3") && !desk.caption()[1].contains('%'));
        // Return: the file itself, in the editor, and nothing is opened by
        // anything else.
        assert!(desk.w.take_files().0.is_empty());
        desk.key(Key::Enter, Mods::empty());
        let (files, editor) = desk.w.take_files();
        assert_eq!(
            (files[0].path.clone(), files[0].line),
            (desk.dir.join("docs/notes.md"), None)
        );
        let command = links::open_command(&files[0], false, editor.as_deref(), "/bin/zsh");
        let path = files[0].path.to_str().unwrap().to_owned();
        assert_eq!(command.unwrap(), ["/usr/bin/open", "-t", &path]);
        assert!(desk.w.viewer_over(Win::Main), "it stays open");
        let sessions = desk.w.slots.len();
        for (key, mods) in [(Key::Escape, Mods::empty()), (Key::W, Mods::SUPER)] {
            desk.key(key, mods);
            assert!(!desk.w.viewer_over(Win::Main));
            assert_eq!(desk.w.slots.len(), sessions);
            if key == Key::Escape {
                thread::sleep(Duration::from_millis(600));
                desk.open("docs/plan.md", "The plan");
            }
        }
        // And so does a click beside it.
        thread::sleep(Duration::from_millis(600));
        desk.open("docs/plan.md", "The plan");
        desk.press(Vec2::new(3.0, 300.0));
        assert!(!desk.w.viewer_over(Win::Main));
    }

    #[test]
    fn it_opens_at_the_line_that_is_written_after_its_path_and_so_does_the_editor() {
        let Some(mut desk) = Desk::new("line", "see docs/plan.md:105 there") else {
            return;
        };
        let text = long();
        let line = text.lines().nth(104).unwrap();
        assert_eq!(line, "line 51");
        desk.open("docs/plan.md:105", line);
        assert_eq!(rows(&desk.w)[0].trim(), line);
        desk.key(Key::Enter, Mods::empty());
        assert_eq!(desk.w.take_files().0[0].line, Some(105));
        // As it is written, and back: at the same place.
        for (raw, first) in [(true, "line 51"), (false, "line 51")] {
            desk.key(Key::R, Mods::empty());
            desk.until("it turned", |w| {
                let page = &w.viewer.open.as_ref().unwrap().page;
                page.sheet.as_ref().unwrap().is_raw() == raw
            });
            assert_eq!(rows(&desk.w)[0].trim(), first);
            let said = desk.caption();
            assert_eq!(said[1].contains("as it is written"), raw);
            assert_eq!(said[2].contains("R: laid out"), raw, "{said:?}");
        }
        desk.key(Key::R, Mods::empty());
        desk.key(Key::Home, Mods::empty());
        desk.shows("# The plan");
        desk.key(Key::C, Mods::SUPER);
        assert_eq!(desk.w.take_clipboard(), Some(text));
    }

    #[test]
    fn a_link_opens_what_it_leads_to_only_when_it_is_clicked_and_one_goes_back() {
        let Some(mut desk) = Desk::new("links", "docs/plan.md") else {
            return;
        };
        desk.open("docs/plan.md", "The plan");
        // Pointed at, it says where it goes, and nothing comes of that.
        for (words, says) in [
            ("the web", "https://example.org/a"),
            ("the notes", "notes.md"),
            ("code", "main.rs  \u{b7}  not opened from here"),
        ] {
            let at = desk.words(words);
            assert!(desk.w.mouse_move_in(Win::Main, at.x, at.y), "{words}");
            // (What it was on under the page is let go with the next frame.)
            desk.frame();
            assert_eq!(desk.caption()[2], says);
            assert_eq!(desk.w.pointing_in(Win::Main), words != "code");
        }
        let nothing = |desk: &mut Desk| {
            desk.frame();
            desk.w.take_links().is_empty() && desk.w.take_files().0.is_empty()
        };
        assert!(nothing(&mut desk));
        // One to code does nothing; one to the web goes where a session's do.
        let at = desk.words("code");
        desk.press(at);
        assert!(nothing(&mut desk) && desk.caption()[0] == "plan.md");
        let at = desk.words("the web");
        desk.press(at);
        assert_eq!(desk.w.take_links(), ["https://example.org/a"]);
        // One within it goes there.
        let at = desk.words("below");
        desk.press(at);
        desk.shows("the end");
        desk.key(Key::Home, Mods::empty());
        // To another file, and from there back to where one was.
        for _ in 0..4 {
            desk.key(Key::ArrowDown, Mods::empty());
        }
        let first = rows(&desk.w)[0].clone();
        assert!(first.contains("See the notes"), "{first}");
        let at = desk.words("the notes");
        desk.press(at);
        desk.shows("Back to it");
        assert!(desk.caption()[2].starts_with("Backspace: back"));
        assert_eq!(desk.caption()[0], "notes.md");
        desk.key(Key::Backspace, Mods::empty());
        desk.shows("line 1");
        assert_eq!(
            (desk.caption()[0].as_str(), &rows(&desk.w)[0]),
            ("plan.md", &first)
        );
        assert!(!desk.caption()[2].contains("Backspace"));
        // To a picture, which is one key away from it as well.
        let at = desk.words("a shot");
        desk.press(at);
        assert_eq!(desk.caption()[0], "a.png");
        desk.until("a picture", |w| {
            matches!(&w.viewer.open.as_ref().unwrap().state, State::Ready(_))
        });
        assert!(desk.caption()[2].starts_with("Backspace: back"));
        desk.key(Key::BracketLeft, Mods::SUPER);
        desk.shows("line 1");
        // With nowhere to go back to, there is nothing to it.
        desk.key(Key::Backspace, Mods::empty());
        assert_eq!(desk.caption()[0], "plan.md");
        // One that leads to no file there is says so, and one goes back.
        fs::remove_file(desk.dir.join("docs/notes.md")).unwrap();
        let at = desk.words("the notes");
        desk.press(at);
        desk.until("a reason", |w| {
            matches!(
                &w.viewer.open.as_ref().unwrap().state,
                State::Failed(Refusal::Missing)
            )
        });
        desk.key(Key::Backspace, Mods::empty());
        desk.shows("line 1");
    }

    #[test]
    fn it_scrolls_with_fingers_and_wheel_and_not_to_the_side() {
        let Some(mut desk) = Desk::new("scroll", "docs/plan.md") else {
            return;
        };
        desk.open("docs/plan.md", "The plan");
        let high = desk.w.viewer.open.as_ref().unwrap().page.row;
        let place = |desk: &Desk| {
            let page = &desk.w.viewer.open.as_ref().unwrap().page;
            page.sheet.as_ref().unwrap().bar().unwrap().0
        };
        let first = place(&desk);
        let now = Instant::now();
        desk.w
            .fingers_in(Win::Main, Vec2::new(high * 9.0, 0.0), Phase::Begins, now);
        desk.w.notches_in(Win::Main, Vec2::new(4.0, 0.0));
        assert_eq!(place(&desk), first, "to the side there is nothing");
        // Half a row and half a row are one.
        let later = now + Duration::from_secs(1);
        desk.w
            .fingers_in(Win::Main, Vec2::new(0.0, high * 0.5), Phase::Begins, later);
        assert_eq!(place(&desk), first);
        desk.w.fingers_in(
            Win::Main,
            Vec2::new(high * 3.0, high * 0.6),
            Phase::Goes,
            later,
        );
        let one = place(&desk);
        assert!(one > first);
        desk.w.notches_in(Win::Main, Vec2::new(0.0, 1.0));
        let four = place(&desk);
        assert!(((four - first) / (one - first) - 4.0).abs() < 0.01);
        desk.w.notches_in(Win::Main, Vec2::new(0.0, -9.0));
        assert_eq!(place(&desk), first);
        // Selected with the pointer, and copied.
        let (from, to) = (desk.words("The plan"), desk.words("plan"));
        desk.w.mouse_move_in(Win::Main, from.x, from.y);
        desk.w.mouse_button_in(Win::Main, MouseButton::Left, true);
        assert!(desk.w.mouse_move_in(Win::Main, to.x, to.y));
        desk.w.mouse_button_in(Win::Main, MouseButton::Left, false);
        assert!(desk.caption()[2].contains("Cmd+C: copy  "));
        desk.key(Key::C, Mods::SUPER);
        assert_eq!(desk.w.take_clipboard().as_deref(), Some("The p"));
    }

    #[test]
    fn a_file_that_changes_is_shown_as_it_is_now_and_nothing_is_drawn_for_one_that_does_not() {
        let Some(mut desk) = Desk::new("change", "docs/plan.md") else {
            return;
        };
        desk.open("docs/plan.md", "The plan");
        for _ in 0..5 {
            desk.key(Key::PageDown, Mods::empty());
        }
        let first = rows(&desk.w)[0].clone();
        let file = desk.dir.join("docs/plan.md");
        fs::write(
            &file,
            format!("# New\n\nMore of it, at the top.\n\n{}", long()),
        )
        .unwrap();
        // (It is asked after a moment after it was read: see `After`.)
        desk.until("what there is now", |w| {
            let open = w.viewer.open.as_ref().unwrap();
            doc_of(&open.state).is_some_and(|doc| doc.source.starts_with("# New"))
                && (open.page.sheet.as_ref())
                    .is_some_and(|sheet| Arc::ptr_eq(sheet.doc(), doc_of(&open.state).unwrap()))
        });
        assert_eq!(rows(&desk.w)[0], first);
        // Once it is not asked after any more, nothing of it is due, however
        // long it stays; and a key has it asked after once.
        let after = |desk: &Desk| desk.w.viewer.open.as_ref().unwrap().after.at;
        {
            let after = &mut desk.w.viewer.open.as_mut().unwrap().after;
            (after.at, after.same) = (None, super::super::ASKED_MOST);
        }
        let now = Instant::now() + Duration::from_secs(60);
        let id = desk.w.active.unwrap();
        let due = |desk: &mut Desk| {
            let Workspace { viewer, slots, .. } = &mut *desk.w;
            let slot = slots.iter().find(|slot| slot.session.id == id);
            viewer.tend(Win::Main, slot, Vec2::ZERO, now)
        };
        assert_eq!(due(&mut desk), None);
        let page = &desk.w.viewer.open.as_ref().unwrap().page;
        assert!(!page.stale && page.laying.is_none());
        desk.key(Key::ArrowDown, Mods::empty());
        assert!(after(&desk).is_some());
        let state = &mut desk.w.viewer.open.as_mut().unwrap().after;
        state.heard(false, now);
        assert_eq!(state.at, None);
    }

    #[test]
    fn one_that_cannot_be_laid_out_says_so_and_offers_the_editor() {
        let Some(mut desk) = Desk::new("large", "docs/large.md docs/none.md docs/gone.md") else {
            return;
        };
        let large = vec![b'a'; reading::MAX_BYTES as usize + 1];
        fs::write(desk.dir.join("docs/large.md"), large).unwrap();
        fs::write(desk.dir.join("docs/none.md"), [0; 9]).unwrap();
        thread::sleep(Duration::from_millis(1_100));
        for (path, says) in [
            (
                "docs/large.md",
                "too large to show here: a little over 2.0 MB (2.0 MB at most)",
            ),
            ("docs/none.md", "not text, whatever it is called"),
        ] {
            desk.click(path);
            desk.until("a reason", |w| {
                let open = w.viewer.open.as_ref();
                open.is_some_and(|open| matches!(open.state, State::Failed(_)))
            });
            let said = desk.caption();
            assert!(said[1].starts_with(says), "{said:?}");
            assert!(said[2].contains("Return: open in the editor"), "{said:?}");
            desk.key(Key::Enter, Mods::empty());
            assert_eq!(desk.w.take_files().0[0].path, desk.dir.join(path));
            desk.key(Key::Escape, Mods::empty());
            thread::sleep(Duration::from_millis(600));
        }
        // (In a session on this Mac one that is not there is no link at all.)
        desk.click("docs/gone.md");
        desk.frame();
        assert!(desk.w.viewer.pending.is_none() && !desk.w.viewer_over(Win::Main));
    }

    #[test]
    fn the_pointer_at_rest_on_a_path_shows_the_beginning_of_the_file() {
        let Some(mut desk) = Desk::new("preview", "docs/plan.md and more") else {
            return;
        };
        let at = desk.w.picture_spot(Win::Main, "docs/plan.md").unwrap();
        desk.w.mouse_move_in(Win::Main, at.0, at.1);
        desk.until("a preview", |w| {
            let preview = w.viewer.preview.as_ref();
            preview.is_some_and(|preview| preview.page.size().is_some())
        });
        let preview = desk.w.viewer.preview.as_ref().unwrap();
        let sheet = preview.page.sheet.as_ref().unwrap();
        assert!(sheet.lines().iter().any(|line| line.contains("The plan")));
        assert!(sheet.lines().len() <= usize::from(PREVIEW.1));
        let canvas = desk.w.main_canvas();
        let (center, size) = desk.w.viewer.preview_place(canvas).expect("a place");
        assert!(center.y - size.y / 2.0 > at.1, "under the path");
        assert!(desk.w.viewer.tiles(canvas).len() == 1);
        // It goes with the pointer.
        let away = desk.w.picture_spot(Win::Main, "and more").unwrap();
        desk.w.mouse_move_in(Win::Main, away.0, away.1);
        desk.until("it to go", |w| w.viewer.preview.is_none());
    }

    #[test]
    fn it_is_in_the_colours_of_the_theme_and_changes_with_that() {
        let Some(mut desk) = Desk::new("theme", "docs/plan.md") else {
            return;
        };
        desk.open("docs/plan.md", "The plan");
        desk.frame();
        let was = desk.w.viewer.colours.clone();
        assert_eq!(was.page, desk.w.theme.background);
        assert!(!desk.w.viewer.open.as_ref().unwrap().page.stale);
        desk.w.theme_command("Nord").unwrap();
        desk.w.tend_theme();
        assert_ne!(desk.w.viewer.colours, was);
        assert_eq!(desk.w.viewer.colours.page, desk.w.theme.background);
        assert!(desk.w.viewer.open.as_ref().unwrap().page.stale);
        desk.frame();
        assert!(!desk.w.viewer.open.as_ref().unwrap().page.stale);
    }

    #[test]
    fn find_is_opened_typed_in_and_closed_before_the_file_is() {
        let Some(mut desk) = Desk::new("find", "docs/plan.md") else {
            return;
        };
        desk.open("docs/plan.md", "The plan");
        desk.key(Key::F, Mods::SUPER);
        for (key, letter) in [(Key::R, "l"), (Key::Unidentified, "ine 200")] {
            let input = KeyInput {
                key,
                mods: Mods::empty(),
                action: KeyAction::Press,
                text: Some(letter.to_owned()),
                unshifted: None,
                consumed_mods: Mods::empty(),
            };
            desk.w.key_in(Win::Main, &input);
        }
        desk.frame();
        assert!(rows(&desk.w).iter().any(|row| row.trim() == "line 200"));
        let said = desk.said().join("\n");
        assert!(
            said.contains("find bar:") && said.contains("line 200"),
            "{said}"
        );
        assert!(
            said.contains("1 match") || said.contains("1 of 1"),
            "{said}"
        );
        // What is composed is put there, and what is pasted: one line of it.
        let looks_for = |desk: &Desk| {
            let page = &desk.w.viewer.open.as_ref().unwrap().page;
            let (input, _) = page.sheet.as_ref().unwrap().find_bar()?;
            Some(input.text().to_owned())
        };
        let cmd = |key| KeyInput {
            key,
            mods: Mods::SUPER,
            action: KeyAction::Press,
            text: None,
            unshifted: None,
            consumed_mods: Mods::empty(),
        };
        desk.key(Key::Backspace, Mods::SUPER);
        desk.w.text_in(Win::Main, "caf\u{e9}\u{65e5}");
        assert_eq!(looks_for(&desk).unwrap(), "caf\u{e9}\u{65e5}");
        desk.key(Key::Backspace, Mods::SUPER);
        let pasted = desk.w.key_in(Win::Main, &cmd(Key::V));
        assert_eq!(pasted, crate::workspace::KeyOutcome::Paste);
        desk.w.paste_in(Win::Main, "\nline 150\nand more");
        assert_eq!(looks_for(&desk).unwrap(), "line 150");
        desk.frame();
        assert!(rows(&desk.w).iter().any(|row| row.trim() == "line 150"));
        for closes in [false, true] {
            desk.key(Key::Escape, Mods::empty());
            if !closes {
                // With the bar closed there is nowhere to put any.
                let pasted = desk.w.key_in(Win::Main, &cmd(Key::V));
                assert_eq!(pasted, crate::workspace::KeyOutcome::Handled);
                desk.w.text_in(Win::Main, "typed");
                desk.w.paste_in(Win::Main, "pasted");
                assert_eq!(looks_for(&desk), None);
            }
            assert_eq!(desk.w.viewer_over(Win::Main), !closes);
            // (The key is let go before it goes down again.)
        }
    }

    /// Whatever is typed, composed, pasted or dropped while a picture or a page
    /// is open over a session, in the main window or in the session's own: none
    /// of it comes to the session, and the clipboard is read for the find bar of
    /// a page alone.
    #[test]
    fn nothing_comes_to_a_session_that_lies_under_a_picture_or_a_page() {
        use crate::{clipboard::Made, workspace::KeyOutcome};
        for popped in [false, true] {
            let Some(mut desk) = Desk::new("under", "docs/plan.md shots/a.png") else {
                return;
            };
            let id = desk.w.active.unwrap();
            let win = match popped {
                true => Win::Pop(id),
                false => Win::Main,
            };
            if popped {
                assert!(desk.w.pop_out(id, (1000, 700), 1.0, 0.0).unwrap());
            }
            let until = |desk: &mut Desk, done: &dyn Fn(&Workspace) -> bool| {
                let began = Instant::now();
                while !done(&desk.w) {
                    assert!(began.elapsed() < LONG, "{:#?}", desk.said());
                    desk.w.pump();
                    desk.w.render_in(win, &desk.view).unwrap();
                    thread::sleep(Duration::from_millis(4));
                }
            };
            let key = |desk: &mut Desk, key, mods, text: Option<&str>| {
                let input = KeyInput {
                    key,
                    mods,
                    action: KeyAction::Press,
                    text: text.map(str::to_owned),
                    unshifted: None,
                    consumed_mods: Mods::empty(),
                };
                desk.w.key_in(win, &input)
            };
            for (path, finds) in [
                ("shots/a.png", false),
                ("docs/plan.md", false),
                ("docs/plan.md", true),
            ] {
                until(&mut desk, &|w| w.picture_spot(win, path).is_some());
                let at = desk.w.picture_spot(win, path).unwrap();
                desk.w.mouse_move_in(win, at.0, at.1);
                desk.w.mouse_button_in(win, MouseButton::Left, true);
                desk.w.mouse_button_in(win, MouseButton::Left, false);
                until(&mut desk, &|w| {
                    let open = w.viewer.open.as_ref();
                    open.is_some_and(|open| match path {
                        "docs/plan.md" => open.page.sheet.is_some(),
                        _ => matches!(open.state, State::Ready(_)),
                    })
                });
                if finds {
                    key(&mut desk, Key::F, Mods::SUPER, None);
                }
                assert_eq!(desk.w.viewer.finds_in(win), finds);
                let pasted = key(&mut desk, Key::V, Mods::SUPER, None);
                assert_eq!(pasted == KeyOutcome::Paste, finds, "{path}");
                key(&mut desk, Key::Z, Mods::empty(), Some("under-a"));
                let board = Made::text("under-b\n");
                desk.w.paste_from(win, &board);
                let read = board.asked.lock().unwrap().len();
                assert_eq!(
                    read,
                    usize::from(finds),
                    "{path}: read without a use for it"
                );
                desk.w.paste_in(win, "under-c\n");
                desk.w.text_in(win, "under-d");
                desk.w
                    .drop_files_in(win, Some(at), vec![PathBuf::from("/under-e")]);
                assert!(desk.w.viewer_over(win));
                for _ in 0..1 + usize::from(finds) {
                    key(&mut desk, Key::Escape, Mods::empty(), None);
                }
                assert!(!desk.w.viewer_over(win));
                thread::sleep(Duration::from_millis(600));
            }
            // (What is typed after that does come, and had any before it, that
            // would have come sooner.)
            desk.w.text_in(win, "the first there is");
            let said = |w: &Workspace| w.slot(id).unwrap().session.text_near_end(100);
            until(&mut desk, &|w| said(w).contains("the first there is"));
            assert!(!said(&desk.w).contains("under-"), "{}", said(&desk.w));
        }
    }

    /// One in a session on another Mac, that has come.
    fn fetched(text: &str) -> Viewer {
        let mut viewer = Viewer::new(Arc::new(|| {}));
        let named = Named {
            host: Some("dev@mini.local".to_owned()),
            path: "docs/plan.md".to_owned(),
            bases: vec!["~/shop".to_owned()],
            small: false,
        };
        viewer.open = Some(Open {
            win: Win::Main,
            over: Over::Terminal,
            session: 1,
            machine: Some("mini".to_owned()),
            list: vec![named.clone()],
            index: 0,
            state: State::Loading { got: 0, of: 0 },
            after: After::default(),
            texture: None,
            reel: Reel::default(),
            page: Page::default(),
            asked: true,
            caption: None,
            caption_cells: 0,
        });
        let (bytes, at) = (text.as_bytes().to_vec(), "/Users/dev/shop/docs/plan.md");
        let stamp = (bytes.len() as u64, 7);
        let stop = AtomicBool::new(false);
        let picture = taken(bytes, at.to_owned(), stamp, false, true, &stop).expect("a text");
        viewer.news.0.send(News::Done(named, Ok(picture))).unwrap();
        viewer.pump(|_| None, Instant::now());
        viewer
    }

    /// Have what is open laid out, as a frame does.
    fn lay_out(viewer: &mut Viewer) {
        let began = Instant::now();
        loop {
            let open = viewer.open.as_mut().unwrap();
            let doc = doc_of(&open.state).expect("a text").clone();
            open.page.tend(&doc, (80, 20), || {});
            if open.page.sheet.is_some() && open.page.laying.is_none() {
                return;
            }
            assert!(began.elapsed() < LONG);
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn one_on_another_mac_says_so_and_its_copy_for_the_editor_cannot_be_written_to() {
        use std::os::unix::fs::PermissionsExt;
        let text = "# The plan\n\nSee [the notes](../notes.md) and caf\u{e9}.\n";
        let mut viewer = fetched(text);
        lay_out(&mut viewer);
        let said = |viewer: &Viewer| -> Vec<String> {
            let open = viewer.open.as_ref().unwrap();
            let lines = caption_lines(open, 200, Instant::now()).into_iter();
            lines.map(|(line, _)| line).collect()
        };
        assert_eq!(said(&viewer)[1], "52 B  \u{b7}  on mini");
        assert!(said(&viewer)[2].contains("Return: open a copy in the editor"));
        let dir = scratch("copy");
        viewer.temp_for_test(dir.join(TEMP_PREFIX));
        // (Twice: the first copy is no obstacle to the second.)
        for _ in 0..2 {
            let (path, line) = viewer.file_to_open().expect("a copy");
            assert!(
                path.starts_with(&dir) && path.ends_with("plan.md"),
                "{path:?}"
            );
            assert_eq!((fs::read(&path).unwrap(), line), (text.into(), None));
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o400);
        }
        // A link in it leads to a file on that Mac, from the folder it is in.
        let now = Instant::now();
        let follow = sheet::Asked::Follow(1);
        assert_eq!(viewer.page_asked(follow, None, now), (None, None));
        let open = viewer.open.as_ref().unwrap();
        let named = &open.list[open.index];
        assert_eq!(named.host.as_deref(), Some("dev@mini.local"));
        assert_eq!(named.path, "../notes.md");
        assert_eq!(named.bases, ["/Users/dev/shop/docs"]);
        assert_eq!(said(&viewer)[0], "notes.md");
        drop(viewer);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn copied_before_it_is_laid_out_it_leaves_the_clipboard_as_it_is() {
        let mut viewer = fetched("# The plan\n");
        let copy = KeyInput {
            key: Key::C,
            mods: Mods::SUPER,
            action: KeyAction::Press,
            text: None,
            unshifted: None,
            consumed_mods: Mods::empty(),
        };
        let (_, asked) = viewer.key(Win::Main, &copy, None).unwrap();
        assert!(matches!(asked, Asked::Nothing));
        thread::sleep(Duration::from_millis(200));
        viewer.pump(|_| None, Instant::now());
        assert!(viewer.take_copy().is_none());
        // Once it is, that is what is copied.
        lay_out(&mut viewer);
        let (_, asked) = viewer.key(Win::Main, &copy, None).unwrap();
        let Asked::Page(sheet::Asked::Copy(text)) = asked else {
            panic!("nothing is copied");
        };
        assert_eq!(text, "# The plan\n");
    }

    #[test]
    fn for_a_preview_no_more_than_the_beginning_is_taken_apart() {
        let stop = AtomicBool::new(false);
        let text = "some words\n\n".repeat(100_000);
        let stamp = (text.len() as u64, 1);
        let small = taken(
            text.clone().into(),
            "/a.md".into(),
            stamp,
            true,
            false,
            &stop,
        )
        .unwrap();
        let doc = small.text.as_ref().unwrap();
        assert_eq!(doc.source.len() as u64, PREVIEW_BYTES);
        assert_eq!(
            (small.bytes, small.file.is_none()),
            (text.len() as u64, true)
        );
        // What it takes counts with what is kept.
        let whole = taken(
            text.clone().into(),
            "/a.md".into(),
            stamp,
            false,
            true,
            &stop,
        )
        .unwrap();
        assert!(whole.weight() > 2 * text.len());
        // Nobody wants it any more.
        stop.store(true, Ordering::SeqCst);
        let gone = taken(text.into(), "/a.md".into(), stamp, false, false, &stop);
        assert!(matches!(gone, Err(Refusal::Lost)));
    }

    #[test]
    fn a_page_is_laid_out_again_for_another_width_and_the_old_one_stays_until_then() {
        let mut viewer = fetched(&long());
        lay_out(&mut viewer);
        let page = &mut viewer.open.as_mut().unwrap().page;
        let doc = page.sheet.as_ref().unwrap().doc().clone();
        page.tend(&doc, (40, 20), || {});
        let laying = page.laying.as_ref().expect("on its way");
        let stop = laying.stop.clone();
        assert!(page.sheet.as_ref().unwrap().cols() == 80 + 2 * SIDE);
        // One nobody waits for any more is told to stop, and there is no other
        // beside it, however many widths the window goes through.
        for cols in (41..=50).rev().chain([50]) {
            page.tend(&doc, (cols, 20), || {});
            let laying = page.laying.as_ref();
            let same = laying.is_some_and(|laying| Arc::ptr_eq(&laying.stop, &stop));
            assert!(stop.load(Ordering::SeqCst) || !same);
        }
        let began = Instant::now();
        // (It may be as wide as that from the first time round, with the last that nobody waits
        // for not yet at its end.)
        while page.of.as_ref().unwrap().cols != 50 || page.laying.is_some() {
            assert!(began.elapsed() < LONG);
            page.tend(&doc, (50, 20), || {});
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(page.sheet.as_ref().unwrap().cols(), 50 + 2 * SIDE);
        // Nothing more is asked for once it is as it is wanted.
        page.tend(&doc, (50, 20), || panic!("laid out for nothing"));
        assert!(page.laying.is_none());
    }
}
