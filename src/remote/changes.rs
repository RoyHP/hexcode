//! Questions about a project's files put to another Mac (see
//! `crate::changes`): asked as any errand of the app's there is, of the
//! agent, which answers them with the code that answers them here.

use std::path::Path;

use crate::{
    changes::{
        view::Trouble,
        wire::{Answer, Ask, Why},
    },
    protocol,
};

/// Ask, and wait for the answer: for a thread that has nothing else to do.
pub fn ask(ssh: &Path, host: &str, ask: &Ask) -> Result<Answer, Trouble> {
    let question = protocol::to_hex(ask.to_json().as_bytes());
    let said = super::agent_output(ssh, host, &format!("changes {question}"));
    read(said.map_err(|e| format!("{e:#}")), host)
}

fn read(said: Result<Vec<u8>, String>, host: &str) -> Result<Answer, Trouble> {
    match said {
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
