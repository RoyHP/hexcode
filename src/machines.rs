//! The machines view: every saved machine, whether it can be reached, which
//! agent it has, and a button to bring that agent up to date.
//!
//! Like the other panels, this is plain state laid out as terminal cells;
//! the workspace draws it and does the asking.

use crate::{
    remote::{Machine, Probe},
    session::{
        Cell, CellText, Frame, Key, KeyAction, KeyInput, Mods, UnderlineStyle, cell_flags,
        char_cells, text_cells,
    },
};

pub const COLS: u16 = 92;

const BG: [u8; 3] = [0x1b, 0x1e, 0x25];
const FG: [u8; 3] = [0xe6, 0xe8, 0xec];
const SOFT: [u8; 3] = [0xb4, 0xb9, 0xc4];
const DIM: [u8; 3] = [0x7f, 0x87, 0x96];
const GOOD: [u8; 3] = [0x4c, 0xe0, 0x82];
const STALE: [u8; 3] = [0xf0, 0xa8, 0x4a];
const BAD: [u8; 3] = [0xff, 0x7a, 0x5c];
const FOCUS_BG: [u8; 3] = [0x33, 0x3a, 0x48];
const HOVER_BG: [u8; 3] = [0x27, 0x2c, 0x37];
const BUTTON_BG: [u8; 3] = [0x24, 0x28, 0x32];

/// What is known about a machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Checking,
    Unreachable(String),
    Up(Probe),
}

struct Entry {
    machine: Machine,
    state: State,
    /// An install is under way.
    updating: bool,
    /// What went wrong with the last install.
    problem: Option<String>,
    /// Sessions this app has open on the machine.
    open_here: usize,
    /// The number of the question whose answer is awaited. Answers to
    /// earlier questions are out of date and ignored.
    asked: u64,
}

impl Entry {
    /// Whether the machine is up and lacks this app's agent.
    fn needs_update(&self) -> bool {
        matches!(&self.state, State::Up(probe) if !probe.current && probe.supported)
    }

    /// The install button's label, if one applies.
    fn button(&self) -> Option<&'static str> {
        if self.updating {
            return None;
        }
        match &self.state {
            // The agent is this app's own program: no use sending it to a
            // machine of a kind it cannot run on.
            State::Up(probe) if !probe.supported => None,
            State::Up(probe) if probe.current => Some(" reinstall "),
            State::Up(probe) if probe.installed.is_some() => Some(" update agent "),
            State::Up(_) => Some(" install agent "),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Update(usize),
    CheckAll,
    UpdateAll,
    Close,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Close,
    /// Ask these machines how they are.
    Check(Vec<Machine>),
    /// Install this app's agent on these machines.
    Update(Vec<Machine>),
}

struct Hit {
    row: u16,
    cols: std::ops::Range<u16>,
    item: Item,
}

pub struct MachinesPanel {
    entries: Vec<Entry>,
    /// The agent build this app installs.
    version: Option<String>,
    focus: Item,
    hover: Option<Item>,
    hits: Vec<Hit>,
}

/// A build tag as shown: its first eight characters.
fn short(version: &str) -> &str {
    version.get(..8).unwrap_or(version)
}

fn shorten(text: &str, width: usize) -> String {
    if text_cells(text) <= width {
        return text.to_owned();
    }
    let mut kept = String::new();
    let mut used = 1;
    for c in text.chars() {
        used += usize::from(char_cells(c));
        if used > width {
            break;
        }
        kept.push(if c.is_control() { ' ' } else { c });
    }
    kept.push('…');
    kept
}

impl MachinesPanel {
    /// A view of these machines, each paired with how many sessions this
    /// app has open on it. Everything starts as "checking": the caller asks
    /// the machines (see `all`) and reports back with `set_probe`.
    pub fn new(machines: Vec<(Machine, usize)>, version: Option<String>) -> Self {
        Self {
            entries: machines
                .into_iter()
                .map(|(machine, open_here)| Entry {
                    machine,
                    state: State::Checking,
                    updating: false,
                    problem: None,
                    open_here,
                    asked: 0,
                })
                .collect(),
            version,
            focus: Item::CheckAll,
            hover: None,
            hits: Vec::new(),
        }
    }

    pub fn all(&self) -> Vec<Machine> {
        self.entries.iter().map(|e| e.machine.clone()).collect()
    }

    fn entry(&mut self, machine: &Machine) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.machine == *machine)
    }

    /// A question (numbered `asked`) is on its way to a machine.
    pub fn asking(&mut self, machine: &Machine, asked: u64) {
        if let Some(entry) = self.entry(machine) {
            entry.asked = asked;
            entry.state = State::Checking;
        }
    }

    /// An install on a machine is under way (started before this view was
    /// opened, say).
    pub fn installing(&mut self, machine: &Machine) {
        if let Some(entry) = self.entry(machine) {
            entry.updating = true;
        }
    }

    /// A machine answered question `asked`, or could not be reached.
    pub fn set_probe(&mut self, machine: &Machine, asked: u64, result: Result<Probe, String>) {
        if let Some(entry) = self.entry(machine)
            && entry.asked == asked
        {
            entry.state = match result {
                Ok(probe) => State::Up(probe),
                Err(reason) => State::Unreachable(reason),
            };
        }
        self.settle_focus();
    }

    /// An install finished. Returns whether the machine should be asked
    /// again (to show what it has now).
    pub fn set_updated(&mut self, machine: &Machine, result: Result<(), String>) -> bool {
        let Some(entry) = self.entry(machine) else {
            return false;
        };
        entry.updating = false;
        entry.problem = result.err();
        if entry.problem.is_none() {
            entry.state = State::Checking;
        }
        let ask = entry.problem.is_none();
        self.settle_focus();
        ask
    }

    /// Keep the focus on something that is still there.
    fn settle_focus(&mut self) {
        let gone = match self.focus {
            Item::Update(i) => self.entries.get(i).is_none_or(|e| e.button().is_none()),
            Item::UpdateAll => !self.entries.iter().any(Entry::needs_update),
            Item::CheckAll | Item::Close => false,
        };
        if gone {
            self.focus = Item::CheckAll;
        }
    }

    fn check_all(&mut self) -> Action {
        // Machines still being asked are left to answer.
        let ask: Vec<Machine> = self
            .entries
            .iter_mut()
            .filter(|entry| entry.state != State::Checking)
            .map(|entry| {
                entry.problem = None;
                entry.machine.clone()
            })
            .collect();
        self.settle_focus();
        if ask.is_empty() {
            Action::None
        } else {
            Action::Check(ask)
        }
    }

    fn update(&mut self, indices: &[usize]) -> Action {
        let mut machines = Vec::new();
        for &i in indices {
            if let Some(entry) = self.entries.get_mut(i)
                && entry.button().is_some()
            {
                entry.updating = true;
                entry.problem = None;
                machines.push(entry.machine.clone());
            }
        }
        self.settle_focus();
        if machines.is_empty() {
            Action::None
        } else {
            Action::Update(machines)
        }
    }

    fn update_all(&mut self) -> Action {
        let stale: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.needs_update())
            .map(|(i, _)| i)
            .collect();
        self.update(&stale)
    }

    fn activate(&mut self, item: Item) -> Action {
        self.focus = item;
        match item {
            Item::Update(i) => self.update(&[i]),
            Item::CheckAll => self.check_all(),
            Item::UpdateAll => self.update_all(),
            Item::Close => Action::Close,
        }
    }

    /// Move the focus to the next or previous thing that can be pressed.
    fn step(&mut self, forward: bool) {
        self.frame();
        let mut order: Vec<Item> = Vec::new();
        for hit in &self.hits {
            if !order.contains(&hit.item) {
                order.push(hit.item);
            }
        }
        if order.is_empty() {
            return;
        }
        let at = order.iter().position(|i| *i == self.focus).unwrap_or(0);
        let next = if forward {
            at + 1
        } else {
            at + order.len() - 1
        } % order.len();
        self.focus = order[next];
    }

    pub fn key(&mut self, input: &KeyInput) -> Action {
        if input.action == KeyAction::Release {
            return Action::None;
        }
        let plain = !input.mods.intersects(Mods::CTRL | Mods::SUPER | Mods::ALT);
        // A held key moves the focus along, but presses nothing twice.
        let held = input.action == KeyAction::Repeat;
        match input.key {
            Key::Escape => return Action::Close,
            Key::Enter | Key::NumpadEnter | Key::Space | Key::R | Key::U if held => {}
            Key::Enter | Key::NumpadEnter | Key::Space => return self.activate(self.focus),
            Key::ArrowDown | Key::ArrowRight => self.step(true),
            Key::ArrowUp | Key::ArrowLeft => self.step(false),
            Key::Tab => self.step(!input.mods.contains(Mods::SHIFT)),
            Key::R if plain => return self.activate(Item::CheckAll),
            Key::U if plain && self.entries.iter().any(Entry::needs_update) => {
                return self.activate(Item::UpdateAll);
            }
            _ => {}
        }
        Action::None
    }

    fn item_at(&self, col: u16, row: u16) -> Option<Item> {
        self.hits
            .iter()
            .find(|h| h.row == row && h.cols.contains(&col))
            .map(|h| h.item)
    }

    pub fn click(&mut self, col: u16, row: u16) -> Action {
        match self.item_at(col, row) {
            Some(item) => self.activate(item),
            None => Action::None,
        }
    }

    pub fn hover(&mut self, at: Option<(u16, u16)>) -> bool {
        let hover = at.and_then(|(col, row)| self.item_at(col, row));
        let changed = hover != self.hover;
        self.hover = hover;
        changed
    }

    pub fn rows(&self) -> u16 {
        self.build().0.len() as u16
    }

    pub fn frame(&mut self) -> Frame {
        let (rows, hits) = self.build();
        self.hits = hits;
        Frame {
            rows: rows.len() as u16,
            full: true,
            changed: rows
                .into_iter()
                .enumerate()
                .map(|(y, c)| (y as u16, c))
                .collect(),
            bg: BG,
            cursor: None,
            composing: None,
        }
    }

    /// One line per machine, for tests and logs.
    pub fn describe(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|e| {
                let state = match &e.state {
                    State::Checking => "checking".to_owned(),
                    State::Unreachable(reason) => format!("unreachable ({reason})"),
                    State::Up(probe) => format!(
                        "up agent={} current={} sessions={} system={:?}",
                        probe.installed.as_deref().map_or("none", short),
                        probe.current,
                        probe.sessions,
                        probe.system
                    ),
                };
                let extra = match (&e.problem, e.updating) {
                    (_, true) => " installing".to_owned(),
                    (Some(problem), _) => format!(" problem={problem:?}"),
                    _ => String::new(),
                };
                format!("machine {}: {state}{extra}", e.machine.name)
            })
            .collect()
    }

    fn build(&self) -> (Vec<Vec<Cell>>, Vec<Hit>) {
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        let mut hits: Vec<Hit> = Vec::new();
        let right = COLS - 2;

        fn put(row: &mut Vec<Cell>, x: u16, text: &str, fg: [u8; 3], flags: u8) -> u16 {
            let mut at = x;
            for ch in text.chars() {
                let cells = char_cells(ch);
                if at + cells > COLS {
                    break;
                }
                if ch != ' ' {
                    row.push(Cell {
                        x: at,
                        text: CellText::Char(ch),
                        fg,
                        bg: None,
                        flags: if cells == 2 {
                            flags | cell_flags::WIDE
                        } else {
                            flags
                        },
                        underline: UnderlineStyle::None,
                        underline_color: fg,
                    });
                }
                at += cells;
            }
            at
        }
        fn band(row: &mut Vec<Cell>, from: u16, to: u16, bg: [u8; 3]) {
            for x in from..to.min(COLS) {
                match row.iter_mut().find(|c| c.x == x) {
                    Some(cell) => cell.bg = Some(bg),
                    None => row.push(Cell {
                        x,
                        text: CellText::None,
                        fg: FG,
                        bg: Some(bg),
                        flags: 0,
                        underline: UnderlineStyle::None,
                        underline_color: FG,
                    }),
                }
            }
        }
        let face = |item: Item| {
            if self.focus == item {
                FOCUS_BG
            } else if self.hover == Some(item) {
                HOVER_BG
            } else {
                BUTTON_BG
            }
        };
        // A button ending at `end`; records where it can be clicked.
        let button_ending = |row: &mut Vec<Cell>,
                             hits: &mut Vec<Hit>,
                             y: usize,
                             end: u16,
                             label: &str,
                             fg,
                             item| {
            let start = end.saturating_sub(text_cells(label) as u16);
            put(row, start, label, fg, cell_flags::BOLD);
            band(row, start, end, face(item));
            hits.push(Hit {
                row: y as u16,
                cols: start..end,
                item,
            });
        };

        rows.push(Vec::new());
        let mut row = Vec::new();
        put(&mut row, 2, "Machines", FG, cell_flags::BOLD);
        let ours = match &self.version {
            Some(version) => format!("this app's agent  {}", short(version)),
            None => "this app's agent could not be read".to_owned(),
        };
        put(
            &mut row,
            right.saturating_sub(text_cells(&ours) as u16),
            &ours,
            DIM,
            0,
        );
        rows.push(row);
        rows.push(Vec::new());

        if self.entries.is_empty() {
            let mut row = Vec::new();
            put(
                &mut row,
                4,
                "no machines saved yet: add one from the new-session panel (⌘N)",
                DIM,
                cell_flags::ITALIC,
            );
            rows.push(row);
            rows.push(Vec::new());
        }
        for (i, entry) in self.entries.iter().enumerate() {
            let (dot, summary) = match &entry.state {
                State::Checking => (DIM, ("checking…".to_owned(), DIM)),
                State::Unreachable(_) => (BAD, ("cannot be reached".to_owned(), BAD)),
                State::Up(probe) if !probe.supported => (BAD, ("available".to_owned(), GOOD)),
                State::Up(probe) if probe.current => (GOOD, ("available".to_owned(), GOOD)),
                State::Up(_) => (STALE, ("available".to_owned(), GOOD)),
            };
            // Name, how it is reached, and whether it answers.
            let mut row = Vec::new();
            put(&mut row, 3, "●", dot, 0);
            let x = put(
                &mut row,
                5,
                &shorten(&entry.machine.name, 24),
                FG,
                cell_flags::BOLD,
            );
            let x = put(
                &mut row,
                x + 2,
                &shorten(&format!("ssh {}", entry.machine.host), 30),
                DIM,
                0,
            );
            put(&mut row, (x + 3).max(40), &summary.0, summary.1, 0);
            rows.push(row);

            // Details.
            let mut row = Vec::new();
            let detail = match &entry.state {
                State::Checking => String::new(),
                State::Unreachable(reason) => reason.clone(),
                State::Up(probe) => {
                    let mut parts = Vec::new();
                    if !probe.system.is_empty() {
                        parts.push(probe.system.clone());
                    }
                    parts.push(format!("answers in {:.1} s", probe.took.as_secs_f32()));
                    parts.push(match probe.sessions {
                        0 => "no sessions running".to_owned(),
                        1 => "1 session running".to_owned(),
                        n => format!("{n} sessions running"),
                    });
                    if entry.open_here > 0 {
                        parts.push(format!("{} open here", entry.open_here));
                    }
                    parts.join(" · ")
                }
            };
            put(
                &mut row,
                5,
                &shorten(&detail, usize::from(right) - 7),
                DIM,
                0,
            );
            rows.push(row);

            // The agent, and the button that installs ours.
            if let State::Up(probe) = &entry.state {
                let mut row = Vec::new();
                let x = put(&mut row, 5, "agent ", DIM, 0);
                let (text, color) = if entry.updating {
                    ("installing…".to_owned(), STALE)
                } else if !probe.supported {
                    (
                        "cannot run on this kind of machine (it is this app's own program)"
                            .to_owned(),
                        BAD,
                    )
                } else if probe.current {
                    (
                        format!(
                            "{} · up to date",
                            short(probe.installed.as_deref().unwrap_or(""))
                        ),
                        SOFT,
                    )
                } else if let Some(installed) = &probe.installed {
                    (format!("{} · update needed", short(installed)), STALE)
                } else {
                    ("not installed".to_owned(), STALE)
                };
                let x = put(&mut row, x, &text, color, 0);
                if let Some(problem) = &entry.problem {
                    let room = usize::from(right).saturating_sub(usize::from(x) + 22);
                    put(&mut row, x + 3, &shorten(problem, room), BAD, 0);
                }
                if let Some(label) = entry.button() {
                    let fg = if probe.current { DIM } else { GOOD };
                    button_ending(
                        &mut row,
                        &mut hits,
                        rows.len(),
                        right,
                        label,
                        fg,
                        Item::Update(i),
                    );
                }
                rows.push(row);
            }
            rows.push(Vec::new());
        }

        let mut row = Vec::new();
        let mut x = 3;
        let stale = self.entries.iter().filter(|e| e.needs_update()).count();
        let mut buttons = vec![(Item::CheckAll, " check again ".to_owned(), SOFT)];
        if stale > 0 {
            buttons.push((Item::UpdateAll, format!(" update all ({stale}) "), GOOD));
        }
        buttons.push((Item::Close, " close ".to_owned(), DIM));
        for (item, label, fg) in buttons {
            if item == Item::CheckAll && self.entries.is_empty() {
                continue;
            }
            let end = x + text_cells(&label) as u16;
            button_ending(&mut row, &mut hits, rows.len(), end, &label, fg, item);
            x = end + 2;
        }
        rows.push(row);
        rows.push(Vec::new());
        let mut row = Vec::new();
        put(
            &mut row,
            3,
            "Sessions already running keep the agent they started with.",
            DIM,
            cell_flags::ITALIC,
        );
        rows.push(row);
        let mut row = Vec::new();
        put(
            &mut row,
            3,
            "↑↓ move · enter press · r check again · u update all · esc close",
            DIM,
            0,
        );
        rows.push(row);
        rows.push(Vec::new());
        (rows, hits)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn press(key: Key) -> KeyInput {
        KeyInput {
            key,
            mods: Mods::empty(),
            action: KeyAction::Press,
            text: None,
            unshifted: None,
            consumed_mods: Mods::empty(),
        }
    }

    fn machine(name: &str) -> Machine {
        Machine {
            name: name.into(),
            host: format!("{name}.local"),
        }
    }

    fn probe(current: bool, installed: Option<&str>) -> Probe {
        Probe {
            current,
            installed: installed.map(str::to_owned),
            sessions: 2,
            system: "macOS 15.5 arm64".into(),
            supported: true,
            took: Duration::from_millis(300),
        }
    }

    fn panel() -> MachinesPanel {
        MachinesPanel::new(
            vec![(machine("mini"), 1), (machine("studio"), 0)],
            Some("aaaaaaaabbbbbbbb".into()),
        )
    }

    fn text(panel: &mut MachinesPanel) -> String {
        let frame = panel.frame();
        let mut lines = vec![String::new(); usize::from(frame.rows)];
        for (y, cells) in frame.changed {
            let mut line = vec![' '; usize::from(COLS)];
            for cell in cells {
                if let CellText::Char(c) = cell.text {
                    line[usize::from(cell.x)] = c;
                }
            }
            lines[usize::from(y)] = line.into_iter().collect();
        }
        lines.join("\n")
    }

    #[test]
    fn shows_each_machine_and_whether_its_agent_is_current() {
        let mut p = panel();
        assert!(text(&mut p).contains("checking…"));
        p.set_probe(
            &machine("mini"),
            0,
            Ok(probe(true, Some("aaaaaaaabbbbbbbb"))),
        );
        p.set_probe(
            &machine("studio"),
            0,
            Ok(probe(false, Some("1111111122222222"))),
        );
        let shown = text(&mut p);
        assert!(shown.contains("aaaaaaaa · up to date"));
        assert!(shown.contains("11111111 · update needed"));
        assert!(shown.contains("2 sessions running · 1 open here"));
        assert!(shown.contains("update all (1)"));
    }

    #[test]
    fn an_unreachable_machine_says_why_and_offers_no_install() {
        let mut p = panel();
        p.set_probe(&machine("mini"), 0, Err("connection refused".into()));
        p.set_probe(&machine("studio"), 0, Ok(probe(false, None)));
        let shown = text(&mut p);
        assert!(shown.contains("cannot be reached"));
        assert!(shown.contains("connection refused"));
        assert!(shown.contains("not installed"));
        // Only studio can be installed on.
        assert_eq!(
            p.key(&press(Key::U)),
            Action::Update(vec![machine("studio")])
        );
        assert!(text(&mut p).contains("installing…"));
    }

    #[test]
    fn a_finished_install_asks_the_machine_again() {
        let mut p = panel();
        p.set_probe(&machine("studio"), 0, Ok(probe(false, None)));
        p.key(&press(Key::U));
        assert!(p.set_updated(&machine("studio"), Ok(())));
        // A failed one says why and keeps what was known.
        p.set_probe(&machine("studio"), 0, Ok(probe(false, None)));
        p.key(&press(Key::U));
        assert!(!p.set_updated(&machine("studio"), Err("disk full".into())));
        assert!(text(&mut p).contains("disk full"));
        assert!(text(&mut p).contains("install agent"));
    }

    #[test]
    fn buttons_can_be_clicked_and_stepped_through() {
        let mut p = panel();
        p.set_probe(
            &machine("mini"),
            0,
            Ok(probe(false, Some("1111111122222222"))),
        );
        let shown = text(&mut p);
        let (row, line) = shown
            .lines()
            .enumerate()
            .find(|(_, l)| l.contains("update agent"))
            .unwrap();
        let col = line[..line.find("update agent").unwrap()].chars().count();
        assert_eq!(
            p.click(col as u16, row as u16),
            Action::Update(vec![machine("mini")])
        );
        // Checking again asks the machines that are not already being asked.
        assert_eq!(p.key(&press(Key::R)), Action::Check(vec![machine("mini")]));
        // An answer to an earlier question is out of date.
        p.asking(&machine("mini"), 7);
        p.set_probe(&machine("mini"), 3, Err("stale".into()));
        assert!(text(&mut p).contains("checking…"));
        p.set_probe(&machine("mini"), 7, Err("refused".into()));
        assert!(text(&mut p).contains("refused"));
        // A held key presses nothing again.
        let mut held = press(Key::R);
        held.action = KeyAction::Repeat;
        assert_eq!(p.key(&held), Action::None);
        assert_eq!(p.key(&press(Key::Escape)), Action::Close);
    }

    #[test]
    fn a_machine_of_another_kind_is_not_offered_the_agent() {
        let mut p = panel();
        p.set_probe(
            &machine("mini"),
            0,
            Ok(Probe {
                supported: false,
                ..probe(false, None)
            }),
        );
        let shown = text(&mut p);
        assert!(shown.contains("cannot run on this kind of machine"));
        assert!(!shown.contains("install agent"));
        assert!(!shown.contains("update all ("));
    }

    #[test]
    fn no_machines_is_explained() {
        let mut p = MachinesPanel::new(Vec::new(), None);
        assert!(text(&mut p).contains("no machines saved yet"));
        assert_eq!(p.key(&press(Key::R)), Action::None);
    }
}
