//! What Claude is asked, and when: where each new thing stands, at once and by the small
//! model; the prompts, together and for half the price, or at once for what is on screen;
//! and that no more is spent than the user allows.

use super::*;

impl Engine {
    pub(super) fn moment(&self) -> Moment {
        // (Out of reach for longer than a moment, what is new is not to be kept back
        // until it can be judged.)
        let there = self.mind.as_ref().is_some_and(|mind| mind.failures < 2);
        Moment {
            now: self.now(),
            able: there && self.cannot_ask().is_none(),
        }
    }

    /// Whether something that costs about so much may be asked for.
    pub(super) fn affords(&self, about: u64) -> bool {
        let waiting = self
            .book
            .requests
            .batches
            .iter()
            .filter(|batch| !batch.read);
        let under_way: u64 = (self.under_way.values().map(|(_, cost, _)| cost))
            .chain(waiting.map(|batch| &batch.about))
            .sum();
        let now = self.now();
        let mut spent = self.book.requests.spent.clone();
        let purse = Purse {
            spent: &mut spent,
            limit: self.book.requests.limit,
        };
        purse.allows(about, under_way, now)
    }

    pub(super) fn pay(&mut self, cost: u64) {
        if cost > 0 {
            let now = self.now();
            let requests = &mut self.book.requests;
            let mut purse = Purse {
                spent: &mut requests.spent,
                limit: requests.limit,
            };
            purse.add(cost, now);
            self.book.changed.requests = true;
        }
    }

    pub(super) fn user(&self) -> User {
        let accounts = &self.book.mail.accounts;
        let me = &self.book.tickets.me;
        // (Of the names the user goes by always the same one: the rules it stands in are
        // to be found in the cache.)
        let own = accounts.iter().flat_map(|account| account.threads.values());
        let name = Some(me.name.clone()).filter(|name| !name.is_empty());
        let name = name.or_else(|| {
            let mut names: Vec<&String> = own.map(|letters| &letters.own_name).collect();
            names.sort();
            names.into_iter().find(|name| !name.is_empty()).cloned()
        });
        let address = accounts.first().map(|account| account.address.clone());
        User {
            me: Person {
                name: name.unwrap_or_default(),
                address: address.unwrap_or_else(|| me.address.clone()),
            },
            about: self.book.requests.about.clone(),
            orders: self.book.requests.orders.clone(),
            now: Some(self.now()),
        }
    }

    pub(super) fn think(&mut self) {
        let now = Instant::now();
        if let Some(settle) = self.settle {
            let moment = self.moment();
            if settle > now {
                self.later(settle);
            } else if moment.able {
                // (Until it can be judged again it stands as it did.)
                self.settle = None;
                self.book.sort_again(moment);
            }
        }
        let Some(mind) = &self.mind else {
            return;
        };
        if mind.refused.is_some() {
            return;
        }
        if let Some(until) = mind.until.filter(|until| *until > now) {
            self.later(until);
            return;
        }
        // (What was handed in is paid for either way.)
        self.fetch_batches();
        if self.cannot_ask().is_some() {
            return;
        }
        if let Some(projects) = self.projects {
            if projects > now {
                return self.later(projects);
            }
            self.projects = None;
        }
        self.sort();
        self.write_texts();
        self.hand_in();
    }

    pub(super) fn sort(&mut self) {
        let free = SORTS_AT_ONCE.saturating_sub(self.count(|job| matches!(job, Job::Sort(_))));
        if free == 0 {
            return;
        }
        let due = self.book.unsorted(self.moment());
        let due = due
            .into_iter()
            .filter(|(subject, _)| !self.is_under_way(&Job::Sort(subject.clone())));
        let due: Vec<_> = due.take(free).collect();
        if due.is_empty() {
            return;
        }
        let user = self.user();
        for (subject, of) in due {
            let asked = match &subject {
                Subject::Mail(id) => self.book.letters(id).map(asking::Subject::Mail),
                Subject::Ticket(id) => self.book.tickets.known.get(id).map(asking::Subject::Ticket),
            };
            let Some(asked) = asked else {
                continue;
            };
            let (question, choices) = asking::sort(&user, asked, &self.book.atlas);
            let Some((claude, turn, cost)) = self.ready(&question) else {
                return;
            };
            self.begin(Job::Sort(subject.clone()), cost, async move {
                let answered = claude.ask(&question, |_| ()).await;
                Told::Sorted(turn, subject, of, choices, answered)
            });
        }
    }

    /// Whom to ask, and what it will cost, if that much is left.
    pub(super) fn ready(&self, question: &Question) -> Option<(Claude, u64, u64)> {
        let mind = self.mind.as_ref()?;
        let cost = money::estimate(question.model, question.characters(), question.usual, false);
        self.affords(cost)
            .then(|| (mind.claude.clone(), mind.turn, cost))
    }

    /// What is on screen is made ready now, and what the user asked for again.
    pub(super) fn write_texts(&mut self) {
        let texts = |job: &Job| matches!(job, Job::Write(_) | Job::Report(_));
        let wanted: Vec<RequestId> = self.again.iter().copied().collect();
        for id in wanted {
            if self.count(texts) >= TEXTS_AT_ONCE {
                return;
            }
            let Some(entry) = self.book.get(id) else {
                self.again.remove(&id);
                continue;
            };
            let entry_id = entry.id;
            if self.is_under_way(&Job::Write(entry_id)) {
                continue;
            }
            self.again.remove(&id);
            if !self.write_prompt(entry_id) {
                self.did(Err("This month's limit for Claude is reached.".into()));
            }
        }
        let Some((id, at)) = self.book.shown.zip(self.shown_at) else {
            return;
        };
        let ready = at + self.kept.rhythm.dwell;
        if ready > Instant::now() {
            self.later(ready);
            return;
        }
        let moment = self.moment();
        let Some(entry) = self.book.get(id) else {
            return;
        };
        let section = self.book.section(entry, moment);
        let sections = [Section::NeedsYou, Section::Tickets, Section::Working];
        let open = section.is_some_and(|section| sections.contains(&section));
        let due = !entry.prompt_by_user && entry.prompt_of != self.book.prompt_basis(entry);
        let done = entry
            .session
            .as_ref()
            .is_some_and(|s| s.state == SessionState::Done);
        let said = !entry.said.is_empty() && entry.report_of != Book::report_basis(entry);
        // (By what it is judged to be: that comes first, and in a moment.)
        let write = open && due && section != Some(Section::Working) && self.book.is_sorted(entry);
        if write && !self.is_under_way(&Job::Write(id)) {
            self.write_prompt(id);
        }
        if done && said && !self.is_under_way(&Job::Report(id)) {
            self.write_report(id);
        }
    }

    /// The question for a request's prompt.
    pub(super) fn asked_prompt(
        &self,
        id: RequestId,
        user: &User,
    ) -> Option<(Question, Choices, u64)> {
        let entry = self.book.get(id)?;
        let choice = self.book.choice(entry, self.now());
        let words = self.book.words(entry);
        let atlas = &self.book.atlas;
        // A conversation is looked for only where nobody has said where it goes.
        let settled = entry.target.is_some()
            || (entry.once.iter())
                .chain(self.ordered(entry.id).as_ref())
                .any(|order| order.target.is_some());
        let about = choice.target.as_ref().map(places::place_of);
        let likely = match settled {
            true => Vec::new(),
            false => places::likely(&words, atlas, about, self.now()),
        };
        let target = choice.target.as_ref().filter(|_| settled);
        let brief = self.book.brief(entry, target);
        let tickets = self.book.candidates(entry);
        let (question, choices) = asking::write(user, &brief, atlas, &likely, &tickets);
        Some((question, choices, self.book.prompt_basis(entry)))
    }

    /// The order of the list that a request is treated by.
    pub(super) fn ordered(&self, id: RequestId) -> Option<Order> {
        let entry = self.book.get(id)?;
        self.book.brief(entry, None).order.cloned()
    }

    /// Whether it is being written now.
    pub(super) fn write_prompt(&mut self, id: RequestId) -> bool {
        let user = self.user();
        let Some((question, choices, of)) = self.asked_prompt(id, &user) else {
            return false;
        };
        let Some((claude, turn, cost)) = self.ready(&question) else {
            return false;
        };
        self.writing.insert((id, Text::Prompt), String::new());
        let tell = self.tell.clone();
        self.begin(Job::Write(id), cost, async move {
            let partly = partly(tell, id, &[(Text::Prompt, "prompt")]);
            let answered = claude.ask(&question, partly).await;
            Told::Written(turn, id, of, choices, answered)
        });
        true
    }

    pub(super) fn write_report(&mut self, id: RequestId) {
        let user = self.user();
        let Some(entry) = self.book.get(id) else {
            return;
        };
        let of = Book::report_basis(entry);
        let question = asking::report(&user, &self.book.brief(entry, None), &entry.said);
        let Some((claude, turn, cost)) = self.ready(&question) else {
            return;
        };
        for text in [Text::Update, Text::Reply] {
            self.writing.insert((id, text), String::new());
        }
        let tell = self.tell.clone();
        self.begin(Job::Report(id), cost, async move {
            let partly = partly(
                tell,
                id,
                &[(Text::Update, "update"), (Text::Reply, "reply")],
            );
            let answered = claude.ask(&question, partly).await;
            Told::Reported(turn, id, of, answered)
        });
    }

    /// Requests that need the user and have no prompt yet.
    pub(super) fn to_write(&self) -> Vec<RequestId> {
        let moment = self.moment();
        let batches = self.book.requests.batches.iter();
        let waited: BTreeSet<(RequestId, u64)> = batches
            .filter(|batch| !batch.read && !batch.given_up)
            .flat_map(|batch| batch.items.iter().map(|item| (item.request, item.of)))
            .collect();
        let entries = self.book.requests.entries.iter().filter(|entry| {
            let of = self.book.prompt_basis(entry);
            !entry.prompt_by_user
                && entry.prompt_of != of
                && !waited.contains(&(entry.id, of))
                && self.book.section(entry, moment) == Some(Section::NeedsYou)
                && self.book.is_sorted(entry)
                && !self.is_under_way(&Job::Write(entry.id))
        });
        entries.map(|entry| entry.id).collect()
    }

    pub(super) fn hand_in(&mut self) {
        if self.is_under_way(&Job::HandIn) {
            return;
        }
        let due = self.to_write();
        // (What is on screen is written at once.)
        let due: Vec<_> = due
            .into_iter()
            .filter(|id| Some(*id) != self.book.shown)
            .collect();
        if due.is_empty() {
            self.gather = None;
            return;
        }
        let now = Instant::now();
        if let Some(until) = self.in_vain.1.filter(|until| *until > now) {
            return self.later(until);
        }
        let gather = self.kept.rhythm.gather;
        let since = *self.gather.get_or_insert(now);
        // While more is being judged there may be more to write.
        let sorting = self.count(|job| matches!(job, Job::Sort(_))) > 0;
        let ready = since + if sorting { gather * 5 } else { gather };
        if ready > now {
            self.later(ready);
            return;
        }
        let user = self.user();
        let (mut questions, mut items, mut about) = (Vec::new(), Vec::new(), 0);
        for id in due.into_iter().take(BATCH_MOST) {
            let Some((question, choices, of)) = self.asked_prompt(id, &user) else {
                continue;
            };
            let characters = question.characters();
            let cost = money::estimate(question.model, characters, question.usual, true);
            if !self.affords(about + cost) {
                break;
            }
            about += cost;
            let name = format!("r{id}-{}", items.len());
            items.push(BatchItem {
                name: name.clone(),
                request: id,
                of,
                choices,
            });
            questions.push((name, question));
        }
        let Some((claude, turn)) = self.mind.as_ref().map(|m| (m.claude.clone(), m.turn)) else {
            return;
        };
        if questions.is_empty() {
            return;
        }
        self.gather = None;
        self.begin(Job::HandIn, about, async move {
            let handed = claude.hand_in(&questions).await;
            Told::HandedIn(claude, turn, items, about, handed)
        });
    }

    pub(super) fn fetch_batches(&mut self) {
        let (now, clock) = (Instant::now(), self.now());
        let Some((claude, turn)) = self.mind.as_ref().map(|m| (m.claude.clone(), m.turn)) else {
            return;
        };
        let mut due = Vec::new();
        for batch in &mut self.book.requests.batches {
            let age = when::since(batch.made, clock);
            if age > BATCH_LATE && !batch.given_up && !batch.read {
                batch.given_up = true;
                self.book.changed.requests = true;
            }
            // Often to begin with, when it may be back any moment.
            let slower = 1 + (age.as_secs() / 600).min(4) as u32;
            let polled = self.polled.get(&batch.id).copied();
            let next = polled.map(|at| at + self.kept.rhythm.poll * slower);
            due.push((batch.id.clone(), batch.read, batch.given_up, next));
        }
        for (id, read, given_up, next) in due {
            if let Some(next) = next.filter(|next| *next > now) {
                self.later(next);
                continue;
            }
            self.polled.insert(id.clone(), now);
            let claude = claude.clone();
            let batch = id.clone();
            match read {
                true => self.begin(Job::Delete(id), 0, async move {
                    let gone = claude.delete(&batch).await;
                    Told::Deleted(batch, gone)
                }),
                false => self.begin(Job::Fetch(id), 0, async move {
                    if given_up {
                        claude.cancel(&batch).await;
                    }
                    let answers = claude.fetch(&batch).await;
                    Told::Fetched(turn, batch, answers)
                }),
            }
        }
        let gone = |batch: &Batch| when::since(batch.made, clock) > BATCH_GONE;
        if self.book.requests.batches.iter().any(gone) {
            self.book.requests.batches.retain(|batch| !gone(batch));
            self.book.changed.requests = true;
        }
    }

    /// An answer from Claude was none. Whether it may be asked the same again.
    pub(super) fn declined(&mut self, ended: Ended) -> bool {
        let pause = self.kept.rhythm.pause;
        let Some(mind) = &mut self.mind else {
            return false;
        };
        if ended.is_general() {
            match ended {
                Ended::Key | Ended::NotAllowed => mind.refused = Some(ended.said().to_owned()),
                _ => {
                    let longer = pause * 2u32.pow(mind.failures.min(6));
                    let wait = match ended {
                        Ended::Busy(Some(wait)) => wait.max(longer),
                        // (Money does not come back by itself in a moment.)
                        Ended::Money => longer.max(pause * 15),
                        _ => longer,
                    };
                    mind.until = Some(Instant::now() + wait.min(pause * 100));
                    mind.failures += 1;
                    mind.trouble = Some(ended.said().to_owned());
                }
            }
        }
        ended.passing() || ended.is_general()
    }

    pub(super) fn answered(&mut self) {
        if let Some(mind) = &mut self.mind {
            (mind.failures, mind.trouble) = (0, None);
        }
    }

    /// Whether something has now been tried so often that it is left.
    pub(super) fn enough(&mut self, job: &Job, of: u64) -> bool {
        if self.tries.len() > 10_000 {
            self.tries.clear();
        }
        let tries = self.tries.entry((job.clone(), of)).or_default();
        *tries += 1;
        *tries >= 2
    }

    pub(super) fn is_mind(&self, turn: u64) -> bool {
        self.mind.as_ref().is_some_and(|mind| mind.turn == turn)
    }

    /// A prompt has come, at once or by a batch, for what a request was then.
    pub(super) fn prompt_came(
        &mut self,
        id: RequestId,
        of: u64,
        choices: &Choices,
        text: Result<String, Ended>,
    ) {
        let text =
            text.and_then(|text| asking::written_prompt(&text, choices).ok_or(Ended::Shapeless));
        let written = match text {
            Ok(written) => written,
            Err(ended) => {
                let again = self.declined(ended);
                // (With a fault that is everybody's it is the pause that gets longer.)
                let left = !ended.is_general() && (!again || self.enough(&Job::Write(id), of));
                if let Some(entry) = self.book.get_mut(id) {
                    // (What was there before stays.)
                    if !matches!(entry.prompt, Draft::Ready(_)) {
                        entry.prompt = Draft::Failed(ended.said().to_owned());
                    }
                    if left {
                        entry.prompt_of = of;
                    }
                }
                return;
            }
        };
        self.answered();
        let likely: Vec<Target> = choices.conversations.iter().take(3).cloned().collect();
        if let Some(entry) = self.book.get_mut(id) {
            entry.prompt = Draft::Ready(written.prompt);
            entry.prompt_by_user = false;
            entry.prompt_of = of;
            entry.project = written.project.or(entry.project.take());
            entry.conversation = written.conversation;
            entry.likely = likely;
            let fine = |(id, _): &(String, String)| !entry.not_these.contains(id);
            if entry.tickets.is_empty() {
                entry.suggested = written.ticket.filter(fine);
            }
        }
    }
}
