//! How well technical words are heard and written: a measurement, not a
//! test, and so only run when it is asked for:
//!
//! ```sh
//! cargo test --release --locked measure -- --ignored --nocapture
//! ```
//!
//! It has `say` speak every sentence of `measure.tsv` twice, in different
//! voices, the second time with a room's noise mixed in, gives the sounds
//! to the real helper as files (there is never a microphone), and says how
//! many of the technical words came out as they are typed: as they were
//! heard, with the names there are, and with none of the names. And
//! whether any plain sentence was changed, which none should be.
//! `HEXCODE_MEASURE=5` takes every fifth sentence only. The sounds are
//! made in a temporary folder and deleted as they are used.
//!
//! A voice made by a machine is clearer than a person's and says each
//! word the same way each time: what this gives is for comparing one way
//! of doing it with another, not what a person will see.

use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    process::{Command, Stdio},
};

use super::{
    Heard, Line, engine,
    words::{Known, Lexicon, Source, Stretch},
};

const CLEAR: &[(&str, &str)] = &[("Samantha", "180"), ("Daniel", "180")];
const NOISY: &[(&str, &str)] = &[("Karen", "205"), ("Moira", "205"), ("Daniel", "200")];

struct Sentence<'a> {
    kind: &'a str,
    said: &'a str,
    /// The technical words, each in the spellings that will do.
    terms: Vec<Vec<&'a str>>,
}

fn sentences(text: &str) -> (Vec<Known>, Vec<Sentence<'_>>) {
    let mut names = Vec::new();
    let mut sentences = Vec::new();
    for line in text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let mut fields = line.split('\t');
        let (Some(kind), Some(said)) = (fields.next(), fields.next()) else {
            continue;
        };
        let source = match kind {
            "name" => Some(Source::App),
            "branch" => Some(Source::Branch),
            _ => None,
        };
        if let Some(source) = source {
            names.push(Known::new(said, source));
            continue;
        }
        let typed = fields.next().unwrap_or("");
        let terms = (typed.split('{').skip(1))
            .filter_map(|rest| rest.split('}').next())
            .map(|term| term.split('|').collect())
            .collect();
        sentences.push(Sentence { kind, said, terms });
    }
    (names, sentences)
}

/// Whether a word is in a text by itself, in any capitals: not as part of
/// a longer name or path.
fn has(text: &str, word: &str) -> bool {
    let (text, word) = (text.to_lowercase(), word.to_lowercase());
    text.match_indices(&word).any(|(at, _)| {
        let mut after = text[at + word.len()..].chars();
        let next = after.next();
        let ends = match next {
            Some('.') => !after.next().is_some_and(char::is_alphanumeric),
            Some(c) => !(c.is_alphanumeric() || matches!(c, '/' | '-' | '_')),
            None => true,
        };
        let begins = text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | '~')));
        begins && ends
    })
}

/// Mix a room's noise into a sound: a hiss that is stronger low down, 18
/// decibels under the voice.
fn noise(path: &Path) {
    let mut bytes = fs::read(path).unwrap();
    let Some(data) = bytes.windows(4).position(|w| w == b"data").map(|at| at + 8) else {
        return;
    };
    let samples: Vec<f32> = bytes[data..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| f32::from(i16::from_le_bytes(*b)))
        .collect();
    let loud: Vec<f32> = samples
        .iter()
        .copied()
        .filter(|s| s.abs() > 300.0)
        .collect();
    let power = loud.iter().map(|s| s * s).sum::<f32>() / loud.len().max(1) as f32;
    let (mut seed, mut low) = (1u32, 0.0f32);
    let hiss: Vec<f32> = samples
        .iter()
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = (seed >> 16) as f32 / 32768.0 - 1.0;
            low = 0.95 * low + 0.05 * white;
            low * 4.0 + white * 0.3
        })
        .collect();
    let own = hiss.iter().map(|s| s * s).sum::<f32>() / hiss.len().max(1) as f32;
    let gain = (power / own.max(1e-9)).sqrt() * 10f32.powf(-18.0 / 20.0);
    for ((sample, hiss), to) in
        (samples.iter().zip(&hiss)).zip(bytes[data..].as_chunks_mut::<2>().0)
    {
        let mixed = (sample + hiss * gain).clamp(-32768.0, 32767.0) as i16;
        *to = mixed.to_le_bytes();
    }
    fs::write(path, bytes).unwrap();
}

/// What the helper hears in a sound file: its settled stretches, each in
/// all its readings.
fn heard(helper: &Path, sound: &Path) -> Vec<Stretch> {
    let mut child = Command::new(helper)
        .args(["listen", "--locale", "en-US", "--readings", "--file"])
        .arg(sound)
        // (Held open: it leaves when that ends.)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let held = child.stdin.take();
    let said = child.wait_with_output().unwrap();
    drop(held);
    String::from_utf8_lossy(&said.stdout)
        .lines()
        .filter_map(|line| match Line::parse(line) {
            Some(Line::Final(readings)) => Some(readings),
            _ => None,
        })
        .collect()
}

fn typed(stretches: &[Stretch], names: Option<Lexicon>) -> String {
    let mut heard = Heard::default();
    heard.language("en-US");
    if let Some(names) = names {
        heard.know(names);
    }
    for stretch in stretches {
        heard.settle(stretch);
    }
    heard.typed()
}

#[test]
#[ignore = "a measurement of some minutes, with `say` and the speech model"]
fn measure_how_technical_words_are_written() {
    let helper = engine::helper().expect("no helper in this build");
    let every: usize = std::env::var("HEXCODE_MEASURE")
        .ok()
        .and_then(|every| every.parse().ok())
        .unwrap_or(1);
    let (names, sentences) = sentences(include_str!("measure.tsv"));
    let dir = std::env::temp_dir().join(format!("hexcode-measure-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    // Of each kind: how many technical words there were, and how many
    // came out right as heard, with the names, and with none.
    let mut kinds: BTreeMap<(&str, &str), [usize; 4]> = BTreeMap::new();
    let (mut plain, mut harmed) = (0, Vec::new());
    for (at, sentence) in sentences.iter().enumerate().step_by(every.max(1)) {
        for (how, voices) in [("clear", CLEAR), ("noisy", NOISY)] {
            let (voice, rate) = voices[at % voices.len()];
            let sound = dir.join("said.wav");
            let made = Command::new("/usr/bin/say")
                .args(["-v", voice, "-r", rate, "--data-format=LEI16@22050", "-o"])
                .arg(&sound)
                .arg(sentence.said)
                .status()
                .unwrap();
            assert!(made.success(), "`say` failed with the voice {voice}");
            if how == "noisy" {
                noise(&sound);
            }
            let stretches = heard(&helper, &sound);
            let texts = [
                typed(&stretches, None),
                typed(&stretches, Some(Lexicon::new(names.clone()))),
                typed(&stretches, Some(Lexicon::new([]))),
            ];
            if sentence.terms.is_empty() {
                plain += 1;
                if texts[1] != texts[0] {
                    harmed.push(format!("{:?} became {:?}", texts[0], texts[1]));
                }
                continue;
            }
            let of = kinds.entry((how, sentence.kind)).or_default();
            for term in &sentence.terms {
                of[0] += 1;
                for (text, right) in texts.iter().zip(&mut of[1..]) {
                    *right += usize::from(term.iter().any(|word| has(text, word)));
                }
            }
        }
    }
    let _ = fs::remove_dir_all(&dir);
    println!(
        "{:16}{:>8}{:>10}{:>12}{:>12}",
        "", "words", "as heard", "with names", "with none"
    );
    let mut all = [0; 4];
    let row = |what: &str, of: &[usize; 4]| {
        let share = |right: usize| format!("{:.0}%", 100.0 * right as f32 / of[0].max(1) as f32);
        println!(
            "{what:16}{:>8}{:>10}{:>12}{:>12}",
            of[0],
            share(of[1]),
            share(of[2]),
            share(of[3])
        );
    };
    for ((how, kind), of) in &kinds {
        row(&format!("{how} {kind}"), of);
        for (sum, n) in all.iter_mut().zip(of) {
            *sum += n;
        }
    }
    row("all", &all);
    println!("plain sentences changed: {} of {plain}", harmed.len());
    for harm in &harmed {
        println!("  {harm}");
    }
}

#[test]
fn a_word_counts_only_where_it_stands_by_itself() {
    assert!(has("Open src/main.rs.", "src/main.rs"));
    assert!(has("(K1)", "k1"));
    assert!(!has("Open src/main.rs.", "main.rs"));
    assert!(!has("Tag 0.15.1.", "0.15"));
    assert!(!has("~/kw", "kw"));
    let (names, all) = sentences(include_str!("measure.tsv"));
    let plain = all.iter().filter(|s| s.terms.is_empty()).count();
    assert!(names.len() > 40 && all.len() >= 150);
    assert!(plain * 3 >= all.len(), "{plain} of {}", all.len());
}
