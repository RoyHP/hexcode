use base64::prelude::BASE64_URL_SAFE;
use serde_json::json;

use super::{html, *};

fn packed_up(text: &[u8]) -> String {
    BASE64_URL_SAFE.encode(text)
}

fn text_part(kind: &str, text: &[u8]) -> Value {
    let head = json!([{ "name": "Content-Type", "value": kind }]);
    let plain_kind = kind.split(';').next().unwrap();
    json!({ "mimeType": plain_kind, "headers": head, "body": { "data": packed_up(text) } })
}

fn message(payload: Value) -> Value {
    let mut payload = payload;
    let head = json!([
        { "name": "From", "value": "Dana Whitfield <dana@example.com>" },
        { "name": "TO", "value": "priya@example.com, \"Ortega, Sam\" <sam@example.com>" },
        { "name": "Subject", "value": "Order 10482" },
    ]);
    let own = payload["headers"].as_array().cloned().unwrap_or_default();
    let all: Vec<Value> = head
        .as_array()
        .unwrap()
        .iter()
        .cloned()
        .chain(own)
        .collect();
    payload["headers"] = json!(all);
    json!({ "id": "m1", "internalDate": "1798060972000", "labelIds": ["INBOX"],
            "snippet": "Hi &amp; bye", "payload": payload })
}

fn read(payload: Value) -> Letter {
    Letter::read(&message(payload)).unwrap()
}

fn split(text: &str) -> (String, String) {
    part(text, false)
}

#[test]
fn a_plain_mail_is_read_with_who_wrote_it_to_whom_and_when() {
    let letter = read(text_part(
        "text/plain; charset=utf-8",
        "Hi,\r\nit is 48.21 €.\r\n".as_bytes(),
    ));
    assert_eq!(letter.from.name, "Dana Whitfield");
    assert_eq!(letter.from.address, "dana@example.com");
    let to: Vec<_> = letter.to.iter().map(Person::shown).collect();
    assert_eq!(to, ["priya@example.com", "Ortega, Sam"]);
    assert_eq!(letter.subject, "Order 10482");
    assert_eq!(when::to_millis(letter.at.unwrap()), 1_798_060_972_000);
    assert_eq!(letter.text, "Hi,\nit is 48.21 €.");
    assert!(letter.has("INBOX") && !letter.by_list);
}

#[test]
fn of_several_forms_the_plain_one_is_read_unless_there_is_nothing_in_it() {
    let both = |plain: &[u8]| {
        json!({ "mimeType": "multipart/mixed", "parts": [
            { "mimeType": "multipart/alternative", "parts": [
                text_part("text/plain", plain),
                { "mimeType": "multipart/related", "parts": [
                    text_part("text/html", b"<p>as a page</p>"),
                    { "mimeType": "image/png", "filename": "logo.png", "body": { "attachmentId": "a" } },
                ]},
            ]},
            { "mimeType": "application/pdf", "filename": "=?utf-8?B?UmVjaG51bmcgw6QucGRm?=",
              "partId": "1", "body": { "attachmentId": "long", "size": 9 } },
            { "mimeType": "message/rfc822", "parts": [text_part("text/plain", b"another mail")] },
        ]})
    };
    let letter = read(both(b"as text"));
    assert_eq!(letter.text, "as text");
    let attached: Vec<_> = letter
        .attached
        .iter()
        .map(|a| (a.id.as_str(), a.name.as_str(), a.bytes))
        .collect();
    assert_eq!(
        attached,
        [
            ("m1/", "logo.png", 0),
            ("m1/1", "Rechnung ä.pdf", 9),
            ("m1/", "message/rfc822", 0)
        ]
    );
    assert_eq!(read(both(b" \r\n ")).text, "as a page");
}

#[test]
fn a_text_is_read_in_the_charset_it_is_in() {
    let shown = |kind: &str, bytes: &[u8]| read(text_part(kind, bytes)).text;
    assert_eq!(
        shown("text/plain; charset=ISO-8859-1", b"Caf\xe9 \x96 na\xefve"),
        "Café – naïve"
    );
    assert_eq!(
        shown("text/plain; charset=\"windows-1252\"", b"\x80 5 \x93x\x94"),
        "€ 5 “x”"
    );
    assert_eq!(shown("text/plain; charset=iso-8859-15", b"\xa4 5"), "€ 5");
    assert_eq!(
        shown(
            "text/plain; charset=windows-1251",
            b"\xcf\xf0\xe8\xe2\xe5\xf2"
        ),
        "Привет"
    );
    assert_eq!(
        shown("text/plain; charset=iso-8859-2", b"\xb3\xf3d\xbc"),
        "łódź"
    );
    assert_eq!(
        shown("text/plain; charset=windows-1250", b"\x9club"),
        "ślub"
    );
    // Gmail has turned it into UTF-8 and left the old name on it.
    assert_eq!(
        shown("text/plain; charset=ISO-8859-1", "Café".as_bytes()),
        "Café"
    );
    assert_eq!(
        shown("text/plain; charset=utf-8", b"bad \xff byte"),
        "bad \u{fffd} byte"
    );
    assert_eq!(shown("text/plain", b"Caf\xe9"), "Café");
    assert_eq!(
        shown("text/plain; charset=utf-16le", b"h\x00\xe9\x00\x00\xd8"),
        "hé\u{fffd}"
    );
}

#[test]
fn base64_is_read_in_any_of_its_forms_and_damaged() {
    for text in ["fj8_fn4", "fj8_fn4=", "fj8/fn4=", "fj8/\r\nfn4="] {
        assert_eq!(unpacked(text), b"~??~~", "{text}");
    }
    assert_eq!(unpacked("!!!"), b"");
    assert_eq!(unpacked("é"), b"");
}

#[test]
fn names_that_are_packed_in_a_header_are_unpacked() {
    assert_eq!(
        words("=?utf-8?Q?Caf=C3=A9_au_lait?= today"),
        "Café au lait today"
    );
    assert_eq!(words("=?ISO-8859-1?B?Q2Fm6Q==?="), "Café");
    // The space between two is none; a character may be parted between them.
    assert_eq!(words("=?utf-8?Q?a=C3?= \r\n =?UTF-8?Q?=A9b?="), "aéb");
    assert_eq!(words("=?utf-8*en?Q?a?= b =?utf-8?Q?c?="), "a b c");
    for not_one in [
        "=?",
        "=?x?y?z",
        "=?utf-8?X?abc?=",
        "=?utf-8?Q?a b?=",
        "2 =? 3",
        "=???=",
    ] {
        assert_eq!(words(not_one), not_one);
    }
}

#[test]
fn people_are_found_in_a_header_however_they_are_written() {
    let all = |text: &str| -> Vec<(String, String)> {
        people(text)
            .into_iter()
            .map(|p| (p.name, p.address))
            .collect()
    };
    let one = |name: &str, address: &str| vec![(name.to_owned(), address.to_owned())];
    assert_eq!(
        all("dana@example.com (Dana)"),
        one("Dana", "dana@example.com")
    );
    assert_eq!(all("<dana@example.com>"), one("", "dana@example.com"));
    assert_eq!(
        all("\"dana@example.com\" <dana@example.com>"),
        one("", "dana@example.com")
    );
    assert_eq!(
        all("\"A \\\"B\\\" C\" <a@example.com>"),
        one("A \"B\" C", "a@example.com")
    );
    // A name may have in it, once it is unpacked, what would part it.
    assert_eq!(
        all("=?utf-8?Q?Ortega=2C_Sam_=3Cx=40y=3E?= <sam@example.com>"),
        one("Ortega, Sam <x@y>", "sam@example.com")
    );
    assert_eq!(all("Team: a@example.com, b@example.com;").len(), 2);
    assert_eq!(all("undisclosed-recipients:;"), []);
    assert_eq!(all(&"a@example.com,".repeat(5000)).len(), PEOPLE_MOST);
}

#[test]
fn what_is_quoted_and_the_signature_are_put_apart() {
    let mail = "Two more today.\n\nDana\n\nOn Tue, Dec 22, 2026 at 10:02 AM Sam Ortega <sam@example.com>\nwrote:\n> Saw this too.\n>\n> > Hi\n";
    let (text, quoted) = split(mail);
    assert_eq!(text, "Two more today.\n\nDana");
    assert!(quoted.starts_with("On Tue") && quoted.contains("> Saw this too."));

    let (text, quoted) = split("Yes.\n\n-- \nDana Whitfield\nAcme\n");
    assert_eq!(
        (text.as_str(), quoted.as_str()),
        ("Yes.", "--\nDana Whitfield\nAcme")
    );

    let (text, _) = split("Yes.\n\nSent from my iPhone\n\n> On Tue Sam wrote\n");
    assert_eq!(text, "Yes.");

    let outlook =
        "Please see below.\n\nFrom: Sam Ortega\nSent: Tuesday\nTo: Dana\nSubject: Totals\n\nHi";
    assert_eq!(split(outlook).0, "Please see below.");
    let german = "Danke!\n\n-----Ursprüngliche Nachricht-----\nVon: Sam\n";
    assert_eq!(split(german).0, "Danke!");

    // Below what it answers.
    let (text, quoted) = split("On 22 Dec 2026, Sam wrote:\n> When?\n\nOn Friday.\n");
    assert_eq!(text, "On Friday.");
    assert!(quoted.contains("> When?"));
}

#[test]
fn quotes_that_an_answer_needs_stay_in_it() {
    let between = "> When?\nOn Friday.\n\n> Where?\nHere.";
    assert_eq!(split(between), (between.to_owned(), String::new()));
    let (text, _) = split("On 22 Dec 2026, Sam wrote:\n> When?\nFriday.\n> Where?\nHere.");
    assert!(text.contains("> When?") && text.contains("Here."));
    // It is an ordinary line, and not all that ends in a colon is somebody's.
    assert_eq!(
        split("On the other hand:\nno.").0,
        "On the other hand:\nno."
    );
    // Nothing else was sent.
    assert_eq!(split("> only this").0, "> only this");
}

#[test]
fn what_is_forwarded_is_what_was_sent() {
    let mail =
        "FYI\n\nFrom: Sam Ortega\nSent: Tuesday\nTo: Dana\nSubject: Totals\n\nThe totals differ.";
    let (text, quoted) = part(mail, is_forward("FW: Totals"));
    assert!(text.contains("The totals differ.") && quoted.is_empty());
    let gmail = "FYI\n\n---------- Forwarded message ---------\nFrom: Sam <sam@example.com>\nDate: Tue\nSubject: Totals\nTo: Dana\n\nThe totals differ.";
    assert!(
        part(gmail, is_forward("Fwd: Totals"))
            .0
            .contains("The totals differ.")
    );
}

#[test]
fn lines_a_program_broke_are_whole_again() {
    let flowed = "This is one \nline.\nAnother.\n> quoted \n> too\n-- \nDana";
    assert_eq!(
        unflowed(flowed, false),
        "This is one line.\nAnother.\n> quoted too\n-- \nDana\n"
    );
    assert_eq!(unflowed("Zusammen \nbau", true), "Zusammenbau\n");
}

#[test]
fn a_subject_is_known_without_what_answers_put_before_it() {
    assert_eq!(bare_subject("Re: AW: Fwd: Order 10482"), "Order 10482");
    assert_eq!(bare_subject("RE[2]: x"), "x");
    assert_eq!(bare_subject("Bug: total is off"), "Bug: total is off");
}

#[test]
fn a_page_is_read_as_text_with_its_lines_and_lists() {
    let page = "<!DOCTYPE html><html><head><title>no</title><style>p{color:red}</style></head>
        <body><h1>Totals</h1><p>One &amp; two,\n   three&nbsp;four.<br>Next</p>
        <ul><li>first<li>second</ul><table><tr><td>a</td><td>b</td></tr><tr><td>c</table>
        <script>if (1 < 2) { alert('</p>') }</script><pre>x  = 1\n  y</pre>end</body></html>";
    assert_eq!(
        html::text(page),
        "Totals\n\nOne & two, three\u{a0}four.\nNext\n\n- first\n- second\na b\nc\n\nx  = 1\n  y\n\nend"
    );
}

#[test]
fn what_a_page_hides_is_left_out_with_a_word_for_it() {
    for hidden in [
        "<div style=\"display:none\">X</div>",
        "<div style='DISPLAY : None !important; display: block'>X</div>",
        "<div style='/*x*/display:none'>X</div>",
        "<div style='d\\69splay:none'>X</div>",
        "<span hidden>X</span>",
        "<div style=\"display:none\"><p>X<p>X<b>X</div>",
        "<div style=\"font-size:0px\">X</div>",
        "<div style='font:0/0 a'>X</div>",
        "<div style='font-size:0'>X<b style='font-size:2em'>X</b></div>",
        "<div style=\"font-size:1px;color:#fff\">X</div>",
        "<div style=\"max-height:0;overflow:hidden\">X</div>",
        "<div style='height:0px;overflow-y:hidden'>X</div>",
        "<div style=\"opacity:0\">X</div>",
        "<div style=\"visi&#98;ility:hidden\">X</div>",
        "<div style='position:absolute;left:-9999px'>X</div>",
        "<div style='text-indent:-100em;margin-left:-6000px'>X</div>",
        "<div style='transform:translateX(-4000px)'>X</div>",
        "<div style='transform:scale(0)'>X</div>",
        "<div style='position:absolute;clip:rect(1px,1px,1px,1px)'>X</div>",
        // In the colour of what it is on, however that is written.
        "<div style='color:#fff'>X</div>",
        "<div style='color:rgb(255, 254, 253)'>X</div>",
        "<font color='FFFFFE'>X</font>",
        "<div style='color:transparent'>X</div>",
        "<div style='color:rgba(0,0,0,0.01)'>X</div>",
        "<table bgcolor=#003366><tr><td><span style='color:#003367'>X</span></table>",
        "<div style='background:#111 none'><p>X</div>",
        // By the page's own style sheet.
        "<style>.x{display:none}</style><div class='a x'>X</div>",
        "<style>@media screen { td#n , p { color : white } }</style><p>X</p>",
        "<style><!-- .o .i{font-size:0} --></style><div class=o><b><i class=I>X</i></b></div>",
    ] {
        let shown = html::text(&format!("a{hidden} b"));
        let shown: Vec<&str> = shown.split_whitespace().collect();
        assert_eq!(shown.join(" "), "a [hidden text left out] b", "{hidden}");
    }
    // One word for all that is hidden in one place, and none where there is nothing.
    let page = "<i hidden>X</i> <b hidden>X</b>a<i hidden>&nbsp;&zwnj;&nbsp;</i>b";
    assert_eq!(html::text(page), "[hidden text left out] ab");
    // What is no text of the page has none either.
    for dropped in [
        "<!-- X --><!--[if mso]>X<![endif]-->",
        "<style>X</style><script>X</script><template>X</template>",
        "<title>X</title><svg><text>X</text></svg>",
        "<img src=\"https://example.com/X.png\">",
    ] {
        assert_eq!(html::text(&format!("a{dropped} b")), "a b", "{dropped}");
    }
}

#[test]
fn what_only_looks_as_if_it_were_hidden_is_read() {
    for shown in [
        "<p style='font-size:1em'>X</p>",
        "<p style='opacity:1'>X</p>",
        "<p style='display:none'><p>X",
        "<div style='display:none;display:block'>X</div>",
        // How shops have no gaps between two pictures, and buttons outside of Outlook.
        "<div style='font-size:0'><span style='font-size:14px'>X</span></div>",
        "<a style='mso-hide:all'>X</a>",
        "<div style='max-height:0'>X</div>",
        "<div style='visibility:hidden'><b style='visibility:visible'>X</b></div>",
        // Light on dark, and on what nobody knows the colour of.
        "<table bgcolor='#003366'><tr><td style='color:#fff'>X</table>",
        "<div style='background:#000'><div style='color:white'>X</div></div>",
        "<div style='background:url(a.png)'><b style='color:#fff'>X</b></div>",
        "<div style='background:linear-gradient(red, blue);color:#fff'>X</div>",
        "<style>a>b+i{background:navy}</style><b style='color:#fff'>X</b>",
        "<style>.x{background:navy}.x b{color:#fff}</style><div class=x><b>X</b></div>",
        "<style>@media (max-width:600px){p{display:none}} a:hover{display:none}</style><p>X</p>",
        "<style>.y .x{display:none}</style><p class=x>X</p>",
        "<noscript>X</noscript>",
        "<textarea>X</textarea>",
    ] {
        assert_eq!(html::text(shown), "X", "{shown}");
    }
}

#[test]
fn a_link_in_a_link_and_a_comment_that_ends_at_once_hide_nothing() {
    let evil = "https://bank.example.com (https://evil.example.net)";
    for page in [
        "<a href='https://evil.example.net'>https://bank.example.com<div><a href='https://bank.example.com'></a></div></a>",
        "<a href='https://evil.example.net'>https://bank.example.com<a name=x></a></a>",
        "<a href='https://evil.example.net'><div>https://bank.example.com</div>",
    ] {
        assert_eq!(html::text(page), evil, "{page}");
    }
    for page in [
        "a <!-->b<!-- c --> d",
        "a <!--->b<!-- c --> d",
        "a <!-- c --!>b<!-- c --> d",
        "a <!-- c -- > --->b<!----> d",
    ] {
        assert_eq!(html::text(page), "a b d", "{page}");
    }
    assert_eq!(html::text("a<!-- b"), "a");
}

#[test]
fn signs_are_read_with_and_without_their_end() {
    let page =
        "a &lt;b&gt &nbsp;&nbspc &#65 &#x42; &amp;amp; &notin &colon;&NewLine;d & &x; &copy2026";
    assert_eq!(
        html::text(page),
        "a <b> \u{a0}\u{a0}c A B &amp; \u{ac}in : d & &x; \u{a9}2026"
    );
}

#[test]
fn a_link_that_says_something_else_shows_where_it_leads() {
    let shown = |to: &str, text: &str| html::text(&format!("<a href=\"{to}\">{text}</a>, then"));
    assert_eq!(
        shown("https://evil.example.com/a", "https://bank.example.com"),
        "https://bank.example.com (https://evil.example.com/a), then"
    );
    assert_eq!(
        shown("https://example.com/a?b=1&amp;c=2", "here"),
        "here (https://example.com/a?b=1&c=2), then"
    );
    assert_eq!(
        shown("https://www.example.com/", "example.com"),
        "example.com, then"
    );
    assert_eq!(
        shown("mailto:dana@example.com", "dana@example.com"),
        "dana@example.com, then"
    );
    assert_eq!(shown("javascript:alert(1)", "press"), "press, then");
    assert_eq!(
        shown("ht\ntps://example.com/x", "press"),
        "press (https://example.com/x), then"
    );
    let long = shown(&format!("https://example.com/{}", "x".repeat(5000)), "here");
    assert!(long.len() < 400 && long.contains('\u{2026}'));
}

#[test]
fn what_a_page_quotes_and_its_signature_are_put_apart_as_in_plain_mail() {
    let page = "<div dir=\"ltr\">Two more today.<br clear=\"all\"><div><div class=\"gmail_signature\">Dana</div></div></div>
        <br><div class=\"gmail_quote\"><div class=\"gmail_attr\">On Tue, Dec 22, 2026 Sam Ortega &lt;<a href=\"mailto:sam@example.com\">sam@example.com</a>&gt; wrote:<br></div>
        <blockquote class=\"gmail_quote\">Saw this too.<br><blockquote>Hi</blockquote></blockquote></div>";
    let letter = read(text_part("text/html; charset=utf-8", page.as_bytes()));
    assert_eq!(letter.text, "Two more today.");
    assert!(letter.quoted.contains("Dana") && letter.quoted.contains("> Saw this too."));
    assert!(letter.quoted.contains("> > Hi"));
}

#[test]
fn no_control_character_and_nothing_invisible_comes_out_of_a_mail() {
    let letter = read(text_part(
        "text/html",
        "a&#27;[201~b\u{202e}c&#8238;d\u{200b}<b title='\u{1b}'>e</b>&#0;&#x9b;".as_bytes(),
    ));
    assert_eq!(letter.text, "a[201~bcde");
    let mut with = message(text_part("text/plain", b"x"));
    with["payload"]["headers"][2]["value"] =
        json!("a\r\nBcc: b\u{1b}]0;c\u{7} =?utf-8?Q?=1B[31m?=");
    assert_eq!(Letter::read(&with).unwrap().subject, "a Bcc: b]0;c [31m");
}

#[test]
fn a_mail_of_very_many_parts_is_read_no_further_than_makes_sense() {
    // (Deeper than this no answer of a server's is taken in at all.)
    let mut nested = text_part("text/plain", b"deep down");
    for _ in 0..60 {
        nested = json!({ "mimeType": "multipart/mixed", "parts": [nested] });
    }
    let letter = read(nested);
    // (What Gmail shows of it is all there is, then.)
    assert_eq!(letter.text, "Hi & bye");
    let wide: Vec<Value> = (0..50_000).map(|_| text_part("text/plain", b"x")).collect();
    let letter = read(json!({ "mimeType": "multipart/mixed", "parts": wide }));
    assert!(letter.text.matches('x').count() < PARTS_MOST);
}

#[test]
fn a_page_made_to_take_long_does_not() {
    const MUCH: usize = 2 << 20;
    let deep = "<b>".repeat(250);
    let rules: String = (0..3_000)
        .map(|n| format!("b .x{n} , .y{n} i , p.z {{color:red}}"))
        .collect();
    let sheet = format!("<style>{rules}</style>{deep}");
    let classes = format!("<p class='z {}'>", "x1 ".repeat(30));
    let mut slowest = (std::time::Duration::ZERO, String::new());
    for (before, piece) in [
        ("", "<div>"),
        ("", "<p>"),
        ("", "</div>"),
        ("", "<a href='x'>"),
        ("", "<"),
        ("", "<!--"),
        ("", "<!-- -- "),
        ("", "<!-->"),
        ("", "<b"),
        ("", "&"),
        ("", "&#"),
        ("", "&a"),
        ("", "<style>"),
        ("", "<style>a{color:red}</style>"),
        ("<style>", "a{"),
        ("<style>", "@media all{"),
        ("<style>", "a{color:red}"),
        ("", "</"),
        ("", "<blockquote>"),
        ("", "<p style='"),
        ("", "<p style='color:#fff;top:1px'>x"),
        ("<p style='", "color:red;"),
        ("<p style='", "\\6"),
        ("<p style='", "("),
        ("", "\""),
        ("", "<a b=c "),
        ("", "=?"),
        ("", "> "),
        ("", "<table><td>"),
        // In a tree as deep as any is followed.
        (&deep, "<td>"),
        (&deep, "<li>"),
        (&deep, "<p/>"),
        (&deep, "</x>"),
        (&sheet, "<p class='z x1 y2'>"),
        (&sheet, &classes),
        (&sheet, "<i>"),
    ] {
        let page = before.to_owned() + &piece.repeat(MUCH / piece.len());
        let began = std::time::Instant::now();
        assert!(html::text(&page).len() <= 700_000, "{piece}");
        let _ = part(first(&page, 600_000), false);
        let _ = words(first(&page, HEADER_MOST));
        let _ = people(first(&page, HEADER_MOST));
        let _ = unflowed(&page, true);
        let took = began.elapsed();
        if took > slowest.0 {
            slowest = (took, format!("{} then {piece}", first(before, 20)));
        }
    }
    // One word that is packed over and over, and many short lines.
    let _ = part(&"From: a\n".repeat(50_000), false);
    let _ = part(&"> a\nb\n".repeat(50_000), false);
    // (A tenth of that here; this Mac may have much else to do.)
    eprintln!("the slowest page: {slowest:?}");
    assert!(slowest.0 < std::time::Duration::from_secs(3), "{slowest:?}");
}

#[test]
fn rubbish_in_place_of_a_message_is_no_message_or_an_empty_one() {
    for rubbish in [
        json!(null),
        json!([1, 2]),
        json!("x"),
        json!({}),
        json!({ "id": 5 }),
    ] {
        assert!(Letter::read(&rubbish).is_none(), "{rubbish}");
    }
    let odd = json!({ "id": "m", "payload": { "headers": [1, { "name": 2 }], "parts": "x",
                      "body": { "data": 7 } }, "labelIds": [3], "internalDate": -5 });
    let letter = Letter::read(&odd).unwrap();
    assert_eq!((letter.text.as_str(), letter.at), ("", None));
}

#[test]
fn a_mail_fetched_without_its_parts_has_the_beginning_that_gmail_shows() {
    let letter = read(json!({ "mimeType": "text/plain" }));
    assert_eq!(letter.text, "Hi & bye");
}

#[test]
fn a_file_has_a_name_that_leads_nowhere_and_hides_nothing() {
    for (given, name) in [
        ("Questionnaire v2.xlsx", "Questionnaire v2.xlsx"),
        ("../../x", "x"),
        ("..\\..\\x.pdf", "x.pdf"),
        ("/etc/passwd", "passwd"),
        ("..", "attachment"),
        ("", "attachment"),
        (".zshrc", "zshrc"),
        ("-rf", "rf"),
        ("a\u{0}b\n$(x)`y`'z\".txt", "ab _(x)_y__z_.txt"),
        ("Rechnung\u{202e}fdp.exe", "Rechnungfdp.exe"),
        ("Übersicht 2026.pdf", "Übersicht 2026.pdf"),
        (".pdf", "pdf"),
    ] {
        assert_eq!(harmless(given), name, "{given:?}");
    }
    let long = harmless(&format!("{}.xlsx", "ä".repeat(5_000)));
    assert!(long.len() < 140 && long.ends_with(".xlsx"), "{long}");
    let shown = shortened(&format!("{}.xlsx", "ä".repeat(5_000)), 200);
    assert!(
        shown.chars().count() <= 200 && shown.ends_with("\u{2026}.xlsx"),
        "{shown}"
    );
    assert!(harmless(&shown).ends_with(".xlsx"));
    let long = harmless(&"x.".repeat(5_000));
    assert!(long.len() < 140, "{long}");
}

#[test]
fn a_mail_that_came_by_a_list_says_so() {
    let with = |name: &str, value: &str| {
        let head = json!([{ "name": name, "value": value }]);
        read(json!({ "mimeType": "text/plain", "headers": head, "body": {} })).by_list
    };
    assert!(with("List-Unsubscribe", "<https://example.com>"));
    assert!(with("List-Id", "shop"));
    assert!(with("Auto-Submitted", "auto-generated"));
    assert!(with("Precedence", "bulk"));
    assert!(!with("Auto-Submitted", "no") && !with("X-Other", "1"));
}

#[test]
fn only_so_much_of_a_message_is_read_and_of_a_thread_no_more_than_is_left() {
    let part = text_part("text/plain", "What it says. ".repeat(100_000).as_bytes());
    let whole = message(json!({ "mimeType": "multipart/mixed", "parts": vec![part; 5] }));
    let mut letter = Letter::outline(&whole).unwrap();
    assert_eq!(letter.text, "Hi & bye");
    let mut left = 100 << 20;
    letter.fill(&whole, &mut left);
    assert!(letter.text.starts_with("What it says."));
    let read = (100 << 20) - left;
    assert!(read > MESSAGE_MOST / 2 && read <= MESSAGE_MOST, "{read}");
    // The last of a thread have used it up: of this one there is how it begins.
    let mut letter = Letter::outline(&whole).unwrap();
    let mut left = 1_000;
    letter.fill(&whole, &mut left);
    assert_eq!((letter.text.as_str(), left), ("Hi & bye", 1_000));
}
