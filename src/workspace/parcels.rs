//! What is let go at Valentine's, as the window keeps it: Cupid's letter or
//! box, the pigeon's letter and the balloon's bag (see `valentine::callers`),
//! and the pet's own letter. From the moment one is let go it is a present
//! (see `presents`): where it comes to rest, what it keeps off, how long it
//! waits and the click that opens it are theirs, and so is what comes out of
//! it (see `unwrapping`). What is here is who lets one go, and when.
//!
//! Cupid can be clicked for it as the sleigh can, once a flight, and the
//! balloon to burst it. They are under a panel that is open and under
//! whatever lies in the window, and behind whatever is typed, asked or there to be
//! clicked: a click there is none of theirs.
//!
//! The pet's valentine is given once a year: some seconds after the window is
//! first seen from the fourteenth on, and for a week from then, when
//! everything else of Valentine's is over. That it has been had is in the
//! settings file (see `config::achievements`), which is read again just before
//! it is offered: another copy of the app may have given it. One that is left
//! unopened is offered again the next day, and the next time the window comes
//! into sight. With the pet put away, or the theme off, there is none.

use super::{callers::meets, *};
use crate::{
    config::achievements::{self, Group},
    pet::When,
    santa::{
        Grounded,
        present::{self, Aim, Block, Home, Kind, Leaving},
    },
    season::{CARD_DAYS, Date},
    valentine::{
        self, THE_DAY,
        callers::{Caller, Figure, Given, Shape},
        parcels::Parcel,
        sweets::{self, SWEETS},
    },
};

/// How long the window has been seen when the pet gives its valentine.
const CARD_AFTER: Duration = Duration::from_secs(6);
/// How long nothing has to have been typed for that.
const QUIET: Duration = Duration::from_millis(1500);
/// How long until it is tried again where there was no room for it.
const TRIED_AGAIN: Duration = Duration::from_secs(60);
/// A day, in seconds.
const DAY: f64 = 86_400.0;

/// The pet's valentine, as the window keeps it.
pub(super) struct PetsCard {
    /// Whether it is given by itself: offscreen it is not, unless a step has
    /// it be.
    by_itself: bool,
    /// Since when the window is seen.
    seen: Option<Instant>,
    /// Whether the window has been looked over for it.
    looked: bool,
    /// The day it was offered on at this sight of the window.
    offered: Option<Date>,
    /// When there was no room for it, in a window how large.
    refused: Option<(Instant, (u32, u32))>,
    /// Whether it has been offered since the app was started.
    offered_once: bool,
}

impl PetsCard {
    pub(super) fn new(by_itself: bool) -> Self {
        Self {
            by_itself,
            seen: None,
            looked: false,
            offered: None,
            refused: None,
            offered_once: false,
        }
    }
}

impl Workspace {
    /// Why there can be no present now, nor anything else that is let go: in
    /// the winter, whatever keeps the sleigh from flying (but for Christmas
    /// being over: what it let go before that lies its time), and at
    /// Valentine's the same of its parcels.
    pub(super) fn presents_grounded(&self) -> Option<Grounded> {
        let winter = self.santa_grounded();
        let parcels = self.valentine().is_some() || self.card_waits();
        if winter != Some(Grounded::Season) || !(parcels || self.snowing()) {
            return winter;
        }
        let room = santa::pixel(self.viewport, self.scale).is_some();
        sky::sleigh_grounded(true, true, room, self.window_visible)
    }

    /// Whether the pet has a valentine to give on a day like this.
    fn card_waits(&self) -> bool {
        self.season.card_waits() && self.options.config.valentine
    }

    /// Whether it has been given this year: on one of the days it can be, as the
    /// clock has them now. A record of any other day, in another year or by a
    /// clock that was wrong, does not count.
    fn card_given(&self) -> bool {
        let number = u64::from(SWEETS[sweets::card()].number);
        let last = (self.options.config.achievements).last(Group::Valentines, number);
        let (Some(last), Some((_, day))) = (last, self.season.date()) else {
            return false;
        };
        // (From the start of today, that of the first of them.)
        let days = self.season.began().map(|today| {
            let first = today - f64::from(day.saturating_sub(CARD_DAYS.0)) * DAY;
            first..first + f64::from(CARD_DAYS.1 - CARD_DAYS.0 + 1) * DAY
        });
        days.is_some_and(|days| days.contains(&(last as f64)))
    }

    /// The same, as the settings file has it now: another copy of the app may
    /// have given it since that was read.
    fn card_given_elsewhere(&mut self) -> bool {
        let Some(path) = &self.options.config_path else {
            return false;
        };
        // (Where this copy cannot write there, its own record is the better one.)
        if !unwrapping::may_count_in(path) {
            return false;
        }
        let (read, problem) = Config::load(path);
        if problem.is_some() {
            return false;
        }
        self.options.config.achievements = read.achievements;
        self.card_given()
    }

    /// The flower box, which nothing comes to rest over.
    pub(super) fn planter_block(&self) -> Option<Block> {
        let (from, to) = self.planter_across()?;
        let high = valentine::planter::HEIGHT as f32 * self.scale;
        let foot = self.viewport.1 as f32;
        Some(Block {
            from: (from, foot - high),
            to: (to, foot),
        })
    }

    /// Whether somebody is there with a parcel to let go yet.
    pub(super) fn parcel_carried(&self) -> bool {
        self.calls.callers.gives()
    }

    /// Where the lovebirds sit, if they do: nothing lands on them.
    pub(super) fn callers_sit(&self) -> Vec<Block> {
        let pixel = valentine::callers::pixel(self.scale);
        let sits = |figure: &&Figure| matches!(figure.shape, Shape::Lovebird(_));
        let figures = self.calls.figures.iter().filter(sits);
        figures
            .map(|figure| {
                let (from, to) = figure.bounds(pixel);
                Block { from, to }
            })
            .collect()
    }

    /// Let go what it is time for. Returns when the pet's valentine wants a
    /// frame, if it does.
    pub(super) fn let_parcels_go(&mut self, now: Instant) -> Option<Instant> {
        if self.valentine().is_some() {
            let calls = &mut self.calls;
            let stage = calls.stage.as_ref();
            let given = stage.and_then(|stage| calls.callers.lets_go(stage));
            if let Some(given) = given
                && self.let_parcel_go(&given, now)
            {
                self.has_given(false, now);
            }
        } else if self.gift.present.lies() && self.season.card_waits() {
            // (All else was over with the fifteenth.)
            let card = present::of_parcel(Parcel::Card);
            self.gift.present.clear_but(card);
        }
        self.tend_pets_card(now)
    }

    /// One is let go: it is a present from then on. Returns whether there was
    /// room for it.
    fn let_parcel_go(&mut self, given: &Given, now: Instant) -> bool {
        let Some(pixel) = self.present_pixel() else {
            return false;
        };
        let mut ground = self.about_to_land(Kind::Parcel, now);
        if given.put_down {
            ground.ledges.retain(|ledge| ledge.home == Home::Floor);
        }
        let day = self.valentine().map_or(0, |(_, day)| day);
        let leaving = Leaving {
            design: present::of_parcel(given.parcel),
            from: given.from,
            sleigh: given.pixel,
            at: now,
            sure: given.sure || given.put_down || day >= THE_DAY,
            aim: given.aim,
            baked: None,
        };
        let presents = &mut self.gift.present;
        let taken = presents.let_go(leaving, present::wall(), &ground, pixel, None);
        if taken && given.parcel != Parcel::Card {
            self.calls.callers.gave(day);
        }
        taken
    }

    /// Have the pet give its valentine when it is time for it: not beside
    /// somebody typing, nor while something is asked, and once a day at each
    /// sight of the window until it has been had. Where there is no room for it
    /// it is tried again a little later, and when the window has another size.
    /// Returns when it wants a frame.
    fn tend_pets_card(&mut self, now: Instant) -> Option<Instant> {
        if !self.season.card_waits() {
            // (Next year is another.)
            if self.card.offered_once {
                self.card = PetsCard::new(self.card.by_itself);
            }
            return None;
        }
        if !self.card.by_itself || !self.card_waits() || self.present_pixel().is_none() {
            return None;
        }
        let design = present::of_parcel(Parcel::Card);
        if self.card_given() || self.gift.present.has(design) {
            return None;
        }
        let today = self.season.date();
        if self.card.offered.is_some() && self.card.offered == today {
            return self.season.midnight(now);
        }
        let from = *self.card.seen.get_or_insert(now) + CARD_AFTER;
        let from = match self.card.refused {
            Some((at, view)) if view == self.viewport => from.max(at + TRIED_AGAIN),
            _ => from,
        };
        let quiet = (self.typed_lately(now)).map_or(from, |typed| from.max(typed + QUIET));
        if now < quiet {
            return Some(quiet);
        }
        // (One that is out, or under a panel, gives it when it is back; what
        // brings it back asks for a frame of its own. One that is put away gives
        // none.)
        let ((x, y), _) = self.pet_stands()?;
        if self.asks_something() {
            return None;
        }
        if !std::mem::replace(&mut self.card.looked, true) {
            self.gift.survey = true;
            return Some(now);
        }
        self.card.looked = false;
        // (Where it cannot be kept that it was had, once is enough.)
        let kept = (self.options.config_path.as_deref()).is_none_or(unwrapping::may_count_in);
        if self.card_given_elsewhere() || self.card.offered_once && !kept {
            self.card.offered = today;
            return None;
        }
        let roll =
            |salt: u64| valentine::chance(valentine::callers::SEED, now_in_days(), salt) as f32;
        let given = Given {
            parcel: Parcel::Card,
            from: (x, y),
            // (Well into the window, as if Cupid had let it go.)
            pixel: (valentine::callers::pixel(self.scale) * 1.5).round() as u32,
            aim: Aim {
                floats: true,
                on: 0.6 + 0.4 * roll(1),
                down: 0.4 + 0.6 * roll(2),
            },
            sure: true,
            put_down: false,
        };
        if !self.let_parcel_go(&given, now) {
            self.card.refused = Some((now, self.viewport));
            return Some(now + TRIED_AGAIN);
        }
        self.card.offered = today;
        self.card.offered_once = true;
        if let Some(view) = &mut self.pet {
            view.life.remark(When::Card, "wave");
        }
        None
    }

    /// The window is hidden: what waits for a sight of it waits for the next.
    pub(super) fn card_unseen(&mut self) {
        self.card = PetsCard {
            offered_once: self.card.offered_once,
            ..PetsCard::new(self.card.by_itself)
        };
    }

    /// For tests: it is offered by itself from now on, as in the app, and as
    /// if the window had just come into sight.
    pub(super) fn offer_card(&mut self) {
        self.card = PetsCard::new(true);
    }

    /// Who of those that take a click the pointer is on, as the last frame
    /// drew them: Cupid while he has something to give, and the balloon.
    fn caller_under(&self) -> Option<Caller> {
        let who = self.calls.callers.call()?.who;
        if !matches!(who, Caller::Cupid | Caller::Balloon) || !self.pointer_on_window() {
            return None;
        }
        let pixel = valentine::callers::pixel(self.scale);
        let at = (self.mouse.x, self.mouse.y);
        let on = |figure: &Figure| meets(figure.bounds(pixel), at) && figure.shape != Shape::Burst;
        // (What is to be clicked has some room about it that is its own as well:
        // that is asked of the window itself.)
        let front = &self.calls.front;
        let hidden = front.iter().any(|patch| meets((patch.from, patch.to), at))
            || self.opened_at(self.mouse)
            || !matches!(
                self.hover_at(self.mouse),
                Hover::None | Hover::Pane(_) | Hover::Stack(_)
            );
        let below = |figure: &Figure| figure.down_to.is_some_and(|row| at.1 >= row);
        let mut figures = self.calls.figures.iter();
        (!hidden && figures.any(|figure| on(figure) && !below(figure))).then_some(who)
    }

    /// Whether the pointer is on one a click does something to, and is not
    /// busy with something else.
    pub(super) fn over_a_caller(&self) -> bool {
        let busy = self.selecting || self.mouse_captured || self.drag.is_some();
        !busy && self.calls.callers.gives() && self.caller_under().is_some()
    }

    /// A press where the pointer is: if it is of the left button and on Cupid,
    /// he lets go what he has there and then, whether or not he would have, and
    /// the balloon bursts and its bag comes down. Returns whether the press was
    /// for either of them, a moment after as well (see `press_on_santa`).
    pub(super) fn press_on_a_caller(&mut self, button: MouseButton, now: Instant) -> bool {
        if button != MouseButton::Left || self.valentine().is_none() || self.panel_open() {
            return false;
        }
        let on = self.caller_under();
        if self.press_kept(on.is_some(), now) {
            return true;
        }
        let Some(stage) = self.calls.stage.clone() else {
            return false;
        };
        let callers = &mut self.calls.callers;
        let given = match on {
            None => return false,
            Some(Caller::Balloon) => {
                if !callers.burst() {
                    return false;
                }
                callers.bag(&stage)
            }
            Some(_) => callers.caught(&stage),
        };
        // (The balloon has burst whether or not there is room for its bag.)
        let given = given.is_some_and(|given| self.let_parcel_go(&given, now));
        let its_own = given || on == Some(Caller::Balloon);
        if its_own {
            self.has_given(true, now);
        }
        its_own
    }
}

/// Today, in days since 1970.
fn now_in_days() -> u64 {
    achievements::now() / 86_400
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        valentine::{Look, callers::Form},
        workspace::callers::tests::Dressed,
    };

    const SEEN: Duration = Duration::from_secs(20);

    /// A window on a day of the year, with the pet in it.
    fn on(date: (u32, u32)) -> Option<Dressed> {
        let mut d = Dressed::new(9, Look::Hearts)?;
        d.w.options.config.pet = true;
        d.w.season.keep_date(date);
        d.settle();
        d.w.offer_card();
        Some(d)
    }

    fn there(d: &Dressed) -> Vec<present::Look> {
        let looks = d.w.gift.look.iter();
        looks
            .filter(|look| look.kind() == Kind::Parcel)
            .copied()
            .collect()
    }

    fn lies(d: &Dressed) -> bool {
        d.w.describe_presents(Kind::Parcel) != "parcel: none"
    }

    /// Whoever was sent out kept where they are, and the pointer on them.
    fn pointed_at(d: &mut Dressed, along: &str) {
        d.w.caller_command(&format!("at:{along}")).unwrap();
        d.frame();
        d.frame();
        let pixel = valentine::callers::pixel(d.w.scale);
        let ((x, y), (to_x, to_y)) = d.w.calls.figures[0].bounds(pixel);
        d.w.mouse_move((x + to_x) / 2.0, (y + to_y) / 2.0);
    }

    fn click(d: &mut Dressed) {
        d.w.mouse_button(MouseButton::Left, true);
        d.w.mouse_button(MouseButton::Left, false);
    }

    /// A seed by which that Cupid flies.
    fn seed_of(d: &Dressed, form: impl Fn(Form) -> bool) -> u64 {
        let stage = d.w.calls.stage.clone().unwrap();
        let mut callers = valentine::callers::Callers::new(1, false);
        (0..200)
            .find(|seed| {
                callers.send(Caller::Cupid, *seed, &stage);
                let scene = callers.call().and_then(|call| call.scene(&stage));
                scene.is_some_and(|scene| match scene.figures[0].shape {
                    Shape::Cupid(own) => form(own),
                    _ => false,
                })
            })
            .unwrap()
    }

    #[test]
    fn a_click_on_cupid_has_him_let_something_go_once_and_none_where_something_is_in_front() {
        let Some(mut d) = on((2, 9)) else { return };
        d.sends("cupid:1");
        pointed_at(&mut d, "0.4");
        assert!(d.w.over_present(), "no hand");
        // Of another button it is not his, nor under a panel.
        let now = Instant::now();
        assert!(!d.w.press_on_a_caller(MouseButton::Right, now));
        d.w.open_settings();
        assert!(!d.w.press_on_a_caller(MouseButton::Left, now) && !d.w.over_a_caller());
        d.w.settings = None;
        // Nor where a tag is in front of him, and is what is clicked.
        let (pixel, mouse) = (valentine::callers::pixel(d.w.scale), d.w.mouse);
        let front = d.w.calls.front[0];
        let was = d.w.calls.figures[0];
        let ((x, y), (to_x, to_y)) = was.bounds(pixel);
        let middle = (
            (front.from.0 + front.to.0) / 2.0,
            (front.from.1 + front.to.1) / 2.0,
        );
        d.w.calls.figures[0].at = (middle.0 - (to_x - x) / 2.0, middle.1 - (to_y - y) / 2.0);
        d.w.mouse = middle.into();
        assert!(meets(d.w.calls.figures[0].bounds(pixel), middle));
        assert!(!d.w.press_on_a_caller(MouseButton::Left, now) && !d.w.over_a_caller());
        (d.w.calls.figures[0], d.w.mouse) = (was, mouse);
        assert!(!lies(&d));
        // Clicked, he lets it go; and a second click just after is kept, and
        // one later goes to what is under him.
        click(&mut d);
        assert!(lies(&d), "nothing let go");
        assert!(!d.w.over_present());
        let count = |d: &Dressed| d.w.gift.present.each().count();
        assert!(d.w.press_on_a_caller(MouseButton::Left, Instant::now()));
        let later = Instant::now() + Duration::from_secs(3);
        assert!(!d.w.press_on_a_caller(MouseButton::Left, later));
        assert_eq!(count(&d), 1);
    }

    #[test]
    fn a_click_on_the_balloon_bursts_it_and_its_bag_comes_down() {
        let Some(mut d) = on((2, 9)) else { return };
        d.sends("balloon:1");
        pointed_at(&mut d, "0.5");
        assert!(d.w.over_present() && !lies(&d));
        click(&mut d);
        let bag = present::of_parcel(Parcel::Bag);
        assert!(d.w.gift.present.has(bag));
        d.frame();
        let burst = |figure: &Figure| figure.shape == Shape::Burst;
        assert!(d.w.calls.figures.iter().all(burst));
        // (The rest of a double click is kept, and there is one bag.)
        assert!(d.w.press_on_a_caller(MouseButton::Left, Instant::now()));
        assert_eq!(d.w.gift.present.each().count(), 1);
    }

    #[test]
    fn the_pet_is_gone_from_its_place_while_it_plays_cupid_and_back_after_with_a_line() {
        let Some(mut d) = on((2, 9)) else { return };
        for shepherd in [false, true] {
            d.w.options.config.shepherd = shepherd;
            d.settle();
            assert!(d.w.pet_stands().is_some());
            d.w.survey_for_callers();
            d.frame();
            let classic = seed_of(&d, |form| form == Form::Classic);
            let own = d.w.pet_skin();
            let pets = seed_of(&d, |form| form == Form::Pet(own));
            d.sends(&format!("cupid:{classic}"));
            assert!(d.w.pet_stands().is_some(), "gone for another");
            d.sends(&format!("cupid:{pets}"));
            assert!(d.w.pet_out() && d.w.pet_stands().is_none());
            let mut tiles = Vec::new();
            d.w.add_pet(&mut tiles);
            assert!(tiles.is_empty(), "in two places");
            d.w.caller_command("off").unwrap();
            d.frame();
            assert!(!d.w.pet_out() && d.w.pet_stands().is_some());
            let said = d.w.pet.as_ref().unwrap().life.look();
            let said = said.bubble.map(|(text, _)| text.to_owned()).unwrap();
            let mut lines = own.sayings().iter();
            assert!(
                lines.any(|(when, line)| *when == When::PlayedCupid && *line == said),
                "{said}"
            );
        }
    }

    fn overlap(a: &Block, b: &Block) -> bool {
        a.from.0 < b.to.0 && b.from.0 < a.to.0 && a.from.1 < b.to.1 && b.from.1 < a.to.1
    }

    #[test]
    fn what_is_let_go_and_what_comes_out_of_it_keep_clear_of_the_flower_box() {
        let Some(mut d) = on((2, 13)) else { return };
        let planter = d.w.planter_block().expect("no flower box");
        let (width, height) = (d.w.viewport.0 as f32, d.w.viewport.1 as f32);
        assert!(planter.to.1 == height && planter.from.1 > height * 0.9);
        let mut beside = 0;
        for step in 0..24 {
            d.w.gift.present.clear(Kind::Parcel);
            d.w.survey_for_present();
            d.frame();
            let given = Given {
                parcel: Parcel::ALL[step % 4],
                from: (width * (0.3 + 0.028 * step as f32), height - 20.0),
                pixel: 4,
                aim: Aim::LANDS,
                sure: true,
                put_down: true,
            };
            assert!(d.w.let_parcel_go(&given, Instant::now()), "{step}");
            // (Landed at once: the window was not watched meanwhile.)
            let long_ago = Instant::now() + Duration::from_secs(5);
            let (wall, scale) = (present::wall(), d.w.scale);
            let ground = d.w.gift.ground.clone();
            let pixel = d.w.present_pixel();
            let looks =
                d.w.gift
                    .present
                    .looks(long_ago, wall, &ground, pixel, scale);
            let bounds = looks[0].bounds();
            assert!(
                !overlap(&bounds, &planter),
                "{step}: {bounds:?} {planter:?}"
            );
            beside += usize::from((bounds.to.0 - planter.from.0).abs() < 60.0);
        }
        assert!(beside > 0, "none came near it");
        // Opened right beside it, what is in it comes to rest clear of it, and
        // so does its name.
        d.w.gift.present.clear(Kind::Parcel);
        let x = planter.from.0 / d.w.scale - 34.0;
        let put = format!("rest:at:{x},{}:box", height / d.w.scale);
        d.w.present_command(Kind::Parcel, &put).unwrap();
        d.frame();
        d.w.present_command(Kind::Parcel, "sweet:sprinkled-doughnut")
            .unwrap();
        assert!(d.w.open_present(Some(Kind::Parcel), None));
        for stretches in d.w.gifts_rest() {
            for (from, to) in stretches {
                let own = Block {
                    from: from.into(),
                    to: to.into(),
                };
                assert!(!overlap(&own, &planter), "{own:?}");
            }
        }
    }

    #[test]
    fn five_of_them_may_be_there_at_once_and_no_more() {
        let Some(mut d) = on((2, 9)) else { return };
        let (width, height) = (d.w.viewport.0 as f32, d.w.viewport.1 as f32);
        let taken: Vec<bool> = (0..7)
            .map(|nth| {
                d.w.survey_for_present();
                d.frame();
                let given = Given {
                    parcel: Parcel::ALL[nth % 4],
                    from: (width * (0.25 + 0.08 * nth as f32), height * 0.3),
                    pixel: 6,
                    aim: Aim {
                        floats: true,
                        on: 0.5,
                        down: 0.5,
                    },
                    sure: true,
                    put_down: false,
                };
                d.w.let_parcel_go(&given, Instant::now())
            })
            .collect();
        assert_eq!(taken, [true, true, true, true, true, false, false]);
    }

    /// Let the window have been seen for a while, and draw it.
    fn waits(d: &mut Dressed) {
        d.frame();
        if let Some(seen) = &mut d.w.card.seen {
            *seen = seen.checked_sub(SEEN).unwrap();
        }
        for _ in 0..4 {
            d.frame();
        }
    }

    #[test]
    fn the_pets_valentine_is_given_from_the_day_itself_for_a_week_once_a_year() {
        let Some(mut d) = on((2, 9)) else { return };
        let card = present::of_parcel(Parcel::Card);
        for (date, comes) in [
            ((2, 13), false),
            ((2, 14), true),
            ((2, 15), true),
            ((2, 16), true),
            ((2, 21), true),
            ((2, 22), false),
            ((6, 14), false),
        ] {
            d.w.offer_card();
            d.w.gift.present.clear(Kind::Parcel);
            d.w.season.keep_date(date);
            waits(&mut d);
            assert_eq!(d.w.gift.present.has(card), comes, "{date:?}");
        }
        // Not when it has been had this year, on any of its days; one of another
        // year is no matter, nor one by a clock that was wrong: later than its
        // days, before them, or years ahead. (It is the seventeenth.)
        let number = u64::from(SWEETS[sweets::card()].number);
        let now = achievements::now() as i64;
        for (days, comes) in [
            (0, false),
            (-3, false),
            (4, false),
            (-4, true),
            (5, true),
            (-365, true),
            (365, true),
            (3650, true),
        ] {
            let had = &mut d.w.options.config.achievements;
            *had = Default::default();
            had.had(Group::Valentines, number, (now - 800 * 86_400) as u64);
            had.had(Group::Valentines, number, (now + days * 86_400) as u64);
            d.w.offer_card();
            d.w.gift.present.clear(Kind::Parcel);
            d.w.season.keep_date((2, 17));
            waits(&mut d);
            assert_eq!(d.w.gift.present.has(card), comes, "{days}");
        }
        d.w.options.config.achievements = Default::default();
        // Nor with the pet put away, nor with the theme off.
        for (pet, theme) in [(false, true), (true, false), (true, true)] {
            (d.w.options.config.pet, d.w.options.config.valentine) = (pet, theme);
            d.w.offer_card();
            d.w.gift.present.clear(Kind::Parcel);
            waits(&mut d);
            let given = d.w.gift.present.has(card);
            assert_eq!(given, pet && theme, "pet {pet} theme {theme}");
        }
    }

    #[test]
    fn it_waits_for_a_pause_in_the_typing_and_is_offered_again_at_the_next_sight() {
        let Some(mut d) = on((2, 14)) else { return };
        let card = present::of_parcel(Parcel::Card);
        // Not at once.
        d.frame();
        d.frame();
        assert!(!d.w.gift.present.has(card), "at once");
        // Not beside somebody typing.
        d.w.window_focused = true;
        d.w.last_key = Some(Instant::now() + Duration::from_secs(60));
        waits(&mut d);
        assert!(!d.w.gift.present.has(card), "beside typing");
        d.w.last_key = None;
        waits(&mut d);
        assert!(d.w.gift.present.has(card));
        // It says something about it.
        let bubble = d.w.pet.as_ref().unwrap().life.look();
        assert!(bubble.bubble.is_some());
        // Gone unopened, it does not come again until the window is hidden and
        // seen again.
        d.w.gift.present.clear(Kind::Parcel);
        waits(&mut d);
        assert!(!d.w.gift.present.has(card), "again at one sight");
        d.w.set_window_visible(false);
        d.w.set_window_visible(true);
        waits(&mut d);
        assert!(d.w.gift.present.has(card), "not offered again");
    }

    #[test]
    fn it_is_offered_again_each_day_to_a_window_that_stays_in_sight() {
        let Some(mut d) = on((2, 14)) else { return };
        let card = present::of_parcel(Parcel::Card);
        let mut came = Vec::new();
        for day in 14..=22 {
            d.w.season.keep_date((2, day));
            // (Twice, one after the other: left where it is it goes.)
            for _ in 0..2 {
                waits(&mut d);
                if d.w.gift.present.has(card) {
                    came.push(day);
                }
                d.w.gift.present.clear(Kind::Parcel);
            }
            if day == 18 {
                // Opened, it comes no more.
                let number = u64::from(SWEETS[sweets::card()].number);
                let had = &mut d.w.options.config.achievements;
                had.had(Group::Valentines, number, achievements::now());
            }
        }
        assert_eq!(came, [14, 15, 16, 17, 18]);
        // A window in which nothing stirs is drawn at midnight for it. (What was
        // opened above was opened now: this may be run on one of those days.)
        d.w.options.config.achievements = Default::default();
        d.w.offer_card();
        d.w.season.keep_date((2, 16));
        d.w.day_command("clock:02-16:23:00:00").unwrap();
        waits(&mut d);
        assert!(d.w.gift.present.has(card));
        d.w.gift.present.clear(Kind::Parcel);
        let now = Instant::now();
        let next = d.w.tend_pets_card(now).expect("no frame for the next day");
        let wait = next.saturating_duration_since(now).as_secs_f64();
        assert!((3500.0..=3600.0).contains(&wait), "{wait}");
    }

    #[test]
    fn where_there_is_no_room_for_it_it_is_tried_again_and_not_at_every_frame() {
        let Some(mut d) = on((2, 14)) else { return };
        let card = present::of_parcel(Parcel::Card);
        let floating = present::of_parcel(Parcel::Bag);
        let full = |d: &mut Dressed| {
            // (Five of them are there already.)
            for nth in 0..5 {
                d.w.survey_for_present();
                d.frame();
                let put = format!("add:air:{},300:bag", 350 + 110 * nth);
                d.w.present_command(Kind::Parcel, &put).unwrap();
            }
            d.frame();
        };
        full(&mut d);
        waits(&mut d);
        assert!(!d.w.gift.present.has(card));
        // It is known that there was no room, and it is not looked for again
        // until a while later: no frame that comes meanwhile does.
        let (at, _) = d.w.card.refused.expect("it was not tried");
        assert_eq!(d.w.card.offered, None);
        let now = Instant::now();
        let next = d.w.tend_pets_card(now).unwrap();
        assert!(next > now + TRIED_AGAIN - Duration::from_secs(20));
        let surveys = d.w.gift.surveys.get();
        d.w.gift.present.clear(Kind::Parcel);
        for _ in 0..5 {
            d.frame();
        }
        assert_eq!(d.w.gift.surveys.get(), surveys, "looked for at every frame");
        assert!(!d.w.gift.present.has(card), "at once");
        // A while later it is.
        d.w.card.refused = Some((at.checked_sub(TRIED_AGAIN).unwrap(), d.w.viewport));
        waits(&mut d);
        assert!(d.w.gift.present.has(card), "never again");
        // Or when the window has another size, at once.
        d.w.offer_card();
        d.w.gift.present.clear(Kind::Parcel);
        full(&mut d);
        waits(&mut d);
        assert!(d.w.card.refused.is_some() && d.w.gift.present.has(floating));
        d.w.gift.present.clear(Kind::Parcel);
        d.resize((2800, 1700), 2.0);
        waits(&mut d);
        assert!(d.w.gift.present.has(card), "not in the larger window");
        // In a window too small for any it waits for a larger one.
        d.w.offer_card();
        d.w.gift.present.clear(Kind::Parcel);
        d.resize((640, 480), 2.0);
        waits(&mut d);
        assert!(!d.w.gift.present.lies() && d.w.card.offered.is_none());
        d.resize((2600, 1600), 2.0);
        waits(&mut d);
        assert!(d.w.gift.present.has(card), "not once there was room");
    }

    #[test]
    fn it_does_not_come_while_claude_asks_something_and_does_after() {
        let Some(mut d) = on((2, 14)) else { return };
        let card = present::of_parcel(Parcel::Card);
        let id = d.w.active.unwrap();
        let asks = |d: &mut Dressed, on: bool| {
            let payload = if on {
                r#"{"hook_event_name":"Notification","notification_type":"permission_prompt"}"#
            } else {
                r#"{"hook_event_name":"UserPromptSubmit"}"#
            };
            let event = crate::hooks::HookEvent::from_payload(id, payload.as_bytes()).unwrap();
            d.w.apply_hook(&event);
        };
        asks(&mut d, true);
        assert!(d.w.asks_something());
        waits(&mut d);
        assert!(!d.w.gift.present.has(card), "over a question");
        asks(&mut d, false);
        assert!(!d.w.asks_something());
        waits(&mut d);
        assert!(
            d.w.gift.present.has(card),
            "refused {:?} offered {:?} looked {} pet {:?}",
            d.w.card.refused,
            d.w.card.offered,
            d.w.card.looked,
            d.w.pet_stands(),
        );
    }

    #[test]
    fn the_settings_say_something_of_valentines_once_it_has_come() {
        let Some(mut d) = on((2, 9)) else { return };
        d.w.open_settings();
        let panel = d.w.settings.as_mut().unwrap();
        assert!(!panel.reveal(true), "it was not shown by itself");
        // With the panel open as it comes, it is there at the next frame.
        let mut panel = settings::Settings::new(Config::default(), String::new());
        assert!(panel.reveal(true));
        d.w.settings = Some(settings::Settings::new(Config::default(), String::new()));
        d.frame();
        assert!(!d.w.settings.as_mut().unwrap().reveal(true));
    }

    /// A settings file in a folder of its own.
    fn file(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("hexcode-card-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.json");
        std::fs::write(&file, "{}").unwrap();
        file
    }

    #[test]
    fn one_given_by_another_copy_of_the_app_is_not_given_again_by_this_one() {
        let Some(mut d) = on((2, 14)) else { return };
        let card = present::of_parcel(Parcel::Card);
        let number = u64::from(SWEETS[sweets::card()].number);
        let path = file("two");
        d.w.options.config_path = Some(path.clone());
        // The other has given it since this one read the file.
        let given = crate::config::Change::Given {
            number,
            at: achievements::now(),
            shepherd: true,
        };
        Config::save(&path, &given).unwrap();
        assert!(!d.w.card_given());
        waits(&mut d);
        assert!(!d.w.gift.present.has(card));
        assert!(d.w.card_given(), "what the file says is not known");
        // Without that it does come, from the same file.
        std::fs::write(&path, "{}").unwrap();
        d.w.options.config.achievements = Default::default();
        d.w.offer_card();
        waits(&mut d);
        assert!(d.w.gift.present.has(card));
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn where_the_file_cannot_be_written_it_comes_once_a_run() {
        let Some(mut d) = on((2, 14)) else { return };
        let card = present::of_parcel(Parcel::Card);
        let path = file("read-only");
        let locked = |on: bool| {
            let mut permissions = std::fs::metadata(&path).unwrap().permissions();
            permissions.set_readonly(on);
            std::fs::set_permissions(&path, permissions).unwrap();
        };
        locked(true);
        d.w.options.config_path = Some(path.clone());
        waits(&mut d);
        assert!(d.w.gift.present.has(card));
        for day in 14..=16 {
            d.w.gift.present.clear(Kind::Parcel);
            d.w.season.keep_date((2, day));
            d.w.set_window_visible(false);
            d.w.set_window_visible(true);
            waits(&mut d);
            assert!(!d.w.gift.present.has(card), "again on the {day}th");
        }
        // Opened, it is known in this run, whatever the file says.
        d.w.offer_card();
        d.w.season.keep_date((2, 14));
        waits(&mut d);
        assert!(d.w.gift.present.has(card) && !d.w.card_given());
        d.w.present_command(Kind::Parcel, "rest:air:700,300:card")
            .unwrap();
        d.frame();
        assert!(d.w.open_present(Some(Kind::Parcel), None));
        assert!(d.w.card_given());
        #[allow(clippy::permissions_set_readonly_false)]
        locked(false);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn it_has_the_name_of_the_pet_that_gives_it_and_that_is_kept() {
        let Some(mut d) = on((2, 14)) else { return };
        for shepherd in [true, false] {
            d.w.options.config.shepherd = shepherd;
            d.w.survey_for_present();
            d.frame();
            d.w.present_command(Kind::Parcel, "rest:air:700,300:card")
                .unwrap();
            d.frame();
            assert!(d.w.open_present(Some(Kind::Parcel), None));
            let name = if shepherd { "cosmo’s" } else { "pixel’s" };
            let said = d.w.describe_unwrapping();
            assert!(said.contains(&format!("gift={name}-valentine")), "{said}");
            let had = &d.w.options.config.achievements;
            let year = achievements::year_of(Group::Valentines.season(), achievements::now());
            assert_eq!(had.by_the_shepherd(year), Some(shepherd));
            assert!(d.w.card_given());
            d.w.gift.unwrapping = Default::default();
        }
    }

    #[test]
    fn all_else_that_lies_there_is_gone_with_the_fifteenth() {
        let Some(mut d) = on((2, 15)) else { return };
        let (card, bag) = (Parcel::Card, Parcel::Bag);
        let lay = |d: &mut Dressed| {
            d.w.survey_for_present();
            d.frame();
            for step in ["rest:bottom:bag", "add:air:700,300:card"] {
                d.w.present_command(Kind::Parcel, step).unwrap();
            }
            d.frame();
        };
        lay(&mut d);
        assert_eq!(there(&d).len(), 2);
        d.w.season.keep_date((2, 16));
        d.frame();
        let has = |d: &Dressed, parcel| d.w.gift.present.has(present::of_parcel(parcel));
        assert!(has(&d, card) && !has(&d, bag));
        d.w.season.keep_date((2, 22));
        d.frame();
        assert!(!has(&d, card));
        // And with the theme turned off all of it is, at once.
        d.w.season.keep_date((2, 14));
        lay(&mut d);
        d.w.options.config.valentine = false;
        d.frame();
        assert!(!d.w.gift.present.lies());
    }

    #[test]
    fn at_half_price_a_parcel_has_two_things_in_it_the_first_with_the_cookie_and_all_are_kept() {
        let Some(mut d) = on((2, 15)) else { return };
        let had = |d: &Dressed| {
            let records = d.w.options.config.achievements.records(Group::Valentines);
            records
                .iter()
                .map(|record| record.number)
                .collect::<Vec<_>>()
        };
        let half = u64::from(SWEETS[sweets::half_price()].number);
        let mut opened = 0;
        for nth in 1..=3 {
            d.w.survey_for_present();
            d.frame();
            d.w.present_command(Kind::Parcel, "rest:air:800,400:box")
                .unwrap();
            d.frame();
            assert!(d.w.open_present(Some(Kind::Parcel), None));
            let rests = d.w.gifts_rest();
            assert_eq!(rests.len(), 2 * nth, "two at a time");
            let [first, second] = [rests[2 * nth - 2][0], rests[2 * nth - 1][0]];
            // Their names keep clear of each other, and do not touch.
            let [name, other] = [rests[2 * nth - 2][1], rests[2 * nth - 1][1]];
            let apart = 2.0 * d.w.present_pixel().unwrap() as f32;
            let clear = other.0.x >= name.1.x + apart
                || name.0.x >= other.1.x + apart
                || other.0.y >= name.1.y + apart
                || name.0.y >= other.1.y + apart;
            assert!(clear, "{name:?} {other:?}");
            assert!(
                first.1.x <= second.0.x,
                "one over the other: {first:?} {second:?}"
            );
            opened += 2;
            let all: u64 = (d.w.options.config.achievements)
                .records(Group::Valentines)
                .iter()
                .map(|record| record.count)
                .sum();
            assert_eq!(all, opened, "each is counted");
            assert!(had(&d).contains(&half), "{nth}");
        }
        let half = (d.w.options.config.achievements).get(Group::Valentines, half);
        assert_eq!(half.unwrap().count, 1, "in the first alone");
        // On another day there is one thing in each.
        d.w.gift.unwrapping = Default::default();
        d.w.season.keep_date((2, 12));
        d.w.survey_for_present();
        d.frame();
        d.w.present_command(Kind::Parcel, "rest:air:800,400:arrow")
            .unwrap();
        d.frame();
        assert!(d.w.open_present(Some(Kind::Parcel), None));
        assert_eq!(d.w.gifts_rest().len(), 1);
    }
}
