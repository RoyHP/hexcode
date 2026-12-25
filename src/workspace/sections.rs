//! The machines' sections of the side stack.
//!
//! This Mac's projects come first, each under its heading, with nothing
//! over them all. After them every other machine that has sessions has a
//! section of its own, in the order the machines are listed in (the
//! config's, which is the machines view's); a machine that is not listed
//! any more comes after those that are, in the order they were opened. A
//! section starts with a line of its own: the machine's name on its chip
//! (amber while a connection to it is down), a thin rule, how long a word
//! takes there and back (see `remote::delay`: once for the machine, however
//! many sessions it has), how many sessions it has, and a button that opens the new-session panel on that
//! machine (a machine that is not listed any more has no such button).
//! Under it are that machine's projects, each under its heading as on
//! this Mac, which no longer needs to name the machine. A session opened
//! before its machine was renamed in the settings belongs to the machine
//! as it is listed now (`settled`), and is called by its new name
//! (`called_now`).
//!
//! The stack itself is one list of sessions, as it was, and nothing more
//! is remembered between runs: the sections are worked out from the list
//! each time it is put in order (`grouped`). So a list saved before there
//! were sections is sorted into them as it is read, each project keeping
//! its place among those of its machine, and a list saved now is to an
//! older version what its own always were.
//!
//! A project, and a session within its project, can be dragged to another
//! place in its own section and to none outside it (`nearest_allowed`):
//! the preview held goes no further than its section does, and a stack
//! that scrolls is taken along only as far as the section's own first
//! and last places (`drag_scrolled`). The sections themselves stay where
//! the list of machines has them.

use super::*;
use crate::session::char_cells;

/// A project's sessions in the stack, top first, and the section they
/// are in: 0 is this Mac's part, and the other machines' follow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Group {
    pub section: usize,
    pub key: ProjectKey,
    pub members: Vec<SessionId>,
}

/// A project as the stack goes by it: on a machine that is listed, it is
/// on that machine as it is listed now, whatever it was called (or
/// however the place it is reached at was written) when the session was
/// opened. So one folder on one listed machine is one project, whenever
/// its sessions were opened. (See `Machine::listed_at`.)
pub(super) fn settled(mut key: ProjectKey, listed: &[Machine]) -> ProjectKey {
    if let Some(machine) = &mut key.machine
        && let Some(at) = machine.listed_at(listed)
    {
        machine.clone_from(&listed[at]);
    }
    key
}

/// What a session's machine is called now, if that is not what the
/// session has it as: the name of the listed machine reached at the same
/// place. (Where it is reached is the session's own to keep: a machine
/// pointed somewhere else has its open sessions where they were started.)
///
/// Several entries may be reached at one place, and then `was`, the
/// machines as they were listed before, tells which of them the
/// session's own has become: one that was not there before, and of
/// several of those, the one that comes where its own came among those
/// that have gone. Failing that, the first at the place.
pub(super) fn called_now<'a>(
    machine: &Machine,
    was: &[Machine],
    listed: &'a [Machine],
) -> Option<&'a str> {
    let same = |one: &Machine, other: &Machine| one.name == other.name && one.same_place(other);
    let of = |list: &'a [Machine]| list.iter().filter(|m| m.same_place(machine));
    if listed.iter().any(|m| same(m, machine)) {
        return None;
    }
    let mut new = of(listed).filter(|m| !was.iter().any(|w| same(w, m)));
    let place = was
        .iter()
        .filter(|w| w.same_place(machine) && !listed.iter().any(|m| same(m, w)))
        .position(|w| w.name == machine.name)
        .unwrap_or(0);
    let first = new.next();
    let own = match place {
        0 => first,
        // (Fewer have come than have gone: some went for good.)
        place => new.nth(place - 1).or(first),
    };
    own.or_else(|| of(listed).next()).map(|m| m.name.as_str())
}

/// Where a session remembered from the last run is to be looked for: its
/// machine, `saved`, as the machines `listed` in the settings now have
/// it, and whether that is another place than it was started at.
///
/// The rule is the one the open sessions are sorted by
/// (`Machine::listed_at`): where a machine is reached comes first and
/// what it is called second. So a listed machine at the same place gives
/// the session its name and nothing else, and only when there is none
/// there is one of the same name taken for the session's own with a new
/// address. With neither, or with two of that name and no telling which,
/// the session is left as it was saved: its program may be running there
/// still, and would be lost if it were looked for anywhere else.
///
/// `was` is what is known of how the machines were listed in the last
/// run: those its sessions were on (see `called_now`).
pub(super) fn looked_for(saved: &Machine, was: &[Machine], listed: &[Machine]) -> (Machine, bool) {
    let mut machine = saved.clone();
    if let Some(name) = called_now(saved, was, listed) {
        machine.name = name.to_owned();
        return (machine, false);
    }
    match saved.listed_at(listed).map(|at| &listed[at]) {
        Some(known) if !known.same_place(saved) => {
            machine.host.clone_from(&known.host);
            (machine, true)
        }
        _ => (machine, false),
    }
}

/// How many sessions are open on each of the machines listed, given the
/// machine of each session: those of its section of the stack, but for
/// any started at an address it no longer has.
pub(super) fn open_on<'a>(
    sessions: impl IntoIterator<Item = &'a Machine>,
    listed: &[Machine],
) -> Vec<usize> {
    let mut open = vec![0; listed.len()];
    for machine in sessions {
        if let Some(at) = machine.listed_at(listed)
            && listed[at].same_place(machine)
        {
            open[at] += 1;
        }
    }
    open
}

/// The stack, put in order: `stack` is each session with its project, as
/// they are now, and `listed` the machines in the order of the config.
/// Sessions of one project are together, in the order they were in;
/// projects of one machine are together, in the order of their first
/// sessions (of `lead`, for the project it is in: the session being
/// dragged takes its project with it); this Mac's come first, then each
/// listed machine's, then those of machines that are not listed, in the
/// order of their first sessions. Each project is as `settled` has it.
pub(super) fn grouped(
    stack: impl IntoIterator<Item = (SessionId, ProjectKey)>,
    lead: Option<SessionId>,
    listed: &[Machine],
) -> Vec<Group> {
    let mut groups: Vec<(ProjectKey, Vec<SessionId>, usize)> = Vec::new();
    for (place, (id, key)) in stack.into_iter().enumerate() {
        let key = settled(key, listed);
        match groups.iter_mut().find(|group| group.0 == key) {
            Some(group) => {
                group.1.push(id);
                if Some(id) == lead {
                    group.2 = place;
                }
            }
            None => groups.push((key, vec![id], place)),
        }
    }
    groups.sort_by_key(|group| group.2);
    let mut unlisted: Vec<&Machine> = Vec::new();
    for (key, ..) in &groups {
        if let Some(machine) = &key.machine
            && !listed.contains(machine)
            && !unlisted.contains(&machine)
        {
            unlisted.push(machine);
        }
    }
    let section = |key: &ProjectKey| match &key.machine {
        None => 0,
        Some(machine) => match listed.iter().position(|m| m == machine) {
            Some(at) => 1 + at,
            None => {
                let at = unlisted.iter().position(|other| *other == machine);
                1 + listed.len() + at.unwrap_or(0)
            }
        },
    };
    let sections: Vec<usize> = groups.iter().map(|(key, ..)| section(key)).collect();
    let mut groups: Vec<Group> = groups
        .into_iter()
        .zip(sections)
        .map(|((key, members, _), section)| Group {
            section,
            key,
            members,
        })
        .collect();
    // (Stable: within a section, projects keep the order they had.)
    groups.sort_by_key(|group| group.section);
    groups
}

/// The machine a section is of, given a project in it: none for this
/// Mac's part.
pub(super) fn machine_of(group: &Group) -> Option<&Machine> {
    group.key.machine.as_ref().filter(|_| group.section > 0)
}

/// A heading of the stack, as it is to be made: what it is over, the
/// sessions under it (a machine's: all of its section's), and how many
/// previews it has of its own (a machine's: none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub key: HeadingKey,
    pub sessions: Vec<SessionId>,
    pub previews: usize,
}

/// The headings of the stack, top first, and where each entry of the
/// stack is among them: one heading for each project, and before the
/// first project of another machine that machine's own, which is a line
/// with no previews under it. (`Placed::first` is the first session of
/// each project here: whoever lays the previews out knows how many go in
/// a row.)
pub(super) fn rows(groups: &[Group]) -> (Vec<Row>, Vec<Placed>) {
    let (mut rows, mut placed) = (Vec::new(), Vec::new());
    for (index, group) in groups.iter().enumerate() {
        let starts = index == 0 || groups[index - 1].section != group.section;
        // The topmost heading that is this project's own: the one that
        // comes next, whichever it is.
        let heading = rows.len();
        if starts && let Some(machine) = machine_of(group) {
            rows.push(Row {
                key: HeadingKey::Machine(machine.clone()),
                sessions: groups
                    .iter()
                    .filter(|other| other.section == group.section)
                    .flat_map(|other| other.members.iter().copied())
                    .collect(),
                previews: 0,
            });
        }
        placed.extend((0..group.members.len()).map(|member| Placed {
            section: group.section,
            heading,
            first: member == 0,
        }));
        rows.push(Row {
            key: HeadingKey::Project(group.key.clone()),
            sessions: group.members.clone(),
            previews: group.members.len(),
        });
    }
    (rows, placed)
}

/// Whether a machine's line has a button that opens the new-session
/// panel on it: one that is listed has. The panel could not be opened on
/// any other.
pub(super) fn has_button(machine: &Machine, listed: &[Machine]) -> bool {
    listed.contains(machine)
}

/// Whether a point is on a heading's button, which is at `button` and is
/// taken for pointed at as far as `reach` from there, each way. A
/// machine's button has a project's close under it, at `next`: a point
/// between the two is on the nearer.
pub(super) fn on_button(point: Vec2, button: Vec2, reach: f32, next: Option<Vec2>) -> bool {
    let off = (point - button).abs();
    off.x <= reach && off.y <= reach && next.is_none_or(|next| (point.y - next.y).abs() >= off.y)
}

/// The first and the last place of a section, among the places of the
/// stack: `sections` is the section of each entry.
pub(super) fn span(sections: &[usize], section: usize) -> Option<(usize, usize)> {
    let first = sections.iter().position(|&s| s == section)?;
    let last = sections.iter().rposition(|&s| s == section)?;
    Some((first, last))
}

/// How far a stack is scrolled for the first place of a section to be in
/// full view, and for the last to be: `top` is the top of the first and
/// `bottom` the bottom of the last, as they are before any scrolling,
/// `view` the rows the stack is seen in, and `margin` what is kept clear
/// at its edges. An entry being dragged takes the stack no further.
pub(super) fn scroll_bounds(top: f32, bottom: f32, view: (f32, f32), margin: f32) -> (f32, f32) {
    (top - view.0 - margin, bottom - view.1 + margin)
}

/// The highest and the lowest an entry being dragged may be held, by its
/// middle. `first` and `last` are where the first and the last place of
/// its section are now, each with whether it is an end of the whole
/// stack: there it may be held `reach`, half a preview, past the place.
/// It is held in sight, whatever is: where the stack is too tall to be
/// seen whole, `clip` is the rows it is seen in, and what is held stays
/// within them with its label, which takes `label` under it. (So where
/// the stack has been scrolled away from its section altogether, by the
/// wheel, it waits at the edge its section is past.)
pub(super) fn held_between(
    first: (f32, bool),
    last: (f32, bool),
    reach: f32,
    clip: Option<(f32, f32)>,
    label: f32,
) -> (f32, f32) {
    let past = |end: bool| if end { reach } else { 0.0 };
    let (mut top, mut bottom) = (first.0 - past(first.1), last.0 + past(last.1));
    if let Some((from, to)) = clip {
        let highest = from + reach;
        let lowest = (to - reach - label).max(highest);
        top = top.clamp(highest, lowest);
        bottom = bottom.clamp(highest, lowest);
    }
    (top, bottom.max(top))
}

/// How far a stack may be scrolled while an entry is dragged at one of
/// its edges, from `offset`, where it is now: `by` further (down, or up
/// if less than nothing), but no further than brings the last place the
/// entry can go into view (scrolled `last` far) or the first (`first`).
/// Past those there is nowhere to drop it.
pub(super) fn drag_scrolled(offset: f32, by: f32, first: f32, last: f32) -> f32 {
    if by > 0.0 {
        (offset + by).min(last.max(offset))
    } else {
        (offset + by).max(first.min(offset))
    }
}

/// The place nearest to where a dragged entry is held, of those it may
/// be put at: the places of its own section. `sections` is the section
/// of each entry of the stack, `from` where the dragged one is now, and
/// `distance` how far each place is from where it is held.
pub(super) fn nearest_allowed(
    sections: &[usize],
    from: usize,
    distance: impl Fn(usize) -> f32,
) -> Option<usize> {
    let own = *sections.get(from)?;
    (0..sections.len())
        .filter(|&place| sections[place] == own)
        .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
}

/// How many cells there are between a machine's chip and the count of
/// its sessions in words, at the least: room for a rule that can be seen.
const RULE_CELLS: usize = 3;

/// A machine's line as it is laid out in the cells it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Line {
    /// The name as it is on the chip, with the chip's padding.
    pub chip: String,
    /// How many sessions the machine has, as it is said, and the cell
    /// that starts at.
    pub count: String,
    pub count_at: usize,
    /// How long a word takes there and back, as it is said before that, what
    /// stands between the two, and whether it is so long that it is felt in
    /// typing.
    pub delay: String,
    pub between: &'static str,
    pub slow: bool,
    /// There is room for the button at the end of the line.
    pub button: bool,
}

impl Line {
    /// How many cells the chip takes.
    pub fn chip_cells(&self) -> usize {
        cells_of(&self.chip)
    }

    /// The cell the delay starts at, or where there is none, the count.
    pub fn said_at(&self) -> usize {
        match self.delay.len() {
            0 => self.count_at,
            delay => self.count_at - self.between.chars().count() - delay,
        }
    }
}

/// What stands between the delay and the count, where there is room and where
/// there is little.
const BETWEEN: [&str; 2] = [" · ", "·"];
/// How many cells are kept for the delay and that before a count in words: for one
/// as long as it is ever said, whether one is known or not, so that the count is
/// not now in words and now a number.
const DELAY_CELLS: usize = 6 + 3;
/// From how many milliseconds on typing there is felt to be slow.
const SLOW: u32 = 50;

/// How long a word takes, in no more than six letters: "28 ms", "1.2 s".
fn delay_words(ms: u32) -> String {
    match ms {
        0..1000 => format!("{ms} ms"),
        1000..9950 => format!("{:.1} s", f64::from(ms) / 1000.0),
        _ => format!("{} s", (ms.saturating_add(500) / 1000).min(999)),
    }
}

fn cells_of(text: &str) -> usize {
    text.chars().map(|c| usize::from(char_cells(c))).sum()
}

/// How many sessions a machine has, in words: "3 sessions", "1 session".
pub(super) fn count_words(sessions: usize) -> String {
    format!("{sessions} session{}", if sessions == 1 { "" } else { "s" })
}

/// The name on a chip no more than `cells` wide, padding and all: whole
/// if there is room, or else cut short with an ellipsis. Nothing where
/// there is not room for one letter of it and the ellipsis.
fn chip(name: &str, cells: usize) -> Option<String> {
    if cells_of(name) + 2 <= cells {
        return Some(format!(" {name} "));
    }
    let mut kept = String::new();
    let mut wide = 3;
    for c in name.chars() {
        wide += usize::from(char_cells(c));
        if wide > cells {
            break;
        }
        kept.push(c);
    }
    (!kept.is_empty()).then(|| format!(" {kept}… "))
}

/// The least there can be of a name on a chip: its first letter and the
/// ellipsis, with nothing after them. For a line too narrow for more
/// (four cells, and a name that starts with a letter two cells wide).
fn least(name: &str, cells: usize) -> Option<String> {
    let first = name.chars().next()?;
    (usize::from(char_cells(first)) + 2 <= cells).then(|| format!(" {first}…"))
}

/// Whether a machine's line has room for the count of its sessions in
/// words, in `cols` cells.
pub(super) fn has_words(name: &str, sessions: usize, cols: usize) -> bool {
    let room = cols.saturating_sub(HEADING_BUTTON_CELLS);
    // (The digits, and " session" or " sessions".)
    let words = sessions
        .checked_ilog10()
        .map_or(1, |digits| digits as usize + 1)
        + if sessions == 1 { 8 } else { 9 };
    cells_of(name) + 2 + RULE_CELLS + DELAY_CELLS + words <= room
}

/// A machine's line in `cols` cells, the last of which are its button's.
/// The count is at the end, before the button, and the rule (which is
/// not made of cells) is drawn between the two; the delay, in milliseconds, is
/// said before the count while one is known. As the stack narrows,
/// the count is said as a number alone, then the delay closer to it, then the
/// delay goes, then the name is cut short, then the count goes, and then the button: the name, however
/// little of it, is the last thing there. `words` is whether the count may be said in
/// words: the machines' lines in one stack say it alike, so it is, when
/// every one of them has the room.
pub(super) fn line(
    name: &str,
    sessions: usize,
    delay: Option<u32>,
    cols: usize,
    words: bool,
) -> Line {
    let room = cols.saturating_sub(HEADING_BUTTON_CELLS);
    let whole = cells_of(name) + 2;
    let number = sessions.to_string();
    let (chip, count) = if words && has_words(name, sessions, cols) {
        (chip(name, whole), count_words(sessions))
    } else if whole + 1 + number.len() <= room {
        (chip(name, whole), number)
    } else if let Some(cut) = chip(name, room.saturating_sub(1 + number.len())) {
        (Some(cut), number)
    } else if let Some(cut) = chip(name, room) {
        (Some(cut), String::new())
    } else if let Some(cut) = chip(name, cols).or_else(|| least(name, cols)) {
        // No room for any of the name beside the button: the line is the
        // name's alone.
        return Line {
            chip: cut,
            count: String::new(),
            count_at: cols,
            delay: String::new(),
            between: "",
            slow: false,
            button: false,
        };
    } else {
        (None, String::new())
    };
    let chip = chip.unwrap_or_default();
    let count_at = room - count.len().min(room);
    // (With a little of the rule before it, or it would be part of the name.)
    let fits = |said: &str, between: &str| {
        let least = cells_of(&chip) + 2 + said.len() + between.chars().count();
        !count.is_empty() && least <= count_at
    };
    let said = delay.and_then(|ms| {
        let said = delay_words(ms);
        let close = said.replace(' ', "");
        let forms = [(said, BETWEEN[0]), (close, BETWEEN[1])];
        forms
            .into_iter()
            .find(|(said, between)| fits(said, between))
    });
    let slow = said.is_some() && delay.is_some_and(|ms| ms >= SLOW);
    let (delay, between) = said.unwrap_or_default();
    Line {
        chip,
        count_at,
        count,
        delay,
        between,
        slow,
        button: true,
    }
}

/// Whether a machine's line is amber, given why each session in its
/// section has the sign of no connection on its preview, if it has: it
/// is while any of them has. (One that is only being connected to for
/// the first time has not: a new session does not turn its machine's
/// line amber as it starts.)
pub(super) fn is_down(signs: impl IntoIterator<Item = Option<Unlinked>>) -> bool {
    signs.into_iter().any(|sign| sign.is_some())
}

/// The colour of a machine's line, its chip and its rule: that of the
/// machine's chips everywhere, and amber while a connection to it is
/// `down`.
pub(super) fn color(down: bool) -> [u8; 3] {
    if down { CHIP_OFFLINE } else { CHIP_REMOTE }
}

/// The cells of a machine's line: the chip in the line's colour, and the
/// delay and the count in the colour of what is said quietly; a delay that is
/// felt in amber.
pub(super) fn cells(line: &Line, down: bool) -> Vec<Cell> {
    let color = color(down);
    let mut cells = Vec::new();
    let mut x = 0;
    for c in line.chip.chars() {
        let width = char_cells(c);
        cells.push(Cell {
            x,
            text: if c == ' ' {
                CellText::None
            } else {
                CellText::Char(c)
            },
            fg: CHIP_TEXT,
            bg: Some(color),
            flags: if width == 2 {
                cell_flags::BOLD | cell_flags::WIDE
            } else {
                cell_flags::BOLD
            },
            underline: UnderlineStyle::None,
            underline_color: CHIP_TEXT,
        });
        x += width;
    }
    let mut say = |at: usize, text: &str, fg: [u8; 3]| {
        for (at, c) in (at..).zip(text.chars()).filter(|(_, c)| *c != ' ') {
            cells.push(Cell {
                x: at as u16,
                text: CellText::Char(c),
                fg,
                bg: None,
                flags: 0,
                underline: UnderlineStyle::None,
                underline_color: fg,
            });
        }
    };
    if !line.delay.is_empty() {
        let color = if line.slow { CHIP_OFFLINE } else { TITLE_COLOR };
        say(line.said_at(), &line.delay, color);
        say(line.said_at() + line.delay.len(), line.between, TITLE_COLOR);
    }
    say(line.count_at, &line.count, TITLE_COLOR);
    cells
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(name: &str) -> Machine {
        Machine {
            name: name.to_owned(),
            host: format!("{name}.example"),
        }
    }

    fn key(machine_name: Option<&str>, dir: &str) -> ProjectKey {
        ProjectKey {
            machine: machine_name.map(machine),
            dir: dir.to_owned(),
        }
    }

    /// The stack as it comes out, written as `section:project:sessions`.
    fn shown(groups: &[Group]) -> Vec<String> {
        groups
            .iter()
            .map(|group| {
                let members: Vec<String> = group.members.iter().map(u64::to_string).collect();
                format!("{}:{}:{}", group.section, group.key.dir, members.join(","))
            })
            .collect()
    }

    fn listed() -> Vec<Machine> {
        vec![machine("mini"), machine("studio")]
    }

    /// Sessions opened in no order: here, mini, here, studio, mini, here,
    /// studio, mini.
    fn scattered() -> Vec<(SessionId, ProjectKey)> {
        vec![
            (1, key(None, "~/work/storefront")),
            (2, key(Some("mini"), "~/work/billing-api")),
            (3, key(None, "~/work/ios-app")),
            (4, key(Some("studio"), "~/work/search-indexer")),
            (5, key(Some("mini"), "~/work/docs-site")),
            (6, key(None, "~/work/storefront")),
            (7, key(Some("studio"), "~/work/ml-pipeline")),
            (8, key(Some("mini"), "~/work/billing-api")),
        ]
    }

    #[test]
    fn this_mac_comes_first_and_then_each_machine_in_the_order_listed() {
        let groups = grouped(scattered(), None, &listed());
        assert_eq!(
            shown(&groups),
            [
                "0:~/work/storefront:1,6",
                "0:~/work/ios-app:3",
                "1:~/work/billing-api:2,8",
                "1:~/work/docs-site:5",
                "2:~/work/search-indexer:4",
                "2:~/work/ml-pipeline:7",
            ]
        );
        // The order is the list's, not the order the machines were
        // opened in.
        let turned = [machine("studio"), machine("mini")];
        let groups = grouped(scattered(), None, &turned);
        let sections: Vec<(usize, &str)> = groups
            .iter()
            .map(|g| (g.section, g.key.machine.as_ref().map_or("", |m| &m.name)))
            .collect();
        assert_eq!(
            sections,
            [
                (0, ""),
                (0, ""),
                (1, "studio"),
                (1, "studio"),
                (2, "mini"),
                (2, "mini")
            ]
        );
        // With nothing on another machine the stack is as it always was.
        let local = [
            (1, key(None, "~/b")),
            (2, key(None, "~/a")),
            (3, key(None, "~/b")),
        ];
        assert_eq!(
            shown(&grouped(local, None, &listed())),
            ["0:~/b:1,3", "0:~/a:2"]
        );
    }

    #[test]
    fn a_layout_from_before_is_sorted_into_sections_keeping_each_projects_place() {
        // As an older version left it: projects in the order they were
        // first opened (or dragged to), whichever machine they are on.
        let old = vec![
            (10, key(Some("studio"), "~/z")),
            (11, key(None, "~/b")),
            (12, key(Some("mini"), "~/y")),
            (13, key(Some("mini"), "~/y")),
            (14, key(None, "~/a")),
            (15, key(Some("studio"), "~/c")),
            (16, key(Some("mini"), "~/x")),
        ];
        let groups = grouped(old, None, &listed());
        assert_eq!(
            shown(&groups),
            [
                "0:~/b:11",
                "0:~/a:14",
                "1:~/y:12,13",
                "1:~/x:16",
                "2:~/z:10",
                "2:~/c:15"
            ]
        );
        // Put in order again, it stays as it is: what is saved now reads
        // the same next time, and to a version from before, which goes
        // by the order of first sessions alone.
        let order: Vec<(SessionId, ProjectKey)> = groups
            .iter()
            .flat_map(|g| g.members.iter().map(|&id| (id, g.key.clone())))
            .collect();
        assert_eq!(grouped(order.clone(), None, &listed()), groups);
        let ids: Vec<SessionId> = order.iter().map(|entry| entry.0).collect();
        assert_eq!(ids, [11, 14, 12, 13, 16, 10, 15]);
    }

    #[test]
    fn a_machine_that_is_not_listed_comes_after_those_that_are() {
        let stack = vec![
            (1, key(Some("attic"), "~/p")),
            (2, key(Some("studio"), "~/q")),
            (3, key(Some("cellar"), "~/r")),
            (4, key(None, "~/s")),
            (5, key(Some("attic"), "~/t")),
        ];
        let groups = grouped(stack, None, &listed());
        assert_eq!(
            shown(&groups),
            ["0:~/s:4", "2:~/q:2", "3:~/p:1", "3:~/t:5", "4:~/r:3"]
        );
        assert_eq!(machine_of(&groups[0]), None);
        assert_eq!(machine_of(&groups[1]), Some(&machine("studio")));
        assert_eq!(machine_of(&groups[2]), Some(&machine("attic")));
        assert_eq!(machine_of(&groups[4]), Some(&machine("cellar")));
        // A machine that is listed has the button that opens the panel
        // on it; one that is not has none, there being nothing to open
        // the panel on.
        let buttons: Vec<bool> = groups
            .iter()
            .filter_map(machine_of)
            .map(|machine| has_button(machine, &listed()))
            .collect();
        assert_eq!(buttons, [true, false, false, false]);
    }

    #[test]
    fn a_session_opened_before_its_machine_was_changed_is_in_that_machines_section() {
        // Renamed since (the same address), and given another address
        // since (the same name).
        let renamed = Machine {
            name: "old-mini".to_owned(),
            host: "mini.example".to_owned(),
        };
        let moved = Machine {
            name: "studio".to_owned(),
            host: "10.0.0.9".to_owned(),
        };
        let stack = vec![
            (
                1,
                ProjectKey {
                    machine: Some(renamed),
                    dir: "~/a".to_owned(),
                },
            ),
            (2, key(Some("mini"), "~/b")),
            (
                3,
                ProjectKey {
                    machine: Some(moved),
                    dir: "~/c".to_owned(),
                },
            ),
        ];
        let groups = grouped(stack, None, &listed());
        let sections: Vec<usize> = groups.iter().map(|g| g.section).collect();
        assert_eq!(sections, [1, 1, 2]);
        // The section goes by the name the machine has now.
        assert_eq!(machine_of(&groups[0]), Some(&machine("mini")));
        assert_eq!(machine_of(&groups[2]), Some(&machine("studio")));
    }

    #[test]
    fn a_new_session_goes_into_its_machines_section() {
        let with = |id: SessionId, key: ProjectKey| {
            let mut stack = scattered();
            // (As it is once it has been put in order.)
            stack = grouped(stack, None, &listed())
                .iter()
                .flat_map(|g| g.members.iter().map(|&id| (id, g.key.clone())))
                .collect();
            // A new session is put at the end of the list.
            stack.push((id, key));
            shown(&grouped(stack, None, &listed()))
        };
        // In a project that is open: at the end of that project's.
        assert_eq!(
            with(9, key(Some("mini"), "~/work/billing-api"))[2],
            "1:~/work/billing-api:2,8,9"
        );
        // In one that is not: a new project at the end of its section.
        let stack = with(9, key(Some("mini"), "~/work/ledger-sync"));
        assert_eq!(
            stack[2..5],
            [
                "1:~/work/billing-api:2,8",
                "1:~/work/docs-site:5",
                "1:~/work/ledger-sync:9"
            ]
        );
        assert_eq!(stack[5], "2:~/work/search-indexer:4");
        // A new project on this Mac: at the end of this Mac's part.
        let stack = with(9, key(None, "~/work/admin-portal"));
        assert_eq!(
            stack[..4],
            [
                "0:~/work/storefront:1,6",
                "0:~/work/ios-app:3",
                "0:~/work/admin-portal:9",
                "1:~/work/billing-api:2,8"
            ]
        );
        // The first on a machine: a section of its own, where the list
        // of machines has it.
        let before = vec![
            (1, key(None, "~/a")),
            (2, key(Some("studio"), "~/b")),
            (3, key(Some("mini"), "~/c")),
        ];
        assert_eq!(
            shown(&grouped(before, None, &listed())),
            ["0:~/a:1", "1:~/c:3", "2:~/b:2"]
        );
    }

    #[test]
    fn a_project_is_dragged_within_its_section_and_no_further() {
        // storefront 1,6 · ios-app 3 | mini: billing-api 2,8 · docs-site 5
        // | studio: search-indexer 4 · ml-pipeline 7
        let groups = grouped(scattered(), None, &listed());
        let sections: Vec<usize> = groups
            .iter()
            .flat_map(|g| g.members.iter().map(|_| g.section))
            .collect();
        assert_eq!(sections, [0, 0, 0, 1, 1, 1, 2, 2]);
        // Places a row apart, and the entry held at `y`.
        let near = |from: usize, y: f32| {
            nearest_allowed(&sections, from, |place| (place as f32 * 100.0 - y).abs())
        };
        // Within its section, the nearest place is the one it is over.
        assert_eq!(near(3, 520.0), Some(5));
        assert_eq!(near(5, 290.0), Some(3));
        // Held over another section, it goes to the place of its own
        // that is nearest to there: the end it was taken out by.
        assert_eq!(near(3, 700.0), Some(5));
        assert_eq!(near(3, 0.0), Some(3));
        assert_eq!(near(0, 760.0), Some(2));
        assert_eq!(near(7, -50.0), Some(6));
        // And being there takes its project no further than its section:
        // the session held is its project's lead, at the place it has in
        // the list.
        let mut stack: Vec<(SessionId, ProjectKey)> = groups
            .iter()
            .flat_map(|g| g.members.iter().map(|&id| (id, g.key.clone())))
            .collect();
        // (docs-site's session dragged up, over billing-api's first.)
        let held = stack.remove(5);
        stack.insert(3, held);
        let groups = grouped(stack, Some(5), &listed());
        assert_eq!(
            shown(&groups),
            [
                "0:~/work/storefront:1,6",
                "0:~/work/ios-app:3",
                "1:~/work/docs-site:5",
                "1:~/work/billing-api:2,8",
                "2:~/work/search-indexer:4",
                "2:~/work/ml-pipeline:7",
            ]
        );
        // Whatever place a session is put at, by whatever means, the
        // sections come out whole and in their order.
        for from in 0..8 {
            for to in 0..8 {
                let mut stack = scattered();
                let moved = stack.remove(from);
                stack.insert(to, moved.clone());
                let groups = grouped(stack, Some(moved.0), &listed());
                let sections: Vec<usize> = groups.iter().map(|g| g.section).collect();
                assert_eq!(sections, [0, 0, 1, 1, 2, 2], "{from} to {to}");
            }
        }
        assert_eq!(nearest_allowed(&sections, 9, |_| 0.0), None);
    }

    #[test]
    fn the_count_is_said_in_words_where_there_is_room_and_as_a_number_where_not() {
        assert_eq!(count_words(1), "1 session");
        assert_eq!(count_words(3), "3 sessions");
        assert_eq!(count_words(12), "12 sessions");
        // " mini " and the rule, and the words end where the button's
        // cells begin.
        let wide = line("mini", 3, None, 33, true);
        assert_eq!(
            (wide.chip.as_str(), wide.count.as_str()),
            (" mini ", "3 sessions")
        );
        assert_eq!(wide.count_at, 33 - HEADING_BUTTON_CELLS - 10);
        assert_eq!(line("mini", 1, None, 33, true).count, "1 session");
        // No room for the words and a rule: the number.
        let narrow = line("mini", 3, None, 17, true);
        assert_eq!(
            (narrow.chip.as_str(), narrow.count.as_str()),
            (" mini ", "3")
        );
        assert_eq!(narrow.count_at, 13);
        assert_eq!(line("studio", 4, None, 13, true).count, "4");
        assert_eq!(line("studio", 12, None, 14, true).count, "12");
        // The words fit exactly, with the least rule there is.
        assert_eq!(
            line("mini", 3, None, 6 + RULE_CELLS + DELAY_CELLS + 10 + 3, true).count,
            "3 sessions"
        );
        assert_eq!(
            line("mini", 3, None, 6 + RULE_CELLS + DELAY_CELLS + 10 + 2, true).count,
            "3"
        );
        assert!(has_words("mini", 3, 6 + RULE_CELLS + DELAY_CELLS + 10 + 3));
        assert!(!has_words("mini", 3, 6 + RULE_CELLS + DELAY_CELLS + 10 + 2));
        // Where another machine's line has no room for the words, this
        // one says the number too: they say it alike.
        let alike = line("mini", 3, None, 24, false);
        assert_eq!((alike.chip.as_str(), alike.count.as_str()), (" mini ", "3"));
        assert_eq!(alike.count_at, 24 - HEADING_BUTTON_CELLS - 1);
        // A name too long for the line is cut short, and the number
        // stays; in no room at all, the name is what is left.
        let long = line("build-server-two", 2, None, 14, true);
        assert_eq!(
            (long.chip.as_str(), long.count.as_str()),
            (" build-… ", "2")
        );
        assert_eq!(long.chip_cells() + 1 + long.count.len(), 11);
        let small = line("mini", 2, None, 8, true);
        assert_eq!((small.chip.as_str(), small.count.as_str()), (" mi… ", ""));
        // With no room for any of the name beside the button, the
        // button goes and the name has the line: it is the last thing
        // there.
        let alone = line("build-server-two", 2, None, 6, true);
        assert_eq!((alone.chip.as_str(), alone.button), (" bui… ", false));
        assert_eq!(alone.count, "");
        assert!(small.button && wide.button && long.button);
        // Nothing is ever put past the cells the line has, or over the
        // button's, and the count never touches the chip.
        for cols in 0..40 {
            for name in ["m", "mini", "studio", "build-server-two", "机器"] {
                for (sessions, words) in [(1, true), (9, false), (10, true), (123, true)] {
                    let line = line(name, sessions, None, cols, words);
                    let what = format!("{name} {sessions} in {cols}");
                    // (Without its button, the line is all the name's.)
                    let room = if line.button {
                        cols.saturating_sub(HEADING_BUTTON_CELLS)
                    } else {
                        cols
                    };
                    assert!(line.chip_cells() <= room, "{what}");
                    assert_eq!(line.count_at + line.count.len(), room, "{what}");
                    if !line.count.is_empty() {
                        assert!(line.chip_cells() < line.count_at, "{what}");
                    }
                    assert!(line.button || line.count.is_empty(), "{what}");
                    for cell in cells(&line, false) {
                        assert!(usize::from(cell.x) < room, "{what}");
                    }
                    // Nor is that different for how long a word takes: it is there
                    // where there is room, and moves nothing else.
                    for delay in [4, 28, 120, 999, 1200, 12_000, u32::MAX] {
                        let with = super::line(name, sessions, Some(delay), cols, words);
                        assert_eq!((&with.chip, &with.count), (&line.chip, &line.count));
                        assert_eq!((with.count_at, with.button), (line.count_at, line.button));
                        assert!(with.chip_cells() + 2 <= with.said_at() || with.delay.is_empty());
                        assert!(with.delay.len() <= 6, "{what}: {}", with.delay);
                        let mut taken: Vec<u16> = cells(&with, false).iter().map(|c| c.x).collect();
                        taken.sort_unstable();
                        assert!(taken.windows(2).all(|two| two[0] < two[1]), "{what}");
                        assert!(taken.iter().all(|x| usize::from(*x) < room), "{what}");
                    }
                }
            }
        }
    }

    #[test]
    fn how_long_a_word_takes_is_said_before_the_count_and_goes_before_the_name_is_cut() {
        let said = |line: &Line| {
            let mut text = vec![' '; 40];
            for cell in cells(line, false) {
                if let CellText::Char(c) = cell.text {
                    text[usize::from(cell.x)] = c;
                }
            }
            text.into_iter().collect::<String>().trim_end().to_owned()
        };
        // In a stack as wide as it is by itself, beside the number.
        let usual = line("mini", 3, Some(28), 21, false);
        assert_eq!(said(&usual), " mini    28 ms · 3");
        assert_eq!((usual.said_at(), usual.slow), (9, false));
        // With a longer name, closer to it.
        assert_eq!(
            said(&line("studio", 3, Some(28), 21, false)),
            " studio     28ms·3"
        );
        assert_eq!(
            said(&line("studio", 3, Some(120), 21, false)),
            " studio    120ms·3"
        );
        assert_eq!(
            said(&line("studio", 3, Some(28), 22, false)),
            " studio   28 ms · 3"
        );
        // Wider, beside the words, which leave room for it known or not.
        assert!(has_words("mini", 3, 31) && !has_words("mini", 3, 30));
        let wide = line("mini", 3, Some(120), 31, true);
        assert_eq!(said(&wide), " mini    120 ms · 3 sessions");
        assert_eq!(line("mini", 3, None, 31, true).count, "3 sessions");
        // Narrower, it goes and the rest is as it was.
        assert_eq!(
            said(&line("mini", 3, Some(28), 17, false)),
            " mini   28ms·3"
        );
        assert_eq!(said(&line("mini", 3, Some(28), 16, false)), " mini       3");
        for (ms, words) in [
            (1, "1 ms"),
            (999, "999 ms"),
            (1000, "1.0 s"),
            (1249, "1.2 s"),
            (9949, "9.9 s"),
            (9950, "10 s"),
            (12_345, "12 s"),
        ] {
            assert_eq!(delay_words(ms), words);
        }
        // In amber from where it is felt.
        let color = |ms: u32| {
            let line = line("mini", 3, Some(ms), 22, false);
            let at = line.said_at() as u16;
            let cells = cells(&line, false);
            cells.iter().find(|cell| cell.x == at).map(|cell| cell.fg)
        };
        assert_eq!(color(SLOW - 1), Some(TITLE_COLOR));
        assert_eq!(color(SLOW), Some(CHIP_OFFLINE));
    }

    #[test]
    fn the_chip_is_blue_and_amber_while_a_connection_is_down() {
        let line = line("mini", 2, None, 33, true);
        let chip = |down: bool| -> Vec<Option<[u8; 3]>> {
            cells(&line, down).iter().map(|cell| cell.bg).collect()
        };
        let (up, down) = (chip(false), chip(true));
        assert_eq!(up.iter().filter(|bg| **bg == Some(CHIP_REMOTE)).count(), 6);
        assert_eq!(
            down.iter().filter(|bg| **bg == Some(CHIP_OFFLINE)).count(),
            6
        );
        // The count is not on the chip.
        assert_eq!(
            up.iter().filter(|bg| bg.is_none()).count(),
            "2sessions".len()
        );
        let said: String = cells(&line, false)
            .iter()
            .filter_map(|cell| match cell.text {
                CellText::Char(c) => Some(c),
                _ => None,
            })
            .collect();
        assert_eq!(said, "mini2sessions");
    }

    #[test]
    fn one_folder_on_one_listed_machine_is_one_project() {
        let on = |name: &str, host: &str, dir: &str| ProjectKey {
            machine: Some(Machine {
                name: name.to_owned(),
                host: host.to_owned(),
            }),
            dir: dir.to_owned(),
        };
        // The machine was "mini" when the first sessions were opened, and
        // has been called "macmini" in the settings since (where it is
        // reached is the same). One more was opened after that, and one
        // has the place written in other letters.
        let now = Machine {
            name: "macmini".to_owned(),
            host: "mini.example".to_owned(),
        };
        let listed = vec![now.clone(), machine("studio")];
        let stack = vec![
            (1, on("mini", "mini.example", "~/work/billing-api")),
            (2, on("mini", "mini.example", "~/work/docs-site")),
            (3, on("macmini", "mini.example", "~/work/billing-api")),
            (4, on("mini", "MINI.Example", "~/work/billing-api")),
            (5, key(Some("studio"), "~/work/billing-api")),
        ];
        let groups = grouped(stack.clone(), None, &listed);
        assert_eq!(
            shown(&groups),
            [
                "1:~/work/billing-api:1,3,4",
                "1:~/work/docs-site:2",
                "2:~/work/billing-api:5"
            ]
        );
        // Each is on the machine as it is listed now: one heading for
        // the folder, under one line for the machine, and what its "+"
        // starts is started there.
        assert!(
            groups[..2]
                .iter()
                .all(|g| g.key.machine.as_ref() == Some(&now))
        );
        let (rows, _) = rows(&groups);
        let machines = rows
            .iter()
            .filter(|row| matches!(row.key, HeadingKey::Machine(_)));
        assert_eq!(machines.count(), 2);
        assert_eq!(rows.len(), 5);
        // The sessions opened before are called by the new name, and
        // keep where they are reached as it was written for them.
        let names: Vec<Option<&str>> = stack
            .iter()
            .map(|(_, key)| called_now(key.machine.as_ref().unwrap(), &[], &listed))
            .collect();
        assert_eq!(
            names,
            [
                Some("macmini"),
                Some("macmini"),
                None,
                Some("macmini"),
                None
            ]
        );
        // Put in order again once they are, nothing changes.
        let followed: Vec<(SessionId, ProjectKey)> = stack
            .into_iter()
            .map(|(id, mut key)| {
                let machine = key.machine.as_mut().unwrap();
                if let Some(name) = called_now(machine, &[], &listed) {
                    machine.name = name.to_owned();
                }
                (id, key)
            })
            .collect();
        assert_eq!(grouped(followed, None, &listed), groups);
        // A machine pointed somewhere else in the settings (the same
        // name, another place) is that machine still, and its folder is
        // one project; the sessions open on it stay where they were
        // started, and are not renamed.
        let moved = vec![
            (1, on("studio", "10.0.0.9", "~/q")),
            (2, key(Some("studio"), "~/q")),
        ];
        let groups = grouped(moved.clone(), None, &listed);
        assert_eq!(shown(&groups), ["2:~/q:1,2"]);
        assert_eq!(
            called_now(moved[0].1.machine.as_ref().unwrap(), &[], &listed),
            None
        );
        // On a machine that is not listed, a folder is one project as
        // long as the machine is written the same.
        let attic = vec![
            (1, key(Some("attic"), "~/q")),
            (2, key(Some("attic"), "~/q")),
        ];
        assert_eq!(shown(&grouped(attic, None, &listed)), ["3:~/q:1,2"]);
    }

    #[test]
    fn the_stack_follows_the_list_of_machines_as_it_changes() {
        let sections = |listed: &[Machine]| -> Vec<String> {
            let groups = grouped(scattered(), None, listed);
            let (rows, _) = rows(&groups);
            rows.iter()
                .filter_map(|row| match &row.key {
                    HeadingKey::Machine(machine) => Some(format!(
                        "{}{}",
                        machine.name,
                        if has_button(machine, listed) { "+" } else { "" }
                    )),
                    HeadingKey::Project(_) => None,
                })
                .collect()
        };
        assert_eq!(sections(&listed()), ["mini+", "studio+"]);
        // Listed the other way round.
        assert_eq!(
            sections(&[machine("studio"), machine("mini")]),
            ["studio+", "mini+"]
        );
        // One taken off the list: after the listed ones, and with no
        // button. Put back, it is as it was.
        assert_eq!(sections(&[machine("studio")]), ["studio+", "mini"]);
        assert_eq!(sections(&[]), ["mini", "studio"]);
        assert_eq!(sections(&listed()), ["mini+", "studio+"]);
        // Given another name, or written in other letters: the same
        // machine, by the name it has now.
        let renamed = Machine {
            name: "macmini".to_owned(),
            host: "MINI.example".to_owned(),
        };
        assert_eq!(
            sections(&[renamed, machine("studio")]),
            ["macmini+", "studio+"]
        );
    }

    #[test]
    fn the_headings_are_one_for_each_project_and_one_before_each_machines() {
        // storefront 1,6 · ios-app 3 | mini: billing-api 2,8 · docs-site 5
        // | studio: search-indexer 4 · ml-pipeline 7
        let groups = grouped(scattered(), None, &listed());
        let (rows, placed) = rows(&groups);
        let kinds: Vec<String> = rows
            .iter()
            .map(|row| match &row.key {
                HeadingKey::Project(key) => key.name(1),
                HeadingKey::Machine(machine) => format!("[{}]", machine.name),
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "storefront",
                "ios-app",
                "[mini]",
                "billing-api",
                "docs-site",
                "[studio]",
                "search-indexer",
                "ml-pipeline"
            ]
        );
        // A machine's line has no previews of its own, and says how
        // many sessions are under it; a project's has its sessions.
        let previews: Vec<usize> = rows.iter().map(|row| row.previews).collect();
        assert_eq!(previews, [2, 1, 0, 2, 1, 0, 1, 1]);
        assert_eq!(rows[2].sessions, [2, 8, 5]);
        assert_eq!(rows[5].sessions, [4, 7]);
        assert_eq!(rows[3].sessions, [2, 8]);
        // Each entry of the stack (1,6,3 | 2,8,5 | 4,7): its section, and
        // the topmost heading that is its own, which is its machine's
        // for the first project under that.
        let at: Vec<(usize, usize, bool)> = placed
            .iter()
            .map(|placed| (placed.section, placed.heading, placed.first))
            .collect();
        assert_eq!(
            at,
            [
                (0, 0, true),
                (0, 0, false),
                (0, 1, true),
                (1, 2, true),
                (1, 2, false),
                (1, 4, true),
                (2, 5, true),
                (2, 7, true)
            ]
        );
        assert_eq!(placed.len(), 8);
        // With nothing on this Mac, a machine's line is the first thing
        // in the stack.
        let only = vec![
            (1, key(Some("studio"), "~/a")),
            (2, key(Some("mini"), "~/b")),
        ];
        let (rows, placed) = super::rows(&grouped(only, None, &listed()));
        assert!(matches!(&rows[0].key, HeadingKey::Machine(m) if m.name == "mini"));
        assert_eq!(rows.len(), 4);
        assert_eq!((placed[0].heading, placed[1].heading), (0, 2));
        // And with nothing anywhere there is nothing.
        let none: Vec<(SessionId, ProjectKey)> = Vec::new();
        assert_eq!(
            super::rows(&grouped(none, None, &listed())),
            (vec![], vec![])
        );
    }

    #[test]
    fn a_point_between_two_buttons_is_on_the_nearer() {
        // A machine's button, and the button of the first project under
        // it: 56 apart, each taken for pointed at 32 from its middle.
        let (machine, project) = (Vec2::new(400.0, 100.0), Vec2::new(400.0, 156.0));
        let reach = 32.0;
        let on_machine = |y: f32| on_button(Vec2::new(400.0, y), machine, reach, Some(project));
        let on_project = |y: f32| on_button(Vec2::new(400.0, y), project, reach, None);
        assert!(on_machine(100.0) && on_machine(70.0) && on_machine(127.0));
        // From the middle of the gap down, it is the project's, though
        // within the machine's reach.
        assert!(!on_machine(129.0) && on_project(129.0));
        assert!(!on_machine(132.0) && on_project(132.0));
        assert!(!on_machine(150.0) && on_project(150.0));
        // Each point is on one of them and no more.
        for y in 60..200 {
            let y = y as f32;
            assert!(!(on_machine(y) && on_project(y) && y > 128.0), "{y}");
            if (68.0..=188.0).contains(&y) {
                assert!(on_machine(y) || on_project(y), "{y}");
            }
        }
        // Out of reach, or off to the side, it is on neither; and a
        // button with none close under it is as it always was.
        assert!(!on_machine(60.0) && !on_project(190.0));
        assert!(!on_button(
            Vec2::new(360.0, 100.0),
            machine,
            reach,
            Some(project)
        ));
        assert!(on_button(Vec2::new(400.0, 131.0), machine, reach, None));
        let far = Some(Vec2::new(400.0, 400.0));
        assert!(on_button(Vec2::new(400.0, 131.0), machine, reach, far));
    }

    #[test]
    fn a_machines_line_is_amber_only_while_a_connection_is_really_down() {
        use LinkState::{Connected, Connecting, Reconnecting};
        // The line of a machine whose sessions have these connections:
        // the state of each, whether there is a problem with it, whether
        // the session is over, and whether it is being started again.
        // It is told by its cells, as they are drawn, and by its rule.
        type Of = (LinkState, bool, bool, bool);
        let amber = |sessions: &[Of]| {
            let down = is_down(sessions.iter().map(|&(state, problem, ended, restarting)| {
                Unlinked::on(Some((state, problem)), ended, restarting)
            }));
            let line = line("mini", sessions.len(), None, 39, true);
            let chip: Vec<_> = cells(&line, down)
                .into_iter()
                .filter_map(|cell| cell.bg)
                .collect();
            assert_eq!(chip.len(), line.chip_cells());
            assert!(chip.iter().all(|&bg| bg == color(down)));
            assert_ne!(color(true), color(false));
            chip[0] == CHIP_OFFLINE
        };
        let up = (Connected, false, false, false);
        assert!(!amber(&[up]) && !amber(&[up, up]));
        // A session being connected to for the first time has lost
        // nothing: a new one does not turn its machine's line amber.
        assert!(!amber(&[up, (Connecting, false, false, false)]));
        // One whose first try failed, or whose connection was lost, does,
        // wherever in the section it is and whatever the others do.
        for down in [
            (Connecting, true, false, false),
            (Reconnecting, false, false, false),
            (Reconnecting, true, false, false),
        ] {
            assert!(amber(&[down]) && amber(&[down, up, up]) && amber(&[up, up, down]));
            // Not one that is over, or was ended to be started again.
            let (state, problem, ..) = down;
            assert!(!amber(&[(state, problem, true, false), up]));
            assert!(!amber(&[(state, problem, false, true), up]));
        }
        // One that was found not to be running is connected to all the
        // same, with that for its problem.
        assert!(!amber(&[(Connected, true, false, false)]));
        // Nor does one with no connection at all.
        assert_eq!(Unlinked::on(None, false, false), None);
        assert!(!is_down([None, None]) && !is_down([]));
    }

    fn at(name: &str, host: &str) -> Machine {
        Machine {
            name: name.to_owned(),
            host: host.to_owned(),
        }
    }

    #[test]
    fn of_two_machines_at_one_place_a_session_follows_its_own() {
        let was = [at("mini", "h"), at("mini-b", "h"), at("studio", "s")];
        let now = |name: &str, listed: &[Machine]| {
            called_now(&at(name, "h"), &was, listed).map(str::to_owned)
        };
        let some = |name: &str| Some(name.to_owned());
        // Nothing changed, or only the order did.
        assert_eq!(now("mini", &was), None);
        assert_eq!(now("mini-b", &[at("mini-b", "h"), at("mini", "h")]), None);
        // The second renamed: its sessions are not the first's.
        let listed = [at("mini", "h"), at("mini-c", "H"), at("studio", "s")];
        assert_eq!(now("mini", &listed), None);
        assert_eq!(now("mini-b", &listed), some("mini-c"));
        // The first renamed, and both at once.
        let listed = [at("mini-a", "h"), at("mini-b", "h")];
        assert_eq!(now("mini", &listed), some("mini-a"));
        assert_eq!(now("mini-b", &listed), None);
        let listed = [at("one", "h"), at("studio", "s"), at("two", "h")];
        assert_eq!(now("mini", &listed), some("one"));
        assert_eq!(now("mini-b", &listed), some("two"));
        // Their names swapped: each session keeps its machine's name,
        // which is there still.
        let listed = [at("mini-b", "h"), at("mini", "h")];
        assert_eq!(now("mini", &listed), None);
        // One of them taken off the list: the other is the machine.
        assert_eq!(now("mini-b", &[at("mini", "h")]), some("mini"));
        // One taken off and the other renamed.
        assert_eq!(now("mini", &[at("one", "h")]), some("one"));
        assert_eq!(now("mini-b", &[at("one", "h")]), some("one"));
        // With nothing known of before, the first at the place.
        let mini = at("old", "h");
        assert_eq!(called_now(&mini, &[], &was), Some("mini"));
        // Another place, or another user there, is another machine.
        assert_eq!(called_now(&at("x", "me@h"), &was, &was), None);
        assert_eq!(
            called_now(&at("x", "Me@h"), &[], &[at("mini", "me@h")]),
            None
        );
    }

    #[test]
    fn a_remembered_session_is_looked_for_where_it_was_started_first() {
        // Each session as saved, in the last run's order, and what it is
        // looked for as: `name@place`, with `*` at another place than it
        // was started at.
        let found = |saved: &[(&str, &str)], listed: &[(&str, &str)]| -> Vec<String> {
            let list = |of: &[(&str, &str)]| -> Vec<Machine> {
                of.iter().map(|(name, host)| at(name, host)).collect()
            };
            let (saved, listed) = (list(saved), list(listed));
            saved
                .iter()
                .map(|machine| {
                    let (now, moved) = looked_for(machine, &saved, &listed);
                    assert_eq!(moved, !now.same_place(machine));
                    format!("{}@{}{}", now.name, now.host, if moved { "*" } else { "" })
                })
                .collect()
        };
        let both = [("mini", "m"), ("studio", "s")];
        // Nothing changed.
        assert_eq!(found(&both, &both), ["mini@m", "studio@s"]);
        // Renamed, and the old name given to another machine: the
        // session goes on where it runs, not where its old name points.
        assert_eq!(
            found(&[("mini", "m")], &[("old-mini", "m"), ("mini", "s")]),
            ["old-mini@m"]
        );
        // Two names swapped.
        assert_eq!(
            found(&both, &[("studio", "m"), ("mini", "s")]),
            ["studio@m", "mini@s"]
        );
        // Another address and nothing else: looked for there.
        assert_eq!(
            found(&both, &[("mini", "10.0.0.9"), ("studio", "s")]),
            ["mini@10.0.0.9*", "studio@s"]
        );
        // Another address and another name at once: nothing says that it
        // is the same machine, and the session is left as it was.
        assert_eq!(
            found(&both, &[("macmini", "10.0.0.9"), ("studio", "s")]),
            ["mini@m", "studio@s"]
        );
        // Taken off the list, alone or with all the others.
        assert_eq!(found(&both, &[("studio", "s")]), ["mini@m", "studio@s"]);
        assert_eq!(found(&both, &[]), ["mini@m", "studio@s"]);
        // Two entries at one place, the second renamed: told by the
        // first having sessions under the name it still has.
        assert_eq!(
            found(
                &[("mini", "m"), ("mini-b", "m")],
                &[("mini", "m"), ("mini-c", "m")]
            ),
            ["mini@m", "mini-c@m"]
        );
        // One of the two pointed somewhere else: the place comes first,
        // and the other is still there.
        assert_eq!(
            found(
                &[("mini", "m"), ("mini-b", "m")],
                &[("mini", "m"), ("mini-b", "s")]
            ),
            ["mini@m", "mini@m"]
        );
        // Two entries of one name: the one at the place, and with
        // neither there no guess at which.
        let twice = [("mini", "s"), ("mini", "m")];
        assert_eq!(found(&[("mini", "m")], &twice), ["mini@m"]);
        assert_eq!(found(&[("mini", "x")], &twice), ["mini@x"]);
        // The place written in other letters is that place, and is left
        // as the session has it. The user's name is not written so.
        assert_eq!(
            found(&[("mini", "me@Mini")], &[("mini", "me@mini")]),
            ["mini@me@Mini"]
        );
        assert_eq!(
            found(&[("mini", "me@Mini")], &[("macmini", "me@mini")]),
            ["macmini@me@Mini"]
        );
        assert_eq!(
            found(&[("mini", "me@mini")], &[("mini", "Me@mini")]),
            ["mini@Me@mini*"]
        );
        // A name in other letters is another name.
        assert_eq!(found(&[("mini", "m")], &[("Mini", "s")]), ["mini@m"]);
    }

    #[test]
    fn a_machine_has_the_sessions_of_its_section_open() {
        let listed = [at("mini", "MINI"), at("mini-b", "mini"), at("studio", "s")];
        let open = [
            at("mini", "mini"),
            at("mini-b", "Mini"),
            // (Opened before either had the name it has.)
            at("older", "mini"),
            at("studio", "s"),
            // Started at an address the studio no longer has, and on a
            // machine that is not listed.
            at("studio", "elsewhere"),
            at("attic", "attic"),
        ];
        assert_eq!(open_on(&open, &listed), [2, 1, 1]);
        assert_eq!(open_on(&open, &[]), [0; 0]);
        assert_eq!(open_on(&[], &listed), [0, 0, 0]);
    }

    #[test]
    fn a_held_preview_is_never_out_of_sight() {
        // A stack seen from 100 to 700, previews 80 high, and 20 for a
        // label: a middle is in sight from 140 to 640.
        let clip = Some((100.0, 700.0));
        let held =
            |first: (f32, bool), last: (f32, bool)| held_between(first, last, 40.0, clip, 20.0);
        // All of its section in sight: as far as its places go, and half
        // a preview past those at the ends of the stack.
        assert_eq!(held((200.0, false), (400.0, false)), (200.0, 400.0));
        assert_eq!(held((200.0, true), (400.0, false)), (160.0, 400.0));
        assert_eq!(held((200.0, false), (400.0, true)), (200.0, 440.0));
        // Going on past either edge, or both: to the edge.
        assert_eq!(held((-300.0, false), (400.0, false)), (140.0, 400.0));
        assert_eq!(held((200.0, false), (900.0, false)), (200.0, 640.0));
        assert_eq!(held((-300.0, true), (900.0, true)), (140.0, 640.0));
        // Scrolled away from it altogether: at the edge it is past,
        // below or above.
        assert_eq!(held((900.0, false), (1200.0, true)), (640.0, 640.0));
        assert_eq!(held((-900.0, true), (-300.0, false)), (140.0, 140.0));
        // Wherever the stack is scrolled, it is in sight.
        for scrolled in (-3000..3000).step_by(37) {
            let first = 50.0 - scrolled as f32;
            for length in [0.0, 200.0, 2000.0] {
                let (top, bottom) = held((first, false), (first + length, true));
                assert!(
                    140.0 <= top && top <= bottom && bottom <= 640.0,
                    "{scrolled}"
                );
            }
        }
        // A view too low for a preview and its label shows the top.
        let low = held_between(
            (900.0, false),
            (950.0, false),
            40.0,
            Some((100.0, 150.0)),
            20.0,
        );
        assert_eq!(low, (140.0, 140.0));
        // A stack seen whole keeps nothing back.
        let whole = held_between((60.0, true), (900.0, true), 40.0, None, 20.0);
        assert_eq!(whole, (20.0, 940.0));
    }

    #[test]
    fn a_stack_is_dragged_to_where_the_ends_of_the_section_are_seen() {
        // Seen from 100 to 700, with 10 kept clear. The section goes
        // from 900 to 2000 in the stack: its first place is at the top
        // of what is seen when that is scrolled 790 far, and its last at
        // the foot at 1310.
        let (first, last) = scroll_bounds(900.0, 2000.0, (100.0, 700.0), 10.0);
        assert_eq!((first, last), (790.0, 1310.0));
        // (Which is where `drag_scrolled` stops, from either side.)
        assert_eq!(drag_scrolled(1300.0, 50.0, first, last), 1310.0);
        assert_eq!(drag_scrolled(800.0, -50.0, first, last), 790.0);
        // One at the top of the stack is seen before it is scrolled at
        // all, and one shorter than the view from further up than down.
        let (first, last) = scroll_bounds(100.0, 300.0, (100.0, 700.0), 10.0);
        assert!(first < 0.0 && last < first);
        assert_eq!(drag_scrolled(0.0, -50.0, first.max(0.0), last), 0.0);
        assert_eq!(drag_scrolled(0.0, 50.0, first, last), 0.0);
    }

    #[test]
    fn a_name_in_wide_letters_keeps_to_the_narrowest_lines() {
        let said = |name: &str, cols: usize| {
            let line = line(name, 2, None, cols, true);
            (line.chip, line.count, line.button)
        };
        let s = |chip: &str, count: &str, button: bool| (chip.to_owned(), count.to_owned(), button);
        // Six cells of name and the chip's two: whole from thirteen
        // cells, with the number; the words want thirty-three.
        assert_eq!(said("工作站", 33), s(" 工作站 ", "2 sessions", true));
        assert_eq!(said("工作站", 32), s(" 工作站 ", "2", true));
        assert_eq!(said("工作站", 13), s(" 工作站 ", "2", true));
        // Then the name is cut, at a whole letter, never through one.
        assert_eq!(said("工作站", 12), s(" 工作… ", "2", true));
        assert_eq!(said("工作站", 11), s(" 工… ", "2", true));
        assert_eq!(said("工作站", 10), s(" 工… ", "2", true));
        // Then the count goes, and then the button; the name is last.
        assert_eq!(said("工作站", 9), s(" 工… ", "", true));
        assert_eq!(said("工作站", 8), s(" 工… ", "", true));
        assert_eq!(said("工作站", 7), s(" 工作… ", "", false));
        assert_eq!(said("工作站", 5), s(" 工… ", "", false));
        // In the four cells a line has at the least, its first letter.
        assert_eq!(said("工作站", 4), s(" 工…", "", false));
        assert_eq!(said("mini", 4), s(" m… ", "", false));
        assert_eq!(said("m", 4), s(" m ", "", false));
        // (The app never has fewer: with no room for a letter, the
        // button is what is left.)
        assert_eq!(said("工作站", 3), s("", "", true));
        // The same holds of a mixed name, and nothing is ever put past
        // the cells there are.
        for cols in 4..30 {
            for name in ["工作站", "mac工作站", "机", "ｗｉｄｅ", "a机b"] {
                let line = line(name, 12, None, cols, true);
                let room = if line.button { cols - 3 } else { cols };
                assert!(!line.chip.is_empty(), "{name} in {cols}");
                assert!(line.chip_cells() <= room, "{name} in {cols}");
                let last = cells(&line, false)
                    .iter()
                    .map(|cell| {
                        usize::from(cell.x) + usize::from(cell.flags & cell_flags::WIDE != 0)
                    })
                    .max();
                assert!(last.is_some_and(|last| last < room), "{name} in {cols}");
            }
        }
    }

    #[test]
    fn a_stack_is_dragged_along_no_further_than_the_section_goes() {
        // The places of each section, among the places of the stack.
        let sections = [0, 0, 0, 1, 1, 1, 2, 2];
        assert_eq!(span(&sections, 0), Some((0, 2)));
        assert_eq!(span(&sections, 1), Some((3, 5)));
        assert_eq!(span(&sections, 2), Some((6, 7)));
        assert_eq!(span(&sections, 3), None);
        // Held at the foot of a stack scrolled 120 far, whose section's
        // last place is in full view at 200: taken along to there, and
        // no further, however long it is held.
        let (first, last) = (40.0, 200.0);
        assert_eq!(drag_scrolled(120.0, 30.0, first, last), 150.0);
        assert_eq!(drag_scrolled(190.0, 30.0, first, last), 200.0);
        assert_eq!(drag_scrolled(200.0, 30.0, first, last), 200.0);
        // Held at the top: back up to where its first place is in view.
        assert_eq!(drag_scrolled(120.0, -30.0, first, last), 90.0);
        assert_eq!(drag_scrolled(50.0, -30.0, first, last), 40.0);
        assert_eq!(drag_scrolled(40.0, -30.0, first, last), 40.0);
        // Scrolled past them already (by hand, before it was picked up),
        // it is not taken further that way, nor pulled back.
        assert_eq!(drag_scrolled(260.0, 30.0, first, last), 260.0);
        assert_eq!(drag_scrolled(10.0, -30.0, first, last), 10.0);
        // Held still, the stack is too.
        assert_eq!(drag_scrolled(120.0, 0.0, first, last), 120.0);
    }
}
