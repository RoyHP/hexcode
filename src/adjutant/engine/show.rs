//! The view that is handed out, and the files behind what is known.

use super::*;

impl Engine {
    pub(super) fn show(&mut self) {
        if !self.stale {
            return;
        }
        let due = self.viewed + self.kept.rhythm.view;
        if due > Instant::now() {
            self.later(due);
            return;
        }
        // No number is shown that could be given again after a crash.
        if self.book.reserved() > self.numbered {
            self.write_one(REQUESTS);
            self.numbered = self.book.reserved();
        }
        self.stale = false;
        self.viewed = Instant::now();
        let moment = self.moment();
        let requests = self.book.view(moment, &self.writing);
        let looks = (self.post.values().map(|post| &post.look))
            .chain(self.tickets.as_ref().map(|desks| &desks.look));
        // (The one that was looked at the longest ago: the others are no older.)
        let checked = looks.map(|look| look.last).min().flatten();
        let looking = |job: &Job| matches!(job, Job::LookAtMail(_) | Job::LookAtTickets);
        self.desk.show(View {
            orders: self.book.orders(&requests),
            requests,
            accounts: self.accounts(),
            unassigned: self.book.requests.unassigned,
            checked,
            checking: self.count(looking) > 0,
            spent: self.book.money.shown(moment.now),
            troubles: self.troubles(),
            lists: self.book.tickets.lists.clone(),
            about: self.book.requests.about.clone(),
        });
    }

    pub(super) fn accounts(&self) -> Accounts {
        let locked = |which: &Which| {
            let found = self.locked.iter().find(|(its, _)| its == which);
            found.map(|(_, why)| AccountState::Refused(why.clone()))
        };
        let account = |name: String, state: AccountState| Account { name, state };
        let mut mail: Vec<Account> = (self.book.mail.accounts.iter())
            .map(|its| {
                let refused = its.refused.clone().map(AccountState::Refused);
                let state = locked(&Which::Mail(its.address.clone())).or(refused);
                let waiting = match self.keys_read {
                    true => AccountState::Connected,
                    false => AccountState::Connecting,
                };
                account(its.address.clone(), state.unwrap_or(waiting))
            })
            .collect();
        if self.is_under_way(&Job::SignIn) {
            mail.push(account(String::new(), AccountState::Connecting));
        }
        let known = &self.book.tickets;
        let name = known
            .workspace
            .as_ref()
            .map(|w| w.name.clone())
            .unwrap_or_default();
        let tickets = match (&self.tickets, locked(&Which::Tickets)) {
            (_, Some(state)) => Some(account(name, state)),
            (Some(_), None) => Some(account(
                name,
                match &known.refused {
                    Some(why) => AccountState::Refused(why.clone()),
                    None => AccountState::Connected,
                },
            )),
            (None, None) => (self.is_under_way(&Job::MeetClickUp))
                .then(|| account(name, AccountState::Connecting)),
        };
        let claude = match (&self.mind, locked(&Which::Claude)) {
            (_, Some(state)) => Some(account(String::new(), state)),
            (Some(mind), None) => Some(account(
                mind.tail.clone(),
                match &mind.refused {
                    Some((why, _)) => AccountState::Refused(why.clone()),
                    None => AccountState::Connected,
                },
            )),
            (None, None) => (self.is_under_way(&Job::MeetClaude))
                .then(|| account(String::new(), AccountState::Connecting)),
        };
        Accounts {
            mail,
            tickets,
            workspaces: match known.workspaces.len() > 1 {
                true => known.workspaces.clone(),
                false => Vec::new(),
            },
            claude,
        }
    }

    pub(super) fn troubles(&self) -> Vec<Trouble> {
        let mut all = Vec::new();
        if let Some(why) = &self.storing {
            all.push(trouble(why, false));
        }
        if self.damaged {
            all.push(trouble(
                "Something that Adjutant kept could not be read. It was put aside, and what \
                 can be fetched again is.",
                false,
            ));
        }
        for account in &self.book.mail.accounts {
            let locked = self.locked.iter().find(
                |(its, _)| matches!(its, Which::Mail(address) if *address == account.address),
            );
            let why = locked.map(|(_, why)| why).or(account.refused.as_ref());
            let look = self
                .post
                .get(&account.address)
                .and_then(|post| post.look.trouble.as_ref());
            match (why, look) {
                (Some(why), _) => {
                    all.push(trouble(&format!("{}: {why}", account.address), false));
                }
                (None, Some((why, passing))) => all.push(trouble(why, *passing)),
                (None, None) => {}
            }
        }
        let locked = |which: Which| {
            self.locked
                .iter()
                .find(|(its, _)| *its == which)
                .map(|(_, why)| why)
        };
        let look = self
            .tickets
            .as_ref()
            .and_then(|desks| desks.look.trouble.as_ref());
        match (
            locked(Which::Tickets).or(self.book.tickets.refused.as_ref()),
            look,
        ) {
            (Some(why), _) => all.push(trouble(&format!("ClickUp: {why}"), false)),
            (None, Some((why, passing))) => all.push(trouble(why, *passing)),
            (None, None) => {}
        }
        let mind = self.mind.as_ref();
        let refused = mind.and_then(|mind| mind.refused.as_ref());
        let refused = refused.map(|(why, _)| why);
        match (
            locked(Which::Claude).or(refused),
            mind.and_then(|mind| mind.trouble.as_ref()),
        ) {
            (Some(why), _) => all.push(trouble(&format!("Claude: {why}"), false)),
            (None, Some(why)) => all.push(trouble(why, true)),
            (None, None) => {}
        }
        match self.book.still_left() {
            0 => {}
            1 => all.push(trouble(
                "Gmail keeps failing to hand over one conversation. HexCode will keep trying.",
                true,
            )),
            many => all.push(trouble(
                &format!(
                    "Gmail keeps failing to hand over {many} conversations. HexCode will keep \
                     trying."
                ),
                true,
            )),
        }
        if self.full {
            all.push(trouble(
                "Lots of mail today: the rest will be sorted tomorrow, or when you open it.",
                true,
            ));
        }
        // The weightiest first, and what two accounts have in common once.
        all.sort_by_key(|trouble| trouble.passing);
        all.dedup();
        all
    }

    /// Write what has changed: at once, or once it has been a while.
    pub(super) fn write(&mut self, now: bool) {
        let changed = std::mem::take(&mut self.book.changed);
        self.unwritten.extend(changed.threads);
        // (The accounts before all that hangs on them, and the threads before the file that
        // says up to where they are known.)
        let files = [
            (ACCOUNTS, changed.accounts),
            (MONEY, changed.money),
            (REQUESTS, changed.requests),
            (THREADS, !self.unwritten.is_empty()),
            (MAIL, changed.mail),
            (TICKETS, changed.tickets),
            (PROJECTS, changed.projects),
        ];
        for (name, changed) in files {
            if changed && !self.unsaved.contains_key(name) {
                self.stale |= name != THREADS;
                self.unsaved.insert(name, Instant::now());
            }
            let Some(since) = self.unsaved.get(name).copied() else {
                continue;
            };
            let wait = match name {
                ACCOUNTS | MONEY | REQUESTS => self.kept.rhythm.save,
                _ => self.kept.rhythm.save_large,
            };
            if now || since + wait <= Instant::now() {
                self.write_one(name);
            } else {
                self.later(since + wait);
            }
        }
        if self.stale {
            self.later(self.viewed + self.kept.rhythm.view);
        }
    }

    /// Whether it could be written.
    pub(super) fn write_one(&mut self, name: &'static str) -> bool {
        let written = match name {
            ACCOUNTS => self.store.write_small(name, &self.book.accounts()),
            MONEY => self.store.write_small(name, &self.book.money),
            THREADS => self.write_threads(),
            // (Up to where they are known is only true with them.)
            MAIL => {
                let threads = self.write_threads();
                threads.and_then(|()| self.store.write(name, &self.book.mail))
            }
            TICKETS => self.store.write(name, &self.book.tickets),
            PROJECTS => self.store.write(name, &self.book.atlas.projects),
            _ => {
                let requests = &mut self.book.requests;
                (requests.limit, requests.spent) =
                    (self.book.money.limit, self.book.money.spent.clone());
                self.store.write(name, &self.book.requests)
            }
        };
        match written {
            Ok(()) => {
                self.unsaved.remove(name);
                if self.unsaved.is_empty() {
                    self.storing = None;
                }
                true
            }
            Err(e) => {
                // (It stays unsaved, and is tried again in a while.)
                log::warn!("a file of Adjutant's could not be written: {}", e.kind());
                self.storing = Some("Adjutant can't save its data.".into());
                let wait = self.kept.rhythm.save_large;
                self.unsaved.insert(name, Instant::now() + wait);
                self.stale = true;
                false
            }
        }
    }

    fn write_threads(&mut self) -> std::io::Result<()> {
        while let Some(id) = self.unwritten.first() {
            let letters = self.book.letters(id);
            self.store.write_thread(&id.0, &id.1, letters)?;
            self.unwritten.pop_first();
        }
        Ok(())
    }
}
