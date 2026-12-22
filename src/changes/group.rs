//! A group of processes that does not outlive this one, and what it takes.
//!
//! Git can be kept waiting for ever by what is in a repository (a pipe
//! nobody writes to, where a list of what is ignored should be), and this
//! process may be ended meanwhile in a way that lets it do nothing more: by
//! a signal, by a fault, by the connection of an agent going. So what git
//! runs in is a group led by a few lines of shell (`KEEP`) that wait for the
//! end of a pipe which only this process holds. However this process goes,
//! the pipe ends, and the shell ends the group, itself with it. It is a part
//! of the group, so the group's number cannot have become another's. (A
//! connection to another Mac is tied to the app in the same way: see
//! `remote::link`.)

use std::{
    io,
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::Duration,
};

use crate::pictures::apart::memory_of;

/// What leads a group. It is given a folder that is to be cleared away if
/// it comes to that, or nothing in its place, and the names of what there may
/// be in it (see `settings::Copy`): those and nothing else. (A link is
/// removed, and not what it leads to. All are told to end a
/// moment before they are made to: one that is just being started when a
/// signal goes to the group may be missed by it.)
const KEEP: &str = "\
trap '' HUP INT TERM
read -r _
kill -s TERM 0
folder=$1
shift
[ -n \"$folder\" ] && cd -- \"$folder\" && rm -rf -- \"$@\"
cd /
[ -n \"$folder\" ] && rmdir -- \"$folder\"
sleep 0.2
kill -s KILL 0";

/// The most processes of a group that are looked at.
const MEMBERS_MOST: usize = 512;
/// How many times a group is told to end, a millisecond apart: until so many
/// times in a row there was nobody left to be told, and no more than so many.
const QUIET: u32 = 5;
const TOLD_MOST: u32 = 200;

/// A group, for as long as this is held: let go, all that is in it is
/// ended.
#[derive(Debug)]
pub struct Group {
    /// What leads it. Its input is the pipe that this process holds.
    shell: Child,
}

impl Group {
    /// Begin one. `folder`, if there is one, is cleared away with it, and what
    /// has one of these names in it, should this process not be there to do
    /// that.
    pub fn begin(folder: Option<&Path>, names: &[&str]) -> io::Result<Self> {
        // One at a time: a program started in the instant between a pipe
        // being made and being kept from others would hold it too.
        static BEGINNING: Mutex<()> = Mutex::new(());
        let beginning = BEGINNING.lock();
        let shell = Command::new("/bin/sh")
            .args(["-c", KEEP, "hexcode-git"])
            .arg(folder.unwrap_or(Path::new("")))
            .args(names)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
        drop(beginning);
        Ok(Self { shell: shell? })
    }

    /// Its number, by which something is started in it.
    pub fn id(&self) -> libc::pid_t {
        self.shell.id() as libc::pid_t
    }

    /// The processes in it, those that have ended and were not seen off
    /// too. None if that cannot be told, or there are too many.
    fn members(&self) -> Option<Vec<libc::pid_t>> {
        let mut pids = vec![0; MEMBERS_MOST];
        // SAFETY: no more is written than the list is said to be long.
        let found = unsafe {
            libc::proc_listpgrppids(
                self.id(),
                pids.as_mut_ptr().cast(),
                size_of_val(&pids[..]) as libc::c_int,
            )
        };
        let found = usize::try_from(found).ok()?;
        pids.truncate(found);
        (pids.contains(&self.id()) && found < MEMBERS_MOST).then_some(pids)
    }

    /// Whether anything is in it besides what leads it and `one`. (If that
    /// cannot be told, there is.)
    pub fn has_others(&self, one: libc::pid_t) -> bool {
        let known = [self.id(), one];
        self.members()
            .is_none_or(|pids| pids.iter().any(|pid| !known.contains(pid)))
    }

    /// How much memory it has taken, all of it together, in bytes.
    pub fn memory(&self) -> u64 {
        let pids = self.members().unwrap_or_default();
        pids.into_iter().map(|pid| memory_of(pid as u32)).sum()
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        // (Nearly always there is nothing in it but what leads it, which
        // starts nothing.)
        let others = self.has_others(0);
        let mut quiet = 0;
        for _ in 0..TOLD_MOST {
            // SAFETY: what leads the group has not been waited for: no other
            // group has its number.
            let told = unsafe { libc::killpg(self.id(), libc::SIGKILL) };
            quiet = if told == 0 { 0 } else { quiet + 1 };
            // One that was just being started as the others were told is not
            // among them, and may come to light a moment after they are gone.
            if !others || quiet >= QUIET {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let _ = self.shell.wait();
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::changes::testing::Scratch;
    use std::time::Instant;

    /// Whether a process is there.
    pub fn alive(pid: libc::pid_t) -> bool {
        // SAFETY: a signal of 0 is sent to nobody.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    /// Wait for something to come to be so: for long, on a machine that is
    /// busy, and no longer than it takes.
    pub fn comes(is: impl Fn() -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(60);
        while !is() {
            if Instant::now() > until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }

    fn sleeper(group: &Group) -> Child {
        let mut command = Command::new("/bin/sleep");
        command.arg("600").process_group(group.id());
        command.spawn().unwrap()
    }

    #[test]
    fn one_that_is_starting_others_is_ended_with_every_one_of_them() {
        // Many times, each a little further into the starting of them; and
        // every other time by the shell, as when this process has gone.
        let mut groups = Vec::new();
        for turn in 0..60 {
            let mut group = Group::begin(None, &[]).unwrap();
            groups.push(group.id());
            let mut command = Command::new("/bin/sh");
            let work = "sleep 600 & sleep 600 & sleep 600 & wait";
            command.args(["-c", work]).process_group(group.id());
            let mut one = command.spawn().unwrap();
            std::thread::sleep(Duration::from_micros(turn * 250));
            if turn % 2 == 0 {
                drop(group);
            } else {
                drop(group.shell.stdin.take());
                group.shell.wait().unwrap();
                std::mem::forget(group);
            }
            one.wait().unwrap();
        }
        // (One that got away would be there for ten minutes.)
        std::thread::sleep(Duration::from_millis(300));
        // SAFETY: a signal of 0 is sent to nobody.
        let there = |group: &libc::pid_t| unsafe { libc::killpg(*group, 0) == 0 };
        let mut left = Vec::new();
        for (turn, group) in groups.iter().enumerate() {
            if there(group) {
                left.push(turn);
                // SAFETY: nobody else has had its number so soon after.
                unsafe { libc::killpg(*group, libc::SIGKILL) };
            }
        }
        assert!(left.is_empty(), "some are left of {left:?}");
    }

    #[test]
    fn a_group_goes_when_it_is_let_go_and_when_whoever_held_it_does() {
        let scratch = Scratch::new("group");
        let folder = scratch.dir("settings");
        std::os::unix::fs::symlink("/etc", folder.join("a link")).unwrap();
        std::fs::write(folder.join("config"), "x").unwrap();
        let names = ["a link", "config", "not there"];
        let group = Group::begin(Some(&folder), &names).unwrap();
        let mut one = sleeper(&group);
        let pid = one.id() as libc::pid_t;
        assert!(!group.has_others(pid) && group.has_others(0));
        assert!(group.memory() > 0);
        drop(group);
        assert!(!one.wait().unwrap().success());
        // (This process saw to it itself, and the folder is its own to clear
        // away.)
        assert!(folder.join("config").exists());

        // The pipe ends with nothing else done, as when this process is
        // killed: the shell ends the group, and clears the folder away.
        let mut group = Group::begin(Some(&folder), &names).unwrap();
        let mut one = sleeper(&group);
        drop(group.shell.stdin.take());
        assert!(!one.wait().unwrap().success());
        assert!(comes(|| !folder.exists()));
        assert!(Path::new("/etc/hosts").exists());
        assert!(!group.shell.wait().unwrap().success());
        // (Waited for here, it is not to be ended by its number again.)
        std::mem::forget(group);
    }
}
