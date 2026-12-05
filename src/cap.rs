//! The cap said beside a session's context percentage: how many tokens the
//! conversation may hold before Claude Code compacts it by itself.
//!
//! Claude Code reports how full a conversation is as a percentage of that
//! window, and never the window. So it is found one of two ways.
//!
//! A session started with `--autocompact` and a number was told it, and
//! that number is the cap (no larger than the model's own window, which is
//! as far as Claude Code lets it go). It is said from the start and said
//! exactly, for as long as the session's reports allow it.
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

/// The most tokens a figure from outside is taken to mean: far more than
/// any model holds, and little enough to do sums with.
pub const MOST: u64 = 100_000_000;
/// The least `--autocompact` takes: a number that comes to less is not one
/// Claude Code goes by.
const LEAST_ASKED: u64 = 100_000;
/// How near the figure said every window the reports allow must lie, for
/// a figure that is worked out and not known: within this share of it.
const NEAR: f64 = 0.02;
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
/// it: a number of tokens (`250000`), a number with `k` or `M` after it
/// (`400k`, `1.5M`), or a bare number from 100 to 1000, which is that many
/// thousand (`200` is 200,000). `auto` is Claude Code's own choice and no
/// number; nor is anything that comes to less than the least it takes.
pub fn asked(value: &str) -> Option<u64> {
    let value = value.trim().to_ascii_lowercase();
    let digits_only = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let tokens = match value.as_bytes().last()? {
        suffix @ (b'k' | b'm') => {
            let figure = &value[..value.len() - 1];
            // A whole number or one with a decimal point, and nothing
            // else: no sign, no exponent.
            let plain = match figure.split_once('.') {
                None => digits_only(figure),
                Some((whole, part)) => {
                    (whole.is_empty() || digits_only(whole)) && digits_only(part)
                }
            };
            if !plain {
                return None;
            }
            let scale = if *suffix == b'k' { 1e3 } else { 1e6 };
            (figure.parse::<f64>().ok()? * scale).round()
        }
        _ if digits_only(&value) => match value.parse::<u64>().ok()? {
            thousands @ 100..=1000 => (thousands * 1000) as f64,
            tokens => tokens as f64,
        },
        _ => return None,
    };
    (tokens >= LEAST_ASKED as f64 && tokens <= MOST as f64).then_some(tokens as u64)
}

/// The window a session's own arguments asked for, if they asked for one
/// by number: what follows the last `--autocompact` among them. (After a
/// `--` nothing is an option any more.)
pub fn asked_in(args: &[String]) -> Option<u64> {
    const FLAG: &str = "--autocompact";
    let mut said = None;
    for (at, arg) in args.iter().enumerate() {
        if arg == "--" {
            break;
        }
        if arg == FLAG {
            said = args.get(at + 1).map(String::as_str);
        } else if let Some(value) = arg.strip_prefix(FLAG).and_then(|v| v.strip_prefix('=')) {
            said = Some(value);
        }
    }
    said.and_then(asked)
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

    /// The cap to say beside the percentage, if one can be said honestly.
    ///
    /// `asked` is what the session's own `--autocompact` gave, when that
    /// was a number: it is the cap, cut down to the model's window, and
    /// is said at once. It gives way when the reports are enough to go
    /// on and none of the ways they may be read allows it: something else
    /// is then in force. From there on, as for a session started with no number, the
    /// cap is what the reports show: the model's own window if they allow
    /// it, or the figure they have closed in on, said as about that.
    pub fn cap(&self, asked: Option<u64>) -> Option<Cap> {
        let asked = asked.map(|asked| self.size.map_or(asked, |size| asked.min(size)));
        if let Some(asked) = asked
            && (!self.ready() || self.allows(asked))
        {
            return Some(Cap::Exact(asked));
        }
        if !self.ready() {
            return None;
        }
        match self.size.filter(|size| self.allows(*size)) {
            Some(size) => Some(Cap::Exact(size)),
            None => self.about.map(Cap::About),
        }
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

#[cfg(test)]
mod tests {
    use super::*;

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
        // Anything else is no number of tokens to go by: Claude Code's own
        // choice, a figure under the least it takes, or no figure at all.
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
            "0",
            "0k",
            "-5k",
            "+400k",
            "12q",
            "1e9",
            "5.",
            "1.2.3k",
            "400kk",
            "1_000_000",
            "0x10",
            "nan",
            "inf",
            "999999m",
            "100000001",
            "\u{ff14}\u{ff10}\u{ff10}k",
        ] {
            assert_eq!(asked(none), None, "{none:?}");
        }
        // Among a session's arguments it is what follows the flag, the
        // last time the flag is said, and not after a `--`.
        let args = |list: &[&str]| -> Vec<String> { list.iter().map(|a| (*a).into()).collect() };
        assert_eq!(
            asked_in(&args(&["--model", "opus", "--autocompact", "400k"])),
            Some(400_000)
        );
        assert_eq!(
            asked_in(&args(&["--autocompact", "400k", "--autocompact=150k"])),
            Some(150_000)
        );
        assert_eq!(asked_in(&args(&["--autocompact", "200"])), Some(200_000));
        assert_eq!(asked_in(&args(&["--autocompact", "auto"])), None);
        assert_eq!(asked_in(&args(&["--model", "400k", "--autocompact"])), None);
        assert_eq!(asked_in(&args(&["--", "--autocompact", "400k"])), None);
        assert_eq!(asked_in(&[]), None);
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
        let gauge = Gauge::default();
        assert_eq!(gauge.cap(Some(500_000)), Some(Cap::Exact(500_000)));
        // With no number asked for and nothing reported, none is said.
        assert_eq!(gauge.cap(None), None);
        // And it stays that number while the reports are of it, however
        // they are rounded and however full the conversation gets.
        for (name, round) in ROUNDINGS {
            let mut gauge = Gauge::default();
            for tokens in (2_000..500_000).step_by(3_100) {
                report(&mut gauge, 500_000, tokens, 1_000_000, round);
                assert_eq!(
                    gauge.cap(Some(500_000)),
                    Some(Cap::Exact(500_000)),
                    "{name} at {tokens}"
                );
            }
        }
    }

    #[test]
    fn a_cap_asked_for_is_no_larger_than_the_models_window() {
        let mut gauge = Gauge::default();
        gauge.take(None, None, Some(200_000));
        assert_eq!(gauge.cap(Some(800_000)), Some(Cap::Exact(200_000)));
        assert_eq!(gauge.cap(Some(150_000)), Some(Cap::Exact(150_000)));
        // A size that is no size changes nothing.
        gauge.take(None, None, Some(0));
        assert_eq!(gauge.cap(Some(800_000)), Some(Cap::Exact(200_000)));
    }

    #[test]
    fn a_number_asked_for_gives_way_when_the_reports_agree_on_something_else() {
        // Started with 500k, and the reports are of a window of 300k:
        // a report or two take nothing away (figures caught half way
        // through a change, say), nor do several all alike. Reports that
        // are enough to go on do.
        let mut gauge = Gauge::default();
        report(&mut gauge, 300_000, 150_000, 1_000_000, f64::round);
        assert_eq!(gauge.cap(Some(500_000)), Some(Cap::Exact(500_000)));
        report(&mut gauge, 300_000, 150_000, 1_000_000, f64::round);
        report(&mut gauge, 300_000, 153_000, 1_000_000, f64::round);
        report(&mut gauge, 300_000, 156_000, 1_000_000, f64::round);
        report(&mut gauge, 300_000, 162_000, 1_000_000, f64::round);
        assert_eq!(gauge.cap(Some(500_000)), Some(Cap::Exact(500_000)));
        report(&mut gauge, 300_000, 190_000, 1_000_000, f64::round);
        assert_eq!(gauge.cap(Some(500_000)), Some(Cap::About(300_000)));
        // From there the cap is what the reports show, said as about that.
        for tokens in (190_000..=250_000).step_by(1_900) {
            report(&mut gauge, 300_000, tokens, 1_000_000, f64::round);
        }
        assert_eq!(gauge.cap(Some(500_000)), Some(Cap::About(300_000)));
        // A report that fits nothing before it (the conversation was
        // compacted between its two figures being taken, say) does not
        // cost a session the number it was started with.
        let mut gauge = Gauge::default();
        report(&mut gauge, 500_000, 180_000, 1_000_000, f64::round);
        report(&mut gauge, 500_000, 190_000, 1_000_000, f64::round);
        gauge.take(Share::read(38.0), Some(21_000), Some(1_000_000));
        assert_eq!(gauge.cap(Some(500_000)), Some(Cap::Exact(500_000)));
        report(&mut gauge, 500_000, 24_000, 1_000_000, f64::round);
        assert_eq!(gauge.cap(Some(500_000)), Some(Cap::Exact(500_000)));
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
                assert_eq!(gauge.cap(None), None, "{size} {name}");
                // The same again is no second opinion, and nor are ones
                // hardly any fuller a third and a fourth.
                report(&mut gauge, size, at(8), size, round);
                report(&mut gauge, size, at(8) + 900, size, round);
                report(&mut gauge, size, at(9), size, round);
                assert_eq!(gauge.cap(None), None, "{size} {name}");
                report(&mut gauge, size, at(10), size, round);
                assert_eq!(gauge.cap(None), None, "{size} {name}");
                report(&mut gauge, size, at(11), size, round);
                assert_eq!(gauge.cap(None), None, "{size} {name}");
                // Several points fuller, and a quarter: now it is
                // believed.
                report(&mut gauge, size, at(13), size, round);
                assert_eq!(gauge.cap(None), Some(Cap::Exact(size)), "{size} {name}");
            }
            // And goes on being, to the end, however the percentages are
            // made.
            for (name, round) in ROUNDINGS {
                let mut gauge = Gauge::default();
                for percent in 3..100 {
                    report(&mut gauge, size, at(percent), size, round);
                    if percent >= 9 {
                        assert_eq!(gauge.cap(None), Some(Cap::Exact(size)), "{size} {name}");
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
                    match gauge.cap(None) {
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
                assert_eq!(gauge.cap(None), Some(Cap::About(said)), "{window} {name}");
                assert_eq!(
                    gauge.cap(None).unwrap().words(),
                    format!("~{}", words(said))
                );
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
                            match gauge.cap(None) {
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
                                !matches!(gauge.cap(None), Some(Cap::Exact(_))),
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
                        let said = gauge.cap(None);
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
                        match gauge.cap(None) {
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
            let mut gauge = Gauge::default();
            let mut tokens = dice.within(1_000, 40_000);
            let mut fullest = 0.0f64;
            let mut sizes: Vec<u64> = Vec::new();
            for _ in 0..dice.within(5, 400) {
                let fill = tokens as f64 * 100.0 / window as f64;
                let percent = round(fill);
                gauge.take(Share::read(percent), Some(tokens), Some(size));
                // (A report of none or of a hundred says nothing.)
                if percent > 0.0 && percent < 100.0 {
                    fullest = fullest.max(fill);
                    if !sizes.contains(&tokens) && sizes.len() < 2 {
                        sizes.push(tokens);
                    }
                }
                let what = format!("{window} of {size}, asked {asked:?}, {name}, at {tokens}");
                let said = gauge.cap(asked);
                if flag == Some(window) {
                    assert_eq!(said, Some(Cap::Exact(window)), "{what}");
                }
                match said {
                    None => silent += 1,
                    Some(Cap::Exact(figure)) => {
                        known += 1;
                        assert!(flag == Some(figure) || figure == size, "{what}: {figure}");
                        // (A number asked for stands until there are
                        // reports enough to go on.)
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
            assert_eq!(gauge.cap(None), Some(Cap::About(300_000)), "{name}");
        }
    }

    #[test]
    fn a_cap_once_known_is_kept_until_the_figures_contradict_it() {
        let mut gauge = Gauge::default();
        for tokens in (70_000..=180_000).step_by(3_700) {
            report(&mut gauge, 400_000, tokens, 1_000_000, f64::round);
        }
        assert_eq!(gauge.cap(None), Some(Cap::About(400_000)));
        // Reports with nothing to go on change nothing: none yet after a
        // compaction, a percentage alone from an older helper.
        gauge.take(None, Some(0), None);
        gauge.take(Share::read(0.0), Some(0), Some(1_000_000));
        gauge.take(Share::read(3.0), None, None);
        assert_eq!(gauge.cap(None), Some(Cap::About(400_000)));
        // A small conversation again says little, and takes nothing away.
        report(&mut gauge, 400_000, 9_000, 1_000_000, f64::round);
        assert_eq!(gauge.cap(None), Some(Cap::About(400_000)));
        // The window was changed in the session: the old cap goes at once,
        // and the new one is said when the figures have closed in on it.
        report(&mut gauge, 200_000, 90_000, 1_000_000, f64::round);
        assert_eq!(gauge.cap(None), None);
        for tokens in (90_000..=150_000).step_by(2_100) {
            report(&mut gauge, 200_000, tokens, 1_000_000, f64::round);
        }
        assert_eq!(gauge.cap(None), Some(Cap::About(200_000)));
        // Another model: what was known was of the last one's window.
        report(&mut gauge, 200_000, 151_000, 200_000, f64::round);
        assert_eq!(gauge.cap(None), None);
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
        assert_eq!(gauge.cap(None), None);
        // More tokens than the model holds are not the conversation's:
        // the report is refused, and what went before it with it.
        let mut gauge = Gauge::default();
        for tokens in [60_000, 64_000, 76_000] {
            report(&mut gauge, 200_000, tokens, 200_000, f64::round);
        }
        assert_eq!(gauge.cap(None), Some(Cap::Exact(200_000)));
        gauge.take(Share::read(61.0), Some(200_001), Some(200_000));
        assert_eq!(gauge.cap(None), None);
        assert_eq!(gauge.describe(), "nothing reported");
    }
}
