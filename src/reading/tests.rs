//! What a Markdown file comes to, and that no file does any harm.

use std::{
    sync::{Arc, atomic::AtomicBool, mpsc},
    thread,
    time::{Duration, Instant},
};

use super::{
    blocks::Ink,
    colours::Colours,
    lay::{DECO, FILL},
    sheet::{Asked, SIDE, Sheet},
    *,
};
use crate::{
    session::{
        CellText, Key, KeyAction, KeyInput, Mods, UnderlineStyle,
        cell_flags::{BOLD, ITALIC, STRIKE},
    },
    theme::{self, contrast},
};

const ALL: &str = include_str!("everything.md");

fn doc(text: &str) -> Doc {
    read(text.as_bytes().to_vec(), false, &|| true).expect("a text")
}

fn laid(doc: &Doc, cols: u16, raw: bool) -> Laid {
    lay(doc, cols, raw, &AtomicBool::new(false)).expect("all of it")
}

/// The whole of a page as it is seen.
fn sheet(text: &str, cols: u16) -> Sheet {
    let doc = Arc::new(doc(text));
    let laid = Arc::new(laid(&doc, cols, false));
    let rows = laid.rows.len().min(4_000) as u16;
    Sheet::new(doc, laid, rows)
}

/// What it says, a row at a time, without the room beside it.
fn page(text: &str, cols: u16) -> Vec<String> {
    let lines = sheet(text, cols).lines();
    let side = " ".repeat(usize::from(SIDE));
    let bare = |line: String| line.strip_prefix(&side).unwrap_or(&line).to_owned();
    lines.into_iter().map(bare).collect()
}

fn key(key: Key, mods: Mods, text: Option<&str>) -> KeyInput {
    KeyInput {
        key,
        mods,
        action: KeyAction::Press,
        text: text.map(str::to_owned),
        unshifted: None,
        consumed_mods: Mods::empty(),
    }
}

fn press(sheet: &mut Sheet, one: Key) -> Option<Asked> {
    sheet.key(&key(one, Mods::empty(), None))
}

fn cmd(sheet: &mut Sheet, one: Key) -> Option<Asked> {
    sheet.key(&key(one, Mods::SUPER, None))
}

fn copied(sheet: &mut Sheet) -> String {
    match cmd(sheet, Key::C) {
        Some(Asked::Copy(text)) => text,
        other => panic!("{other:?}"),
    }
}

/// Where some words are on the page: the cell of the first letter, as the
/// pointer has it, and the row in sight.
fn at(sheet: &Sheet, words: &str) -> (u16, u16) {
    for (row, line) in sheet.lines().iter().enumerate() {
        if let Some(byte) = line.find(words) {
            return (crate::changes::canvas::width(&line[..byte]), row as u16);
        }
    }
    panic!("no {words:?} in {:#?}", sheet.lines());
}

// ---- what it comes to --------------------------------------------------------

#[test]
fn a_file_is_known_by_the_ending_of_its_name() {
    for name in ["a.md", "/w/README.MD", "b c.markdown", "~/notes.md"] {
        assert!(named_as_text(name), "{name}");
    }
    for name in ["a.mdx", "md", ".md", "a.md.png", "a.txt", "a", "", "a.md~"] {
        assert!(!named_as_text(name), "{name}");
    }
}

#[test]
fn headings_stand_out_each_by_its_kind() {
    let said = page("# One\ntext\n\n## Two\n\ntext\n### Three\n#### Four\n", 30);
    let line = "\u{2500}".repeat(30);
    assert_eq!(
        said,
        [
            "", "One", "", "", "text", "", "", "Two", &line, "", "text", "", "Three", "", "Four"
        ]
    );
    let sheet = sheet(
        "# One\n\n## Two\n\n### Three\n\n#### Four\n\ntext **strong**",
        30,
    );
    let colours = Colours::of(theme::named(None));
    let frame = sheet.frame(&colours);
    let of = |words: &str| {
        let (x, y) = at(&sheet, words);
        let row = &frame.changed[usize::from(y)].1;
        let cell = row.iter().find(|cell| cell.x == x).expect("a cell");
        (cell.fg, cell.bg, cell.flags)
    };
    let heads = ["One", "Two", "Three", "Four"].map(of);
    assert!(heads.iter().all(|(_, _, flags)| flags & BOLD != 0));
    // The first has a ground of its own; no two others are of one colour, and
    // none is that of the text.
    assert_eq!(heads[0].1, Some(colours.title));
    assert!(heads[1..].iter().all(|(_, bg, _)| bg.is_none()));
    let mut inks: Vec<_> = heads[1..].iter().map(|head| head.0).collect();
    inks.push(of("text").0);
    inks.sort();
    inks.dedup();
    assert_eq!(inks.len(), 4);
    assert_eq!(of("strong"), (colours.strong, None, BOLD));
}

#[test]
fn what_is_written_within_a_line_is_seen_as_it_is_meant() {
    let text = "a **bold** and *slanted* and ~~gone~~ and `code *x*` and [a link](b.md) and \
                [none](main.rs) &amp; \\*so\\*";
    let sheet = sheet(text, 96);
    assert_eq!(
        page(text, 96),
        ["a bold and slanted and gone and code *x* and a link and none & *so*"]
    );
    let colours = Colours::of(theme::named(None));
    let frame = sheet.frame(&colours);
    let of = |words: &str| {
        let (x, y) = at(&sheet, words);
        let row = &frame.changed[usize::from(y)].1;
        row.iter().find(|cell| cell.x == x).expect("a cell").clone()
    };
    assert_eq!(of("bold").flags, BOLD);
    assert_eq!(of("slanted").flags, ITALIC);
    assert_eq!(of("gone").flags, STRIKE);
    assert_eq!(of("code").bg, Some(colours.code));
    assert_eq!(of("a link").underline, UnderlineStyle::Single);
    assert_eq!(of("a link").fg, colours.ink(Ink::Link));
    // (One that leads nowhere is not made to look as if it did.)
    assert_eq!(of("none").underline, UnderlineStyle::None);
    assert_eq!(of("none").fg, colours.text);
    assert_eq!((of("so").flags, of("so").bg), (0, None));
}

#[test]
fn lists_go_in_by_what_they_are_in_and_their_numbers_end_in_one_cell() {
    let text = "8. eight\n9. nine that goes on over the row\n10. ten\n    - one\n      - two\n        \
                - three\n\n- [x] done\n- [ ] not\n-\n- last\n";
    assert_eq!(
        page(text, 22),
        [
            " 8. eight",
            " 9. nine that goes on",
            "    over the row",
            "10. ten",
            "    \u{25e6} one",
            "      \u{25aa} two",
            "        \u{2022} three",
            "",
            "\u{2611} done",
            "\u{2610} not",
            "\u{2022}",
            "\u{2022} last",
        ]
    );
    // Items that have paragraphs are apart, and what more is in one is as far
    // in as its first; a list may begin with a list, or with code.
    assert_eq!(
        page(
            "- one\n\n  more\n- two\n\n1. - x\n2. ```\n   y\n   ```\n",
            22
        ),
        [
            "\u{2022} one",
            "",
            "  more",
            "",
            "\u{2022} two",
            "",
            "1. \u{25e6} x",
            "",
            "2. y"
        ]
    );
}

#[test]
fn quotes_have_a_line_beside_them_as_far_as_each_goes() {
    let text = "> one\n> two\n>\n> > in it\n\n> another\n\n> [!NOTE]\n> said\n";
    let bar = "\u{258e}";
    assert_eq!(
        page(text, 30),
        [
            format!("{bar} one two"),
            bar.to_owned(),
            format!("{bar} {bar} in it"),
            String::new(),
            format!("{bar} another"),
            String::new(),
            format!("{bar} Note"),
            format!("{bar} said"),
        ]
    );
}

#[test]
fn code_is_whole_and_goes_on_in_the_next_row_with_a_sign() {
    let text =
        "```rust\nfn main() {\n\tlet x = \"a long one, longer than the row is\"; // 1\n}\n\n```\n";
    let said = page(text, 30);
    assert_eq!(
        said,
        [
            "fn main() {",
            "    let x = \"a long one,",
            "\u{21aa} longer than the row is\"; //",
            "\u{21aa} 1",
            "}",
            "",
        ]
    );
    // All that is behind it is of one colour, and what it is made of is not.
    let sheet = sheet(text, 30);
    let colours = Colours::of(theme::named(None));
    let frame = sheet.frame(&colours);
    for (_, row) in &frame.changed {
        let behind = row.iter().filter(|cell| cell.bg == Some(colours.block));
        assert_eq!(behind.count(), 32);
    }
    let ink = |words: &str| {
        let (x, y) = at(&sheet, words);
        let row = &frame.changed[usize::from(y)].1;
        row.iter().find(|cell| cell.x == x).expect("a cell").fg
    };
    assert_eq!(ink("fn main"), colours.ink(Ink::Word));
    assert_eq!(ink("\"a long"), colours.ink(Ink::Quoted));
    assert_eq!(ink("//"), colours.ink(Ink::Comment));
    // And it is copied as it is written, tab, breaks and all.
    let mut sheet = sheet;
    cmd(&mut sheet, Key::A);
    let whole = "fn main() {\n\tlet x = \"a long one, longer than the row is\"; // 1\n}\n";
    assert_eq!(copied(&mut sheet), whole);
}

#[test]
fn what_is_not_markdown_is_shown_as_it_is_written() {
    let text = "---\ntitle: x\n---\n\n<b onclick=\"y()\">Bold</b> <br> x\n\n<div>\n  <p>one\n</div>\n\n\
                $x^2$ and :::note and [[a]] and ==b==\n\n<script>alert(1)</script>\n";
    assert_eq!(
        page(text, 60),
        [
            "---",
            "title: x",
            "---",
            "",
            "<b onclick=\"y()\">Bold</b> <br> x",
            "",
            "<div>",
            "  <p>one",
            "</div>",
            "",
            "$x^2$ and :::note and [[a]] and ==b==",
            "",
            "<script>alert(1)</script>",
        ]
    );
    // What is not at the top is no word of a file about itself.
    let rule = "─".repeat(12);
    let said = page("a\n\n---\nb: c\n\n---\n", 12);
    assert_eq!(said[2..], [&rule, "", "b: c", "", &rule]);
    assert_eq!(page("---\n\na\n", 12), [&rule, "", "a"]);
}

#[test]
fn a_picture_is_a_line_that_says_so_and_none_is_loaded() {
    let text = "Before ![The home screen](shots/home.png) after\n\n![](a%20b.png)\n\n\
                ![logo](https://example.org/a.png)\n\n[![badge](https://example.org/b.svg)](c.md)\n";
    assert_eq!(
        page(text, 60),
        [
            "Before",
            "\u{25a3} The home screen  shots/home.png",
            "after",
            "",
            "\u{25a3} a%20b.png",
            "",
            "\u{25a3} logo  a picture on the web, not loaded",
            "",
            "\u{25a3} badge  a picture on the web, not loaded",
        ]
    );
    // One that can be looked at here goes there; one in a link, to where that
    // goes, if it cannot.
    let mut sheet = sheet(text, 60);
    let follow = |sheet: &mut Sheet, words: &str| {
        let (col, row) = at(sheet, words);
        sheet.press(col, row, Instant::now());
        match sheet.release(col, row) {
            Asked::Follow(link) => sheet.doc().link(link).map(str::to_owned),
            _ => None,
        }
    };
    let to = |words| follow(&mut sheet, words);
    assert_eq!(
        ["home screen", "shots", "a%20b", "badge", "Before"].map(to),
        [
            Some("shots/home.png".to_owned()),
            Some("shots/home.png".to_owned()),
            Some("a%20b.png".to_owned()),
            Some("c.md".to_owned()),
            None
        ]
    );
}

#[test]
fn a_table_is_set_in_columns_whose_cells_go_on_over_rows() {
    let text = "| Key | Costs | What it does |\n|:--|--:|:-:|\n| `R` | 1 | the text |\n\
                | Esc | 1,200 | closes it, and all that was open over it with it |\n";
    let side = "\u{2502}";
    assert_eq!(
        page(text, 40),
        [
            format!("Key {side} Costs {side}        What it does"),
            format!(
                "{}\u{253c}{}\u{253c}{}",
                "─".repeat(4),
                "─".repeat(7),
                "─".repeat(27)
            ),
            format!("R   {side}     1 {side}          the text"),
            format!(
                "{}{side}{}{side}{}",
                "┈".repeat(4),
                "┈".repeat(7),
                "┈".repeat(27)
            ),
            format!("Esc {side} 1,200 {side}  closes it, and all that"),
            format!("    {side}       {side}  was open over it with it"),
        ]
    );
    // With room for all of it, no lines between its rows.
    assert_eq!(page(text, 96).len(), 4);
    // Too narrow for its columns, it is a list by their heads: and where a row
    // has nothing in a column, that is left out.
    let many = "|a|b|c|d|e|\n|-|-|-|-|-|\n|1|2||4|five that goes on|\n|x|\n";
    assert_eq!(
        page(many, 20),
        [
            "a  1",
            "b  2",
            "d  4",
            "e  five that goes on",
            &"┈".repeat(20),
            "a  x"
        ]
    );
    // One with nothing under its heads still says those.
    assert_eq!(page("|a|b|\n|-|-|\n", 20), ["a │ b"]);
    let heads = page(&("|abc".repeat(9) + "\n" + &"|-".repeat(9)), 20);
    assert_eq!(heads[..9], ["abc"; 9]);
}

/// Everything there is, in every width there is: nothing is left out, and
/// nothing goes over the edge.
#[test]
fn nothing_is_cut_off_in_any_width() {
    let wide = "工作区の一覧 ".repeat(9) + &"x".repeat(150) + " 👩\u{200d}💻 e\u{301} \t end";
    let mut texts = vec![ALL.to_owned(), wide.clone()];
    texts.push(format!("|a|{wide}|\n|-|-|\n|{wide}|b|\n|c|{wide}|\n"));
    texts.push(format!("> - 1. {wide}\n>\n>   ```\n>   {wide}\n>   ```\n"));
    // (A long word after a short one, where the next row begins further in.)
    let long = "x".repeat(150);
    texts.push(format!("```\na {long}\n    b {long}\n```\n"));
    for text in &texts {
        let doc = doc(text);
        for raw in [false, true] {
            for cols in (12..=40).chain([64, 95, 96, 130]) {
                let laid = laid(&doc, cols, raw);
                let said = laid.text(&doc);
                let mut seen = vec![false; said.len()];
                for row in &laid.rows {
                    for piece in laid.pieces(row) {
                        if piece.face & FILL != 0 {
                            assert!(u32::from(piece.x) + piece.to <= u32::from(cols));
                            continue;
                        }
                        let (from, to) = (piece.from as usize, piece.to as usize);
                        seen[from..to].fill(true);
                        let bare = said[from..to].trim_end_matches([' ', '\t']);
                        let end = piece.x + crate::changes::canvas::width(bare);
                        let seen = !bare.is_empty();
                        assert!(!seen || end <= cols, "{cols}: {bare:?} at {}", piece.x);
                    }
                }
                let lost: String = said
                    .char_indices()
                    .filter(|(at, c)| !seen[*at] && !matches!(c, '\n' | '\r'))
                    .map(|(_, c)| c)
                    .collect();
                // (An item's bullet is not said where it has a box to tick.)
                let lost = lost.trim_matches('\u{2022}');
                assert!(lost.is_empty(), "{cols} {raw}: {lost:?}");
            }
        }
    }
}

#[test]
fn no_two_things_are_in_one_cell() {
    let doc = doc(ALL);
    for cols in 12..=96 {
        let laid = laid(&doc, cols, false);
        for (n, row) in laid.rows.iter().enumerate() {
            let mut x = 0;
            for piece in laid.pieces(row) {
                assert!(piece.x >= x, "{cols}: row {n}");
                let text = || &doc.said[piece.from as usize..piece.to as usize];
                x = match piece.face & FILL != 0 {
                    true => piece.x + piece.to as u16,
                    false => piece.x + crate::changes::canvas::width(text().trim_end()),
                };
            }
        }
    }
}

// ---- where a link leads --------------------------------------------------------

#[test]
fn a_link_leads_to_the_web_to_what_can_be_shown_or_nowhere() {
    let web = |to: &str| Leads::Web(to.to_owned());
    let file = |to: &str| Leads::File(to.to_owned());
    for (to, expected) in [
        (
            "https://example.org/a?b#c",
            web("https://example.org/a?b#c"),
        ),
        ("mailto:a@example.org", web("mailto:a@example.org")),
        ("notes.md", file("notes.md")),
        ("../a/notes.md#what-it-costs", file("../a/notes.md")),
        ("/tmp/two%20words.PNG", file("/tmp/two words.PNG")),
        ("~/film.mp4", file("~/film.mp4")),
        ("#What-it-Costs", Leads::Here("what-it-costs".to_owned())),
        // Nothing is run, and nothing opened that is not shown here.
        ("main.rs", Leads::Nowhere),
        ("run.command", Leads::Nowhere),
        ("file:///tmp/a.png", Leads::Nowhere),
        ("javascript:alert(1)//a.png", Leads::Nowhere),
        ("vscode://a/b.md", Leads::Nowhere),
        ("picture:/a.png", Leads::Nowhere),
        ("//example.org/a.png", Leads::Nowhere),
        ("https://user@example.org/", Leads::Nowhere),
        ("a%00.png", Leads::Nowhere),
        ("a%0a.md", Leads::Nowhere),
        ("a%ff.md", Leads::Nowhere),
        ("~root/notes.md", Leads::Nowhere),
        ("%7eroot/notes.md", Leads::Nowhere),
        ("", Leads::Nowhere),
        ("#", Leads::Nowhere),
    ] {
        assert_eq!(leads(to), expected, "{to:?}");
    }
    assert_eq!(leads(&("a".repeat(5_000) + ".md")), Leads::Nowhere);
}

#[test]
fn an_address_written_out_is_a_link_but_not_in_code() {
    let text =
        "See https://example.org/a_b_c?d=1. Or (www.example.org), `https://example.org/x`.\n";
    let doc = doc(text);
    let links: Vec<&str> = (1..9).map_while(|n| doc.link(n)).collect();
    assert_eq!(
        links,
        ["https://example.org/a_b_c?d=1", "https://www.example.org"]
    );
    let mut sheet = sheet(text, 90);
    for (words, on) in [
        ("a_b_c", true),
        ("www.", true),
        ("/x", false),
        ("See", false),
    ] {
        let (col, row) = at(&sheet, words);
        sheet.hover(Some((col, row)));
        assert_eq!(sheet.pointed().is_some(), on, "{words}");
    }
}

#[test]
fn a_heading_is_found_by_the_name_links_have_for_it() {
    let doc = doc("# What it costs, `now`?\n\n## Again\n\n## Again\n\n### 注文 one\n");
    let place = |name: &str| doc.head(name);
    assert_eq!(place("what-it-costs-now"), Some(0));
    assert!(place("again") < place("again-1") && place("again").is_some());
    assert!(place("注文-one").is_some());
    assert_eq!(place("again-2"), None);
}

// ---- going through it -------------------------------------------------------------

fn numbered(lines: usize) -> String {
    (1..=lines).map(|n| format!("line {n}\n\n")).collect()
}

fn top(sheet: &Sheet) -> String {
    sheet.lines()[0].trim().to_owned()
}

#[test]
fn it_is_gone_through_by_the_keys() {
    let mut sheet = sheet(&numbered(100), 40);
    sheet.fit(20);
    assert_eq!((top(&sheet).as_str(), sheet.part()), ("line 1", Some(0)));
    let mut go = |one: Key, mods: Mods| {
        assert_eq!(sheet.key(&key(one, mods, None)), Some(Asked::Nothing));
        (top(&sheet), sheet.part())
    };
    let plain = Mods::empty();
    assert_eq!(go(Key::ArrowUp, plain).0, "line 1");
    go(Key::ArrowDown, plain);
    assert_eq!(go(Key::ArrowDown, plain).0, "line 2");
    assert_eq!(go(Key::ArrowUp, plain).0, "");
    go(Key::Home, plain);
    // (A page less two rows, to go on from.)
    assert_eq!(go(Key::Space, plain).0, "line 10");
    assert_eq!(go(Key::PageDown, plain).0, "line 19");
    assert_eq!(go(Key::PageUp, plain).0, "line 10");
    assert_eq!(go(Key::Space, Mods::SHIFT).0, "line 1");
    assert_eq!(go(Key::End, plain).1, Some(100));
    assert_eq!(go(Key::ArrowDown, plain).1, Some(100));
    assert_eq!(go(Key::ArrowUp, Mods::SUPER).1, Some(0));
    assert_eq!(go(Key::ArrowDown, Mods::SUPER).1, Some(100));
    // What is no key of its is left for others.
    for other in [Key::ArrowLeft, Key::ArrowRight, Key::Enter, Key::Escape] {
        assert_eq!(press(&mut sheet, other), None);
    }
    assert_eq!(press(&mut sheet, Key::R), Some(Asked::Turn));
    assert_eq!(press(&mut sheet, Key::Backspace), Some(Asked::Back));
    // All of it in sight, there is nowhere to go.
    sheet.fit(400);
    assert_eq!((sheet.part(), sheet.bar()), (None, None));
    assert!(!sheet.scroll(5));
}

#[test]
fn one_stays_where_one_was_when_it_is_laid_out_anew() {
    let words = "some words that take up a row or two of a page that is not wide ";
    let text: String = (0..200)
        .map(|n| format!("## {n}\n\n{n}: {}\n\n", words.repeat(3)))
        .collect();
    let one = Arc::new(doc(&text));
    let of = |doc: &Arc<Doc>, cols, raw| Arc::new(laid(doc, cols, raw));
    let mut sheet = Sheet::new(one.clone(), of(&one, 96, false), 30);
    let place = text.find("120: some").expect("it") as u32;
    sheet.go(place);
    assert!(top(&sheet).starts_with("120: some"));
    // However many widths it goes through, it does not creep.
    for cols in (20..96).chain([96, 40, 96]) {
        sheet.put(one.clone(), of(&one, cols, false));
        assert!(top(&sheet).starts_with("120: some"), "{cols}");
    }
    // As it is written, and back.
    sheet.put(one.clone(), of(&one, 96, true));
    assert!(sheet.is_raw() && top(&sheet).starts_with("120: some"));
    sheet.put(one.clone(), of(&one, 96, false));
    assert!(top(&sheet).starts_with("120: some"));
    // The file is another: with more before it, after it, or less before.
    for (was, now) in [
        ("## 3\n", "## 3\n\nMore here.\n\nAnd here.\n"),
        ("## 199\n", "## 199\n\nMore there.\n"),
        ("## 3\n", ""),
    ] {
        let other = Arc::new(doc(&text.replacen(was, now, 1)));
        sheet.put(other.clone(), of(&other, 96, false));
        assert!(
            top(&sheet).starts_with("120: some"),
            "{was:?}: {}",
            top(&sheet)
        );
        sheet.put(one.clone(), of(&one, 96, false));
        assert!(top(&sheet).starts_with("120: some"));
    }
    // Whichever row it is: the ends of a title, an empty one, and any of those
    // that a row of a table takes.
    let words = "words ".repeat(20);
    let rows = format!(
        "# One\n\n## Two\n\n|a|b|\n|-|-|\n|{words}|c|\n\n{}",
        numbered(60)
    );
    let two = Arc::new(doc(&rows));
    sheet.put(two.clone(), of(&two, 40, false));
    let more = Arc::new(doc(&(rows.clone() + "more\n")));
    for row in 0..30 {
        sheet.scroll(-1_000);
        sheet.scroll(row);
        let was = sheet.lines();
        sheet.put(more.clone(), of(&more, 40, false));
        assert_eq!(sheet.lines()[..20], was[..20], "{row}");
        sheet.put(two.clone(), of(&two, 40, false));
        assert_eq!(sheet.lines(), was, "{row}");
    }
    // Gone: as near as there is.
    let short = Arc::new(doc("only this\n"));
    sheet.put(short.clone(), of(&short, 96, false));
    assert_eq!(top(&sheet), "only this");
}

#[test]
fn places_go_by_what_is_about_them() {
    let was = "one\ntwo\nthree\nfour\n";
    for (now, at, to) in [
        (was, 8, 8),
        ("zero\none\ntwo\nthree\nfour\n", 8, 13),
        ("one\ntwo\nthree\nfour\nfive\n", 8, 8),
        ("one\nthree\nfour\n", 8, 4),
        ("", 8, 0),
        ("one\ntwo\n3\nfour\n", 10, 9),
    ] {
        assert_eq!(moved(was, now, at), to, "{now:?}");
    }
    assert_eq!(
        [0, 1, 2, 3, 5, 99].map(|n| line_at(was, n)),
        [0, 0, 4, 8, 19, 19]
    );
    assert_eq!([0, 3, 4, 8, 99].map(|at| line_of(was, at)), [1, 1, 2, 3, 5]);
}

// ---- selecting, and links ------------------------------------------------------------

#[test]
fn text_is_selected_and_copied_as_it_reads() {
    let text = "One line that is long enough to go on over two rows.\n\n- an item\n  - in it\n\n\
                | a | b |\n|---|---|\n| 1 | 22 |\n\n> quoted\n";
    let mut sheet = sheet(text, 30);
    let now = Instant::now();
    // With nothing selected, the file as it is written.
    assert_eq!(copied(&mut sheet), text);
    let drag = |sheet: &mut Sheet, from: &str, to: &str| {
        let ((a, b), (c, d)) = (at(sheet, from), at(sheet, to));
        sheet.press(a, b, now);
        assert!(sheet.drag(c, i32::from(d)));
        assert_eq!(sheet.release(c, d), Asked::Nothing);
        copied(sheet)
    };
    // A line that goes on over rows is one line, either way it is dragged.
    assert_eq!(
        drag(&mut sheet, "line", "two"),
        "line that is long enough to go on over t"
    );
    assert_eq!(
        drag(&mut sheet, "two", "line"),
        "line that is long enough to go on over t"
    );
    // Two paragraphs, an item and the one in it, with what is between.
    assert_eq!(
        drag(&mut sheet, "rows.", "it"),
        "rows.\n\n\u{2022} an i",
        "(the first \"it\" is in \"item\")"
    );
    assert_eq!(
        drag(&mut sheet, "an item", "in it"),
        "an item\n  \u{25e6} i"
    );
    // A table as it stands, without its lines.
    assert_eq!(drag(&mut sheet, "a \u{2502}", "22"), "a   b\n1   2");
    cmd(&mut sheet, Key::A);
    assert_eq!(
        copied(&mut sheet),
        "One line that is long enough to go on over two rows.\n\n\u{2022} an item\n  \u{25e6} in it\n\n\
         a   b\n1   22\n\nquoted"
    );
    // A press lets it go; and a word is taken by two.
    let (col, row) = at(&sheet, "enough");
    let later = now + Duration::from_secs(9);
    sheet.press(col + 2, row, later);
    assert!(!sheet.has_picked());
    sheet.release(col + 2, row);
    sheet.press(col + 2, row, later + Duration::from_millis(200));
    assert_eq!(copied(&mut sheet), "enough");
    // (Two that are not one after the other are two.)
    sheet.press(col, row, later + Duration::from_secs(5));
    sheet.release(col, row);
    sheet.press(col, row, later + Duration::from_secs(6));
    assert!(!sheet.has_picked());
}

#[test]
fn dragging_past_an_edge_scrolls() {
    let mut sheet = sheet(&numbered(60), 40);
    sheet.fit(10);
    sheet.press(2, 0, Instant::now());
    for _ in 0..4 {
        assert!(sheet.drag(3, 10));
    }
    assert_eq!(top(&sheet), "line 3");
    assert_eq!(copied(&mut sheet).matches('\n').count(), 13);
    for _ in 0..9 {
        sheet.drag(3, -1);
    }
    assert_eq!(top(&sheet), "line 1");
}

#[test]
fn a_link_is_followed_by_a_click_and_by_nothing_else() {
    let mut sheet = sheet("See [the notes, which are long](notes.md), and more.\n", 20);
    let (col, row) = at(&sheet, "notes");
    let now = Instant::now();
    assert!(sheet.hover(Some((col, row))) && !sheet.hover(Some((col + 1, row))));
    assert_eq!(sheet.pointed(), Some("notes.md"));
    sheet.press(col, row, now);
    assert_eq!(sheet.release(col, row), Asked::Follow(1));
    // Not by one that was dragged from it, nor let go elsewhere, nor on the
    // room after it; and on its next row it is the same one.
    sheet.press(col, row, now);
    sheet.drag(col + 3, i32::from(row));
    assert_eq!(sheet.release(col + 3, row), Asked::Nothing);
    let (other, next) = at(&sheet, "are long");
    sheet.press(col, row, now);
    assert_eq!(sheet.release(other, next), Asked::Nothing);
    let later = now + Duration::from_secs(3);
    sheet.press(other, next, later);
    assert_eq!(sheet.release(other, next), Asked::Follow(1));
    assert!(sheet.hover(Some((0, row))) || sheet.pointed().is_none());
    assert_eq!(sheet.pointed(), None);
}

// ---- finding ----------------------------------------------------------------------------

#[test]
fn what_is_found_is_gone_to_one_after_another() {
    let text = format!(
        "{}Some Words that go on over a row, words.\n\n{}",
        numbered(40),
        numbered(40)
    );
    let mut sheet = sheet(&text, 24);
    sheet.fit(20);
    assert!(sheet.find_bar().is_none());
    assert_eq!(cmd(&mut sheet, Key::F), Some(Asked::Nothing));
    let type_in = |sheet: &mut Sheet, words: &str| {
        for c in words.chars() {
            // (R is a letter here, and so is a space.)
            let one = match c {
                'r' => Key::R,
                ' ' => Key::Space,
                _ => Key::Unidentified,
            };
            let typed = c.to_string();
            let asked = sheet.key(&key(one, Mods::empty(), Some(&typed)));
            assert_eq!(asked, Some(Asked::Nothing));
        }
    };
    let status = |sheet: &Sheet| {
        let (_, status) = sheet.find_bar().expect("a bar");
        (status.total.map(|(many, _)| many), status.current)
    };
    type_in(&mut sheet, "words");
    assert_eq!(status(&sheet), (Some(2), Some(1)));
    let shown = |sheet: &Sheet| sheet.lines().iter().any(|line| line.contains("Some Words"));
    assert!(shown(&sheet));
    press(&mut sheet, Key::Enter);
    assert_eq!(status(&sheet), (Some(2), Some(2)));
    press(&mut sheet, Key::Enter);
    assert_eq!(status(&sheet).1, Some(1));
    sheet.key(&key(Key::Enter, Mods::SHIFT, None));
    assert_eq!(status(&sheet).1, Some(2));
    // What goes on over the end of a row is one thing, and is lit on both.
    cmd(&mut sheet, Key::Backspace);
    type_in(&mut sheet, "go on over a");
    assert_eq!(status(&sheet), (Some(1), Some(1)));
    let frame = sheet.frame(&Colours::of(theme::named(None)));
    let lit = |row: &&(u16, Vec<crate::session::Cell>)| {
        let bg = Some(crate::search::CURRENT_BG);
        row.1.iter().any(|cell| cell.bg == bg)
    };
    assert_eq!(frame.changed.iter().filter(lit).count(), 2);
    // It stays with another width; and Escape closes the bar alone.
    let doc = sheet.doc().clone();
    sheet.scroll(1_000);
    let other = Arc::new(laid(&doc, 60, false));
    sheet.put(doc, other);
    assert_eq!(status(&sheet).0, Some(1));
    // (And nobody is taken from where they are by that.)
    assert_eq!(sheet.part(), Some(100));
    type_in(&mut sheet, "zz");
    assert_eq!(status(&sheet), (Some(0), None));
    assert_eq!(press(&mut sheet, Key::Escape), Some(Asked::Nothing));
    assert!(sheet.find_bar().is_none());
    assert_eq!(press(&mut sheet, Key::Escape), None);
}

// ---- files that are anything ---------------------------------------------------------------

#[test]
fn what_is_no_text_or_too_long_is_said_to_be() {
    let read = |bytes: &[u8]| super::read(bytes.to_vec(), false, &|| true).map(|_| ());
    assert_eq!(read(b"\x89PNG\r\n\x1a\n\0\0"), Err(Refusal::NotText));
    let late = [&b"a".repeat(100_000)[..], &[0]].concat();
    assert_eq!(read(&late), Err(Refusal::NotText));
    let most = MAX_BYTES as usize;
    assert_eq!(read(&b"a\n".repeat(most / 2)), Ok(()));
    let long = b"a".repeat(most + 1);
    assert_eq!(read(&long), Err(Refusal::TextTooLarge(MAX_BYTES + 1)));
    // One nobody wants any more is given up.
    let gone = super::read(b"# a".to_vec(), false, &|| false);
    assert_eq!(gone.map(|_| ()), Err(Refusal::Lost));
    let stop = AtomicBool::new(true);
    for raw in [false, true] {
        assert_eq!(lay(&doc("a\n"), 40, raw, &stop), None);
    }
}

#[test]
fn text_that_is_not_all_utf_8_is_shown_as_well_as_it_can_be() {
    let broken = super::read(b"caf\xe9 and \xff\xfe more".to_vec(), false, &|| true).unwrap();
    assert!(broken.lossy);
    assert_eq!(broken.source, "caf\u{fffd} and \u{fffd}\u{fffd} more");
    // (A mark that says it is UTF-8 is none of it.)
    let marked = doc("\u{feff}# One\n");
    assert_eq!((marked.source.as_str(), marked.lossy), ("# One\n", false));
    assert!(marked.head("one").is_some());
    // The beginning of a file may end within a letter: that is not broken.
    let cut = super::read("caf\u{e9}".as_bytes()[..4].to_vec(), true, &|| true).unwrap();
    assert_eq!((cut.source.as_str(), cut.lossy), ("caf", false));
    let cut = super::read(b"a\xff b\xc3".to_vec(), true, &|| true).unwrap();
    assert!(cut.lossy);
    assert!(sheet("", 40).lines()[0].contains("there is nothing in it"));
}

#[test]
fn what_controls_a_terminal_is_shown_and_never_acted_on() {
    let text = "a\x1b[31mred\x1b]52;c;aGk=\x07 b\u{202e}c\r\u{9b}2J \u{7f}\n\n`\x1b[2J`\n\n\
                ```\n\x1b]0;title\x07\n```\n\n|\x1b[1m|\n|-|\n\n<b\x08>\n";
    for raw in [false, true] {
        let doc = Arc::new(doc(text));
        let page = Arc::new(laid(&doc, 60, raw));
        let rows = page.rows.len() as u16;
        let sheet = Sheet::new(doc, page, rows);
        let frame = sheet.frame(&Colours::of(theme::named(None)));
        for cell in frame.changed.iter().flat_map(|(_, row)| row) {
            let bad = |c: char| c.is_control() || crate::changes::shown_as_code(c);
            match &cell.text {
                CellText::None => {}
                CellText::Char(c) => assert!(!bad(*c), "{c:?}"),
                CellText::Cluster(text) => assert!(!text.contains(bad), "{text:?}"),
            }
        }
        let said = sheet.lines().join("\n");
        for shown in [
            "\u{241b}[31mred",
            "\u{241b}]52;c;aGk=\u{2407}",
            "\u{2039}202E\u{203a}",
        ] {
            assert!(said.contains(shown), "{raw}: {said}");
        }
    }
}

/// Two megabytes of whatever is hardest to read and to lay out. That none of
/// them takes for ever is not told by a clock, but by there being an end to
/// this at all.
#[test]
fn no_file_is_too_much_for_it() {
    const MOST: usize = MAX_BYTES as usize;
    let fill = |of: &str| of.repeat(MOST / of.len());
    let files: Vec<(&str, String)> = vec![
        ("one line", fill("word ")),
        ("one word", fill("x")),
        ("one word of two cells each", fill("工")),
        ("accents on nothing", fill("\u{301}")),
        ("spaces", fill(" ")),
        (
            "tabs in code",
            format!("```\n{}\n```", &fill("\t")[..MOST / 2]),
        ),
        ("empty lines", fill("\n")),
        ("a paragraph a line", fill("a\n\n")),
        (
            "quotes, one in another, and a line",
            ">".repeat(10_000) + " a\n" + &"b\n".repeat(900_000),
        ),
        (
            "lists, one in another, and a line",
            "- ".repeat(10_000) + "a\n" + &"b\n".repeat(900_000),
        ),
        ("numbers, one in another", "1. ".repeat(10_000) + "a"),
        (
            "lists, one in another, a line each",
            (0..1_400).map(|n| " ".repeat(2 * n) + "- a\n").collect(),
        ),
        (
            "bold in bold",
            "*a **a ".repeat(140_000) + &"b** b*".repeat(140_000),
        ),
        ("brackets", fill("[")),
        ("links that do not end", fill("[a](")),
        ("pictures that do not end", fill("![a](")),
        ("links", fill("[a](b.md) ")),
        ("addresses", fill("https://a.b/c ")),
        ("addresses in one word", fill("http://a.b/www.a.b")),
        ("a long address, many times", {
            format!("[a]: {}\n\n", "b".repeat(900_000)) + &"[a] ".repeat(250_000)
        }),
        ("a heading many times", fill("# a\n")),
        ("tags that do not end", fill("<a b=\"")),
        ("notes", fill("[^a]: x\n")),
        ("cells", fill("|a")[..MOST - 4].to_owned() + "\n|-|"),
        (
            "a table a cell wide",
            "|a|\n|-|\n".to_owned() + &"|b|\n".repeat(400_000),
        ),
        (
            "a table of very many columns",
            "|a".repeat(100_000) + "\n" + &"|-".repeat(100_000) + "\n" + &"|b\n".repeat(400_000),
        ),
        (
            "columns with long heads",
            format!("|{}", "h".repeat(30_000)).repeat(20)
                + "\n"
                + &"|-".repeat(20)
                + "\n"
                + &("|a".repeat(20) + "\n").repeat(30_000),
        ),
        (
            "a cell of a megabyte",
            format!("|a|b|\n|-|-|\n|{}|c|\n", "x ".repeat(500_000)),
        ),
    ];
    let (tell, done) = mpsc::channel();
    let count = files.len();
    // (Three at a time: whoever builds this has as many cores.)
    let files = Arc::new(std::sync::Mutex::new(files));
    for _ in 0..3 {
        let (files, tell) = (files.clone(), tell.clone());
        thread::spawn(move || {
            loop {
                let Some((name, text)) = files.lock().unwrap().pop() else {
                    return;
                };
                let one = Arc::new(doc(&text));
                let mut said = (name, 0, one.weight());
                for (cols, raw) in [(96, false), (20, false), (96, true)] {
                    let page = Arc::new(laid(&one, cols, raw));
                    said.2 = said.2.max(one.weight() + page.weight());
                    said.1 = said.1.max(page.rows.len());
                    let mut sheet = Sheet::new(one.clone(), page, 50);
                    for go in [Key::Space, Key::End, Key::PageUp, Key::Home] {
                        press(&mut sheet, go);
                        sheet.lines();
                    }
                }
                tell.send(said).unwrap();
            }
        });
    }
    drop(tell);
    for _ in 0..count {
        // (Long, for a machine with too much to do.)
        let one = done.recv_timeout(Duration::from_secs(1_200));
        let (name, rows, weight) = one.expect("one that does not come to an end");
        println!("{name}: {rows} rows, {} MB", weight >> 20);
        // What is made of it is some tens of times as long, at the most.
        assert!(weight < 400 << 20, "{name}: {weight} bytes");
    }
}

/// Files put together of whatever means something in one, in no order: none of
/// them ends whoever lays it out, goes through it, selects or finds in it.
#[test]
fn whatever_is_in_a_file_nothing_comes_to_grief_over_it() {
    const PARTS: [&str; 64] = [
        "a",
        "word ",
        " ",
        "  ",
        "    ",
        "\n",
        "\n",
        "\n\n",
        "\r\n",
        "\t",
        "# ",
        "## ",
        "> ",
        "- ",
        "* ",
        "1. ",
        "12) ",
        "- [x] ",
        "[ ]",
        "|",
        "|-|-|\n",
        "|a|b|\n",
        ":-:",
        "---\n",
        "===\n",
        "```",
        "```rust\n",
        "~~~",
        "`",
        "``",
        "*",
        "**",
        "_",
        "~~",
        "[",
        "](",
        "](b.md)",
        ")",
        "![",
        "!",
        "<",
        "<b>",
        "</b>",
        "<!-- ",
        "-->",
        "&amp;",
        "&#0;",
        "\\",
        "[^1]",
        "[^1]: ",
        "[a]: b\n",
        "https://a.b/c",
        "www.a.b",
        "工",
        "一覧",
        "e\u{301}",
        "\u{301}",
        "👩\u{200d}💻",
        "\u{202e}",
        "\u{1b}[31m",
        "\u{7f}",
        "\u{feff}",
        "> [!NOTE]\n",
        "\u{a0}",
    ];
    // (The same ones each time: xorshift, from a number of its own.)
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut any = move |most: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 16) as usize % most
    };
    let now = Instant::now();
    let colours = Colours::of(theme::named(None));
    let mut before: Option<Sheet> = None;
    for n in 0..1_500 {
        let long = 1 + any(60);
        let text: String = (0..long).map(|_| PARTS[any(PARTS.len())]).collect();
        let one = Arc::new(doc(&text));
        let page = Arc::new(laid(&one, 1 + any(60) as u16, any(4) == 0));
        let rows = 1 + any(12) as u16;
        // (In the place of the one before it, as one that has changed is.)
        let mut sheet = match before.take().filter(|_| n % 3 > 0) {
            Some(mut sheet) => {
                sheet.put(one.clone(), page);
                sheet.fit(rows);
                sheet
            }
            None => Sheet::new(one.clone(), page, rows),
        };
        for _ in 0..12 {
            let (col, row) = (any(70) as u16, any(14) as u16);
            match any(9) {
                0 => drop(sheet.hover(Some((col, row)))),
                1 => sheet.press(col, row, now),
                2 => drop(sheet.drag(col, i32::from(row) - 2)),
                3 => drop(sheet.release(col, row)),
                4 => drop(cmd(&mut sheet, [Key::F, Key::A, Key::C][any(3)])),
                5 => drop(sheet.key(&key(Key::Unidentified, Mods::empty(), Some("a")))),
                6 => drop(sheet.go(any(text.len() + 9) as u32)),
                _ => {
                    let keys = [Key::Space, Key::End, Key::ArrowUp, Key::Enter, Key::Home];
                    press(&mut sheet, keys[any(keys.len())]);
                }
            }
            let frame = sheet.frame(&colours);
            assert_eq!(frame.changed.len(), usize::from(rows), "{text:?}");
        }
        before = Some(sheet);
    }
}

#[test]
fn a_file_nested_deeper_than_anybody_writes_is_shown_as_it_is_written() {
    let deep = doc(&(">".repeat(400) + " a\n"));
    assert!(deep.plain && laid(&deep, 40, false).raw);
    for text in [
        ">".repeat(200) + " a",
        "* ".repeat(200),
        "-".repeat(2_000),
        "+ a\n".repeat(900),
    ] {
        assert!(!doc(&text).plain, "{:?}", &text[..20]);
    }
    // Deep by many lines, each further in than the one before.
    let steps =
        |deep: usize, by: &str| -> String { (0..deep).map(|n| by.repeat(n) + "- a\n").collect() };
    assert!(!doc(&steps(200, "  ")).plain && doc(&steps(300, "  ")).plain);
    assert!(doc(&steps(150, "\t")).plain);
    let many = |line: usize| " ".repeat(400 * line) + &"- ".repeat(200) + "a\n";
    let all: String = (0..45).map(many).collect();
    let began = Instant::now();
    assert!(doc(&(all + &"x\n".repeat(400_000))).plain);
    assert!(began.elapsed() < Duration::from_secs(5));
    // Begun after the name of a note, or by a mark with nothing after it.
    let after = "x\n".repeat(200_000);
    let began = Instant::now();
    for begins in [
        "[^a]: ".to_owned() + &"- ".repeat(15_000),
        "[^a]:".to_owned() + &">".repeat(100_000),
        "- [^a]: ".repeat(15_000),
        "  ".repeat(300) + "-",
    ] {
        assert!(
            doc(&format!("{begins}\n{after}")).plain,
            "{:?}",
            &begins[..12]
        );
    }
    assert!(began.elapsed() < Duration::from_secs(5));
    assert!(!doc(&("[^a]: a note, and [b]: ".repeat(400) + "\n")).plain);
    // (Far in, and nothing of the kind there: it is laid out.)
    assert!(!doc(&("a\n".to_owned() + &" ".repeat(900) + "words\n")).plain);
    // One that is only very deep has room to be read all the same.
    let deep = doc(&("> ".repeat(100) + "some words that are read"));
    let page = laid(&deep, 40, false);
    let last = page.rows.last().unwrap();
    assert!(page.pieces(last)[0].x <= 20);
}

#[test]
fn tables_that_would_be_filled_up_without_end_are_shown_as_they_are_written() {
    let table = |across: usize, rows: usize, end: &str| {
        let row = |cell: &str| format!("|{}{end}", format!("{cell}|").repeat(across));
        row("a") + &row("-") + &format!("|b{end}").repeat(rows)
    };
    // Some seventy thousand letters, and two million cells and more.
    for end in ["\n", "\r\n", "\r"] {
        assert!(doc(&table(900, 2_500, end)).plain, "{end:?}");
    }
    let quoted: String = (table(900, 2_500, "\n").lines())
        .map(|line| format!("> {line}\n"))
        .collect();
    assert!(doc(&quoted).plain);
    // Many small ones, and a long one that is written out, are what they are.
    assert!(!doc(&(table(12, 30, "\n") + "\n").repeat(300)).plain);
    let whole = format!("|{}\n", "a|".repeat(8));
    let long = format!("{whole}|{}\n{}", "-|".repeat(8), whole.repeat(20_000));
    let long = doc(&long);
    assert!(!long.plain && matches!(long.blocks[0].kind, super::blocks::Kind::Table(_)));
    // A row of dashes counts for its own table alone.
    let after = table(900, 2, "\n") + "\n" + &"words\n".repeat(5_000);
    assert!(!doc(&after).plain);
}

// ---- its colours ----------------------------------------------------------------------------

#[test]
fn what_is_to_be_read_can_be_in_every_theme_there_is() {
    let mut paper = theme::named(None).clone();
    paper.name = "Paper".into();
    (paper.background, paper.foreground) = ([0xfb, 0xfa, 0xf6], [0x2b, 0x2a, 0x27]);
    assert!(paper.is_light());
    let mut light = theme::named(None).clone();
    light.name = "Bright".into();
    (light.background, light.foreground) = ([0xff; 3], [0; 3]);
    light.selection = Some([0xcc, 0xdd, 0xff]);
    let all = theme::all().iter().chain([&paper, &light]);
    let mut many = 0;
    for theme in all {
        let colours = Colours::of(theme);
        assert_eq!(colours.page, theme.background);
        // (One whose own text is hardly plainer than that gives no more.)
        let most = contrast(theme.foreground, colours.code).min(4.5);
        for ink in [
            Ink::Text,
            Ink::Head1,
            Ink::Head2,
            Ink::Head3,
            Ink::Head4,
            Ink::Code,
            Ink::Link,
            Ink::Html,
            Ink::Marker,
            Ink::Done,
            Ink::Comment,
            Ink::Quoted,
            Ink::Number,
            Ink::Word,
            Ink::Caution,
        ] {
            let fg = colours.ink(ink);
            for bg in [colours.page, colours.block, colours.code] {
                let plain = contrast(fg, bg);
                assert!(plain >= most - 0.01, "{} {ink:?}: {plain}", theme.name);
            }
        }
        assert!(
            contrast(colours.strong, colours.title) >= most.min(3.0),
            "{}",
            theme.name
        );
        assert!(
            contrast(colours.ink(Ink::Faint), colours.page) >= 1.9,
            "{}",
            theme.name
        );
        many += 1;
    }
    assert!(many > 20);
}

#[test]
fn signs_are_no_part_of_the_text() {
    let doc = doc("## a\n\n|a|b|\n|-|-|\n|1|2|\n");
    let page = laid(&doc, 40, false);
    let signs = page.pieces.iter().filter(|piece| piece.face & DECO != 0);
    assert!(signs.count() > 4);
}
