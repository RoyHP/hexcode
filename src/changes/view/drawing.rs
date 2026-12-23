//! The panel's picture, in cells: where everything goes in the room there
//! is, and what is said in it. As it is drawn, what can be clicked is noted
//! (`View::hits`), and which part of which line is where (`View::lines`).

use super::*;
use crate::{
    changes::{git, ink::Ink, wire},
    session::{Cursor, CursorShape, cell_flags},
};

impl View {
    // ---- its picture -------------------------------------------------------------

    /// Where the picture that is shown goes, in cells.
    pub fn picture_place(&self) -> Option<(Range<u16>, Range<u16>)> {
        let is = matches!(&self.shown, Some((_, Content::Picture(..)))) && !self.nothing_left();
        is.then(|| self.places.page.clone())
    }

    /// Which file is shown as a picture.
    pub fn picture_of(&self) -> Option<&Name> {
        match &self.shown {
            Some((wanted, Content::Picture(..))) => Some(wanted.of.path()),
            _ => None,
        }
    }

    /// When what is said of how long ago something was is no longer so, or
    /// a wait is long enough to be said.
    pub fn next(&self, now: Instant) -> Option<Instant> {
        let ages = self.read.map(|read| {
            let age = now.saturating_duration_since(read).as_secs();
            read + Duration::from_secs((age / 60 + 1) * 60)
        });
        let wait = self
            .wanted
            .as_ref()
            .map(|awaited| awaited.since + SAY_WAITING);
        ages.into_iter().chain(wait.filter(|at| *at > now)).min()
    }

    pub fn frame(&mut self, now: Instant) -> Frame {
        let (canvas, cursor) = self.draw(now);
        canvas.frame(cursor, None)
    }

    /// What it says, a row at a time.
    pub fn lines(&mut self, now: Instant) -> Vec<String> {
        let rows = self.rows;
        let (canvas, _) = self.draw(now);
        (0..rows).map(|y| canvas.text(y)).collect()
    }

    fn draw(&mut self, now: Instant) -> (Canvas, Option<Cursor>) {
        let mut canvas = Canvas::new(self.cols, self.rows);
        let c = &mut canvas;
        self.places = Places::of(self.cols, self.rows, self.tabs.len() > 1, self.listed());
        self.hits.clear();
        let places = self.places.clone();
        if let Some(y) = places.tabs {
            self.draw_tabs(c, y);
        }
        self.draw_head(c, places.head, now);
        self.draw_modes(c, places.modes);
        let cursor = self.draw_field(c, &places.field);
        self.draw_list(c, &places.list);
        self.draw_page(c, &places, now);
        self.draw_keys(c, places.keys, now);
        (canvas, cursor)
    }

    fn is_pointed(&self, hit: &Hit) -> bool {
        self.held == Held::Nothing
            && self
                .pointer
                .is_some_and(|(col, row)| self.hit(col, row) == Some(hit))
    }

    /// Something that can be clicked, on one row. (Asked after the row is
    /// among the hits: what is under the pointer is so of this picture.)
    fn clickable(&mut self, across: Range<u16>, y: u16, hit: Hit) -> bool {
        self.hits.push((across, y..y + 1, hit.clone()));
        self.is_pointed(&hit)
    }

    /// The row of projects: with their branches where there is room, and if
    /// there is not room for all of them, those about the chosen one.
    fn draw_tabs(&mut self, c: &mut Canvas, y: u16) {
        struct Said {
            chip: String,
            name: String,
            branch: String,
            count: String,
        }
        let wide = |said: &Said| {
            let part = |text: &str| if text.is_empty() { 0 } else { width(text) + 1 };
            part(&said.chip) + width(&said.name) + 2 + part(&said.branch) + part(&said.count)
        };
        let end = c.cols().saturating_sub(2);
        let forms = [(true, 40), (false, 40), (false, 14)];
        let mut said: Vec<Said> = Vec::new();
        for (branches, most) in forms {
            said = (self.tabs.iter())
                .map(|tab| Said {
                    chip: tab
                        .machine
                        .as_ref()
                        .map_or(String::new(), |m| format!(" {} ", cut(&shown(m), 14))),
                    name: cut(&shown(&tab.name), most),
                    branch: if branches {
                        cut(&tab.branch, 30)
                    } else {
                        String::new()
                    },
                    count: tab
                        .files
                        .filter(|n| *n > 0)
                        .map_or(String::new(), thousands),
                })
                .collect();
            let all: u32 = said.iter().map(|said| u32::from(wide(said)) + 1).sum();
            if all <= u32::from(end) {
                break;
            }
        }
        // From which one, so that the chosen one is seen, with those before
        // it for as long as there is room.
        let room = end.saturating_sub(8);
        let mut from = self.at.min(said.len().saturating_sub(1));
        let mut used = said.get(from).map_or(0, wide);
        while from > 0 && used + wide(&said[from - 1]) < room {
            from -= 1;
            used += wide(&said[from]) + 1;
        }
        let mut x = 1;
        if from > 0 {
            x = c.put(x, y, end, &format!("‹{from} "), DIM, 0);
        }
        for (at, tab) in said.iter().enumerate().skip(from) {
            let left = said.len() - at - 1;
            let keep = if left > 0 { 4 } else { 0 };
            if x + wide(tab) > end.saturating_sub(keep) && at > from {
                c.put(x, y, end, &format!(" {}›", left + 1), DIM, 0);
                break;
            }
            let here = at == self.at;
            let start = x;
            let to = (x + wide(tab)).min(end);
            let pointed = self.clickable(start..to, y, Hit::Tab(at));
            x += 1;
            if !tab.chip.is_empty() {
                x = c.put(x, y, to, &tab.chip, CHIP_FG, cell_flags::BOLD) + 1;
            }
            let (ink, flags) = if here {
                (FG, cell_flags::BOLD)
            } else {
                (SOFT, 0)
            };
            x = c.put(x, y, to, &tab.name, ink, flags);
            for (text, ink) in [
                (&tab.branch, DIM),
                (&tab.count, if here { FG } else { SOFT }),
            ] {
                if !text.is_empty() {
                    x = c.put(x + 1, y, to, text, ink, 0);
                }
            }
            if here || pointed {
                c.band(start..to, y, if here { FOCUS_BG } else { HOVER_BG });
            }
            if !tab.chip.is_empty() {
                c.band(
                    start + 1..(start + 1 + width(&tab.chip)).min(to),
                    y,
                    CHIP_BG,
                );
            }
            x = to + 1;
        }
    }

    /// Whose changes these are, where the repository stands, and how much
    /// has changed.
    fn draw_head(&mut self, c: &mut Canvas, y: u16, now: Instant) {
        let right = c.cols().saturating_sub(2);
        let mut stop = right;
        if let Some(changed) = &self.changed {
            let files = changed.files();
            if files > 0 {
                if let Some((plus, minus)) = changed.lines() {
                    if changed.counted == Some(true) {
                        stop = c.put_right(stop, y, " and more", DIM, 0);
                    }
                    if minus > 0 {
                        stop = c
                            .put_right(stop, y, &format!("−{}", thousands(minus)), GONE, 0)
                            .saturating_sub(1);
                    }
                    if plus > 0 {
                        stop = c
                            .put_right(stop, y, &format!("+{}", thousands(plus)), ADDED, 0)
                            .saturating_sub(2);
                    }
                }
                let least = if changed.status.at_least { "over " } else { "" };
                let words = match files {
                    1 => "1 file".to_owned(),
                    n => format!("{least}{} files", thousands(n)),
                };
                stop = c.put_right(stop, y, &words, FG, 0).saturating_sub(2);
            }
        }
        let tab = self.tabs.get(self.at).cloned().unwrap_or_default();
        let name = cut(&shown(&tab.name), stop.saturating_sub(2) / 2);
        let mut x = c.put(2, y, stop, &name, FG, cell_flags::BOLD) + 2;
        if let Some(machine) = &tab.machine {
            x = c.chip(
                x,
                y,
                stop,
                &format!(" {} ", cut(&shown(machine), 20)),
                (CHIP_FG, CHIP_BG),
            ) + 2;
        }
        let mut more: Vec<(String, Rgb, u8)> = Vec::new();
        if let Some(changed) = &self.changed {
            let head = &changed.status.head;
            let arrows = arrows(head);
            let after = width(&head.doing) + width(&arrows) + 4;
            let room = stop.saturating_sub(x + after).max(8);
            more.push((cut(&branch(head), room), SOFT, 0));
            if head.at.is_empty() {
                more.push(("no commit yet".to_owned(), DIM, cell_flags::ITALIC));
            }
            more.push((arrows, DIM, 0));
            more.push((head.doing.clone(), AMBER, 0));
        }
        match &self.trouble {
            Some(Trouble::Why(Why::NotRepository(_))) => {
                more.push(("not a git repository".to_owned(), DIM, cell_flags::ITALIC));
            }
            Some(Trouble::Why(Why::NoGit)) => {
                more.push((format!("no git on {}: files only", self.place()), AMBER, 0));
            }
            _ => {}
        }
        if let (Some(missed), Some(read)) = (&self.missed, self.read) {
            let age = ago(now.saturating_duration_since(read).as_secs());
            more.push((format!("{missed}: as it was {age}"), AMBER, 0));
        }
        for (text, ink, flags) in more.into_iter().filter(|(text, ..)| !text.is_empty()) {
            x = c.put(x, y, stop, &text, ink, flags) + 2;
        }
    }

    fn draw_modes(&mut self, c: &mut Canvas, y: u16) {
        let count = match self.changed.as_ref().map_or(0, Changed::files) {
            0 => " Changes ".to_owned(),
            n => format!(" Changes {} ", thousands(n)),
        };
        // Nothing can be said to have changed.
        let off = self.changed.is_none() && self.inside.is_empty() && !self.reading;
        let mut x = 2;
        for (mode, text) in [
            (Mode::Changes, count.as_str()),
            (Mode::Files, " All files "),
        ] {
            let here = mode == self.mode;
            let to = (x + width(text)).min(c.cols());
            let pointed = self.clickable(x..to, y, Hit::Mode(mode));
            let (ink, flags) = match (here, off && mode == Mode::Changes) {
                (true, _) => (FG, cell_flags::BOLD),
                (_, true) => (FAINT, 0),
                _ => (DIM, 0),
            };
            c.put(x, y, to, text, ink, flags);
            if here || pointed {
                c.band(x..to, y, if here { FOCUS_BG } else { HOVER_BG });
            }
            x = to + 1;
        }
    }

    fn draw_field(&mut self, c: &mut Canvas, (across, y): &(Range<u16>, u16)) -> Option<Cursor> {
        if across.len() < 8 {
            return None;
        }
        c.band(across.clone(), *y, FIELD_BG);
        c.put(
            across.start + 1,
            *y,
            across.end,
            "❯",
            ACCENT,
            cell_flags::BOLD,
        );
        let (from, end) = (across.start + 3, across.end - 1);
        let mut at = from;
        if self.filter.is_empty() {
            c.put(from + 1, *y, end, "filter", FAINT, 0);
        } else {
            let mut room = end - from - 1;
            let count = match (self.mode, self.matches) {
                (Mode::Files, n) if n > 0 => {
                    let more = if self.tree.more_names() { "+" } else { "" };
                    format!("{}{more}", thousands(n as u64))
                }
                _ => String::new(),
            };
            if room > width(&count) + 8 {
                c.put_right(end, *y, &count, DIM, 0);
                room -= width(&count) + 1;
            }
            at = c.put(from, *y, end, &cut_front(&shown(&self.filter), room), FG, 0);
        }
        Some(Cursor {
            x: at,
            y: *y,
            shape: CursorShape::Bar,
            color: ACCENT,
            text: None,
        })
    }

    fn draw_list(&mut self, c: &mut Canvas, (across, down): &(Range<u16>, Range<u16>)) {
        let (all, room) = (self.listed(), down.len());
        if across.len() < 6 || room == 0 {
            return;
        }
        self.list_top = self.list_top.min(all.saturating_sub(room.min(all)));
        let below = all.saturating_sub(self.list_top + room) > 0;
        let shown_rows = if below { room - 1 } else { room };
        let chosen = self.chosen_row();
        // The counts have a column each, as wide as the widest.
        let wide = match &self.changed {
            Some(changed) if self.mode == Mode::Changes => {
                (width(&thousands(changed.most(&self.rows_now))) + 2).max(4)
            }
            _ => 4,
        };
        for (at, y) in (self.list_top..all).take(shown_rows).zip(down.clone()) {
            let is_chosen = chosen == Some(at);
            if self.row_of(at).is_some() || (self.of_repositories() && at > 0) {
                let pointed = self.clickable(across.clone(), y, Hit::Row(at));
                if is_chosen || pointed {
                    c.band(
                        across.clone(),
                        y,
                        if is_chosen { FOCUS_BG } else { HOVER_BG },
                    );
                }
            }
            match self.mode {
                Mode::Changes if self.of_repositories() => self.draw_repository(c, across, y, at),
                Mode::Changes => self.draw_change(c, across, y, at, is_chosen, wide),
                Mode::Files => self.draw_leaf(c, across, y, at, is_chosen),
            }
        }
        if below {
            let hidden = (self.list_top + shown_rows..all)
                .filter(|&at| self.row_of(at).is_some())
                .count();
            let words = format!("↓ {} more", thousands(hidden as u64));
            let y = down.end - 1;
            let x = c.put(
                across.start + 2,
                y,
                across.end,
                &words,
                DIM,
                cell_flags::ITALIC,
            );
            if self.filter.is_empty() {
                c.put(
                    x,
                    y,
                    across.end,
                    " — type to filter",
                    DIM,
                    cell_flags::ITALIC,
                );
            }
        }
        if all == 0 && !self.filter.trim().is_empty() {
            c.put(
                across.start + 2,
                down.start,
                across.end,
                "nothing changed has that in its name",
                DIM,
                cell_flags::ITALIC,
            );
        }
        if all == 0 && self.reading && self.changed.is_none() {
            c.put(
                across.start + 2,
                down.start,
                across.end,
                "reading…",
                DIM,
                cell_flags::ITALIC,
            );
        }
    }

    fn draw_change(
        &self,
        c: &mut Canvas,
        across: &Range<u16>,
        y: u16,
        at: usize,
        chosen: bool,
        wide: u16,
    ) {
        let (x0, end) = (across.start, across.end);
        let Some(changed) = &self.changed else { return };
        match &self.rows_now[at] {
            Row::Gap => {}
            Row::Group(title, count) => {
                let ink = if *title == "Conflicts" { WARN } else { SOFT };
                let x = c.put(x0 + 1, y, end, title, ink, 0);
                c.put(x + 1, y, end, &thousands(*count), DIM, 0);
            }
            Row::Folder {
                key,
                files,
                lines,
                open,
            } => {
                c.put(x0 + 2, y, end, if *open { "▾" } else { "▸" }, DIM, 0);
                let stop = put_counts(c, end - 1, y, *lines, wide);
                let count = format!(" {}", thousands(u64::from(*files)));
                let room = stop.saturating_sub(x0 + 5 + width(&count));
                let dir = shown(&key.1.text());
                let ink = if chosen { FG } else { SOFT };
                let x = c.put(x0 + 4, y, stop, &cut_front(&dir, room), ink, 0);
                c.put(x, y, stop, &count, DIM, 0);
            }
            Row::File { at, under } => {
                let change = &changed.status.files[*at];
                let x0 = x0 + if *under { 2 } else { 0 };
                let letter = change.letter.to_string();
                c.put(
                    x0 + 2,
                    y,
                    end,
                    &letter,
                    letter_ink(change.letter),
                    cell_flags::BOLD,
                );
                let count = changed.count(change);
                let note = self.note_of(change, count.is_some_and(|count| count.binary));
                let stop = if note.is_empty() {
                    let lines = count.map_or((0, 0), |n| (u64::from(n.plus), u64::from(n.minus)));
                    put_counts(c, end - 1, y, lines, wide)
                } else {
                    c.put_right(end - 1, y, &note, DIM, 0).saturating_sub(1)
                };
                let (ink, flags) = match change.letter {
                    'D' => (DIM, cell_flags::STRIKE),
                    _ if chosen => (FG, 0),
                    _ => (SOFT, 0),
                };
                let (mut name, dir) = list::parts(&change.path);
                if change.folder {
                    name.push('/');
                }
                let x = c.put(
                    x0 + 4,
                    y,
                    stop,
                    &cut(&name, stop.saturating_sub(x0 + 5)),
                    ink,
                    flags,
                );
                if stop > x + 5 {
                    c.put(x + 1, y, stop, &cut(&dir, stop - x - 2), DIM, 0);
                }
            }
        }
    }

    /// What is said of a change in the place of its counts.
    fn note_of(&self, change: &wire::Change, binary: bool) -> String {
        let link = change.modes.1 == porcelain::LINK;
        if change.lfs {
            "git-lfs".to_owned()
        } else if change.sub.is_some() {
            "submodule".to_owned()
        } else if change.folder {
            "folder".to_owned()
        } else if link {
            "link".to_owned()
        } else if binary && self.is_film(&change.path) {
            "video".to_owned()
        } else if binary && self.is_picture(&change.path) {
            "picture".to_owned()
        } else if binary {
            "binary".to_owned()
        } else {
            String::new()
        }
    }

    /// A repository that is in the folder looked at.
    fn draw_repository(&self, c: &mut Canvas, across: &Range<u16>, y: u16, at: usize) {
        let (x0, end) = (across.start, across.end);
        let Some(at) = at.checked_sub(1) else {
            let x = c.put(x0 + 1, y, end, "Repositories in it", SOFT, 0);
            c.put(x + 1, y, end, &self.inside.len().to_string(), DIM, 0);
            return;
        };
        let Some(tab) = self.inside.get(at) else {
            return;
        };
        c.put(x0 + 2, y, end, "▸", DIM, 0);
        let mut stop = end - 1;
        if let Some(files) = tab.files {
            let words = if files == 0 {
                "nothing changed".to_owned()
            } else {
                format!("{} changed", thousands(files))
            };
            stop = c.put_right(stop, y, &words, DIM, 0).saturating_sub(1);
        }
        let x = c.put(x0 + 4, y, stop, &shown(&tab.name), FG, 0);
        c.put(
            x + 1,
            y,
            stop,
            &cut(&tab.branch, stop.saturating_sub(x + 2)),
            DIM,
            0,
        );
    }

    fn draw_leaf(&self, c: &mut Canvas, across: &Range<u16>, y: u16, at: usize, chosen: bool) {
        let (x0, end) = (across.start, across.end);
        // (However deep, there is room for the name.)
        let inset = |depth: u16| (depth * 2).min((end - x0) / 2);
        match &self.leaves[at] {
            Leaf::Note(depth, text) => {
                c.put(
                    x0 + 3 + inset(*depth),
                    y,
                    end,
                    text,
                    DIM,
                    cell_flags::ITALIC,
                );
            }
            Leaf::Node {
                path,
                depth,
                node,
                ignored,
                letter,
                inside,
                open,
            } => {
                let x = x0 + 1 + inset(*depth);
                let folder = *node == Node::Folder;
                let quiet = if *ignored { FAINT } else { DIM };
                if folder {
                    c.put(x, y, end, if *open { "▾" } else { "▸" }, quiet, 0);
                }
                let (ink, flags) = match letter {
                    Some('D') => (DIM, cell_flags::STRIKE),
                    Some(letter) => (letter_ink(*letter), 0),
                    None if *ignored => (FAINT, 0),
                    None if chosen => (FG, 0),
                    None => (SOFT, 0),
                };
                let mut stop = end - 4;
                if let Some(letter) = letter {
                    c.put(
                        end - 3,
                        y,
                        end,
                        &letter.to_string(),
                        letter_ink(*letter),
                        cell_flags::BOLD,
                    );
                } else if *inside {
                    c.put(end - 3, y, end, "•", AMBER, 0);
                } else if *ignored && folder && *depth == 0 {
                    stop = c
                        .put_right(end - 2, y, "ignored", FAINT, cell_flags::ITALIC)
                        .saturating_sub(1);
                } else if *node == Node::Link {
                    stop = c
                        .put_right(end - 2, y, "link", FAINT, cell_flags::ITALIC)
                        .saturating_sub(1);
                }
                let (name, dir) = list::parts(path);
                let to = c.put(
                    x + 2,
                    y,
                    stop,
                    &cut(&name, stop.saturating_sub(x + 2)),
                    ink,
                    flags,
                );
                if !self.filter.trim().is_empty() && stop > to + 5 {
                    c.put(to + 1, y, stop, &cut_front(&dir, stop - to - 2), DIM, 0);
                }
            }
        }
    }

    // ---- the page's picture ------------------------------------------------------

    fn draw_page(&mut self, c: &mut Canvas, places: &Places, now: Instant) {
        let (across, down) = places.page.clone();
        self.lines.clear();
        if across.len() < 6 || down.is_empty() {
            return;
        }
        for y in down.clone() {
            c.band(across.clone(), y, PAGE_BG);
        }
        if self.nothing_left() {
            middle(c, &across, &down, &[("no file to show", DIM, 0)]);
            return;
        }
        let Some((title, lines)) = self.instead() else {
            let waited = self.wanted.as_ref().is_some_and(|awaited| {
                let same = (self.shown.as_ref()).is_some_and(|(of, _)| *of == awaited.page);
                !same && now.saturating_duration_since(awaited.since) >= SAY_WAITING
            });
            let nothing = self.shown.is_none();
            if waited || nothing {
                if let Some(awaited) = &self.wanted {
                    let of = awaited.page.of.clone();
                    self.draw_name(c, places.name, &across, &of, None, now);
                }
                let reading = self.wanted.is_some() || self.reading;
                let words = if reading {
                    "reading…"
                } else {
                    "choose a file"
                };
                if waited || !reading {
                    middle(c, &across, &down, &[(words, DIM, 0)]);
                }
                return;
            }
            self.draw_shown(c, places, now);
            return;
        };
        for y in places.name..down.start {
            c.band(across.clone(), y, PAGE_BG);
        }
        let mut said = vec![(title.as_str(), FG, cell_flags::BOLD)];
        said.extend(lines.iter().map(|line| (line.as_str(), DIM, 0)));
        middle(c, &(across), &(places.name..down.end), &said);
    }

    /// What is said in the place of a page, if there is no list to choose
    /// from: a title and some lines.
    fn instead(&self) -> Option<(String, Vec<String>)> {
        if self.mode == Mode::Files {
            return match &self.trouble {
                Some(Trouble::OldAgent | Trouble::Lost(_)) => Some(self.troubled()?),
                _ => None,
            };
        }
        if self.trouble.is_some() {
            return self.troubled();
        }
        let changed = self.changed.as_ref()?;
        if !changed.status.files.is_empty() {
            return None;
        }
        let mut lines = vec!["every file is as it was last committed".to_owned()];
        if changed.status.head.at.is_empty() {
            lines = vec!["there is no file in it, and no commit yet".to_owned()];
        }
        if changed.status.no_new {
            lines.push("(new files in a home folder are not looked for)".to_owned());
        }
        if let Some((id, subject, when)) = &changed.status.last {
            let head = &changed.status.head;
            let mut about = format!("{id} · {}", ago(changed.status.now.saturating_sub(*when)));
            if head.upstream && head.ahead > 0 {
                about.push_str(" · not pushed");
            }
            lines.extend([String::new(), cut(subject, 72), about]);
        }
        Some(("Nothing to commit".to_owned(), lines))
    }

    fn troubled(&self) -> Option<(String, Vec<String>)> {
        let place = self.place();
        let said = |title: String, lines: &[&str]| {
            Some((title, lines.iter().map(|line| (*line).to_owned()).collect()))
        };
        let others = "All files can still be looked at: tab";
        match self.trouble.as_ref()? {
            Trouble::OldAgent | Trouble::Why(Why::Unknown) => said(
                format!("The helper on {place} is older"),
                &["update it in machines ⌘M"],
            ),
            Trouble::Lost(why) => said(
                format!("No connection to {place}"),
                &[why, "⌘R tries again"],
            ),
            Trouble::Why(why) => match why {
                Why::NoGit => said(
                    format!("There is no git on {place}"),
                    &[
                        "what has changed cannot be told without it",
                        "",
                        "Apple's command line tools have one: in a terminal,",
                        "xcode-select --install",
                        "",
                        others,
                    ],
                ),
                Why::OldGit(which) => said(
                    format!("git on {place} is too old"),
                    &[
                        &format!("it is {which}, and this needs 2.31 or later"),
                        "",
                        others,
                    ],
                ),
                Why::NotRepository(inside) if inside.is_empty() => said(
                    "Not a git repository".to_owned(),
                    &["nothing in it can be said to have changed", "", others],
                ),
                Why::NotRepository(_) => said(
                    "Not a git repository itself".to_owned(),
                    &["choose one of those in it"],
                ),
                Why::Distrusted => said(
                    "git does not trust this folder".to_owned(),
                    &[
                        "it belongs to somebody else, whose settings could run programs as you",
                        "",
                        "if you know whose it is, tell git in a terminal:",
                        "git config --global --add safe.directory FOLDER",
                        "",
                        others,
                    ],
                ),
                Why::Elsewhere => said(
                    "The files of this repository are somewhere else".to_owned(),
                    &[
                        "its settings say so, and other folders are not looked through for it",
                        "",
                        others,
                    ],
                ),
                Why::Missing => said("The folder is not there any more".to_owned(), &[]),
                Why::TooSlow => said(
                    "It took too long to read".to_owned(),
                    &["⌘R tries again", "", others],
                ),
                Why::TooMuch => said(
                    "git took too much memory over it".to_owned(),
                    &[
                        "something in this repository has it read far more than there is to see",
                        &format!("it was ended when it had {} GB", git::MEMORY_MOST >> 30),
                        "",
                        others,
                    ],
                ),
                Why::Failed(words) => said(
                    "git could not read it".to_owned(),
                    &[&shown(words), "", others],
                ),
                Why::Unknown | Why::NotPicture => None,
            },
        }
    }

    /// The line that says which file it is, and what there is to say of it.
    fn draw_name(
        &self,
        c: &mut Canvas,
        y: u16,
        across: &Range<u16>,
        of: &Of,
        about: Option<&str>,
        now: Instant,
    ) {
        c.band(across.clone(), y, NAME_BG);
        let mut stop = across.end - 2;
        let path = of.path();
        let change = match of {
            Of::Change((side, path)) => self.change(*side, path),
            Of::Leaf(path) => {
                let files = self
                    .changed
                    .iter()
                    .flat_map(|changed| &changed.status.files);
                files.into_iter().find(|c| c.path.is(path))
            }
        };
        let letter = change.map(|change| change.letter);
        // The page's own count, which is there before the others are.
        let lines = match (of, self.page()) {
            (Of::Change(_), Some(page)) if about.is_some() => {
                (u64::from(page.plus), u64::from(page.minus))
            }
            (Of::Leaf(path), _) => (self.changed.iter())
                .flat_map(|changed| changed.status.files.iter().map(move |c| (changed, c)))
                .filter(|(_, c)| c.path.is(path))
                .filter_map(|(changed, c)| changed.count(c))
                .fold((0, 0), |(p, m), n| {
                    (p + u64::from(n.plus), m + u64::from(n.minus))
                }),
            _ => (0, 0),
        };
        if lines.1 > 0 {
            stop = c
                .put_right(stop, y, &format!("−{}", thousands(lines.1)), GONE, 0)
                .saturating_sub(1);
        }
        if lines.0 > 0 {
            stop = c
                .put_right(stop, y, &format!("+{}", thousands(lines.0)), ADDED, 0)
                .saturating_sub(2);
        }
        let mut x = across.start + 2;
        if let Some(letter) = letter {
            x = c.put(
                x,
                y,
                stop,
                &letter.to_string(),
                letter_ink(letter),
                cell_flags::BOLD,
            ) + 2;
        }
        // The folder set back, the name not; and where it was before.
        let room = stop.saturating_sub(x);
        let was = change
            .and_then(|change| change.was.as_ref())
            .filter(|_| matches!(of, Of::Change(_)));
        if let Some(was) = was {
            let text = cut_front(&shown(&was.text()), (room / 2).saturating_sub(3));
            x = c.put(x, y, stop, &text, DIM, 0);
            x = c.put(x, y, stop, " → ", DIM, 0);
        }
        let (name, dir) = list::parts(path);
        let name = cut(&name, stop.saturating_sub(x));
        let left = stop.saturating_sub(x + width(&name) + 1);
        if !dir.is_empty() && left > 2 {
            x = c.put(x, y, stop, &format!("{}/", cut_front(&dir, left)), DIM, 0);
        }
        x = c.put(x, y, stop, &name, FG, cell_flags::BOLD) + 3;
        let mut said: Vec<String> = Vec::new();
        if let (Some(change), Of::Change(_)) = (change, of) {
            said.extend(self.said_of(change, now));
        }
        said.extend(about.filter(|about| !about.is_empty()).map(str::to_owned));
        // What there is room for, the first of it first.
        for (at, text) in said.iter().enumerate() {
            let text = if at > 0 {
                format!(" · {text}")
            } else {
                text.clone()
            };
            if x + width(&text) > stop {
                break;
            }
            x = c.put(x, y, stop, &text, DIM, 0);
        }
    }

    /// What there is to say of a change, besides the change.
    fn said_of(&self, change: &wire::Change, now: Instant) -> Vec<String> {
        let mut said = Vec::new();
        match change.letter {
            '!' => said.push(match change.clash {
                Some(clash) => format!("in conflict: {}", clash.words()),
                None => "in conflict".to_owned(),
            }),
            'R' => said.push("renamed".to_owned()),
            'C' => said.push("copied".to_owned()),
            'D' => said.push("deleted".to_owned()),
            'T' => said.push(match kinds(change.modes) {
                Some((was, is)) => format!("{was} became {is}"),
                None => "another kind of file".to_owned(),
            }),
            'U' | 'A' if self.is_film(&change.path) => said.push("new video".to_owned()),
            'U' | 'A' if self.is_picture(&change.path) => said.push("new picture".to_owned()),
            'U' | 'A' if change.modes.1 == porcelain::LINK => said.push("new link".to_owned()),
            'U' | 'A' => said.push("new file".to_owned()),
            _ => {}
        }
        if change.side == Side::Staged {
            said.push("staged".to_owned());
        }
        if is_mode_change(change) {
            let (was, is) = change.modes;
            said.push(format!("mode {:03o} → {:03o}", was & 0o777, is & 0o777));
        }
        if let Some(filter) = &change.filter {
            said.push(format!(
                "compared without its filter ({filter}), which this repository sets"
            ));
        }
        if let (Some(modified), Some(changed), Some(read)) =
            (change.modified, &self.changed, self.read)
            && change.letter != 'D'
            && change.side != Side::Staged
            && change.sub.is_none()
        {
            let age = changed.status.now.saturating_sub(modified)
                + now.saturating_duration_since(read).as_secs();
            said.push(format!("edited {}", ago(age)));
        }
        said
    }

    fn draw_shown(&mut self, c: &mut Canvas, places: &Places, now: Instant) {
        let (across, down) = places.page.clone();
        // What it is, and what there is to say of it: not its rows, of which
        // there may be very many.
        enum Is {
            Picture((u32, u32), u64),
            Film((u32, u32), u64, u64),
            Not(String),
            Page(About),
        }
        let Some((wanted, content)) = &self.shown else {
            return;
        };
        let is = match content {
            Content::Picture(across, size) => Is::Picture(*across, *size),
            Content::Film(across, size, long) => Is::Film(*across, *size, *long),
            Content::Not(why) => Is::Not(why.clone()),
            Content::Page(_, about) => Is::Page(about.clone()),
        };
        let of = wanted.of.clone();
        let change = match &of {
            Of::Change((side, path)) => self.change(*side, path).cloned(),
            Of::Leaf(_) => None,
        };
        let bytes = |n: u64| pictures::bytes_words(n);
        match is {
            Is::Picture((w, h), size) => {
                let about = if w > 0 {
                    format!("{w} × {h} · {}", bytes(size))
                } else {
                    bytes(size)
                };
                self.draw_name(c, places.name, &across, &of, Some(&about), now);
            }
            // (No picture of it stands here: what is known of it does.)
            Is::Film((w, h), size, long) => {
                let about = format!("{w} × {h} · {}", bytes(size));
                self.draw_name(c, places.name, &across, &of, Some(&about), now);
                let long = format!("\u{25b6} {}", pictures::film::length_words(long));
                middle(c, &across, &down, &[(&long, FG, cell_flags::BOLD)]);
            }
            Is::Not(why) => {
                self.draw_name(c, places.name, &across, &of, Some(""), now);
                middle(
                    c,
                    &across,
                    &down,
                    &[("It is not shown", FG, cell_flags::BOLD), (&why, DIM, 0)],
                );
            }
            Is::Page(about) => {
                let mut said = Vec::new();
                let page = self
                    .page()
                    .map(|page| (page.whole, page.rows.len(), page.crlf, page.cut));
                let (whole, lines, crlf, cut_off) = page.unwrap_or_default();
                if whole && lines > 0 {
                    let more = if cut_off { "over " } else { "" };
                    said.push(match lines {
                        1 => "1 line".to_owned(),
                        n => format!("{more}{} lines", thousands(n as u64)),
                    });
                }
                if crlf {
                    said.push("CRLF".to_owned());
                }
                if about.lossy {
                    said.push("not UTF-8".to_owned());
                }
                self.draw_name(c, places.name, &across, &of, Some(&said.join(" · ")), now);
                let sizes = match about.sizes {
                    (Some(was), Some(is)) => format!("{} → {}", bytes(was), bytes(is)),
                    (Some(n), None) | (None, Some(n)) => bytes(n),
                    (None, None) => String::new(),
                };
                let title = |text: &'static str| (text, FG, cell_flags::BOLD);
                if let Some(to) = &about.link {
                    middle(
                        c,
                        &across,
                        &down,
                        &[title("A link"), (&format!("to {to}"), DIM, 0)],
                    );
                } else if let Some(kept) = about.lfs {
                    let how = match kept {
                        Kept::Same => match &change {
                            Some(change) if change.was.is_some() && !is_mode_change(change) => {
                                "nothing in it changed but its name"
                            }
                            Some(change) if is_mode_change(change) => {
                                "nothing in it changed but its mode"
                            }
                            _ => "nothing in it has changed since",
                        },
                        Kept::Changed => "",
                        Kept::Unkept => "it was committed without it, and to git that is a change",
                    };
                    let mut lines = vec![title("Kept with git-lfs"), (&sizes, DIM, 0)];
                    lines.extend((!how.is_empty()).then_some((how, DIM, 0)));
                    middle(c, &across, &down, &lines);
                } else if about.binary {
                    middle(c, &across, &down, &[title("Not text"), (&sizes, DIM, 0)]);
                } else if let Some(long) = about.long {
                    let words = format!("over {}", bytes(long));
                    let y = middle(
                        c,
                        &across,
                        &down,
                        &[
                            title("Very long"),
                            (&words, DIM, 0),
                            ("", DIM, 0),
                            (" ⏎ show it anyway ", FG, 0),
                        ],
                    );
                    self.clickable(across.clone(), y, Hit::Anyway);
                } else if lines == 0 {
                    let words = match &change {
                        _ if about.gone => "there is no such file now",
                        _ if about.folder => "there is a folder in its place now",
                        Some(change) if change.folder => {
                            "a folder of new files, or another repository"
                        }
                        Some(change) if change.sub.is_some() => "",
                        Some(change) if is_mode_change(change) => {
                            "nothing in it changed but its mode"
                        }
                        Some(change) if change.was.is_some() => {
                            "nothing in it changed but its name"
                        }
                        Some(change) if change.side == Side::Unstaged => {
                            "nothing in it has changed since"
                        }
                        _ => "an empty file",
                    };
                    middle(c, &across, &down, &[(words, DIM, 0)]);
                } else {
                    self.draw_text(c, &across, &down);
                }
            }
        }
    }

    fn draw_text(&mut self, c: &mut Canvas, across: &Range<u16>, down: &Range<u16>) {
        let Some(page) = self.page() else { return };
        let whole = page.whole;
        let last = page
            .rows
            .iter()
            .rev()
            .find_map(|row| row.new.max(row.old))
            .unwrap_or(0);
        let digits = width(&last.to_string()).max(4);
        let (x0, x1) = (across.start, across.end - 1);
        // Both numbers where there is room for them; where there is not, the
        // line's number now, or what it was for one that is gone.
        let both = !whole && across.len() >= 78;
        let near = x0 + 2 + digits;
        let sign = if both { near + digits + 2 } else { near + 1 };
        let code = if whole { near + 2 } else { sign + 2 };
        let room = usize::from(x1.saturating_sub(code + 1)).max(4);
        self.flow(room);
        self.top = self.top.min(self.furthest());
        let Some((_, Content::Page(page, _))) = &self.shown else {
            return;
        };
        let flow = &self.flow;
        let mut hits = Vec::new();
        let mut lines: Vec<Line> = Vec::new();
        // The item the first row in sight is of, and how far into it.
        let first = flow
            .starts
            .partition_point(|start| *start <= self.top)
            .saturating_sub(1);
        let mut skip = self.top - flow.starts.get(first).copied().unwrap_or(0);
        let mut y = down.start;
        for item in flow.items.iter().skip(first) {
            if y >= down.end {
                break;
            }
            let row = match item {
                Item::Fold(at) => {
                    let fold = &page.folds[*at];
                    let hit = Hit::Fold(*at);
                    let pointed = fold.opens()
                        && self
                            .pointer
                            .is_some_and(|(x, py)| py == y && (x0..x1).contains(&x));
                    if fold.opens() {
                        hits.push((x0..x1, y..y + 1, hit));
                    }
                    c.band(across.clone(), y, if pointed { HOVER_BG } else { FOLD_BG });
                    c.put(
                        code,
                        y,
                        x1,
                        &lines_words(fold.lines),
                        if pointed { SOFT } else { DIM },
                        0,
                    );
                    lines.push(None);
                    y += 1;
                    continue;
                }
                Item::Row(row) => *row,
            };
            let line = &page.rows[row];
            let kind = match (line.old, line.new) {
                _ if whole => ' ',
                (Some(_), None) => '-',
                (None, Some(_)) => '+',
                _ => ' ',
            };
            let (face, strong, number) = match kind {
                '+' => (Some(ADDED_BG), ADDED_WORD, ADDED_NEAR),
                '-' => (Some(GONE_BG), GONE_WORD, GONE_NEAR),
                _ => (None, PAGE_BG, FAINT),
            };
            let picked = self.picked.and_then(|(from, to)| {
                (from.row..=to.row).contains(&row).then(|| {
                    let start = if row == from.row { from.from } else { 0 };
                    let end = if row == to.row { to.to } else { usize::MAX };
                    start..end
                })
            });
            let glyphs = page::glyphs(&line.text);
            let wrapped = page::wrap(&glyphs, room);
            let after = page::after(line, page.crlf);
            let after_fits = page::fits_after(&glyphs, &wrapped, &after, room);
            let pieces = wrapped.rows.len() + usize::from(!after_fits);
            for piece in skip as usize..pieces {
                if y >= down.end {
                    break;
                }
                if let Some(face) = face {
                    c.band(x0 + 1..across.end, y, face);
                }
                if piece == 0 {
                    let text = |n: Option<u32>| n.map(|n| n.to_string()).unwrap_or_default();
                    if both {
                        c.put_right(near, y, &text(line.old), number, 0);
                        c.put_right(near + digits + 1, y, &text(line.new), number, 0);
                    } else {
                        c.put_right(near, y, &text(line.new.or(line.old)), number, 0);
                    }
                    match kind {
                        '+' => drop(c.put(sign, y, x1, "+", ADDED, 0)),
                        '-' => drop(c.put(sign, y, x1, "−", GONE, 0)),
                        _ => {}
                    }
                }
                // In the file itself, the margin says what has changed.
                if let Some(changed) = line.margin.filter(|_| whole) {
                    c.put(near + 1, y, x1, "▍", if changed { AMBER } else { ADDED }, 0);
                }
                let inset = if piece == 0 { 0 } else { wrapped.hang as u16 };
                if piece > 0 && piece < wrapped.rows.len() && inset >= 2 {
                    c.put(code + inset - 2, y, x1, "↳", FAINT, 0);
                }
                let mut x = code + inset;
                let mut seen = Vec::new();
                for (place, glyph) in
                    glyphs[wrapped.rows.get(piece).cloned().unwrap_or(0..0)].iter()
                {
                    let ink = (line.ink.iter())
                        .find(|(at, _)| at.contains(&place.start))
                        .map_or(TEXT, |(_, ink)| ink_colour(*ink));
                    let to = c.glyph(x, y, across.end - 1, glyph, ink);
                    let is_picked = picked.as_ref().is_some_and(|at| at.contains(&place.start));
                    if is_picked {
                        c.band(x..to, y, PICKED_BG);
                    } else if !whole && line.marks.iter().any(|mark| mark.contains(&place.start)) {
                        c.band(x..to, y, strong);
                    }
                    seen.push((x, to - x, place.clone()));
                    x = to;
                }
                // (A line that is picked to its end is seen to be, though
                // there be nothing on it.)
                if piece + 1 == wrapped.rows.len()
                    && picked
                        .as_ref()
                        .is_some_and(|at| at.end > line.text.len() && at.start <= line.text.len())
                {
                    c.band(x..(x + 1).min(x1), y, PICKED_BG);
                }
                if piece + 1 == pieces {
                    let at = if after_fits {
                        x
                    } else {
                        code + wrapped.hang as u16
                    };
                    c.put(at, y, x1, &after, DIM, cell_flags::ITALIC);
                }
                lines.push(Some((row, seen)));
                y += 1;
            }
            skip = 0;
        }
        if page.cut && y < down.end {
            let words = "… the rest of it is too long to be shown";
            c.put(code, y, x1, words, DIM, cell_flags::ITALIC);
        }
        // How far down the page this is.
        let all = flow.starts.last().copied().unwrap_or(0);
        if all > self.page_rows() {
            let (from, long) = self.bar();
            hits.push((across.end - 1..across.end, down.clone(), Hit::Bar));
            for y in from..from + long {
                c.put(across.end - 1, down.start + y, across.end, "▐", THUMB, 0);
            }
        }
        self.lines = lines;
        self.hits.extend(hits);
    }

    /// The mark beside the page: how far down it begins, and how long it is.
    pub(super) fn bar(&self) -> (u16, u16) {
        let room = self.page_rows();
        let all = self.flow.starts.last().copied().unwrap_or(0).max(1);
        let long = (u64::from(room) * u64::from(room) / u64::from(all))
            .clamp(2.min(u64::from(room)), u64::from(room)) as u32;
        let at = u64::from(room - long) * u64::from(self.top) / u64::from(self.furthest().max(1));
        (at as u16, long as u16)
    }

    // ---- the keys' line --------------------------------------------------------

    fn draw_keys(&mut self, c: &mut Canvas, y: u16, now: Instant) {
        let mut end = c.cols().saturating_sub(2);
        let read = match self.read {
            _ if self.reading => "reading…".to_owned(),
            Some(read) => format!(
                "read {}",
                ago(now.saturating_duration_since(read).as_secs())
            ),
            None => String::new(),
        };
        let forms = self.keys();
        // (Said where there is room for it beside the fewest words there are
        // for the keys that matter most.)
        let least = forms.iter().rev().nth(1).map_or(0, |form| width(form));
        if width(&read) + least + 4 <= end {
            end = c.put_right(end, y, &read, FAINT, 0).saturating_sub(2);
        }
        if let Some(note) = &self.note {
            c.put(2, y, end, &cut(note, end.saturating_sub(2)), AMBER, 0);
            return;
        }
        let room = end.saturating_sub(2);
        let fit = forms.iter().find(|form| width(form) <= room);
        if let Some(form) = fit.or(forms.last()) {
            c.put(2, y, end, form, DIM, 0);
        }
    }

    /// What the keys do now, in more words and in fewer.
    fn keys(&self) -> Vec<String> {
        let several = self.of_repositories();
        let list = self.listed() > 0 && !several;
        let files = self.mode == Mode::Files;
        let text = self.page().is_some_and(|page| !page.rows.is_empty());
        let folds = self
            .page()
            .is_some_and(|page| page.folds.iter().any(page::Fold::opens));
        let changes = self.page().is_some_and(|page| {
            page.rows
                .iter()
                .any(|row| row.is_change() || row.margin.is_some())
        });
        let long =
            matches!(&self.shown, Some((_, Content::Page(_, about))) if about.long.is_some());
        let picture = matches!(&self.shown, Some((_, Content::Picture(..))));
        let film = (self.shown.as_ref()).is_some_and(|(wanted, content)| {
            !matches!(content, Content::Page(..)) && self.is_film(wanted.of.path())
        });
        let reads = (self.chosen.as_ref())
            .is_some_and(|of| crate::reading::named_as_text(&of.path().text()));
        let anywhere = picture || film || reads;
        let opens = list && (anywhere || !self.remote()) && self.chosen.is_some();
        let other = if files {
            "tab changes"
        } else {
            "tab all files"
        };
        // Each with how early it is given up as room runs out.
        let all: [(bool, u8, &str); 15] = [
            (several, 1, "↑↓ move"),
            (several, 1, "⏎ look at it"),
            (list, 5, "type to filter"),
            (list, 1, if files { "↑↓ move" } else { "↑↓ files" }),
            (list && files, 2, "←→ shut and open"),
            (text && changes, 3, "⌥↑↓ change to change"),
            (text, 6, "⇧↑↓ scroll"),
            (folds, 8, "⌘⏎ unfold"),
            (text, 9, "drag to pick text"),
            (long, 1, "⏎ show anyway"),
            (
                opens && !long,
                7,
                match (picture, film) {
                    (_, true) => "⏎ play",
                    (true, false) => "⏎ full size",
                    (false, _) if reads => "⏎ laid out",
                    (false, _) => "⏎ open",
                },
            ),
            (self.tabs.len() > 1, 4, "⌥←→ projects"),
            (true, 9, "⌘R read again"),
            (true, 0, other),
            (true, 0, "esc close"),
        ];
        (0..=9u8)
            .rev()
            .map(|most| {
                let kept = all.iter().filter(|(is, rank, _)| *is && *rank <= most);
                kept.map(|(_, _, words)| *words)
                    .collect::<Vec<_>>()
                    .join(" · ")
            })
            .chain(std::iter::once("esc close".to_owned()))
            .collect()
    }
}

/// What a file was and what it is, where that is not the same kind of thing.
fn kinds((was, is): (u32, u32)) -> Option<(&'static str, &'static str)> {
    let kind = |mode: u32| match mode & porcelain::KIND {
        0 => None,
        porcelain::LINK => Some("a link"),
        porcelain::SUBMODULE => Some("a submodule"),
        _ => Some("a file"),
    };
    kind(was).zip(kind(is)).filter(|(was, is)| was != is)
}

/// Whether the mode of a file has changed: of one that was a file, and is.
fn is_mode_change(change: &wire::Change) -> bool {
    let (was, is) = change.modes;
    was != 0 && is != 0 && was != is && change.sub.is_none() && kinds(change.modes).is_none()
}

fn arrows(head: &Head) -> String {
    let arrow = |sign: &str, n: u32| {
        if n > 0 {
            format!("{sign}{n}")
        } else {
            String::new()
        }
    };
    let (ahead, behind) = (arrow("↑", head.ahead), arrow("↓", head.behind));
    if ahead.is_empty() || behind.is_empty() {
        ahead + &behind
    } else {
        format!("{ahead} {behind}")
    }
}

fn letter_ink(letter: char) -> Rgb {
    match letter {
        'M' | 'T' => AMBER,
        'A' => ACCENT,
        'D' | '!' => WARN,
        'R' | 'C' => VIOLET,
        'U' => TEAL,
        _ => DIM,
    }
}

fn ink_colour(ink: Ink) -> Rgb {
    match ink {
        Ink::Comment => DIM,
        Ink::Quoted => QUOTED,
        Ink::Number => NUMBER,
        Ink::Word => WORD,
    }
}

/// The counts at the end of a row, each in a column `wide` across. Returns
/// where what is before them has to end.
fn put_counts(c: &mut Canvas, end: u16, y: u16, (plus, minus): (u64, u64), wide: u16) -> u16 {
    if minus > 0 {
        c.put_right(end, y, &format!("−{}", thousands(minus)), GONE, 0);
    }
    if plus > 0 {
        c.put_right(
            end.saturating_sub(wide),
            y,
            &format!("+{}", thousands(plus)),
            ADDED,
            0,
        );
    }
    end.saturating_sub(2 * wide - 1)
}

/// Some lines in the middle of a place. Returns the row the last is on.
fn middle(
    c: &mut Canvas,
    across: &Range<u16>,
    down: &Range<u16>,
    lines: &[(&str, Rgb, u8)],
) -> u16 {
    let high = lines.len() as u16;
    let room = (across.len() as u16).saturating_sub(2);
    let first = down.start + (down.len() as u16).saturating_sub(high) / 2;
    let mut last = first;
    for ((text, ink, flags), y) in lines.iter().zip(first..down.end) {
        let text = cut(text, room);
        let x = across.start + 1 + room.saturating_sub(width(&text)) / 2;
        c.put(x, y, across.end, &text, *ink, *flags);
        last = y;
    }
    last
}
