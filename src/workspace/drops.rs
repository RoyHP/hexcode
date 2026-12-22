//! Files dropped on a session: their paths are typed into it, and for a
//! session on another machine the files are copied there first, one lot
//! after another on a thread of their own. How a path is written so that
//! a shell and Claude Code read it as one word is here too.

use super::*;

/// What became of files dropped on a session on another machine: the
/// session, and where the files are on its machine, or why they are not
/// there.
pub(super) type DropReply = (SessionId, Vec<String>, Option<String>);

/// Files to copy to a session's machine, for the one thread that does
/// the copying: one lot after another, so that what was dropped first is
/// typed first.
pub(super) struct Upload {
    id: SessionId,
    ssh: PathBuf,
    host: String,
    paths: Vec<PathBuf>,
}

/// A path as it is typed at a prompt, so that a shell or Claude Code reads
/// it as one word: every character that could mean something to a shell
/// has a backslash before it, as when a file is dragged into a terminal.
/// None for a path that cannot be typed (a line break in it).
fn typed_path(path: &str) -> Option<String> {
    if path.is_empty() || path.chars().any(char::is_control) {
        return None;
    }
    let mut typed = String::with_capacity(path.len() + 8);
    for c in path.chars() {
        let plain = c.is_alphanumeric() || "/._-+@%,:=".contains(c);
        if !plain {
            typed.push('\\');
        }
        typed.push(c);
    }
    // A dash at the start would be taken for an option; a tilde, for home.
    if typed.starts_with('-') {
        typed.insert_str(0, "./");
    }
    Some(typed)
}

/// What is typed for some files, the paths one after another, with a
/// space after the last so that typing can go on.
fn typed_paths<'a>(paths: impl IntoIterator<Item = &'a str>) -> String {
    let mut typed = String::new();
    for path in paths.into_iter().filter_map(typed_path) {
        typed.push_str(&path);
        typed.push(' ');
    }
    typed
}

impl Workspace {
    /// Files were dropped on the window, at a point in it if that is
    /// known. Their paths are typed into the session they were dropped
    /// on (the focused one, dropped anywhere else), which is shown if it
    /// was not: nothing is sent, so more can be typed after them. For a
    /// session on another machine the files are copied there first, and
    /// it is their paths there that are typed.
    ///
    /// With the new-session panel open, a folder dropped is where the new
    /// session is to be; other panels take nothing.
    pub fn drop_files(&mut self, at: Option<(f32, f32)>, paths: Vec<PathBuf>) {
        // Something dropped puts an armed close button back, as a key or
        // something typed does.
        self.disarm();
        if paths.is_empty() {
            return;
        }
        self.pet_input();
        if self.panel_open() {
            // On the new-session panel a folder is where the session is
            // to be (and a file says the folder it is in); the other
            // panels have no use for one.
            let dir = paths
                .iter()
                .find(|path| path.is_dir())
                .cloned()
                .or_else(|| {
                    let first = paths.first().filter(|path| path.is_file())?;
                    first.parent().map(std::path::Path::to_owned)
                });
            if let (Some(panel), Some(dir)) = (&mut self.launcher, dir) {
                panel.dropped(&display_path(&dir));
                self.launcher_dirty = true;
                self.ask_past();
            }
            return;
        }
        let on = at.map(|(x, y)| self.hover_at(Vec2::new(x, y)));
        let id = popout::dropped_on(on).or(self.active);
        let Some(id) = id else { return };
        if Some(id) != self.active {
            self.activate(id);
        }
        self.drop_on(id, paths);
    }

    /// Type the paths of dropped files into a session, whichever window
    /// it is in: see `drop_files`.
    pub(super) fn drop_on(&mut self, id: SessionId, paths: Vec<PathBuf>) {
        let ssh = self.options.ssh.clone();
        let guard_on = self.options.config.billing_guard;
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        if slot.exited || slot.missing {
            return;
        }
        // Nothing is typed into a session that typing is held back from,
        // and so nothing is copied to its machine either.
        if slot.leave(guard_on, Sent::Typed).is_none() {
            return;
        }
        let Some(machine) = slot.machine().cloned() else {
            // On this Mac the files are where they are. (Pasted as they
            // stand: each ends in the space that parts it from the next.)
            let names: Vec<&str> = paths.iter().filter_map(|path| path.to_str()).collect();
            let typed = names
                .iter()
                .filter(|name| typed_path(name).is_some())
                .count();
            if typed < paths.len() {
                let what = if paths.len() == 1 {
                    "its name"
                } else {
                    "one name"
                };
                slot.note = Some(problem_note(format!("not typed: {what} cannot be")));
            }
            self.put_in(id, Piece::Pasted(typed_paths(names.iter().copied())));
            return;
        };
        // Nothing is copied if any of it cannot be: half of what was
        // dropped is not what was meant.
        if let Some(why) = paths
            .iter()
            .find_map(|path| crate::remote::upload_refused(path))
        {
            let text = match paths.len() {
                1 => format!("not copied: it {why}"),
                _ => format!("nothing copied: one {why}"),
            };
            slot.note = Some(problem_note(text));
            return;
        }
        slot.copying += 1;
        slot.note = Some(copying_note());
        let job = Upload {
            id,
            ssh,
            host: machine.host,
            paths,
        };
        if self.uploader().send(job).is_err() {
            // (The thread is gone, which it never is: start afresh.)
            self.uploads = None;
            self.dropped_there(id, Vec::new(), Some("try again".to_owned()));
        }
    }

    /// The thread that copies dropped files to other machines, started
    /// when first there is something to copy.
    fn uploader(&mut self) -> &mpsc::Sender<Upload> {
        self.uploads.get_or_insert_with(|| {
            let (jobs, queue) = mpsc::channel::<Upload>();
            let (replies, waker) = (self.drops.0.clone(), self.waker.clone());
            thread::spawn(move || {
                for job in queue {
                    let (mut there, mut failed) = (Vec::new(), None);
                    for path in &job.paths {
                        match crate::remote::upload(&job.ssh, &job.host, path) {
                            Ok(file) => there.push(file),
                            Err(e) => {
                                failed = Some(format!("{e:#}").to_lowercase());
                                break;
                            }
                        }
                    }
                    let _ = replies.send((job.id, there, failed));
                    waker();
                }
            });
            jobs
        })
    }

    /// A lot of files dropped on a session on another machine has been
    /// copied there, as far as it could be: those that were are typed, and
    /// if one was not, why is said. Returns whether there is something to
    /// draw.
    pub(super) fn dropped_there(
        &mut self,
        id: SessionId,
        there: Vec<String>,
        failed: Option<String>,
    ) -> bool {
        let Some(slot) = self.slot_mut(id) else {
            return false;
        };
        slot.copying = slot.copying.saturating_sub(1);
        // (Typing may have come to be held back from the session while
        // the files were on their way: then they are there, and not typed.)
        let held = !slot.exited && !there.is_empty() && {
            let paths = typed_paths(there.iter().map(String::as_str));
            !self.put_in(id, Piece::Pasted(paths))
        };
        let Some(slot) = self.slot_mut(id) else {
            return false;
        };
        match failed {
            Some(why) => slot.note = Some(problem_note(format!("not copied: {why}"))),
            None if held => {
                let text = "copied, not typed: typing is held back";
                slot.note = Some(problem_note(text.to_owned()));
            }
            // (A note of what went wrong before stays its time, and so
            // does any other with a time to stay.)
            None if slot.note.as_ref().is_some_and(|note| note.until.is_none()) => {
                slot.note = (slot.copying > 0).then(copying_note);
            }
            None => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dropped_files_path_is_typed_as_one_word() {
        assert_eq!(
            typed_path("/w/src/main.rs").as_deref(),
            Some("/w/src/main.rs")
        );
        assert_eq!(
            typed_path("/w/Screenshot 2026-12-03 at 10.15.42.png").as_deref(),
            Some(r"/w/Screenshot\ 2026-12-03\ at\ 10.15.42.png")
        );
        assert_eq!(
            typed_path("/w/it's (a) $weird & name;.txt").as_deref(),
            Some(r"/w/it\'s\ \(a\)\ \$weird\ \&\ name\;.txt")
        );
        assert_eq!(
            typed_path(r#"/w/a"b\c`d*e?f[g]{h}|i<j>k!l#m~n"#).as_deref(),
            Some(r#"/w/a\"b\\c\`d\*e\?f\[g\]\{h\}\|i\<j\>k\!l\#m\~n"#)
        );
        // Letters of any script are letters.
        assert_eq!(
            typed_path("/w/caf\u{e9} \u{65e5}\u{672c}.txt").as_deref(),
            Some("/w/caf\u{e9}\\ \u{65e5}\u{672c}.txt")
        );
        // Not an option, whatever it is called.
        assert_eq!(typed_path("-rf").as_deref(), Some("./-rf"));
        // What cannot be typed is not.
        assert_eq!(typed_path("/w/two\nlines"), None);
        assert_eq!(typed_path(""), None);
        // Several, with room to go on typing after the last.
        assert_eq!(typed_paths(["/a b", "/w/two\nlines", "/c"]), r"/a\ b /c ");
        assert_eq!(typed_paths([]), "");
    }
}
