//! What came of the things that were under way: put in the book, paid for, told to the
//! user, or tried again later.

use super::*;

impl Engine {
    /// `unasked`: it was for something that nobody had asked for.
    pub(super) fn hear(&mut self, told: Told, unasked: bool) {
        self.stale = true;
        let (now, rhythm) = (self.now(), self.kept.rhythm);
        match told {
            Told::Keys(ring) => self.take_keys(*ring),
            Told::KeyKept(name, false, removed) => {
                self.key_removed(&name, removed);
                // (What was to be said once all of them are gone.)
                if self.count(|job| matches!(job, Job::KeepKey(_))) == 0
                    && let Some(result) = self.farewell.take()
                    && (result.is_err() || self.book.going.is_empty())
                {
                    self.did(result);
                }
            }
            Told::KeyKept(_, true, Ok(())) => {}
            Told::KeyKept(_, true, Err(why)) => self.did(Err(format!(
                "The Keychain could not be changed ({why}). What you connected works until \
                 HexCode ends."
            ))),
            Told::Page(page) => self.desk.say(Event::Open(page)),
            Told::SignedIn(Ok((address, gmail))) => {
                let address = address.to_lowercase();
                let grant = gmail.grant().to_secret();
                let accounts = &mut self.book.mail.accounts;
                match accounts
                    .iter_mut()
                    .find(|account| account.address == address)
                {
                    Some(account) => account.refused = None,
                    None => accounts.push(Mailbox {
                        address: address.clone(),
                        ..Mailbox::default()
                    }),
                }
                self.book.changed.mail = true;
                self.has_mail(address.clone(), gmail);
                self.keep_key(keys::mail(&address), grant);
                self.did(Ok(format!("{address} is connected.")));
            }
            Told::SignedIn(Err(why)) => self.did(Err(why)),
            Told::Mail(address, turn, found) => {
                if self
                    .post
                    .get(&address)
                    .is_some_and(|post| post.turn == turn)
                {
                    match found {
                        MailFound::Thread(letters, unread, whole) => {
                            let id = letters.thread.id.clone();
                            self.book.thread_found(&address, *letters, unread);
                            match whole {
                                true => self.book.thread_had(&address, &id),
                                false => self.book.thread_left(&address, &id, now),
                            }
                        }
                        MailFound::Left(id) => self.book.thread_left(&address, &id, now),
                        MailFound::Gone(id) => self.book.thread_gone(&address, &id),
                        MailFound::Seen(id) => self.book.thread_seen(&address, &id),
                    }
                }
            }
            Told::MailLooked(address, turn, looked) => {
                let Some(post) = self.post.get_mut(&address).filter(|post| post.turn == turn)
                else {
                    return;
                };
                let accounts = &mut self.book.mail.accounts;
                let account = accounts
                    .iter_mut()
                    .find(|account| account.address == address);
                match looked {
                    Ok(looked) => {
                        post.look.went_well(&rhythm, now);
                        // (It moves with whatever happens there, but the file is not written
                        // for that alone each time: from a little earlier nothing is missed.)
                        if let Some(account) = account
                            && account.history != Some(looked.history)
                        {
                            let first = account.history.is_none();
                            account.history = Some(looked.history);
                            if first || post.kept.is_none_or(|at| at.elapsed() > HISTORY_KEPT) {
                                post.kept = Some(Instant::now());
                                self.book.changed.mail = true;
                            }
                        }
                        self.prune(looked.at.unwrap_or(now));
                    }
                    Err(failure) => {
                        let (words, over) = gmail::said(&failure);
                        let wait = match failure {
                            Failure::Busy(wait) => wait,
                            _ => None,
                        };
                        post.look
                            .went_wrong(&rhythm, wait, words.clone(), failure.passing());
                        if let Some(account) = account.filter(|_| over) {
                            account.refused = Some(words);
                            self.book.changed.mail = true;
                        }
                    }
                }
            }
            Told::MetClickUp(clickup, by_user, met) => self.met_clickup(clickup, by_user, met),
            Told::Tickets(turn, wanted, looked) => self.tickets_looked(turn, &wanted, looked),
            Told::Ticket(turn, id, slip) => {
                if self
                    .tickets
                    .as_ref()
                    .is_some_and(|desks| desks.turn == turn)
                {
                    match slip {
                        Ok(slip) => self.book.ticket_found(slip, false),
                        Err(Failure::No(404 | 403, _)) => self.book.ticket_gone(&id),
                        Err(_) => {}
                    }
                }
            }
            Told::Comments(turn, id, updated, comments) => {
                let desks = self.tickets.as_mut().filter(|desks| desks.turn == turn);
                match (desks, comments) {
                    (Some(_), Ok(comments)) => self.book.comments_found(&id, updated, comments),
                    (Some(desks), Err(_)) => {
                        desks.left.insert(id, Instant::now() + rhythm.look);
                    }
                    (None, _) => {}
                }
            }
            Told::Lists(turn, lists) => {
                let desks = self.tickets.as_mut().filter(|desks| desks.turn == turn);
                match (desks, lists) {
                    (Some(_), Ok(lists)) => {
                        self.book.tickets.lists = lists;
                        self.book.changed.tickets = true;
                    }
                    (Some(desks), Err(_)) => desks.lists = Instant::now() + rhythm.look * 5,
                    _ => {}
                }
            }
            Told::MetClaude(claude, key, met) => match met {
                Ok(()) => {
                    self.has_claude(claude, &key);
                    self.keep_key(keys::CLAUDE.into(), key);
                    self.did(Ok("Claude is connected.".into()));
                }
                Err(ended) => self.did(Err(ended.said().into())),
            },
            Told::Sorted(turn, subject, of, choices, answered) => {
                self.pay(answered.cost, unasked);
                if self.is_mind(turn) {
                    self.sorted(&subject, of, &choices, answered.text);
                }
            }
            Told::Partly(id, text, so_far) => {
                if let Some(there) = self.writing.get_mut(&(id, text)) {
                    *there = so_far;
                }
            }
            Told::Written(turn, id, of, choices, answered) => {
                self.pay(answered.cost, unasked);
                self.writing.remove(&(id, Text::Prompt));
                if self.is_mind(turn) {
                    let was = self.book.get(id).map(|entry| entry.prompt.clone());
                    let failed = answered.text.as_ref().err().map(|ended| ended.said());
                    self.prompt_came(id, of, &choices, answered.text);
                    // One that was to be written again and was not is still there.
                    if let (Some(words), Some(Draft::Ready(_))) = (failed, was) {
                        self.did(Err(words.to_owned()));
                    }
                }
            }
            Told::Reported(turn, id, of, answered) => {
                self.pay(answered.cost, unasked);
                self.writing.remove(&(id, Text::Update));
                self.writing.remove(&(id, Text::Reply));
                if self.is_mind(turn) {
                    self.reported(id, of, answered.text);
                }
            }
            Told::DraftedTicket(request, answered) => {
                self.pay(answered.cost, unasked);
                let text = answered
                    .text
                    .and_then(|text| asking::drafted_ticket(&text).ok_or(Ended::Shapeless));
                match text {
                    Ok((title, text)) => {
                        self.answered();
                        self.desk.say(Event::TicketDraft {
                            request,
                            title,
                            text,
                        });
                    }
                    Err(ended) => {
                        self.declined(ended);
                        self.did(Err(ended.said().into()));
                    }
                }
            }
            Told::Proposed(request, targets, orders, answered) => {
                self.pay(answered.cost, unasked);
                let order = answered.text.and_then(|text| {
                    asking::proposed(&text, &orders, &targets).ok_or(Ended::Shapeless)
                });
                match order {
                    Ok((order, was)) => {
                        self.answered();
                        self.desk.say(Event::OrderDraft {
                            request,
                            order,
                            was,
                        });
                    }
                    Err(ended) => {
                        self.declined(ended);
                        self.did(Err(ended.said().into()));
                    }
                }
            }
            Told::HandedIn(claude, turn, word, about, handed) => {
                self.handed_in(claude, turn, &word, about, handed);
            }
            Told::Sought(turn, word, found) => {
                if self.is_mind(turn) {
                    self.sought(&word, found);
                }
            }
            Told::Fetched(turn, id, answers) => {
                if self.is_mind(turn) {
                    self.batch_fetched(&id, answers);
                }
            }
            Told::Deleted(id, gone) => {
                if gone {
                    let batches = &mut self.book.requests.batches;
                    batches.retain(|batch| batch.id.as_ref() != Some(&id));
                    self.polled.remove(&id);
                    self.book.changed.requests = true;
                }
            }
            Told::Created(request, title, made) => {
                self.wrote(request, None, made.is_ok());
                self.book.requests.sending.retain(|its| *its != title);
                self.book.changed.requests = true;
                match made {
                    Ok(slip) => {
                        let (id, name) = (slip.ticket.id.clone(), slip.ticket.name.clone());
                        // (ClickUp may have been disconnected since.)
                        if self.tickets.is_some() {
                            self.created(request, slip);
                        }
                        let words = match self.book.link(request, &id) {
                            Ok(_) => format!("{name} was created."),
                            // (The request is gone, but the ticket is there.)
                            Err(_) => format!("{name} was created, but isn't linked."),
                        };
                        self.did(Ok(words));
                    }
                    Err(why) => self.did(Err(why)),
                }
            }
            Told::Commented(request, ticket, text, made) => {
                self.wrote(request, Some(ticket.clone()), made.is_ok());
                self.book.requests.sending.retain(|its| *its != text);
                self.book.changed.requests = true;
                match made {
                    Ok(()) => {
                        self.book.commented(&ticket, &text, now);
                        if let Some(entry) = self.book.get_mut(request) {
                            // It is there now, and is not to be sent twice.
                            entry.update = Draft::None;
                            entry.settled |= entry.threads.is_empty();
                        }
                        self.did(Ok("The comment is in ClickUp.".into()));
                    }
                    Err(why) => self.did(Err(why)),
                }
            }
            Told::Attachment(request, attachment, path) => self.desk.say(Event::Fetched {
                request,
                attachment,
                path,
            }),
        }
    }

    fn prune(&mut self, now: SystemTime) {
        // (What was attached to a mail goes with it.)
        if self.book.prune(now) {
            self.forget_fetched();
        }
    }

    pub(super) fn met_clickup(
        &mut self,
        clickup: ClickUp,
        by_user: bool,
        met: Result<(u64, Person, Vec<Workspace>), Failure>,
    ) {
        let rhythm = self.kept.rhythm;
        let (id, me, workspaces) = match met {
            Ok((_, _, workspaces)) if workspaces.is_empty() => {
                self.did(Err("This token has no ClickUp workspace.".into()));
                return;
            }
            Ok(met) => met,
            Err(failure) => {
                let (words, over) = clickup::said(&failure);
                match self.tickets.as_mut().filter(|_| !by_user) {
                    Some(desks) => {
                        let passing = failure.passing();
                        (desks.look).went_wrong(&rhythm, None, words.clone(), passing);
                        if over {
                            self.book.tickets.refused = Some(words);
                            self.book.changed.tickets = true;
                        }
                    }
                    // (What was connected before stays as it was.)
                    None => self.did(Err(words)),
                }
                return;
            }
        };
        let known = &mut self.book.tickets;
        let before = known
            .workspace
            .as_ref()
            .map(|workspace| workspace.id.clone());
        let same = workspaces.iter().find(|w| Some(&w.id) == before.as_ref());
        // (What is known of somebody else's tickets, or of another workspace, is of no
        // use.)
        if id != known.my_id || same.is_none() {
            self.book.forget_tickets();
        }
        let known = &mut self.book.tickets;
        known.workspace = same.or(workspaces.first()).cloned();
        (known.my_id, known.me) = (id, me);
        known.refused = None;
        let name = known
            .workspace
            .as_ref()
            .map(|w| w.name.clone())
            .unwrap_or_default();
        known.workspaces = workspaces;
        self.book.changed.tickets = true;
        let key = clickup.token().clone();
        self.has_clickup(clickup);
        if by_user {
            self.keep_key(keys::TICKETS.into(), key);
            self.did(Ok(format!("ClickUp is connected: {name}.")));
        }
    }

    pub(super) fn tickets_looked(
        &mut self,
        turn: u64,
        wanted: &Wanted,
        looked: Result<TicketsLooked, Failure>,
    ) {
        let (now, rhythm) = (self.now(), self.kept.rhythm);
        let Some(desks) = self.tickets.as_mut().filter(|desks| desks.turn == turn) else {
            return;
        };
        let looked = match looked {
            Ok(looked) => looked,
            Err(failure) => {
                let (words, over) = clickup::said(&failure);
                let wait = match failure {
                    Failure::Busy(wait) => wait,
                    _ => None,
                };
                desks
                    .look
                    .went_wrong(&rhythm, wait, words.clone(), failure.passing());
                if over {
                    self.book.tickets.refused = Some(words);
                    self.book.changed.tickets = true;
                }
                return;
            }
        };
        desks.look.went_well(&rhythm, now);
        let first = self.book.tickets.until == 0;
        if wanted.since.is_none() {
            desks.whole = Some(Instant::now());
        }
        let found: BTreeSet<String> = looked.tickets.iter().map(|s| s.ticket.id.clone()).collect();
        for slip in looked.tickets {
            self.book.ticket_found(slip, first);
        }
        if looked.whole {
            let missing = self.book.missing(&found);
            if let Some(desks) = &mut self.tickets {
                desks
                    .tickets
                    .extend(missing.into_iter().take(MISSING_AT_ONCE));
            }
        }
        // (Never 0: the first look is over.) It moves with each look, but the file is not
        // written for that alone: from a little earlier nothing is missed.
        self.book.tickets.until = looked.until.max(1);
        if let Some(desks) = &mut self.tickets
            && (first || looked.until.abs_diff(desks.kept) > UNTIL_KEPT)
        {
            desks.kept = looked.until;
            self.book.changed.tickets = true;
        }
        self.prune(looked.at.unwrap_or(now));
    }

    pub(super) fn sorted(
        &mut self,
        subject: &Subject,
        of: u64,
        choices: &Choices,
        text: Result<String, Ended>,
    ) {
        let people = match subject {
            Subject::Mail(id) => self.book.letters(id).map(|letters| letters.people.clone()),
            Subject::Ticket(_) => None,
        };
        let now = self.now();
        let sorted = text.and_then(|text| {
            asking::sorted(&text, &people.unwrap_or_default(), choices, now).ok_or(Ended::Shapeless)
        });
        match sorted {
            Ok(mut sorted) => {
                self.answered();
                sorted.of = of;
                self.book.sorted(subject, sorted);
            }
            Err(ended) => {
                let again = self.declined(ended);
                let job = Job::Sort(subject.clone());
                if ended.is_general() {
                    // (It was not judged at all.)
                    self.judged.remove(subject);
                }
                // A shape that was not kept to may be the next time.
                let again = match ended {
                    Ended::Lost => self.broke_off(job),
                    _ => (again && ended.is_general()) || !self.enough(&job, of),
                };
                if !again || ended == Ended::Declined {
                    self.book.not_sorted(subject, of, ended.said());
                }
            }
        }
    }

    pub(super) fn reported(&mut self, id: RequestId, of: u64, text: Result<String, Ended>) {
        let text = text.and_then(|text| asking::reported(&text).ok_or(Ended::Shapeless));
        let (update, reply) = match text {
            Ok((update, reply)) => {
                self.answered();
                (Draft::Ready(update), Draft::Ready(reply))
            }
            Err(ended) => {
                let again = self.declined(ended);
                let job = Job::Report(id);
                let again = match ended {
                    Ended::Lost => self.broke_off(job),
                    _ => again && !self.enough(&job, of),
                };
                if again {
                    return;
                }
                let failed = Draft::Failed(ended.said().to_owned());
                (failed.clone(), failed)
            }
        };
        let some = |draft: Draft| match draft {
            Draft::Ready(text) if text.is_empty() => Draft::None,
            draft => draft,
        };
        if let Some(entry) = self.book.get_mut(id)
            && Book::report_basis(entry) == of
        {
            (entry.update, entry.reply) = (some(update), some(reply));
            entry.report_of = of;
        }
    }

    fn handed_in(
        &mut self,
        claude: Claude,
        turn: u64,
        word: &str,
        about: u64,
        handed: Result<String, Ended>,
    ) {
        if !self.is_mind(turn) {
            // The key was taken away while it was on its way: it is not to stay there.
            match handed {
                Ok(id) => self.give_up_batch(claude, id, None),
                Err(Ended::Lost) => self.pay(about, true),
                Err(_) => {}
            }
            return;
        }
        let batches = &mut self.book.requests.batches;
        let is_it = |batch: &Batch| batch.id.is_none() && batch.word() == word;
        let Some(at) = batches.iter().position(is_it) else {
            return;
        };
        let gather = self.kept.rhythm.gather;
        match handed {
            Ok(id) => {
                batches[at].id = Some(id.clone());
                self.answered();
                self.in_vain = (0, None);
                self.polled.insert(id, Instant::now());
            }
            // It may be there, and paid for: it is looked for, a little later.
            Err(Ended::Lost) => {
                self.book.requests.lost = Some(batches[at].made);
                self.polled.insert(word.to_owned(), Instant::now());
                self.declined(Ended::Lost);
            }
            // The same; but if it is not there then it never was, and nothing is paid.
            Err(ended @ Ended::Fault(500..)) => {
                batches[at].about = 0;
                self.polled.insert(word.to_owned(), Instant::now());
                self.declined(ended);
            }
            Err(ended) => {
                // Nothing is wrong with the requests; but it is not tried again and again.
                batches.remove(at);
                self.declined(ended);
                let times = self.in_vain.0;
                let wait = gather * 2u32.pow(times.min(6));
                self.in_vain = (times + 1, Some(Instant::now() + wait));
            }
        }
        self.book.changed.requests = true;
        // (It is paid for: it must not be forgotten if the app ends now.)
        self.write_one(REQUESTS);
    }

    pub(super) fn batch_fetched(
        &mut self,
        id: &str,
        answers: Result<Option<Vec<(String, Answered)>>, Ended>,
    ) {
        let batches = &mut self.book.requests.batches;
        let is_it = |batch: &Batch| batch.id.as_deref() == Some(id) && !batch.read;
        let Some(at) = batches.iter().position(is_it) else {
            return;
        };
        let batch = &mut batches[at];
        let is_ours =
            |answers: &[(String, Answered)]| batch.has(answers.iter().map(|(name, _)| name));
        let answers = match answers {
            Ok(None) => {
                self.answered();
                return;
            }
            // Somebody else's, who uses the same key, or it has gone since: ours is looked
            // for again.
            Err(Ended::Dropped) if batch.doubtful => {
                batch.id = None;
                self.others.insert(id.to_owned());
                self.book.changed.requests = true;
                return;
            }
            Ok(Some(answers)) if batch.doubtful && !is_ours(&answers) => {
                batch.id = None;
                self.others.insert(id.to_owned());
                self.book.changed.requests = true;
                return;
            }
            Ok(Some(answers)) => answers,
            // It is gone, whoever deleted it: what it was for is written anew.
            Err(Ended::Dropped) => {
                let about = batch.about;
                batches.remove(at);
                self.book.changed.requests = true;
                self.pay(about, true);
                return;
            }
            Err(ended) => {
                self.declined(ended);
                return;
            }
        };
        (batch.read, batch.doubtful) = (true, false);
        let mut items = std::mem::take(&mut batch.items);
        self.answered();
        let mut came = Vec::new();
        for (name, answered) in answers {
            self.pay(answered.cost, true);
            if let Some(at) = items.iter().position(|item| item.name == name) {
                came.push((items.swap_remove(at), answered.text));
            }
        }
        // (One that there is no answer to is not waited for.)
        came.extend(items.into_iter().map(|item| (item, Err(Ended::Dropped))));
        for (item, text) in came {
            let Some(entry) = self.book.get(item.request) else {
                continue;
            };
            // It was written in the meantime, by the user or because they looked at it;
            // or there is more to say now.
            let id = entry.id;
            let settled = entry.prompt_by_user
                || entry.prompt_of == item.of
                || self.book.prompt_basis(entry) != item.of
                || self.is_under_way(&Job::Write(id));
            if !settled {
                self.prompt_came(id, item.of, &item.choices, text);
            }
        }
        self.polled.remove(id);
        // What was paid for is written down before it is deleted there.
        self.write_one(MONEY);
        self.write_one(REQUESTS);
    }

    /// A ticket the user has made is there at once, whoever has it.
    pub(super) fn created(&mut self, request: RequestId, mut slip: Slip) {
        (slip.heard, slip.checked) = (slip.updated, slip.updated);
        book::known(&mut slip);
        let id = slip.ticket.id.clone();
        self.book.tickets.known.insert(id.clone(), slip);
        self.book.changed.tickets = true;
        if self.book.get(request).is_none() {
            // (Told as if it had been found.)
            if let Some(slip) = self.book.tickets.known.remove(&id) {
                self.book.ticket_found(slip, true);
            }
        }
    }
}
