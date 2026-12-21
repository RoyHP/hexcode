//! The machines' sections of the side stack.
//!
//! This Mac's projects come first, each under its heading, with nothing
//! over them all. After them every other machine that has sessions has a
//! section of its own, in the order the machines are listed in (the
//! config's, which is the machines view's); a machine that is not listed
//! any more comes after those that are, in the order they were opened. A
//! section starts with a line of its own: the machine's name on its chip
//! (amber while a connection to it is down), a thin rule, how many
//! sessions it has, and a button that opens the new-session panel on that
//! machine (a machine that is not listed any more has no such button).
//! Under it are that machine's projects, each under its heading as on
//! this Mac, which no longer needs to name the machine.
//!
//! The stack itself is one list of sessions, as it was, and nothing more
//! is remembered between runs: the sections are worked out from the list
//! each time it is put in order (`grouped`). So a list saved before there
//! were sections is sorted into them as it is read, each project keeping
//! its place among those of its machine, and a list saved now is to an
//! older version what its own always were.
//!
//! A project, and a session within its project, can be dragged to another
//! place in its own section and to none outside it (`nearest_allowed`).
//! The sections themselves stay where the list of machines has them.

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

/// Where a machine is among those listed. A session may have been opened
/// before its machine was renamed, or given another address: it belongs
/// to that machine still. (By where it is before by what it is called,
/// as a project's star goes: see `Workspace::favorite_of`.)
fn listed_at(machine: &Machine, listed: &[Machine]) -> Option<usize> {
    listed
        .iter()
        .position(|m| m == machine)
        .or_else(|| listed.iter().position(|m| m.host == machine.host))
        .or_else(|| listed.iter().position(|m| m.name == machine.name))
}

/// The stack, put in order: `stack` is each session with its project, as
/// they are now, and `listed` the machines in the order of the config.
/// Sessions of one project are together, in the order they were in;
/// projects of one machine are together, in the order of their first
/// sessions (of `lead`, for the project it is in: the session being
/// dragged takes its project with it); this Mac's come first, then each
/// listed machine's, then those of machines that are not listed, in the
/// order of their first sessions.
pub(super) fn grouped(
    stack: impl IntoIterator<Item = (SessionId, ProjectKey)>,
    lead: Option<SessionId>,
    listed: &[Machine],
) -> Vec<Group> {
    let mut groups: Vec<(ProjectKey, Vec<SessionId>, usize)> = Vec::new();
    for (place, (id, key)) in stack.into_iter().enumerate() {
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
            && listed_at(machine, listed).is_none()
            && !unlisted.contains(&machine)
        {
            unlisted.push(machine);
        }
    }
    let section = |key: &ProjectKey| match &key.machine {
        None => 0,
        Some(machine) => match listed_at(machine, listed) {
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

/// The machine a section is of, given the first project in it: the one
/// listed, by the name it has now, or the project's own.
pub(super) fn machine_of(group: &Group, listed: &[Machine]) -> Option<Machine> {
    let at = group.section.checked_sub(1)?;
    listed.get(at).or(group.key.machine.as_ref()).cloned()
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
}

impl Line {
    /// How many cells the chip takes.
    pub fn chip_cells(&self) -> usize {
        cells_of(&self.chip)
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

/// Whether a machine's line has room for the count of its sessions in
/// words, in `cols` cells.
pub(super) fn has_words(name: &str, sessions: usize, cols: usize) -> bool {
    let room = cols.saturating_sub(HEADING_BUTTON_CELLS);
    cells_of(name) + 2 + RULE_CELLS + count_words(sessions).len() <= room
}

/// A machine's line in `cols` cells, the last of which are its button's.
/// The count is at the end, before the button, and the rule (which is
/// not made of cells) is drawn between the two. As the stack narrows,
/// the count is said as a number alone, then the name is cut short, and
/// then the count goes. `words` is whether the count may be said in
/// words: the machines' lines in one stack say it alike, so it is, when
/// every one of them has the room.
pub(super) fn line(name: &str, sessions: usize, cols: usize, words: bool) -> Line {
    let room = cols.saturating_sub(HEADING_BUTTON_CELLS);
    let whole = cells_of(name) + 2;
    let number = sessions.to_string();
    let (chip, count) = if words && has_words(name, sessions, cols) {
        (chip(name, whole), count_words(sessions))
    } else if whole + 1 + number.len() <= room {
        (chip(name, whole), number)
    } else if let Some(cut) = chip(name, room.saturating_sub(1 + number.len())) {
        (Some(cut), number)
    } else {
        (chip(name, room), String::new())
    };
    Line {
        chip: chip.unwrap_or_default(),
        count_at: room - count.len().min(room),
        count,
    }
}

/// The cells of a machine's line: the chip in the colour of the machine's
/// chips everywhere (amber while a connection to it is `down`), and the
/// count in the colour of what is said quietly.
pub(super) fn cells(line: &Line, down: bool) -> Vec<Cell> {
    let color = if down { CHIP_OFFLINE } else { CHIP_REMOTE };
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
    for (at, c) in line.count.chars().enumerate() {
        if c != ' ' {
            cells.push(Cell {
                x: (line.count_at + at) as u16,
                text: CellText::Char(c),
                fg: TITLE_COLOR,
                bg: None,
                flags: 0,
                underline: UnderlineStyle::None,
                underline_color: TITLE_COLOR,
            });
        }
    }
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
        assert_eq!(machine_of(&groups[0], &listed()), None);
        assert_eq!(machine_of(&groups[1], &listed()), Some(machine("studio")));
        assert_eq!(machine_of(&groups[2], &listed()), Some(machine("attic")));
        assert_eq!(machine_of(&groups[4], &listed()), Some(machine("cellar")));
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
        assert_eq!(machine_of(&groups[0], &listed()), Some(machine("mini")));
        assert_eq!(machine_of(&groups[2], &listed()), Some(machine("studio")));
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
        let wide = line("mini", 3, 24, true);
        assert_eq!(
            (wide.chip.as_str(), wide.count.as_str()),
            (" mini ", "3 sessions")
        );
        assert_eq!(wide.count_at, 24 - HEADING_BUTTON_CELLS - 10);
        assert_eq!(line("mini", 1, 24, true).count, "1 session");
        // No room for the words and a rule: the number.
        let narrow = line("mini", 3, 17, true);
        assert_eq!(
            (narrow.chip.as_str(), narrow.count.as_str()),
            (" mini ", "3")
        );
        assert_eq!(narrow.count_at, 13);
        assert_eq!(line("studio", 4, 13, true).count, "4");
        assert_eq!(line("studio", 12, 14, true).count, "12");
        // The words fit exactly, with the least rule there is.
        assert_eq!(
            line("mini", 3, 6 + RULE_CELLS + 10 + 3, true).count,
            "3 sessions"
        );
        assert_eq!(line("mini", 3, 6 + RULE_CELLS + 10 + 2, true).count, "3");
        assert!(has_words("mini", 3, 6 + RULE_CELLS + 10 + 3));
        assert!(!has_words("mini", 3, 6 + RULE_CELLS + 10 + 2));
        // Where another machine's line has no room for the words, this
        // one says the number too: they say it alike.
        let alike = line("mini", 3, 24, false);
        assert_eq!((alike.chip.as_str(), alike.count.as_str()), (" mini ", "3"));
        assert_eq!(alike.count_at, 24 - HEADING_BUTTON_CELLS - 1);
        // A name too long for the line is cut short, and the number
        // stays; in no room at all, the name is what is left.
        let long = line("build-server-two", 2, 14, true);
        assert_eq!(
            (long.chip.as_str(), long.count.as_str()),
            (" build-… ", "2")
        );
        assert_eq!(long.chip_cells() + 1 + long.count.len(), 11);
        let small = line("mini", 2, 8, true);
        assert_eq!((small.chip.as_str(), small.count.as_str()), (" mi… ", ""));
        let least = line("build-server-two", 2, 6, true);
        assert_eq!((least.chip.as_str(), least.count.as_str()), ("", ""));
        // Nothing is ever put past the cells the line has, or over the
        // button's, and the count never touches the chip.
        for cols in 0..40 {
            for name in ["m", "mini", "studio", "build-server-two", "机器"] {
                for (sessions, words) in [(1, true), (9, false), (10, true), (123, true)] {
                    let line = line(name, sessions, cols, words);
                    let room = cols.saturating_sub(HEADING_BUTTON_CELLS);
                    let what = format!("{name} {sessions} in {cols}");
                    assert!(line.chip_cells() <= room, "{what}");
                    assert_eq!(line.count_at + line.count.len(), room, "{what}");
                    if !line.count.is_empty() {
                        assert!(line.chip_cells() < line.count_at, "{what}");
                    }
                    for cell in cells(&line, false) {
                        assert!(usize::from(cell.x) < room, "{what}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_chip_is_blue_and_amber_while_a_connection_is_down() {
        let line = line("mini", 2, 24, true);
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
}
