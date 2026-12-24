//! What Claude is asked, and when: where each new thing stands, at once and by the small
//! model; the prompts, together and for half the price, or at once for what is on screen;
//! and that no more is spent than the user allows.

use super::*;

impl Engine {
    pub(super) fn moment(&self) -> Moment {
        Moment {
            now: self.now(),
            able: self.is_there() && !self.full,
        }
    }

    /// Whether Claude answers at the moment. (Out of reach for longer than a moment, what is
    /// new is not to be kept back until it can be judged.)
    fn is_there(&self) -> bool {
        self.mind.as_ref().is_some_and(|mind| mind.failures < 2) && self.cannot_ask().is_none()
    }

    /// Whether something that costs about so much may be asked for.
    pub(super) fn affords(&self, about: u64, unasked: bool) -> bool {
        let waiting = self.book.requests.batches.iter();
        let waiting = waiting.filter(|batch| !batch.read).map(|batch| Price {
            about: batch.about,
            unasked: true,
        });
        let all = self.under_way.values().map(|(_, price, _)| *price);
        let all: Vec<Price> = all.chain(waiting).collect();
        let sum = |all: &mut dyn Iterator<Item = &Price>| all.map(|price| price.about).sum();
        let (money, now) = (&self.book.money, self.now());
        money.allows(about, sum(&mut all.iter()), now)
            && (!unasked || {
                let unasked = sum(&mut all.iter().filter(|price| price.unasked));
                money.allows_unasked(about, unasked, now)
            })
    }

    pub(super) fn pay(&mut self, cost: u64, unasked: bool) {
        if cost > 0 {
            let now = self.now();
            self.book.money.add(cost, unasked, now);
            self.book.changed.money = true;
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
        // (It was not allowed to be asked, which may have been set right since.)
        if let Some(mind) = &mut self.mind
            && let Some((_, Some(until))) = mind.refused
        {
            if until > now {
                self.later(until);
            } else {
                mind.refused = None;
                self.stale = true;
            }
        }
        if let Some(settle) = self.settle {
            if settle > now {
                self.later(settle);
            } else if self.is_there() {
                // (Until it can be judged again it stands as it did.)
                self.settle = None;
                self.book.sort_again(self.moment());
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
        let mut free = SORTS_AT_ONCE.saturating_sub(self.count(|job| matches!(job, Job::Sort(_))));
        if free == 0 {
            return;
        }
        let (now, pause) = (Instant::now(), self.kept.rhythm.judge);
        self.judged.retain(|_, at| *at + pause > now);
        let due = self.book.unsorted(self.moment());
        // (Made only if there is anything: this is gone through very often.)
        let user = match due.is_empty() {
            true => User::default(),
            false => self.user(),
        };
        // (Once there is no more for what nobody has asked for, the rest of that is left.)
        let mut full = false;
        for one in due {
            if free == 0 {
                full = self.full;
                break;
            }
            let job = Job::Sort(one.subject.clone());
            if self.is_under_way(&job) || (full && !one.asked) {
                continue;
            }
            let again = self.judged.get(&one.subject).map(|at| *at + pause);
            if let Some(then) = again.max(self.broken_off(&job)) {
                self.later(then);
                continue;
            }
            let asked = match &one.subject {
                Subject::Mail(id) => self.book.letters(id).map(asking::Subject::Mail),
                Subject::Ticket(id) => self.book.tickets.known.get(id).map(asking::Subject::Ticket),
            };
            let Some(asked) = asked else {
                continue;
            };
            let (question, choices) = asking::sort(&user, asked, &self.book.atlas);
            let Some((claude, turn, price)) = self.ready(&question, !one.asked) else {
                full |= !one.asked;
                continue;
            };
            free -= 1;
            self.judged.insert(one.subject.clone(), now);
            self.begin(job, price, async move {
                let answered = claude.ask(&question, |_| ()).await;
                Told::Sorted(turn, one.subject, one.basis, choices, answered)
            });
        }
        if full != self.full {
            (self.full, self.stale) = (full, true);
        }
    }

    /// Until when something is left whose answers broke off: they are paid for, so that it
    /// is asked for again twice in a while at the most.
    fn broken_off(&mut self, job: &Job) -> Option<Instant> {
        let lost = self.kept.rhythm.lost;
        let times = self.broken.get_mut(job)?;
        times.retain(|at| at.elapsed() < lost);
        times
            .first()
            .filter(|_| times.len() > 2)
            .map(|at| *at + lost)
    }

    /// An answer broke off. Whether the same may be asked again now.
    pub(super) fn broke_off(&mut self, job: Job) -> bool {
        let lost = self.kept.rhythm.lost;
        (self.broken).retain(|_, times| times.iter().any(|at| at.elapsed() < lost));
        self.broken
            .entry(job.clone())
            .or_default()
            .push(Instant::now());
        self.broken_off(&job).is_none()
    }

    /// Whom to ask, and what it will cost, if that much is left.
    pub(super) fn ready(&self, question: &Question, unasked: bool) -> Option<(Claude, u64, Price)> {
        let mind = self.mind.as_ref()?;
        let about = money::estimate(question.model, question.characters(), question.usual, false);
        self.affords(about, unasked)
            .then(|| (mind.claude.clone(), mind.turn, Price { about, unasked }))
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
        // (Also of one that was closed before anybody looked.)
        let done = entry.session.as_ref().is_some_and(|s| {
            let is_over = matches!(s.state, SessionState::Closed | SessionState::Ready);
            s.state == SessionState::Done || (is_over && !s.moved_on)
        });
        let said = !entry.said.is_empty() && entry.report_of != Book::report_basis(entry);
        // (By what it is judged to be: that comes first, and in a moment.)
        let write = open && due && section != Some(Section::Working) && self.book.is_sorted(entry);
        for (job, wanted) in [(Job::Write(id), write), (Job::Report(id), done && said)] {
            if !wanted || self.is_under_way(&job) {
                continue;
            }
            match (self.broken_off(&job), &job) {
                (Some(then), _) => self.later(then),
                (None, Job::Write(_)) => {
                    self.write_prompt(id);
                }
                (None, _) => self.write_report(id),
            }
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
        let Some((claude, turn, cost)) = self.ready(&question, false) else {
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
        let Some((claude, turn, cost)) = self.ready(&question, false) else {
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

    /// Requests that need the user and have no prompt yet: those that one is prepared for
    /// though they are not on screen.
    pub(super) fn unprepared(&mut self) -> Vec<RequestId> {
        let (now, moment) = (self.now(), self.moment());
        let today = when::day_of(now);
        let batches = self.book.requests.batches.iter();
        let waited: BTreeSet<(RequestId, u64)> = batches
            .filter(|batch| !batch.read && !batch.given_up)
            .flat_map(|batch| batch.items.iter().map(|item| (item.request, item.of)))
            .collect();
        let entries = self.book.requests.entries.iter().filter(|entry| {
            let of = self.book.prompt_basis(entry);
            let often = entry.rewritten.0 == today && entry.rewritten.1 >= REWRITTEN_MOST;
            !entry.prompt_by_user
                && entry.prompt_of != of
                && !(entry.prompt_of != 0 && often)
                && Some(entry.id) != self.book.shown
                && !waited.contains(&(entry.id, of))
                && self.book.section(entry, moment) == Some(Section::NeedsYou)
                && self.book.is_sorted(entry)
                && !self.is_under_way(&Job::Write(entry.id))
        });
        let mut due: Vec<RequestId> = entries.map(|entry| entry.id).collect();
        if due.is_empty() {
            return due;
        }
        // Somebody whom the user does not know may write as often as they like: of what
        // they write only so much is made ready.
        let known = self.book.written_to();
        let strangers: HashMap<RequestId, String> = (due.iter())
            .filter_map(|id| Some((*id, self.book.stranger(self.book.get(*id)?, &known)?)))
            .collect();
        let mut prepared = self.book.money.today(now).prepared.clone();
        due.retain(|id| {
            let Some(stranger) = strangers.get(id) else {
                return true;
            };
            let theirs = prepared.entry(stranger.clone()).or_default();
            theirs.contains(id) || (theirs.len() < PREPARED_MOST && theirs.insert(*id))
        });
        due
    }

    pub(super) fn hand_in(&mut self) {
        // (One whose answer was lost may be there: it is looked for first.)
        let lost = |batch: &Batch| batch.id.is_none();
        if self.is_under_way(&Job::HandIn) || self.book.requests.batches.iter().any(lost) {
            return;
        }
        let due = self.unprepared();
        if due.is_empty() {
            self.gather = None;
            return;
        }
        let now = Instant::now();
        if let Some(until) = self.in_vain.1.filter(|until| *until > now) {
            return self.later(until);
        }
        if let Some(at) = self.book.requests.lost {
            // (With a clock that was put back it is not to be waited for for ever.)
            let (clock, wait) = (self.now(), self.kept.rhythm.lost);
            let gone = when::since(at, clock);
            if at <= clock && gone < wait {
                return self.later(now + (wait - gone));
            }
            self.book.requests.lost = None;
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
        let word = asking::random_word();
        let (mut questions, mut items, mut about) = (Vec::new(), Vec::new(), 0);
        for id in due.into_iter().take(BATCH_MOST) {
            let Some((question, choices, of)) = self.asked_prompt(id, &user) else {
                continue;
            };
            let characters = question.characters();
            let cost = money::estimate(question.model, characters, question.usual, true);
            if !self.affords(about + cost, true) {
                break;
            }
            about += cost;
            // (By the word it is known as ours, whoever else uses the same key.)
            let name = format!("r{id}-{}-{word}", items.len());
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
        // Written down before it goes: if the answer is lost, or the app ends first, it is
        // known that something may be there that is paid for.
        let made = self.now();
        self.book.requests.batches.push(Batch {
            id: None,
            made,
            doubtful: false,
            items,
            about,
            read: false,
            given_up: false,
        });
        self.book.changed.requests = true;
        if !self.write_one(REQUESTS) {
            self.book.requests.batches.pop();
            self.in_vain.1 = Some(now + self.kept.rhythm.save_large);
            return;
        }
        self.count_prepared();
        // (It is counted by what is kept, and not twice.)
        self.begin(Job::HandIn, FREE, async move {
            let handed = claude.hand_in(&questions).await;
            Told::HandedIn(claude, turn, word, about, handed)
        });
    }

    /// What is prepared for strangers, and what is prepared once more, is counted by the
    /// day: that of the last batch.
    fn count_prepared(&mut self) {
        let now = self.now();
        let known = self.book.written_to();
        let last = self.book.requests.batches.last();
        let ids: Vec<RequestId> = last.map_or(Vec::new(), |batch| {
            batch.items.iter().map(|item| item.request).collect()
        });
        for id in ids {
            let Some(entry) = self.book.get(id) else {
                continue;
            };
            let is_again = entry.prompt_of != 0;
            if let Some(stranger) = self.book.stranger(entry, &known) {
                let prepared = &mut self.book.money.today(now).prepared;
                prepared.entry(stranger).or_default().insert(id);
                self.book.changed.money = true;
            }
            if let Some(entry) = self.book.get_mut(id).filter(|_| is_again) {
                let today = when::day_of(now);
                if entry.rewritten.0 != today {
                    entry.rewritten = (today, 0);
                }
                entry.rewritten.1 = entry.rewritten.1.saturating_add(1);
            }
        }
    }

    pub(super) fn fetch_batches(&mut self) {
        let (now, clock) = (Instant::now(), self.now());
        let Some((claude, turn)) = self.mind.as_ref().map(|m| (m.claude.clone(), m.turn)) else {
            return;
        };
        self.drop_old_batches(clock);
        let handing = self.is_under_way(&Job::HandIn);
        let mut due = Vec::new();
        for batch in &mut self.book.requests.batches {
            let age = when::since(batch.made, clock);
            if age > BATCH_LATE && !batch.given_up && !batch.read {
                batch.given_up = true;
                self.book.changed.requests = true;
            }
            // Often to begin with, when it may be back any moment.
            let slower = 1 + (age.as_secs() / 600).min(4) as u32;
            let by = batch.id.as_deref().unwrap_or_else(|| batch.word());
            let polled = self.polled.get(by).copied();
            let next = polled.map(|at| at + self.kept.rhythm.poll * slower);
            if batch.id.is_none() && handing {
                continue;
            }
            due.push((by.to_owned(), batch.clone(), next));
        }
        for (by, batch, next) in due {
            if let Some(next) = next.filter(|next| *next > now) {
                self.later(next);
                continue;
            }
            self.polled.insert(by.clone(), now);
            let claude = claude.clone();
            match (batch.id, batch.read) {
                (None, _) => {
                    let from = batch.made - BATCH_CLOCKS;
                    let (to, many) = (batch.made + BATCH_CLOCKS, batch.items.len());
                    self.begin(Job::Seek, FREE, async move {
                        let found = claude.look_for(from, to, many).await;
                        Told::Sought(turn, by, found)
                    });
                }
                (Some(id), true) => self.begin(Job::Delete(id.clone()), FREE, async move {
                    let gone = claude.delete(&id).await;
                    Told::Deleted(id, gone)
                }),
                (Some(id), false) => self.begin(Job::Fetch(id.clone()), FREE, async move {
                    // (Not one that may be somebody else's.)
                    if batch.given_up && !batch.doubtful {
                        claude.cancel(&id).await;
                    }
                    let answers = claude.fetch(&id).await;
                    Told::Fetched(turn, id, answers)
                }),
            }
        }
    }

    /// Batches that nothing will come of any more. (What was not read is paid for all the
    /// same, as far as anybody knows.)
    fn drop_old_batches(&mut self, clock: SystemTime) {
        let gone = |batch: &Batch| {
            let age = when::since(batch.made, clock);
            age > BATCH_GONE || (age > BATCH_LATE && (batch.doubtful || batch.id.is_none()))
        };
        let batches = &mut self.book.requests.batches;
        if !batches.iter().any(gone) {
            return;
        }
        for batch in batches.extract_if(.., |batch| gone(batch)) {
            if !batch.read {
                // (In the month in which it was made, and not of today's.)
                self.book.money.add(batch.about, false, batch.made);
                self.book.changed.money = true;
            }
        }
        self.book.changed.requests = true;
    }

    /// Batches were looked for by when one was made whose answer was lost, and by how many
    /// questions were in it.
    pub(super) fn sought(&mut self, word: &str, found: Result<Vec<String>, Ended>) {
        let found = match found {
            Ok(found) => found,
            Err(ended) => {
                self.declined(ended);
                return;
            }
        };
        self.answered();
        let batches = &mut self.book.requests.batches;
        let known = |id: &String| batches.iter().any(|batch| batch.id.as_ref() == Some(id));
        let found = found
            .into_iter()
            .find(|id| !known(id) && !self.others.contains(id));
        let is_it = |batch: &Batch| batch.id.is_none() && batch.word() == word;
        let Some(at) = batches.iter().position(is_it) else {
            return;
        };
        match found {
            Some(id) => {
                (batches[at].id, batches[at].doubtful) = (Some(id), true);
                self.book.requests.lost = None;
            }
            None => {
                // It cannot be found, and may have been made all the same.
                let batch = batches.remove(at);
                self.book.requests.lost = (batch.about > 0).then_some(batch.made);
                self.pay(batch.about, true);
            }
        }
        self.polled.remove(word);
        self.book.changed.requests = true;
        self.write_one(REQUESTS);
    }

    /// An answer from Claude was none. Whether it may be asked the same again.
    pub(super) fn declined(&mut self, ended: Ended) -> bool {
        let pause = self.kept.rhythm.pause;
        let Some(mind) = &mut self.mind else {
            return false;
        };
        if ended.is_general() {
            match ended {
                Ended::Key => mind.refused = Some((ended.said().to_owned(), None)),
                Ended::NotAllowed if mind.refused.is_none() => {
                    let wait = self.kept.rhythm.refused * 2u32.pow(mind.refusals.min(8));
                    let until = Instant::now() + wait.min(REFUSED_MOST);
                    mind.refused = Some((ended.said().to_owned(), Some(until)));
                    mind.refusals += 1;
                }
                // (Four are asked at once.)
                Ended::NotAllowed => {}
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
            (mind.failures, mind.trouble, mind.refusals) = (0, None, 0);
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
                let may = ended != Ended::Lost || self.broke_off(Job::Write(id));
                if let Some(entry) = self.book.get_mut(id) {
                    // (With a fault that is everybody's it is the pause that gets longer.
                    // Else it is tried twice, also when the app ended in between.)
                    let mut left = !may;
                    if !ended.is_general() {
                        let times = if entry.in_vain.0 == of {
                            entry.in_vain.1
                        } else {
                            0
                        };
                        entry.in_vain = (of, times.saturating_add(1));
                        left |= !again || entry.in_vain.1 >= 2;
                    }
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
