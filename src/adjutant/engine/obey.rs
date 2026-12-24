//! What the user does in the window.

use super::*;

impl Engine {
    pub(super) fn obey(&mut self, command: Command) {
        self.stale = true;
        let orders = |book: &Book| (book.requests.about.clone(), book.requests.orders.clone());
        let before = match &command {
            Command::SetAbout(_) | Command::SaveOrder(_) => Some(orders(&self.book)),
            Command::RemoveOrder(_) | Command::MoveOrder(..) => Some(orders(&self.book)),
            _ => None,
        };
        self.does(command);
        // What is open is judged by other words from now on.
        if before.is_some_and(|before| before != orders(&self.book)) {
            self.settle = Some(Instant::now() + self.kept.rhythm.settle);
        }
    }

    fn does(&mut self, command: Command) {
        match command {
            Command::Show(id) => self.on_screen(id),
            Command::CheckNow => {
                let looking = self
                    .under_way
                    .values()
                    .any(|(job, ..)| matches!(job, Job::LookAtMail(_) | Job::LookAtTickets));
                for post in self.post.values_mut() {
                    (post.look.next, post.look.again) = (Instant::now(), looking);
                }
                if let Some(desks) = &mut self.tickets {
                    (desks.look.next, desks.look.again) = (Instant::now(), looking);
                    desks.whole = None;
                }
                if let Some(mind) = &mut self.mind {
                    (mind.until, mind.refused) = (None, None);
                }
                self.unlock();
            }
            Command::Woke => self.woke(),
            Command::Dismiss(id) => self.book.dismiss(id),
            Command::Restore(id) => self.book.restore(id),
            Command::Link(id, ticket) => {
                let linked = self.book.link(id, &ticket);
                self.did(linked);
            }
            Command::NotThis(id, ticket) => self.book.not_this(id, &ticket),
            Command::Unlink(id, what) => {
                let unlinked = self.book.unlink(id, &what);
                self.did(unlinked);
            }
            Command::DraftTicket(id) => self.draft_ticket(id),
            Command::CreateTicket {
                request,
                list,
                title,
                text,
                assign_to_me,
            } => self.create(request, list, &title, &text, assign_to_me),
            Command::Comment {
                request,
                ticket,
                text,
            } => self.comment(request, ticket, &text),
            Command::WritePrompt(id) => {
                if let Some(why) = self.cannot_ask() {
                    self.did(Err(why));
                } else if let Some(entry) = self.book.get(id) {
                    let id = entry.id;
                    self.again.insert(id);
                    self.broken.remove(&Job::Write(id));
                    if let Some(mind) = &mut self.mind {
                        mind.until = None;
                    }
                }
            }
            Command::SetPrompt(id, text) => {
                // What is still being written must not take the place of it.
                if let Some(id) = self.book.get(id).map(|entry| entry.id) {
                    self.stop(|job| *job == Job::Write(id));
                    self.writing.remove(&(id, Text::Prompt));
                    self.again.remove(&id);
                }
                self.book.set_prompt(id, &text);
            }
            Command::SetTarget(id, target) => self.book.set_target(id, target),
            Command::SetAbout(text) => {
                if let Err(why) = self.book.set_about(&text) {
                    self.did(Err(why));
                }
            }
            Command::SaveOrder(order) => {
                let saved = self.book.save_order(order);
                self.did(saved.map(|()| "The order is saved.".to_owned()));
            }
            Command::RemoveOrder(id) => self.book.remove_order(id),
            Command::MoveOrder(id, to) => self.book.move_order(id, to),
            Command::Tell(id, typed) => self.propose(id, &typed),
            Command::UseOnce(id, order) => {
                self.book.use_once(id, order);
                if self.cannot_ask().is_none()
                    && let Some(entry) = self.book.get(id)
                {
                    self.again.insert(entry.id);
                }
            }
            Command::Fetch {
                request,
                thread,
                message,
                attachment,
            } => self.fetch(request, &thread, message, attachment),
            Command::ShowUnassigned(wanted) => {
                self.book.want_unassigned(wanted);
                let looking = self.is_under_way(&Job::LookAtTickets);
                if let Some(desks) = &mut self.tickets {
                    desks.whole = None;
                    (desks.look.next, desks.look.again) = (Instant::now(), looking);
                }
            }
            Command::Projects(told) => {
                let now = self.now();
                self.book.projects_found(told, now);
                self.projects = None;
            }
            Command::Session {
                request,
                session,
                said,
            } => self.book.session(request, session, said),
            Command::ConnectMail { client, secret } => self.connect_mail(client, secret),
            Command::ConnectTickets(token) => {
                let token = Secret::new(token.reveal().trim());
                if token.reveal().is_empty() {
                    return self.did(Err("The token is empty.".into()));
                }
                self.stop(|job| *job == Job::MeetClickUp);
                let clickup = ClickUp::new(self.net.clone(), self.servers.clone(), &token);
                self.meet_clickup(clickup, true);
            }
            Command::ChooseWorkspace(id) => {
                let known = &self.book.tickets;
                let chosen = known.workspaces.iter().find(|workspace| workspace.id == id);
                let is_now = known.workspace.as_ref().is_some_and(|its| its.id == id);
                if let Some(chosen) = chosen.cloned().filter(|_| !is_now) {
                    let (me, my_id) = (known.me.clone(), known.my_id);
                    let workspaces = known.workspaces.clone();
                    self.book.forget_tickets();
                    let known = &mut self.book.tickets;
                    (known.me, known.my_id, known.workspaces) = (me, my_id, workspaces);
                    known.workspace = Some(chosen);
                    if let Some(desks) = self.tickets.take() {
                        self.has_clickup(desks.clickup);
                    }
                }
            }
            Command::ConnectClaude(key) => {
                let key = Secret::new(key.reveal().trim());
                self.stop(|job| *job == Job::MeetClaude);
                match Claude::new(&self.servers.claude, &key) {
                    Err(ended) => self.did(Err(ended.said().into())),
                    Ok(_) if key.reveal().is_empty() => {
                        self.did(Err("The key is empty.".into()));
                    }
                    Ok(claude) => self.begin(Job::MeetClaude, FREE, async move {
                        let met = claude.hello().await;
                        Told::MetClaude(claude, key, met)
                    }),
                }
            }
            Command::Disconnect(which) => self.disconnect(which),
            Command::SetLimit(limit) => {
                self.book.money.limit = Some(limit);
                (self.book.changed.money, self.book.changed.requests) = (true, true);
            }
            Command::Forget => self.forget(),
        }
    }

    pub(super) fn on_screen(&mut self, id: RequestId) {
        let before = self.book.shown;
        self.book.show(id);
        if self.book.shown != before {
            self.shown_at = Some(Instant::now());
        }
        let Some(entry) = self.book.get(id) else {
            return;
        };
        // What is known of its tickets may be half an hour old, and their comments were
        // perhaps never asked for.
        let tickets = entry.tickets.clone();
        if let Some(desks) = &mut self.tickets
            && self.book.shown != before
        {
            for id in tickets {
                let own = self
                    .book
                    .tickets
                    .known
                    .get(&id)
                    .is_some_and(|slip| slip.ticket.own);
                if !own {
                    desks.tickets.insert(id.clone());
                }
                desks.comments.insert(id);
            }
        }
        let id = entry.id;
        if self.book.shown != before {
            self.opened(id);
        }
        let Some(entry) = self.book.get(id) else {
            return;
        };
        // What came to nothing for a reason that may have passed is tried again.
        let failed = |draft: &Draft| match draft {
            Draft::Failed(why) => why != Ended::Declined.said(),
            _ => false,
        };
        if self.book.shown != before
            && (failed(&entry.prompt) || failed(&entry.reply))
            && let Some(entry) = self.book.get_mut(id)
        {
            if failed(&entry.prompt) {
                (entry.prompt_of, entry.in_vain) = (0, (0, 0));
            }
            if failed(&entry.reply) {
                entry.report_of = 0;
            }
            self.tries
                .retain(|(job, _), _| ![Job::Write(id), Job::Report(id)].contains(job));
        }
    }

    /// The user has opened a request: what was held back because nobody had asked for it,
    /// or given up, is done now.
    fn opened(&mut self, id: RequestId) {
        self.book.judge_again(id, Ended::Declined.said());
        let Some(entry) = self.book.get(id) else {
            return;
        };
        let threads = entry.threads.iter().cloned().map(Subject::Mail);
        let tickets = entry.tickets.iter().cloned().map(Subject::Ticket);
        let subjects: Vec<Subject> = threads.chain(tickets).collect();
        let is_often = entry.rewritten.1 > 0;
        for subject in subjects {
            self.judged.remove(&subject);
            self.broken.remove(&Job::Sort(subject));
        }
        for job in [Job::Write(id), Job::Report(id)] {
            self.broken.remove(&job);
        }
        if is_often && let Some(entry) = self.book.get_mut(id) {
            entry.rewritten = Default::default();
        }
    }

    /// Why Claude cannot be asked for something that the user wants now.
    pub(super) fn cannot_ask(&self) -> Option<String> {
        let Some(mind) = &self.mind else {
            return Some("Connect Claude first.".into());
        };
        if let Some((why, _)) = &mind.refused {
            return Some(why.clone());
        }
        (!self.affords(1, false)).then(|| "This month's limit for Claude is reached.".to_owned())
    }

    pub(super) fn draft_ticket(&mut self, id: RequestId) {
        if let Some(why) = self.cannot_ask() {
            return self.did(Err(why));
        }
        let user = self.user();
        let Some(entry) = self.book.get(id) else {
            return;
        };
        let question = asking::new_ticket(&user, &self.book.brief(entry, None));
        let Some((claude, _, cost)) = self.ready(&question, false) else {
            return self.did(Err("This month's limit for Claude is reached.".into()));
        };
        self.begin(Job::DraftTicket(id), cost, async move {
            let answered = claude.ask(&question, |_| ()).await;
            Told::DraftedTicket(id, answered)
        });
    }

    pub(super) fn propose(&mut self, id: RequestId, typed: &str) {
        let typed = plain(typed, 4_000);
        if typed.trim().is_empty() {
            return;
        }
        if let Some(why) = self.cannot_ask() {
            return self.did(Err(why));
        }
        let (user, moment) = (self.user(), self.moment());
        let requests = self.book.view(moment, &HashMap::new());
        let at = self.book.get(id).map(|entry| entry.id);
        let Some(request) = requests.iter().find(|request| Some(request.id) == at) else {
            return;
        };
        // Everything it could be opened in that the user may have meant: where it is
        // opened now, what other orders name, what sounds like what was typed, and all
        // projects.
        let atlas = &self.book.atlas;
        let mut targets: Vec<Target> = Vec::new();
        let orders = user.orders.iter().filter_map(|order| order.target.clone());
        let typed_ones = places::likely(&typed, atlas, None, moment.now);
        let projects = atlas.groups().take(20).flatten();
        let projects = projects.map(|project| Target::New(project.place.clone()));
        let all = (request.target.iter().chain(&request.others).cloned())
            .chain(orders)
            .chain(typed_ones)
            .chain(projects);
        for target in all {
            if !targets.contains(&target) {
                targets.push(target);
            }
        }
        let subject = request
            .threads
            .last()
            .map_or("", |thread| thread.subject.as_str());
        let by = request.order;
        let wish = Wish {
            typed: &typed,
            title: &request.title,
            asked: &request.asked,
            who: &request.who,
            subject,
            by: by
                .and_then(|id| user.orders.iter().position(|o| o.id == id))
                .map(|at| at + 1),
            targets: &targets,
        };
        let question = asking::propose(&user, &wish);
        let Some((claude, _, cost)) = self.ready(&question, false) else {
            return self.did(Err("This month's limit for Claude is reached.".into()));
        };
        let (id, orders) = (request.id, user.orders);
        // (What was typed last counts.)
        self.stop(|job| *job == Job::Propose(id));
        self.begin(Job::Propose(id), cost, async move {
            let answered = claude.ask(&question, |_| ()).await;
            Told::Proposed(id, targets, orders, answered)
        });
    }

    pub(super) fn create(
        &mut self,
        id: RequestId,
        list: String,
        title: &str,
        text: &str,
        mine: bool,
    ) {
        let title = line(title, 500);
        let text = plain(text, 50_000);
        let known = self.book.tickets.lists.iter().any(|its| its.id == list);
        let wrong = match (&self.tickets, title.is_empty(), known) {
            (None, _, _) => Some("Connect ClickUp first."),
            (_, true, _) => Some("The ticket has no title."),
            (_, _, false) => Some("Choose the list it goes in."),
            _ if self.is_under_way(&Job::Create(id)) => Some("It's already being created."),
            _ => None,
        };
        if let Some(wrong) = wrong {
            self.wrote(id, None, false);
            return self.did(Err(wrong.into()));
        }
        let Some(clickup) = self.tickets.as_ref().map(|desks| desks.clickup.clone()) else {
            return;
        };
        // Written down first: if the app ends before there is an answer, the user is
        // told.
        self.book.requests.sending.push(title.clone());
        self.write_one(REQUESTS);
        let me = self.book.tickets.my_id;
        self.begin(Job::Create(id), FREE, async move {
            let made = clickup
                .create(&list, &title, &text, mine.then_some(me), me)
                .await;
            Told::Created(id, title, made)
        });
    }

    pub(super) fn comment(&mut self, request: RequestId, ticket: String, text: &str) {
        let text = plain(text, 50_000).trim().to_owned();
        let entry = self.book.get(request);
        let wrong = match (&self.tickets, entry) {
            (None, _) => Some("Connect ClickUp first."),
            (_, Some(entry)) if !entry.tickets.contains(&ticket) => {
                Some("That ticket no longer belongs to this request.")
            }
            (_, None) => Some("That request no longer exists."),
            _ if text.is_empty() => Some("The comment is empty."),
            _ if self.is_under_way(&Job::Comment(ticket.clone())) => {
                Some("The comment is already being sent.")
            }
            _ => None,
        };
        if let Some(wrong) = wrong {
            self.wrote(request, Some(ticket), false);
            return self.did(Err(wrong.into()));
        }
        let Some(clickup) = self.tickets.as_ref().map(|desks| desks.clickup.clone()) else {
            return;
        };
        self.book.requests.sending.push(text.clone());
        self.write_one(REQUESTS);
        self.begin(Job::Comment(ticket.clone()), FREE, async move {
            let made = clickup.comment(&ticket, &text).await;
            Told::Commented(request, ticket, text, made)
        });
    }

    /// What is on its way to ClickUp while the account goes: nobody will hear any more
    /// whether it got there.
    fn cut_off(&mut self, by: &str) {
        let of = |ticket: &String| {
            let mut entries = self.book.requests.entries.iter();
            let entry = entries.find(|entry| entry.tickets.contains(ticket))?;
            Some((entry.id, Some(ticket.clone())))
        };
        let cut: Vec<_> = (self.under_way.values())
            .filter_map(|(job, ..)| match job {
                Job::Create(id) => Some((*id, None)),
                Job::Comment(ticket) => of(ticket),
                _ => None,
            })
            .collect();
        self.stop(|job| matches!(job, Job::Create(_) | Job::Comment(_)));
        for (request, ticket) in cut {
            self.wrote(request, ticket, false);
        }
        self.lost(by);
    }

    /// What was being made when the app ended the last time, or when something else cut it
    /// off, may be there or not.
    pub(super) fn lost(&mut self, by: &str) {
        for what in std::mem::take(&mut self.book.requests.sending) {
            self.book.changed.requests = true;
            self.did(Err(format!(
                "{by} while \u{201c}{}\u{201d} was being sent to ClickUp: it may be \
                 there or not. Look there before you send it again.",
                cut(&line(&what, 200), 60)
            )));
        }
    }

    pub(super) fn fetch(
        &mut self,
        request: RequestId,
        thread: &str,
        message: usize,
        attachment: String,
    ) {
        let found = self.book.get(request).and_then(|entry| {
            let id = entry.threads.iter().find(|id| id.1 == thread)?;
            let messages = &self.book.letters(id)?.thread.messages;
            // (There may be a new message since the window was told of them: it is known
            // by its id wherever it is.)
            let all = messages.get(message).into_iter().chain(messages);
            let mut all = all.flat_map(|message| &message.attached);
            let its = all.find(|its| its.id == attachment)?.clone();
            Some((id.clone(), its))
        });
        let refuse = |engine: &mut Self, why: &str| {
            engine.desk.say(Event::Fetched {
                request,
                attachment: attachment.clone(),
                path: Err(why.to_owned()),
            });
        };
        let Some((ThreadId(address, _), its)) = found else {
            return refuse(self, "That attachment no longer exists.");
        };
        if its.bytes > gmail::ATTACHMENT_MOST {
            return refuse(
                self,
                "It's larger than 25 MB. Open the mail in Gmail to get it.",
            );
        }
        let path = self.store.fetched(&its.id, &harmless(&its.name));
        // (It was fetched before: a mail does not change.)
        if path.is_file() {
            return self.desk.say(Event::Fetched {
                request,
                attachment,
                path: Ok(path),
            });
        }
        let Some(gmail) = self.post.get(&address).map(|post| post.gmail.clone()) else {
            return refuse(self, "Its account isn't connected.");
        };
        self.begin(Job::Attachment(its.id.clone()), FREE, async move {
            let fetched = match gmail.attachment(&its.id).await {
                Ok(bytes) => store::put_fetched(&path, &bytes)
                    .map(|()| path)
                    .map_err(|_| "It couldn't be saved.".to_owned()),
                Err(Failure::TooLarge) => {
                    Err("It's larger than 25 MB. Open the mail in Gmail to get it.".to_owned())
                }
                Err(Failure::No(404, _)) => Err("Gmail no longer has it.".to_owned()),
                Err(failure) => Err(gmail::said(&failure).0),
            };
            Told::Attachment(request, attachment, fetched)
        });
    }

    pub(super) fn connect_mail(&mut self, client: String, secret: Secret) {
        // (Begun again: the page from before is not waited for any more.)
        self.stop(|job| *job == Job::SignIn);
        let (net, servers, tell) = (self.net.clone(), self.servers.clone(), self.tell.clone());
        self.begin(Job::SignIn, FREE, async move {
            let open = |page| {
                let _ = tell.send(Told::Page(page));
            };
            Told::SignedIn(gmail::sign_in(&net, &servers, &client, &secret, open).await)
        });
    }

    /// Accounts whose key could not be had are tried again.
    pub(super) fn unlock(&mut self) {
        if !self.locked.is_empty() && !self.is_under_way(&Job::Keys) {
            self.locked.clear();
            self.keys_read = false;
            self.post.clear();
            self.read_keys();
        }
    }

    pub(super) fn disconnect(&mut self, which: Which) {
        self.locked.retain(|(its, _)| *its != which);
        match which {
            // The one that is being connected, which has no address yet.
            Which::Mail(address) if address.is_empty() => {
                self.stop(|job| *job == Job::SignIn);
                return;
            }
            Which::Mail(address) => {
                self.stop(|job| {
                    *job == Job::LookAtMail(address.clone()) || matches!(job, Job::Attachment(_))
                });
                self.post.remove(&address);
                self.book.forget_mail(&address);
                self.forget_fetched();
                self.unwritten.retain(|id| id.0 != address);
                self.turn();
                self.remove_key(keys::mail(&address));
            }
            Which::Tickets => {
                self.cut_off("ClickUp was disconnected");
                self.stop(|job| {
                    let its = [Job::LookAtTickets, Job::Lists, Job::MeetClickUp];
                    its.contains(job) || matches!(job, Job::Ticket(_) | Job::Comments(_))
                });
                self.tickets = None;
                self.book.forget_tickets();
                self.turn();
                self.remove_key(keys::TICKETS.into());
            }
            Which::Claude => {
                self.stop(is_of_claude);
                self.stop(|job| *job == Job::MeetClaude);
                self.writing.clear();
                self.again.clear();
                if let Some(mind) = self.mind.take() {
                    self.give_up_batches(&mind.claude);
                }
                self.turn();
                self.remove_key(keys::CLAUDE.into());
            }
        }
        // It is gone from the disk now, and not in a while; also from what was put aside
        // because it could not be read.
        self.write(true);
        self.store.forget_aside();
        if self
            .store
            .forget_threads(&self.book.accounts().mail)
            .is_err()
        {
            self.did(Err("Some of its mail couldn't be deleted.".into()));
        }
    }

    /// Without the key nobody can fetch what was handed in: it is stopped, and deleted if
    /// it is done.
    pub(super) fn give_up_batches(&mut self, claude: &Claude) {
        for batch in std::mem::take(&mut self.book.requests.batches) {
            self.book.changed.requests = true;
            // (One whose answer was lost, and that was not found yet, is not looked for any
            // more: it is taken to be paid for.)
            let its = batch.doubtful.then(|| batch.clone());
            match batch.id {
                Some(id) => self.give_up_batch(claude.clone(), id, its),
                None if self.is_under_way(&Job::HandIn) => {}
                None => self.pay(batch.about, true),
            }
        }
    }

    /// `doubtful`: it may be somebody else's, and is only deleted if it can be seen to be
    /// this one.
    pub(super) fn give_up_batch(&mut self, claude: Claude, id: String, doubtful: Option<Batch>) {
        self.begin(Job::Delete(id.clone()), FREE, async move {
            if let Some(its) = doubtful {
                let answers = claude.fetch(&id).await.ok().flatten().unwrap_or_default();
                let is_ours = its.has(answers.iter().map(|(name, _)| name));
                return Told::Deleted(id.clone(), is_ours && claude.delete(&id).await);
            }
            claude.cancel(&id).await;
            // (It ends a moment after it was told to, and can be deleted only then.)
            for wait in [0, 5, 20, 60, 300] {
                tokio::time::sleep(Duration::from_secs(wait)).await;
                if claude.delete(&id).await {
                    return Told::Deleted(id, true);
                }
            }
            Told::Deleted(id, false)
        });
    }

    pub(super) fn forget_fetched(&self) {
        let accounts = &self.book.mail.accounts;
        let known: BTreeSet<&str> = (accounts.iter())
            .flat_map(|account| account.threads.values())
            .flat_map(|letters| letters.ids.iter().map(String::as_str))
            .collect();
        self.store.forget_fetched(|message| known.contains(message));
    }

    /// Everything is deleted: what is kept, and every key.
    pub(super) fn forget(&mut self) {
        let mut names = vec![keys::CLAUDE.to_owned(), keys::TICKETS.to_owned()];
        let accounts = self.book.mail.accounts.iter();
        names.extend(accounts.map(|account| keys::mail(&account.address)));
        self.cut_off("Adjutant was reset");
        let mind = self.mind.take();
        // (All that is under way is for something that is not there any more. But a key
        // that is being kept is removed after that, and what is being handed in is deleted
        // once it is.)
        self.stop(|job| !matches!(job, Job::KeepKey(_) | Job::HandIn));
        if let Some(mind) = mind {
            self.give_up_batches(&mind.claude);
        }
        self.post.clear();
        self.tickets = None;
        self.locked.clear();
        self.writing.clear();
        self.again.clear();
        self.tries.clear();
        self.polled.clear();
        self.broken.clear();
        self.judged.clear();
        self.unwritten.clear();
        self.full = false;
        self.gather = None;
        self.in_vain = (0, None);
        self.settle = None;
        self.shown_at = None;
        // (The numbers go on: a session may still know its request by one.)
        let next = self.book.requests.next;
        let requests = store::Requests {
            next,
            ..store::Requests::default()
        };
        let now = self.now();
        let files = Files {
            requests,
            ..Files::default()
        };
        self.book = Book::new(files, now);
        self.unsaved.clear();
        let emptied = self.store.empty();
        self.turn();
        for name in names {
            self.remove_key(name);
        }
        self.write(true);
        // (Said once the keys are gone too.)
        self.farewell = Some(match emptied {
            Ok(()) => Ok("Everything Adjutant kept has been deleted.".into()),
            Err(_) => Err("Not everything Adjutant kept could be deleted.".into()),
        });
    }
}
