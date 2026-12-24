//! What two texts have in common, by their words: which tickets and which conversations a
//! request is likely to be about. This is to choose the few that a model is asked about,
//! out of thousands, so it has to be quick and need not be clever.

use std::collections::{HashMap, HashSet};

use sha2::{Digest, Sha256};

/// How many words of one text are looked at.
const MOST: usize = 5_000;

/// The words of something, each as a number, and those of its title apart. Made once for
/// each thing: it is compared with many texts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Words {
    title: Vec<u32>,
    all: Vec<u32>,
}

impl Words {
    pub fn new(title: &str, text: &str) -> Self {
        let sorted = |words: HashSet<u32>| {
            let mut words: Vec<u32> = words.into_iter().collect();
            words.sort_unstable();
            words
        };
        let title = of(title);
        let all = title.iter().copied().chain(of(text)).collect();
        Self {
            title: sorted(title),
            all: sorted(all),
        }
    }
}

/// The words of a text that say something: of three letters or more, in small letters.
pub fn of(text: &str) -> HashSet<u32> {
    let parts = text.split(|c: char| !c.is_alphanumeric());
    let long = parts.filter(|word| word.chars().nth(2).is_some());
    long.take(MOST).map(number).collect()
}

/// (Two words may have the same: that is one in four thousand million, and does no harm.)
fn number(word: &str) -> u32 {
    let lower = word.to_lowercase();
    // Quick for the short words that almost all of them are.
    match lower.as_bytes() {
        [a, b, c] => u32::from_le_bytes([*a, *b, *c, 0]),
        bytes if bytes.len() <= 32 => bytes.iter().fold(0x811c_9dc5, |hash: u32, b| {
            (hash ^ u32::from(*b)).wrapping_mul(0x0100_0193)
        }),
        bytes => {
            let hash = Sha256::digest(bytes);
            u32::from_le_bytes([hash[0], hash[1], hash[2], hash[3]])
        }
    }
}

/// How much each of these has in common with a text, those with nothing left out: the
/// rarer a word is among them all, the more it says, and in a title three times as much.
pub fn scores<'a, T>(
    text: &str,
    all: impl Iterator<Item = (T, &'a Words)>,
) -> impl Iterator<Item = (f64, T)> {
    let wanted = of(text);
    let mut count = 1.0;
    let mut seen: HashMap<u32, f64> = HashMap::new();
    let mut found = Vec::new();
    for (one, words) in all {
        count += 1.0;
        let common: Vec<u32> = words
            .all
            .iter()
            .copied()
            .filter(|w| wanted.contains(w))
            .collect();
        if !common.is_empty() {
            for word in &common {
                *seen.entry(*word).or_default() += 1.0;
            }
            found.push((one, words, common));
        }
    }
    found.into_iter().map(move |(one, words, common)| {
        let worth = |word: &u32| {
            let rare: f64 = (count / seen[word]).ln();
            match words.title.binary_search(word) {
                Ok(_) => rare * 3.0,
                Err(_) => rare,
            }
        };
        (common.iter().map(worth).sum(), one)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_has_the_rarest_words_in_common_scores_the_most() {
        let things = [
            Words::new("Receipt total differs", "gift card"),
            Words::new("The order", "gift"),
            Words::new("Other", "Total"),
            Words::new("Nothing", "alike"),
        ];
        let mut scores: Vec<(f64, usize)> =
            scores("A TOTAL with a gift card", things.iter().enumerate()).collect();
        scores.sort_by(|a, b| b.0.total_cmp(&a.0));
        let order: Vec<usize> = scores.iter().map(|(_, n)| *n).collect();
        assert_eq!(order, [0, 1, 2]);
    }

    #[test]
    fn thousands_are_looked_through_in_no_time() {
        let text = "the total of a gift card at the checkout is a cent off ".repeat(20);
        let all: Vec<Words> = (0..12_000)
            .map(|n| Words::new(&format!("title {n}"), &text))
            .collect();
        let began = std::time::Instant::now();
        for _ in 0..50 {
            assert_eq!(scores(&text, all.iter().map(|w| ((), w))).count(), 12_000);
        }
        // (Half a second here; a slow machine has room.)
        assert!(
            began.elapsed() < std::time::Duration::from_secs(10),
            "{:?}",
            began.elapsed()
        );
    }
}
