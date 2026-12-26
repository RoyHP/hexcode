//! Where a request is opened: in which project, on which machine, and in which
//! conversation.
//!
//! The same project is often on several machines, and most of the work may be done on
//! others than this one. So nothing here takes this Mac for granted: every place has its
//! machine, and what is chosen is a project first and a machine second.
//!
//! It is decided in one function ([`choose`]), by the first of these that says something:
//! the user, for this one request; the order it is treated by; a conversation that is
//! about it already; the project it belongs to, on the machine the user has chosen for
//! that or else the one where it was last worked in. If none does the user chooses.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, SystemTime},
};

use super::{
    Conversation, Order, Place, Project, Target,
    mail::{cut, line},
    plain,
    store::{Chosen, Projects},
    when,
    words::{self, Words},
};

/// How much is kept of what the window tells.
const PROJECTS_MOST: usize = 2_000;
const CONVERSATIONS_MOST: usize = 100;
const CHOSEN_MOST: usize = 200;
/// A machine that nobody has heard of for so long is not one any more.
const FORGOTTEN: Duration = Duration::from_secs(14 * 24 * 60 * 60);
/// How many conversations a model may choose from, and how many other places are shown.
pub const LIKELY: usize = 20;
const OTHERS: usize = 3;

/// It is only known that there is such a place: a favourite, or the folder of an open
/// session. The window tells of those whether or not their machine has answered.
fn is_only_named(project: &Project) -> bool {
    project.last.is_none()
        && project.origin.is_none()
        && project.conversations.is_empty()
        && !project.unused
}

/// What the window told goes into what is known. A machine that it says no more of than that
/// there is a place on it was out of reach since the app began, or is not in the settings any
/// more: what was known of it stays for a while, marked with how old it is.
fn take(known: &mut Projects, told: Vec<Project>, now: SystemTime) {
    let mut told: Vec<Project> = told.into_iter().filter_map(clean).collect();
    // (If there are too many, what is worked in is not left out for what never was.)
    told.sort_by_key(|project| (project.unused, is_only_named(project)));
    told.truncate(PROJECTS_MOST);
    let is_told = |machine: &Option<String>| {
        let mut its = told.iter().filter(|p| p.place.machine == *machine);
        its.any(|p| !is_only_named(p))
    };
    let mut kept: Vec<Project> = std::mem::take(&mut known.known);
    // (This Mac is always there: what is not told of it is gone.)
    kept.retain(|project| project.place.machine.is_some());
    // Of a machine that has said what was worked in there, but not yet which repositories
    // there are besides, those that were known are there as well.
    let looked: HashSet<Option<String>> = (told.iter().filter(|project| project.unused))
        .map(|project| project.place.machine.clone())
        .collect();
    let (mut besides, mut kept): (Vec<Project>, Vec<Project>) = (kept.into_iter())
        .filter(|project| !is_told(&project.place.machine) || project.unused)
        .partition(|project| is_told(&project.place.machine));
    let there: HashSet<Place> = told.iter().map(|project| project.place.clone()).collect();
    besides.retain(|project| {
        !looked.contains(&project.place.machine) && !there.contains(&project.place)
    });
    for project in &mut kept {
        project.stale.get_or_insert(now);
        project
            .conversations
            .iter_mut()
            .for_each(|c| c.open = false);
    }
    kept.retain(|project| {
        let since = project.stale.unwrap_or(now);
        when::since(since, now) < FORGOTTEN
    });
    // What is only named, and known from before, is as it was known; and any other place on
    // that machine is as far out of reach.
    told.retain(|project| !kept.iter().any(|its| its.place == project.place));
    for project in told.iter_mut().filter(|project| is_only_named(project)) {
        let its = kept
            .iter()
            .find(|its| its.place.machine == project.place.machine);
        project.stale = project.stale.or(its.and_then(|its| its.stale));
    }
    known.known = told;
    known.known.extend(kept);
    known.known.extend(besides);
    known
        .known
        .sort_by_key(|project| (project.unused, is_only_named(project)));
    known.known.truncate(PROJECTS_MOST);
}

/// A project as it is kept. (Its folder is left as it is or not taken at all: a path
/// with a character less is another path.)
fn clean(mut project: Project) -> Option<Project> {
    let fine = |text: &str| {
        let odd = text.chars().any(char::is_control) || plain(text, 2_000) != *text;
        !text.is_empty() && text.len() < 2_000 && !odd
    };
    if !fine(&project.place.dir) || !project.place.machine.as_deref().is_none_or(fine) {
        return None;
    }
    project.origin = project.origin.as_deref().and_then(origin);
    project.conversations.truncate(CONVERSATIONS_MOST);
    project
        .conversations
        .retain(|c| crate::history::valid_id(&c.id));
    for conversation in &mut project.conversations {
        conversation.title = line(&conversation.title, 200);
        conversation.summary = line(&conversation.summary, 500);
    }
    Some(project)
}

/// Where a repository comes from, however it is written, and without the key that may
/// be in it: `github.com/acme/shop`.
fn origin(text: &str) -> Option<String> {
    let text = line(text, 500).to_lowercase();
    let rest = text
        .split_once("://")
        .map_or(text.as_str(), |(_, rest)| rest);
    let host_first = rest.split('/').next().unwrap_or_default();
    let rest = match host_first.rfind('@') {
        Some(at) => &rest[at + 1..],
        None => rest,
    };
    // (`git@github.com:acme/shop.git`)
    let rest = match text.contains("://") {
        true => rest.to_owned(),
        false => rest.replacen(':', "/", 1),
    };
    let rest = rest
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .to_owned();
    (!rest.is_empty()).then_some(rest)
}

/// Whether two are the same project, wherever they are: by where the repository comes
/// from, if that is known of both. Else only if they are in the same place on two
/// machines: a folder's name alone says nothing, `api` is one of many people's.
fn same(one: (&Place, Option<&str>), other: (&Place, Option<&str>)) -> bool {
    match (one.1, other.1) {
        (Some(a), Some(b)) => a == b,
        _ => {
            let dir = |place: &Place| crate::dirs::folded(&place.dir);
            one.0.machine != other.0.machine && dir(one.0) == dir(other.0)
        }
    }
}

/// Which of these are one project, by their numbers, in the order they are in: first
/// those whose origin is known, then the others where they are in the same place as one of
/// those, if there is no doubt of which.
fn grouped(known: &[Project], order: &[usize]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let (with, without): (Vec<usize>, Vec<usize>) =
        order.iter().partition(|one| known[**one].origin.is_some());
    let mut by_origin: HashMap<&Option<String>, usize> = HashMap::new();
    for one in with {
        let at = *by_origin.entry(&known[one].origin).or_insert(groups.len());
        match groups.get_mut(at) {
            Some(group) => group.push(one),
            None => groups.push(vec![one]),
        }
    }
    by_place(known, &mut groups, without, false);
    // (The one worked in last is first again, in each and among them all.)
    let mut place = vec![usize::MAX; known.len()];
    for (at, one) in order.iter().enumerate() {
        place[*one] = at;
    }
    for group in &mut groups {
        group.sort_by_key(|one| place[*one]);
    }
    groups.sort_by_key(|group| place[group[0]]);
    groups
}

/// Those whose origin is not known go to what is in the same place on another machine, as
/// `same` has it, if there is no doubt of which that is. `once`: and if there is none of
/// their own machine with it yet.
fn by_place(known: &[Project], groups: &mut Vec<Vec<usize>>, without: Vec<usize>, once: bool) {
    // (Each folder's name is made ready once, and not for each two of them.)
    let dir = |one: usize| crate::dirs::folded(&known[one].place.dir);
    let machine = |one: usize| &known[one].place.machine;
    let mut at: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
    if !without.is_empty() {
        for (group, all) in groups.iter().enumerate() {
            for one in all {
                at.entry(dir(*one)).or_default().push((group, *one));
            }
        }
    }
    for one in without {
        let there = at.entry(dir(one)).or_default();
        let elsewhere = there.iter().filter(|(_, of)| machine(*of) != machine(one));
        let mut its: Vec<usize> = elsewhere.map(|(group, _)| *group).collect();
        its.dedup();
        let free = |group: &Vec<usize>| group.iter().all(|of| machine(*of) != machine(one));
        let group = match its[..] {
            [group] if !once || free(&groups[group]) => {
                groups[group].push(one);
                group
            }
            _ => {
                groups.push(vec![one]);
                groups.len() - 1
            }
        };
        there.push((group, one));
    }
}

/// What there is to choose a place from: each repository once, with the machines it is on.
/// Of one that a machine has in several folders each of those is an entry: they are two to
/// choose from. What is called the same is put together first. (Whichever machine was told
/// of first: this Mac comes first here, and then the others by their names.)
pub fn entries(known: &[Project]) -> Vec<Vec<usize>> {
    let machine = |one: usize| &known[one].place.machine;
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut by_name: HashMap<(&str, String), Vec<usize>> = HashMap::new();
    let mut without = Vec::new();
    let mut order: Vec<usize> = (0..known.len()).collect();
    order.sort_by_cached_key(|one| (machine(*one), crate::dirs::folded(&known[*one].place.dir)));
    for one in order {
        let project = &known[one];
        let Some(origin) = &project.origin else {
            without.push(one);
            continue;
        };
        let name = project.place.dir.trim_end_matches('/').rsplit('/').next();
        let name = crate::dirs::folded(name.unwrap_or_default());
        let its = by_name.entry((origin, name)).or_default();
        let free = |group: &&usize| {
            groups[**group]
                .iter()
                .all(|of| machine(*of) != machine(one))
        };
        match its.iter().find(free).copied() {
            Some(group) => groups[group].push(one),
            None => {
                its.push(groups.len());
                groups.push(vec![one]);
            }
        }
    }
    let mut by_origin: HashMap<&Option<String>, Vec<usize>> = HashMap::new();
    for group in 0..groups.len() {
        let its = by_origin
            .entry(&known[groups[group][0]].origin)
            .or_default();
        let apart = |other: &&usize| {
            let mut all = groups[**other].iter();
            all.all(|a| groups[group].iter().all(|b| machine(*a) != machine(*b)))
        };
        match its.iter().find(apart).copied() {
            Some(other) => {
                let more = std::mem::take(&mut groups[group]);
                groups[other].extend(more);
            }
            None => its.push(group),
        }
    }
    groups.retain(|group| !group.is_empty());
    by_place(known, &mut groups, without, true);
    groups
}

/// The projects as they are looked for: which are the same one on several machines, and
/// where each place is. Made once for each list that is told.
#[derive(Default)]
pub struct Atlas {
    pub projects: Projects,
    /// The places of each project, the one last worked in first, by their numbers in
    /// the list; and the projects in the same order.
    groups: Vec<Vec<usize>>,
    at: HashMap<Place, (usize, usize)>,
    /// The words of each conversation: of the so many-th of the so many-th project.
    words: Vec<(usize, usize, Words)>,
}

impl Atlas {
    pub fn new(projects: Projects) -> Self {
        let known = &projects.known;
        let mut sorted: Vec<usize> = (0..known.len()).collect();
        sorted.sort_by(|a, b| known[*b].last.cmp(&known[*a].last));
        let groups = grouped(known, &sorted);
        let mut at = HashMap::new();
        for (group, places) in groups.iter().enumerate() {
            for one in places {
                at.insert(known[*one].place.clone(), (*one, group));
            }
        }
        let words = known.iter().enumerate().flat_map(|(nth, project)| {
            let conversations = project.conversations.iter().enumerate();
            conversations.map(move |(which, c)| (nth, which, Words::new(&c.title, &c.summary)))
        });
        Self {
            words: words.collect(),
            projects,
            groups,
            at,
        }
    }

    /// Take what the window told.
    pub fn take(&mut self, told: Vec<Project>, now: SystemTime) {
        let mut projects = std::mem::take(&mut self.projects);
        take(&mut projects, told, now);
        *self = Self::new(projects);
    }

    pub fn groups(&self) -> impl Iterator<Item = Vec<&Project>> {
        let all = &self.projects.known;
        self.groups
            .iter()
            .map(move |group| group.iter().map(|one| &all[*one]).collect())
    }

    fn project(&self, place: &Place) -> Option<&Project> {
        let (at, _) = self.at.get(place)?;
        self.projects.known.get(*at)
    }

    /// All the places of the project that is in this one.
    fn group(&self, place: &Place) -> Option<Vec<&Project>> {
        let (_, group) = self.at.get(place)?;
        Some(
            self.groups[*group]
                .iter()
                .map(|one| &self.projects.known[*one])
                .collect(),
        )
    }

    /// A conversation, if it is in the list.
    pub fn find(&self, target: &Target) -> Option<(&Project, &Conversation)> {
        let Target::Conversation { place, id, .. } = target else {
            return None;
        };
        let project = self.project(place)?;
        Some((project, project.conversations.iter().find(|c| c.id == *id)?))
    }
}

/// Remember that the user has chosen this place: the next request about that project is
/// opened on that machine.
pub fn remember(known: &mut Projects, place: &Place) {
    let project = known.known.iter().find(|project| project.place == *place);
    let origin = project.and_then(|project| project.origin.clone());
    let new = (place, origin.as_deref());
    let is_it =
        |old: &Chosen| old.place == *place || same((&old.place, old.origin.as_deref()), new);
    known.chosen.retain(|old| !is_it(old));
    let place = place.clone();
    known.chosen.insert(0, Chosen { origin, place });
    known.chosen.truncate(CHOSEN_MOST);
}

/// The conversations that share the most with a text, the likeliest first: by its
/// words, more so in the project it is about, and the later the better.
pub fn likely(text: &str, known: &Atlas, about: Option<&Place>, now: SystemTime) -> Vec<Target> {
    let about = about
        .and_then(|place| known.at.get(place))
        .map(|(_, group)| *group);
    let all = &known.projects.known;
    let words = known
        .words
        .iter()
        .map(|(at, which, words)| ((*at, *which), words));
    let mut scored: Vec<(f64, &Project, &Conversation)> = words::scores(text, words)
        .filter_map(|(score, (at, which))| {
            let project = all.get(at)?;
            let conversation = project.conversations.get(which)?;
            let group = known.at.get(&project.place).map(|(_, group)| *group);
            let here = if about.is_some() && about == group {
                2.0
            } else {
                1.0
            };
            let age = conversation
                .last
                .map_or(60.0, |last| when::since(last, now).as_secs_f64() / 86_400.0);
            Some((score * here / (1.0 + age / 30.0), project, conversation))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.2.last.cmp(&a.2.last)));
    scored.truncate(LIKELY);
    let targets = scored.into_iter();
    targets
        .map(|(_, project, conversation)| target(project, conversation))
        .collect()
}

fn target(project: &Project, conversation: &Conversation) -> Target {
    Target::Conversation {
        place: project.place.clone(),
        id: conversation.id.clone(),
        name: conversation.title.clone(),
    }
}

pub fn place_of(target: &Target) -> &Place {
    match target {
        Target::New(place) | Target::Conversation { place, .. } => place,
    }
}

/// All that says where a request may be opened.
#[derive(Clone, Copy, Default)]
pub struct Said<'a> {
    /// What the user chose for this one.
    pub user: Option<&'a Target>,
    /// The order it is treated by, and whether that is for this one alone.
    pub order: Option<&'a Order>,
    pub once: bool,
    /// A conversation that is about it, and why.
    pub conversation: Option<&'a (Target, String)>,
    /// The project it is about: any of the places that is in.
    pub project: Option<&'a Place>,
    /// Other conversations it could be, the likeliest first.
    pub likely: &'a [Target],
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub target: Option<Target>,
    pub why: String,
    pub others: Vec<Target>,
}

/// Where a request is opened, why there, and where else it could be.
pub fn choose(said: Said, known: &Atlas, now: SystemTime) -> Choice {
    let by_order = || {
        let order = said.order?;
        let target = current(order.target.as_ref()?, known);
        let why = match said.once {
            true => "because of what you told Adjutant".to_owned(),
            false => format!(
                "your order for \u{201c}{}\u{201d}",
                cut(&line(&order.when, 200), 80)
            ),
        };
        // (It may be older than the hundred that are known of a project: whoever opens
        // it finds out.)
        let missing = match &target {
            Target::Conversation { place, id, .. } => known.project(place).is_some_and(|project| {
                project.stale.is_none() && !project.conversations.iter().any(|c| c.id == *id)
            }),
            Target::New(_) => false,
        };
        let why = if missing {
            why + ", but that conversation hasn't been there lately"
        } else {
            why
        };
        Some((target, why))
    };
    let by_conversation = || {
        let (target, why) = said.conversation?;
        let (project, conversation) = known.find(target)?;
        let mut words = line(why, 300).trim_end_matches('.').to_owned();
        if let Some(last) = conversation.last {
            words += &format!(" ({}, {})", on(&project.place), ago(last, now));
        }
        Some((current(target, known), words))
    };
    let by_project = || {
        let place = said.project?;
        let Some(group) = known.group(place) else {
            // (It is not in the list any more, but it was a moment ago.)
            return Some((Target::New(place.clone()), String::new()));
        };
        let chosen = known.projects.chosen.iter().find_map(|chosen| {
            let is_it = |p: &&&Project| p.place == chosen.place;
            group.iter().find(is_it)
        });
        if let Some(chosen) = chosen.filter(|_| group.len() > 1) {
            let why = format!("you chose {} for this project", on_name(&chosen.place));
            return Some((Target::New(chosen.place.clone()), why));
        }
        let first = group[0];
        let why = match first.last {
            Some(last) => format!("last worked on it {}, {}", on(&first.place), ago(last, now)),
            None => String::new(),
        };
        Some((Target::New(first.place.clone()), why))
    };
    let by_user = || Some((current(said.user?, known), "you chose it".to_owned()));
    let found = by_user()
        .or_else(by_order)
        .or_else(by_conversation)
        .or_else(by_project);
    let Some((target, mut why)) = found else {
        return Choice {
            others: others(None, said, known),
            ..Choice::default()
        };
    };
    let place = place_of(&target);
    if let Some(since) = known.project(place).and_then(|project| project.stale) {
        let away = match ago(since, now).strip_suffix(" ago") {
            Some(long) => format!("{} has been offline for {long}", on_name(place)),
            None => format!("{} is offline", on_name(place)),
        };
        why = if why.is_empty() {
            away
        } else {
            format!("{why}; {away}")
        };
    }
    Choice {
        others: others(Some(&target), said, known),
        target: Some(target),
        why,
    }
}

/// The other places a request could be opened in, those of the same project first.
fn others(target: Option<&Target>, said: Said, known: &Atlas) -> Vec<Target> {
    let mut all = Vec::new();
    let place = target.map(place_of).or(said.project);
    let group = place.and_then(|place| known.group(place));
    let conversation = said.conversation.map(|(target, _)| target);
    all.extend(
        conversation
            .filter(|target| known.find(target).is_some())
            .cloned(),
    );
    if let Some(Target::Conversation { place, .. }) = target {
        all.push(Target::New(place.clone()));
    }
    // (What can be reached before what cannot.)
    let mut group: Vec<_> = group.into_iter().flatten().collect();
    group.sort_by_key(|project| project.stale.is_some());
    all.extend(
        group
            .iter()
            .map(|project| Target::New(project.place.clone())),
    );
    all.extend(
        said.likely
            .iter()
            .filter(|target| known.find(target).is_some())
            .cloned(),
    );
    let mut out: Vec<Target> = Vec::new();
    for other in all.iter().map(|other| current(other, known)) {
        if target != Some(&other) && !out.contains(&other) && out.len() < OTHERS {
            out.push(other);
        }
    }
    out
}

/// The same place by the name it has now: Claude Code gives a conversation another title
/// as it goes on.
fn current(target: &Target, known: &Atlas) -> Target {
    match known.find(target) {
        Some((project, conversation)) if !conversation.title.is_empty() => {
            self::target(project, conversation)
        }
        _ => target.clone(),
    }
}

pub fn on_name(place: &Place) -> &str {
    place.machine.as_deref().unwrap_or("this Mac")
}

fn on(place: &Place) -> String {
    format!("on {}", on_name(place))
}

/// How long ago something was, in words.
pub fn ago(at: SystemTime, now: SystemTime) -> String {
    let minutes = when::since(at, now).as_secs() / 60;
    let (number, unit) = match minutes {
        0 => return "just now".into(),
        1..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    format!("{number} {unit}{} ago", if number == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: u64 = 60;
    const DAY: u64 = 86_400;

    fn now() -> SystemTime {
        when::day_named("2026-12-23").unwrap()
    }

    fn before(secs: u64) -> SystemTime {
        now() - Duration::from_secs(secs)
    }

    fn place(machine: &str, dir: &str) -> Place {
        Place {
            machine: (!machine.is_empty()).then(|| machine.to_owned()),
            dir: dir.to_owned(),
        }
    }

    fn talk(id: &str, title: &str, ago: u64) -> Conversation {
        Conversation {
            id: id.into(),
            title: title.into(),
            last: Some(before(ago)),
            ..Conversation::default()
        }
    }

    fn project(machine: &str, dir: &str, ago: u64, conversations: Vec<Conversation>) -> Project {
        Project {
            place: place(machine, dir),
            last: Some(before(ago)),
            conversations,
            ..Project::default()
        }
    }

    /// This Mac, one that can be reached and one that cannot.
    fn three() -> Atlas {
        let mut away = project(
            "studio",
            "~/work/storefront",
            3 * DAY,
            vec![talk("s1", "Gift card totals", 3 * DAY)],
        );
        away.stale = Some(before(2 * 3600));
        let shop = |project: Project| Project {
            origin: Some("example.com/shop".into()),
            ..project
        };
        away = shop(away);
        Atlas::new(Projects {
            known: vec![
                shop(project(
                    "",
                    "~/shop/storefront",
                    9 * DAY,
                    vec![talk("h1", "Receipts by mail", 9 * DAY)],
                )),
                project(
                    "",
                    "~/papers",
                    DAY,
                    vec![talk(
                        "h2",
                        "Complete vendor security questionnaire",
                        2 * DAY,
                    )],
                ),
                shop(project(
                    "mini",
                    "~/storefront",
                    12 * MINUTE,
                    vec![talk("m1", "Checkout rounding", 12 * MINUTE)],
                )),
                project("mini", "~/billing-api", DAY, vec![]),
                away,
            ],
            chosen: Vec::new(),
        })
    }

    fn new(machine: &str, dir: &str) -> Target {
        Target::New(place(machine, dir))
    }

    fn conversation(machine: &str, dir: &str, id: &str, name: &str) -> Target {
        Target::Conversation {
            place: place(machine, dir),
            id: id.into(),
            name: name.into(),
        }
    }

    #[test]
    fn where_a_request_is_opened_is_said_by_the_first_that_knows() {
        let known = three();
        let papers = conversation("", "~/papers", "h2", "an older title");
        let order = Order {
            id: 1,
            when: "A vendor security questionnaire is to be filled in".into(),
            target: Some(papers.clone()),
            ..Order::default()
        };
        let no_place = Order {
            target: None,
            ..order.clone()
        };
        let about = (
            conversation("mini", "~/storefront", "m1", "Checkout rounding"),
            "The same cent.".to_owned(),
        );
        let gone = (
            conversation("mini", "~/storefront", "m9", "x"),
            "x".to_owned(),
        );
        let shop = place("", "~/shop/storefront");
        let by_hand = new("studio", "~/work/storefront");
        let new_one = place("mini", "~/new");
        let all = Said {
            user: Some(&by_hand),
            order: Some(&order),
            conversation: Some(&about),
            project: Some(&shop),
            ..Said::default()
        };
        let table: Vec<(&str, Said, Option<Target>, &str)> = vec![
            (
                "the user before all",
                all,
                Some(by_hand.clone()),
                "you chose it; studio has been offline for 2 hours",
            ),
            (
                "then the order, by the name the conversation has now",
                Said { user: None, ..all },
                Some(conversation(
                    "",
                    "~/papers",
                    "h2",
                    "Complete vendor security questionnaire",
                )),
                "your order for \u{201c}A vendor security questionnaire is to be filled in\u{201d}",
            ),
            (
                "an order that says nothing of a place is passed over",
                Said {
                    user: None,
                    order: Some(&no_place),
                    ..all
                },
                Some(about.0.clone()),
                "The same cent (on mini, 12 minutes ago)",
            ),
            (
                "a conversation that is not there any more is too",
                Said {
                    conversation: Some(&gone),
                    project: Some(&shop),
                    ..Said::default()
                },
                Some(new("mini", "~/storefront")),
                "last worked on it on mini, 12 minutes ago",
            ),
            (
                "a project of which nothing is known now",
                Said {
                    project: Some(&new_one),
                    ..Said::default()
                },
                Some(new("mini", "~/new")),
                "",
            ),
            (
                "and when nobody knows, the user is asked",
                Said::default(),
                None,
                "",
            ),
        ];
        for (what, said, target, why) in table {
            let choice = choose(said, &known, now());
            assert_eq!(
                (choice.target, choice.why.as_str()),
                (target, why),
                "{what}"
            );
        }
    }

    #[test]
    fn an_order_whose_conversation_is_gone_says_so_and_stays_what_it_is() {
        let known = three();
        let order = |target: Target| Order {
            when: "Forms".into(),
            target: Some(target),
            ..Order::default()
        };
        let gone = conversation("", "~/papers", "h9", "Questionnaire");
        let choice = |target: &Target| {
            let order = order(target.clone());
            choose(
                Said {
                    order: Some(&order),
                    ..Said::default()
                },
                &known,
                now(),
            )
        };
        let here = choice(&gone);
        assert_eq!(here.target.as_ref(), Some(&gone));
        assert!(
            here.why
                .ends_with("but that conversation hasn't been there lately"),
            "{}",
            here.why
        );
        assert_eq!(here.others, [new("", "~/papers")]);
        // Of a machine out of reach nobody can say; nor of a folder that is not known.
        let away = conversation("studio", "~/work/storefront", "s9", "x");
        assert!(
            choice(&away)
                .why
                .ends_with("; studio has been offline for 2 hours")
        );
        let nowhere = conversation("mini", "~/gone", "h9", "x");
        assert_eq!(choice(&nowhere).why, "your order for \u{201c}Forms\u{201d}");
        assert_eq!(choice(&nowhere).others, [new("mini", "~/gone")]);
    }

    #[test]
    fn other_places_are_of_the_same_project_first_and_at_most_three() {
        let known = three();
        let about = (
            conversation("mini", "~/storefront", "m1", "Checkout rounding"),
            String::new(),
        );
        let likely = [conversation(
            "studio",
            "~/work/storefront",
            "s1",
            "Gift card totals",
        )];
        let said = Said {
            conversation: Some(&about),
            likely: &likely,
            ..Said::default()
        };
        let choice = choose(said, &known, now());
        assert_eq!(choice.target.as_ref(), Some(&about.0));
        assert_eq!(
            choice.others,
            [
                new("mini", "~/storefront"),
                new("", "~/shop/storefront"),
                new("studio", "~/work/storefront")
            ]
        );
        let shop = place("mini", "~/storefront");
        let said = Said {
            project: Some(&shop),
            likely: &likely,
            ..Said::default()
        };
        let choice = choose(said, &known, now());
        assert_eq!(
            choice.others,
            [
                new("", "~/shop/storefront"),
                new("studio", "~/work/storefront"),
                likely[0].clone()
            ]
        );
    }

    #[test]
    fn what_the_user_chose_for_a_project_is_not_asked_again() {
        let mut known = three();
        remember(&mut known.projects, &place("", "~/shop/storefront"));
        let shop = place("mini", "~/storefront");
        let said = Said {
            project: Some(&shop),
            ..Said::default()
        };
        let choice = choose(said, &known, now());
        assert_eq!(choice.target, Some(new("", "~/shop/storefront")));
        assert_eq!(choice.why, "you chose this Mac for this project");
        // The last choice counts, and says nothing of another project.
        remember(&mut known.projects, &shop);
        assert_eq!(known.projects.chosen.len(), 1);
        assert_eq!(
            choose(said, &known, now()).target,
            Some(new("mini", "~/storefront"))
        );
        let billing = place("mini", "~/billing-api");
        let said = Said {
            project: Some(&billing),
            ..Said::default()
        };
        assert_eq!(
            choose(said, &known, now()).why,
            "last worked on it on mini, 1 day ago"
        );
    }

    #[test]
    fn a_project_is_the_same_on_two_machines_by_its_origin_or_its_place() {
        let from = |machine: &str, dir: &str, origin: Option<&str>| {
            let mut project = project(machine, dir, DAY, vec![]);
            project.origin = origin.map(str::to_owned);
            clean(project).unwrap()
        };
        let is_same = |a: &Project, b: &Project| {
            let grouped = grouped(&[a.clone(), b.clone()], &[0, 1]).len() == 1;
            let its = |p: &'_ Project| (p.place.clone(), p.origin.clone());
            let (a, b) = (its(a), its(b));
            assert_eq!(
                grouped,
                same((&a.0, a.1.as_deref()), (&b.0, b.1.as_deref()))
            );
            grouped
        };
        let https = from("", "~/shop", Some("https://key@GitHub.com/Acme/shop.git"));
        assert_eq!(https.origin.as_deref(), Some("github.com/acme/shop"));
        let ssh = from("mini", "~/storefront", Some("git@github.com:acme/shop.git"));
        let long = from("mini", "~/x", Some("ssh://git@github.com/acme/shop/"));
        let other = from("studio", "~/shop", Some("https://example.com/acme/shop"));
        let unknown = from("studio", "~/Shop", None);
        assert!(is_same(&https, &ssh) && is_same(&https, &long) && is_same(&https, &unknown));
        assert!(!is_same(&https, &other) && !is_same(&ssh, &unknown));
        // The same name says nothing.
        assert!(!is_same(&https, &from("mini", "~/acme/shop", None)));
    }

    #[test]
    fn folders_of_one_name_that_belong_to_different_people_are_different_projects() {
        let from = |machine: &str, dir: &str, origin: &str, ago: u64| Project {
            origin: (!origin.is_empty()).then(|| origin.to_owned()),
            ..project(machine, dir, ago, vec![])
        };
        let groups = |known: Vec<Project>| -> Vec<Vec<String>> {
            let atlas = Atlas::new(Projects {
                known,
                ..Projects::default()
            });
            let written = |p: &&Project| format!("{} {}", on_name(&p.place), p.place.dir);
            (atlas.groups())
                .map(|group| group.iter().map(written).collect())
                .collect()
        };
        // Two clients', and nobody knows where they come from.
        assert_eq!(
            groups(vec![
                from("", "~/clients/acme/api", "", 1),
                from("", "~/clients/umbrella/api", "", 2),
                from("mini", "~/api", "", 3),
                from("studio", "~/api", "", 4),
            ]),
            [
                vec!["this Mac ~/clients/acme/api"],
                vec!["this Mac ~/clients/umbrella/api"],
                vec!["mini ~/api", "studio ~/api"],
            ]
        );
        // Of two that are known to differ neither is taken for a third by its place; one
        // that is known is, and what comes of the same place is one wherever it is.
        assert_eq!(
            groups(vec![
                from("", "~/api", "", 1),
                from("mini", "~/api", "github.com/one/api", 2),
                from("studio", "~/api", "github.com/two/api", 3),
                from("", "~/two", "github.com/two/api", 4),
                from("", "~/shop", "", 5),
                from("mini", "~/shop", "github.com/acme/shop", 6),
            ]),
            [
                vec!["this Mac ~/api"],
                vec!["mini ~/api"],
                vec!["studio ~/api", "this Mac ~/two"],
                vec!["this Mac ~/shop", "mini ~/shop"],
            ]
        );
    }

    #[test]
    fn what_was_known_of_a_machine_out_of_reach_stays_for_a_while_and_says_so() {
        let mut known = three().projects;
        // The app has begun again and only this Mac and mini have answered.
        let told = || {
            vec![
                project("", "~/papers", DAY, vec![]),
                project("mini", "~/storefront", DAY, vec![]),
            ]
        };
        known.known[4].stale = None;
        take(&mut known, told(), now());
        let machines: Vec<_> = known
            .known
            .iter()
            .map(|p| (p.place.machine.as_deref(), p.stale))
            .collect();
        assert_eq!(
            machines,
            [
                (None, None),
                (Some("mini"), None),
                (Some("studio"), Some(now()))
            ]
        );
        // It keeps the time it was marked with.
        take(&mut known, told(), now() + Duration::from_secs(13 * DAY));
        assert_eq!(known.known[2].stale, Some(now()));
        take(&mut known, told(), now() + Duration::from_secs(15 * DAY));
        assert_eq!(known.known.len(), 2);
    }

    #[test]
    fn a_machine_that_has_not_answered_keeps_what_was_known_though_a_place_on_it_is_told() {
        // The app has begun again. studio does not answer, and there is a favourite of the
        // user's on it, which the window tells of all the same.
        let mut known = three().projects;
        let told = vec![
            project("", "~/papers", DAY, vec![]),
            project("mini", "~/storefront", DAY, vec![]),
            Project {
                place: place("studio", "~/favourite"),
                ..Project::default()
            },
        ];
        take(&mut known, told, now());
        let studio: Vec<_> = (known.known.iter())
            .filter(|p| p.place.machine.as_deref() == Some("studio"))
            .map(|p| {
                (
                    p.place.dir.as_str(),
                    p.conversations.len(),
                    p.stale.is_some(),
                )
            })
            .collect();
        assert!(
            studio.contains(&("~/work/storefront", 1, true)),
            "{studio:?}"
        );
        assert!(
            studio.iter().any(|its| its.0 == "~/favourite"),
            "{studio:?}"
        );
    }

    #[test]
    fn a_request_stays_with_its_conversation_on_a_mac_that_has_not_answered_yet() {
        let about = (
            conversation("mini", "~/storefront", "m1", "Checkout rounding"),
            "The same cent.".to_owned(),
        );
        let shop = place("mini", "~/storefront");
        let said = Said {
            conversation: Some(&about),
            project: Some(&shop),
            ..Said::default()
        };
        let mut known = three();
        assert_eq!(choose(said, &known, now()).target.as_ref(), Some(&about.0));
        // The app has begun again: this Mac has answered, and a session in that folder on
        // mini is open in the window.
        let here = Project {
            origin: Some("example.com/shop".into()),
            ..project("", "~/shop/storefront", 9 * DAY, vec![])
        };
        let open = Project {
            place: shop.clone(),
            ..Project::default()
        };
        known.take(vec![here, open], now());
        assert_eq!(choose(said, &known, now()).target.as_ref(), Some(&about.0));
        // By an order that names it, it is not said to be gone.
        let order = Order {
            when: "Rounding".into(),
            target: Some(about.0.clone()),
            ..Order::default()
        };
        let said = Said {
            order: Some(&order),
            ..Said::default()
        };
        let why = choose(said, &known, now()).why;
        assert!(!why.contains("hasn't been there lately"), "{why}");
        // Once mini has answered, what it says holds.
        let mini = project("mini", "~/storefront", MINUTE, vec![]);
        known.take(vec![mini], now());
        assert!(known.find(&about.0).is_none());
    }

    #[test]
    fn what_is_worked_in_is_not_left_out_for_many_folders_that_never_were() {
        let mut known = Projects::default();
        let named = |n: usize| Project {
            place: place("", &format!("~/repos/{n}")),
            ..Project::default()
        };
        let mut told: Vec<Project> = (0..PROJECTS_MOST).map(named).collect();
        told.push(project("mini", "~/storefront", DAY, vec![]));
        take(&mut known, told, now());
        assert_eq!(known.known.len(), PROJECTS_MOST);
        assert!(known.known.iter().any(|p| p.place.machine.is_some()));
    }

    #[test]
    fn what_makes_no_sense_as_a_project_is_not_taken() {
        let mut known = Projects::default();
        let odd = vec![
            project("", "", 0, vec![]),
            project("", "~/a\nb", 0, vec![]),
            project("mi\u{1b}ni", "~/a", 0, vec![]),
            project(
                "",
                "~/fine",
                0,
                vec![
                    talk("../x", "no id", 0),
                    talk("ok-1", "A\nlong\u{7} title", 0),
                ],
            ),
        ];
        take(&mut known, odd, now());
        assert_eq!(known.known.len(), 1);
        let conversations = &known.known[0].conversations;
        assert_eq!(conversations.len(), 1);
        assert_eq!(conversations[0].title, "A long title");
    }

    #[test]
    fn likely_conversations_are_found_by_words_place_and_time() {
        let known = three();
        let ids = |text: &str, about: Option<&Place>| -> Vec<String> {
            let likely = likely(text, &known, about, now());
            likely
                .iter()
                .map(|t| match t {
                    Target::Conversation { id, .. } => id.clone(),
                    Target::New(_) => String::new(),
                })
                .collect()
        };
        assert_eq!(
            ids("Could you fill in our vendor security questionnaire?", None),
            ["h2"]
        );
        assert_eq!(
            ids("The totals at checkout are off with a gift card", None),
            ["s1", "m1"]
        );
        assert_eq!(ids("Lunch?", None), Vec::<String>::new());
        let many: Vec<_> = (0..500)
            .map(|n| talk(&format!("c{n}"), "checkout", n * DAY))
            .collect();
        let many = Atlas::new(Projects {
            known: vec![project("", "~/x", 0, many)],
            ..Projects::default()
        });
        let found = likely("checkout", &many, None, now());
        assert_eq!(found.len(), LIKELY);
        assert_eq!(found[0], conversation("", "~/x", "c0", "checkout"));
    }

    #[test]
    fn how_long_ago_is_said_in_words() {
        for (secs, words) in [
            (5, "just now"),
            (60, "1 minute ago"),
            (7_200, "2 hours ago"),
            (DAY, "1 day ago"),
        ] {
            assert_eq!(ago(before(secs), now()), words);
        }
        assert_eq!(ago(now() + Duration::from_secs(500), now()), "just now");
    }

    #[test]
    fn whatever_there_is_each_is_an_entry_once_and_none_has_two_places_of_one_machine() {
        let mut seed = 7u64;
        let mut next = |most: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % most
        };
        for _ in 0..5_000 {
            let mut known: Vec<Project> = Vec::new();
            for _ in 0..next(9) {
                let machine = ["", "mini", "studio"][next(3) as usize];
                let dir = ["~/api", "~/API", "~/work/api", "~/api-fix", "~/shop"][next(5) as usize];
                let one = place(machine, dir);
                let same = |p: &Project| {
                    p.place.machine == one.machine
                        && crate::dirs::folded(&p.place.dir) == crate::dirs::folded(&one.dir)
                };
                if known.iter().any(same) {
                    continue;
                }
                known.push(Project {
                    place: one,
                    origin: [None, Some("a/x".to_owned()), Some("a/y".to_owned())]
                        [next(3) as usize]
                        .clone(),
                    ..Project::default()
                });
            }
            let order: Vec<usize> = (0..known.len()).collect();
            let entries = entries(&known);
            let mut all: Vec<usize> = entries.iter().flatten().copied().collect();
            all.sort_unstable();
            assert_eq!(all, order, "each once");
            for group in &entries {
                let machines: std::collections::HashSet<_> =
                    group.iter().map(|one| &known[*one].place.machine).collect();
                assert_eq!(machines.len(), group.len(), "two of one machine");
                let origins: std::collections::HashSet<_> = group
                    .iter()
                    .filter_map(|one| known[*one].origin.as_ref())
                    .collect();
                assert!(origins.len() <= 1, "two origins");
            }
            // The same whichever Mac is told of first.
            let shape = |known: &[Project]| {
                let mut all: Vec<Vec<Place>> = super::entries(known)
                    .iter()
                    .map(|group| {
                        let mut of: Vec<_> =
                            group.iter().map(|one| known[*one].place.clone()).collect();
                        of.sort_by_key(|p| (p.machine.clone(), p.dir.clone()));
                        of
                    })
                    .collect();
                all.sort_by_key(|of| {
                    of.iter()
                        .map(|p| (p.machine.clone(), p.dir.clone()))
                        .collect::<Vec<_>>()
                });
                all
            };
            let mut other = known.clone();
            other.reverse();
            assert_eq!(shape(&known), shape(&other));
        }
    }

    /// Repositories with no origin on a Mac that has answered: it has answered.
    #[test]
    fn a_mac_with_nothing_but_new_repositories_has_answered() {
        let mut known = Projects::default();
        take(
            &mut known,
            vec![project("mini", "~/gone", DAY, vec![])],
            now(),
        );
        let there = Project {
            place: place("mini", "~/fresh"),
            unused: true,
            ..Project::default()
        };
        take(&mut known, vec![there], now());
        let dirs: Vec<_> = known
            .known
            .iter()
            .map(|p| (p.place.dir.as_str(), p.stale))
            .collect();
        assert_eq!(dirs, [("~/fresh", None)]);
    }

    #[test]
    fn repositories_that_were_known_stay_until_their_mac_has_looked_again() {
        let unused = |dir: &str| Project {
            place: place("mini", dir),
            origin: Some("example.com/acme/x".to_owned()),
            unused: true,
            ..Project::default()
        };
        let mut known = Projects::default();
        let work = project("mini", "~/work", DAY, vec![]);
        take(
            &mut known,
            vec![work.clone(), unused("~/a"), unused("~/b")],
            now(),
        );
        let dirs = |known: &Projects| {
            let mut dirs: Vec<_> = known.known.iter().map(|p| p.place.dir.clone()).collect();
            dirs.sort_unstable();
            (dirs, known.known.iter().all(|p| p.stale.is_none()))
        };
        // It has said what was worked in, one of them by now, and looks still.
        let first = project("mini", "~/a", 0, vec![]);
        take(&mut known, vec![work.clone(), first.clone()], now());
        let all = ["~/a", "~/b", "~/work"].map(str::to_owned).to_vec();
        assert_eq!(dirs(&known), (all, true));
        assert!(!known.known.iter().any(|p| p.unused && p.place.dir == "~/a"));
        // And it has looked: one is gone, and one is new.
        take(&mut known, vec![work, first, unused("~/c")], now());
        let all = ["~/a", "~/c", "~/work"].map(str::to_owned).to_vec();
        assert_eq!(dirs(&known), (all, true));
    }
}
