//! Questions about a project's files put to another Mac (see
//! `crate::changes`): asked as any errand of the app's there is, of the
//! agent, which answers them with the code that answers them here.

use std::{path::Path, sync::atomic::AtomicBool};

use crate::{
    changes::{
        view::Trouble,
        wire::{ANSWER_MOST, Answer, Ask, Why},
    },
    protocol,
};

/// The most that is kept of what comes: the longest answer there may be, and
/// what a login shell may print before it.
const KEPT_MOST: u64 = ANSWER_MOST as u64 + 64 * 1024;

/// Ask, and wait for the answer: for a thread that has nothing else to do.
/// `stop` ends it: the ssh it goes by, and with the connection the agent
/// that is at it there (see `changes::read::agent`).
pub fn ask(ssh: &Path, host: &str, ask: &Ask, stop: &AtomicBool) -> Result<Answer, Trouble> {
    let question = format!("changes {}", protocol::to_hex(ask.to_json().as_bytes()));
    let said = super::agent_output_while(ssh, host, &question, KEPT_MOST, Some(stop));
    read(said.map_err(|e| format!("{e:#}")), KEPT_MOST, host)
}

/// `most` is as much as is kept: what is as long as that was cut off there,
/// and is no answer.
fn read(said: Result<Vec<u8>, String>, most: u64, host: &str) -> Result<Answer, Trouble> {
    match said {
        Ok(said) if said.len() as u64 >= most => Err(Trouble::Lost(format!(
            "{host} said more than an answer can be"
        ))),
        Ok(said) => match Answer::from_json(super::last_line(&said)) {
            // (Asked in an edition of all this that it does not know.)
            Some(Answer::Not(Why::Unknown)) => Err(Trouble::OldAgent),
            Some(answer) => Ok(answer),
            None => Err(Trouble::Lost(format!("unexpected reply from {host}"))),
        },
        Err(why) if is_usage(&why) => Err(Trouble::OldAgent),
        Err(why) => Err(Trouble::Lost(why)),
    }
}

/// Whether what an agent said of an errand is how it is used: what one says
/// that has never heard of the errand. (Its last line, or its only one.)
fn is_usage(said: &str) -> bool {
    said.contains("hexcode-agent ") && said.contains('|')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::wire::{Brief, What};
    use std::{
        path::PathBuf,
        sync::atomic::Ordering,
        time::{Duration, Instant},
    };

    fn read(said: Result<Vec<u8>, String>, host: &str) -> Result<Answer, Trouble> {
        super::read(said, KEPT_MOST, host)
    }

    #[test]
    fn an_answer_that_was_cut_off_is_none_and_said_to_be_too_long() {
        // (A greeting that had all the room, and an answer after it: what was
        // kept may well end in what reads as one.)
        let answer = Answer::Brief(Brief::default()).to_json();
        let said = format!("{}\n{answer}", "welcome ".repeat(100));
        let most = said.len() as u64;
        let long = Trouble::Lost("mini said more than an answer can be".to_owned());
        assert_eq!(
            super::read(Ok(said.clone().into_bytes()), most, "mini"),
            Err(long)
        );
        assert!(super::read(Ok(said.into_bytes()), most + 1, "mini").is_ok());
        assert!(KEPT_MOST > ANSWER_MOST as u64);
    }

    #[test]
    fn an_answer_is_told_from_an_older_agent_and_from_no_connection() {
        let answer = Answer::Brief(Brief {
            files: 3,
            ..Brief::default()
        });
        // (After whatever a login shell has to say.)
        let said = format!("welcome\n\n{}\n", answer.to_json());
        assert_eq!(read(Ok(said.into_bytes()), "mini"), Ok(answer));
        let asked = Answer::Not(Why::Unknown).to_json();
        assert_eq!(read(Ok(asked.into_bytes()), "mini"), Err(Trouble::OldAgent));
        for usage in [
            "usage: hexcode-agent attach|serve|hook|list-dirs|version",
            "hexcode-agent start|conversations|whoami|started|end|skill",
        ] {
            assert_eq!(read(Err(usage.to_owned()), "mini"), Err(Trouble::OldAgent));
        }
        for lost in [
            "no answer: is it awake and on this network?",
            "no answer in 45 seconds",
            "installing the agent on mini took too long",
            "hexcode-agent could not be run on mini",
        ] {
            let lost = lost.to_owned();
            assert_eq!(read(Err(lost.clone()), "mini"), Err(Trouble::Lost(lost)));
        }
        let odd = read(Ok(b"{}\n".to_vec()), "mini");
        assert_eq!(
            odd,
            Err(Trouble::Lost("unexpected reply from mini".to_owned()))
        );
    }

    /// A folder with a stand-in for ssh in it: one that shares no connection,
    /// says it knows whatever it is asked about (`-G`), and does as `script`
    /// says for whatever it is to run on the other Mac.
    fn stand_in(name: &str, script: &str) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let name = format!("hx-ask-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let ssh = dir.join("ssh");
        let text = format!(
            "#!/bin/sh\ncase \" $* \" in *' -M '*) echo 'no such option' >&2; exit 1;; \
             *' -G '*) exit;; esac\n\
             cd '{}' || exit 1\n{script}\n",
            dir.display()
        );
        std::fs::write(&ssh, text).unwrap();
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
        (dir, ssh)
    }

    #[test]
    fn a_question_that_is_no_longer_wanted_is_ended_with_its_connection() {
        // (It would be ten minutes in coming.)
        let script = "echo $$ > new; mv new pid; exec sleep 600";
        let (dir, ssh) = stand_in("stop", script);
        let question = Ask {
            dir: "~/work".to_owned(),
            what: What::Status,
        };
        let stop = AtomicBool::new(false);
        let answer = std::thread::scope(|scope| {
            let asked = scope.spawn(|| ask(&ssh, "nobodys-mac", &question, &stop));
            let until = Instant::now() + Duration::from_secs(40);
            while !dir.join("pid").exists() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            stop.store(true, Ordering::SeqCst);
            asked.join().unwrap()
        });
        assert_eq!(answer, Err(Trouble::Lost("no longer wanted".to_owned())));
        let pid = std::fs::read_to_string(dir.join("pid")).unwrap();
        let pid: libc::pid_t = pid.trim().parse().unwrap();
        // SAFETY: a signal of 0 is sent to nobody.
        assert_ne!(unsafe { libc::kill(pid, 0) }, 0, "its ssh is left");
        // Nor is one begun that was given up before it was.
        std::fs::remove_file(dir.join("pid")).unwrap();
        assert!(ask(&ssh, "nobodys-mac", &question, &stop).is_err());
        assert!(!dir.join("pid").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_more_is_kept_of_an_answer_than_an_answer_can_be() {
        let (dir, ssh) = stand_in("long", "head -c 300000 /dev/zero");
        let said = |most| {
            let said = super::super::agent_output_while(&ssh, "nobodys-mac", "x", most, None);
            said.unwrap().len()
        };
        assert_eq!((said(1_000), said(u64::MAX)), (1_000, 300_000));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_is_asked_means_nothing_to_a_shell() {
        let ask = Ask {
            dir: "~/work/$(touch x); 'a'".to_owned(),
            what: What::Status,
        };
        let question = protocol::to_hex(ask.to_json().as_bytes());
        assert!(question.bytes().all(|b| b.is_ascii_hexdigit()));
        let text = protocol::from_hex(&question).unwrap();
        assert_eq!(Ask::from_json(&text), Some(ask));
    }
}
