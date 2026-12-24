//! What there is on every machine: the projects that were worked in and what was
//! talked about in each, for a request to be opened in. The window offers them to
//! choose from, and the engine finds the likely one among them.
//!
//! This Mac is asked first and then every one in the settings, each on a thread of
//! its own and over the connection the app has to it anyway. Nobody is asked for a
//! password, nothing is installed, and a machine that does not answer is left as it
//! was last known, with how long ago that was. They are asked when Adjutant starts
//! and when its window opens, when a machine is reached again, when a session starts
//! or ends, and every ten minutes while the window is open. One that does not answer
//! while a request is linked to a session there is asked again by itself, window or
//! none: until it has, nobody knows how that session does.
//!
//! Another machine is told which projects are known already and says only what is new
//! (`history::answer`): to begin with the latest conversations of each project, and all
//! of them once somebody looks for something.

use super::*;
use crate::{
    adjutant::{Conversation, Place, Project, window::MachineAt},
    dirs,
    history::{Answer as Said, Asked, Of, Worked},
};

/// How often they are asked while the window is open, and how soon again at the
/// soonest for a session that started or ended.
const EVERY: Duration = Duration::from_secs(600);
const BETWEEN: Duration = Duration::from_secs(20);
/// How much further the clock on the wall has gone than the one that stands still
/// while a Mac sleeps, for it to have slept.
const SLEPT: Duration = Duration::from_secs(20);
/// How soon a machine that did not answer is asked again while a session there works on a
/// request: the last of these over and over.
const TRY_AGAIN: [u32; 4] = [10, 30, 60, 180];
/// (Which a test does not wait for.)
const SECOND: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 1000 });

/// What came of asking a machine. None: it was reached, and there is nobody there
/// who could say.
/// And whether it was asked for all there is.
type Answer = (Option<Machine>, bool, Result<Option<Said>, String>);

struct Mac {
    /// None: this one.
    machine: Option<Machine>,
    projects: Vec<Project>,
    /// The mark each of them was told with, in the same order: none by an agent that
    /// gives none.
    marks: Vec<Option<u64>>,
    /// Everything is wanted of it, and has been told; and there is more than was.
    all: bool,
    told_all: bool,
    more: bool,
    /// The time by its own clock when it last answered, and by ours.
    since: u64,
    heard: Option<SystemTime>,
    down: Option<String>,
    asking: bool,
    again: bool,
    asked: Option<Instant>,
    /// When it is to be asked again whether or not the window is open, and how often it
    /// has not answered since it last did.
    next: Option<Instant>,
    failed: usize,
}

impl Mac {
    fn new(machine: Option<Machine>) -> Self {
        Self {
            machine,
            projects: Vec::new(),
            marks: Vec::new(),
            all: false,
            told_all: false,
            more: false,
            since: 0,
            heard: None,
            down: None,
            asking: false,
            again: false,
            asked: None,
            next: None,
            failed: 0,
        }
    }

    /// When it is to be asked next: by itself, or as the window is open.
    fn due(&self, open: bool) -> Option<Instant> {
        let every = self.asked.filter(|_| open).map(|at| at + EVERY);
        self.next.into_iter().chain(every).min()
    }

    /// What it is asked: for all that is new since it told something the last time, or
    /// for all there is, where that is wanted for the first time.
    fn asks(&self) -> Asked {
        let anew = self.all && !self.told_all;
        Asked {
            since: if anew { 0 } else { self.since },
            known: match anew {
                true => Vec::new(),
                false => self.marks.iter().flatten().copied().collect(),
            },
            all: self.all,
        }
    }

    /// Take in what it has said.
    fn hears(&mut self, said: Said, all: bool) {
        let name = self.machine.as_ref().map(|m| m.name.as_str());
        let (projects, marks, lost) = taken(name, said.worked, &self.projects, &self.marks);
        (self.projects, self.marks, self.more) = (projects, marks, said.more);
        self.told_all = all;
        if lost && self.since > 0 {
            // It is asked from the beginning, once.
            self.since = 0;
            self.marks.clear();
            self.marks.resize(self.projects.len(), None);
            self.next = Some(Instant::now());
        } else {
            // (A little before, for what was written in the same second.)
            self.since = said.now.saturating_sub(5);
        }
    }

    /// It has not answered. `waits`: a session on it works on a request.
    fn fails(&mut self, why: String, waits: bool) {
        for project in &mut self.projects {
            project.stale = self.heard;
        }
        self.down = Some(why);
        if waits {
            let after = TRY_AGAIN[self.failed.min(TRY_AGAIN.len() - 1)];
            self.next = Some(Instant::now() + SECOND * after);
            self.failed += 1;
        }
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
    /// When somebody will have a look at whether one is due.
    timer: Option<Instant>,
    /// They are made up, for a picture.
    made_up: bool,
    /// A test has machines that can be asked.
    #[cfg(test)]
    pub(super) for_test: bool,
}

impl Default for Macs {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            replies: mpsc::channel(),
            told: Vec::new(),
            seen: Vec::new(),
            clocks: None,
            timer: None,
            made_up: false,
            #[cfg(test)]
            for_test: false,
        }
    }
}

fn at(seconds: u64) -> Option<SystemTime> {
    (seconds > 0).then(|| std::time::UNIX_EPOCH + Duration::from_secs(seconds))
}

/// What a machine said, as it is kept, with the marks. Of a project that is as it was it
/// says only that, and of a conversation that was not written to since the machine was
/// last asked only that it is there: the rest is known from before. True if it is not (the
/// project was not among those it told of the last time), and it is to be asked anew.
fn taken(
    name: Option<&str>,
    worked: Vec<Of>,
    before: &[Project],
    marks: &[Option<u64>],
) -> (Vec<Project>, Vec<Option<u64>>, bool) {
    let mut lost = false;
    let taken = worked.into_iter().filter_map(|of| {
        let (mark, project) = match of {
            Of::Same(mark) => {
                let at = marks.iter().position(|of| *of == Some(mark));
                let Some(same) = at.and_then(|at| before.get(at)) else {
                    lost = true;
                    return None;
                };
                let same = Project {
                    stale: None,
                    ..same.clone()
                };
                return Some((same, Some(mark)));
            }
            Of::Anew(mark, project) => (mark, project),
        };
        let place = Place {
            machine: name.map(str::to_owned),
            dir: project.dir,
        };
        let known = before.iter().find(|p| p.place == place);
        lost |= known.is_none() && project.talks.iter().any(|talk| talk.title.is_empty());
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
        let project = Project {
            place,
            origin: project.origin,
            last: at(project.modified),
            conversations,
            stale: None,
        };
        Some((project, mark))
    });
    let (projects, marks) = taken.unzip();
    (projects, marks, lost)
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
        let machines = self.options.config.machines.clone();
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let macs = &mut adjutant.macs;
        // (A test looks at no machine that it has not made.)
        #[cfg(test)]
        if !macs.for_test {
            return;
        }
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
                macs.list.push(Mac::new(machine.clone()));
            }
        }
        macs.list
            .sort_by_key(|mac| wanted.iter().position(|machine| *machine == mac.machine));
        let at = Instant::now();
        for mac in &mut macs.list {
            mac.again |= now && mac.asking;
            let soon = mac.asked.filter(|_| !now).map_or(at, |then| then + BETWEEN);
            mac.next = Some(mac.next.map_or(soon, |next| next.min(soon)));
        }
        self.ask_macs();
    }

    /// Ask those that are due, and have somebody come back for the others.
    fn ask_macs(&mut self) {
        let ssh = self.options.ssh.clone();
        let roots = self.options.config.repo_roots.clone();
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let open = adjutant.drawn.as_ref().is_some_and(|d| d.visible);
        let macs = &mut adjutant.macs;
        let now = Instant::now();
        for mac in &mut macs.list {
            if mac.asking || mac.due(open).is_none_or(|due| due > now) {
                continue;
            }
            (mac.asking, mac.asked, mac.next) = (true, Some(now), None);
            let (machine, asked) = (mac.machine.clone(), mac.asks());
            let (ssh, reply, waker) = (ssh.clone(), macs.replies.0.clone(), self.waker.clone());
            let roots = roots.clone();
            thread::spawn(move || {
                let said = match &machine {
                    None => Ok(Some(this_mac(&asked, &roots))),
                    Some(machine) => {
                        remote::worked(&ssh, &machine.host, &asked).map_err(|e| format!("{e:#}"))
                    }
                };
                if reply.send((machine, asked.all, said)).is_ok() {
                    waker();
                }
            });
        }
        let next = macs.list.iter().filter(|mac| !mac.asking);
        let Some(next) = next.filter_map(|mac| mac.next).min() else {
            return;
        };
        // (One is enough: it is seen then when the next is due.)
        if macs.timer.is_none_or(|at| at <= now || at > next) {
            macs.timer = Some(next);
            let waker = self.waker.clone();
            thread::spawn(move || {
                thread::sleep(next.saturating_duration_since(Instant::now()));
                waker();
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
        let links = adjutant.handing.links.iter().filter(|link| !link.over);
        let at_work: Vec<SessionId> = links.map(|link| link.session).collect();
        while let Ok((machine, all, said)) = macs.replies.1.try_recv() {
            let Some(mac) = macs.list.iter_mut().find(|mac| mac.machine == machine) else {
                continue;
            };
            mac.asking = false;
            if std::mem::take(&mut mac.again) {
                mac.next = Some(Instant::now());
            }
            changed = true;
            match said {
                Ok(said) => {
                    (mac.heard, mac.down, mac.failed) = (Some(SystemTime::now()), None, 0);
                    // (There may be nobody there who can say.)
                    if let Some(said) = said {
                        mac.hears(said, all);
                    }
                }
                // Nobody is told but who looks: what was known of it stays.
                Err(why) => {
                    let waits = self.slots.iter().any(|slot| {
                        !slot.exited
                            && at_work.contains(&slot.session.id)
                            && same_machine(slot.machine(), mac.machine.as_ref())
                    });
                    mac.fails(why, waits);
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
        // Somebody looks for something: it may be among what was not told at first.
        let mut wanted = false;
        if adjutant.window.is_searching() {
            for mac in macs.list.iter_mut().filter(|mac| mac.more && !mac.all) {
                (mac.all, mac.next) = (true, Some(Instant::now()));
                wanted = true;
            }
        }
        if wanted {
            self.tell_macs();
        }
        let Some(adjutant) = &mut self.adjutant else {
            return;
        };
        let macs = &mut adjutant.macs;
        // The laptop woke: whatever was known of the others is from before.
        let clocks = (Instant::now(), SystemTime::now());
        let slept = macs.clocks.is_some_and(|then| slept(then, clocks));
        macs.clocks = Some(clocks);
        // A session started, ended, or its machine was lost or reached.
        let changed = macs.seen != slots;
        macs.seen = slots;
        if slept {
            self.woke();
        }
        if changed || slept {
            self.look_at_macs(slept);
        } else {
            self.ask_macs();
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
                    looks: mac.all && !mac.told_all && mac.down.is_none(),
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
                heard: Some(SystemTime::now()),
                ..Mac::new(machine)
            });
        }
    }

    /// When the machines are next to be asked, for a window that is open.
    pub(super) fn macs_due(&self) -> Option<Instant> {
        let macs = &self.adjutant.as_ref()?.macs;
        let asked = macs.list.iter().filter(|mac| !mac.asking);
        asked.filter_map(|mac| mac.due(true)).min()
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
            looks: false,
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

/// What there is on this one: there is no line in between, so it says all of it.
fn this_mac(asked: &Asked, roots: &[String]) -> Said {
    // (Not to a test, which does not look at those of whoever runs it.)
    if cfg!(test) {
        return Said::default();
    }
    let now = panels::now_seconds();
    let worked = crate::history::worked(asked.since, &crate::agent::open_here());
    let worked = with_folders(worked, roots).into_iter();
    Said {
        now,
        worked: worked.map(|project| Of::Anew(None, project)).collect(),
        more: false,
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

    fn worked(dir: &str, talks: Vec<Talked>) -> Worked {
        Worked {
            dir: dir.to_owned(),
            modified: 9,
            origin: None,
            talks,
        }
    }

    fn said(now: u64, worked: Vec<Of>) -> Said {
        Said {
            now,
            worked,
            more: false,
        }
    }

    fn mini() -> Mac {
        Mac::new(Some(Machine {
            name: "mini".to_owned(),
            host: "mini".to_owned(),
        }))
    }

    fn titles(project: &Project) -> Vec<(&str, &str)> {
        let talks = project.conversations.iter();
        talks.map(|c| (c.id.as_str(), c.title.as_str())).collect()
    }

    #[test]
    fn what_a_machine_does_not_say_again_is_known_from_before() {
        let mut mac = mini();
        let shop = worked("~/shop", vec![talk("a", "One"), talk("b", "Two")]);
        let work = worked("~/work", vec![talk("w", "Three")]);
        let first = vec![Of::Anew(Some(1), shop), Of::Anew(Some(2), work)];
        mac.hears(said(100, first), false);
        assert_eq!(mac.projects[0].place.machine.as_deref(), Some("mini"));
        // It is told what is known, and since when.
        let asks = mac.asks();
        assert_eq!((asks.since, asks.known, asks.all), (95, vec![1, 2], false));
        // The next time only what changed is told: a project by its mark, and of the other
        // only the conversation that went on.
        let next = worked(
            "~/shop",
            vec![talk("b", "Two, renamed"), talk("a", ""), talk("c", "")],
        );
        mac.hears(said(200, vec![Of::Same(2), Of::Anew(Some(3), next)]), false);
        assert_eq!(titles(&mac.projects[0]), [("w", "Three")]);
        // (One that was never told of in full is not made up.)
        assert_eq!(
            titles(&mac.projects[1]),
            [("b", "Two, renamed"), ("a", "One")]
        );
        assert_eq!((mac.asks().since, mac.asks().known), (195, vec![2, 3]));
        assert!(mac.next.is_none());
    }

    #[test]
    fn a_machine_that_takes_something_for_known_that_is_not_is_asked_from_the_beginning() {
        let shop = || worked("~/shop", vec![talk("a", "One")]);
        for odd in [
            // A project that was not among those it told of the last time.
            Of::Anew(Some(5), worked("~/old", vec![talk("o", "")])),
            Of::Same(77),
        ] {
            let mut mac = mini();
            mac.hears(said(100, vec![Of::Anew(Some(1), shop())]), false);
            mac.hears(said(200, vec![Of::Same(1), odd]), false);
            assert!(mac.next.is_some());
            assert_eq!(mac.asks(), Asked::default());
            // (What is known is there meanwhile.)
            assert_eq!(titles(&mac.projects[0]), [("a", "One")]);
            // Once: what it does not know itself it leaves out then.
            mac.next = None;
            let all = vec![Of::Anew(Some(1), shop())];
            mac.hears(said(300, all), false);
            assert!(mac.next.is_none() && mac.asks().since == 295);
        }
    }

    #[test]
    fn all_there_is_is_asked_for_from_the_beginning_and_then_what_is_new_of_it() {
        let mut mac = mini();
        let shop = worked("~/shop", vec![talk("a", "One")]);
        mac.hears(said(100, vec![Of::Anew(Some(1), shop.clone())]), false);
        mac.all = true;
        let asks = mac.asks();
        assert_eq!((asks.since, asks.known.len(), asks.all), (0, 0, true));
        // (An answer that was on its way was to the question before.)
        mac.hears(said(150, vec![Of::Same(1)]), false);
        assert_eq!(mac.asks().since, 0);
        mac.hears(said(200, vec![Of::Anew(Some(9), shop)]), true);
        assert_eq!((mac.asks().since, mac.asks().known), (195, vec![9]));
    }

    #[test]
    fn what_is_known_of_a_machine_that_does_not_answer_is_from_when_it_last_did() {
        let mut mac = mini();
        let shop = worked("~/shop", vec![talk("a", "One")]);
        mac.hears(said(100, vec![Of::Anew(Some(1), shop)]), false);
        let heard = Some(SystemTime::now());
        mac.heard = heard;
        assert_eq!(mac.projects[0].stale, None);
        mac.fails("no route".to_owned(), false);
        assert_eq!(mac.projects[0].stale, heard);
        assert_eq!(mac.down.as_deref(), Some("no route"));
        // It has answered: what it says is as before is so now.
        mac.hears(said(200, vec![Of::Same(1)]), false);
        assert_eq!(mac.projects[0].stale, None);
    }

    #[test]
    fn a_machine_is_asked_again_by_itself_only_while_a_session_there_is_waited_for() {
        let mut mac = mini();
        mac.fails("no route".to_owned(), false);
        assert!(mac.next.is_none() && mac.due(false).is_none());
        let mut waits = Vec::new();
        for _ in 0..6 {
            let now = Instant::now();
            mac.fails("no route".to_owned(), true);
            let wait = mac.due(false).unwrap().duration_since(now);
            waits.push((wait.as_secs_f64() / SECOND.as_secs_f64()).round() as u32);
        }
        assert_eq!(waits, [10, 30, 60, 180, 180, 180]);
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
        let other = Of::Anew(None, worked[1].clone());
        let (mut projects, ..) = taken(None, vec![other], &[], &[]);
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
