//! The panel, driven as it is by whoever keeps it: what it asks, what is
//! brought to it, and what it says.

use super::*;
use crate::changes::{
    list::tests::change,
    wire::{self, Count, Diff, Entry, File},
};

fn tab(name: &str, machine: Option<&str>, branch: &str, files: Option<u64>) -> Tab {
    Tab {
        name: name.to_owned(),
        machine: machine.map(str::to_owned),
        branch: branch.to_owned(),
        files,
    }
}

fn head() -> Head {
    Head {
        branch: Some("fix/cart-rounding".to_owned()),
        at: "3e1f0a2".to_owned(),
        upstream: true,
        ahead: 2,
        behind: 1,
        doing: String::new(),
    }
}

fn status() -> Status {
    let mut renamed = change(Side::Staged, 'R', "src/money/round.ts");
    renamed.was = Some(Name::new("src/cart/round.ts"));
    Status {
        top: "~/work/storefront".to_owned(),
        head: head(),
        files: vec![
            change(Side::Staged, 'M', "src/cart/discounts.ts"),
            renamed,
            change(Side::Unstaged, 'M', "src/cart/totals.ts"),
            change(Side::Unstaged, 'D', "src/cart/legacy-tax.ts"),
            change(Side::New, 'U', "src/cart/totals.fixtures.ts"),
            change(Side::New, 'U', "public/img/gift-card.png"),
        ],
        now: 1_000_000,
        ..Status::default()
    }
}

fn counts() -> Counts {
    let count = |side, path: &str, plus, minus, binary| Count {
        side,
        path: Name::new(path),
        plus,
        minus,
        binary,
    };
    Counts {
        files: vec![
            count(Side::Staged, "src/cart/discounts.ts", 49, 6, false),
            count(Side::Staged, "src/money/round.ts", 3, 3, false),
            count(Side::Unstaged, "src/cart/totals.ts", 30, 14, false),
            count(Side::Unstaged, "src/cart/legacy-tax.ts", 0, 20, false),
            count(Side::New, "src/cart/totals.fixtures.ts", 54, 0, false),
            count(Side::New, "public/img/gift-card.png", 0, 0, true),
        ],
        partly: false,
    }
}

/// A diff with `lines` in it, of which the 11th and the 41st changed.
fn a_diff(lines: usize) -> String {
    let mut text = format!("@@ -1,{lines} +1,{lines} @@\n");
    for n in 1..=lines {
        if n == 11 || n == 41 {
            text.push_str(&format!("-const old{n} = {n};\n+const new{n} = {n};\n"));
        } else {
            text.push_str(&format!(" line {n}\n"));
        }
    }
    text
}

/// Answer whatever it asks, as a project with these would, until it asks no
/// more.
fn answer(view: &mut View, status: &Status) {
    let now = Instant::now();
    loop {
        let asks = view.take_asks();
        if asks.is_empty() {
            return;
        }
        for what in asks {
            let answer = match &what {
                What::Status => Answer::Status(status.clone()),
                What::Counts => Answer::Counts(counts()),
                What::Diff { .. } => Answer::Diff(Diff {
                    text: a_diff(60),
                    ..Diff::default()
                }),
                What::File { .. } => Answer::File(File {
                    text: (1..=30).map(|n| format!("line {n}\n")).collect(),
                    size: 200,
                    marks: vec![(3, 4, true)],
                    ..File::default()
                }),
                What::Folders(paths) => Answer::Folders(paths.iter().map(level).collect()),
                What::Names => Answer::Names(Names {
                    names: ["README.md", "src/App.tsx", "src/cart/totals.ts"]
                        .map(Name::new)
                        .to_vec(),
                    more: false,
                }),
                What::Picture { .. } => {
                    view.take(&what, Got::Picture((640, 400), 18_000), now);
                    continue;
                }
                What::Brief => panic!("the panel does not ask for that"),
            };
            view.take(&what, ready(&what, answer).unwrap(), now);
        }
    }
}

fn level(path: &Name) -> Level {
    let names: &[(&str, Node, bool)] = match &*path.text() {
        "" => &[
            ("node_modules", Node::Folder, true),
            ("src", Node::Folder, false),
            ("README.md", Node::File, false),
        ],
        "src" => &[
            ("cart", Node::Folder, false),
            ("App.tsx", Node::File, false),
        ],
        "src/cart" => &[
            ("discounts.ts", Node::File, false),
            ("totals.ts", Node::File, false),
        ],
        _ => &[],
    };
    Level {
        path: path.clone(),
        entries: (names.iter())
            .map(|(name, node, ignored)| Entry {
                name: name.as_bytes().to_vec(),
                node: *node,
                ignored: *ignored,
            })
            .collect(),
        more: false,
        why: None,
    }
}

fn storefront(cols: u16, rows: u16) -> View {
    let mut view = View::new(vec![tab("storefront", None, "", None)], 0);
    view.fit(cols, rows);
    answer(&mut view, &status());
    view.frame(Instant::now());
    view
}

fn press(key: Key, mods: Mods) -> KeyInput {
    KeyInput {
        key,
        mods,
        action: KeyAction::Press,
        text: None,
        unshifted: None,
        consumed_mods: Mods::empty(),
    }
}

fn key(view: &mut View, key: Key) -> Action {
    view.key(&press(key, Mods::empty()))
}

fn all(view: &mut View) -> String {
    view.lines(Instant::now()).join("\n")
}

/// Where some words are: the cell they begin at.
fn find(view: &mut View, words: &str) -> (u16, u16) {
    let lines = view.lines(Instant::now());
    for (y, line) in lines.iter().enumerate() {
        if let Some(at) = line.find(words) {
            return (
                line[..at].chars().map(crate::session::char_cells).sum(),
                y as u16,
            );
        }
    }
    panic!("{words:?} is not there:\n{}", lines.join("\n"));
}

fn click(view: &mut View, words: &str) -> Action {
    let (x, y) = find(view, words);
    let action = view.press(x, y, Instant::now());
    view.release();
    view.clicked = None;
    action
}

fn chosen(view: &View) -> String {
    let of = view.on_folder.as_ref().or(view.chosen.as_ref());
    of.map(|of| of.path().text().into_owned())
        .unwrap_or_default()
}

#[test]
fn it_reads_what_has_changed_and_then_the_counts_and_the_first_file() {
    let mut view = View::new(vec![tab("storefront", None, "", None)], 0);
    view.fit(168, 52);
    assert!(view.waiting() && view.brief().is_none());
    assert_eq!(view.take_asks(), [What::Status]);
    assert!(all(&mut view).contains("reading…"));
    let now = Instant::now();
    view.take(&What::Status, Got::Status(status()), now);
    let asks = view.take_asks();
    assert_eq!(asks[0], What::Counts);
    assert!(
        matches!(&asks[1], What::Diff { path, side: Side::Staged, .. } if *path == Name::new("src/cart/discounts.ts"))
    );
    // The list is there before the counts are.
    let said = all(&mut view);
    assert!(
        said.contains("6 files") && said.contains("Staged 2") && !said.contains("+182"),
        "{said}"
    );
    view.take(&What::Counts, Got::Counts(counts()), now);
    assert!(all(&mut view).contains("+136 −43"));
    let brief = view.brief().unwrap();
    assert_eq!(
        (brief.files, brief.plus, brief.minus, brief.partly),
        (6, 136, 43, false)
    );
}

#[test]
fn it_says_what_the_mock_up_says() {
    let mut view = storefront(168, 52);
    click(&mut view, "totals.ts src/cart");
    answer(&mut view, &status());
    let said = all(&mut view);
    for words in [
        "storefront  fix/cart-rounding  ↑2 ↓1",
        "6 files  +136 −43",
        "Changes 6   All files",
        "❯  filter",
        "Staged 2",
        "Not staged 2",
        "New files 2",
        "M discounts.ts src/cart",
        "+49  −6",
        "R round.ts src/money",
        "D legacy-tax.ts src/cart",
        "U gift-card.png public/img",
        "picture",
        "M  src/cart/totals.ts",
        "… 7 lines",
        "11      − const old11 = 11;",
        "11 + const new11 = 11;",
        "↑↓ files",
        "tab all files",
        "esc close",
        "read just now",
    ] {
        assert!(said.contains(words), "{words:?} is not in:\n{said}");
    }
    // All of it in the place it has in the picture.
    assert_eq!(find(&mut view, "storefront").1, 1);
    assert_eq!(find(&mut view, "Changes 6").1, 3);
    assert_eq!(find(&mut view, "Staged 2").1, 7);
}

#[test]
fn it_can_be_laid_out_in_any_room_there_is() {
    let tabs = [
        tab("storefront", None, "fix/cart-rounding", Some(7)),
        tab("billing-api", Some("mini"), "invoices-v2", Some(4)),
        tab("工作区", Some("a machine with a long name"), "main", None),
    ];
    let mut long = status();
    long.files
        .extend((0..80).map(|n| change(Side::Unstaged, 'M', &format!("lib/f{n}/{n}.ts"))));
    long.files.push(change(
        Side::Conflict,
        '!',
        "工作/very/long/path/to/a/file/that/goes/on/区.ts",
    ));
    for rows in (1..70).step_by(3) {
        for cols in (2..240).step_by(7).chain([91, 92, 93]) {
            for several in [false, true] {
                let mut view = View::new(tabs[..if several { 3 } else { 1 }].to_vec(), 0);
                view.fit(cols, rows);
                view.frame(Instant::now());
                answer(&mut view, &long);
                for keys in [
                    Key::ArrowDown,
                    Key::Tab,
                    Key::ArrowDown,
                    Key::PageDown,
                    Key::End,
                    Key::Tab,
                ] {
                    key(&mut view, keys);
                    answer(&mut view, &long);
                    let frame = view.frame(Instant::now());
                    assert_eq!(frame.rows, rows);
                    let inside = |cell: &crate::session::Cell| cell.x < cols;
                    assert!(
                        frame
                            .changed
                            .iter()
                            .all(|(y, cells)| *y < rows && cells.iter().all(inside))
                    );
                    let places = &view.places;
                    assert!(
                        places.list.0.end <= cols && places.page.0.end <= cols,
                        "{cols}x{rows}"
                    );
                    // The list and the page are never in each other's way,
                    // nor over the keys.
                    if rows > 12 && cols > 20 {
                        assert!(
                            places.page.1.end <= places.keys && places.list.1.end <= places.keys
                        );
                        let beside = places.list.0.end <= places.page.0.start;
                        assert!(beside || places.list.1.end <= places.name, "{cols}x{rows}");
                        assert!(
                            !places.list.1.is_empty() && !places.page.1.is_empty(),
                            "{cols}x{rows}"
                        );
                    }
                }
                // Any cell can be pointed at, pressed and dragged from.
                for (col, row) in [
                    (0, 0),
                    (cols - 1, rows - 1),
                    (cols / 2, rows / 2),
                    (cols / 4, rows / 3),
                ] {
                    view.hover(Some((col, row)));
                    view.press(col, row, Instant::now());
                    view.drag(cols / 2, rows - 1);
                    view.scroll(3);
                    view.release();
                    answer(&mut view, &long);
                    view.frame(Instant::now());
                }
            }
        }
    }
}

#[test]
fn a_file_is_gone_to_by_key_and_by_click_and_is_read_once() {
    let mut view = storefront(168, 52);
    assert_eq!(chosen(&view), "src/cart/discounts.ts");
    key(&mut view, Key::ArrowDown);
    assert_eq!(chosen(&view), "src/money/round.ts");
    // (The old name goes with it, for git to see the two as one.)
    let [What::Diff { was: Some(was), .. }] = &view.take_asks()[..] else {
        panic!()
    };
    assert_eq!(*was, Name::new("src/cart/round.ts"));
    // Stepped past before it came, it is no news when it does.
    key(&mut view, Key::ArrowDown);
    let late = What::Diff {
        path: Name::new("src/money/round.ts"),
        was: Some(Name::new("src/cart/round.ts")),
        side: Side::Staged,
        anyway: false,
    };
    let page = Got::Page(Page::default(), About::default());
    assert!(!view.take(&late, page, Instant::now()));
    assert_eq!(chosen(&view), "src/cart/totals.ts");
    answer(&mut view, &status());
    // Back, it is there still, and nothing is asked.
    key(&mut view, Key::ArrowUp);
    key(&mut view, Key::ArrowUp);
    assert_eq!(chosen(&view), "src/cart/discounts.ts");
    assert!(view.take_asks().is_empty() && !view.waiting());
    click(&mut view, "legacy-tax.ts");
    assert_eq!(
        (chosen(&view).as_str(), view.take_asks().len()),
        ("src/cart/legacy-tax.ts", 1)
    );
    // Up from the first and down from the last goes nowhere.
    for _ in 0..20 {
        key(&mut view, Key::ArrowDown);
    }
    assert_eq!(chosen(&view), "public/img/gift-card.png");
}

#[test]
fn folds_open_and_one_goes_from_change_to_change() {
    let mut view = storefront(168, 20);
    let rows = |view: &mut View| view.flow.starts.last().copied().unwrap();
    let folded = rows(&mut view);
    click(&mut view, "… 7 lines");
    view.frame(Instant::now());
    assert_eq!(rows(&mut view), folded + 6);
    view.key(&press(Key::Enter, Mods::SUPER));
    view.frame(Instant::now());
    assert_eq!(rows(&mut view), 62);
    view.key(&press(Key::ArrowDown, Mods::ALT));
    let first = view.top;
    view.key(&press(Key::ArrowDown, Mods::ALT));
    assert!(first > 0 && view.top > first, "{first} {}", view.top);
    assert!(all(&mut view).contains("const new41 = 41;"));
    view.key(&press(Key::ArrowUp, Mods::ALT));
    assert_eq!(view.top, first);
    // Again, and every fold is shut.
    view.key(&press(Key::Enter, Mods::SUPER));
    view.frame(Instant::now());
    assert_eq!(rows(&mut view), folded);
    // A key or the wheel just after a fold is turned, with nothing drawn in
    // between, goes on from where one was.
    view.key(&press(Key::Enter, Mods::SUPER));
    view.frame(Instant::now());
    view.key(&press(Key::ArrowDown, Mods::ALT));
    let at = view.top;
    assert!(at > 0);
    click(&mut view, "line 14");
    view.key(&press(Key::Enter, Mods::SUPER));
    view.key(&press(Key::Enter, Mods::SUPER));
    view.scroll(2);
    assert_eq!(view.top, at + 2);
    view.key(&press(Key::Enter, Mods::SUPER));
    view.key(&press(Key::Enter, Mods::SUPER));
    key(&mut view, Key::End);
    assert_eq!(view.top, 62 - view.page_rows());
    // (And just after it was read again.)
    view.reread();
    answer(&mut view, &status());
    view.scroll(-3);
    assert_eq!(view.top, 59 - view.page_rows());
    view.key(&press(Key::Enter, Mods::SUPER));
    view.frame(Instant::now());
    // Never past the end, nor before the start.
    key(&mut view, Key::End);
    let end = view.top;
    key(&mut view, Key::PageDown);
    assert_eq!(view.top, end);
    key(&mut view, Key::Home);
    key(&mut view, Key::PageUp);
    assert_eq!(view.top, 0);
}

#[test]
fn text_is_picked_and_copied_as_it_is_in_the_file() {
    let mut view = storefront(168, 52);
    let (x, y) = find(&mut view, "const old11");
    view.press(x, y, Instant::now());
    // (A press by itself picks nothing.)
    view.release();
    assert_eq!(view.picked_text(), None);
    view.clicked = None;
    view.press(x + 6, y, Instant::now());
    assert!(view.is_dragged() && view.drag(x + 4, y + 1));
    view.release();
    assert_eq!(view.picked_text().as_deref(), Some("old11 = 11;\nconst"));
    assert_eq!(
        view.key(&press(Key::C, Mods::SUPER)),
        Action::Copy("old11 = 11;\nconst".to_owned())
    );
    // Backwards it is the same; and over a fold, that there was one.
    view.press(x + 4, y + 1, Instant::now());
    view.drag(x + 6, y);
    view.release();
    assert_eq!(view.picked_text().as_deref(), Some("old11 = 11;\nconst"));
    let (_, end) = find(&mut view, "line 14");
    view.press(x, end, Instant::now());
    view.drag(x + 5, end + 2);
    assert_eq!(
        view.picked_text().as_deref(),
        Some("line 14\n… 23 lines\nline 3")
    );
    // Twice, and it is the word.
    let now = Instant::now();
    view.clicked = None;
    view.press(x + 7, y, now);
    view.release();
    view.press(x + 7, y, now + Duration::from_millis(100));
    assert_eq!(view.picked_text().as_deref(), Some("old11"));
    // Another file, and nothing is picked: then it is its path.
    key(&mut view, Key::ArrowDown);
    answer(&mut view, &status());
    assert_eq!(
        view.key(&press(Key::C, Mods::SUPER)),
        Action::Copy("src/money/round.ts".to_owned())
    );
}

#[test]
fn return_and_a_double_click_open_a_file_on_this_mac_alone() {
    let mut view = storefront(168, 52);
    let at = |path: &str, line| Action::Open(Name::new(path), line);
    assert_eq!(
        key(&mut view, Key::Enter),
        at("src/cart/discounts.ts", Some(11))
    );
    let (x, y) = find(&mut view, "totals.fixtures.ts");
    let now = Instant::now();
    assert_eq!(view.press(x, y, now), Action::None);
    assert_eq!(
        view.press(x, y, now + Duration::from_millis(200)),
        at("src/cart/totals.fixtures.ts", None)
    );
    // Two clicks that are not one after the other are two.
    view.press(x, y, now + Duration::from_secs(2));
    assert_eq!(view.press(x, y, now + Duration::from_secs(3)), Action::None);
    // One that is gone is not opened, and a picture is looked at.
    click(&mut view, "legacy-tax.ts");
    answer(&mut view, &status());
    assert_eq!(key(&mut view, Key::Enter), Action::None);
    assert!(all(&mut view).contains("it is gone"));
    click(&mut view, "gift-card.png");
    answer(&mut view, &status());
    assert_eq!(
        key(&mut view, Key::Enter),
        Action::Look(Name::new("public/img/gift-card.png"), None)
    );
    assert!(view.picture_place().is_some());
    assert!(all(&mut view).contains("640 × 400 · 17.6 KB"));
    // On another Mac, it is said why not.
    view.tabs[0].machine = Some("mini".to_owned());
    click(&mut view, "discounts.ts");
    answer(&mut view, &status());
    assert_eq!(key(&mut view, Key::Enter), Action::None);
    assert!(all(&mut view).contains("only files on this Mac are opened"));
}

#[test]
fn a_markdown_file_is_shown_as_it_is_written_and_return_has_it_laid_out_on_any_mac() {
    for machine in [None, Some("mini".to_owned())] {
        let mut view = storefront(168, 52);
        view.tabs[0].machine = machine;
        key(&mut view, Key::Tab);
        answer(&mut view, &status());
        click(&mut view, "README.md");
        // (As text, and not as a picture is asked for.)
        assert!(
            matches!(&view.asks[..], [What::File { .. }]),
            "{:?}",
            view.asks
        );
        answer(&mut view, &status());
        let said = all(&mut view);
        assert!(
            said.contains("line 14") && said.contains("⏎ laid out"),
            "{said}"
        );
        // At the first line that has changed.
        assert_eq!(
            key(&mut view, Key::Enter),
            Action::Look(Name::new("README.md"), Some(3))
        );
    }
}

#[test]
fn a_key_held_down_goes_on_moving_and_does_nothing_else_again() {
    let mut view = storefront(168, 52);
    let held = |key, mods| KeyInput {
        action: KeyAction::Repeat,
        ..press(key, mods)
    };
    for (key, mods) in [
        (Key::R, Mods::SUPER),
        (Key::Enter, Mods::empty()),
        (Key::Escape, Mods::empty()),
        (Key::Tab, Mods::empty()),
    ] {
        assert_eq!(view.key(&held(key, mods)), Action::None);
    }
    assert_eq!(view.mode, Mode::Changes);
    view.key(&held(Key::ArrowDown, Mods::empty()));
    assert_eq!(chosen(&view), "src/money/round.ts");
    // A letter goes on being typed, whichever it is.
    let r = KeyInput {
        text: Some("r".to_owned()),
        ..held(Key::R, Mods::empty())
    };
    view.key(&r);
    assert_eq!(view.filter, "r");
    // Let go, a key is nothing.
    let up = KeyInput {
        action: KeyAction::Release,
        ..press(Key::Escape, Mods::empty())
    };
    assert_eq!(view.key(&up), Action::None);
}

#[test]
fn what_is_typed_narrows_either_list() {
    let mut view = storefront(168, 52);
    view.text("totals");
    let said = all(&mut view);
    assert!(
        said.contains("❯ totals")
            && said.contains("totals.fixtures.ts")
            && !said.contains("Staged 2")
    );
    // The page is of the first that is left, and Return opens it.
    assert_eq!(chosen(&view), "src/cart/totals.ts");
    answer(&mut view, &status());
    assert!(all(&mut view).contains("M  src/cart/totals.ts"));
    assert!(matches!(
        key(&mut view, Key::Enter),
        Action::Open(path, _) if path == Name::new("src/cart/totals.ts")
    ));
    // Read again, with that file committed meanwhile: the next that is left,
    // and not the first of all.
    view.reread();
    let mut without = status();
    without.files.remove(2);
    answer(&mut view, &without);
    assert_eq!(chosen(&view), "src/cart/totals.fixtures.ts");
    view.reread();
    answer(&mut view, &status());
    // One that is chosen and still there stays.
    view.key(&press(Key::Backspace, Mods::SUPER));
    click(&mut view, "legacy-tax.ts");
    view.text("cart");
    assert_eq!(chosen(&view), "src/cart/legacy-tax.ts");
    // Nothing is left: then there is no page, nor anything to open or copy.
    view.text(" nothing like it");
    let said = all(&mut view);
    assert!(
        said.contains("nothing changed has that in its name")
            && said.contains("no file to show")
            && !said.contains("legacy-tax"),
        "{said}"
    );
    assert_eq!(key(&mut view, Key::Enter), Action::None);
    assert_eq!(view.key(&press(Key::C, Mods::SUPER)), Action::None);
    view.key(&press(Key::Backspace, Mods::SUPER));
    answer(&mut view, &status());
    let said = all(&mut view);
    assert!(said.contains("Staged 2") && said.contains("D  src/cart/legacy-tax.ts"));
    // In all the files, every name is asked for, once.
    key(&mut view, Key::Tab);
    answer(&mut view, &status());
    view.text("t");
    assert_eq!(view.take_asks(), [What::Names]);
    view.text("s");
    assert!(view.take_asks().contains(&What::Names));
    let names = Names {
        names: ["README.md", "src/App.tsx", "src/cart/totals.ts"]
            .map(Name::new)
            .to_vec(),
        more: false,
    };
    let got = ready(&What::Names, Answer::Names(names)).unwrap();
    view.take(&What::Names, got, Instant::now());
    assert_eq!(chosen(&view), "src/App.tsx");
    let said = all(&mut view);
    assert!(
        said.contains("App.tsx src") && said.contains("totals.ts src/cart"),
        "{said}"
    );
    key(&mut view, Key::Backspace);
    assert!(view.take_asks().iter().all(|ask| *ask != What::Names));
    // However long it is, and whatever is in it.
    view.text(&"x\u{202e}\n".repeat(500));
    assert!(view.filter.chars().count() <= 200 && !view.filter.contains('\n'));
    all(&mut view);
}

#[test]
fn the_tree_opens_on_the_way_to_the_file_that_was_looked_at() {
    let mut view = storefront(168, 52);
    click(&mut view, "M totals.ts");
    answer(&mut view, &status());
    assert_eq!(key(&mut view, Key::Tab), Action::None);
    let asks = view.take_asks();
    let folders = ["", "src", "src/cart"].map(Name::new).to_vec();
    assert!(asks.contains(&What::Folders(folders)), "{asks:?}");
    assert!(asks.contains(&What::File {
        path: Name::new("src/cart/totals.ts"),
        marks: true,
        anyway: false
    }));
    view.reread();
    answer(&mut view, &status());
    let said = all(&mut view);
    for words in [
        "▾ src",
        "▾ cart",
        "totals.ts",
        "legacy-tax.ts",
        "▸ node_modules",
        "ignored",
        "30 lines",
    ] {
        assert!(said.contains(words), "{words:?} is not in:\n{said}");
    }
    assert_eq!(chosen(&view), "src/cart/totals.ts");
    // Left goes out of the folder, and shuts it; right opens it again.
    key(&mut view, Key::ArrowLeft);
    assert_eq!(chosen(&view), "src/cart");
    key(&mut view, Key::ArrowLeft);
    assert!(all(&mut view).contains("▸ cart"));
    key(&mut view, Key::ArrowRight);
    assert!(all(&mut view).contains("▾ cart"));
    assert!(view.take_asks().is_empty());
    // Return on a folder opens and shuts it, and the page stays.
    assert_eq!(key(&mut view, Key::Enter), Action::None);
    assert!(all(&mut view).contains("▸ cart") && all(&mut view).contains("30 lines"));
}

#[test]
fn a_file_far_down_is_in_sight_once_the_folders_it_is_in_have_come() {
    let path = "lib/z/deep/target.ts";
    let mut one = status();
    one.files.push(change(Side::Unstaged, 'M', path));
    let mut view = View::new(vec![tab("x", None, "", None)], 0);
    view.fit(168, 40);
    answer(&mut view, &one);
    assert!(view.choose_path(path));
    answer(&mut view, &one);
    key(&mut view, Key::Tab);
    let many = |n: usize, name: &str, node| Entry {
        name: if n < 300 {
            format!("f{n:03}").into_bytes()
        } else {
            name.as_bytes().to_vec()
        },
        node: if n < 300 { Node::File } else { node },
        ignored: false,
    };
    let folder = |path: &Name| {
        let inner = match &*path.text() {
            "" => ("lib", Node::Folder),
            "lib" => ("z", Node::Folder),
            "lib/z" => ("deep", Node::Folder),
            _ => ("target.ts", Node::File),
        };
        Level {
            path: path.clone(),
            entries: (0..=300).map(|n| many(n, inner.0, inner.1)).collect(),
            ..Level::default()
        }
    };
    all(&mut view);
    for what in view.take_asks() {
        if let What::Folders(paths) = &what {
            let levels = paths.iter().map(folder).collect();
            view.take(&what, Got::Folders(levels), Instant::now());
        }
    }
    let said = all(&mut view);
    assert!(view.list_top > 900 && said.contains("target.ts"), "{said}");
    // From then on, the list is where it is put.
    view.hover(Some((10, 12)));
    view.scroll(-500);
    let top = view.list_top;
    view.take(
        &What::Folders(vec![Name::default()]),
        Got::Folders(vec![folder(&Name::default())]),
        Instant::now(),
    );
    assert_eq!(view.list_top, top);
}

#[test]
fn a_name_with_its_accents_apart_is_one_file_in_both_lists() {
    let (git, disk) = ("Pr\u{fc}fung.txt", "Pru\u{308}fung.txt");
    let one = Status {
        files: vec![change(Side::Unstaged, 'M', git)],
        ..status()
    };
    let mut view = View::new(vec![tab("x", None, "", None)], 0);
    view.fit(168, 40);
    answer(&mut view, &one);
    key(&mut view, Key::Tab);
    let level = Level {
        entries: vec![Entry {
            name: disk.as_bytes().to_vec(),
            node: Node::File,
            ignored: false,
        }],
        ..Level::default()
    };
    view.take(
        &What::Folders(vec![Name::default()]),
        Got::Folders(vec![level]),
        Instant::now(),
    );
    assert_eq!(view.chosen_row(), Some(0));
    let said = all(&mut view);
    assert!(said.contains(git) && !said.contains(disk), "{said}");
    // Chosen there, it is asked for by the name the disk has, and it is the
    // change that git has by the other.
    view.take_asks();
    assert!(view.choose_path(disk));
    let asked = view.take_asks();
    assert!(
        matches!(&asked[..], [What::File { path, marks: true, .. }] if *path == Name::new(disk)),
        "{asked:?}"
    );
    key(&mut view, Key::Tab);
    assert_eq!(
        view.chosen,
        Some(Of::Change((Side::Unstaged, Name::new(git))))
    );
}

#[test]
fn a_film_is_said_to_be_so_long_and_is_played_whatever_is_known_of_it() {
    let mut view = storefront(168, 52);
    let mut with = status();
    with.files.push(change(Side::New, 'U', "public/tour.mp4"));
    view.reread();
    answer(&mut view, &with);
    click(&mut view, "tour.mp4");
    assert!(matches!(&view.take_asks()[..], [What::Picture { path, .. }]
        if *path == Name::new("public/tour.mp4")));
    click(&mut view, "gift-card.png");
    answer(&mut view, &with);
    assert!(all(&mut view).contains("⏎ full size"));
    let film = What::Picture {
        path: Name::new("public/tour.mp4"),
        side: 0,
    };
    let known = Got::Film((1920, 1080), 3_355_443, 23_599_999);
    let not = Got::Not(Why::Failed("not played here: it is protected".to_owned()));
    for (got, says) in [
        (known, ["1920 × 1080 · 3.2 MB", "▶ 0:24"]),
        (not, ["It is not shown", "it is protected"]),
    ] {
        click(&mut view, "gift-card.png");
        answer(&mut view, &with);
        click(&mut view, "tour.mp4");
        view.take_asks();
        assert!(view.take(&film, got, Instant::now()));
        let said = all(&mut view);
        let new = ["new video", "⏎ play"];
        assert!(
            new.iter().chain(&says).all(|words| said.contains(words)),
            "{said}"
        );
        assert_eq!(view.picture_of(), None);
        assert_eq!(
            key(&mut view, Key::Enter),
            Action::Look(Name::new("public/tour.mp4"), None)
        );
    }
}

#[test]
fn what_is_only_called_a_picture_is_looked_at_as_any_file_is() {
    let mut view = storefront(168, 52);
    click(&mut view, "gift-card.png");
    let [what @ What::Picture { path, .. }] = &view.take_asks()[..] else {
        panic!()
    };
    assert!(view.fail(what, Trouble::Why(Why::NotPicture), Instant::now()));
    let asks = view.take_asks();
    let as_text = What::File {
        path: path.clone(),
        marks: false,
        anyway: false,
    };
    assert_eq!(asks[..], *std::slice::from_ref(&as_text));
    let text = Answer::File(File {
        text: "only words\n".into(),
        size: 11,
        ..File::default()
    });
    view.take(&as_text, ready(&as_text, text).unwrap(), Instant::now());
    let said = all(&mut view);
    assert!(
        said.contains("only words") && said.contains("new file") && !said.contains("new picture"),
        "{said}"
    );
    // Gone from and come back to, it is not asked for as a picture again.
    key(&mut view, Key::ArrowUp);
    answer(&mut view, &status());
    view.kept.clear();
    key(&mut view, Key::ArrowDown);
    assert_eq!(view.take_asks(), [as_text]);
}

#[test]
fn a_page_of_very_many_lines_is_drawn_as_fast_as_one_of_few() {
    let view_of = |lines: usize| {
        let mut view = View::new(vec![tab("x", None, "", None)], 0);
        view.fit(176, 58);
        let one = Status {
            files: vec![change(Side::Unstaged, 'M', "a.ts")],
            ..status()
        };
        view.take(&What::Status, Got::Status(one), Instant::now());
        let mut text = format!("@@ -1,{lines} +1,{lines} @@\n");
        for n in 0..lines / 2 {
            text.push_str(&format!("-  const v{n} = 1;\n+  const w{n} = 1;\n"));
        }
        let what = view.wanted.as_ref().unwrap().what.clone();
        let diff = Answer::Diff(Diff {
            text,
            ..Diff::default()
        });
        view.take(&what, ready(&what, diff).unwrap(), Instant::now());
        view.frame(Instant::now());
        view
    };
    // The quickest of a few: a machine that is busy makes the others longer.
    let frame = |view: &mut View| {
        let times = (0..12).map(|_| {
            let began = Instant::now();
            view.scroll_page(1);
            view.frame(began);
            began.elapsed()
        });
        times.min().unwrap()
    };
    let (mut few, mut many) = (view_of(200), view_of(200_000));
    let (one, other) = (frame(&mut few), frame(&mut many));
    eprintln!("a frame of 200 lines: {one:?}; of 200,000: {other:?}");
    // (With every line gone through for each, it is a hundred times as
    // long.)
    assert!(
        other < one * 8 + Duration::from_millis(2),
        "{one:?} {other:?}"
    );
}

#[test]
fn the_other_projects_are_gone_to_by_key_and_by_click() {
    let tabs = vec![
        tab("storefront", None, "fix/cart-rounding", Some(7)),
        tab("ios-app", None, "main", Some(0)),
        tab("billing-api", Some("mini"), "invoices-v2", Some(4)),
    ];
    let mut view = View::new(tabs.clone(), 0);
    view.fit(168, 52);
    answer(&mut view, &status());
    let said = all(&mut view);
    assert!(
        said.contains(
            "storefront fix/cart-rounding 6   ios-app main    mini  billing-api invoices-v2 4"
        ),
        "{said}"
    );
    assert_eq!(view.key(&press(Key::ArrowRight, Mods::ALT)), Action::Go(1));
    assert_eq!(view.key(&press(Key::ArrowLeft, Mods::ALT)), Action::Go(2));
    assert_eq!(click(&mut view, "billing-api"), Action::Go(2));
    assert_eq!(click(&mut view, "storefront"), Action::None);
    key(&mut view, Key::Tab);
    view.go(2);
    assert_eq!(view.at, 2);
    // It is read from the beginning, in the list that was looked at.
    let asks = view.take_asks();
    assert!(asks.contains(&What::Status) && asks.contains(&What::Folders(vec![Name::default()])));
    assert!(all(&mut view).contains("reading…"));
    // Pictures come smaller from another Mac.
    view.key(&press(Key::Tab, Mods::empty()));
    view.reread();
    answer(&mut view, &status());
    click(&mut view, "gift-card.png");
    assert!(matches!(
        &view.take_asks()[..],
        [What::Picture {
            side: PICTURE_SIDE,
            ..
        }]
    ));
    // Where there is little room there are fewer words, and the chosen one
    // is always there.
    let many: Vec<Tab> = (0..30)
        .map(|n| tab(&format!("project-{n:02}"), None, "a-branch", Some(n)))
        .collect();
    for cols in [30, 60, 92, 200] {
        for at in [0, 12, 29] {
            let mut view = View::new(many.clone(), at);
            view.fit(cols, 40);
            let line = view.lines(Instant::now())[1].clone();
            assert!(
                line.contains(&format!("project-{at:02}")),
                "{cols} {at}: {line}"
            );
            assert!(at == 29 || line.contains('›'), "{cols} {at}: {line}");
        }
    }
}

#[test]
fn a_click_in_the_row_is_on_the_project_it_is_on() {
    let tabs: Vec<Tab> = (0..4)
        .map(|n| tab(&format!("project-{n}"), None, "", None))
        .collect();
    let mut view = View::new(tabs, 0);
    view.fit(120, 40);
    for n in 1..4 {
        assert_eq!(click(&mut view, &format!("project-{n}")), Action::Go(n));
    }
}

#[test]
fn a_file_too_long_is_shown_when_it_is_asked_for_again() {
    let mut view = storefront(168, 52);
    click(&mut view, "M totals.ts");
    let [what] = &view.take_asks()[..] else {
        panic!()
    };
    let long = Answer::Diff(Diff {
        long: Some(9_000_000),
        ..Diff::default()
    });
    view.take(what, ready(what, long).unwrap(), Instant::now());
    let said = all(&mut view);
    assert!(
        said.contains("Very long") && said.contains("show it anyway"),
        "{said}"
    );
    assert_eq!(key(&mut view, Key::Enter), Action::None);
    let [What::Diff { anyway: true, .. }] = &view.take_asks()[..] else {
        panic!()
    };
    // By a click as well.
    let mut view = storefront(168, 52);
    click(&mut view, "M totals.ts");
    let what = view.take_asks().remove(0);
    let long = Diff {
        long: Some(9_000_000),
        ..Diff::default()
    };
    view.take(
        &what,
        ready(&what, Answer::Diff(long)).unwrap(),
        Instant::now(),
    );
    click(&mut view, "show it anyway");
    assert!(matches!(
        &view.take_asks()[..],
        [What::Diff { anyway: true, .. }]
    ));
}

#[test]
fn what_is_wrong_is_said_plainly() {
    let fail = |why: Trouble, remote: bool| {
        let mut view = View::new(vec![tab("x", remote.then_some("mini"), "", None)], 0);
        view.fit(168, 52);
        let what = view.take_asks().remove(0);
        view.fail(&what, why, Instant::now());
        view
    };
    // With no git, and in no repository, there are the files: they are gone
    // to of themselves.
    let mut view = fail(Trouble::Why(Why::NoGit), false);
    assert_eq!(view.take_asks(), [What::Folders(vec![Name::default()])]);
    assert!(all(&mut view).contains("no git on this Mac: files only"));
    key(&mut view, Key::Tab);
    let said = all(&mut view);
    assert!(
        said.contains("There is no git on this Mac") && said.contains("xcode-select --install"),
        "{said}"
    );
    let mut view = fail(Trouble::Why(Why::NotRepository(vec![])), false);
    assert!(all(&mut view).contains("x  not a git repository"));
    assert_eq!(view.mode, Mode::Files);
    let mut view = fail(Trouble::Why(Why::Distrusted), false);
    key(&mut view, Key::Tab);
    assert!(all(&mut view).contains("git does not trust this folder"));
    // An older helper, and no connection: nothing can be looked at.
    let mut view = fail(Trouble::OldAgent, true);
    let said = all(&mut view);
    assert!(
        said.contains("The helper on mini is older") && said.contains("update it in machines ⌘M"),
        "{said}"
    );
    assert!(view.take_asks().is_empty());
    assert_eq!(view.key(&press(Key::M, Mods::SUPER)), Action::Machines);
    let mut view = fail(Trouble::Lost("no answer".to_owned()), true);
    let said = all(&mut view);
    assert!(
        said.contains("No connection to mini") && said.contains("⌘R tries again"),
        "{said}"
    );
    assert_eq!(view.key(&press(Key::R, Mods::SUPER)), Action::Reread);
    // Several in the folder: they are chosen from.
    let inside = vec!["api".to_owned(), "web".to_owned()];
    let mut view = fail(Trouble::Why(Why::NotRepository(inside)), false);
    let said = all(&mut view);
    assert!(
        said.contains("Repositories in it 2") && said.contains("choose one of those in it"),
        "{said}"
    );
    assert_eq!(click(&mut view, "▸ web"), Action::Into("web".to_owned()));
    assert_eq!(key(&mut view, Key::Enter), Action::Into("api".to_owned()));
    for _ in 0..3 {
        key(&mut view, Key::ArrowDown);
    }
    assert_eq!(key(&mut view, Key::Enter), Action::Into("web".to_owned()));
    key(&mut view, Key::ArrowLeft);
    key(&mut view, Key::ArrowUp);
    assert_eq!(key(&mut view, Key::Enter), Action::Into("api".to_owned()));
    // Every reason has something said of it, in any room.
    for why in [
        Why::NoGit,
        Why::OldGit("2.20".into()),
        Why::NotRepository(vec![]),
        Why::Distrusted,
        Why::Elsewhere,
        Why::Missing,
        Why::TooSlow,
        Why::TooMuch,
        Why::Failed("bad \x1b object".into()),
        Why::Unknown,
    ] {
        let mut view = fail(Trouble::Why(why.clone()), false);
        view.enter(Mode::Changes);
        for (cols, rows) in [(168, 52), (30, 10), (4, 2)] {
            view.fit(cols, rows);
            let said = all(&mut view);
            assert!(
                !said.contains('\x1b') && (cols < 30 || !said.trim().is_empty()),
                "{why:?}"
            );
        }
    }
}

#[test]
fn a_lost_connection_leaves_what_was_read_and_says_from_when() {
    let mut view = storefront(168, 52);
    view.tabs[0].machine = Some("mini".to_owned());
    let page = view.shown.clone();
    view.read = Some(
        Instant::now()
            .checked_sub(Duration::from_secs(320))
            .unwrap(),
    );
    view.reread();
    for what in view.take_asks() {
        view.fail(&what, Trouble::Lost("no answer".to_owned()), Instant::now());
    }
    let said = all(&mut view);
    assert!(
        said.contains("no connection to mini: as it was 5 min ago"),
        "{said}"
    );
    assert!(said.contains("Staged 2") && !view.waiting());
    assert_eq!(view.shown, page);
    // And so do the folders that were looked at.
    key(&mut view, Key::Tab);
    answer(&mut view, &status());
    assert!(all(&mut view).contains("▾ cart"));
    view.reread();
    for what in view.take_asks() {
        view.fail(&what, Trouble::Lost("no answer".to_owned()), Instant::now());
    }
    let said = all(&mut view);
    assert!(
        said.contains("▾ cart") && said.contains("no connection to mini"),
        "{said}"
    );
    key(&mut view, Key::Tab);
    // It is back: nothing is said of it.
    view.reread();
    answer(&mut view, &status());
    assert!(!all(&mut view).contains("no connection"));
}

#[test]
fn read_again_one_is_where_one_was() {
    let mut view = storefront(168, 30);
    click(&mut view, "M totals.ts");
    answer(&mut view, &status());
    all(&mut view);
    view.key(&press(Key::Enter, Mods::SUPER));
    all(&mut view);
    view.scroll_page(9);
    view.reread();
    // Until it has come, what there was is shown.
    assert!(all(&mut view).contains("Staged 2") && all(&mut view).contains("reading…"));
    answer(&mut view, &status());
    all(&mut view);
    assert_eq!(
        (view.top, chosen(&view).as_str()),
        (9, "src/cart/totals.ts")
    );
    // Staged meanwhile, it is the same file in another group.
    view.reread();
    let mut staged = status();
    staged.files[2].side = Side::Staged;
    answer(&mut view, &staged);
    assert_eq!(
        view.chosen,
        Some(Of::Change((Side::Staged, Name::new("src/cart/totals.ts"))))
    );
    // Committed, there is another; and with nothing left, none.
    view.reread();
    staged.files.remove(2);
    answer(&mut view, &staged);
    assert_eq!(chosen(&view), "src/cart/discounts.ts");
    view.reread();
    let clean = Status {
        files: Vec::new(),
        last: Some((
            "3e1f0a2".into(),
            "Wait for the keyboard to go".into(),
            1_000_000 - 1_500,
        )),
        ..status()
    };
    answer(&mut view, &clean);
    let said = all(&mut view);
    for words in [
        "Nothing to commit",
        "every file is as it was last committed",
        "Wait for the keyboard to go",
        "3e1f0a2 · 25 min ago · not pushed",
    ] {
        assert!(said.contains(words), "{words:?} is not in:\n{said}");
    }
    assert!(view.shown.is_none() && view.brief().unwrap().files == 0);
}

#[test]
fn a_page_read_again_with_the_list_is_shown_whichever_comes_first() {
    let new = |text: &str| {
        let diff = Diff {
            text: format!("@@ -1 +1 @@\n-a\n+{text}\n"),
            ..Diff::default()
        };
        move |what: &What| ready(what, Answer::Diff(diff.clone())).unwrap()
    };
    for list_first in [true, false] {
        let mut view = storefront(168, 52);
        view.reread();
        let asks = view.take_asks();
        let [What::Status, page] = &asks[..] else {
            panic!("{asks:?}")
        };
        let now = Instant::now();
        if list_first {
            view.take(&What::Status, Got::Status(status()), now);
            assert!(view.take(page, new("anew")(page), now));
        } else {
            assert!(view.take(page, new("anew")(page), now));
            view.take(&What::Status, Got::Status(status()), now);
        }
        assert!(all(&mut view).contains("+ anew"), "{list_first}");
        // It is asked for once.
        assert_eq!(view.take_asks(), [What::Counts]);
        assert!(!view.waiting());
    }
    // The list says it is there under another name now: then what was asked
    // is no answer, and it is asked again.
    let mut view = storefront(168, 52);
    key(&mut view, Key::ArrowDown);
    answer(&mut view, &status());
    view.reread();
    let was = view.take_asks().remove(1);
    let mut renamed = status();
    renamed.files[1].was = Some(Name::new("src/other/round.ts"));
    let now = Instant::now();
    view.take(&What::Status, Got::Status(renamed.clone()), now);
    assert!(!view.take(&was, new("old")(&was), now));
    let asks = view.take_asks();
    assert!(
        matches!(&asks[1], What::Diff { was: Some(was), .. } if *was == Name::new("src/other/round.ts")),
        "{asks:?}"
    );
    assert!(view.take(&asks[1], new("anew")(&asks[1]), now));
    assert!(all(&mut view).contains("+ anew"));
}

#[test]
fn a_wait_is_said_to_be_one_only_when_it_is() {
    let mut view = storefront(168, 52);
    click(&mut view, "M totals.ts");
    let since = view.wanted.as_ref().unwrap().since;
    // For a moment, the page there was.
    let said = view.lines(since + Duration::from_millis(50)).join("\n");
    assert!(
        said.contains("M  src/cart/discounts.ts") && !said.contains("reading…"),
        "{said}"
    );
    assert_eq!(view.next(since), Some(since + SAY_WAITING));
    let said = view.lines(since + SAY_WAITING).join("\n");
    assert!(
        said.contains("M  src/cart/totals.ts") && said.contains("reading…"),
        "{said}"
    );
    // Nothing waited for: the next thing to say is how long ago it was.
    answer(&mut view, &status());
    let read = view.read.unwrap();
    assert_eq!(view.next(read), Some(read + Duration::from_secs(60)));
    assert_eq!(
        view.next(read + Duration::from_secs(61)),
        Some(read + Duration::from_secs(120))
    );
}

#[test]
fn a_list_too_long_to_be_seen_whole_says_so_and_scrolls() {
    let mut long = status();
    long.files
        .extend((0..60).map(|n| change(Side::Unstaged, 'M', &format!("lib{n}/{n}.ts"))));
    let mut view = View::new(vec![tab("x", None, "", None)], 0);
    view.fit(168, 40);
    answer(&mut view, &long);
    let said = all(&mut view);
    assert!(said.contains("more — type to filter"), "{said}");
    // The last can be gone to, and is seen.
    for _ in 0..80 {
        key(&mut view, Key::ArrowDown);
    }
    assert!(chosen(&view).ends_with("gift-card.png") && all(&mut view).contains("U gift-card.png"));
    assert!(!all(&mut view).contains("more — type"));
    // The wheel scrolls what the pointer is over.
    let (top, page) = (view.list_top, view.top);
    view.hover(Some((10, 12)));
    assert!(view.scroll(-5));
    assert_eq!((view.list_top, view.top), (top - 5, page));
    view.hover(Some((120, 12)));
    key(&mut view, Key::Home);
    answer(&mut view, &long);
    assert!(!view.scroll(-5));
    assert_eq!(view.list_top, top - 5);
}

#[test]
fn the_bar_takes_the_page_with_it() {
    let mut view = storefront(168, 24);
    view.key(&press(Key::Enter, Mods::SUPER));
    all(&mut view);
    let (across, down) = view.places.page.clone();
    let bar = across.end - 1;
    view.press(bar, down.start, Instant::now());
    view.drag(bar, down.end + 9);
    assert_eq!(view.top, view.furthest());
    view.drag(0, 0);
    assert_eq!(view.top, 0);
    view.release();
    assert!(!view.drag(bar, down.end));
}

#[test]
fn what_is_not_a_change_of_lines_is_said_in_words() {
    let say = |of: wire::Change, answer: Option<Answer>| {
        let only = Status {
            files: vec![of],
            ..status()
        };
        let mut view = View::new(vec![tab("x", None, "", None)], 0);
        view.fit(168, 52);
        view.take(&What::Status, Got::Status(only), Instant::now());
        for what in view.take_asks() {
            if let (Some(answer), false) = (&answer, matches!(what, What::Counts | What::Status)) {
                view.take(&what, ready(&what, answer.clone()).unwrap(), Instant::now());
            }
        }
        all(&mut view)
    };
    let file = |path: &str| change(Side::Unstaged, 'M', path);
    let mode = wire::Change {
        modes: (0o100_644, 0o100_755),
        ..file("run.sh")
    };
    let said = say(mode, Some(Answer::Diff(Diff::default())));
    assert!(
        said.contains("mode 644 → 755") && said.contains("nothing in it changed but its mode"),
        "{said}"
    );
    let binary = Diff {
        binary: true,
        sizes: (Some(2_048), Some(4_096)),
        ..Diff::default()
    };
    let said = say(file("blob"), Some(Answer::Diff(binary)));
    assert!(said.contains("Not text") && said.contains(" → "), "{said}");
    let sub = wire::Change {
        sub: Some(("aaaaaaa".into(), "bbbbbbb".into())),
        ..file("lib/other")
    };
    assert!(say(sub, None).contains("submodule"));
    let folder = wire::Change {
        folder: true,
        ..change(Side::New, 'U', "tree")
    };
    let said = say(folder, None);
    assert!(
        said.contains("tree/") && said.contains("a folder of new files"),
        "{said}"
    );
    let filtered = wire::Change {
        filter: Some("crypt".into()),
        ..file("secret")
    };
    assert!(
        say(filtered, Some(Answer::Diff(Diff::default()))).contains("without its filter (crypt)")
    );
    let link = wire::Change {
        modes: (0, porcelain::LINK),
        ..change(Side::New, 'U', "hosts")
    };
    let to = File {
        link: Some("/etc/hosts".into()),
        ..File::default()
    };
    let said = say(link, Some(Answer::File(to)));
    assert!(
        said.contains("A link") && said.contains("to /etc/hosts"),
        "{said}"
    );
    // What was a file and is a link says so, and nothing of its mode.
    let became = wire::Change {
        letter: 'T',
        modes: (0o100_644, porcelain::LINK),
        ..file("hosts")
    };
    let said = say(became, Some(Answer::Diff(Diff::default())));
    assert!(
        said.contains("a file became a link") && !said.contains("mode "),
        "{said}"
    );
    // One in conflict says which side did what, and is there to be seen
    // where git has no more to say.
    let clash = |clash, answer| {
        let one = wire::Change {
            clash: Some(clash),
            ..change(Side::Conflict, '!', "conf.txt")
        };
        say(one, Some(Answer::Diff(answer)))
    };
    let there = Diff {
        file: Some(File {
            text: "kept\nlines\n".into(),
            size: 11,
            ..File::default()
        }),
        ..Diff::default()
    };
    let said = clash(wire::Clash::DeletedHere, there);
    assert!(
        said.contains("in conflict: deleted on this side, changed on the other")
            && said.contains("kept")
            && said.contains("2 lines")
            && !said.contains("an empty file"),
        "{said}"
    );
    let gone = Diff {
        gone: true,
        ..Diff::default()
    };
    let said = clash(wire::Clash::BothDeleted, gone);
    assert!(
        said.contains("both sides deleted it") && said.contains("there is no such file now"),
        "{said}"
    );
    let folder = Diff {
        folder: true,
        ..Diff::default()
    };
    let said = clash(wire::Clash::DeletedThere, folder);
    assert!(
        said.contains("there is a folder in its place now"),
        "{said}"
    );
    // One that git-lfs keeps has its sizes, and not its lines.
    let kept = |modes, kept, sizes| {
        let one = wire::Change {
            lfs: true,
            modes,
            ..file("table.csv")
        };
        let diff = Diff {
            lfs: Some(kept),
            sizes,
            ..Diff::default()
        };
        say(one, Some(Answer::Diff(diff)))
    };
    let (same, run) = ((0o100_644, 0o100_644), (0o100_644, 0o100_755));
    let sizes = (Some(3), Some(60_000));
    let said = kept(same, wire::Kept::Changed, sizes);
    assert!(
        said.contains("Kept with git-lfs") && said.contains("3 B → 58.6 KB"),
        "{said}"
    );
    // (In the list, that it is one of its files, in the place of a count.)
    assert_eq!(said.matches("git-lfs").count(), 2);
    let said = kept(run, wire::Kept::Same, (Some(3), Some(3)));
    assert!(
        said.contains("nothing in it changed but its mode"),
        "{said}"
    );
    let said = kept(same, wire::Kept::Unkept, sizes);
    assert!(said.contains("committed without it"), "{said}");
    // What would not be seen in a name is.
    let odd = change(Side::New, 'U', "invoice\u{202e}gnp.exe");
    let said = say(odd, Some(Answer::File(File::default())));
    assert!(
        said.contains("invoice‹202E›gnp.exe") && !said.contains('\u{202e}'),
        "{said}"
    );
}

#[test]
fn the_line_of_keys_has_no_word_cut_off() {
    let mut view = storefront(168, 52);
    for cols in 14..200 {
        view.fit(cols, 40);
        let said = all(&mut view);
        let line = said
            .lines()
            .rev()
            .find(|line| line.contains("esc"))
            .unwrap();
        assert!(line.contains("esc close"), "{cols}: {line}");
        // (With the time it was read beside it, or without.)
        assert!(
            line.ends_with("esc close") || line.ends_with("read just now"),
            "{cols}: {line}"
        );
    }
}

#[test]
fn how_long_ago_is_said_in_words() {
    assert_eq!(ago(0), "just now");
    assert_eq!(ago(59), "just now");
    assert_eq!(ago(60), "1 min ago");
    assert_eq!(ago(3_599), "59 min ago");
    assert_eq!(ago(7_200), "2 h ago");
    assert_eq!(ago(90_000), "a day ago");
    assert_eq!(ago(900_000), "10 days ago");
}
