use super::{
    english::tests::{List, among, whatever_the_list},
    *,
};

// ---- the rules, in one table ---------------------------------------------------

/// A spoken form: what is said, what is typed, and what has to be beside
/// it; with an example of it and some of what it must leave alone. (All of
/// them are tests.)
struct Form {
    said: &'static str,
    typed: &'static str,
    needs: &'static str,
    example: (&'static str, &'static str),
    leaves: &'static [&'static str],
}

/// Every spoken form there is. What is not here is not changed, but for
/// the names.
const FORMS: &[Form] = &[
    Form {
        said: "tilde slash NAME",
        typed: "~/NAME",
        needs: "the slash: a tilde alone stays a word; and where it was heard as \"Tilda\", a \
                folder that is known, two steps, or \"in\" or the like before it",
        example: ("Look in Tilda slash KW please.", "Look in ~/kw please."),
        leaves: &[
            "Tilda came to dinner.",
            "Put a tilde over the n.",
            "Ask Tilda slash Jane.",
            "Tilda slash Mark will bring the cake.",
        ],
    },
    Form {
        said: "until the slash NAME",
        typed: "in ~/NAME",
        needs: "a folder of that name that is known to be in the home folder and is no word, or \
                two steps to one that is known: it is how \"in tilde slash\" is heard",
        example: ("Look until the slash KW now.", "Look in ~/kw now."),
        leaves: &[
            "Go on until the slash is gone.",
            "Wait until the slash work starts.",
        ],
    },
    Form {
        said: "NAME slash NAME",
        typed: "NAME/NAME",
        needs: "a file's ending in it, or a known path; one of two English words also a word before \
                it that says it is one (\"open\", \"look in\", \"merge\"); two slashes after a \
                folder of source code; or a branch's kind (fix, feature) right after \"branch\"",
        example: (
            "Move docs slash old slash plan.md away.",
            "Move docs/old/plan.md away.",
        ),
        leaves: &[
            "There is a slash in the budget.",
            "He is a writer slash director slash producer.",
            "Use it as a work slash home office.",
            "The company moved from source slash destination to one list.",
            "We need a fix slash workaround by Friday.",
            "It is a blog slash landing page.",
            "She is the branch manager slash teller.",
            "Our docs slash training slash support people are the best.",
            "Merge the feature slash bug list into one.",
            "Merge fix slash hack today.",
            "Switch to release slash launch mode.",
            "The client slash server split makes no sense here.",
            "We used utils slash helpers slash stuff.",
            "Is this a jpeg slash png dot gif thing?",
        ],
    },
    Form {
        said: "origin slash main",
        typed: "origin/main",
        needs: "one of the names the first branch goes by",
        example: (
            "Rebase it on origin slash main.",
            "Rebase it on origin/main.",
        ),
        leaves: &[
            "The origin slash source of it is unknown.",
            "The country of origin slash main port.",
        ],
    },
    Form {
        said: "dot slash NAME slash FILE",
        typed: "./NAME/FILE",
        needs: "a file at its end",
        example: (
            "Run dot slash scripts slash deploy.sh, not dot dot slash old slash deploy.sh.",
            "Run ./scripts/deploy.sh, not ../old/deploy.sh.",
        ),
        leaves: &["Is it the dot slash the dash?", "Create.slashnotes.md now."],
    },
    Form {
        said: "slash NAME slash NAME",
        typed: "/NAME/NAME",
        needs: "a folder at the top of a Mac first that is no word (etc, tmp, usr); or one that is \
                (users, home), and a file at the end; or one that is no word, by itself, after \
                \"in\" or \"to\"",
        example: ("Look at slash ETC slash hosts.", "Look at /etc/hosts."),
        leaves: &[
            "The slash and burn approach did not work.",
            "They slash jobs slash benefits every year.",
            "It is a yes slash home slash work thing.",
            "Slash home slash garden is the section.",
            "He moved to slash private slash public costs.",
        ],
    },
    Form {
        said: "slash COMMAND",
        typed: "/COMMAND",
        needs: "one of Claude Code's own commands, and \"run\", \"use\" or \"type\" before it and no \
                more of a sentence than goes on, or \"command\" after; or to be all that is said \
                (then with no full stop: `command_alone`)",
        example: ("Run slash compact now.", "Run /compact now."),
        leaves: &[
            "They want to slash review times.",
            "Slash cost by ten percent this year.",
            "Slash memory use by a third.",
            "Try slash cost by ten percent this year.",
            "Use slash review prices, they said.",
            "What should we do about the cost? Slash cost.",
        ],
    },
    Form {
        said: "NAME dot ENDING",
        typed: "NAME.ENDING",
        needs: "a file that is known; or an ending that is no word (t s, r s, toml), where a file \
                comes: after what is done with one (\"open\") or \"in\", and no kind of file (\"the \
                old dot PNG files\")",
        example: (
            "Open parser dot P Y and package.jason.",
            "Open parser.py and package.json.",
        ),
        leaves: &[
            "Make sure you dot your i's.",
            "Make the red dot go away.",
            "You need to give the .com ending yourself.",
            "It is the red dot Jason drew.",
            "Delete the old dot PNG files.",
            "Convert every dot PNG to dot JPG.",
            "We export dot CSV and they want dot PDF.",
            "Send me the final dot PDF.",
            "I have two dot CSV files here.",
            "Open blurry dot PNG files.",
            "Open merged dot PDF.",
            "It is a yes slash no.Go with it.",
        ],
    },
    Form {
        said: "dot ENV",
        typed: ".env",
        needs: "a file or folder that is known to begin with a dot: it is no other word's ending",
        example: (
            "Edit dot ENV and add dot ENV to dot git ignore.",
            "Edit .env and add .env to .gitignore.",
        ),
        leaves: &["A mother slash dot com founder."],
    },
    Form {
        said: "FILE colon NUMBER",
        typed: "FILE:NUMBER",
        needs: "a file before it",
        example: ("Go to main.rs colon forty two.", "Go to main.rs:42."),
        leaves: &["Write it with a colon 42 times."],
    },
    Form {
        said: "dash dash FLAG",
        typed: "--FLAG",
        needs: "an option that is known, all of it; and a program in the sentence, or \"with\", \
                \"use\" or the like right before it",
        example: (
            "Run it with dash dash verbose and dash dash no run.",
            "Run it with --verbose and --no-run.",
        ),
        leaves: &[
            "He made a dash for the door.",
            "Take out the dash dash it looks silly.",
            "The dash dash looks silly.",
            "I was tired dash dash exhausted, in fact.",
            "Claude and the cat were tired dash dash exhausted.",
            "He wrote it with dash dash everywhere.",
            "Run dash dash quickly.",
            "Use dash dash rebate.",
            "Run git push dash dash force dash with dash care.",
            "We use git dash dash all of us.",
        ],
    },
    Form {
        said: "COMMAND dash LETTER",
        typed: "COMMAND -LETTER",
        needs: "a program shortly before that has the option, in the capitals it has there: where \
                it has both (\"git branch dash D\") it stays; where there are several, all of them",
        example: (
            "Use grep dash R on it, chmod dash R on that, and git commit dash A dash M.",
            "Use grep -r on it, chmod -R on that, and git commit dash A dash M.",
        ),
        leaves: &[
            "Run git branch dash D old.",
            "Run curl dash I on it.",
            "Take the path dash R out.",
            "The plan dash M is fine.",
            "That was a good commit dash a clean one.",
            "I didn't get status dash I was away.",
            "Take the git push I did dash force of habit.",
            "Press the dash A key.",
            "Make a dash, you have time.",
            "Find the dash, see if it's too long.",
        ],
    },
    Form {
        said: "NAME underscore NAME",
        typed: "NAME_NAME",
        needs: "to be called a name (\"rename\", \"the variable\", \"set\"), and no plural before \
                it, which underscores something; or more than one underscore. The capitals are \
                those it was heard in",
        example: (
            "Rename load underscore config to MAX underscore RETRIES.",
            "Rename load_config to MAX_RETRIES.",
        ),
        leaves: &[
            "I underscore that this is a guess.",
            "These findings underscore growing concerns about cost.",
            "The numbers underscore problems we already had.",
            "Do we allow underscores in the names?",
            "Use a leading underscore on private names.",
            "The data underscore growing demand.",
            "The riots in Paris underscore tension in the country.",
            "The key findings underscore growing doubt.",
            "The key data underscore growing demand.",
            "Use double underscore prefixes.",
            "Set MAX_RETRIES to 5.",
            "Call it underscore something.",
            "The function underscore problem.",
        ],
    },
    Form {
        said: "NUMBER dot NUMBER dot NUMBER",
        typed: "NUMBER.NUMBER.NUMBER",
        needs: "three numbers; or two that the recogniser wrote with the dot and a word, or \
                \"version\" before them",
        example: (
            "Tag zero dot 15.one and ship 15.one, then version 2 dot 3.",
            "Tag 0.15.1 and ship 15.1, then version 2.3.",
        ),
        leaves: &[
            "It took two point five hours.",
            "It's 5 dot 5 miles by road.",
            "We are at one point five million now.",
            "We have 15.One of them is broken.",
            "One dot two dot three dots in a row.",
            "Section one point two point three is unclear.",
            // Two numbers that are run together are one.
            "Chrome version 142 is out.",
            "In version 15 one is allowed to do that.",
            "Is version 151 or version 14 2 out?",
        ],
    },
    Form {
        said: "run get status",
        typed: "run git status",
        needs: "one of git's own commands after it, and \"run\" or \"do a\" right before it or an \
                option after it; or a word that is none (\"gid\")",
        example: (
            "Run get status, then get push dash dash force.",
            "Run git status, then git push --force.",
        ),
        leaves: &[
            "Get checkout working again.",
            "We need a good checkout experience.",
            "Write a good commit message and get status from her.",
            "Then get push notifications working.",
            "Do a good push on this before the holidays.",
            "It was a good show dash a bit long, though.",
            "That was a good push dash dash all in all.",
        ],
    },
    Form {
        said: "NPM run",
        typed: "npm run",
        needs: "a command of npm's after it, and to be where a command begins",
        example: (
            "Do NPM install and NPX vitest.",
            "Do npm install and npx vitest.",
        ),
        leaves: &["We use NPM for that.", "Then fix NPM install on Linux."],
    },
    Form {
        said: "grab dash r",
        typed: "grep -r",
        needs: "an option after it",
        example: ("Use grab dash R here.", "Use grep -r here."),
        leaves: &[
            "Grab a coffee.",
            "Grab a dash of milk.",
            "Grab dash a coffee.",
        ],
    },
    Form {
        said: "the read me",
        typed: "the README",
        needs: "\"the\", \"a\" or \"our\" before it, and nothing after it that it could be read",
        example: ("Update the read me.", "Update the README."),
        leaves: &["Read me the last one.", "Can you read me what it says?"],
    },
    Form {
        said: "on K one",
        typed: "on k1",
        needs: "a machine called so; \"on\", \"to\", \"from\" or the like before it; and nothing after \
                it that is counted, nor anything it could belong with",
        example: (
            "Restart it on K one and T 4, then go from K1 to T4. Is it on K1, or T four?",
            "Restart it on k1 and t4, then go from k1 to t4. Is it on k1, or t4?",
        ),
        leaves: &[
            "In K one can plot this in two lines.",
            "On K one hundred lines are a lot.",
            "On K one line is enough.",
            "Go from A to K one step at a time.",
            "On K1 chips it is slower.",
            "The Mac with K1 is fine.",
            "Is it K one or T four?",
            "K1 and T4 are streets.",
            "From A to K one or two steps.",
        ],
    },
    Form {
        said: "on our two",
        typed: "on t4",
        needs: "the same, and \"session on\" or \"ssh\" before it or another machine in the sentence",
        example: (
            "Copy it from K1 to tea four, and restart the session on tea four.",
            "Copy it from k1 to t4, and restart the session on t4.",
        ),
        leaves: &[
            "Go to tea at four with her.",
            "Go on to tea four times a day.",
            "Copy K1 on Monday, and go to tea four times.",
            "It went to tea four.",
        ],
    },
    Form {
        said: "https colon slash slash HOST",
        typed: "https://HOST",
        needs: "all of it. (One that is written already is left alone, whatever is in it.)",
        example: (
            "Open https colon slash slash example dot com slash docs.",
            "Open https://example.com/docs.",
        ),
        leaves: &[
            "He typed a colon, slash, slash.",
            "GitHub.com/Studio/Tidepool is up, and so is www.example.com/KW/Kov.",
            "Mail Jane.Studio@example.com about https://example.com/Studio.",
        ],
    },
];

/// Names of the shapes there are: a folder in the home folder, two that
/// are one word apart, files, machines, a branch, a function, names that
/// are ordinary words, and the version that is out.
fn names() -> Vec<Known> {
    let app = [
        "~/kw",
        "kov-api",
        "kov-engine",
        "tidepool",
        "lumen-web",
        "k1",
        "t4",
        "landing-page",
        "check-in",
        "the-app",
        "update-docs",
        "fix-kov",
        "studio",
    ];
    let screen = [
        "auth/session.ts",
        "src/main.rs",
        "src/user.ts",
        "scripts/deploy.sh",
        "useSession",
        "HookEvent",
        "src",
        "env",
        "0.14.2",
        "--no-run",
        "src/components/mobile-menu.tsx",
        "client/server",
        "max_retries",
        "docs/source/conf.py",
        "docs/src/main.py",
    ];
    let app = app.iter().map(|name| Known::new(name, Source::App));
    let branches = [
        "fix/login-redirect",
        "feature/dark-mode",
        "add-oauth",
        "kov-login",
    ];
    app.chain(branches.map(|name| Known::new(name, Source::Branch)))
        .chain(screen.iter().map(|name| Known::new(name, Source::Screen)))
        .collect()
}

fn typed(text: &str) -> String {
    write(&Lexicon::new(names()), text)
}

/// What is typed for one stretch with one reading.
fn write(lexicon: &Lexicon, text: &str) -> String {
    lexicon.write(&[vec![text.to_owned()]]).text
}

#[test]
fn each_form_is_written_as_it_is_typed_and_leaves_english_alone() {
    for form in FORMS {
        let (heard, wanted) = form.example;
        assert_eq!(
            typed(heard),
            wanted,
            "{} as {} ({})",
            form.said,
            form.typed,
            form.needs
        );
        for text in form.leaves {
            assert_eq!(typed(text), *text, "{} ({})", form.said, form.needs);
        }
    }
}

#[test]
fn each_form_leaves_english_alone_whatever_words_this_mac_knows() {
    whatever_the_list(|list| {
        for text in FORMS.iter().flat_map(|form| form.leaves) {
            assert_eq!(typed(text), *text, "{list:?}");
        }
    });
}

fn of(source: Source, names: &str) -> Vec<Known> {
    names
        .split_whitespace()
        .map(|name| Known::new(name, source))
        .collect()
}

/// Every letter with a one and a two, as machines are called. (But M2: a
/// sentence here is about the Mac's M1 and M2, and whoever calls two
/// machines so means those.)
fn machines() -> String {
    let all = ('a'..='z').flat_map(|letter| [format!("{letter}1"), format!("{letter}2")]);
    let all: Vec<String> = all.filter(|name| name != "m2").collect();
    all.join(" ")
}

/// The lists of names a sentence of plain English is tried with: none; a
/// repository's files; numbers on the screen; a web shop's; what is named
/// after the words everyone uses; projects and branches named after
/// brands, initials and what is to be done with them; machines; and names
/// that have the same letters as others.
fn lists() -> Vec<(&'static str, Lexicon)> {
    let shop = "src/components/mobile-menu.tsx src/components/date-picker.tsx src/hooks/useCart.ts \
                src/components/search-bar.tsx src/components/side-bar.tsx src/lib/date.ts src/user.ts \
                src/components/shopping-cart/cart-item.tsx src/components/user-profile.tsx LICENSE \
                src/components/ProductList.tsx src/pages/new-checkout.tsx email-templates Resources \
                CONTRIBUTING.md TODO design-system price-list.py error-page login-form bug-fixes";
    let words = "~/work/home ~/work/test ~/work/notes ~/work/design ~/work/the-app ~/work/go \
                 ~/work/console ~/work/my-app ~/work/todo ~/work/to-do ~/work/good-morning \
                 ~/work/hello-world ~/work/set-up ~/work/follow-up ~/work/check-in ~/work/read-me \
                 ~/work/client-server ~/work/front-end ~/work/data-center ~/work/old-stuff \
                 ~/work/web-api api one mini studio";
    let branches = "main dev wip fix/login fix/the-bug fix/tests release/next new-design dark-mode \
                    clean-up add-tests update-docs make-it-work add-oauth upgrade-postgres \
                    remove-jquery use-redis support-ipv6 fix-ios-crash switch-to-pnpm login-page \
                    kubernetes-cluster new-prices landing-page gift-cards client/server input/output";
    let brands = "ios-app android-app nginx-config docker-setup wordpress-theme shopify-app vue-app \
                  linux-server postgres-backup chatgpt-prompts vpn-server css-tricks html-email \
                  aws-costs seo-audit gdpr-policy hr-portal vat-return crm-export npm-package \
                  pdf-reader sql-notes figma-plugin stripe-webhooks slack-bot";
    let shops = "~/work/shop-front ~/work/back-office ~/work/landing-page ~/work/admin-panel \
                 ~/work/price-tracker feature/gift-cards release-notes order-shipped";
    let same = "src/user-card.tsx src/usercard.tsx src/UserCard.tsx src/user_card.tsx readme.md \
                landing-page landingPage landing_page shop-front shopfront h1 q2 a4 mp3 v2 a.m p.m";
    vec![
        ("none", Lexicon::new([])),
        (
            "a repository",
            Lexicon::new(of(
                Source::Screen,
                "src/main.rs src/session.rs src/workspace/dictating.rs docs/guide.md build.rs \
                 Cargo.toml LICENSE changelog.txt scripts/deploy.sh tests/parser_test.py text_near_end \
                 HookEvent SpokenWord load_config packaging src docs scripts",
            )),
        ),
        (
            "numbers",
            Lexicon::new(of(
                Source::Screen,
                "22.4.0 10.8.1 15.1.2 19.2.1 12.4 v15.1.0 14.0.1",
            )),
        ),
        (
            "a shop",
            Lexicon::new([of(Source::Screen, shop), of(Source::App, shops)].concat()),
        ),
        (
            "words",
            Lexicon::new([of(Source::App, words), of(Source::Branch, branches)].concat()),
        ),
        (
            "brands and machines",
            Lexicon::new([of(Source::App, brands), of(Source::App, &machines())].concat()),
        ),
        ("the same letters", Lexicon::new(of(Source::Screen, same))),
    ]
}

/// The sentences of `plain.txt`, each with what is typed for it.
fn plain() -> Vec<(Vec<Stretch>, String)> {
    let lines = include_str!("plain.txt").lines();
    let lines = lines.filter(|l| !l.is_empty() && !l.starts_with('#') && *l != "----");
    let sentence = |line: &str| {
        let stretches: Vec<Stretch> = line
            .split('\t')
            .map(|readings| readings.split('|').map(str::to_owned).collect())
            .collect();
        let first: Vec<&str> = (stretches.iter())
            .map(|readings| readings[0].trim())
            .collect();
        let first = first.join(" ");
        (stretches, first)
    };
    lines.map(sentence).collect()
}

#[test]
fn plain_english_is_typed_as_it_was_heard_whatever_names_there_are() {
    let sentences = plain();
    assert!(sentences.len() > 1700, "{}", sentences.len());
    // Whatever words this Mac's own list has: where it knows none but
    // the everyday ones, half of what is said is as good as made up.
    whatever_the_list(|list| {
        for (name, lexicon) in &lists() {
            for (stretches, first) in &sentences {
                let written = lexicon.write(stretches);
                assert_eq!(written.text, *first, "with the names of {name}, {list:?}");
                assert_eq!(written.changed, [], "{first}");
            }
        }
    });
}

/// A file of sentences in parts: the names of each, and its lines.
fn with_names(file: &str) -> Vec<(Vec<Known>, Vec<&str>)> {
    let mut parts: Vec<(Vec<Known>, Vec<&str>)> = Vec::new();
    for line in file
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let mut fields = line.split('\t');
        if fields.next() != Some("names") {
            parts.last_mut().unwrap().1.push(line);
            continue;
        }
        if parts.last().is_none_or(|(_, lines)| !lines.is_empty()) {
            parts.push(Default::default());
        }
        let source = match fields.next() {
            Some("app") => Source::App,
            Some("branch") => Source::Branch,
            Some("screen") => Source::Screen,
            None => continue,
            Some(other) => panic!("names of {other}?"),
        };
        let names = of(source, fields.next().unwrap());
        parts.last_mut().unwrap().0.extend(names);
    }
    parts
}

#[test]
fn what_is_said_to_provoke_a_change_is_typed_as_it_was_heard() {
    let parts = with_names(include_str!("provoking.txt"));
    let count: usize = parts.iter().map(|(_, lines)| lines.len()).sum();
    assert!(parts.len() > 15 && count > 300, "{count}");
    whatever_the_list(|list| {
        let lists = lists();
        for (names, lines) in &parts {
            let own = Lexicon::new(names.clone());
            for line in lines {
                assert_eq!(write(&own, line), *line, "{list:?}");
                for (name, lexicon) in &lists {
                    assert_eq!(
                        write(lexicon, line),
                        *line,
                        "with those of {name}, {list:?}"
                    );
                }
            }
        }
    });
}

#[test]
fn technical_words_are_written_as_they_are_typed() {
    let parts = with_names(include_str!("technical.tsv"));
    let [(names, lines)] = &parts[..] else {
        panic!("{} parts", parts.len());
    };
    let pairs = || {
        let both = |line: &'static str| line.split_once('\t').unwrap_or((line, line));
        lines.iter().map(move |line| both(line))
    };
    assert!(pairs().filter(|(heard, wanted)| heard != wanted).count() > 120);
    let lexicon = Lexicon::new(names.clone());
    for (heard, wanted) in pairs() {
        assert_eq!(write(&lexicon, heard), wanted);
    }
    // On a Mac whose list has other words, or none, some of the names are
    // missed; but nothing else is ever written for them.
    let parted = |text: &str| -> Vec<String> {
        let words = text.split_whitespace();
        let bare = |word: &str| word.trim_end_matches(['.', ',', '?']).to_lowercase();
        words.map(bare).collect()
    };
    for list in [List::None, List::TheMacs] {
        among(list, || {
            let lexicon = Lexicon::new(names.clone());
            for (heard, wanted) in pairs() {
                let (was, is) = (parted(heard), parted(wanted));
                let written = write(&lexicon, heard);
                for word in parted(&written) {
                    assert!(
                        was.contains(&word) || is.contains(&word),
                        "{written} ({list:?})"
                    );
                }
            }
        });
    }
}

#[test]
fn what_is_like_a_name_and_is_another_stays_what_it_is() {
    for (heard, wanted) in [
        // Another file, another folder, another option, another branch.
        ("Open source slash users.ts now.", "Open src/users.ts now."),
        (
            "Run scripts slash destroy.sh now.",
            "Run scripts/destroy.sh now.",
        ),
        ("Run infra slash deploy.sh now.", "Run infra/deploy.sh now."),
        ("Use dash dash rebate.", "Use dash dash rebate."),
        ("Create source slash mains.rs.", "Create src/mains.rs."),
        ("Create source slash mane.rs.", "Create src/mane.rs."),
        ("Open old slash session.ts.", "Open old/session.ts."),
        ("Open source slash main.py.", "Open src/main.py."),
        // What is done with a path is no part of it.
        ("Cut source slash user.ts.", "Cut src/user.ts."),
        ("Update docs slash guide.md.", "Update docs/guide.md."),
        ("Run slash opt slash x slash y.sh.", "Run /opt/x/y.sh."),
        // Plurals, and names in the capitals they were heard in.
        (
            "The APIs are slow and the CLIs too.",
            "The APIs are slow and the CLIs too.",
        ),
        (
            "I use HookEvent and Tidepool.",
            "I use HookEvent and Tidepool.",
        ),
        // A folder that is not said as it is written, and a file that is.
        (
            "Look at source.zip and temp.log.",
            "Look at source.zip and temp.log.",
        ),
        (
            "Open old slash source slash user.ts.",
            "Open old/source/user.ts.",
        ),
        ("Read source dot MD.", "Read source.md."),
        (
            "Open docs slash source slash new.py.",
            "Open docs/source/new.py.",
        ),
        ("Open production dot ENV.", "Open production .env."),
        // In the capitals it was heard in.
        ("Set max underscore retries.", "Set max_retries."),
        ("Set MAX underscore RETRIES.", "Set MAX_RETRIES."),
        // Branches are called what is being talked about.
        ("We need to add OAuth to it.", "We need to add OAuth to it."),
        ("Let's switch to dark mode.", "Let's switch to dark mode."),
        ("Merge add OAuth into main.", "Merge add-oauth into main."),
        (
            "Delete the add OAuth branch.",
            "Delete the add-oauth branch.",
        ),
        ("The kov login is broken.", "The kov login is broken."),
        ("Merge kov login into main.", "Merge kov-login into main."),
        ("We should fix kov today.", "We should fix kov today."),
        // Of ordinary words, only where they are said to be a name.
        ("The landing page is slow.", "The landing page is slow."),
        (
            "Put it in a landing page folder.",
            "Put it in a landing page folder.",
        ),
        // Its hyphen was said; but not half of something else.
        ("Look at landing dash page.", "Look at landing-page."),
        (
            "A landing dash page dash break.",
            "A landing dash page dash break.",
        ),
        (
            "Every landing page project is late.",
            "Every landing page project is late.",
        ),
        (
            "The branch landing page wants is gone.",
            "The branch landing page wants is gone.",
        ),
        (
            "Open the landing page folder.",
            "Open the landing-page folder.",
        ),
        (
            "Look in the folder called check in.",
            "Look in the folder called check-in.",
        ),
        (
            "On landing, page three is missing.",
            "On landing, page three is missing.",
        ),
        (
            "The function use session is wrong.",
            "The function useSession is wrong.",
        ),
        (
            "We use session cookies there.",
            "We use session cookies there.",
        ),
        // An English word is that word.
        (
            "He gave API keys to everyone.",
            "He gave API keys to everyone.",
        ),
        (
            "Gave API keys to kov engine.",
            "Gave API keys to kov-engine.",
        ),
        // Nor is a colleague a project.
        ("Give Kav API access.", "Give Kav API access."),
        ("Kav API access is off.", "Kav API access is off."),
        ("Ask Kav Engine, will you?", "Ask Kav Engine, will you?"),
        // What sounds a little like a name is another.
        ("Look at Kavon Engine.", "Look at Kavon Engine."),
        ("Look at Kuv Engines.", "Look at Kuv Engines."),
        ("Look at Zev Engine.", "Look at Zev Engine."),
        ("Look at Kiv Enjin.", "Look at Kiv Enjin."),
        ("Look at Kuff Engine.", "Look at Kuff Engine."),
        // An English word with no capital is one, whatever is beside it.
        (
            "I like the cove API and Kav Engine.",
            "I like the cove API and kov-engine.",
        ),
        (
            "In this project Cove Engine is used.",
            "In this project Cove Engine is used.",
        ),
        // "Off" is a word, but where it can be none.
        (
            "Is it on or off slash session.ts?",
            "Is it on or off slash session.ts?",
        ),
        ("Put it onslash session.ts.", "Put it onslash session.ts."),
        ("Turn it offslash main.rs.", "Turn it offslash main.rs."),
        ("They cancel the studio.", "They cancel the studio."),
        (
            "The cloud code of conduct is new.",
            "The cloud code of conduct is new.",
        ),
        (
            "A sync of the front end is due.",
            "A sync of the front end is due.",
        ),
        (
            "Run it on Server 2003 K1 or not.",
            "Run it on Server 2003 K1 or not.",
        ),
    ] {
        assert_eq!(typed(heard), wanted);
    }
}

#[test]
fn a_known_name_is_written_where_it_was_heard() {
    for (heard, wanted) in [
        // To the letter.
        (
            "Compare kov API and kov engine.",
            "Compare kov-api and kov-engine.",
        ),
        (
            "Restart it on K one, then ping T 4.",
            "Restart it on k1, then ping t4.",
        ),
        (
            "Go to tilde slash KW slash kov engine.",
            "Go to ~/kw/kov-engine.",
        ),
        (
            "Merge fix slash login redirect today.",
            "Merge fix/login-redirect today.",
        ),
        (
            "Read claude dot M D and dot env.",
            "Read CLAUDE.md and .env.",
        ),
        // By its sound, where what was heard is no English.
        ("Ask in Kav Engine about it.", "Ask in kov-engine about it."),
        (
            "Open the Cove Engine folder.",
            "Open the kov-engine folder.",
        ),
        // Or was taken for a name, with another of the family beside it.
        (
            "There are Cove API and Kav Engine.",
            "There are kov-api and kov-engine.",
        ),
        // A folder heard as a word that none is called by.
        (
            "The bug is in offslash session.ts near it.",
            "The bug is in auth/session.ts near it.",
        ),
        (
            "The bug is in off slash session.t s.",
            "The bug is in auth/session.ts.",
        ),
    ] {
        assert_eq!(typed(heard), wanted);
    }
}

#[test]
fn another_reading_is_taken_only_for_what_is_no_english() {
    let lexicon = Lexicon::new(names());
    let write = |stretches: &[&[&str]]| {
        let stretches: Vec<Stretch> = stretches
            .iter()
            .map(|readings| readings.iter().map(|text| (*text).to_owned()).collect())
            .collect();
        lexicon.write(&stretches).text
    };
    assert_eq!(
        write(&[
            &["Look"],
            &[" until to", " until just", " in Tilda"],
            &[" slash"],
            &[" KW", " kw"],
            &[" and tell me."],
        ]),
        "Look in ~/kw and tell me."
    );
    assert_eq!(
        write(&[
            &["Checksaw slash main.rs", "Check source slash main.rs"],
            &[" again."]
        ]),
        "Check src/main.rs again."
    );
    // The first reading is all English, or right.
    for first in [
        "The landing page",
        "Open source slash users.ts",
        "git reset dash dash hard",
    ] {
        let others = [
            first,
            "the-app",
            "Open source slash user.ts",
            "Tilda slash KW",
        ];
        assert_eq!(write(&[&others]), typed(first), "{first}");
    }
    assert_eq!(
        write(&[
            &["Can you make the"],
            &[" button", " bottom"],
            &[" bigger?"]
        ]),
        "Can you make the button bigger?"
    );
    assert_eq!(write(&[]), "");
    assert_eq!(write(&[&[], &[""], &["Yes."]]), "Yes.");
}

#[test]
fn a_word_of_the_users_own_is_written_as_they_have_it() {
    let own = |word: &str, said: Option<&str>| Known {
        said: said.map(str::to_owned),
        ..Known::new(word, Source::Own)
    };
    let lexicon = Lexicon::new([
        own("kctl", Some("cube cuttle")),
        own("Console", None),
        own("Tidepool", None),
        own("nora", None),
        own("kestrel-ui", None),
    ]);
    let typed = |text: &str| write(&lexicon, text);
    assert_eq!(typed("Run cube cuttle again."), "Run kctl again.");
    // To the letter wherever it is heard, an ordinary word too: they asked
    // for it.
    assert_eq!(typed("Open the console."), "Open the Console.");
    assert_eq!(
        typed("Is tide pool or tidepool up?"),
        "Is Tidepool or Tidepool up?"
    );
    // But no capital that was heard is taken away, and nothing is taken
    // for it that is another word.
    assert_eq!(typed("Nora said so."), "Nora said so.");
    assert_eq!(
        typed("Cancel it, and console them."),
        "Cancel it, and Console them."
    );
    // By its sound only a word that somebody made up, and a kestrel is a
    // bird; and no name of one word.
    assert_eq!(typed("Look at kestral UI."), "Look at kestral UI.");
    assert_eq!(typed("Is Tidepoole up?"), "Is Tidepoole up?");
}

#[test]
fn a_name_that_could_not_be_said_is_none() {
    // (What is let in is tested where the names are gathered.)
    let odd = [
        "search-bar rm -rf",
        "date-picker\nrm",
        "price-list\u{202e}",
        "",
        "/",
        "...",
        "日本",
    ];
    let lexicon = Lexicon::new(odd.iter().map(|name| Known::new(name, Source::App)));
    assert_eq!(lexicon.len(), Lexicon::new([]).len());
    let text = "Open the search bar folder and the price list file.";
    assert_eq!(write(&lexicon, text), text);
}

#[test]
fn nothing_that_is_heard_can_break_it() {
    let lexicon = Lexicon::new(names());
    for text in [
        "",
        " ",
        ".",
        "/",
        "~",
        "--",
        "dash dash",
        "slash",
        "slash slash slash",
        "dot dot dot",
        "tilde slash",
        "a.b.c/d_e-f~g",
        "ÉCLAIR slashé dot ts ünderscore",
        "日本語 slash テスト.ts",
        "İstanbul slash ǅ dot rs",
        "99999999999999999999 dot 5",
        "v",
        "151",
        "are",
        "until the slash",
        "until the",
        "version",
        "version 99999999999",
        "https colon slash slash",
        "\u{1b}[2J\ttilde slash kw\u{7}",
        "K one colon",
        "main.rs colon",
        "’ slash ’.ts",
    ] {
        let _ = lexicon.write(&[vec![text.to_owned()]]);
        let _ = lexicon.write(&[vec![text.to_owned(), "x".to_owned()], vec![text.to_owned()]]);
    }
    let own = |word: &str| Known::new(word, Source::Own);
    let odd = Lexicon::new(["½", "–", "É/ü.ts", "a", "日本 語"].map(own));
    assert_eq!(write(&odd, "Just say so."), "Just say so.");
}

#[test]
fn of_two_names_with_the_same_letters_neither_is_written() {
    let write = |names: &[(&str, Source)], text: &str| {
        let names = names.iter().map(|(name, source)| Known::new(name, *source));
        write(&Lexicon::new(names), text)
    };
    let two = [
        ("user-card.tsx", Source::Screen),
        ("usercard.tsx", Source::Screen),
    ];
    let heard = "Open user card dot TSX.";
    assert_eq!(write(&two[..1], heard), "Open user-card.tsx.");
    assert_eq!(write(&two, heard), heard);
    // But for the one that was heard as it is written.
    let whole = "Open usercard.tsx.";
    assert_eq!(write(&two, whole), whole);
    // By their sound too.
    let two = [("kov-api", Source::App), ("kuv-api", Source::App)];
    assert_eq!(write(&two[..1], "Look at Kav API."), "Look at kov-api.");
    assert_eq!(write(&two, "Look at Kav API."), "Look at Kav API.");
    // What the user has goes before what is built in, and what they
    // listed before that.
    let here = [("readme.md", Source::Screen), ("Readme.md", Source::Own)];
    assert_eq!(write(&here[..1], "See read me dot MD."), "See readme.md.");
    assert_eq!(write(&here, "See read me dot MD."), "See Readme.md.");
    assert_eq!(write(&[], "See read me dot MD."), "See README.md.");
}

#[test]
fn off_is_a_folder_only_where_it_is_certain() {
    let write = |names: &str, text: &str| write(&Lexicon::new(of(Source::Screen, names)), text);
    let heard = "See offslash session.ts.";
    assert_eq!(write("auth/session.ts", heard), "See auth/session.ts.");
    // Two files it could be, or one that does not sound like it.
    assert_eq!(write("auth/session.ts api/session.ts", heard), heard);
    assert_eq!(write("api/session.ts", heard), heard);
    assert_eq!(write("office/session.ts", heard), heard);
    assert_eq!(write("auth/sessions.ts", heard), heard);
    assert_eq!(write("", heard), heard);
}

#[test]
fn what_was_changed_is_told_with_it() {
    let lexicon = Lexicon::new(names());
    let changed = |stretches: &[&[&str]]| -> Vec<String> {
        let stretches: Vec<Stretch> = stretches
            .iter()
            .map(|readings| readings.iter().map(|text| (*text).to_owned()).collect())
            .collect();
        let written = lexicon.write(&stretches);
        let words = written.words().filter(|(_, changed)| *changed);
        words.map(|(word, _)| word.to_owned()).collect()
    };
    assert_eq!(
        changed(&[
            &["Run cargo test dash dash locked in kov API, then"],
            &["stop."]
        ]),
        ["--locked", "kov-api,"]
    );
    assert!(changed(&[&["Open src/main.rs and run cargo test."]]).is_empty());
    // Of another reading than the first too, though it is a name as it
    // stands there; and only what is other in it.
    assert_eq!(
        changed(&[&["Checksaw slash main.rs now", "Check src/main.rs now"]]),
        ["Check", "src/main.rs"]
    );
}

#[test]
fn a_long_list_is_not_gone_through_for_every_word() {
    // Four thousand projects, and one sentence that has no name in it.
    let vowels = ['a', 'e', 'i', 'o', 'u'];
    let names = (0..4000).map(|n: usize| {
        let (a, b, c) = (vowels[n % 5], vowels[n / 5 % 5], n / 25);
        Known::new(&format!("kr{a}v{b}x-part{c}-panel"), Source::Own)
    });
    let lexicon = Lexicon::new(names);
    assert!(lexicon.len() > 4000);
    let _ = write(
        &lexicon,
        "Then have a look at why the second one is so slow to load today.",
    );
    assert_eq!(lexicon.looked.get(), 0);
    // One with a word of theirs looks at those that have it.
    let _ = write(&lexicon, "The panel is slow.");
    assert!(lexicon.looked.get() < 10, "{}", lexicon.looked.get());
}

#[test]
fn an_entry_of_the_users_own_may_be_as_long_as_they_like() {
    let long = format!("{}-end", ["quilbox"; 40].join("-"));
    let own = Known {
        said: Some("the long one".to_owned()),
        ..Known::new(&long, Source::Own)
    };
    assert!(own.sound() && long.len() > 300);
    let lexicon = Lexicon::new([own]);
    assert_eq!(write(&lexicon, "Use the long one."), format!("Use {long}."));
    let heard = long.replace('-', " ");
    assert_eq!(write(&lexicon, &heard), long);
}

#[test]
fn a_command_that_is_all_that_is_said_has_no_full_stop() {
    for text in ["Slash usage.", "slash usage", " Slash  usage?"] {
        assert_eq!(command_alone(text).as_deref(), Some("/usage"), "{text}");
    }
    for text in [
        "Slash usage by half.",
        "Slash usage. Then stop.",
        "Slash prices.",
        "Usage.",
        "Slash",
        "",
    ] {
        assert_eq!(command_alone(text), None, "{text}");
    }
}
