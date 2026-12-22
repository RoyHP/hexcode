//! One folder is one project, however it is written.
//!
//! A Mac's disk takes `~/WORK` and `~/work` for one folder, unless it was
//! made to tell capitals apart; and what a folder is called here comes from
//! several places: the settings, a favourite, what was typed, the list of
//! folders a machine gives, what Claude Code says of the session. So
//! wherever sessions are matched by their project (the headings of the
//! stack, the favourites, the project's files) the folder goes by one
//! name, the one that is given here (`Workspace::spelled`).
//!
//! The name is the disk's own, where that is known. For a folder on this
//! Mac the disk is asked, once; on another the session's own reports say
//! (`StatusInfo::capitals_apart`), from an agent that does. Until one has,
//! or for good with an older agent, two that differ in capitals only are
//! taken for one, as they are on nearly every Mac, and go by the name of
//! the one that was there first. Folders on a disk that is known to tell
//! them apart are as many as they are, and that is remembered between runs
//! (`SavedState::apart`): sorted as one for the moment it takes to hear so
//! again, the stack would lose its order.
//!
//! Nothing that is saved is rewritten by this. A favourite is found by
//! whichever way it was saved, and is taken out of the file as it is there.

use super::*;
use crate::{config::Favorite, dirs};

/// What is known of how a folder is written.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Spelled {
    /// It was seen written like this, and nothing more is known.
    Seen(String),
    /// Its disk has it so, whatever capitals it is asked for with.
    Disk(String),
    /// Its disk tells it from one with other capitals.
    Apart,
}

/// How the folders of projects are written, as far as is known: each by its
/// machine and by what all the ways of writing it come to.
#[derive(Debug, Default)]
pub(super) struct Spellings {
    known: Vec<(Option<Machine>, String, Spelled)>,
    /// The ways of writing a folder on this Mac that its disk has been
    /// asked about. (Each is asked about once: this goes on whenever the
    /// stack is put in order, and a disk may take its time.)
    asked: Vec<String>,
}

impl Spellings {
    fn find(&self, machine: Option<&Machine>, folded: &str) -> Option<&Spelled> {
        let mut known = self.known.iter();
        let found = known
            .find(|(on, dir, _)| dir == folded && remote::same_machine(on.as_ref(), machine))?;
        Some(&found.2)
    }

    fn note(&mut self, machine: Option<&Machine>, folded: String, how: Spelled) {
        let there = (self.known.iter_mut())
            .find(|(on, dir, _)| *dir == folded && remote::same_machine(on.as_ref(), machine));
        match there {
            Some(known) => known.2 = how,
            None => self.known.push((machine.cloned(), folded, how)),
        }
    }

    /// A project's folder is written like this. On this Mac its disk is
    /// asked about it: the first time, and the first time it is written
    /// otherwise than the disk had it, which it may have been renamed to
    /// since.
    pub(super) fn seen(&mut self, key: &ProjectKey) {
        let folded = dirs::folded(&key.dir);
        match self.find(key.machine.as_ref(), &folded) {
            Some(Spelled::Disk(name))
                if key.machine.is_none() && *name != key.dir && !self.asked.contains(&key.dir) => {}
            Some(_) => return,
            None => {}
        }
        let here = key.machine.is_none().then(|| expand_path(&key.dir));
        if here.is_some() {
            self.asked.push(key.dir.clone());
        }
        let how = here.and_then(|path| {
            Some(match dirs::tells_capitals_apart(&path)? {
                true => Spelled::Apart,
                false => Spelled::Disk(display_path(&dirs::as_spelled(&path))),
            })
        });
        let how = how.unwrap_or_else(|| Spelled::Seen(key.dir.clone()));
        self.note(key.machine.as_ref(), folded, how);
    }

    /// A session's own machine says that its project is written like this
    /// on the disk there, and whether that tells capitals apart. Returns
    /// whether it was not known to.
    pub(super) fn told(&mut self, key: &ProjectKey, apart: bool) -> bool {
        let how = match apart {
            true => Spelled::Apart,
            false => Spelled::Disk(key.dir.clone()),
        };
        let (on, folded) = (key.machine.as_ref(), dirs::folded(&key.dir));
        let new = apart && self.find(on, &folded) != Some(&how);
        self.note(on, folded, how);
        new
    }

    /// A folder by the one name it goes by here: a project's, or that of a
    /// worktree within one.
    pub(super) fn of(&self, key: ProjectKey) -> ProjectKey {
        let project = history::project_of(&key.dir);
        match self.find(key.machine.as_ref(), &dirs::folded(project)) {
            Some(Spelled::Seen(name) | Spelled::Disk(name)) => ProjectKey {
                dir: format!("{name}{}", &key.dir[project.len()..]),
                machine: key.machine,
            },
            Some(Spelled::Apart) | None => key,
        }
    }

    /// Whether two ways of writing a folder on a machine are known to be
    /// one folder, or known to be two; none where they may be either.
    fn one(&self, machine: Option<&Machine>, a: &str, b: &str) -> Option<bool> {
        if a == b {
            return Some(true);
        }
        let folded = dirs::folded(a);
        if folded != dirs::folded(b) {
            return Some(false);
        }
        match self.find(machine, &folded) {
            Some(Spelled::Disk(_)) => Some(true),
            Some(Spelled::Apart) => Some(false),
            Some(Spelled::Seen(_)) | None if machine.is_some() => None,
            _ => dirs::tells_capitals_apart(&expand_path(a)).map(|apart| !apart),
        }
    }

    /// The folders on other machines known to be on a disk that tells
    /// capitals apart, to be remembered: each machine's host, and the
    /// folder in any capitals.
    pub(super) fn apart(&self) -> Vec<(String, String)> {
        let apart = self.known.iter().filter(|(.., how)| *how == Spelled::Apart);
        apart
            .filter_map(|(on, dir, _)| Some((on.as_ref()?.host.clone(), dir.clone())))
            .collect()
    }

    /// What `apart` gave in the last run.
    pub(super) fn remember_apart(&mut self, known: &[(String, String)]) {
        for (host, dir) in known {
            let machine = Machine {
                name: host.clone(),
                host: host.clone(),
            };
            self.note(Some(&machine), dirs::folded(dir), Spelled::Apart);
        }
    }
}

/// Which projects are favourites: worked out once for each, and again when
/// the favourites, the machines, or what is known of the folders are others.
/// (It is asked for every frame, for every heading.)
#[derive(Default)]
pub(super) struct Stars {
    favorites: Vec<Favorite>,
    machines: Vec<Machine>,
    /// Each project, and whether it is one; none if it cannot be.
    known: Vec<(ProjectKey, Option<bool>)>,
}

impl Workspace {
    /// Whether a project is a favourite; none if it cannot be one.
    pub(super) fn is_starred(&self, project: &ProjectKey) -> Option<bool> {
        let config = &self.options.config;
        let mut stars = self.stars.borrow_mut();
        if stars.favorites != config.favorites || stars.machines != config.machines {
            *stars = Stars {
                favorites: config.favorites.clone(),
                machines: config.machines.clone(),
                known: Vec::new(),
            };
        }
        if let Some((_, starred)) = stars.known.iter().find(|(known, _)| known == project) {
            return *starred;
        }
        let like = |favorite| self.favorites_like(project.machine.as_ref(), &favorite);
        let starred = self
            .favorite_of(project)
            .map(|favorite| !like(favorite).is_empty());
        stars.known.push((project.clone(), starred));
        starred
    }

    /// A session's project, by the one name its folder goes by.
    pub(super) fn spelled(&self, slot: &Slot) -> ProjectKey {
        self.spellings.of(slot.project_key())
    }

    /// Take in how the projects of the sessions there are are written. The
    /// one that comes first in the stack was there first.
    pub(super) fn learn_spellings(&mut self) {
        self.stars.get_mut().known.clear();
        let mut parted = false;
        for &id in &self.stack {
            let Some(slot) = self.slots.iter().find(|slot| slot.session.id == id) else {
                continue;
            };
            let key = slot.project_key();
            match slot.status.capitals_apart {
                // (Its project as it was reported with that: what a session
                // is brought back with was not.)
                Some(apart) if slot.status.project.as_ref() == Some(&key.dir) => {
                    // (To be remembered: see `SavedState::apart`.)
                    parted |= self.spellings.told(&key, apart);
                }
                _ => self.spellings.seen(&key),
            }
        }
        self.state_dirty |= parted;
        // What was one heading is two after all, as the last run had it (one
        // from before that was remembered): its order is what it was.
        if parted && self.drag.is_none() {
            let was = |id: &SessionId| self.saved_order.iter().position(|saved| saved == id);
            let mut stack = std::mem::take(&mut self.stack);
            stack.sort_by_key(|id| was(id).unwrap_or(usize::MAX));
            self.stack = stack;
        }
    }

    /// The favourites that are the one `wanted` is, whichever way their
    /// folder was written when they were saved, and whether each is known
    /// to be: where that is not known two are taken for one, as the
    /// headings take them. `machine` is the machine it is on.
    pub(super) fn favorites_like(
        &self,
        machine: Option<&Machine>,
        wanted: &Favorite,
    ) -> Vec<(Favorite, bool)> {
        let saved = self.options.config.favorites.iter();
        let same_place = saved.filter(|saved| saved.machine == wanted.machine);
        same_place
            .filter_map(|saved| {
                let one = self.spellings.one(machine, &saved.dir, &wanted.dir);
                (one != Some(false)).then(|| (saved.clone(), one.is_some()))
            })
            .collect()
    }

    /// The favourites, for the new-session panel: a folder that was saved
    /// twice is there once, where that is known to be so.
    pub(super) fn favorites_once(&self) -> Vec<Favorite> {
        let mut once: Vec<Favorite> = Vec::new();
        for favorite in &self.options.config.favorites {
            let machine = favorite.machine.as_ref().and_then(|name| {
                let mut machines = self.options.config.machines.iter();
                machines.find(|machine| machine.name == *name)
            });
            let there = |other: &Favorite| {
                other.machine == favorite.machine
                    && self.spellings.one(machine, &other.dir, &favorite.dir) == Some(true)
            };
            if !once.iter().any(there) {
                once.push(favorite.clone());
            }
        }
        once
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mini() -> Machine {
        Machine {
            name: "mini".to_owned(),
            host: "dev@mini.local".to_owned(),
        }
    }

    fn key(machine: Option<Machine>, dir: &str) -> ProjectKey {
        ProjectKey {
            machine,
            dir: dir.to_owned(),
        }
    }

    #[test]
    fn a_folder_on_another_mac_goes_by_one_name_however_it_is_written() {
        let mut known = Spellings::default();
        let there = |dir: &str| key(Some(mini()), dir);
        known.seen(&there("~/WORK/billing-api"));
        known.seen(&there("~/work/billing-api"));
        // Nothing is known of the disk: they are one, by the first name.
        for dir in ["~/work/billing-api", "~/Work//Billing-API/"] {
            assert_eq!(known.of(there(dir)).dir, "~/WORK/billing-api");
        }
        // The Mac says how it has it: they are one by that name, and so is
        // a worktree within it.
        known.told(&there("~/work/billing-api"), false);
        known.seen(&there("~/WORK/billing-api"));
        assert_eq!(
            known.of(there("~/WORK/billing-api")).dir,
            "~/work/billing-api"
        );
        let tree = "/.claude/worktrees/Fix";
        assert_eq!(
            known.of(there(&format!("~/WORK/billing-api{tree}"))).dir,
            format!("~/work/billing-api{tree}")
        );
        // Another machine is another matter, and so is another folder.
        assert_eq!(known.of(there("~/WORK/web")).dir, "~/WORK/web");
        let studio = Machine {
            name: "studio".to_owned(),
            host: "studio".to_owned(),
        };
        let other = key(Some(studio), "~/WORK/billing-api");
        assert_eq!(known.of(other.clone()), other);
        // (The same machine under another name is the same.)
        let renamed = Machine {
            name: "small".to_owned(),
            host: "dev@MINI.local".to_owned(),
        };
        let renamed = known.of(key(Some(renamed), "~/WORK/billing-api"));
        assert_eq!(renamed.dir, "~/work/billing-api");
    }

    #[test]
    fn folders_a_disk_tells_apart_stay_as_many_as_they_are() {
        let mut known = Spellings::default();
        let there = |dir: &str| key(Some(mini()), dir);
        known.told(&there("~/Work/api"), true);
        known.seen(&there("~/work/api"));
        for dir in ["~/work/api", "~/Work/api"] {
            assert_eq!(known.of(there(dir)).dir, dir);
        }
        let on = mini();
        assert_eq!(
            known.one(Some(&on), "~/work/api", "~/Work/api"),
            Some(false)
        );
        // Remembered, it is known before the Mac has said so again.
        let mut again = Spellings::default();
        again.remember_apart(&known.apart());
        again.seen(&there("~/Work/api"));
        again.seen(&there("~/work/api"));
        assert_eq!(again.of(there("~/work/api")).dir, "~/work/api");
        assert_eq!(again.of(there("~/Work/api")).dir, "~/Work/api");
    }

    use crate::workspace::dictating::tests::{Alone, workspace};

    impl Workspace {
        /// A session in a folder on `mini`, as far as the workspace can tell.
        fn on_mini(&mut self, dir: &str) -> SessionId {
            let cat = vec!["/bin/cat".to_owned(), "-".to_owned()];
            let launch = Launch::Command {
                argv: cat,
                cwd: None,
            };
            let id = self.spawn(launch).unwrap();
            let slot = self.slot_mut(id).unwrap();
            slot.launch = Launch::Remote {
                machine: mini(),
                dir: dir.to_owned(),
                args: Vec::new(),
                shell: false,
            };
            slot.project = dir.to_owned();
            self.arrange();
            id
        }

        /// The headings over the projects on `mini`, each with how many
        /// sessions are under it and whether its star is a favourite's.
        fn on_mini_headed(&self) -> Vec<(String, usize, bool)> {
            let headings = self.headings.iter().enumerate();
            let mut headed: Vec<(String, usize, bool)> = headings
                .filter_map(|(at, heading)| {
                    let project = heading.project()?;
                    project.machine.as_ref()?;
                    let star = self.heading_star_params(at, true)?;
                    let sessions = heading.sessions.len();
                    Some((project.dir.clone(), sessions, star.icon == Icon::StarFilled))
                })
                .collect();
            headed.sort();
            headed
        }

        fn hears(&mut self, id: SessionId, project: &str, apart: Option<bool>) {
            let mut status = json!({
                "hook_event_name": "StatusLine", "session_id": "abc",
                "dir": project, "project": project,
            });
            if let Some(apart) = apart {
                status["capitals_apart"] = json!(apart);
            }
            let event = HookEvent::from_payload(id, status.to_string().as_bytes()).unwrap();
            self.apply_hook(&event);
            if self.slots.iter().any(|slot| slot.regroup) {
                self.arrange();
            }
        }
    }

    use serde_json::json;

    fn with_mini() -> Option<Alone> {
        let mut w = workspace()?;
        w.options.config.machines = vec![mini()];
        Some(w)
    }

    fn headed(all: &[(&str, usize, bool)]) -> Vec<(String, usize, bool)> {
        let owned = |(dir, n, star): &(&str, usize, bool)| ((*dir).to_owned(), *n, *star);
        all.iter().map(owned).collect()
    }

    #[test]
    fn sessions_of_one_folder_written_in_two_ways_are_under_one_heading_with_its_star() {
        let Some(mut w) = with_mini() else { return };
        let saved = Favorite::new(Some("mini"), "~/WORK/billing-api");
        w.options.config.favorites = vec![saved.clone(), Favorite::new(Some("mini"), "~/work/web")];
        let one = w.on_mini("~/WORK/billing-api");
        w.on_mini("~/work/web");
        let two = w.on_mini("~/work/billing-api");
        assert_eq!(
            w.on_mini_headed(),
            headed(&[("~/WORK/billing-api", 2, true), ("~/work/web", 1, true)])
        );
        // An agent that says nothing of it changes nothing.
        w.hears(one, "~/WORK/billing-api", None);
        assert_eq!(w.on_mini_headed()[0].1, 2);
        // One that does has the folder called what it is called there.
        w.hears(two, "~/work/billing-api", Some(false));
        assert_eq!(
            w.on_mini_headed()[0],
            ("~/work/billing-api".to_owned(), 2, true)
        );
        // The star takes away what was saved, as it was saved; and nothing
        // else.
        let at = (w.headings.iter())
            .position(|heading| heading.project().is_some_and(|p| p.dir.ends_with("-api")))
            .unwrap();
        w.toggle_favorite(at);
        assert_eq!(
            w.options.config.favorites,
            [Favorite::new(Some("mini"), "~/work/web")]
        );
        assert!(!w.on_mini_headed()[0].2);
        // Put back, it is there once, by its own name; and in the panel for
        // a new session once, however often it is in the file.
        w.toggle_favorite(at);
        assert_eq!(w.options.config.favorites.len(), 2);
        w.options.config.favorites.push(saved);
        assert_eq!(w.favorites_once().len(), 2);
        w.toggle_favorite(at);
        assert_eq!(w.options.config.favorites.len(), 1);
    }

    #[test]
    fn folders_that_differ_in_capitals_only_stay_two_where_the_disk_says_they_are() {
        let Some(mut w) = with_mini() else { return };
        w.options.config.favorites = vec![Favorite::new(Some("mini"), "~/Work/api")];
        let one = w.on_mini("~/Work/api");
        let two = w.on_mini("~/work/api");
        assert_eq!(w.on_mini_headed().len(), 1);
        w.hears(one, "~/Work/api", Some(true));
        w.hears(two, "~/work/api", Some(true));
        assert_eq!(
            w.on_mini_headed(),
            headed(&[("~/Work/api", 1, true), ("~/work/api", 1, false)])
        );
        // Which is remembered with the sessions.
        assert_eq!(
            w.spellings.apart(),
            [("dev@mini.local".to_owned(), "~/work/api".to_owned())]
        );
    }

    #[test]
    fn of_favourites_that_may_be_two_folders_one_is_taken_away_at_a_time() {
        let Some(mut w) = with_mini() else { return };
        let both = [
            Favorite::new(Some("mini"), "~/Work/api"),
            Favorite::new(Some("mini"), "~/work/api"),
        ];
        w.options.config.favorites = both.to_vec();
        // (Nothing is known of the disk, and both are in the panel.)
        assert_eq!(w.favorites_once().len(), 2);
        w.on_mini("~/WORK/api");
        let at = w.headings.len() - 1;
        w.toggle_favorite(at);
        assert_eq!(w.options.config.favorites, both[1..]);
        assert!(w.on_mini_headed()[0].2);
        w.toggle_favorite(at);
        assert!(w.options.config.favorites.is_empty());
        // The one that is written as the project is goes first.
        w.options.config.favorites =
            [&both[..], &[Favorite::new(Some("mini"), "~/WORK/api")]].concat();
        w.toggle_favorite(at);
        assert_eq!(w.options.config.favorites, both);
    }

    #[test]
    fn a_report_of_a_folder_the_session_is_not_in_any_more_says_nothing_of_the_one_it_is_in() {
        let Some(mut w) = with_mini() else { return };
        let one = w.on_mini("~/work/api");
        w.hears(one, "~/work/api", Some(false));
        // It goes on in another, as it was typed; the report is the last one
        // there was.
        w.slot_mut(one).unwrap().project = "~/WORK/web".to_owned();
        w.arrange();
        let folded = |dir: &str| dirs::folded(dir);
        let known = w
            .spellings
            .find(Some(&mini()), &folded("~/work/web"))
            .cloned();
        assert_eq!(known, Some(Spelled::Seen("~/WORK/web".to_owned())));
        let known = w
            .spellings
            .find(Some(&mini()), &folded("~/work/api"))
            .cloned();
        assert_eq!(known, Some(Spelled::Disk("~/work/api".to_owned())));
    }

    #[test]
    fn a_folder_here_that_is_renamed_in_its_capitals_has_its_new_name_over_its_sessions() {
        let Some(mut w) = workspace() else { return };
        let base = std::env::temp_dir().join(format!("hexcode-renamed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("work")).unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        let is_apart = dirs::tells_capitals_apart(&base) == Some(true);
        let in_it = |w: &mut Workspace, name: &str| {
            let cat = vec!["/bin/cat".to_owned(), "-".to_owned()];
            let launch = Launch::Command {
                argv: cat,
                cwd: None,
            };
            let id = w.spawn(launch).unwrap();
            w.slot_mut(id).unwrap().project = display_path(&base.join(name));
            w.arrange();
            id
        };
        let one = in_it(&mut w, "work");
        std::fs::rename(base.join("work"), base.join("Work")).unwrap();
        let two = in_it(&mut w, "Work");
        let named = |w: &Workspace, id| w.project_of(w.slot(id).unwrap()).dir;
        if !is_apart {
            let now = display_path(&base.join("Work"));
            assert_eq!((named(&w, one), named(&w, two)), (now.clone(), now));
        }
        // However often the stack is put in order, the disk is asked about
        // each way of writing it once.
        let asked = w.spellings.asked.clone();
        for _ in 0..3 {
            w.arrange();
        }
        assert_eq!(w.spellings.asked, asked);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_star_is_worked_out_again_when_anything_it_goes_by_has_changed() {
        let Some(mut w) = with_mini() else { return };
        w.on_mini("~/work/api");
        let starred = |w: &Workspace| w.on_mini_headed()[0].2;
        assert!(!starred(&w));
        w.options.config.favorites = vec![Favorite::new(Some("mini"), "~/WORK/api")];
        assert!(starred(&w));
        // Asked for over and over it is what it was, and nothing is worked
        // out for it.
        let known = w.stars.borrow().known.len();
        (0..100).for_each(|_| assert!(starred(&w)));
        assert_eq!(w.stars.borrow().known.len(), known);
        // The machine has another name; and then the folder is known to be
        // another's.
        w.options.config.machines[0].name = "small".to_owned();
        w.arrange();
        assert!(!starred(&w));
        w.options.config.machines = vec![mini()];
        w.arrange();
        assert!(starred(&w));
        let id = *w.stack.last().unwrap();
        w.hears(id, "~/work/api", Some(true));
        assert!(!starred(&w));
    }

    /// The projects on `mini` as the stack has them.
    fn order(w: &Workspace) -> Vec<String> {
        let headings = w.headings.iter().filter_map(Heading::project);
        let there = headings.filter(|project| project.machine.is_some());
        there.map(|project| project.dir.clone()).collect()
    }

    /// A run that remembers its sessions in a folder.
    fn remembering(mut w: Alone, dir: &std::path::Path) -> Alone {
        w.options.state_dir = Some(dir.to_owned());
        w.owner = state::Ownership::claim(dir);
        assert!(w.sessions_file().is_some());
        w
    }

    /// The app quits, and the next run brings back what was open: `change`
    /// what was written meanwhile.
    fn restarted(
        mut w: Alone,
        dir: &std::path::Path,
        change: impl Fn(&mut serde_json::Value),
    ) -> Alone {
        let file = w.sessions_file().unwrap();
        w.state_dirty = true;
        drop(w);
        let mut said = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        change(&mut said);
        std::fs::write(&file, said.to_string()).unwrap();
        let mut w = remembering(with_mini().unwrap(), dir);
        w.restore(false);
        w
    }

    #[test]
    fn folders_known_to_be_two_are_still_two_in_the_next_run_and_in_their_order() {
        let dirs = ["~/Work/api", "~/work/web", "~/work/api"];
        let open = |w: &mut Workspace| {
            for dir in dirs {
                let id = w.on_mini(dir);
                w.hears(id, dir, Some(true));
                // (At the end: it is put in as one of this Mac's.)
                let last = w.stack.len() - 1;
                let at = w.stack.iter().position(|other| *other == id).unwrap();
                w.stack[at..=last].rotate_left(1);
                w.arrange();
            }
        };
        let there = |w: &Workspace, dir: &str| {
            let mut there = w.slots.iter().filter(|slot| slot.project == dir);
            there.next().map(|slot| slot.session.id).unwrap()
        };
        let Some(mut w) = with_mini() else { return };
        open(&mut w);
        assert_eq!(order(&w), dirs);
        // Nothing is kept of a folder with no session in it any more.
        assert_eq!(w.saved_state().apart.len(), 2);
        let web = there(&w, "~/work/web");
        w.remove(web);
        assert_eq!(
            w.saved_state().apart,
            [("dev@mini.local".to_owned(), "~/work/api".to_owned())]
        );
        drop(w);
        // Before any Mac has said a word.
        let dir = std::env::temp_dir().join(format!("hexcode-spelt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut w = remembering(with_mini().unwrap(), &dir);
        open(&mut w);
        let w = restarted(w, &dir, |_| {});
        assert_eq!(order(&w), dirs);
        // From a version that did not write it down: under one heading, until
        // it is said, and then in the order they were in.
        let mut w = restarted(w, &dir, |said| {
            let said = said.as_object_mut().unwrap();
            said.remove("capitals_apart").unwrap();
        });
        assert_eq!(order(&w).len(), 2);
        for dir in ["~/work/api", "~/Work/api"] {
            let id = there(&w, dir);
            w.hears(id, dir, Some(true));
        }
        assert_eq!(order(&w), dirs);
        drop(w);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
