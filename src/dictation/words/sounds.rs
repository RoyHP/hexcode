//! How words sound, near enough to tell whether one was heard for
//! another. The sounds are a letter each, in an alphabet of this file's
//! own (`@` for the vowel hardly said, `S` for sh, `T` for th, `C` for
//! ch, `J` for j, `N` for ng, `I` for the i of "side", `E` for the e of
//! "bed"). They need not be right, only the same for two words that sound
//! the same.

fn vowel(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
}

/// Letters that are one sound together, longest first.
#[rustfmt::skip]
const TOGETHER: &[(&str, &str)] = &[
    ("tion", "S@n"), ("sion", "S@n"), ("eigh", "e"), ("ough", "o"), ("augh", "o"), ("tch", "C"),
    ("dge", "J"), ("igh", "I"), ("sch", "sk"), ("ph", "f"), ("sh", "S"), ("ch", "C"), ("th", "T"),
    ("ck", "k"), ("qu", "kw"), ("wh", "w"), ("ng", "N"), ("ee", "i"), ("ea", "i"), ("ie", "i"),
    ("oo", "u"), ("ou", "u"), ("ew", "u"), ("ue", "u"), ("oa", "o"), ("ow", "o"), ("au", "o"),
    ("aw", "o"), ("ai", "e"), ("ay", "e"), ("ey", "e"), ("oi", "oi"), ("oy", "oi"), ("er", "@r"),
    ("ir", "@r"), ("ur", "@r"),
];
/// And at the start of a word only.
const AT_START: &[(&str, &str)] = &[
    ("kn", "n"),
    ("gn", "n"),
    ("wr", "r"),
    ("y", "y"),
    ("g", "g"),
];

/// The sounds of a word in small letters.
pub fn sounds(word: &str) -> String {
    let all: Vec<char> = word.chars().collect();
    let at = |i: usize| all.get(i).copied().unwrap_or(' ');
    let consonant = |i: usize| at(i).is_ascii_alphabetic() && !vowel(at(i));
    let mut out = String::new();
    let mut i = 0;
    while i < all.len() {
        let rest: String = all[i..].iter().take(4).collect();
        let starts = AT_START.iter().filter(|_| i == 0);
        let group = (starts.chain(TOGETHER)).find(|(written, _)| rest.starts_with(written));
        if let Some((written, sound)) = group {
            out.push_str(sound);
            i += written.len();
            continue;
        }
        let soft = matches!(at(i + 1), 'e' | 'i' | 'y');
        // A vowel is long before one consonant and an e that is not said:
        // at the end of the word ("side"), or of the first of two that
        // are run together ("tidepool").
        let long = consonant(i + 1)
            && at(i + 2) == 'e'
            && (i + 3 == all.len() || consonant(i + 3) && vowel(at(i + 4)));
        let sound = match at(i) {
            'c' if soft => "s",
            'c' | 'q' => "k",
            'g' if soft => "J",
            'j' => "J",
            'x' => "ks",
            'y' => "i",
            'a' if long => "e",
            'e' if long => "i",
            'i' if long => "I",
            'e' if silent(&all, i) => "",
            'e' => "E",
            // (A letter doubled is said once.)
            c if i > 0 && c == at(i - 1) && !vowel(c) => "",
            c if c.is_ascii_alphabetic() => {
                out.push(c);
                ""
            }
            _ => "",
        };
        out.push_str(sound);
        i += 1;
    }
    out
}

/// Whether an e is not said: the last letter after a consonant, or the
/// one that made the vowel before it long inside a word made of two.
fn silent(word: &[char], at: usize) -> bool {
    let is = |i: usize, what: fn(char) -> bool| word.get(i).is_some_and(|c| what(*c));
    let consonant = |c: char| !vowel(c);
    if at < 2 || !is(at - 1, consonant) {
        return false;
    }
    at + 1 == word.len()
        || matches!(word[at - 2], 'a' | 'i' | 'o' | 'u')
            && is(at + 1, |c| !vowel(c) && !matches!(c, 'r' | 'n' | 'l'))
            && is(at + 2, vowel)
}

/// How a letter is said by itself.
pub fn letter(c: char) -> &'static str {
    const SAID: [&str; 26] = [
        "e", "bi", "si", "di", "i", "Ef", "Ji", "eC", "I", "Je", "ke", "El", "Em", "En", "o", "pi",
        "kyu", "ar", "Es", "ti", "yu", "vi", "dublyu", "Eks", "wI", "zi",
    ];
    match c {
        'a'..='z' => SAID[c as usize - 'a' as usize],
        _ => "",
    }
}

fn is_vowel_sound(c: u8) -> bool {
    matches!(c, b'a' | b'e' | b'E' | b'i' | b'I' | b'o' | b'u' | b'@')
}

/// What it costs to have heard one sound for another, from 0 to 1.
fn swap(a: u8, b: u8) -> f32 {
    if a == b {
        return 0.0;
    }
    if is_vowel_sound(a) && is_vowel_sound(b) {
        return if a == b'@' || b == b'@' { 0.15 } else { 0.3 };
    }
    let pair = |x: u8, y: u8| a == x && b == y || a == y && b == x;
    if pair(b's', b'z') || pair(b'n', b'N') {
        0.1
    } else if pair(b'p', b'b')
        || pair(b't', b'd')
        || pair(b'k', b'g')
        || pair(b'f', b'v')
        || pair(b'C', b'J')
        || pair(b'S', b'C')
        || pair(b's', b'S')
        || pair(b'T', b'f')
        || pair(b'J', b'S')
    {
        0.3
    } else if pair(b'v', b'b')
        || pair(b'T', b't')
        || pair(b'T', b'd')
        || pair(b'm', b'n')
        || pair(b'w', b'v')
        || pair(b'l', b'r')
        || pair(b'T', b's')
        || pair(b'T', b'v')
        // (Which of the two a g is cannot always be told from how it is
        // spelled.)
        || pair(b'J', b'g')
    {
        0.4
    } else if is_vowel_sound(a) != is_vowel_sound(b) {
        1.2
    } else {
        1.0
    }
}

/// What it costs to have heard a sound that was not there, or missed one
/// that was.
fn slip(a: u8) -> f32 {
    match a {
        b'@' => 0.25,
        a if is_vowel_sound(a) => 0.4,
        // Not said at the end of a syllable in half of the accents of
        // English, and hardly heard in the rest.
        b'r' => 0.4,
        b'h' => 0.5,
        b'y' | b'w' => 0.5,
        b't' | b'd' => 0.7,
        _ => 1.0,
    }
}

/// How far apart two words sound: what every sound heard for another
/// costs, added up.
pub fn apart(a: &[u8], b: &[u8], most: f32) -> f32 {
    let mut row: Vec<f32> = Vec::with_capacity(b.len() + 1);
    row.push(0.0);
    for &y in b {
        row.push(row[row.len() - 1] + slip(y));
    }
    for &x in a {
        let mut corner = row[0];
        row[0] += slip(x);
        let mut least = row[0];
        for (j, &y) in b.iter().enumerate() {
            let here = (corner + swap(x, y))
                .min(row[j + 1] + slip(x))
                .min(row[j] + slip(y));
            corner = row[j + 1];
            row[j + 1] = here;
            least = least.min(here);
        }
        if least > most {
            return f32::INFINITY;
        }
    }
    row[b.len()]
}

/// Which kinds of sound there are in it, a bit for each: what is far off
/// is told by that at once.
pub fn kinds(sounds: &[u8]) -> u16 {
    sounds.iter().fold(0, |all, c| {
        all | match c {
            b'p' | b'b' | b'f' | b'v' => 1,
            b't' | b'd' | b'T' => 2,
            b'k' | b'g' => 4,
            b's' | b'z' | b'S' | b'C' | b'J' => 8,
            b'm' | b'n' | b'N' => 16,
            b'l' => 32,
            _ => 0,
        }
    })
}
