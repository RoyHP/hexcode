//! An engine that has nothing behind it: made-up requests, and an answer to every
//! command as the real one would give. It is for tests and pictures; nothing here
//! talks to anybody, and nothing is kept.

use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

use super::*;

/// What there is to show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scene {
    /// A morning's mail and tickets.
    #[default]
    Usual,
    /// Everything is connected, and nobody wants anything.
    Nothing,
    /// Nothing is connected yet.
    Unconnected,
    /// Very many requests, and very long ones.
    Crowded,
    /// The usual ones, with a mail thread that has gone on for a while.
    Long,
}

impl Scene {
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "" | "usual" => Self::Usual,
            "nothing" => Self::Nothing,
            "unconnected" => Self::Unconnected,
            "crowded" => Self::Crowded,
            "long" => Self::Long,
            _ => return None,
        })
    }
}

/// Start one on a thread of its own.
pub fn start(scene: Scene, wake: Arc<dyn Fn() + Send + Sync>) -> Adjutant {
    let (window, desk) = pair(wake);
    let mut engine = Engine::new(scene, desk);
    std::thread::spawn(move || {
        while let Some(command) = engine.desk.commands.blocking_recv() {
            engine.answer(command);
        }
    });
    window
}

pub struct Engine {
    pub desk: Desk,
    pub view: View,
    next: u64,
}

fn ago(minutes: u64) -> Option<SystemTime> {
    SystemTime::now().checked_sub(Duration::from_secs(minutes * 60))
}

fn workspace(name: &str) -> Workspace {
    Workspace {
        id: name.to_lowercase(),
        name: name.to_owned(),
    }
}

pub fn place(machine: &str, dir: &str) -> Place {
    Place {
        machine: (!machine.is_empty()).then(|| machine.to_owned()),
        dir: dir.to_owned(),
    }
}

fn new_in(machine: &str, dir: &str) -> Option<Target> {
    Some(Target::New(place(machine, dir)))
}

fn talk(machine: &str, dir: &str, id: &str, name: &str) -> Target {
    Target::Conversation {
        place: place(machine, dir),
        id: id.to_owned(),
        name: name.to_owned(),
    }
}

/// The conversations that requests are to be opened in.
pub const QUESTIONNAIRE: &str = "5ec00000-0000-4000-8000-000000000001";
pub const CART: &str = "5ec00000-0000-4000-8000-000000000002";

fn message(from: &str, minutes: u64, text: &str) -> Message {
    let own = from == "you";
    Message {
        from: if own { String::new() } else { from.to_owned() },
        address: format!(
            "{}@example.com",
            from.split(' ').next().unwrap_or("").to_lowercase()
        ),
        own,
        at: ago(minutes),
        text: text.to_owned(),
        ..Message::default()
    }
}

fn thread(id: &str, subject: &str, messages: Vec<Message>) -> Arc<Thread> {
    Arc::new(Thread {
        id: id.to_owned(),
        account: "work@example.com".to_owned(),
        subject: subject.to_owned(),
        messages,
        left_out: 0,
        link: format!("https://mail.example.com/#all/{id}"),
    })
}

fn ticket(name: &str, title: &str, list: &str, status: &str, text: &str) -> Ticket {
    Ticket {
        id: name.to_lowercase(),
        name: name.to_owned(),
        title: title.to_owned(),
        text: text.to_owned(),
        status: status.to_owned(),
        list: list.to_owned(),
        own: true,
        assigned: vec!["you".to_owned()],
        changed: ago(300),
        link: format!("https://tickets.example.com/t/{name}"),
        ..Ticket::default()
    }
}

fn linked(place: Place, name: &str, state: SessionState, id: &str) -> Option<Linked> {
    Some(Linked {
        conversation: Some(id.to_owned()),
        place,
        name: name.to_owned(),
        state,
        unreachable: false,
        typed: 0,
        moved_on: false,
    })
}

/// A morning's requests, as in the pictures the window was chosen by.
pub fn usual() -> Vec<Request> {
    let mut questionnaire = message(
        "Priya Nair",
        250,
        "Hello, before we can sign we need our vendor security questionnaire filled in. It has \
         48 questions and is attached.",
    );
    questionnaire.attached = vec![
        Attachment {
            id: "att-1".to_owned(),
            name: "vendor-security-2027.xlsx".to_owned(),
            bytes: 248_000,
        },
        Attachment {
            id: "att-2".to_owned(),
            name: "walkthrough.mov".to_owned(),
            bytes: 91_000_000,
        },
    ];
    let mut last = message(
        "Dana Whitfield",
        12,
        "Two more today. Can this be fixed before the weekend?",
    );
    last.quoted = "On Tuesday Sam wrote:\n> Saw this in the receipts too.\n> It only happens when \
                   both are used."
        .to_owned();
    let receipt = Ticket {
        own: false,
        assigned: Vec::new(),
        ..ticket(
            "CU-431",
            "Receipt total differs from cart",
            "Shop / Web / Bugs",
            "open",
            "The emailed receipt and the cart are a cent apart now and then.",
        )
    };
    let limit = Ticket {
        due: Some(SystemTime::now()),
        ..ticket(
            "CU-398",
            "Rate limit the public search",
            "Shop / Web / Backend",
            "open",
            "Search can be asked as often as anybody likes. Limit it to 60 a minute for each \
             address, and answer with 429 after that.",
        )
    };
    let schema = Ticket {
        comments: vec![message(
            "Priya Nair",
            1500,
            "Please keep the old table until the end of the month.",
        )],
        ..ticket(
            "CU-377",
            "Move invoices to the v2 schema",
            "Shop / Billing / Backend",
            "in progress",
            "Invoices still use the old table. Move them to the v2 schema, keep the numbers as \
             they are, and backfill in batches so that the shop stays up.",
        )
    };
    let logo = Ticket {
        own: false,
        assigned: vec!["Priya Nair".to_owned()],
        ..ticket(
            "CU-390",
            "New logo files",
            "Shop / Brand",
            "open",
            "As SVG, light and dark.",
        )
    };
    vec![
        Request {
            title: "Security questionnaire for Northwind".to_owned(),
            asked: "Fill in Northwind's security questionnaire by Friday.".to_owned(),
            who: "Priya Nair".to_owned(),
            changed: ago(6),
            unseen: true,
            threads: vec![thread(
                "t-1",
                "Security questionnaire for Northwind",
                vec![
                    questionnaire,
                    message("Priya Nair", 6, "Would Friday work for you?"),
                ],
            )],
            target: Some(talk(
                "",
                "~/work/security-docs",
                QUESTIONNAIRE,
                "complete vendor security questionnaire",
            )),
            order: Some(1),
            prompt: Draft::Ready(
                "Northwind has sent its vendor security questionnaire: 48 questions, wanted by \
                 Friday.\n\nFill it in the way we did the earlier ones. List anything you can't \
                 answer from our documents."
                    .to_owned(),
            ),
            ..Request::default()
        },
        Request {
            title: "Checkout is a cent off with gift cards".to_owned(),
            asked: "Fix the rounding with a gift card and a code, before the weekend.".to_owned(),
            who: "Dana Whitfield".to_owned(),
            changed: ago(12),
            threads: vec![thread(
                "t-2",
                "Checkout is a cent off with gift cards",
                vec![
                    message(
                        "Dana Whitfield",
                        190,
                        "Hi, one of our customers noticed that order 10482 was charged 48.21 but \
                         the cart said 48.20. They used a gift card and the 15% code. Could you \
                         take a look?",
                    ),
                    message(
                        "Sam Ortega",
                        152,
                        "Saw this in the receipts too. It only happens when both are used.",
                    ),
                    last,
                ],
            )],
            suggestion: Some(Suggestion {
                ticket: Arc::new(receipt),
                why: "Looks like the same fault. Nobody has it.".to_owned(),
            }),
            target: Some(talk(
                "mini",
                "~/shop/storefront",
                CART,
                "Fix cart total rounding",
            )),
            target_why: "This session is about the same total, last worked on 12 minutes ago"
                .to_owned(),
            others: vec![
                talk(
                    "studio",
                    "~/shop/storefront",
                    "5ec0-3",
                    "Gift cards at checkout",
                ),
                Target::New(place("mini", "~/shop/storefront")),
            ],
            prompt: Draft::Ready(
                "Customers with a gift card and a percentage code are charged a cent too much at \
                 checkout.\n\nReported by Dana (Northwind) with order 10482:\n  expected 48.20, \
                 charged 48.21\n\nFind where the discount and the gift card are rounded, fix it, \
                 and add a test for this order. The ticket asks for the same fix in the emailed \
                 receipt."
                    .to_owned(),
            ),
            ..Request::default()
        },
        Request {
            title: "Login test fails now and then".to_owned(),
            asked: "Find out why the login test fails now and then.".to_owned(),
            changed: ago(4),
            tickets: vec![Arc::new(ticket(
                "CU-405",
                "Login test fails now and then",
                "Shop / App",
                "in progress",
                "About one run in twenty.",
            ))],
            threads: vec![thread(
                "t-3",
                "Login test",
                vec![message(
                    "Sam Ortega",
                    900,
                    "It failed again last night, see the ticket.",
                )],
            )],
            who: "Sam Ortega".to_owned(),
            target: new_in("mini", "~/shop/ios-app"),
            session: linked(
                place("mini", "~/shop/ios-app"),
                "Steady the login test",
                SessionState::Done,
                "5ec0-4",
            ),
            update: Draft::Ready(
                "The test waited for the animation and not for the answer. It waits for the \
                 answer now: 200 runs, none failed."
                    .to_owned(),
            ),
            reply: Draft::Ready(
                "Hi Sam, that was the test and not the login: it did not wait for the answer. It \
                 is fixed and has run 200 times since without failing."
                    .to_owned(),
            ),
            ..Request::default()
        },
        Request {
            title: "Export invoices as CSV".to_owned(),
            asked: "Add a button to the invoices page that exports them as CSV.".to_owned(),
            who: "Sam Ortega".to_owned(),
            changed: ago(65),
            threads: vec![thread(
                "t-4",
                "Export invoices as CSV",
                vec![message(
                    "Sam Ortega",
                    65,
                    "Could the invoices page have a button that exports them? CSV would do.",
                )],
            )],
            tickets: vec![Arc::new(ticket(
                "CU-412",
                "Export invoices as CSV",
                "Shop / Billing / Backend",
                "open",
                "",
            ))],
            target: new_in("studio", "~/shop/billing-api"),
            target_why: "Last worked on it on studio, 3 hours ago".to_owned(),
            prompt: Draft::Writing("Add an export of the invoices as CSV: ".to_owned()),
            ..Request::default()
        },
        Request {
            title: "Rate limit the public search".to_owned(),
            asked: "Limit the public search to 60 requests a minute for each address.".to_owned(),
            changed: ago(1500),
            due: limit.due,
            tickets: vec![Arc::new(limit)],
            target: new_in("mini", "~/shop/storefront"),
            prompt: Draft::Failed("Claude could not be reached. It is tried again.".to_owned()),
            ..Request::default()
        },
        Request {
            section: Section::Working,
            title: "Move invoices to the v2 schema".to_owned(),
            asked: "Move invoices to the v2 schema without taking the shop down.".to_owned(),
            changed: ago(1),
            tickets: vec![Arc::new(schema)],
            target: new_in("studio", "~/shop/billing-api"),
            session: linked(
                place("studio", "~/shop/billing-api"),
                "Move invoices to the v2 schema",
                SessionState::Working,
                "5ec0-5",
            ),
            ..Request::default()
        },
        Request {
            section: Section::Waiting,
            title: "Which currency for the EU shop?".to_owned(),
            asked: "Which currency the EU shop shows first.".to_owned(),
            who: "Sam Ortega".to_owned(),
            changed: ago(2 * 1440),
            threads: vec![thread(
                "t-5",
                "Which currency for the EU shop?",
                vec![
                    message("Sam Ortega", 6000, "We open the EU shop in January."),
                    message("you", 5900, "Good. Which currency does it show first?"),
                    message("Sam Ortega", 5800, "Let me ask."),
                    message("you", 4000, "Any news?"),
                    message(
                        "you",
                        2 * 1440,
                        "Asking once more, as I would like to begin.",
                    ),
                ],
            )],
            ..Request::default()
        },
        Request {
            section: Section::Waiting,
            title: "New logo files".to_owned(),
            who: "Priya Nair".to_owned(),
            changed: ago(4 * 1440),
            tickets: vec![Arc::new(logo)],
            ..Request::default()
        },
    ]
}

/// The rest of the list: tickets with nothing new, and mail that needs nobody.
fn rest() -> Vec<Request> {
    const TICKETS: [&str; 11] = [
        "Search finds nothing with an accent in it",
        "Let the cart be shared",
        "Tidy the settings page",
        "Send receipts in the customer's language",
        "Old sessions stay signed in",
        "Pictures of products are too large on phones",
        "Say when an order is packed",
        "A page for returns",
        "Speed up the nightly report",
        "Take the beta badge off",
        "Warn before a card expires",
    ];
    const MAIL: [&str; 6] = [
        "Your receipt from the print shop",
        "Lunch on Thursday",
        "Invitation: a webinar on webinars",
        "The office is closed on Friday",
        "Build 4821 passed",
        "Notes of Monday's meeting",
    ];
    let tickets = TICKETS.iter().enumerate().map(|(n, title)| Request {
        section: Section::Tickets,
        title: (*title).to_owned(),
        changed: ago(3000 + 700 * n as u64),
        tickets: vec![Arc::new(ticket(
            &format!("CU-{}", 310 + n),
            title,
            "Shop / Web / Later",
            "open",
            "",
        ))],
        target: new_in("mini", "~/shop/storefront"),
        ..Request::default()
    });
    let mail = (0..38).map(|n: usize| Request {
        section: Section::Nothing,
        title: MAIL[n % MAIL.len()].to_owned(),
        who: "Acme".to_owned(),
        changed: ago(200 + 300 * n as u64),
        threads: vec![thread(
            &format!("n-{n}"),
            MAIL[n % MAIL.len()],
            vec![message(
                "Acme",
                200 + 300 * n as u64,
                "For your information.",
            )],
        )],
        ..Request::default()
    });
    tickets.chain(mail).collect()
}

fn long() -> Vec<Request> {
    let mut all = usual();
    let checkout = all.iter_mut().find(|r| r.title.starts_with("Checkout"));
    if let Some(thread) = checkout.and_then(|r| r.threads.first_mut()) {
        let thread = Arc::make_mut(thread);
        let more = [
            ("you", 148, "Thanks both. I'll look at it today."),
            (
                "Sam Ortega",
                140,
                "I put three more orders in the sheet, all with the 15% code.",
            ),
            (
                "Dana Whitfield",
                95,
                "Our finance team asks whether the customers get the cent back. It is not much, \
                 but they would like an answer for the audit.",
            ),
            (
                "you",
                90,
                "They do: we refund it with the next payout. I'll write it down for the audit.",
            ),
            (
                "Dana Whitfield",
                40,
                "Perfect, thank you. Then only the fix itself is left.",
            ),
        ];
        let last = thread.messages.pop();
        let more = more.map(|(from, minutes, text)| message(from, minutes, text));
        thread.messages.extend(more.into_iter().chain(last));
    }
    all
}

fn crowded() -> Vec<Request> {
    let words = "the cart and the receipt are a cent apart when a gift card and a code are used \
                 together, 工作区 included, ";
    let long = words.repeat(60);
    let mut all = usual();
    for (n, request) in all.iter_mut().enumerate() {
        request.title = format!("{} {}", request.title, words.repeat(1 + n % 3));
        request.who = format!(
            "{} of the Department of Extraordinarily Long Names",
            request.who
        );
        request.asked.push_str(&format!(" {}", words.repeat(3)));
        for t in &mut request.threads {
            let mut thread = (**t).clone();
            thread.left_out = 120;
            for m in 0..40 {
                let mut one = message("Dana Whitfield", 10 + m, &long);
                one.text.push_str(&"x".repeat(700));
                thread.messages.push(one);
            }
            *t = Arc::new(thread);
        }
        if let Draft::Ready(text) = &mut request.prompt {
            text.push_str(&format!("\n\n{long}"));
        }
    }
    for n in 0..400u64 {
        all.push(Request {
            section: [Section::NeedsYou, Section::Waiting][n as usize % 2],
            title: format!("Request number {n}, {words}"),
            who: "Sam Ortega".to_owned(),
            changed: ago(n * 7),
            unseen: n % 3 == 0,
            threads: vec![thread(
                &format!("c-{n}"),
                "One of many",
                vec![message("Sam Ortega", n, &long)],
            )],
            ..Request::default()
        });
    }
    all.sort_by_key(|r| r.section);
    all
}

pub fn orders() -> Vec<Order> {
    vec![
        Order {
            id: 1,
            when: "Somebody asks us to fill in a vendor security audit or questionnaire".to_owned(),
            then: "Begin the prompt with the client's name and the name of the file.".to_owned(),
            target: Some(talk(
                "",
                "~/work/security-docs",
                QUESTIONNAIRE,
                "complete vendor security questionnaire",
            )),
            used: 1,
        },
        Order {
            id: 2,
            when: "A bug in the shop is reported by a client".to_owned(),
            then: "Suggest a new ticket in Shop / Web / Bugs.".to_owned(),
            target: new_in("mini", "~/shop/storefront"),
            used: 1,
        },
        Order {
            id: 3,
            when: "An invoice or a receipt from a supplier".to_owned(),
            then: "It needs nobody: put it in No action needed.".to_owned(),
            target: None,
            used: 6,
        },
    ]
}

/// What is on three machines: a project that all of them have, and one with more
/// conversations than anybody remembers, most of which were never given a name.
pub fn projects() -> Vec<Project> {
    let conversation = |id: &str, title: &str, minutes: u64, open: bool| Conversation {
        id: id.to_owned(),
        title: title.to_owned(),
        summary: String::new(),
        last: ago(minutes),
        open,
    };
    let project =
        |machine: &str, dir: &str, minutes: u64, conversations: Vec<Conversation>| Project {
            place: place(machine, dir),
            origin: None,
            last: ago(minutes),
            conversations,
            stale: None,
            unused: false,
        };
    const ABOUT: [&str; 7] = [
        "Which of our subprocessors are in the EU?",
        "Read through the penetration test report",
        "Answers for the insurance form",
        "Where do we say how long backups are kept",
        "Compare last year's policy with this one",
        "Who may reach the production database",
        "Draft the letter about the audit",
    ];
    let mut many = vec![conversation(
        QUESTIONNAIRE,
        "complete vendor security questionnaire",
        4000,
        false,
    )];
    many.extend((0..52u64).map(|n| {
        let mut one = conversation(
            &format!("5ec00000-0000-4000-9000-{n:012}"),
            ABOUT[n as usize % ABOUT.len()],
            300 + 900 * n,
            false,
        );
        one.summary = format!("Part {} of the security documents", n + 1);
        one
    }));
    vec![
        project("", "~/work/security-docs", 300, many),
        project(
            "",
            "~/shop/storefront",
            3 * 1440,
            vec![conversation(
                "5ec0-6",
                "Cart keeps old prices",
                3 * 1440,
                false,
            )],
        ),
        project(
            "mini",
            "~/shop/storefront",
            12,
            vec![
                conversation(CART, "Fix cart total rounding", 12, true),
                conversation("5ec0-7", "Speed up the product page", 2000, false),
            ],
        ),
        project(
            "mini",
            "~/shop/ios-app",
            4,
            vec![conversation("5ec0-4", "Steady the login test", 4, true)],
        ),
        Project {
            stale: ago(95),
            ..project(
                "studio",
                "~/shop/storefront",
                14 * 1440,
                vec![conversation(
                    "5ec0-3",
                    "Gift cards at checkout",
                    14 * 1440,
                    false,
                )],
            )
        },
        Project {
            stale: ago(95),
            ..project(
                "studio",
                "~/shop/billing-api",
                180,
                vec![conversation(
                    "5ec0-5",
                    "Move invoices to the v2 schema",
                    1,
                    false,
                )],
            )
        },
    ]
}

fn account(name: &str) -> Account {
    Account {
        name: name.to_owned(),
        state: AccountState::Connected,
    }
}

impl Engine {
    pub fn new(scene: Scene, desk: Desk) -> Self {
        let mut view = View {
            checked: ago(0),
            spent: Spent {
                month: 6_400_000,
                limit: 50_000_000,
            },
            ..View::default()
        };
        if scene != Scene::Unconnected {
            view.accounts = Accounts {
                mail: vec![account("work@example.com")],
                tickets: Some(account("Acme")),
                workspaces: ["Acme", "Northwind"].map(workspace).to_vec(),
                claude: Some(account("9f2c")),
            };
            view.lists = [
                "Shop / Web / Bugs",
                "Shop / Web / Backend",
                "Shop / Billing",
                "Shop / App",
            ]
            .iter()
            .enumerate()
            .map(|(n, name)| TicketList {
                id: format!("list-{n}"),
                name: (*name).to_owned(),
            })
            .collect();
        } else {
            view.checked = None;
            view.spent.month = 0;
        }
        let requests = match scene {
            Scene::Usual => usual().into_iter().chain(rest()).collect(),
            Scene::Long => long().into_iter().chain(rest()).collect(),
            Scene::Crowded => crowded(),
            _ => Vec::new(),
        };
        if matches!(scene, Scene::Usual | Scene::Crowded | Scene::Long) {
            view.about =
                "I run the web shop and the billing for Acme. Dana is our biggest client, \
                          so what comes from Northwind goes first. Newsletters and invites to \
                          webinars never need me."
                    .to_owned();
            view.orders = orders();
        }
        let mut engine = Self {
            desk,
            view,
            next: 1,
        };
        for mut request in requests {
            request.id = engine.next;
            engine.next += 1;
            engine.view.requests.push(Arc::new(request));
        }
        engine.show();
        engine
    }

    fn show(&self) {
        self.desk.show(self.view.clone());
    }

    fn change(&mut self, id: RequestId, how: impl FnOnce(&mut Request)) {
        if let Some(request) = self.view.requests.iter_mut().find(|r| r.id == id) {
            how(Arc::make_mut(request));
        }
        // (The order they are shown in is by section.)
        self.view.requests.sort_by_key(|r| r.section);
    }

    /// Everything that is waiting to be answered.
    #[cfg(test)]
    pub fn answer_all(&mut self) {
        while let Ok(command) = self.desk.commands.try_recv() {
            self.answer(command);
        }
    }

    pub fn answer(&mut self, command: Command) {
        let mut says = Vec::new();
        let did = |said: &str| Event::Did(Ok(said.to_owned()));
        match command {
            Command::Show(id) => self.change(id, |r| {
                r.unseen = false;
                if let Draft::Writing(_) = r.prompt {
                    r.prompt = Draft::Ready(
                        "Add an export of the invoices as CSV: a button on the invoices page."
                            .to_owned(),
                    );
                }
            }),
            Command::CheckNow | Command::Woke => self.view.checked = ago(0),
            Command::Dismiss(id) => self.change(id, |r| r.section = Section::Nothing),
            Command::Restore(id) => self.change(id, |r| r.section = Section::NeedsYou),
            Command::Link(id, ticket) => {
                self.change(id, |r| {
                    if let Some(s) = r.suggestion.take_if(|s| s.ticket.id == ticket) {
                        r.tickets.push(s.ticket);
                    }
                });
                says.push(did("Linked."));
            }
            Command::ChooseWorkspace(id) => {
                let of = &mut self.view.accounts;
                let chosen = of.workspaces.iter().find(|one| one.id == id);
                if let (Some(chosen), Some(tickets)) = (chosen, &mut of.tickets) {
                    tickets.name.clone_from(&chosen.name);
                }
            }
            Command::NotThis(id, _) => self.change(id, |r| r.suggestion = None),
            Command::Unlink(id, ticket) => {
                self.change(id, |r| r.tickets.retain(|t| t.id != ticket));
            }
            Command::DraftTicket(request) => says.push(Event::TicketDraft {
                request,
                title: "Checkout is a cent off with a gift card and a code".to_owned(),
                text: "Order 10482: expected 48.20, charged 48.21.\n\nReported by Dana Whitfield."
                    .to_owned(),
            }),
            Command::CreateTicket {
                request,
                list,
                title,
                text,
                assign_to_me,
            } => {
                let name = format!("CU-{}", 500 + self.next);
                self.next += 1;
                let list = self.view.lists.iter().find(|l| l.id == list);
                let list = list.map_or(String::new(), |l| l.name.clone());
                let made = Ticket {
                    own: assign_to_me,
                    ..ticket(&name, &title, &list, "open", &text)
                };
                self.change(request, |r| {
                    r.suggestion = None;
                    r.tickets.push(Arc::new(made));
                });
                says.push(Event::Wrote {
                    request,
                    ticket: None,
                    there: true,
                });
                says.push(did(&format!("{name} is made.")));
            }
            Command::Comment {
                request,
                ticket,
                text,
            } => {
                self.change(request, |r| {
                    for t in r.tickets.iter_mut().filter(|t| t.id == ticket) {
                        Arc::make_mut(t).comments.push(message("you", 0, &text));
                    }
                });
                says.push(Event::Wrote {
                    request,
                    ticket: Some(ticket),
                    there: true,
                });
                says.push(did("Commented."));
            }
            Command::WritePrompt(id) => self.change(id, |r| {
                r.prompt = Draft::Ready(format!("{}\n\nBegin with a test that fails.", r.asked));
            }),
            Command::SetPrompt(id, text) => self.change(id, |r| r.prompt = Draft::Ready(text)),
            Command::SetTarget(id, target) => self.change(id, |r| {
                r.target = Some(target);
                r.target_why.clear();
                r.order = None;
            }),
            Command::SetAbout(about) => self.view.about = about,
            Command::SaveOrder(mut order) => {
                match self.view.orders.iter_mut().find(|o| o.id == order.id) {
                    Some(old) => *old = order,
                    None => {
                        order.id = 100 + self.next;
                        self.next += 1;
                        self.view.orders.push(order);
                    }
                }
            }
            Command::RemoveOrder(id) => self.view.orders.retain(|o| o.id != id),
            Command::MoveOrder(id, to) => {
                let orders = &mut self.view.orders;
                if let Some(at) = orders.iter().position(|o| o.id == id) {
                    let order = orders.remove(at);
                    orders.insert(to.min(orders.len()), order);
                }
            }
            Command::Tell(request, said) => {
                let of = self.view.requests.iter().find(|r| r.id == request);
                let order = of.and_then(|r| r.order);
                let was = self
                    .view
                    .orders
                    .iter()
                    .find(|o| Some(o.id) == order)
                    .cloned();
                let order = match &was {
                    Some(was) => Order {
                        then: format!("{} {said}", was.then),
                        ..was.clone()
                    },
                    None => Order {
                        when: of.map_or(String::new(), |r| format!("Requests like “{}”", r.title)),
                        then: said,
                        target: of.and_then(|r| r.target.clone()),
                        ..Order::default()
                    },
                };
                says.push(Event::OrderDraft {
                    request,
                    order,
                    was,
                });
            }
            Command::UseOnce(id, order) => self.change(id, |r| {
                r.target = order.target.or(r.target.take());
            }),
            Command::Fetch {
                request,
                attachment,
                ..
            } => says.push(Event::Fetched {
                request,
                path: fetched(&attachment),
                attachment,
            }),
            Command::ShowUnassigned(on) => {
                self.view.unassigned = on;
                self.view
                    .requests
                    .retain(|r| r.section != Section::Unassigned);
                if on {
                    let spare = Ticket {
                        own: false,
                        assigned: Vec::new(),
                        ..ticket(
                            "CU-440",
                            "Print the packing list twice",
                            "Shop / Web",
                            "open",
                            "",
                        )
                    };
                    self.view.requests.push(Arc::new(Request {
                        id: 9000,
                        section: Section::Unassigned,
                        title: spare.title.clone(),
                        changed: ago(80),
                        tickets: vec![Arc::new(spare)],
                        ..Request::default()
                    }));
                    self.view.requests.sort_by_key(|r| r.section);
                }
            }
            Command::Projects(_) => return,
            Command::Session {
                request,
                session,
                said,
            } => self.change(request, |r| {
                r.section = match session.state {
                    SessionState::Working => Section::Working,
                    _ => Section::NeedsYou,
                };
                // (As the engine has it: what was written stays until the session says more.)
                let before = r.session.as_ref().map(|its| its.state);
                if session.state == SessionState::Working && before != Some(session.state) {
                    (r.update, r.reply) = (Draft::None, Draft::None);
                }
                let news = said.is_some() || before != Some(SessionState::Done);
                if session.state == SessionState::Done && news {
                    let said = said.unwrap_or_else(|| "It is done.".to_owned());
                    r.update = Draft::Ready(said.clone());
                    r.reply = Draft::Ready(format!("Hello, {said}"));
                }
                r.session = Some(session);
            }),
            Command::ConnectMail { client, .. } => {
                if client.contains(' ') {
                    says.push(Event::Did(
                        Err("Gmail: that is not a client ID.".to_owned()),
                    ));
                } else {
                    says.push(Event::Open(
                        "https://accounts.example.com/sign-in".to_owned(),
                    ));
                    self.view.accounts.mail.push(Account {
                        name: "work@example.com".to_owned(),
                        state: AccountState::Connecting,
                    });
                }
            }
            Command::ConnectTickets(_) => {
                self.view.accounts.tickets = Some(account("Acme"));
                says.push(did("ClickUp is connected."));
            }
            Command::ConnectClaude(secret) => {
                let last: String = secret.reveal().chars().rev().take(4).collect();
                let last: String = last.chars().rev().collect();
                self.view.accounts.claude = Some(account(&last));
                says.push(did("Claude is connected."));
            }
            Command::Disconnect(which) => match which {
                Which::Mail(name) => self.view.accounts.mail.retain(|a| a.name != name),
                Which::Tickets => self.view.accounts.tickets = None,
                Which::Claude => self.view.accounts.claude = None,
            },
            Command::SetLimit(limit) => self.view.spent.limit = limit,
            Command::Forget => {
                self.view = View {
                    spent: self.view.spent,
                    ..View::default()
                };
            }
        }
        self.show();
        for said in says {
            self.desk.say(said);
        }
    }
}

/// A small file in the place of an attachment.
fn fetched(id: &str) -> Result<std::path::PathBuf, String> {
    if id != "att-1" {
        return Err("it is not there any more".to_owned());
    }
    let dir = std::env::temp_dir().join(format!("hexcode-made-up-{}", std::process::id()));
    let file = dir.join("vendor-security-2027.xlsx");
    std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&file, b"made up"))
        .map_err(|e| e.to_string())?;
    Ok(file)
}
