//! What differs within two lines that became one another: the words of
//! them, compared as the lines of a file are.

use std::ops::Range;

/// The most words of a line that are compared.
const WORDS_MOST: usize = 300;
/// How much two lines must have in common for one to have become the other.
const ALIKE: f32 = 0.42;

/// How much more work may go into this, for one diff: in comparisons of
/// two words. When it is spent, the lines that are left have no words
/// marked.
pub struct Budget(pub u64);

impl Default for Budget {
    fn default() -> Self {
        Self(40_000_000)
    }
}

/// The words of a line, by where they are in it (in bytes): names and
/// numbers whole, spaces together, everything else a character at a time.
fn words(text: &str) -> Vec<Range<usize>> {
    let kind = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            1
        } else if c.is_whitespace() {
            2
        } else {
            0
        }
    };
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut last = 0;
    for (at, c) in text.char_indices() {
        let (kind, end) = (kind(c), at + c.len_utf8());
        match out.last_mut() {
            Some(word) if kind != 0 && kind == last => word.end = end,
            _ => out.push(at..end),
        }
        last = kind;
    }
    out
}

/// A pair of lines, compared.
struct Compared {
    /// What there is in the one that is not in the other.
    a: Vec<Range<usize>>,
    b: Vec<Range<usize>>,
    /// How much of the longer of them is the same: 1 is all of it.
    alike: f32,
}

fn compare(a: &str, b: &str, budget: &mut Budget) -> Option<Compared> {
    let (wa, wb) = (words(a), words(b));
    let work = (wa.len() * wb.len()) as u64;
    if wa.len() > WORDS_MOST || wb.len() > WORDS_MOST || work > budget.0 {
        return None;
    }
    budget.0 -= work;
    let same = |i: usize, j: usize| a[wa[i].clone()] == b[wb[j].clone()];
    // The longest run of words in both, in order: from each place on.
    let across = wb.len() + 1;
    let mut table = vec![0u16; (wa.len() + 1) * across];
    for i in (0..wa.len()).rev() {
        for j in (0..wb.len()).rev() {
            table[i * across + j] = if same(i, j) {
                table[(i + 1) * across + j + 1] + 1
            } else {
                table[(i + 1) * across + j].max(table[i * across + j + 1])
            };
        }
    }
    let (mut i, mut j, mut kept) = (0, 0, 0);
    let (mut out_a, mut out_b) = (Vec::new(), Vec::new());
    while i < wa.len() || j < wb.len() {
        if i < wa.len() && j < wb.len() && same(i, j) {
            let word = &a[wa[i].clone()];
            if !word.starts_with(char::is_whitespace) {
                kept += word.chars().count();
            }
            (i, j) = (i + 1, j + 1);
        } else if j >= wb.len()
            || (i < wa.len() && table[(i + 1) * across + j] >= table[i * across + j + 1])
        {
            out_a.push(wa[i].clone());
            i += 1;
        } else {
            out_b.push(wb[j].clone());
            j += 1;
        }
    }
    let solid = |text: &str| text.chars().filter(|c| !c.is_whitespace()).count();
    let most = solid(a).max(solid(b)).max(1);
    Some(Compared {
        a: joined(out_a, a),
        b: joined(out_b, b),
        alike: kept as f32 / most as f32,
    })
}

/// Two marks with nothing to speak of between them are one, and a mark on
/// nothing but space is none.
fn joined(marks: Vec<Range<usize>>, text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for mark in marks {
        if let Some(last) = out.last_mut() {
            let between = &text[last.end..mark.start];
            if between.chars().all(char::is_whitespace)
                || (between.chars().count() <= 2 && !between.contains(char::is_alphanumeric))
            {
                last.end = mark.end;
                continue;
            }
        }
        out.push(mark);
    }
    out.retain(|mark| text[mark.clone()].contains(|c: char| !c.is_whitespace()));
    out
}

/// What is marked in some lines: in each, where.
pub type Marks = Vec<Vec<Range<usize>>>;

/// In a run of lines taken out and lines put in in their place, find which
/// became which, and mark what changed within them.
pub fn marks(gone: &[&str], put: &[&str], budget: &mut Budget) -> (Marks, Marks) {
    let mut marked = (vec![Vec::new(); gone.len()], vec![Vec::new(); put.len()]);
    // Every line with every other: too much for a long run, where a line is
    // taken to have become the one in its own place, if any.
    let all = gone.len() * put.len() <= 1_600;
    let near = |g: usize, p: usize| all || g == p;
    let mut table: Vec<Option<Compared>> = Vec::new();
    if all {
        for g in gone {
            for p in put {
                table.push(compare(g, p, budget));
            }
        }
    }
    let mut from = 0;
    for g in 0..gone.len() {
        let mut best: Option<(usize, Compared)> = None;
        for p in (from..put.len()).filter(|p| near(g, *p)) {
            let one = if all {
                // (Kept for the comparison with the lines after this one.)
                let one = table[g * put.len() + p].as_ref();
                one.map(|one| Compared {
                    a: one.a.clone(),
                    b: one.b.clone(),
                    alike: one.alike,
                })
            } else {
                compare(gone[g], put[p], budget)
            };
            let Some(one) = one else { continue };
            if best
                .as_ref()
                .is_none_or(|(_, best)| one.alike >= best.alike)
            {
                best = Some((p, one));
            }
        }
        let Some((p, one)) = best.filter(|(_, one)| one.alike > ALIKE) else {
            continue;
        };
        // (Not if a later line taken out is more like it.)
        let claimed = all
            && (g + 1..gone.len()).any(|other| {
                (table[other * put.len() + p].as_ref()).is_some_and(|o| o.alike > one.alike)
            });
        if !claimed {
            marked.0[g] = one.a;
            marked.1[p] = one.b;
            from = p + 1;
        }
    }
    marked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked<'a>(text: &'a str, marks: &[Range<usize>]) -> Vec<&'a str> {
        marks.iter().map(|m| &text[m.clone()]).collect()
    }

    fn pair<'a>(a: &'a str, b: &'a str) -> (Vec<&'a str>, Vec<&'a str>) {
        let (x, y) = marks(&[a], &[b], &mut Budget::default());
        (marked(a, &x[0]), marked(b, &y[0]))
    }

    #[test]
    fn the_words_that_changed_are_marked_and_no_others() {
        assert_eq!(
            pair(
                "  subtotal: round(subtotal),",
                "  subtotal: roundCents(subtotal),"
            ),
            (vec!["round"], vec!["roundCents"])
        );
        assert_eq!(pair("let a = 1;", "let a = 12;"), (vec!["1"], vec!["12"]));
        assert_eq!(
            pair("say(naïve, twice)", "say(工作, twice)"),
            (vec!["naïve"], vec!["工作"])
        );
        // Only the space is another: there is nothing to mark.
        assert_eq!(pair("  a b", "    a b"), (vec![], vec![]));
        // A line that is another altogether did not become this one.
        assert_eq!(pair("import x", "}"), (vec![], vec![]));
        assert_eq!(pair("", "x"), (vec![], vec![]));
    }

    #[test]
    fn a_line_goes_with_the_one_most_like_it() {
        let gone = [
            "const taxed = discounted.map(tax);",
            "const subtotal = sum(discounted);",
        ];
        let put = ["const subtotal = sum(lines);", "const due = 3;"];
        let (a, b) = marks(&gone, &put, &mut Budget::default());
        assert!(a[0].is_empty());
        assert_eq!(marked(gone[1], &a[1]), ["discounted"]);
        assert_eq!(marked(put[0], &b[0]), ["lines"]);
        assert!(b[1].is_empty());
    }

    #[test]
    fn it_is_not_worked_at_for_ever() {
        // Many lines that are all alike, and very long ones.
        let line = "a b c d e f g h ".repeat(12);
        let long = "x y ".repeat(10_000);
        let many: Vec<&str> = std::iter::repeat_n(&line[..], 3_000).collect();
        let began = std::time::Instant::now();
        let mut budget = Budget::default();
        for _ in 0..200 {
            let (a, b) = marks(&many, &many, &mut budget);
            assert_eq!((a.len(), b.len()), (3_000, 3_000));
        }
        let (a, _) = marks(&[&long], &[&long], &mut budget);
        assert!(a[0].is_empty());
        assert!(budget.0 < 40_000_000);
        // (A second or two; a machine with much else to do is given time.)
        assert!(began.elapsed().as_secs() < 180);
    }
}
