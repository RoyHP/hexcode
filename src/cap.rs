//! The cap said beside a session's context percentage: how many tokens the
//! conversation may hold before Claude Code compacts it by itself.
//!
//! Claude Code reports how full a conversation is as a percentage of that
//! window, and never the window. So it is found one of two ways.
//!
//! A session started with `--autocompact` and a number was told it, and
//! that number is the cap (no larger than the model's own window, which is
//! as far as Claude Code lets it go). It is said from the start and said
//! exactly, for as long as the session's reports allow it. So is a window
//! set in the session's environment or in Claude Code's settings, which
//! is read on the session's machine and told with its reports (see
//! `window`).
//!
//! For any other session it is worked out from two figures of the same
//! report: the tokens in the conversation, and the percentage they come
//! to. A percentage is only as exact as it is written, so each report
//! gives a range the window must lie in, and the ranges of one session's
//! reports narrow it together. Nothing is said of it on the strength of a
//! report or two, nor of reports all alike: three that agree, of a
//! conversation that has grown or shrunk by a quarter and by several
//! steps of the percentage between them, are the least that is believed.
//! (Tokens that are not what the percentage is of can keep step with it
//! for a point or two, where a percentage says little; they do not for
//! long.) Then one of two things is said. If the
//! model's own window is among what the reports allow, the cap is that:
//! it is the one figure known beforehand that the window may be, and it is
//! said exactly. Otherwise the window is some figure nobody told the app,
//! and it is said once the reports have closed in on it, to two figures or
//! three and marked as about that: "~970k". Until then the percentage
//! stands alone, as it did before any of this.
//!
//! No figure is ever said because it is round.
//!
//! What is set need not be what is in force, so the reports are weighed
//! against it too, and it takes far less for them to unseat a figure
//! than to arrive at one: two reports that hang together and cannot
//! either be of the figure set, by a clear margin, and it is no longer
//! said. The percentage then stands alone until the reports have a
//! figure of their own (see [`Meter`]).

use std::time::{Duration, Instant};

use crate::window::{Origin, Place, Told, Word};

/// The most tokens a figure from outside is taken to mean: far more than
/// any model holds, and little enough to do sums with.
pub const MOST: u64 = 100_000_000;
/// The least a window may be set to, however it is set. With the flag or
/// in a settings file, a number that comes to less is not one Claude
/// Code goes by; in the environment, it is taken for this.
pub const LEAST_ASKED: u64 = 100_000;
/// The option of Claude Code's that sets a session's window.
pub const FLAG: &str = "--autocompact";
/// What stands for Claude Code's own choice wherever a window is set.
const AUTO: &str = "auto";
/// How near the figure said every window the reports allow must lie, for
/// a figure that is worked out and not known: within this share of it.
const NEAR: f64 = 0.02;
/// How far outside what a report allows a figure that is set must lie
/// for the report to count against it by itself: by this share of what
/// it allows, at the nearer end.
const CLEAR: f64 = 0.02;
/// How much wider than its sums a report's range is taken to be.
const EDGE: f64 = 1e-9;
/// How closely the reports must have closed in on a window for it to be
/// said to three figures where two would do: within this share of the
/// middle of what they allow.
const FINE: f64 = 0.005;
/// How much fuller the fullest of the reports gone by must be than the
/// emptiest: in tokens, this many times as full; and in steps of the
/// percentage as it is written (whole points, for a whole percentage),
/// this many apart. Reports of much the same size agree whatever their
/// tokens are a count of, and so, in a conversation that has hardly
/// begun, do reports a point or two apart.
const SPREAD: f64 = 1.25;
const STEPS: u32 = 4;
/// How many reports of different sizes must agree.
const SIZES: usize = 3;
/// The ways a percentage may have been made a whole number: rounded to
/// the nearest, cut short, and rounded up.
const WAYS: usize = 3;

/// A percentage as it was written: the figure in thousandths, and how many
/// decimal places it was given to (three at the most).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Share {
    milli: u32,
    places: u8,
}

impl Share {
    /// Read a percentage from a report. One that is no number, or out of
    /// bounds, is none.
    pub fn read(percent: f64) -> Option<Self> {
        if !percent.is_finite() || !(0.0..=100.0).contains(&percent) {
            return None;
        }
        // As short as it can be written and still be this number, which
        // for a figure that came as text is how it was written.
        let written = format!("{percent}");
        let places = written
            .split_once('.')
            .map_or(0, |(_, after)| after.len().min(3)) as u8;
        Some(Self {
            milli: (percent * 1000.0).round() as u32,
            places,
        })
    }

    /// The percentages this may stand for, from the first to the second,
    /// under each of the ways it may have been made. A whole one was
    /// rounded to the nearest, cut short or rounded up, and which is not
    /// known, so all three are followed (see [`Gauge`]). One with decimals
    /// is taken to be right to its last place: out by one there either
    /// way at the most, however it was made. Nothing can be told from
    /// none at all, nor from a hundred, which is where the figure stops
    /// however full the conversation gets.
    fn bounds(self) -> Option<[(f64, f64); WAYS]> {
        let percent = f64::from(self.milli) / 1000.0;
        let ways = match self.places {
            0 => [(0.5, 0.5), (0.0, 1.0), (1.0, 0.0)],
            places => {
                let last = 10f64.powi(-i32::from(places));
                [(last, last); WAYS]
            }
        };
        (percent > 0.0 && percent < 100.0)
            .then(|| ways.map(|(below, above)| ((percent - below).max(0.0), percent + above)))
    }
}

/// What `--autocompact` was given, in tokens, read as Claude Code reads
/// it (see [`reading`]). A bare number from 100 to 1000 is that many
/// thousand there (`200` is 200,000). `auto` is Claude Code's own choice
/// and no number; nor is anything that comes to less than the least it
/// takes, which with the flag is not made up to the least.
pub fn asked(value: &str) -> Option<u64> {
    match reading(value, true) {
        Reading::Tokens(tokens) => Some(tokens),
        Reading::Short | Reading::Nothing => None,
    }
}

/// What the variable that sets a session's window holds, in tokens, read
/// as Claude Code reads it (see [`reading`]). A bare number is always a
/// number of tokens there, and a figure under the least is not refused
/// but taken for the least: `200` and `50k` both set a window of
/// 100,000. Only what comes to less than one token, or to no number,
/// sets nothing.
pub fn asked_of_env(value: &str) -> Option<u64> {
    match reading(value, false) {
        Reading::Tokens(tokens) => Some(tokens),
        Reading::Short => Some(LEAST_ASKED),
        Reading::Nothing => None,
    }
}

/// What Claude Code makes of a number of tokens written for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reading {
    /// So many tokens, no fewer than the least.
    Tokens(u64),
    /// A number, of fewer than the least.
    Short,
    /// No number, or less than one token.
    Nothing,
}

/// Read a number of tokens as Claude Code reads one with the flag and
/// in the variable, which is leniently.
///
/// With `k` or `M` at its end, it is the number it begins with, as many
/// thousands or millions (`400k`, `1.5M`, `+500k`; and `1.2.3k` is 1.2
/// thousand). Without, it is a whole number: written out with an
/// exponent (`3e5`), in groups of three (`300_000`, `300,000`), or
/// failing those the digits it begins with, whatever comes after them
/// (`300000.7` and `300000abc` are both 300,000); and with
/// `bare_thousands`, such a number from 100 to 1000 is that many
/// thousand.
fn reading(value: &str, bare_thousands: bool) -> Reading {
    let value = trimmed(value);
    let lettered = |scale: f64| number_at_start(value).map(|number| number * scale);
    let last = value
        .chars()
        .last()
        .map(|last| last.to_lowercase().to_string());
    let tokens = match last.as_deref() {
        Some("k") => lettered(1e3),
        Some("m") => lettered(1e6),
        Some(_) => whole(value).map(|number| {
            if bare_thousands && (100.0..=1000.0).contains(&number) {
                number * 1000.0
            } else {
                number
            }
        }),
        None => None,
    };
    match tokens {
        Some(tokens) if tokens >= 1.0 && tokens.round() <= EXACT => {
            // (Under the least is under it before any rounding.)
            if tokens < LEAST_ASKED as f64 {
                Reading::Short
            } else {
                Reading::Tokens((tokens.round() as u64).min(MOST))
            }
        }
        _ => Reading::Nothing,
    }
}

/// `text` without the blank space around it, by Claude Code's notion of
/// blank, which is its language's: a mark some editors begin a file
/// with is blank to it, and one old line-ending character is not.
pub fn trimmed(text: &str) -> &str {
    text.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
}

/// The largest whole number that Claude Code, which counts in floating
/// point, takes for a number of tokens.
const EXACT: f64 = 9_007_199_254_740_991.0;

/// How many digits `text` begins with.
fn digits_at_start(text: &str) -> usize {
    text.bytes().take_while(u8::is_ascii_digit).count()
}

/// The number `text` begins with, whatever comes after it: digits with
/// or without a decimal point, and an exponent if one follows whole.
fn number_at_start(text: &str) -> Option<f64> {
    let sign = usize::from(text.starts_with(['+', '-']));
    let whole = digits_at_start(&text[sign..]);
    let mut end = sign + whole;
    let mut part = 0;
    if text[end..].starts_with('.') {
        part = digits_at_start(&text[end + 1..]);
        end += 1 + part;
    }
    if whole + part == 0 {
        return None;
    }
    let mantissa = end;
    if text[end..].starts_with(['e', 'E']) {
        let sign = usize::from(text[end + 1..].starts_with(['+', '-']));
        let digits = digits_at_start(&text[end + 1 + sign..]);
        if digits > 0 {
            end += 1 + sign + digits;
        }
    }
    // (Written so that it is a number to this language too: no point
    // with nothing on one side of it.)
    let (figure, exponent) = text[sign..end].split_at(mantissa - sign);
    let figure = if figure.contains('.') {
        format!("0{figure}0{exponent}")
    } else {
        format!("{figure}{exponent}")
    };
    let figure = figure.parse::<f64>().ok()?;
    Some(if text.starts_with('-') {
        -figure
    } else {
        figure
    })
}

/// A whole number as the variable may write one with no letter after
/// it. `None` is no number at all; one that is no whole number is not a
/// number either.
fn whole(text: &str) -> Option<f64> {
    if text.starts_with('-') {
        // (Less than nothing, whatever it is.)
        return None;
    }
    let unsigned = text.strip_prefix('+').unwrap_or(text);
    if text.chars().count() <= 32 {
        // All of it a number with an exponent.
        let digits = |text: &str| !text.is_empty() && digits_only(text);
        if let Some((figure, exponent)) = unsigned.split_once(['e', 'E'])
            && digits(exponent.strip_prefix(['+', '-']).unwrap_or(exponent))
            && match figure.split_once('.') {
                None => digits(figure),
                Some((whole, part)) => {
                    (digits(whole) && (part.is_empty() || digits(part)))
                        || (whole.is_empty() && digits(part))
                }
            }
        {
            return number_at_start(unsigned).filter(|number| number.fract() == 0.0);
        }
        // All of it digits in groups of three, set apart one way.
        let first = digits_at_start(unsigned);
        if let Some(apart) = unsigned[first..].chars().next()
            && ['_', ',', ' ', '\u{a0}', '\u{202f}'].contains(&apart)
        {
            let mut groups = unsigned.split(apart);
            let leading = groups.next().unwrap_or_default();
            if (1..=3).contains(&leading.len())
                && groups
                    .clone()
                    .all(|group| group.len() == 3 && digits_only(group))
            {
                return unsigned.replace(apart, "").parse::<f64>().ok();
            }
        }
    }
    let digits = digits_at_start(unsigned);
    (digits > 0)
        .then(|| unsigned[..digits].parse::<f64>().ok())
        .flatten()
}

fn digits_only(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// What a window was set to, where it was set to something that can be
/// gone by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// A number of tokens.
    Tokens(u64),
    /// Claude Code's own choice, asked for outright: no number, but said,
    /// and so the last word over whatever is set further down.
    Auto,
}

impl Asked {
    /// Read what `--autocompact` was given.
    pub fn read(value: &str) -> Option<Self> {
        if trimmed(value).eq_ignore_ascii_case(AUTO) {
            return Some(Self::Auto);
        }
        asked(value).map(Self::Tokens)
    }

    /// Read what a settings file has for one model's window: a number of
    /// tokens (see [`written`]), or `"auto"`. Anything else is nothing.
    pub fn written(value: &serde_json::Value) -> Option<Self> {
        if value.as_str() == Some(AUTO) {
            return Some(Self::Auto);
        }
        written(value).map(Self::Tokens)
    }
}

/// Read what a settings file has for a window: a whole number of tokens,
/// no fewer than the least. Anything else is nothing; and so, for the
/// window a file sets for every model, is `"auto"`, which Claude Code
/// takes only where a window is set for one model.
pub fn written(value: &serde_json::Value) -> Option<u64> {
    let tokens = value.as_f64()?;
    (tokens.fract() == 0.0 && (LEAST_ASKED as f64..=MOST as f64).contains(&tokens))
        .then_some(tokens as u64)
}

/// What follows the last `flag` among a session's arguments, whether it
/// is given as the next argument or after an `=`. (After a `--` nothing
/// is an option any more.)
pub fn last_given<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let mut said = None;
    for (at, arg) in args.iter().enumerate() {
        if arg == "--" {
            break;
        }
        if arg == flag {
            said = args.get(at + 1).map(String::as_str);
        } else if let Some(value) = arg.strip_prefix(flag).and_then(|v| v.strip_prefix('=')) {
            said = Some(value);
        }
    }
    said
}

/// What a session's own arguments ask its window to be, if they ask: what
/// follows the last `--autocompact` among them.
pub fn asked_in(args: &[String]) -> Option<Asked> {
    last_given(args, FLAG).and_then(Asked::read)
}

/// A number of tokens as a label says it: `500k`, `150k`, `1M`, `1.5M`.
pub fn words(tokens: u64) -> String {
    let thousands = (tokens + 500) / 1000;
    if tokens < 1000 {
        tokens.to_string()
    } else if thousands < 1000 {
        format!("{thousands}k")
    } else {
        // No decimals unless they say something.
        let millions = format!("{:.2}", thousands as f64 / 1000.0);
        let millions = millions.trim_end_matches('0').trim_end_matches('.');
        format!("{millions}M")
    }
}

/// A cap as it is said beside the percentage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    /// A figure that is known: the number the session was started with,
    /// or the model's own window.
    Exact(u64),
    /// A figure worked out from the session's reports, which they allow
    /// to be a little more or less. It is never said without its mark.
    About(u64),
}

impl Cap {
    /// As a label says it: `500k`, or `~970k` for one that is worked out.
    pub fn words(self) -> String {
        match self {
            Self::Exact(tokens) => words(tokens),
            Self::About(tokens) => format!("~{}", words(tokens)),
        }
    }
}

/// A number of tokens to so many significant figures.
fn rounded(tokens: f64, figures: i32) -> u64 {
    if tokens < 1.0 {
        return 0;
    }
    let unit = 10f64.powi(tokens.log10().floor() as i32 - (figures - 1));
    ((tokens / unit).round() * unit).round() as u64
}

/// What one session's reports have said of its window so far.
///
/// A whole percentage was rounded to the nearest, cut short or rounded up,
/// and which is not known. Each way gives every report a range the window
/// must lie in, and the ranges of one way narrow together; a way that is
/// not the true one soon has reports that cannot all be so, and is
/// dropped. What is known of the window is what the ways still standing
/// allow. When none is left standing, the reports are not all of one
/// window (it was changed in the session), or are not what they are taken
/// for: what was gathered is dropped and gathered again from there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gauge {
    /// For each way still standing: the window is no smaller than the
    /// first and no larger than the second.
    ranges: [Option<(f64, f64)>; WAYS],
    /// The model's own window, when a report has said.
    size: Option<u64>,
    /// How many reports have agreed on those ranges.
    agreed: u32,
    /// The first few different numbers of tokens among them, and how many
    /// there are of those.
    sizes: [u64; SIZES],
    different: usize,
    /// The least and the most of their tokens; and of their percentages,
    /// in thousandths, with the coarsest step any of them was written to.
    least: u64,
    most: u64,
    emptiest: u32,
    fullest: u32,
    step: u32,
    /// The figure the reports have closed in on, once they have. Kept as
    /// long as it holds, so that it does not waver as they close in
    /// further.
    about: Option<u64>,
}

impl Gauge {
    /// Take in the figures of a report: the percentage in use, the tokens
    /// that is of, and the model's window. Any may be missing (a session
    /// on another machine under an older agent sends only the first).
    pub fn take(&mut self, share: Option<Share>, tokens: Option<u64>, size: Option<u64>) {
        if let Some(size) = size.filter(|size| (1..=MOST).contains(size))
            && self.size != Some(size)
        {
            // Another model: what was gathered was of the last one's.
            if self.size.is_some() {
                self.forget();
            }
            self.size = Some(size);
        }
        let (Some(share), Some(tokens)) = (share, tokens) else {
            return;
        };
        if !(1..=MOST).contains(&tokens) {
            return;
        }
        // More in the conversation than the model can hold: this count is
        // not of what the percentage is of (it only ever grows, say), and
        // nor were the ones before it.
        if self.size.is_some_and(|size| tokens > size) {
            self.forget();
            return;
        }
        let Some(bounds) = share.bounds() else {
            return;
        };
        let hundredfold = tokens as f64 * 100.0;
        let largest = self.size.unwrap_or(MOST) as f64 * (1.0 + EDGE);
        // (A hair wider than the sums say, so that a figure on the very
        // edge of its range is not ruled out by the last bit of a float.)
        let seen = bounds.map(|(least, most)| {
            let from = hundredfold / most * (1.0 - EDGE);
            let to = if least > 0.0 {
                (hundredfold / least * (1.0 + EDGE)).min(largest)
            } else {
                largest
            };
            (from <= to).then_some((from, to))
        });
        // Every report of one window is true of it at once, under the way
        // its percentages are really made.
        let meet = |held: Option<(f64, f64)>, seen: Option<(f64, f64)>| {
            let ((from, to), (low, high)) = (held?, seen?);
            (from.max(low) <= to.min(high)).then(|| (from.max(low), to.min(high)))
        };
        let mut narrowed = [None; WAYS];
        if self.agreed > 0 {
            for way in 0..WAYS {
                narrowed[way] = meet(self.ranges[way], seen[way]);
            }
        }
        if narrowed.iter().all(Option::is_none) {
            // The first report; or one that cannot be of the window the
            // earlier ones were of: start over from it.
            self.forget();
            narrowed = seen;
            if narrowed.iter().all(Option::is_none) {
                return;
            }
        }
        self.ranges = narrowed;
        self.agreed = self.agreed.saturating_add(1);
        if self.different < SIZES && !self.sizes[..self.different].contains(&tokens) {
            self.sizes[self.different] = tokens;
            self.different += 1;
        }
        (self.least, self.emptiest) = if self.agreed == 1 {
            (tokens, share.milli)
        } else {
            (self.least.min(tokens), self.emptiest.min(share.milli))
        };
        self.most = self.most.max(tokens);
        self.fullest = self.fullest.max(share.milli);
        self.step = self.step.max(10u32.pow(3 - u32::from(share.places.min(3))));
        self.about = self.estimate();
    }

    /// Drop what the reports have said, but not which model it is.
    fn forget(&mut self) {
        *self = Self {
            size: self.size,
            ..Self::default()
        };
    }

    /// Whether there is enough to go on: enough reports of different
    /// sizes, the fullest a fair amount fuller than the emptiest.
    fn ready(&self) -> bool {
        self.different >= SIZES
            && self.most as f64 >= self.least as f64 * SPREAD
            && self.fullest - self.emptiest >= STEPS * self.step
    }

    /// Whether the window may be `figure`, by any way still standing.
    fn allows(&self, figure: u64) -> bool {
        let figure = figure as f64;
        self.ranges
            .iter()
            .flatten()
            .any(|(from, to)| *from <= figure && figure <= *to)
    }

    /// Whether the reports have closed in on `figure`: every window they
    /// allow is within [`NEAR`] of it.
    fn closed_in_on(&self, figure: u64) -> bool {
        let figure = figure as f64;
        self.range()
            .is_some_and(|(from, to)| figure * (1.0 - NEAR) <= from && to <= figure * (1.0 + NEAR))
    }

    /// All that the window may be, by the ways still standing.
    fn range(&self) -> Option<(f64, f64)> {
        self.ranges
            .iter()
            .flatten()
            .copied()
            .reduce(|(from, to), (low, high)| (from.min(low), to.max(high)))
    }

    /// The figure to say the window is about, if the reports have closed
    /// in on one: every window they allow is within [`NEAR`] of it.
    ///
    /// It is said to two significant figures, which is as much as is
    /// known of it and reads as no more. Not every window has such a
    /// figure within reach (104,900 is further than that from both
    /// 100,000 and 110,000): one that the reports show to have none, or
    /// have closed in on so far that three figures are earned, is said to
    /// three. A figure once said does not waver with every report: it
    /// stays until the reports have closed in nearer to another.
    fn estimate(&self) -> Option<u64> {
        if !self.ready() {
            return None;
        }
        let (from, to) = self.range()?;
        let reach = |figure: u64| {
            let figure = figure as f64;
            (figure * (1.0 - NEAR), figure * (1.0 + NEAR))
        };
        let holds = |figure: &u64| {
            let (least, most) = reach(*figure);
            least <= from && to <= most
        };
        let middle = (from + to) / 2.0;
        // What was said stays while it is still the figure for the middle
        // of what the reports allow, or next to it.
        let kept = self.about.filter(holds).filter(|said| {
            let figures = if *said == rounded(*said as f64, 2) {
                2
            } else {
                3
            };
            let step = 10f64.powi((*said as f64).log10().floor() as i32 - (figures - 1));
            (middle - *said as f64).abs() <= 0.6 * step
        });
        if kept.is_some() {
            return kept;
        }
        let round = rounded(middle, 2);
        if holds(&round) {
            return Some(round);
        }
        let (least, most) = reach(round);
        let none_round = to < least || most < from;
        let closed_in = to - from <= middle * 2.0 * FINE;
        Some(rounded(middle, 3))
            .filter(|fine| (none_round || closed_in) && holds(fine))
            // (Rather what was said than nothing, while it holds.)
            .or_else(|| self.about.filter(holds))
    }

    /// The cap the reports themselves show, if they show one that can be
    /// said honestly: the model's own window if they are enough to go on
    /// and allow it, or the figure they have closed in on, said as about
    /// that.
    pub fn cap(&self) -> Option<Cap> {
        if !self.ready() {
            return None;
        }
        match self.size.filter(|size| self.allows(*size)) {
            Some(size) => Some(Cap::Exact(size)),
            None => self.about.map(Cap::About),
        }
    }

    /// Whether what has been taken in rules `figure` out, and not by a
    /// hair but by [`CLEAR`]: the window cannot be `figure` however the
    /// percentages were made. (Reports of a true figure never do: the
    /// window they are of is always among what they allow.)
    fn clearly_excludes(&self, figure: u64) -> bool {
        let figure = figure as f64;
        self.range()
            .is_some_and(|(from, to)| figure < from * (1.0 - CLEAR) || to * (1.0 + CLEAR) < figure)
    }

    /// What one report says by itself, in a model that holds what this
    /// one's does.
    fn alone(&self, share: Option<Share>, tokens: Option<u64>) -> Self {
        let mut alone = Self {
            size: self.size,
            ..Self::default()
        };
        alone.take(share, tokens, None);
        alone
    }

    /// For diagnostics: the range the window is known to lie in, and how
    /// many reports have agreed on it.
    pub fn describe(&self) -> String {
        match self.range() {
            Some((from, to)) => format!("{from:.0}..{to:.0} from {} reports", self.agreed),
            None => "nothing reported".to_owned(),
        }
    }
}

/// What a session's window is set to, and where it was set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Claim {
    /// A number of tokens.
    Window(u64, Origin),
    /// Auto-compact is off, and the percentage is of all the model holds.
    Whole(Origin),
}

impl Claim {
    /// What a session's window is set to, by all that says: what a
    /// report `told` of its machine, and what its own arguments `asked`.
    /// Claude Code's order decides between the two. With auto-compact
    /// off no window counts; the environment comes before the flag, and
    /// the flag before any settings file. Nothing set, Claude Code's own
    /// choice asked for, or a file that sets windows in a way that could
    /// not be made out, is no claim.
    fn of(told: Option<Told>, asked: Option<Asked>) -> Option<Self> {
        match (told, asked) {
            (Some(Told::Off(origin)), _) => Some(Self::Whole(origin)),
            (Some(Told::Window(tokens, origin)), _) if origin.place == Place::Env => {
                Some(Self::Window(tokens, origin))
            }
            (_, Some(Asked::Tokens(tokens))) => Some(Self::Window(tokens, Origin::FLAG)),
            (_, Some(Asked::Auto)) => None,
            (Some(Told::Window(tokens, origin)), None) => Some(Self::Window(tokens, origin)),
            (Some(Told::Tuned(_) | Told::Unknown(_)) | None, None) => None,
        }
    }

    /// Whether it is the session's own `--autocompact` that set it.
    fn by_flag(self) -> bool {
        matches!(self, Self::Window(_, origin) if origin.place == Place::Flag)
    }

    /// Where it was set, as a test's dump says it.
    fn words(self) -> String {
        match self {
            Self::Window(_, origin) => origin.words(),
            Self::Whole(origin) => format!("auto-compact off, {}", origin.words()),
        }
    }

    /// What the reports of a window set like this are of: itself, with
    /// nothing said of where it was set.
    fn set(self) -> Set {
        match self {
            Self::Window(tokens, _) => Set::Window(tokens),
            Self::Whole(_) => Set::Whole,
        }
    }
}

/// What a window is set to, wherever that was done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Set {
    Window(u64),
    Whole,
}

/// Word that the window found set for a session is not the one its
/// reports are of: for the log, once for each figure it is found of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doubt {
    /// The figure that is set, and where it was set.
    pub set: u64,
    pub origin: String,
    /// What the reports show in its place, if they show anything yet.
    pub shown: Option<Cap>,
}

impl Doubt {
    /// As the log says it. Only the figure and where it was found: of a
    /// settings file nothing else is ever known here.
    pub fn words(&self) -> String {
        let shown = self
            .shown
            .map_or_else(|| "another".to_owned(), |cap| cap.words());
        format!(
            "a window of {} is set ({}) and is not in force: the reports are of {shown}",
            words(self.set),
            self.origin,
        )
    }
}

/// How long after what is told of a session's window changes its
/// reports are not weighed against what is told.
///
/// Claude Code does not take a changed settings file up at once. It
/// watches its files, and waits for one to have lain still for a second,
/// looking every half second: for up to a second and a half it goes on
/// reporting percentages of the window as it was, while the helper,
/// which reads the file there and then, already tells of the window as
/// it is written. Twice that, by the app's clock, to be clear of it.
pub const HOLD_OFF: Duration = Duration::from_secs(3);

/// The reports that have each, by itself, ruled a figure out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Against {
    figure: u64,
    /// How many of them there are, of different sizes, among the reports
    /// the gauge now holds; and the size of the last.
    reports: u8,
    last: u64,
}

/// What one session's window is said to be, by all that is known of it.
///
/// Two things are known. What the window is set to: by the session's own
/// `--autocompact`, which the app has from the start, and by whatever was
/// found set on the session's machine, which comes with each report (see
/// `window`). And what the reports themselves show (the [`Gauge`]).
///
/// What is set is said, exactly and at once: it is nearly always what is
/// in force. Not always (a window can be set where nothing here can read
/// it, and what a session goes by can differ from what is written), so
/// the reports are weighed against it, and a false figure is not left
/// standing until they are enough to go on by themselves. Two of them
/// are enough: two reports of different sizes that hang together, as
/// reports of one window do, and neither of which can be of the figure
/// set, however its percentage was made and by a clear margin. From then
/// the figure is not said. What is said in its place is what the reports
/// show, as it would be were nothing set: the percentage alone until
/// they have closed in on a figure of their own, and then that. (The one
/// thing said sooner is what the settings files hold for a session whose
/// flag has turned out not to be in force: see [`Meter::cap`].)
///
/// One report is not enough, and nor are two that do not hang together.
/// A report can be of two moments (its percentage of one, its count of
/// another), and the count need not be the conversation's at all: an
/// older Claude Code counts everything a session has sent, which only
/// grows. Reports like that soon contradict one another, and once a
/// session's have, they are believed against the figure set only when
/// they are enough to go on by themselves, as they always had to be.
///
/// Nor are reports weighed for a moment after what is set changes
/// ([`HOLD_OFF`]): they may still be of the window as it was. The figure
/// newly set is said meanwhile.
///
/// A figure once given up comes back only when what is set changes, or
/// when the reports close in on that very figure after all. Giving way
/// takes reports that rule the figure out, and coming back takes reports
/// that leave room for little else: no report can do both, so the cap
/// does not go back and forth between the two as reports come in.
///
/// A report that tells nothing of how the window is set (its helper is
/// older than the telling, or a settings file was half written when it
/// looked) changes nothing: what was told before stands, and so do the
/// reports gathered and whatever they have shown. Only being told
/// something else starts anything over.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Meter {
    gauge: Gauge,
    /// What the session last told of how its window is set.
    told: Option<Word>,
    /// What the window was set to when the reports now in the gauge were
    /// made; and, for one set by the flag, the figure the settings files
    /// held beside it. Reports made when either was otherwise may be of
    /// another window.
    set: (Option<Set>, Option<u64>),
    /// Until when, since that last changed, reports are not weighed.
    held: Option<Instant>,
    /// The figure that is set and that the reports have shown not to be
    /// in force.
    refuted: Option<u64>,
    /// What there is against the figure that is set, short of that.
    against: Against,
    /// The reports have contradicted one another since what is set was
    /// last told: they are not all of one window, or not what they are
    /// taken for.
    mistrusted: bool,
    /// The figures word has been given of (see [`Doubt`]), the latest
    /// first: of one figure it is given once, however often it is found
    /// not to be in force.
    warned: [u64; 4],
    /// A report has been taken in.
    heard: bool,
}

impl Meter {
    /// Take in a report made at `at`: its figures (see [`Gauge::take`])
    /// and what it `told` of how the window is set on the session's
    /// machine, if it told anything. `asked` is what the session's own
    /// arguments ask for. Gives word when what is set turns out not to
    /// be in force, once for each figure.
    pub fn take(
        &mut self,
        at: Instant,
        share: Option<Share>,
        tokens: Option<u64>,
        size: Option<u64>,
        told: Option<Word>,
        asked: Option<Asked>,
    ) -> Option<Doubt> {
        // (Told nothing, what was told stands.)
        self.told = told.or(self.told);
        let claim = self.claim(asked);
        let beside = claim.and_then(|claim| self.beside(claim));
        let set = (claim.map(Claim::set), beside.map(|(tokens, _)| tokens));
        if set != self.set {
            // Set otherwise than it was (with `/autocompact`, say): the
            // reports gathered were of the window as it was set before,
            // and so is whatever they had to say against it.
            if set.0 != self.set.0 {
                // And those of the next moments may be yet. (Not where
                // only what the files hold beside a flag has changed:
                // if the session goes by that, it is because it was set
                // in the session, which goes by it from that moment.)
                self.refuted = None;
                self.held = self.heard.then(|| at + HOLD_OFF);
            }
            self.gauge.forget();
            self.against = Against::default();
            self.mistrusted = false;
            self.set = set;
        }
        self.heard = true;
        if self.held.is_some_and(|until| at < until) {
            // (Which model it is, a report says truly at any time.)
            self.gauge.take(None, None, size);
            return None;
        }
        self.held = None;
        let was = self.gauge;
        self.gauge.take(share, tokens, size);
        let Some(figure) = self.figure(claim) else {
            self.refuted = None;
            self.against = Against::default();
            return None;
        };
        // (What was shown of another figure was not shown of this one:
        // the same number cut down to another model's window, say.)
        self.refuted = self.refuted.filter(|refuted| *refuted == figure);
        self.weigh(was, share, tokens, figure);
        let enough = self.gauge.ready();
        let allowed = self.gauge.allows(figure);
        if self.refuted.is_some() {
            // Shown not to be in force, it is believed again only when
            // the reports have closed in on it: that they allow it among
            // much else, as a conversation that has hardly begun again
            // allows most things, brings nothing back.
            if enough && allowed && self.gauge.closed_in_on(figure) {
                self.refuted = None;
            }
            return None;
        }
        let out = if enough {
            !allowed
        } else {
            !self.mistrusted && self.against.reports >= 2
        };
        if !out {
            return None;
        }
        self.refuted = Some(figure);
        if self.warned.contains(&figure) {
            return None;
        }
        self.warned.rotate_right(1);
        self.warned[0] = figure;
        Some(Doubt {
            set: figure,
            origin: claim.map(Claim::words).unwrap_or_default(),
            shown: self.cap(asked),
        })
    }

    /// Note what the report just taken in, of `tokens` at `share`, says
    /// against `figure` by itself, and whether it hangs together with
    /// those before it: `was` is the gauge as it was before the report.
    fn weigh(&mut self, was: Gauge, share: Option<Share>, tokens: Option<u64>, figure: u64) {
        let now = self.gauge;
        if self.against.figure != figure {
            self.against = Against {
                figure,
                ..Against::default()
            };
        }
        if now == was {
            // (It said nothing: no figures, or none at all or a hundred
            // percent.)
            return;
        }
        if was.agreed > 0 && now.agreed <= 1 && now.size == was.size {
            // The gauge has dropped what it held: this report cannot be
            // of the window the earlier ones were of, or counts more
            // than the model holds.
            self.mistrusted = true;
        }
        if now.agreed <= 1 {
            // (Whatever was against the figure went with the reports
            // that said it.)
            self.against.reports = 0;
        }
        let Some(tokens) = tokens.filter(|_| now.agreed > 0) else {
            return;
        };
        let distinct = self.against.reports == 0 || self.against.last != tokens;
        if distinct && now.alone(share, Some(tokens)).clearly_excludes(figure) {
            self.against.reports = self.against.reports.saturating_add(1);
            self.against.last = tokens;
        }
    }

    /// What the window is set to, by what was told and what was asked.
    fn claim(&self, asked: Option<Asked>) -> Option<Claim> {
        Claim::of(self.told.map(|word| word.told), asked)
    }

    /// The figure a claim comes to: no more than the model's window,
    /// which is as far as Claude Code lets a window go, and with
    /// auto-compact off that window itself, once a report has said what
    /// it is.
    fn figure(&self, claim: Option<Claim>) -> Option<u64> {
        match claim? {
            Claim::Window(tokens, _) => Some(self.within(tokens)),
            Claim::Whole(_) => self.gauge.size,
        }
    }

    /// A number of tokens, cut down to the model's window if it is more.
    fn within(&self, tokens: u64) -> u64 {
        self.gauge.size.map_or(tokens, |size| tokens.min(size))
    }

    /// What the settings files hold for a session whose window is set by
    /// its flag: the figure as written, and where it is. Claude Code's
    /// `/autocompact` writes the window it is given to the user's
    /// settings and from then on leaves the flag out of account, for
    /// that session, so this is the first thing a session's window is
    /// likely to be once it is not what the flag said. The helper says
    /// it beside the flag's figure where it knows of the flag, and in
    /// its place where it does not.
    fn beside(&self, claim: Claim) -> Option<(u64, Origin)> {
        let word = self.told.filter(|_| claim.by_flag())?;
        let held = if word.told.origin().is_some_and(|o| o.place == Place::Flag) {
            word.unflagged?
        } else {
            word.told
        };
        match held {
            Told::Window(tokens, origin) => Some((tokens, origin)),
            _ => None,
        }
    }

    /// The figure to say in place of a flag's that is not in force, if
    /// the settings files hold one and the reports there are allow it.
    fn in_its_place(&self, claim: Claim) -> Option<(u64, Origin)> {
        let (tokens, origin) = self.beside(claim)?;
        let figure = self.within(tokens);
        (self.gauge.agreed > 0 && self.gauge.allows(figure)).then_some((figure, origin))
    }

    /// The cap to say beside the percentage, if one can be said honestly.
    ///
    /// What the window is set to, said as known, unless the reports have
    /// shown that not to be in force. Then, for a session whose flag it
    /// was, what the settings files hold in the flag's place, said as
    /// known too, if the reports allow it. And otherwise what the
    /// reports show (see [`Gauge::cap`]), which for a while may be
    /// nothing.
    pub fn cap(&self, asked: Option<Asked>) -> Option<Cap> {
        let claim = self.claim(asked);
        match (claim, self.figure(claim)) {
            (Some(claim), Some(figure)) if self.refuted == Some(figure) => self
                .in_its_place(claim)
                .map(|(figure, _)| Cap::Exact(figure))
                .or_else(|| self.gauge.cap()),
            (_, Some(figure)) => Some(Cap::Exact(figure)),
            (_, None) => self.gauge.cap(),
        }
    }

    /// For diagnostics: what the cap rests on. Where the window is set,
    /// if it is and that is in force (`settings: user`, `flag`); that it
    /// is set and not in force, after where the figure said in its place
    /// is from, if one is; or that it is worked out, with why nothing
    /// set is gone by where the session's machine has said.
    pub fn grounds(&self, asked: Option<Asked>) -> String {
        let claim = self.claim(asked);
        match (claim, self.figure(claim)) {
            (Some(claim), Some(figure)) if self.refuted == Some(figure) => {
                let unseated = format!(
                    "read: {} from {}; not in force",
                    words(figure),
                    claim.words()
                );
                match self.in_its_place(claim) {
                    Some((_, origin)) => format!("{}; {unseated}", origin.words()),
                    None => unseated,
                }
            }
            (Some(claim), _) => claim.words(),
            (None, _) => match (asked, self.told.map(|word| word.told)) {
                (Some(Asked::Auto), _) => format!("worked out: auto, {}", Origin::FLAG.words()),
                (_, Some(Told::Tuned(Some(origin)))) => {
                    format!("worked out: auto, {}", origin.words())
                }
                (_, Some(Told::Unknown(origin))) => {
                    format!("worked out: not known, {}", origin.words())
                }
                (_, Some(Told::Tuned(None))) => "worked out: nothing set".to_owned(),
                _ => "worked out".to_owned(),
            },
        }
    }

    /// For diagnostics: what the reports have said (see
    /// [`Gauge::describe`]).
    pub fn describe(&self) -> String {
        self.gauge.describe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::By;

    /// The ways a report's percentage may be made, by name.
    type Rounding = (&'static str, fn(f64) -> f64);
    const WHOLE: [Rounding; 3] = [
        ("nearest", |p| p.round()),
        ("cut short", |p| p.floor()),
        ("rounded up", |p| p.ceil()),
    ];
    const ROUNDINGS: [Rounding; 6] = [
        WHOLE[0],
        WHOLE[1],
        WHOLE[2],
        ("one decimal", |p| (p * 10.0).round() / 10.0),
        ("one decimal, cut short", |p| (p * 10.0).floor() / 10.0),
        ("two decimals", |p| (p * 100.0).round() / 100.0),
    ];

    /// A report as Claude Code would make it of a window of `window`
    /// tokens with `tokens` in it, in a model that holds `size`, the
    /// percentage rounded as `round` does.
    fn report(gauge: &mut Gauge, window: u64, tokens: u64, size: u64, round: fn(f64) -> f64) {
        let percent = round(tokens as f64 * 100.0 / window as f64);
        gauge.take(Share::read(percent), Some(tokens), Some(size));
    }

    /// Numbers that look like chance and are the same every time.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn within(&mut self, low: u64, high: u64) -> u64 {
            low + self.roll() % (high - low + 1)
        }
    }

    /// How far `said` is from `window`, as a share of `window`.
    fn off(said: u64, window: u64) -> f64 {
        (said as f64 - window as f64).abs() / window as f64
    }

    /// The furthest a figure can be from the true window and still be
    /// allowed by honest reports, the fullest of them of a conversation
    /// `fill` percent full: a whole percentage, however it was made, is
    /// within one of the truth, and so places the window within two parts
    /// in `fill` less two.
    fn slack(fill: f64) -> f64 {
        if fill > 2.0 {
            2.0 / (fill - 2.0)
        } else {
            f64::INFINITY
        }
    }

    #[test]
    fn a_window_asked_for_is_read_as_claude_code_reads_it() {
        // A number of tokens, or one with k or M after it.
        assert_eq!(asked("400k"), Some(400_000));
        assert_eq!(asked("150K"), Some(150_000));
        assert_eq!(asked("1m"), Some(1_000_000));
        assert_eq!(asked("1.5M"), Some(1_500_000));
        assert_eq!(asked(".5m"), Some(500_000));
        assert_eq!(asked("250000"), Some(250_000));
        assert_eq!(asked(" 400k "), Some(400_000));
        // A bare number from 100 to 1000 is that many thousand.
        assert_eq!(asked("200"), Some(200_000));
        assert_eq!(asked("100"), Some(100_000));
        assert_eq!(asked("1000"), Some(1_000_000));
        // It is read as leniently as the variable is: a sign, an
        // exponent, digits in groups, and whatever follows a number.
        for (lenient, tokens) in [
            ("+400k", 400_000),
            ("400kk", 400_000),
            ("400 k", 400_000),
            ("1e3k", 1_000_000),
            ("3e5", 300_000),
            ("300_000", 300_000),
            ("300,000", 300_000),
            ("1_000_000", 1_000_000),
            ("300000.7", 300_000),
            ("300000abc", 300_000),
            ("\u{feff}500k", 500_000),
            // A number from 100 to 1000 is thousands however it is
            // written out.
            ("1_000", 1_000_000),
            ("1e2", 100_000),
            ("300.7", 300_000),
            ("250 tokens", 250_000),
            // More than anything holds is as much as is ever meant.
            ("1e9", MOST),
            ("999999m", MOST),
            ("100000001", MOST),
        ] {
            assert_eq!(asked(lenient), Some(tokens), "{lenient:?}");
        }
        // Anything else is no number of tokens to go by: Claude Code's own
        // choice, a figure under the least it takes (which with the flag
        // is not made up to the least), or no figure at all.
        for none in [
            "auto",
            "default",
            "",
            "k",
            "m",
            ".",
            ".k",
            "99",
            "1001",
            "99999",
            "50k",
            "0.5k",
            "99.9999k",
            "0",
            "0k",
            "-5k",
            "12q",
            "5.",
            "1.2.3k",
            "0x10",
            "nan",
            "inf",
            "1e400",
            "\u{ff14}\u{ff10}\u{ff10}k",
        ] {
            assert_eq!(asked(none), None, "{none:?}");
        }
        // What the options panel offers reads as it always did.
        let offered: Vec<Option<Asked>> = crate::launcher::AUTOCOMPACTS
            .iter()
            .map(|choice| Asked::read(choice))
            .collect();
        let tokens = |tokens: u64| Some(Asked::Tokens(tokens));
        assert_eq!(
            offered,
            [
                None,
                Some(Asked::Auto),
                tokens(100_000),
                tokens(150_000),
                tokens(200_000),
                tokens(300_000),
                tokens(400_000),
                tokens(500_000),
                tokens(600_000),
                tokens(800_000),
                tokens(1_000_000),
            ]
        );
        // Among a session's arguments it is what follows the flag, the
        // last time the flag is said, and not after a `--`.
        let args = |list: &[&str]| -> Vec<String> { list.iter().map(|a| (*a).into()).collect() };
        assert_eq!(
            asked_in(&args(&["--model", "opus", "--autocompact", "400k"])),
            Some(Asked::Tokens(400_000))
        );
        assert_eq!(
            asked_in(&args(&["--autocompact", "400k", "--autocompact=150k"])),
            Some(Asked::Tokens(150_000))
        );
        assert_eq!(
            asked_in(&args(&["--autocompact", "200"])),
            Some(Asked::Tokens(200_000))
        );
        assert_eq!(asked_in(&args(&["--model", "400k", "--autocompact"])), None);
        assert_eq!(asked_in(&args(&["--", "--autocompact", "400k"])), None);
        assert_eq!(asked_in(&args(&["--autocompact", "50k"])), None);
        assert_eq!(asked_in(&[]), None);
        // Claude Code's own choice is no number, but it is asked for:
        // whatever is set elsewhere gives way to it as it would to one.
        for auto in ["auto", "AUTO", " Auto "] {
            assert_eq!(asked_in(&args(&["--autocompact", auto])), Some(Asked::Auto));
        }
        assert_eq!(
            asked_in(&args(&["--autocompact=400k", "--autocompact", "auto"])),
            Some(Asked::Auto)
        );
        assert_eq!(asked_in(&args(&["--autocompact", "automatic"])), None);
        // Any other option's last value is found the same way.
        let given = args(&[
            "--settings",
            "a.json",
            "--settings=b.json",
            "--",
            "--settings",
            "c",
        ]);
        assert_eq!(last_given(&given, "--settings"), Some("b.json"));
        assert_eq!(last_given(&given, "--setting"), None);
        assert_eq!(last_given(&given, "--model"), None);
    }

    #[test]
    fn a_window_set_in_the_environment_or_in_a_settings_file_is_read_as_claude_code_reads_it_there()
    {
        // The variable: a number of tokens, with or without k or M.
        assert_eq!(asked_of_env("250000"), Some(250_000));
        assert_eq!(asked_of_env("100000"), Some(100_000));
        assert_eq!(asked_of_env("400k"), Some(400_000));
        assert_eq!(asked_of_env("1M"), Some(1_000_000));
        assert_eq!(asked_of_env(" 1.5m "), Some(1_500_000));
        assert_eq!(asked_of_env(" 300000 "), Some(300_000));
        // With a letter, it is the number it begins with, so many times
        // over.
        for (lettered, tokens) in [
            (".5m", 500_000),
            ("+400k", 400_000),
            ("400 k", 400_000),
            ("0.25M", 250_000),
            ("1e3k", 1_000_000),
            ("250.0004k", 250_000),
        ] {
            assert_eq!(asked_of_env(lettered), Some(tokens), "{lettered:?}");
        }
        // Without, it is a whole number: written with an exponent, or in
        // groups of three, or else the digits it begins with, and what
        // comes after those is passed over.
        for (plain, tokens) in [
            ("3e5", 300_000),
            ("1E6", 1_000_000),
            ("1.5e5", 150_000),
            ("+2.e5", 200_000),
            (".3e6", 300_000),
            ("300_000", 300_000),
            ("300,000", 300_000),
            ("1 000 000", 1_000_000),
            ("1\u{a0}250\u{a0}000", 1_250_000),
            ("300000.7", 300_000),
            ("300000abc", 300_000),
            ("+300000", 300_000),
            ("250000 tokens", 250_000),
            ("250000e", 250_000),
            ("2500000_00", 2_500_000),
        ] {
            assert_eq!(asked_of_env(plain), Some(tokens), "{plain:?}");
        }
        // A bare number is never thousands there, and a figure under the
        // least is not refused: it is the least. (The flag's value is
        // not read so: there it is thousands, or nothing.)
        for (small, of_flag) in [
            ("100", Some(100_000)),
            ("200", Some(200_000)),
            ("1000", Some(1_000_000)),
            ("1", None),
            ("99999", None),
            ("50k", None),
            ("0.5k", None),
            ("1.2.3k", None),
            ("0.001m", None),
            ("9e4", None),
            ("3,00,000", None),
            ("99_999", None),
        ] {
            assert_eq!(asked_of_env(small), Some(LEAST_ASKED), "{small:?}");
            assert_eq!(asked(small), of_flag, "{small:?}");
        }
        // More than anything holds is as much as is ever meant; more
        // than can be counted is no number.
        assert_eq!(asked_of_env("900000000000"), Some(MOST));
        assert_eq!(asked_of_env("9007199254740991"), Some(MOST));
        assert_eq!(asked_of_env("99999999999999999999999999"), None);
        assert_eq!(asked_of_env("1e400"), None);
        // What comes to less than a token, or to no number, sets nothing.
        for none in [
            "0",
            "000",
            "0k",
            "0.0004k",
            "0.0006k",
            "1e-3",
            "1.5e0",
            "auto",
            "",
            " ",
            "k",
            "m",
            "-400k",
            "-300000",
            "-3e5",
            "abc300000",
            ".5",
            "e5",
        ] {
            assert_eq!(asked_of_env(none), None, "{none:?}");
            assert_eq!(asked(none), None, "{none:?}");
        }
        // A settings file: a whole number of tokens, no fewer than the
        // least; or, for one model, the one word.
        let written = |value: serde_json::Value| Asked::written(&value);
        assert_eq!(written(250_000.into()), Some(Asked::Tokens(250_000)));
        assert_eq!(written(100_000.into()), Some(Asked::Tokens(100_000)));
        assert_eq!(written(1e6.into()), Some(Asked::Tokens(1_000_000)));
        assert_eq!(written("auto".into()), Some(Asked::Auto));
        assert_eq!(super::written(&serde_json::json!(250_000)), Some(250_000));
        assert_eq!(super::written(&serde_json::json!("auto")), None);
        for none in [
            serde_json::json!(200),
            serde_json::json!(99_999),
            serde_json::json!(250_000.5),
            serde_json::json!(-250_000),
            serde_json::json!(MOST + 1),
            serde_json::json!("250000"),
            serde_json::json!("400k"),
            serde_json::json!("Auto"),
            serde_json::json!(null),
            serde_json::json!([250_000]),
        ] {
            assert_eq!(written(none.clone()), None, "{none}");
        }
    }

    #[test]
    fn a_cap_is_said_in_thousands_or_millions_and_one_worked_out_is_marked() {
        assert_eq!(words(500_000), "500k");
        assert_eq!(words(150_000), "150k");
        assert_eq!(words(1_000_000), "1M");
        assert_eq!(words(1_500_000), "1.5M");
        assert_eq!(words(1_048_576), "1.05M");
        assert_eq!(words(200_000), "200k");
        assert_eq!(words(999_600), "1M");
        assert_eq!(words(640), "640");
        assert_eq!(Cap::Exact(500_000).words(), "500k");
        assert_eq!(Cap::About(970_000).words(), "~970k");
        assert_eq!(Cap::About(1_200_000).words(), "~1.2M");
        assert_eq!(rounded(967_400.0, 2), 970_000);
        assert_eq!(rounded(104_900.0, 2), 100_000);
        assert_eq!(rounded(104_900.0, 3), 105_000);
        assert_eq!(rounded(1_234_000.0, 2), 1_200_000);
    }

    #[test]
    fn the_cap_of_a_session_started_with_a_number_is_that_number_at_once() {
        let flag = Some(Asked::Tokens(500_000));
        let meter = Meter::default();
        assert_eq!(meter.cap(flag), Some(Cap::Exact(500_000)));
        assert_eq!(meter.grounds(flag), "flag");
        // With no number asked for and nothing reported, none is said.
        assert_eq!(meter.cap(None), None);
        // And it stays that number while the reports are of it, however
        // they are rounded and however full the conversation gets.
        for (name, round) in ROUNDINGS {
            let mut meter = Meter::default();
            for tokens in (2_000..500_000).step_by(3_100) {
                let share = Share::read(round(tokens as f64 * 100.0 / 500_000.0));
                let doubt = meter.take(next(), share, Some(tokens), Some(1_000_000), None, flag);
                assert_eq!(doubt, None, "{name} at {tokens}");
                assert_eq!(
                    meter.cap(flag),
                    Some(Cap::Exact(500_000)),
                    "{name} at {tokens}"
                );
            }
        }
    }

    #[test]
    fn a_cap_asked_for_is_no_larger_than_the_models_window() {
        let (wide, narrow) = (Some(Asked::Tokens(800_000)), Some(Asked::Tokens(150_000)));
        let mut meter = Meter::default();
        meter.take(next(), None, None, Some(200_000), None, wide);
        assert_eq!(meter.cap(wide), Some(Cap::Exact(200_000)));
        assert_eq!(meter.cap(narrow), Some(Cap::Exact(150_000)));
        // A size that is no size changes nothing.
        meter.take(next(), None, None, Some(0), None, wide);
        assert_eq!(meter.cap(wide), Some(Cap::Exact(200_000)));
    }

    #[test]
    fn the_models_own_window_is_said_exactly_once_three_reports_agree_with_it() {
        // An ordinary session: the percentage is of the model's window,
        // which need not be a round number.
        for size in [200_000u64, 1_000_000, 1_048_576] {
            let at = |percent: u64| size / 100 * percent + 137;
            for (name, round) in WHOLE {
                let mut gauge = Gauge::default();
                report(&mut gauge, size, at(8), size, round);
                assert_eq!(gauge.cap(), None, "{size} {name}");
                // The same again is no second opinion, and nor are ones
                // hardly any fuller a third and a fourth.
                report(&mut gauge, size, at(8), size, round);
                report(&mut gauge, size, at(8) + 900, size, round);
                report(&mut gauge, size, at(9), size, round);
                assert_eq!(gauge.cap(), None, "{size} {name}");
                report(&mut gauge, size, at(10), size, round);
                assert_eq!(gauge.cap(), None, "{size} {name}");
                report(&mut gauge, size, at(11), size, round);
                assert_eq!(gauge.cap(), None, "{size} {name}");
                // Several points fuller, and a quarter: now it is
                // believed.
                report(&mut gauge, size, at(13), size, round);
                assert_eq!(gauge.cap(), Some(Cap::Exact(size)), "{size} {name}");
            }
            // And goes on being, to the end, however the percentages are
            // made.
            for (name, round) in ROUNDINGS {
                let mut gauge = Gauge::default();
                for percent in 3..100 {
                    report(&mut gauge, size, at(percent), size, round);
                    if percent >= 9 {
                        assert_eq!(gauge.cap(), Some(Cap::Exact(size)), "{size} {name}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_window_nobody_told_the_app_is_said_as_about_what_the_reports_close_in_on() {
        // (window, the model's, what is said in the end)
        for (window, size, said) in [
            (967_000u64, 1_000_000u64, 970_000u64),
            (500_000, 1_000_000, 500_000),
            (181_000, 200_000, 180_000),
            (400_000, 1_000_000, 400_000),
            // No figure of two is within reach of these: three.
            (104_900, 200_000, 105_000),
            (185_000, 200_000, 185_000),
        ] {
            for (name, round) in ROUNDINGS {
                let mut gauge = Gauge::default();
                let mut marked = 0;
                for tokens in (window / 50..window).step_by(window as usize / 300) {
                    report(&mut gauge, window, tokens, size, round);
                    match gauge.cap() {
                        None => {}
                        // Never said as if it were known.
                        Some(Cap::Exact(figure)) => {
                            assert_eq!(figure, size, "{window} {name} at {tokens}");
                        }
                        Some(Cap::About(figure)) => {
                            marked += 1;
                            assert!(off(figure, window) <= NEAR, "{window} {name}: {figure}");
                        }
                    }
                }
                assert_eq!(gauge.cap(), Some(Cap::About(said)), "{window} {name}");
                assert_eq!(gauge.cap().unwrap().words(), format!("~{}", words(said)));
                assert!(marked > 0);
            }
        }
    }

    #[test]
    fn a_window_is_never_called_by_a_round_figure_it_is_not() {
        // Windows a hair off a round figure, and a hair off the model's
        // own, at every step of a conversation's growth and whichever way
        // the percentages are made. The only figure ever said as known is
        // the model's window, and that only while the reports cannot tell
        // the two apart; any other is said as about what it is, and is
        // within reach of the truth.
        let hairs = [-0.02, -0.014, -0.005, -0.002, 0.002, 0.005, 0.014, 0.02];
        for figure in [150_000u64, 200_000, 500_000, 950_000, 1_000_000] {
            for size in [200_000u64, 1_000_000] {
                for hair in hairs {
                    let window = (figure as f64 * (1.0 + hair)) as u64;
                    if window > size {
                        continue;
                    }
                    for (name, round) in ROUNDINGS {
                        let mut gauge = Gauge::default();
                        let mut dice = Dice(figure ^ size ^ window);
                        let mut tokens = dice.within(3_000, 30_000);
                        while tokens < window {
                            report(&mut gauge, window, tokens, size, round);
                            let fill = tokens as f64 * 100.0 / window as f64;
                            let what = format!("{window} of {size}, {name}, at {tokens}");
                            match gauge.cap() {
                                None => {}
                                Some(Cap::Exact(said)) => {
                                    assert_eq!(said, size, "{what}");
                                    assert!(off(size, window) <= slack(fill), "{what}");
                                }
                                Some(Cap::About(said)) => {
                                    assert!(off(said, window) <= NEAR, "{what}: {said}");
                                }
                            }
                            tokens += dice.within(500, 9_000);
                        }
                        // By the end a window that is not the model's is
                        // not called by it, if the two are far enough
                        // apart for whole percentages to tell.
                        if off(size, window) > 0.03 {
                            assert!(
                                !matches!(gauge.cap(), Some(Cap::Exact(_))),
                                "{window} of {size}, {name}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn figures_that_are_not_what_they_are_taken_for_never_make_a_known_cap() {
        // Tokens that are not what the percentage is of: a count that
        // only ever grows while the conversation itself is compacted now
        // and then. Either the whole conversation is counted again each
        // turn, and no two reports hang together: nothing is ever said.
        // Or each turn's input is added to the last, and until the first
        // compaction the count is near enough the conversation's for the
        // reports to pass for those of a slightly larger window; once
        // the two have parted, nothing is said again. Nothing but the
        // model's own window is ever said as known, and a count larger
        // than the model holds is refused outright.
        for (name, round) in ROUNDINGS {
            for (window, size) in [
                (967_000u64, 1_000_000u64),
                (167_000, 200_000),
                (400_000, 1_000_000),
            ] {
                for seed in 1..=200u64 {
                    let mut dice = Dice(seed * 104_729);
                    let mut gauge = Gauge::default();
                    let mut held = dice.within(8_000, 40_000);
                    let mut counted = held;
                    let again = seed % 2 == 0;
                    for turn in 0..300 {
                        let percent = round(held as f64 * 100.0 / window as f64).min(100.0);
                        gauge.take(Share::read(percent), Some(counted), Some(size));
                        let what = format!("{name} {window} seed {seed} turn {turn}");
                        let said = gauge.cap();
                        if let Some(Cap::Exact(figure)) = said {
                            assert_eq!(figure, size, "{what}");
                        }
                        let parted = counted as f64 > held as f64 * 1.25;
                        if (again && turn > 0) || parted || counted > size {
                            assert_eq!(said, None, "{what}");
                        }
                        let step = dice.within(300, 6_000);
                        held += step;
                        counted += if again {
                            held
                        } else {
                            step + dice.within(0, 400)
                        };
                        if held > window * 95 / 100 {
                            held = dice.within(20_000, 60_000);
                        }
                    }
                }
            }
        }
        // A count out by a fixed share is, as far as anyone can tell, a
        // true count of a window that much larger or smaller. What is
        // said of it is true of that window, and marked as worked out
        // unless that window is the model's own.
        for (name, round) in ROUNDINGS {
            for share in [0.90, 0.95, 0.967, 0.98, 1.02, 1.034, 1.05, 1.10] {
                let (window, size) = (967_000u64, 1_000_000u64);
                let seeming = (window as f64 * share) as u64;
                for seed in 1..=20u64 {
                    let mut dice = Dice(seed * 31);
                    let mut gauge = Gauge::default();
                    let mut held = dice.within(8_000, 40_000);
                    while held < window {
                        let percent = round(held as f64 * 100.0 / window as f64);
                        let counted = (held as f64 * share) as u64;
                        gauge.take(Share::read(percent), Some(counted), Some(size));
                        let what = format!("{name} x{share} seed {seed} at {held}");
                        let fill = held as f64 * 100.0 / window as f64;
                        match gauge.cap() {
                            None => {}
                            Some(Cap::Exact(figure)) => {
                                assert_eq!(figure, size, "{what}");
                                assert!(off(size, seeming) <= slack(fill) + 0.001, "{what}");
                            }
                            // (A hair more than of a true count: the
                            // count itself was cut to a whole number.)
                            Some(Cap::About(figure)) if seeming <= size => {
                                assert!(off(figure, seeming) <= NEAR + 0.001, "{what}: {figure}");
                            }
                            // A count too large to be of any window the
                            // model could have is of none: what is made
                            // of it is at least not said as known.
                            Some(Cap::About(_)) => {}
                        }
                        held += dice.within(300, 9_000);
                    }
                }
            }
        }
    }

    #[test]
    fn whatever_honest_reports_say_a_known_cap_is_the_number_asked_for_or_the_models_window() {
        // Conversations of every shape: any window, in a model of any
        // size, percentages made any way, growing by fits and starts and
        // compacted now and then, with and without a number asked for
        // (the true one, or another). What holds of every report of every
        // one of them:
        //   a cap said as known is the number asked for or the model's
        //   window, and nothing else;
        //   a number asked for that is the true one is said from the
        //   first report to the last;
        //   one that is not, and the model's window when it is not the
        //   cap, are said only while the reports cannot tell them from
        //   the truth;
        //   a cap said as worked out is within two parts in a hundred of
        //   the truth.
        let mut dice = Dice(0x5eed_cafe_f00d);
        let (mut known, mut about, mut silent) = (0u32, 0u32, 0u32);
        for _ in 0..3000 {
            let size = [200_000u64, 500_000, 1_000_000, 1_048_576][dice.within(0, 3) as usize];
            let window = match dice.within(0, 3) {
                0 => size,
                1 => dice.within(100, size / 1000) * 1000,
                _ => dice.within(100_000, size),
            };
            let asked = match dice.within(0, 3) {
                0 => Some(window),
                1 => Some(dice.within(100, 1000) * 1000),
                _ => None,
            };
            let flag = asked.map(|asked| asked.min(size));
            let (name, round) = ROUNDINGS[dice.within(0, ROUNDINGS.len() as u64 - 1) as usize];
            let mut meter = Meter::default();
            let asked = asked.map(Asked::Tokens);
            let mut tokens = dice.within(1_000, 40_000);
            let mut fullest = 0.0f64;
            let mut sizes: Vec<u64> = Vec::new();
            for _ in 0..dice.within(5, 400) {
                let fill = tokens as f64 * 100.0 / window as f64;
                let percent = round(fill);
                meter.take(
                    next(),
                    Share::read(percent),
                    Some(tokens),
                    Some(size),
                    None,
                    asked,
                );
                // (A report of none or of a hundred says nothing.)
                if percent > 0.0 && percent < 100.0 {
                    fullest = fullest.max(fill);
                    if !sizes.contains(&tokens) && sizes.len() < 2 {
                        sizes.push(tokens);
                    }
                }
                let what = format!("{window} of {size}, asked {asked:?}, {name}, at {tokens}");
                let said = meter.cap(asked);
                if flag == Some(window) {
                    assert_eq!(said, Some(Cap::Exact(window)), "{what}");
                }
                match said {
                    None => silent += 1,
                    Some(Cap::Exact(figure)) => {
                        known += 1;
                        assert!(flag == Some(figure) || figure == size, "{what}: {figure}");
                        // (A number asked for stands until a report
                        // rules it out.)
                        if flag != Some(figure) {
                            assert!(off(figure, window) <= slack(fullest), "{what}: {figure}");
                        }
                    }
                    Some(Cap::About(figure)) => {
                        about += 1;
                        assert!(off(figure, window) <= NEAR, "{what}: {figure}");
                    }
                }
                // A turn, a long one, or a compaction.
                tokens = match dice.within(0, 19) {
                    0 => dice.within(1_000, 60_000).min(window - 1),
                    1 => tokens + dice.within(10_000, 80_000),
                    2 => tokens,
                    _ => tokens + dice.within(200, 9_000),
                };
                if tokens >= window {
                    tokens = dice.within(10_000, 60_000).min(window - 1);
                }
            }
        }
        // (And all three were met with often: this is no test of nothing.)
        assert!(known > 10_000 && about > 10_000 && silent > 10_000);
    }

    #[test]
    fn the_ways_whole_percentages_are_not_made_are_ruled_out_by_the_reports() {
        // Whichever way they are made, a conversation's growth leaves
        // only that way standing.
        for (at, (name, round)) in WHOLE.into_iter().enumerate() {
            let mut gauge = Gauge::default();
            for tokens in (20_000..280_000).step_by(3_700) {
                report(&mut gauge, 300_000, tokens, 1_000_000, round);
            }
            let standing: Vec<usize> = (0..WAYS)
                .filter(|way| gauge.ranges[*way].is_some())
                .collect();
            assert_eq!(standing, [at], "{name}");
            assert_eq!(gauge.cap(), Some(Cap::About(300_000)), "{name}");
        }
    }

    #[test]
    fn a_cap_once_known_is_kept_until_the_figures_contradict_it() {
        let mut gauge = Gauge::default();
        for tokens in (70_000..=180_000).step_by(3_700) {
            report(&mut gauge, 400_000, tokens, 1_000_000, f64::round);
        }
        assert_eq!(gauge.cap(), Some(Cap::About(400_000)));
        // Reports with nothing to go on change nothing: none yet after a
        // compaction, a percentage alone from an older helper.
        gauge.take(None, Some(0), None);
        gauge.take(Share::read(0.0), Some(0), Some(1_000_000));
        gauge.take(Share::read(3.0), None, None);
        assert_eq!(gauge.cap(), Some(Cap::About(400_000)));
        // A small conversation again says little, and takes nothing away.
        report(&mut gauge, 400_000, 9_000, 1_000_000, f64::round);
        assert_eq!(gauge.cap(), Some(Cap::About(400_000)));
        // The window was changed in the session: the old cap goes at once,
        // and the new one is said when the figures have closed in on it.
        report(&mut gauge, 200_000, 90_000, 1_000_000, f64::round);
        assert_eq!(gauge.cap(), None);
        for tokens in (90_000..=150_000).step_by(2_100) {
            report(&mut gauge, 200_000, tokens, 1_000_000, f64::round);
        }
        assert_eq!(gauge.cap(), Some(Cap::About(200_000)));
        // Another model: what was known was of the last one's window.
        report(&mut gauge, 200_000, 151_000, 200_000, f64::round);
        assert_eq!(gauge.cap(), None);
    }

    #[test]
    fn figures_out_of_bounds_are_not_taken_in() {
        assert_eq!(Share::read(f64::NAN), None);
        assert_eq!(Share::read(-1.0), None);
        assert_eq!(Share::read(100.5), None);
        let mut gauge = Gauge::default();
        gauge.take(Share::read(40.0), Some(MOST + 1), Some(MOST + 1));
        assert_eq!(gauge, Gauge::default());
        // A hundred percent is where the figure stops, and says nothing.
        gauge.take(Share::read(100.0), Some(480_000), None);
        assert_eq!(gauge.cap(), None);
        // More tokens than the model holds are not the conversation's:
        // the report is refused, and what went before it with it.
        let mut gauge = Gauge::default();
        for tokens in [60_000, 64_000, 76_000] {
            report(&mut gauge, 200_000, tokens, 200_000, f64::round);
        }
        assert_eq!(gauge.cap(), Some(Cap::Exact(200_000)));
        gauge.take(Share::read(61.0), Some(200_001), Some(200_000));
        assert_eq!(gauge.cap(), None);
        assert_eq!(gauge.describe(), "nothing reported");
    }

    thread_local! {
        /// When a test's last report was made.
        static CLOCK: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    }

    /// When a test's next report is made: well after the last, so that
    /// none is within [`HOLD_OFF`] of a change but the one that tells of
    /// it. (A test of that time itself says when its reports are made.)
    fn next() -> Instant {
        CLOCK.with(|clock| {
            let at = clock.get().unwrap_or_else(Instant::now) + HOLD_OFF * 2;
            clock.set(Some(at));
            at
        })
    }

    /// Where a window was found set, for a test.
    fn found(place: Place, by: By) -> Origin {
        Origin { place, by }
    }

    const USER: Origin = Origin {
        place: Place::User,
        by: By::Itself,
    };

    /// The percentage Claude Code reports of `tokens` in a window of
    /// `window`.
    fn share(window: u64, tokens: u64) -> Option<Share> {
        Share::read((tokens as f64 * 100.0 / window as f64).round().min(100.0))
    }

    /// A report as Claude Code makes it of a window of `window` tokens
    /// with `tokens` in it, in a model that holds `size`, taken in by a
    /// meter along with what the session's machine `told` and what its
    /// arguments `asked`.
    fn tell(
        meter: &mut Meter,
        (window, tokens, size): (u64, u64, u64),
        told: Option<Told>,
        asked: Option<Asked>,
    ) -> Option<Doubt> {
        meter.take(
            next(),
            share(window, tokens),
            Some(tokens),
            Some(size),
            told.map(Word::from),
            asked,
        )
    }

    #[test]
    fn a_window_found_set_is_said_at_once_and_exactly_as_one_asked_for_is() {
        let set = Some(Told::Window(500_000, USER));
        let mut meter = Meter::default();
        assert_eq!(meter.cap(None), None);
        // From the first report that tells of it.
        assert_eq!(
            tell(&mut meter, (500_000, 185_000, 1_000_000), set, None),
            None
        );
        assert_eq!(meter.cap(None), Some(Cap::Exact(500_000)));
        assert_eq!(meter.cap(None).unwrap().words(), "500k");
        assert_eq!(meter.grounds(None), "settings: user");
        // And for as long as the reports are of it, however full the
        // conversation gets and however often it is compacted.
        for round in 0..3 {
            for tokens in (2_000 + round * 700..500_000).step_by(3_100) {
                let doubt = tell(&mut meter, (500_000, tokens, 1_000_000), set, None);
                assert_eq!(doubt, None, "at {tokens}");
                assert_eq!(meter.cap(None), Some(Cap::Exact(500_000)), "at {tokens}");
            }
        }
        // It is no larger than the model's window, which is as far as
        // Claude Code lets it go, once a report has said what that is.
        let wide = Some(Told::Window(2_000_000, USER));
        let mut meter = Meter::default();
        meter.take(next(), None, None, None, wide.map(Word::from), None);
        assert_eq!(meter.cap(None), Some(Cap::Exact(2_000_000)));
        meter.take(
            next(),
            None,
            None,
            Some(1_000_000),
            wide.map(Word::from),
            None,
        );
        assert_eq!(meter.cap(None), Some(Cap::Exact(1_000_000)));
        for tokens in (20_000..900_000).step_by(17_000) {
            tell(&mut meter, (1_000_000, tokens, 1_000_000), wide, None);
            assert_eq!(meter.cap(None), Some(Cap::Exact(1_000_000)), "at {tokens}");
        }
        assert_eq!(meter.grounds(None), "settings: user");
        // Another model, another window to be no larger than.
        tell(&mut meter, (200_000, 90_000, 200_000), wide, None);
        assert_eq!(meter.cap(None), Some(Cap::Exact(200_000)));
    }

    #[test]
    fn between_what_was_asked_and_what_was_found_claude_codes_order_decides() {
        let report = (400_000, 120_000, 1_000_000);
        let said = |told: Option<Told>, asked: Option<Asked>| {
            let mut meter = Meter::default();
            tell(&mut meter, report, told, asked);
            (
                meter.cap(asked).map(Cap::words).unwrap_or_default(),
                meter.grounds(asked),
            )
        };
        let own = |words: &str, grounds: &str| (words.to_owned(), grounds.to_owned());
        let flag = Some(Asked::Tokens(400_000));
        let user = Some(Told::Window(400_000, USER));
        // The flag alone, as ever; and what was found, where no flag is.
        assert_eq!(said(None, flag), own("400k", "flag"));
        assert_eq!(said(user, None), own("400k", "settings: user"));
        let by_model = Told::Window(400_000, found(Place::Project, By::Model));
        assert_eq!(
            said(Some(by_model), None),
            own("400k", "settings: project, model")
        );
        // The flag comes before any settings file, whether or not the
        // helper that read the files knew of the flag.
        let other = Some(Told::Window(900_000, USER));
        assert_eq!(said(other, flag), own("400k", "flag"));
        let managed = Told::Window(900_000, found(Place::Managed, By::Itself));
        assert_eq!(said(Some(managed), flag), own("400k", "flag"));
        assert_eq!(
            said(Some(Told::Window(400_000, Origin::FLAG)), flag),
            own("400k", "flag")
        );
        // The environment comes before the flag.
        let report = (300_000, 120_000, 1_000_000);
        let said = |told: Option<Told>, asked: Option<Asked>| {
            let mut meter = Meter::default();
            tell(&mut meter, report, told, asked);
            (
                meter.cap(asked).map(Cap::words).unwrap_or_default(),
                meter.grounds(asked),
            )
        };
        let env = Told::Window(300_000, found(Place::Env, By::Itself));
        assert_eq!(said(Some(env), flag), own("300k", "env"));
        // With auto-compact off no window counts: the percentage is of
        // all the model holds, which the first report gives.
        let report = (1_000_000, 120_000, 1_000_000);
        let said = |told: Option<Told>, asked: Option<Asked>| {
            let mut meter = Meter::default();
            tell(&mut meter, report, told, asked);
            (
                meter.cap(asked).map(Cap::words).unwrap_or_default(),
                meter.grounds(asked),
            )
        };
        let off = Told::Off(found(Place::Env, By::Itself));
        assert_eq!(said(Some(off), flag), own("1M", "auto-compact off, env"));
        let off = Told::Off(found(Place::Global, By::Itself));
        assert_eq!(
            said(Some(off), flag),
            own("1M", "auto-compact off, .claude.json")
        );
        let off = Told::Off(USER);
        assert_eq!(
            said(Some(off), None),
            own("1M", "auto-compact off, settings: user")
        );
        let mut meter = Meter::default();
        let word = Some(Word::from(off));
        meter.take(next(), Share::read(12.0), Some(120_000), None, word, None);
        assert_eq!(meter.cap(None), None);
        assert_eq!(meter.grounds(None), "auto-compact off, settings: user");
        // Claude Code's own choice, asked for or left to it, is no
        // figure: the cap is then worked out, and until it has been,
        // nothing is said.
        let auto = Some(Asked::Auto);
        assert_eq!(said(user, auto), own("", "worked out: auto, flag"));
        assert_eq!(said(None, auto), own("", "worked out: auto, flag"));
        let tuned = Told::Tuned(Some(found(Place::User, By::Model)));
        assert_eq!(
            said(Some(tuned), None),
            own("", "worked out: auto, settings: user, model")
        );
        assert_eq!(
            said(Some(Told::Tuned(None)), None),
            own("", "worked out: nothing set")
        );
        // Nor is there a figure where a file sets windows in a way that
        // could not be made out; but the flag, which comes before every
        // file, is not put in doubt by it.
        let unsure = Told::Unknown(found(Place::Project, By::Model));
        assert_eq!(
            said(Some(unsure), None),
            own("", "worked out: not known, settings: project, model")
        );
        let flag = Some(Asked::Tokens(1_000_000));
        assert_eq!(said(Some(unsure), flag), own("1M", "flag"));
        assert_eq!(said(Some(Told::Tuned(None)), flag), own("1M", "flag"));
        // And a session that tells nothing (its helper is from before
        // the telling) is as it always was.
        assert_eq!(said(None, None), own("", "worked out"));
    }

    #[test]
    fn what_is_set_gives_way_to_two_reports_that_agree_and_cannot_be_of_it() {
        // Set to 500k, and the reports are of a window of 300k. Half of
        // 300k is no half of 500k, however the percentage was made. But
        // one report may be of anything, and the figure stands on it.
        let set = Some(Told::Window(500_000, USER));
        let size = 1_000_000;
        let mut meter = Meter::default();
        assert_eq!(tell(&mut meter, (300_000, 150_000, size), set, None), None);
        assert_eq!(meter.cap(None), Some(Cap::Exact(500_000)));
        // Nor does the same report made again add anything to itself:
        // a session that is doing nothing says nothing new.
        for _ in 0..3 {
            assert_eq!(tell(&mut meter, (300_000, 150_000, size), set, None), None);
            assert_eq!(meter.cap(None), Some(Cap::Exact(500_000)));
        }
        // A second that hangs together with the first, and can no more
        // be of 500k, is enough. It is said why, and no figure is said
        // in its place that the reports have not earned.
        let doubt = tell(&mut meter, (300_000, 153_000, size), set, None).unwrap();
        assert_eq!(
            doubt,
            Doubt {
                set: 500_000,
                origin: "settings: user".into(),
                shown: None,
            }
        );
        assert_eq!(
            doubt.words(),
            "a window of 500k is set (settings: user) and is not in force: \
             the reports are of another"
        );
        assert_eq!(meter.cap(None), None);
        assert_eq!(
            meter.grounds(None),
            "read: 500k from settings: user; not in force"
        );
        // Said once. The percentage stands alone until the reports are
        // enough to go on by the rule for any session, and then the cap
        // is what they show.
        for tokens in [150_000, 153_000, 156_000, 162_000] {
            assert_eq!(tell(&mut meter, (300_000, tokens, size), set, None), None);
            assert_eq!(meter.cap(None), None, "at {tokens}");
        }
        for tokens in (190_000..=250_000).step_by(1_900) {
            assert_eq!(tell(&mut meter, (300_000, tokens, size), set, None), None);
            assert_eq!(meter.cap(None), Some(Cap::About(300_000)));
        }
        assert_eq!(
            meter.grounds(None),
            "read: 500k from settings: user; not in force"
        );
        // A report that fits nothing before it (the conversation was
        // compacted between its two figures being taken, say) has the
        // reports gathered again. That does not bring back what they
        // showed not to be in force: until there are enough again, no
        // figure is said, as for a session with nothing set.
        meter.take(
            next(),
            Share::read(38.0),
            Some(21_000),
            Some(size),
            set.map(Word::from),
            None,
        );
        assert_eq!(meter.cap(None), None);
        assert_eq!(
            meter.grounds(None),
            "read: 500k from settings: user; not in force"
        );
        // Nor do reports of a conversation that has hardly begun again,
        // which allow 500k among much else.
        for tokens in (4_000..40_000).step_by(1_500) {
            assert_eq!(tell(&mut meter, (300_000, tokens, size), set, None), None);
            assert_ne!(meter.cap(None), Some(Cap::Exact(500_000)), "at {tokens}");
        }
        for tokens in (40_000..250_000).step_by(4_100) {
            assert_eq!(tell(&mut meter, (300_000, tokens, size), set, None), None);
            assert_ne!(meter.cap(None), Some(Cap::Exact(500_000)), "at {tokens}");
        }
        assert_eq!(meter.cap(None), Some(Cap::About(300_000)));
        // A conversation taken up again past the figure that is set:
        // more in it than that window could hold, and well short of
        // full.
        let small = Some(Told::Window(300_000, USER));
        let mut meter = Meter::default();
        assert_eq!(
            tell(&mut meter, (1_000_000, 450_000, size), small, None),
            None
        );
        let doubt = tell(&mut meter, (1_000_000, 452_000, size), small, None);
        assert_eq!(doubt.map(|doubt| doubt.set), Some(300_000));
        assert_eq!(meter.cap(None), None);
        // A large one that grows slowly, which is a long time giving
        // the reports enough to go on: all the same, from the second.
        let mut meter = Meter::default();
        let mut doubts = Vec::new();
        for tokens in (400_000..440_000).step_by(2_000) {
            doubts.extend(tell(&mut meter, (1_000_000, tokens, size), set, None));
            let said = (tokens == 400_000).then_some(Cap::Exact(500_000));
            assert_eq!(meter.cap(None), said, "at {tokens}");
        }
        assert_eq!(doubts.len(), 1);
        // With auto-compact found off, the same: the model's window is
        // what is set, and gives way to reports of a smaller one.
        let off = Some(Told::Off(found(Place::Env, By::Itself)));
        let mut meter = Meter::default();
        let mut doubts = Vec::new();
        for tokens in (20_000..380_000).step_by(6_300) {
            doubts.extend(tell(&mut meter, (400_000, tokens, size), off, None));
            let whole = meter.cap(None) == Some(Cap::Exact(size));
            assert_eq!(whole, tokens == 20_000, "at {tokens}");
        }
        assert_eq!(doubts.len(), 1);
        assert_eq!(doubts[0].set, 1_000_000);
        assert_eq!(doubts[0].origin, "auto-compact off, env");
        assert_eq!(meter.cap(None), Some(Cap::About(400_000)));
        assert_eq!(
            meter.grounds(None),
            "read: 1M from auto-compact off, env; not in force"
        );
        // And so does a number asked for with the flag.
        let flag = Some(Asked::Tokens(500_000));
        let mut meter = Meter::default();
        let mut doubts = Vec::new();
        for tokens in (20_000..280_000).step_by(6_300) {
            doubts.extend(tell(&mut meter, (300_000, tokens, size), None, flag));
        }
        assert_eq!(doubts.len(), 1);
        assert_eq!(doubts[0].origin, "flag");
        assert_eq!(meter.cap(flag), Some(Cap::About(300_000)));
        assert_eq!(meter.grounds(flag), "read: 500k from flag; not in force");
    }

    #[test]
    fn a_figure_the_first_reports_all_but_allow_waits_for_reports_enough_to_go_on() {
        // Set to 310k, with 300k in force. Half way through, a report
        // puts the window between 294k and 306k: 310k is outside that,
        // but not by a clear margin, and a report is not weighed to a
        // hair. Nor are a few alike.
        let set = Some(Told::Window(310_000, USER));
        let size = 1_000_000;
        let mut meter = Meter::default();
        for tokens in [150_000, 153_000, 156_000, 162_000] {
            assert_eq!(tell(&mut meter, (300_000, tokens, size), set, None), None);
            assert_eq!(meter.cap(None), Some(Cap::Exact(310_000)), "at {tokens}");
        }
        // Reports that are enough to go on are taken at their word.
        let doubt = tell(&mut meter, (300_000, 190_000, size), set, None).unwrap();
        assert_eq!(doubt.shown, Some(Cap::About(300_000)));
        assert_eq!(
            doubt.words(),
            "a window of 310k is set (settings: user) and is not in force: \
             the reports are of ~300k"
        );
        assert_eq!(meter.cap(None), Some(Cap::About(300_000)));
        // A conversation that has hardly begun allows most things: a
        // false figure stands until there is something to show for it.
        let set = Some(Told::Window(500_000, USER));
        let mut meter = Meter::default();
        for tokens in [5_000, 60_000] {
            assert_eq!(tell(&mut meter, (400_000, tokens, size), set, None), None);
            assert_eq!(meter.cap(None), Some(Cap::Exact(500_000)), "at {tokens}");
        }
        assert!(tell(&mut meter, (400_000, 64_000, size), set, None).is_some());
        assert_eq!(meter.cap(None), None);
    }

    #[test]
    fn a_report_whose_figures_do_not_belong_together_costs_a_true_figure_nothing() {
        // Started with 500k, which is in force. Then a report whose
        // percentage is of one moment and whose tokens are of another
        // (the conversation was compacted between the two being taken,
        // say): on its own it cannot be of 500k. Nor can it be of the
        // window the reports before it were of, or of the one the
        // reports after it are of: it stands alone, and the figure
        // stands.
        let flag = Some(Asked::Tokens(500_000));
        let size = 1_000_000;
        let odd = |meter: &mut Meter| {
            meter.take(
                next(),
                Share::read(38.0),
                Some(21_000),
                Some(size),
                None,
                flag,
            )
        };
        let mut meter = Meter::default();
        for tokens in [180_000, 190_000] {
            assert_eq!(tell(&mut meter, (500_000, tokens, size), None, flag), None);
        }
        assert_eq!(odd(&mut meter), None);
        assert_eq!(meter.cap(flag), Some(Cap::Exact(500_000)));
        for tokens in (24_000..480_000).step_by(5_300) {
            assert_eq!(tell(&mut meter, (500_000, tokens, size), None, flag), None);
            assert_eq!(meter.cap(flag), Some(Cap::Exact(500_000)), "at {tokens}");
        }
        assert_eq!(meter.grounds(flag), "flag");
        // The same where it is the first a session makes.
        let mut meter = Meter::default();
        assert_eq!(odd(&mut meter), None);
        for tokens in (24_000..480_000).step_by(5_300) {
            assert_eq!(tell(&mut meter, (500_000, tokens, size), None, flag), None);
            assert_eq!(meter.cap(flag), Some(Cap::Exact(500_000)), "at {tokens}");
        }
        // A false figure is not kept by such a report for good. Reports
        // that have contradicted one another are believed against it
        // once they are enough to go on by themselves, as they would be
        // had nothing been set.
        let mut meter = Meter::default();
        assert_eq!(tell(&mut meter, (300_000, 150_000, size), None, flag), None);
        assert_eq!(odd(&mut meter), None);
        let mut doubts = Vec::new();
        for tokens in [150_000, 153_000, 156_000] {
            doubts.extend(tell(&mut meter, (300_000, tokens, size), None, flag));
            assert_eq!(meter.cap(flag), Some(Cap::Exact(500_000)), "at {tokens}");
        }
        for tokens in (160_000..250_000).step_by(6_300) {
            doubts.extend(tell(&mut meter, (300_000, tokens, size), None, flag));
        }
        assert_eq!(doubts.len(), 1);
        assert_eq!(meter.cap(flag), Some(Cap::About(300_000)));
    }

    #[test]
    fn a_count_that_only_grows_does_not_unseat_a_figure_that_is_in_force() {
        // An older Claude Code (which can be what runs on another Mac)
        // gives as the conversation's tokens all that the session has
        // sent, turn upon turn: a count that only grows, beside a
        // percentage that is the conversation's. Such reports do not
        // hang together, and say nothing of the window: a figure that is
        // in force stands on them, as it did when only reports enough
        // to go on could unseat one.
        let size = 1_000_000;
        let flag = Some(Asked::Tokens(500_000));
        for (told, asked) in [
            (None, flag),
            (Some(Told::Window(500_000, Origin::FLAG)), flag),
            (Some(Told::Window(500_000, USER)), None),
        ] {
            let mut meter = Meter::default();
            let (mut held, mut counted) = (20_000u64, 0u64);
            for turn in 0..60 {
                counted += held;
                let doubt = meter.take(
                    next(),
                    share(500_000, held),
                    Some(counted),
                    Some(size),
                    told.map(Word::from),
                    asked,
                );
                assert_eq!(doubt, None, "turn {turn}");
                assert_eq!(meter.cap(asked), Some(Cap::Exact(500_000)), "turn {turn}");
                held += 6_000;
            }
        }
    }

    #[test]
    fn after_the_window_is_set_otherwise_its_reports_are_not_weighed_until_claude_code_has_taken_that_up()
     {
        // Set to 500k and gone by. Then 300k is written to the file, by
        // hand or with `/autocompact` in another session. The helper
        // tells of it at once; Claude Code takes it up a second and a
        // half later, and reports of the old window until then.
        let size = 1_000_000;
        let start = Instant::now();
        let (before, after) = (
            Some(Told::Window(500_000, USER)),
            Some(Told::Window(300_000, USER)),
        );
        let report =
            |meter: &mut Meter, millis: u64, window: u64, tokens: u64, told: Option<Told>| {
                meter.take(
                    start + Duration::from_millis(millis),
                    share(window, tokens),
                    Some(tokens),
                    Some(size),
                    told.map(Word::from),
                    None,
                )
            };
        let mut meter = Meter::default();
        for step in 0..10 {
            let tokens = 100_000 + step * 2_000;
            assert_eq!(
                report(&mut meter, step * 300, 500_000, tokens, before),
                None
            );
            assert_eq!(meter.cap(None), Some(Cap::Exact(500_000)));
        }
        // The new figure is said from the first word of it, and the
        // reports still of the old window are held against nothing:
        // none of them is so much as taken in.
        for step in 10..15 {
            let tokens = 100_000 + step * 2_000;
            assert_eq!(report(&mut meter, step * 300, 500_000, tokens, after), None);
            assert_eq!(meter.cap(None), Some(Cap::Exact(300_000)), "step {step}");
            assert_eq!(meter.describe(), "nothing reported");
        }
        for step in 15..80 {
            let tokens = 100_000 + step * 2_000;
            assert_eq!(report(&mut meter, step * 300, 300_000, tokens, after), None);
            assert_eq!(meter.cap(None), Some(Cap::Exact(300_000)), "step {step}");
        }
        // That moment is by the clock, not by the reports: however many
        // are made in it, and however few.
        let mut meter = Meter::default();
        assert_eq!(report(&mut meter, 0, 500_000, 100_000, before), None);
        for millis in 1..=1_500 {
            let tokens = 100_000 + millis;
            assert_eq!(report(&mut meter, millis, 500_000, tokens, after), None);
            assert_eq!(meter.cap(None), Some(Cap::Exact(300_000)));
        }
        for millis in [60_000, 120_000, 180_000] {
            let tokens = 100_000 + millis / 10;
            assert_eq!(report(&mut meter, millis, 300_000, tokens, after), None);
            assert_eq!(meter.cap(None), Some(Cap::Exact(300_000)));
        }
        // And it shelters no figure for good. One newly set that is
        // still not what the reports are of when the moment is past
        // gives way as any other does.
        let mut meter = Meter::default();
        assert_eq!(report(&mut meter, 0, 500_000, 100_000, before), None);
        let told_at = 300;
        let mut doubts = Vec::new();
        for step in 1..=20 {
            let (millis, tokens) = (step * 300, 100_000 + step * 2_000);
            let doubt = report(&mut meter, millis, 500_000, tokens, after);
            // (Held off, and then one report, which is not enough.)
            let stands =
                Duration::from_millis(millis - told_at) < HOLD_OFF + Duration::from_millis(300);
            let said = stands.then_some(Cap::Exact(300_000));
            assert_eq!(meter.cap(None), said, "step {step}");
            assert_eq!(doubt.is_some(), !stands && doubts.is_empty(), "step {step}");
            doubts.extend(doubt);
        }
        assert_eq!(doubts.len(), 1);
        assert_eq!(doubts[0].set, 300_000);
    }

    #[test]
    fn a_figure_given_up_stays_given_up_and_word_of_it_is_given_once() {
        // Set to 500k with 300k in force, and given up on two reports.
        let size = 1_000_000;
        let set = Some(Told::Window(500_000, USER));
        let mut meter = Meter::default();
        let mut doubts = Vec::new();
        for tokens in [150_000, 153_000] {
            doubts.extend(tell(&mut meter, (300_000, tokens, size), set, None));
        }
        assert_eq!(meter.cap(None), None);
        // The reports are gathered again, after one that fits nothing,
        // and those of a conversation that has hardly begun allow 500k
        // among much else. It is not said again on that account, to be
        // given up again and word given of it again.
        let odd = Share::read(38.0);
        doubts.extend(meter.take(next(), odd, Some(21_000), Some(size), None, None));
        for round in 0..3 {
            for tokens in (4_000 + round * 500..290_000).step_by(1_500) {
                doubts.extend(tell(&mut meter, (300_000, tokens, size), set, None));
                assert_ne!(meter.cap(None), Some(Cap::Exact(500_000)), "at {tokens}");
            }
        }
        assert_eq!(doubts.len(), 1);
        // Set to something else that is not in force, and then to 500k
        // again: each is believed afresh and found out afresh, but of
        // 500k word has been given.
        let other = Some(Told::Window(700_000, USER));
        for (told, figure) in [(other, 700_000), (set, 500_000)] {
            doubts.extend(tell(&mut meter, (300_000, 150_000, size), told, None));
            assert_eq!(meter.cap(None), Some(Cap::Exact(figure)));
            for tokens in [151_000, 154_000] {
                doubts.extend(tell(&mut meter, (300_000, tokens, size), told, None));
            }
            assert_eq!(meter.cap(None), None);
        }
        let of: Vec<u64> = doubts.iter().map(|doubt| doubt.set).collect();
        assert_eq!(of, [500_000, 700_000]);
    }

    #[test]
    fn what_the_files_hold_is_said_in_place_of_a_flag_that_is_no_longer_gone_by() {
        // Started with `--autocompact 400k`; then `/autocompact 600k` in
        // the session, which writes 600k to the user's settings and has
        // the session go by that. The helper tells of both.
        let size = 1_000_000;
        let flag = Some(Asked::Tokens(400_000));
        let started = Word::from(Told::Window(400_000, Origin::FLAG));
        let written = Told::Window(600_000, found(Place::User, By::Model));
        let both = Word {
            unflagged: Some(written),
            ..started
        };
        let take = |meter: &mut Meter, window: u64, tokens: u64, word: Word| {
            meter.take(
                next(),
                share(window, tokens),
                Some(tokens),
                Some(size),
                Some(word),
                flag,
            )
        };
        let gone_by = || {
            let mut meter = Meter::default();
            for tokens in (20_000..150_000).step_by(6_300) {
                assert_eq!(take(&mut meter, 400_000, tokens, started), None);
                assert_eq!(meter.cap(flag), Some(Cap::Exact(400_000)));
            }
            meter
        };
        // While the reports are of the flag's figure, what the files
        // hold changes nothing.
        let mut meter = gone_by();
        for tokens in (150_000..390_000).step_by(6_300) {
            assert_eq!(take(&mut meter, 400_000, tokens, both), None);
            assert_eq!(meter.cap(flag), Some(Cap::Exact(400_000)));
            assert_eq!(meter.grounds(flag), "flag");
        }
        // Once they cannot be of it, and can be of what the files hold,
        // that is said, exactly and at once; and where it is from.
        // (The flag's stands for one report more: one is not enough.)
        let mut meter = gone_by();
        assert_eq!(take(&mut meter, 600_000, 151_000, both), None);
        assert_eq!(meter.cap(flag), Some(Cap::Exact(400_000)));
        let doubt = take(&mut meter, 600_000, 153_000, both).unwrap();
        assert_eq!(
            doubt.words(),
            "a window of 400k is set (flag) and is not in force: the reports are of 600k"
        );
        assert_eq!(meter.cap(flag), Some(Cap::Exact(600_000)));
        assert_eq!(
            meter.grounds(flag),
            "settings: user, model; read: 400k from flag; not in force"
        );
        for tokens in (151_000..590_000).step_by(6_300) {
            assert_eq!(take(&mut meter, 600_000, tokens, both), None);
            assert_eq!(meter.cap(flag), Some(Cap::Exact(600_000)), "at {tokens}");
        }
        // The same from a helper that knows nothing of the flag, and so
        // tells of the files alone.
        let mut meter = gone_by();
        assert_eq!(take(&mut meter, 600_000, 151_000, written.into()), None);
        assert!(take(&mut meter, 600_000, 153_000, written.into()).is_some());
        assert_eq!(meter.cap(flag), Some(Cap::Exact(600_000)));
        // Where the reports are of neither, neither is said: the cap is
        // what the reports show, when they show it.
        let mut meter = gone_by();
        assert_eq!(take(&mut meter, 800_000, 200_000, both), None);
        let doubt = take(&mut meter, 800_000, 203_000, both).unwrap();
        assert_eq!(doubt.shown, None);
        assert_eq!(meter.cap(flag), None);
        assert_eq!(meter.grounds(flag), "read: 400k from flag; not in force");
        for tokens in (200_000..500_000).step_by(6_300) {
            assert_eq!(take(&mut meter, 800_000, tokens, both), None);
            assert_ne!(meter.cap(flag), Some(Cap::Exact(600_000)), "at {tokens}");
            assert_ne!(meter.cap(flag), Some(Cap::Exact(400_000)), "at {tokens}");
        }
        assert_eq!(meter.cap(flag), Some(Cap::About(800_000)));
        // And nothing the files hold is said for a session with no flag
        // to fail: there it is what is set, or it is not gone by.
        let mut meter = Meter::default();
        let lone = Word {
            told: Told::Window(400_000, USER),
            unflagged: Some(written),
        };
        let mut doubts = Vec::new();
        for tokens in [151_000, 153_000] {
            doubts.extend(meter.take(
                next(),
                share(600_000, tokens),
                Some(tokens),
                Some(size),
                Some(lone),
                None,
            ));
        }
        assert_eq!(doubts.len(), 1);
        assert_eq!(meter.cap(None), None);
    }

    #[test]
    fn what_gave_way_comes_back_when_it_is_set_to_what_is_in_force_or_the_reports_close_in_on_it() {
        let size = 1_000_000;
        let refuted = || {
            let set = Some(Told::Window(500_000, USER));
            let mut meter = Meter::default();
            for tokens in (20_000..250_000).step_by(6_300) {
                tell(&mut meter, (300_000, tokens, size), set, None);
            }
            assert_eq!(meter.cap(None), Some(Cap::About(300_000)));
            meter
        };
        // The window is set again, to what the session goes by (with
        // `/autocompact`, which writes it down): the next report tells
        // of it, and it is said at once and exactly.
        let mut meter = refuted();
        let now = Some(Told::Window(300_000, found(Place::User, By::Model)));
        assert_eq!(tell(&mut meter, (300_000, 251_000, size), now, None), None);
        assert_eq!(meter.cap(None), Some(Cap::Exact(300_000)));
        assert_eq!(meter.grounds(None), "settings: user, model");
        for tokens in (20_000..290_000).step_by(6_300) {
            assert_eq!(tell(&mut meter, (300_000, tokens, size), now, None), None);
            assert_eq!(meter.cap(None), Some(Cap::Exact(300_000)));
        }
        // Set to something else that is not in force either, that is
        // believed afresh, and found out afresh.
        let mut meter = refuted();
        let other = Some(Told::Window(700_000, USER));
        assert_eq!(tell(&mut meter, (300_000, 60_000, size), other, None), None);
        assert_eq!(meter.cap(None), Some(Cap::Exact(700_000)));
        let mut doubts = Vec::new();
        for tokens in (60_000..250_000).step_by(6_300) {
            doubts.extend(tell(&mut meter, (300_000, tokens, size), other, None));
        }
        assert_eq!(doubts.len(), 1);
        assert_eq!(doubts[0].set, 700_000);
        assert_eq!(meter.cap(None), Some(Cap::About(300_000)));
        // Or the session comes to go by what was set all along. Its
        // reports are of that from then on, and once they have closed in
        // on it, it is said again, exactly; not before, and from then on
        // for good.
        let set = Some(Told::Window(500_000, USER));
        let mut meter = refuted();
        let mut back = None;
        for tokens in (30_000..480_000).step_by(3_700) {
            assert_eq!(tell(&mut meter, (500_000, tokens, size), set, None), None);
            let exact = meter.cap(None) == Some(Cap::Exact(500_000));
            if back.is_some() {
                assert!(exact, "at {tokens}");
            } else if exact {
                back = Some(tokens);
            } else {
                // Until then, only what the reports show.
                assert!(
                    matches!(meter.cap(None), None | Some(Cap::About(_))),
                    "at {tokens}"
                );
            }
        }
        // (Not on the strength of the first few, of a conversation that
        // had hardly begun again.)
        assert!(back.is_some_and(|tokens| tokens > 60_000), "{back:?}");
        assert_eq!(meter.grounds(None), "settings: user");
    }

    #[test]
    fn the_cap_never_goes_back_and_forth_between_what_is_set_and_what_the_reports_show() {
        // Conversations of every shape, as in the test of the gauge
        // above: any window in a model of any size, growing by fits and
        // starts and compacted now and then. Something is set
        // throughout: the true window, or another that is clearly not
        // it.
        //   What is set and true is said from the first report to the
        //   last, and never doubted.
        //   What is set and false is said until two reports rule it
        //   out, which any two of a conversation a quarter full do; it
        //   is doubted once, and is never said again.
        //   What is said in its place is honest: the model's window
        //   only while the reports cannot tell it from the truth, and
        //   otherwise a figure marked as worked out and near the truth.
        let mut dice = Dice(0xca11_ab1e_5eed);
        let (mut held, mut gave_way) = (0u32, 0u32);
        for _ in 0..3000 {
            let size = [200_000u64, 500_000, 1_000_000][dice.within(0, 2) as usize];
            let window = dice.within(100, size / 1000) * 1000;
            let truly = dice.within(0, 1) == 0;
            let set = if truly {
                window
            } else {
                // Clearly another: a tenth off at the least, and in the
                // model's reach.
                let other = dice.within(100, size / 1000) * 1000;
                if off(other, window) < 0.1 {
                    continue;
                }
                other
            };
            let told = Some(Told::Window(set, USER));
            let mut meter = Meter::default();
            let mut tokens = dice.within(1_000, 40_000).min(window - 1);
            let (mut doubts, mut given_way) = (0, false);
            let mut fullest = 0.0f64;
            let mut clear: Vec<u64> = Vec::new();
            for _ in 0..dice.within(5, 400) {
                let what = format!("{window} of {size}, set {set}, at {tokens}");
                doubts += u32::from(tell(&mut meter, (window, tokens, size), told, None).is_some());
                let fill = tokens as f64 * 100.0 / window as f64;
                fullest = fullest.max(fill);
                if (25.0..99.0).contains(&fill) && !clear.contains(&tokens) {
                    clear.push(tokens);
                }
                let said = meter.cap(None);
                if truly {
                    assert_eq!(said, Some(Cap::Exact(set)), "{what}");
                } else if said == Some(Cap::Exact(set)) {
                    assert!(!given_way, "{what}");
                    assert!(clear.len() < 2, "{what}");
                } else {
                    given_way = true;
                    match said {
                        None => {}
                        Some(Cap::Exact(figure)) => {
                            assert_eq!(figure, size, "{what}");
                            assert!(off(size, window) <= slack(fullest), "{what}");
                        }
                        Some(Cap::About(figure)) => {
                            assert!(off(figure, window) <= NEAR, "{what}: {figure}");
                        }
                    }
                }
                tokens = match dice.within(0, 19) {
                    0 => dice.within(1_000, 60_000).min(window - 1),
                    1 => tokens + dice.within(10_000, 80_000),
                    2 => tokens,
                    _ => tokens + dice.within(200, 9_000),
                };
                if tokens >= window {
                    tokens = dice.within(10_000, 60_000).min(window - 1);
                }
            }
            if truly {
                assert_eq!(doubts, 0, "{window} of {size}");
                held += 1;
            } else {
                assert_eq!(
                    doubts,
                    u32::from(given_way),
                    "{window} of {size}, set {set}"
                );
                gave_way += u32::from(given_way);
            }
        }
        // (Both were met with often.)
        assert!(held > 1000 && gave_way > 500, "{held} {gave_way}");
    }

    #[test]
    fn a_session_that_tells_nothing_of_its_window_is_gauged_as_it_always_was() {
        // A helper from before the telling sends the figures and no
        // more. With nothing asked either, the cap is the gauge's own,
        // report for report; and with a number asked that is the true
        // one, it is that number throughout.
        let mut dice = Dice(0x01d_e1be5);
        for _ in 0..500 {
            let size = [200_000u64, 1_000_000][dice.within(0, 1) as usize];
            let window = dice.within(100, size / 1000) * 1000;
            let (name, round) = ROUNDINGS[dice.within(0, ROUNDINGS.len() as u64 - 1) as usize];
            let flag = Some(Asked::Tokens(window));
            let (mut plain, mut flagged) = (Meter::default(), Meter::default());
            let mut gauge = Gauge::default();
            let mut tokens = dice.within(1_000, 40_000).min(window - 1);
            for _ in 0..dice.within(5, 200) {
                let share = Share::read(round(tokens as f64 * 100.0 / window as f64));
                gauge.take(share, Some(tokens), Some(size));
                assert_eq!(
                    plain.take(next(), share, Some(tokens), Some(size), None, None),
                    None
                );
                assert_eq!(
                    flagged.take(next(), share, Some(tokens), Some(size), None, flag),
                    None
                );
                let what = format!("{window} of {size}, {name}, at {tokens}");
                assert_eq!(plain.cap(None), gauge.cap(), "{what}");
                assert_eq!(plain.describe(), gauge.describe(), "{what}");
                assert_eq!(plain.grounds(None), "worked out", "{what}");
                assert_eq!(flagged.cap(flag), Some(Cap::Exact(window)), "{what}");
                tokens = match dice.within(0, 19) {
                    0 => dice.within(1_000, 60_000).min(window - 1),
                    _ => tokens + dice.within(200, 9_000),
                };
                if tokens >= window {
                    tokens = dice.within(10_000, 60_000).min(window - 1);
                }
            }
        }
    }

    #[test]
    fn a_report_that_tells_nothing_of_the_window_changes_nothing() {
        // What a session's helper tells of its window comes with every
        // report, but for one now and then: a settings file was being
        // written at the moment it looked, or an older helper answered
        // for a while. Such a report is taken for its figures, and what
        // was told before stands.
        let size = 1_000_000;
        let set = Some(Told::Window(500_000, USER));
        let mut meter = Meter::default();
        for tokens in (20_000..200_000).step_by(6_300) {
            tell(&mut meter, (500_000, tokens, size), set, None);
        }
        let mut told = meter;
        assert_eq!(tell(&mut meter, (500_000, 201_000, size), None, None), None);
        assert_eq!(tell(&mut told, (500_000, 201_000, size), set, None), None);
        assert_eq!(meter.cap(None), Some(Cap::Exact(500_000)));
        assert_eq!(meter.grounds(None), "settings: user");
        // (To the last particular: the reports gathered are kept too.)
        assert_eq!(meter, told);
        // Nor does it bring back a figure the reports have shown not to
        // be in force, to be found out all over again.
        let mut meter = Meter::default();
        let mut doubts = 0;
        for tokens in (20_000..250_000).step_by(6_300) {
            doubts += u32::from(tell(&mut meter, (300_000, tokens, size), set, None).is_some());
        }
        assert_eq!(meter.cap(None), Some(Cap::About(300_000)));
        let mut told = meter;
        for tokens in (250_000..260_000).step_by(1_000) {
            let word = if tokens % 2_000 == 0 { None } else { set };
            doubts += u32::from(tell(&mut meter, (300_000, tokens, size), word, None).is_some());
            tell(&mut told, (300_000, tokens, size), set, None);
            assert_eq!(meter.cap(None), Some(Cap::About(300_000)), "at {tokens}");
            assert_eq!(
                meter.grounds(None),
                "read: 500k from settings: user; not in force"
            );
            assert_eq!(meter, told, "at {tokens}");
        }
        assert_eq!(doubts, 1);
        // Being told the same from somewhere else starts nothing over
        // either: it is the same window.
        let moved = Some(Told::Window(500_000, found(Place::Project, By::Model)));
        assert_eq!(
            tell(&mut meter, (300_000, 261_000, size), moved, None),
            None
        );
        assert_eq!(meter.cap(None), Some(Cap::About(300_000)));
        assert_eq!(
            meter.grounds(None),
            "read: 500k from settings: project, model; not in force"
        );
        // Only being told something else does.
        let nothing = Some(Told::Tuned(None));
        assert_eq!(
            tell(&mut meter, (300_000, 262_000, size), nothing, None),
            None
        );
        assert_eq!(meter.cap(None), None);
        assert_eq!(meter.grounds(None), "worked out: nothing set");
        assert_eq!(meter.describe(), "nothing reported");
        // A session's first word may come after its first reports (the
        // model was not known for them, say): it is gone by from there.
        let mut meter = Meter::default();
        for tokens in [20_000, 26_000] {
            assert_eq!(tell(&mut meter, (500_000, tokens, size), None, None), None);
            assert_eq!(meter.grounds(None), "worked out");
        }
        assert_eq!(tell(&mut meter, (500_000, 32_000, size), set, None), None);
        assert_eq!(meter.cap(None), Some(Cap::Exact(500_000)));
    }

    #[test]
    fn reports_gathered_while_the_window_was_set_otherwise_are_not_held_against_it() {
        // Set to 300k and gone by; then set to 500k in the session. The
        // reports of 300k say nothing of a window of 500k: the new
        // figure is said from the report that tells of it, and stands on
        // the reports that come after.
        let size = 1_000_000;
        let before = Some(Told::Window(300_000, USER));
        let mut meter = Meter::default();
        for tokens in (20_000..250_000).step_by(6_300) {
            assert_eq!(
                tell(&mut meter, (300_000, tokens, size), before, None),
                None
            );
        }
        assert_eq!(meter.cap(None), Some(Cap::Exact(300_000)));
        let after = Some(Told::Window(500_000, found(Place::User, By::Model)));
        // Not even the report that brings word of the change, whose
        // figures may have been taken before it: on their own they
        // could not be of 500k, and they are held against neither.
        assert_eq!(
            tell(&mut meter, (300_000, 251_000, size), after, None),
            None
        );
        assert_eq!(meter.cap(None), Some(Cap::Exact(500_000)));
        assert_eq!(meter.describe(), "nothing reported");
        for tokens in (251_000..480_000).step_by(3_100) {
            assert_eq!(tell(&mut meter, (500_000, tokens, size), after, None), None);
            assert_eq!(meter.cap(None), Some(Cap::Exact(500_000)), "at {tokens}");
        }
        // Back to Claude Code's own choice: nothing is set any more, and
        // the cap is worked out from there, from nothing.
        let auto = Some(Told::Tuned(Some(found(Place::User, By::Model))));
        assert_eq!(tell(&mut meter, (400_000, 100_000, size), auto, None), None);
        assert_eq!(meter.cap(None), None);
        for tokens in (100_000..300_000).step_by(6_100) {
            tell(&mut meter, (400_000, tokens, size), auto, None);
        }
        assert_eq!(meter.cap(None), Some(Cap::About(400_000)));
        assert_eq!(
            meter.grounds(None),
            "worked out: auto, settings: user, model"
        );
    }
}
