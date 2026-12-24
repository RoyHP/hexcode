//! What there is on every machine: the projects that were worked in and what was
//! talked about in each, for a request to be opened in. The window offers them to
//! choose from, and the engine finds the likely one among them.
//!
//! This Mac is asked first and then every one in the settings, each on a thread of
//! its own and over the connection the app has to it anyway. Nobody is asked for a
//! password, nothing is installed, and a machine that does not answer is left as it
//! was last known, with how long ago that was. They are asked when Adjutant starts
//! and when its window opens, when a machine is reached again, when a session starts
//! or ends, and every ten minutes while the window is open.

use super::*;
use crate::{
    adjutant::{Conversation, Place, Project, window::MachineAt},
    dirs,
    history::Worked,
};

/// How often they are asked while the window is open, and how soon again at the
/// soonest for a session that started or ended.
const EVERY: Duration = Duration::from_secs(600);
const BETWEEN: Duration = Duration::from_secs(20);
/// How much further the clock on the wall has gone than the one that stands still
/// while a Mac sleeps, for it to have slept.
const SLEPT: Duration = Duration::from_secs(20);

/// What came of asking a machine. None: it was reached, and there is nobody there
/// who could say.
type Answer = (Option<Machine>, Result<Option<(u64, Vec<Worked>)>, String>);

struct Mac {
    /// None: this one.
    machine: Option<Machine>,
    projects: Vec<Project>,
    /// The time by its own clock when it last answered, and by ours.
    since: u64,
    heard: Option<SystemTime>,
    down: Option<String>,
    asking: bool,
    again: bool,
    asked: Option<Instant>,
    /// There was a reason to ask it, too soon after the last time.
    owed: bool,
}

impl Mac {
    /// How long after it was asked it is to be asked again.
    fn asked_every(&self) -> Duration {
        if self.owed { BETWEEN } else { EVERY }
    }
}

pub(super) struct Macs {
    list: Vec<Mac>,
    replies: (mpsc::Sender<Answer>, mpsc::Receiver<Answer>),
    /// What was last told, and what there was to go by: the sessions there were, and
    /// which of their machines could be reached.
    told: Vec<Project>,
    seen: Vec<(SessionId, bool)>,
    clocks: Option<(Instant, SystemTime)>,
    /// They are made up, for a picture.
    made_up: bool,
}

impl Default for Macs {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            replies: mpsc::channel(),
            told: Vec::new(),
            seen: Vec::new(),
            clocks: None,
            made_up: false,
        }
    }
}

fn at(seconds: u64) -> Option<SystemTime> {
    (seconds > 0).then(|| std::time::UNIX_EPOCH + Duration::from_secs(seconds))
}

/// What a machine said, as it is kept. Of a conversation that was not written to
/// since the machine was last asked it says only that it is there: what it is called
/// is known from before.
fn taken(name: Option<&str>, worked: Vec<Worked>, before: &[Project]) -> Vec<Project> {
    worked
        .into_iter()
        .map(|project| {
            let place = Place {
                machine: name.map(str::to_owned),
                dir: project.dir,
            };
            let known = before.iter().find(|p| p.place == place);
            let known = known.map_or(&[][..], |p| &p.conversations);
            let conversations = project
                .talks
                .into_iter()
                .filter_map(|talk| {
                    let (title, summary) = if talk.title.is_empty() {
                        let known = known.iter().find(|c| c.id == talk.id)?;
                        (known.title.clone(), known.summary.clone())
                    } else {
                        (talk.title, talk.summary)
                    };
                    Some(Conversation {
                        id: talk.id,
                        title: engine::plain(&title, 200),
                        summary: engine::plain(&summary, 600),
                        last: at(talk.modified),
                        open: talk.open,
                    })
                })
                .collect();
            Project {
                place,
                origin: project.origin,
                last: at(project.modified),
                conversations,
                stale: None,
            }
        })
        .collect()
}

/// And the folders in those that are offered for new sessions (the settings'
/// repository folders), where nothing was talked about yet.
fn with_folders(mut worked: Vec<Worked>, roots: &[String]) -> Vec<Worked> {
    for root in roots {
        let path = dirs::expand_path(root);
        for name in dirs::list_root(root) {
            let dir = dirs::display_path(&path.join(name));
            if !worked
                .iter()
                .any(|w| dirs::same_but_for_capitals(&w.dir, &dir))
            {
                worked.push(Worked {
                    dir,
                    ..Worked::default()
                });
            }
        }
    }
    worked
}

/// And other places the user is known to work in, which no machine has told of.
fn with_places(projects: &mut Vec<Project>, others: impl Iterator<Item = Place>) {
    for place in others {
        let is_it = |p: &Project| {
            p.place.machine == place.machine
                && dirs::same_but_for_capitals(&p.place.dir, &place.dir)
        };
        if !place.dir.is_empty() && !projects.iter().any(is_it) {
            projects.push(Project {
                place,
                ..Project::default()
            });
        }
    }
}

impl Workspace {
    /// Ask every machine what there is on it. `now`: also one that was asked a moment
    /// ago.
    pub(super) fn look_at_macs(&mut self, now: bool) {
        // (A test has machines of its own, or none: it does not look at the one it
        // runs on.)
        if cfg!(test) {
            return;
        }
        let machines = self.options.config.machines.clone();
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let macs = &mut adjutant.macs;
        if macs.made_up {
            return;
        }
        let wanted: Vec<Option<Machine>> = std::iter::once(None)
            .chain(machines.into_iter().map(Some))
            .collect();
        // One that was taken out of the settings goes, and one that is called
        // something else now, or reached elsewhere, is another.
        macs.list.retain(|mac| wanted.contains(&mac.machine));
        for machine in &wanted {
            if !macs.list.iter().any(|mac| mac.machine == *machine) {
                macs.list.push(Mac {
                    machine: machine.clone(),
                    projects: Vec::new(),
                    since: 0,
                    heard: None,
                    down: None,
                    asking: false,
                    again: false,
                    asked: None,
                    owed: false,
                });
            }
        }
        macs.list
            .sort_by_key(|mac| wanted.iter().position(|machine| *machine == mac.machine));
        let ssh = self.options.ssh.clone();
        let roots = self.options.config.repo_roots.clone();
        for mac in &mut macs.list {
            let lately = mac.asked.is_some_and(|at| at.elapsed() < BETWEEN);
            if mac.asking {
                mac.again |= now;
                continue;
            }
            if lately && !now {
                mac.owed = true;
                continue;
            }
            mac.owed = false;
            mac.asking = true;
            mac.asked = Some(Instant::now());
            let (machine, since) = (mac.machine.clone(), mac.since);
            let (ssh, reply, waker) = (ssh.clone(), macs.replies.0.clone(), self.waker.clone());
            let roots = roots.clone();
            thread::spawn(move || {
                let said = match &machine {
                    None => {
                        let now = panels::now_seconds();
                        let open = crate::agent::open_here();
                        let worked = crate::history::worked(since, &open);
                        Ok(Some((now, with_folders(worked, &roots))))
                    }
                    Some(machine) => {
                        remote::worked(&ssh, &machine.host, since).map_err(|e| format!("{e:#}"))
                    }
                };
                if reply.send((machine, said)).is_ok() {
                    waker();
                }
            });
        }
    }

    /// Take in what the machines have said, and ask them again where something
    /// happened that they may have to say.
    pub(super) fn tend_macs(&mut self) {
        let slots: Vec<(SessionId, bool)> = self
            .slots
            .iter()
            .map(|slot| (slot.session.id, !slot.offline() && !slot.exited))
            .collect();
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let macs = &mut adjutant.macs;
        if macs.made_up {
            return;
        }
        let mut changed = false;
        let mut again = false;
        while let Ok((machine, said)) = macs.replies.1.try_recv() {
            let Some(mac) = macs.list.iter_mut().find(|mac| mac.machine == machine) else {
                continue;
            };
            mac.asking = false;
            again |= std::mem::take(&mut mac.again);
            changed = true;
            match said {
                Ok(Some((now, worked))) => {
                    let name = mac.machine.as_ref().map(|m| m.name.as_str());
                    mac.projects = taken(name, worked, &mac.projects);
                    // (A little before, for what was written in the same second.)
                    mac.since = now.saturating_sub(5);
                    mac.heard = Some(SystemTime::now());
                    mac.down = None;
                }
                Ok(None) => {
                    mac.heard = Some(SystemTime::now());
                    mac.down = None;
                }
                // Nobody is told but who looks: what was known of it stays.
                Err(why) => {
                    let heard = mac.heard;
                    for project in &mut mac.projects {
                        project.stale = heard;
                    }
                    mac.down = Some(why);
                }
            }
        }
        if changed {
            self.tell_macs();
        }
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let macs = &mut adjutant.macs;
        // A session started, ended, or its machine was lost or reached.
        let mut wanted = again;
        if macs.seen != slots {
            macs.seen = slots;
            wanted = true;
        }
        let open = adjutant.drawn.as_ref().is_some_and(|d| d.visible);
        let long = |mac: &Mac| {
            mac.asked
                .is_some_and(|at| at.elapsed() >= mac.asked_every())
        };
        wanted |= open && macs.list.iter().any(long);
        // The laptop woke: whatever was known of the others is from before.
        let clocks = (Instant::now(), SystemTime::now());
        let slept = macs.clocks.is_some_and(|then| slept(then, clocks));
        macs.clocks = Some(clocks);
        if slept {
            self.woke();
        }
        if wanted || slept {
            self.look_at_macs(slept);
        }
    }

    /// Tell the window and the engine what is known.
    fn tell_macs(&mut self) {
        let favorites = self.options.config.favorites.iter().map(|favorite| Place {
            machine: favorite.machine.clone(),
            dir: favorite.dir.clone(),
        });
        let open = self.slots.iter().map(|slot| {
            let project = self.project_of(slot);
            Place {
                machine: project.machine.map(|machine| machine.name),
                dir: project.dir,
            }
        });
        let others: Vec<Place> = favorites.chain(open).collect();
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let macs = &mut adjutant.macs;
        let mut projects: Vec<Project> = macs
            .list
            .iter()
            .flat_map(|mac| mac.projects.iter().cloned())
            .collect();
        with_places(&mut projects, others.into_iter());
        let machines = macs
            .list
            .iter()
            .filter_map(|mac| {
                Some(MachineAt {
                    name: mac.machine.as_ref()?.name.clone(),
                    down: mac.down.clone(),
                })
            })
            .collect();
        adjutant.window.set_projects(projects.clone(), machines);
        let news = macs.told != projects;
        if news {
            macs.told = projects.clone();
        }
        self.adjutant_touch();
        if news {
            self.tell_engine(Command::Projects(projects));
        }
    }

    /// Whether a machine has answered since a moment.
    pub(super) fn mac_heard_since(&self, machine: &Machine, then: SystemTime) -> bool {
        // (One that is not in the settings any more is not asked: of its sessions there is
        // what their connection says.)
        let mut listed = self.options.config.machines.iter();
        if !listed.any(|m| m.same_place(machine)) {
            return true;
        }
        let macs = self.adjutant.as_ref().map(|a| &a.macs.list);
        macs.into_iter().flatten().any(|mac| {
            mac.machine.as_ref().is_some_and(|m| m.same_place(machine))
                && mac.heard.is_some_and(|at| at >= then)
        })
    }

    /// As if a machine had just answered.
    #[cfg(test)]
    pub(super) fn mac_heard_for_test(&mut self, name: &str) {
        let machines = self.options.config.machines.clone();
        let machine = machines.into_iter().find(|m| m.name == name);
        if let Some(adjutant) = &mut self.adjutant {
            adjutant.macs.list.push(Mac {
                machine,
                projects: Vec::new(),
                since: 0,
                heard: Some(SystemTime::now()),
                down: None,
                asking: false,
                again: false,
                asked: None,
                owed: false,
            });
        }
    }

    /// When the machines are next to be asked, for a window that is open.
    pub(super) fn macs_due(&self) -> Option<Instant> {
        let macs = &self.adjutant.as_ref()?.macs;
        let asked = macs.list.iter().filter(|mac| !mac.asking);
        asked
            .filter_map(|mac| Some(mac.asked? + mac.asked_every()))
            .min()
    }

    /// For tests and pictures: three machines that there are not.
    pub(super) fn made_up_macs(&mut self) {
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        adjutant.macs.made_up = true;
        let machine = |name: &str, down: Option<&str>| MachineAt {
            name: name.to_owned(),
            down: down.map(str::to_owned),
        };
        let projects = engine::made_up::projects();
        adjutant.macs.told = projects.clone();
        adjutant.window.set_projects(
            projects.clone(),
            vec![
                machine("mini", None),
                machine("studio", Some("no answer in 8 seconds")),
            ],
        );
        self.tell_engine(Command::Projects(projects));
        self.adjutant_touch();
    }
}

/// Whether this Mac slept between two readings of its clocks.
fn slept(then: (Instant, SystemTime), now: (Instant, SystemTime)) -> bool {
    let gone = now.1.duration_since(then.1).unwrap_or_default();
    gone > now.0.duration_since(then.0) + SLEPT
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Talked;

    fn talk(id: &str, title: &str) -> Talked {
        Talked {
            id: id.to_owned(),
            title: title.to_owned(),
            modified: 9,
            ..Talked::default()
        }
    }

    #[test]
    fn what_a_machine_does_not_say_again_is_known_from_before() {
        let project = |talks: Vec<Talked>| {
            vec![Worked {
                dir: "~/shop".to_owned(),
                modified: 9,
                origin: None,
                talks,
            }]
        };
        let first = project(vec![talk("a", "One"), talk("b", "Two")]);
        let first = taken(Some("mini"), first, &[]);
        assert_eq!(first[0].place.machine.as_deref(), Some("mini"));
        // The next time only what changed is told in full.
        let next = project(vec![
            talk("b", "Two, renamed"),
            talk("a", ""),
            talk("c", ""),
        ]);
        let next = taken(Some("mini"), next, &first);
        let titles: Vec<(&str, &str)> = next[0]
            .conversations
            .iter()
            .map(|c| (c.id.as_str(), c.title.as_str()))
            .collect();
        // (One that was never told of in full is not made up.)
        assert_eq!(titles, [("b", "Two, renamed"), ("a", "One")]);
        // The same folder on another machine is another place.
        let other = taken(Some("studio"), project(vec![talk("a", "")]), &first);
        assert!(other[0].conversations.is_empty());
    }

    #[test]
    fn a_folder_nothing_was_talked_about_in_can_be_chosen_too() {
        let root = std::env::temp_dir().join(format!("hexcode-macs-{}", std::process::id()));
        for name in ["storefront", "billing-api", ".hidden"] {
            std::fs::create_dir_all(root.join(name)).unwrap();
        }
        let shop = dirs::display_path(&root.join("Storefront"));
        let known = vec![Worked {
            dir: shop,
            modified: 9,
            ..Worked::default()
        }];
        let worked = with_folders(known, &[root.to_string_lossy().into_owned()]);
        std::fs::remove_dir_all(&root).unwrap();
        // The one that is known already, if by other capitals, is not there twice.
        let names: Vec<&str> = worked
            .iter()
            .filter_map(|w| w.dir.rsplit('/').next())
            .collect();
        assert_eq!(names, ["Storefront", "billing-api"]);

        let place = |machine: Option<&str>, dir: &str| Place {
            machine: machine.map(str::to_owned),
            dir: dir.to_owned(),
        };
        let mut projects = taken(None, worked[1..].to_vec(), &[]);
        projects[0].place = place(None, "~/shop");
        let others = [
            place(None, "~/Shop"),
            place(Some("mini"), "~/shop"),
            place(Some("mini"), "~/shop"),
            place(None, ""),
        ];
        with_places(&mut projects, others.into_iter());
        let places: Vec<&Place> = projects.iter().map(|p| &p.place).collect();
        assert_eq!(
            places,
            [&place(None, "~/shop"), &place(Some("mini"), "~/shop")]
        );
    }

    #[test]
    fn a_mac_that_slept_is_told_by_its_two_clocks() {
        let (then, wall) = (Instant::now(), SystemTime::now());
        let after = |stopwatch: u64, clock: u64| {
            let (a, b) = (Duration::from_secs(stopwatch), Duration::from_secs(clock));
            slept((then, wall), (then + a, wall + b))
        };
        assert!(!after(0, 0) && !after(600, 600) && !after(10, 25));
        assert!(after(10, 3600));
        // A clock that was put back is no sleep.
        assert!(!slept((then, wall), (then, wall - Duration::from_secs(60))));
    }
}
