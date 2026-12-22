use super::*;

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
        needs: "the slash: a tilde alone stays a word",
        example: ("Look in Tilda slash KW please.", "Look in ~/kw please."),
        leaves: &["Tilda came to dinner.", "Put a tilde over the n."],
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
        needs: "a file's ending in it, a known path or a known name that is no English; two slashes \
                after a folder of source code; or a branch's kind (fix, feature) right after \
                \"branch\", \"merge\" or the like",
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
        ],
    },
    Form {
        said: "slash NAME slash NAME",
        typed: "/NAME/NAME",
        needs: "a folder at the top of a Mac first (etc, tmp, users); or one that is no word, by \
                itself, after \"in\" or \"to\"",
        example: ("Look at slash ETC slash hosts.", "Look at /etc/hosts."),
        leaves: &[
            "The slash and burn approach did not work.",
            "They slash jobs slash benefits every year.",
            "It is a yes slash home slash work thing.",
        ],
    },
    Form {
        said: "slash COMMAND",
        typed: "/COMMAND",
        needs: "one of Claude Code's own commands, and to be all that is said, or \"run\", \"use\" \
                or \"type\" before it and no more of a sentence than goes on; or \"command\" after",
        example: ("Run slash compact now.", "Run /compact now."),
        leaves: &[
            "They want to slash review times.",
            "Slash cost by ten percent this year.",
            "Slash memory use by a third.",
        ],
    },
    Form {
        said: "NAME dot ENDING",
        typed: "NAME.ENDING",
        needs: "an ending that is no word (t s, r s, toml), or a file that is known",
        example: (
            "Open parser dot P Y and package.jason.",
            "Open parser.py and package.json.",
        ),
        leaves: &[
            "Make sure you dot your i's.",
            "Make the red dot go away.",
            "You need to give the .com ending yourself.",
            "It is the red dot Jason drew.",
        ],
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
        needs: "a program in the sentence, or \"with\", \"use\" or the like right before it, and a \
                word after it that is no \"it\" or \"and\"",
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
        ],
    },
    Form {
        said: "COMMAND dash LETTER",
        typed: "COMMAND -LETTER",
        needs: "a program no more than three words before, and no comma: letters, not a word that \
                sounds like one",
        example: ("Use grep dash R on it.", "Use grep -r on it."),
        leaves: &[
            "Press the dash A key.",
            "Make a dash, you have time.",
            "Find the dash, see if it's too long.",
        ],
    },
    Form {
        said: "NAME underscore NAME",
        typed: "NAME_NAME",
        needs: "to be called a name (\"rename\", \"the variable\", \"set\"), and no plural before \
                it, which underscores something; or more than one underscore",
        example: (
            "Rename load underscore config now.",
            "Rename load_config now.",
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
        ],
    },
    Form {
        said: "version fifteen one",
        typed: "version 15.1",
        needs: "\"version\" or \"release\" right before it, and to be a version that is about, or \
                the next after one",
        example: (
            "Is version 151 or version 14 2 out?",
            "Is version 15.1 or version 14.2 out?",
        ),
        leaves: &[
            "I need 151 page notes for the version we ship.",
            "The limit went from 142 to 151.",
            "Version 120 and version 2019 and version 199 are old.",
            "Lunch is at 1230 and the release is at 1510.",
            "We ship 151 boxes a week.",
            "The release of 14 people, and to release 142 prisoners.",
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
        ],
    },
    Form {
        said: "NPM run",
        typed: "npm run",
        needs: "a command of npm's after it",
        example: (
            "Do NPM install and NPX vitest.",
            "Do npm install and npx vitest.",
        ),
        leaves: &["We use NPM for that."],
    },
    Form {
        said: "grab dash r",
        typed: "grep -r",
        needs: "an option after it",
        example: ("Use grab dash R here.", "Use grep -r here."),
        leaves: &["Grab a coffee.", "Grab a dash of milk."],
    },
    Form {
        said: "the read me",
        typed: "the README",
        needs: "\"the\", \"a\" or \"our\" before it, and nothing after it that it could be read",
        example: ("Update the read me.", "Update the README."),
        leaves: &["Read me the last one.", "Can you read me what it says?"],
    },
    Form {
        said: "on our two",
        typed: "on t4",
        needs: "a machine called so, \"session on\" or \"ssh\" before it or another machine in the \
                sentence, and nothing after it that is counted",
        example: (
            "Copy it from K1 to tea four, and restart the session on tea four.",
            "Copy it from k1 to t4, and restart the session on t4.",
        ),
        leaves: &[
            "Go to tea at four with her.",
            "Go on to tea four times a day.",
        ],
    },
    Form {
        said: "https colon slash slash HOST",
        typed: "https://HOST",
        needs: "all of it",
        example: (
            "Open https colon slash slash example dot com slash docs.",
            "Open https://example.com/docs.",
        ),
        leaves: &["He typed a colon, slash, slash."],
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
        "fix/login-redirect",
        "feature/dark-mode",
        "landing-page",
        "check-in",
        "the-app",
        "update-docs",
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
    ];
    (app.iter().map(|name| Known::new(name, Source::App)))
        .chain(screen.iter().map(|name| Known::new(name, Source::Screen)))
        .collect()
}

fn typed(text: &str) -> String {
    Lexicon::new(names()).write(&[vec![text.to_owned()]])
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

/// The lists of names a sentence of plain English is tried with: none; a
/// repository's files; numbers on the screen; a web shop's; and what is
/// named after the words everyone uses.
fn lists() -> Vec<(&'static str, Lexicon)> {
    let of = |source, names: &str| -> Vec<Known> {
        names
            .split_whitespace()
            .map(|name| Known::new(name, source))
            .collect()
    };
    let shop = "src/components/mobile-menu.tsx src/components/date-picker.tsx src/hooks/useCart.ts \
                src/components/search-bar.tsx src/components/side-bar.tsx src/lib/date.ts src/user.ts \
                src/components/shopping-cart/cart-item.tsx src/components/user-profile.tsx LICENSE \
                src/components/ProductList.tsx src/pages/new-checkout.tsx email-templates Resources \
                CONTRIBUTING.md TODO design-system price-list.py error-page login-form bug-fixes";
    let words = "~/work/home ~/work/test ~/work/notes ~/work/design ~/work/the-app ~/work/go \
                 ~/work/console ~/work/my-app ~/work/todo ~/work/to-do ~/work/good-morning \
                 ~/work/hello-world ~/work/set-up ~/work/follow-up ~/work/check-in ~/work/read-me \
                 ~/work/client-server ~/work/front-end ~/work/data-center ~/work/old-stuff \
                 ~/work/web-api api one mini studio k1 k2 t2 p4 b1 j4 fix/login fix/the-bug fix/tests \
                 new-design dark-mode clean-up add-tests update-docs make-it-work main dev wip \
                 release/next 0.14.2";
    let shops = "~/work/shop-front ~/work/back-office ~/work/landing-page ~/work/admin-panel \
                 ~/work/price-tracker feature/gift-cards release-notes order-shipped";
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
        ("words", Lexicon::new(of(Source::App, words))),
    ]
}

#[test]
fn plain_english_is_typed_as_it_was_heard_whatever_names_there_are() {
    let lists = lists();
    let mut count = 0;
    for line in include_str!("plain.txt").lines() {
        if line.is_empty() || line.starts_with('#') || line == "----" {
            continue;
        }
        let stretches: Vec<Stretch> = line
            .split('\t')
            .map(|readings| readings.split('|').map(str::to_owned).collect())
            .collect();
        let first: Vec<&str> = stretches
            .iter()
            .map(|readings| readings[0].trim())
            .collect();
        for (name, lexicon) in &lists {
            assert_eq!(
                lexicon.write(&stretches),
                first.join(" "),
                "with the names of {name}"
            );
        }
        count += 1;
    }
    assert!(count > 1200, "{count}");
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
        ("Use dash dash rebate.", "Use --rebate."),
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
        // Of ordinary words, only where they are said to be a name.
        ("The landing page is slow.", "The landing page is slow."),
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
        ("Deploy alumin web today.", "Deploy lumen-web today."),
        ("Is it on Githab?", "Is it on GitHub?"),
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
            "The bug is in all slash session.t s.",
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
        lexicon.write(&stretches)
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
    let typed = |text: &str| lexicon.write(&[vec![text.to_owned()]]);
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
    assert_eq!(typed("Look at kestral UI."), "Look at kestrel-ui.");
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
    assert_eq!(lexicon.write(&[vec![text.to_owned()]]), text);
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
    assert_eq!(
        odd.write(&[vec!["Just say so.".to_owned()]]),
        "Just say so."
    );
}
