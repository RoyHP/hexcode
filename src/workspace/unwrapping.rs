//! A present opened, as the window keeps and draws it (see
//! `santa::gift::opening`): what is in it, where it was opened and when,
//! and when the gift was clicked away, if it was; and for each, a picture
//! of the opening and one of the tag with the gift's name, each its own
//! tile. Nothing else is kept: what is drawn is worked out afresh from
//! those, and written into its picture only when it changes.
//!
//! The present itself stays opening for the first part of it (see
//! `present::Present::open`), keeping its place from other presents and
//! drawing nothing; all that is seen is drawn from here, over the window
//! and under an open panel, as a present at rest is. After that the gift
//! is on show for seven seconds from its name on, and then goes. A left click
//! on the gift once it is out sends it away at once, and a press of
//! another button there does nothing; a click anywhere else goes where it
//! would have gone. A present that floats is opened in mid-air, and its gift
//! comes out there: its shadow is under it until its box falls away, and then
//! under the gift for as long as that is there. An
//! opening is the user's doing, not a visit: it is
//! in no queue, and it may lie over nearly anything. Where its gift comes
//! to rest is chosen at the click, clear of what a present is never over
//! (the line being typed at above all) and of other gifts if there is a
//! place near (see `opening::Room::clear_of`), and so is where its name
//! goes (see `tag_placed`). Both stay there: they do not jump aside for a
//! line typed at only later, nor for one another.
//!
//! The gift counts as had from the click on, and is written to the settings
//! file there and then (see `config::achievements`): whatever comes between
//! before it is out of its box (another session shown, the window hidden,
//! the app closed), it is not lost, and the record says what it was. If the
//! file had no record of it before, its tag says "NEW" (the tag first shows
//! at `opening::NAMED_AT`). While a toy for a dog is on show and the pet is
//! the shepherd, he is thrilled by it (see `pet::Pet::thrilled`) from when
//! its name comes up until it starts to go, by itself or clicked away.
//!
//! Frames: every frame while something of it moves; while the gift waits,
//! one each time it bobs, glints or twinkles; none once it is gone. It is
//! all over at once when the winter things are (out of season, Snow off,
//! the window hidden or too small), and when what it was opened on is not
//! as it was: the window resized, or the session window it lay on closed,
//! put away or moved from under it.
//!
//! A Christmas cookie that is clicked is kept and drawn here too (`Show`): it
//! is eaten (see `cookie::eating`) and its name comes up under where it was, by
//! the same rules, and it is counted as had in the same way. Nothing comes out
//! of it that could be clicked, and its name keeps nothing else away.
//!
//! A parcel of Valentine's is opened as a present is, and what comes out of it
//! is counted as had in the same way (see `valentine::sweets`). On the day all
//! of it is at half price there are two things in it: the second is an opening
//! of its own, a little after the first and beside it.

use super::presents::shadow_params;
use super::*;
use crate::config::achievements;
use crate::pet;
use crate::santa::{
    cookie::{self, COOKIES, eating},
    gift::{self, GIFTS, opening},
};
use crate::valentine::sweets::{self, SWEETS};

/// What is seen of one that was clicked: a present that opens and the gift out
/// of it, or a cookie being eaten.
enum Show {
    Gift(opening::Plan),
    Cookie(eating::Plan),
}

impl Show {
    /// The name that comes up.
    fn name(&self) -> &'static str {
        match self {
            Show::Gift(plan) => plan.name(),
            Show::Cookie(plan) => COOKIES[plan.cookie].name,
        }
    }

    /// The tag with that, and with "NEW" if it is (see `opening::tag`).
    fn tag(&self, new: Option<u64>) -> opening::Tag {
        match self {
            Show::Gift(_) | Show::Cookie(_) => opening::name_tag(self.name(), new),
        }
    }

    /// What is had by it: of which group, and its number there.
    fn had(&self) -> (achievements::Group, u64) {
        match self {
            Show::Gift(plan) => match plan.sweet() {
                Some(sweet) => (achievements::Group::Valentines, sweet.number.into()),
                None => (achievements::Group::Gifts, GIFTS[plan.gift].number.into()),
            },
            Show::Cookie(plan) => (
                achievements::Group::Cookies,
                COOKIES[plan.cookie].number.into(),
            ),
        }
    }

    /// Of the pet's own valentine, whether it is the shepherd's.
    fn given_by(&self) -> Option<bool> {
        let Show::Gift(plan) = self else {
            return None;
        };
        let card = plan.sweet()?.sort == sweets::Sort::Card;
        card.then_some(plan.dog)
    }

    /// Which design the light in its shadow is of.
    fn design(&self) -> usize {
        match self {
            Show::Gift(plan) => plan.design,
            Show::Cookie(plan) => santa::present::of_cookie(plan.cookie),
        }
    }

    /// How large its picture is, and where in that the present's or the
    /// cookie's own was as it was clicked.
    fn canvas(&self) -> ((usize, usize), (i32, i32)) {
        match self {
            Show::Gift(plan) => (
                (opening::WIDTH, opening::HEIGHT),
                opening::present_at(plan.design),
            ),
            Show::Cookie(_) => ((eating::WIDTH, eating::HEIGHT), eating::COOKIE_AT),
        }
    }

    /// Where the gift rests or the cookie is, from the middle of the present's
    /// foot, and the tag under it (see `opening::resting`).
    fn resting(&self, room: opening::Room) -> [opening::Area; 2] {
        match self {
            Show::Gift(plan) => opening::resting(plan, room),
            Show::Cookie(plan) => eating::resting(plan),
        }
    }

    fn moment(&self, since: Duration, sent: Option<Duration>) -> Option<u64> {
        match self {
            Show::Gift(_) => opening::moment(since, sent),
            Show::Cookie(_) => eating::moment(since),
        }
    }

    fn frame(
        &self,
        room: opening::Room,
        since: Duration,
        sent: Option<Duration>,
    ) -> Option<opening::Frame> {
        match self {
            Show::Gift(plan) => opening::frame(plan, room, since, sent),
            Show::Cookie(plan) => eating::frame(plan, since),
        }
    }

    fn wants(&self, since: Duration, sent: Option<Duration>) -> opening::Wants {
        match self {
            Show::Gift(_) => opening::wants(since, sent),
            Show::Cookie(_) => eating::wants(since),
        }
    }

    /// How long after the click its name comes up, when the pet speaks of it.
    fn named_at(&self) -> Duration {
        match self {
            Show::Gift(_) => opening::NAMED_AT,
            Show::Cookie(_) => eating::NAMED_AT,
        }
    }

    fn badge_glint(&self, since: Duration, sent: Option<Duration>) -> u64 {
        match self {
            Show::Gift(_) => opening::badge_glint(since, sent),
            Show::Cookie(_) => since
                .checked_sub(eating::NAMED_AT)
                .map_or(0, opening::first_glint),
        }
    }

    /// The shadow under it, given how that was as it was clicked, where its
    /// name is, and how far up it is and how much of it is there.
    fn shadow(
        &self,
        room: opening::Room,
        was: opening::Shade,
        name: opening::Area,
        since: Duration,
        gift: (i32, f32),
    ) -> opening::Shade {
        match self {
            Show::Gift(plan) => opening::shadow(plan, room, was, name, since, gift),
            Show::Cookie(_) => eating::shadow(was, since),
        }
    }

    /// Whether what came out can be clicked away by now.
    fn clickable(&self, since: Duration) -> bool {
        matches!(self, Show::Gift(_)) && since >= opening::CLICKABLE
    }

    /// Whether it is a toy for a dog, on show.
    fn thrills(&self, since: Duration, sent: Option<Duration>) -> bool {
        let Show::Gift(plan) = self else {
            return false;
        };
        plan.sweet().is_none()
            && GIFTS[plan.gift].kind == gift::Kind::Dog
            && since >= opening::NAMED_AT
            && opening::part(since, sent).is_some_and(|part| part != opening::Part::Going)
    }

    /// Whether what came out is on its way out of sight.
    fn goes(&self, since: Duration, sent: Option<Duration>) -> bool {
        match self {
            Show::Gift(_) => opening::part(since, sent) == Some(opening::Part::Going),
            Show::Cookie(_) => false,
        }
    }

    /// For diagnostics.
    fn describe(&self, since: Duration, sent: Option<Duration>) -> String {
        match self {
            Show::Gift(plan) => {
                let part = opening::part(since, sent).map_or("over", |part| part.name());
                format!("{} {part}", plan.describe())
            }
            Show::Cookie(plan) => format!("{} {}", plan.describe(), eating::part(since)),
        }
    }
}

/// One present opened, or one cookie eaten.
pub(super) struct Opened {
    /// Which present it was (see `present::Look::of`).
    of: u64,
    show: Show,
    /// Where the present's picture stood when it was clicked, and how
    /// large its pixels were, in physical pixels. (The gift's and the
    /// tag's are as large.)
    corner: (f32, f32),
    pixel: u32,
    room: opening::Room,
    /// The session whose window it lay on, if it lay on one, and how far
    /// down the top edge of that was; the middle of the present's foot, and
    /// how large the window was, in physical pixels.
    on: Option<(SessionId, f32)>,
    foot: (f32, f32),
    viewport: (u32, u32),
    opened: Instant,
    /// For a picture: kept this far in.
    held: Option<Duration>,
    /// When the gift was clicked away.
    sent: Option<Instant>,
    /// Whether the pet has been told what it was.
    told: bool,
    /// Whether the file had no record of it before this, and so its tag
    /// has "NEW".
    new: bool,
    /// The shadow under it, if it floated.
    shadow: Option<Under>,
    canvas: TileGpu,
    canvas_pixels: wgpu::Texture,
    tag: TileGpu,
    tag_pixels: wgpu::Texture,
    /// How far along the glint on "NEW" the tag's picture is drawn, and
    /// how large it is: across, down, and across its plate.
    tag_glint: u64,
    tag_size: (usize, usize, usize),
    /// What is in the canvas's picture now (see `opening::moment`).
    drawn: Option<u64>,
    /// Where the tag goes: its top-left corner, in physical pixels.
    tag_home: Vec2,
    /// What the last frame drew of it: the opening's picture, how far below
    /// its place the tag is (in the same) if it is shown, and where the gift
    /// is if a click on it now sends it away.
    shown: bool,
    tag_down: Option<f32>,
    /// How much of the tag is there: less than all as it fades.
    tag_left: f32,
    gift_at: Option<santa::present::Block>,
}

/// The shadow under what was opened in mid-air: as it was under the present
/// when that was clicked, from the middle of its foot and in its pixels; as the
/// last frame drew it, if it did; and its picture, with how wide the shadow in
/// that is.
struct Under {
    was: opening::Shade,
    now: Option<santa::present::Shadow>,
    tile: TileGpu,
    pixels: wgpu::Texture,
    drawn: Option<usize>,
}

/// The presents opened that are still to be seen, and what is to be in
/// the next ones for a test.
#[derive(Default)]
pub(super) struct Unwrapping {
    opened: Vec<Opened>,
    /// The gifts given last, the newest last (see `gift::pick`).
    lately: Vec<usize>,
    /// For tests: the gift, and the burst, the next present opened holds.
    next: Option<(usize, Option<opening::Burst>)>,
    /// The cookies let go last, the newest last (see `cookie::pick`), and for
    /// tests, which the next is.
    baked: Vec<usize>,
    next_cookie: Option<usize>,
    /// The sweets out of the parcels opened last, the newest last (see
    /// `sweets::pick`); for tests, which the next one has in it; and whether the
    /// half-price cookie has come out of one today.
    sweets: Vec<usize>,
    next_sweet: Option<usize>,
    halved: bool,
    /// Whether the pet has been told it is thrilled by one on show.
    thrilling: bool,
    /// Those had for the first time that are filled in on a card, in the order
    /// they were opened, and the cards that are up (see `collected`).
    pub(super) fillers: Vec<super::collected::Filler>,
    pub(super) cards: Vec<super::collected::Card>,
}

impl Unwrapping {
    /// Tell those that are to be filled in what has become of the gifts they
    /// are of: whether one was clicked away, or goes, or is gone.
    fn follow(&mut self, now: Instant) {
        for one in self.fillers.iter_mut().filter(|one| !one.eaten) {
            let opened = self.opened.iter().find(|opened| opened.of == one.of);
            let Some(opened) = opened else {
                one.gone();
                continue;
            };
            let since = opened.since(now);
            (one.opened, one.held) = (opened.opened, opened.held);
            let sent = opened.sent(now).map(|ago| since.saturating_sub(ago));
            one.follows(sent, opened.show.goes(since, opened.sent(now)));
        }
    }
}

#[cfg(test)]
impl super::presents::PresentView {
    /// How long ago the present opened last was clicked.
    pub(super) fn unwrapping_since(&self) -> Duration {
        let last = self.unwrapping.opened.last();
        last.map_or(Duration::MAX, |opened| opened.since(Instant::now()))
    }
}

impl Opened {
    fn since(&self, now: Instant) -> Duration {
        self.held
            .unwrap_or_else(|| now.saturating_duration_since(self.opened))
    }

    /// How long since it was clicked away, if it was, at `now`, and as
    /// the opening counts it: no further on than `since` is.
    fn sent(&self, now: Instant) -> Option<Duration> {
        let sent = self.sent?;
        let since_sent = now.saturating_duration_since(sent);
        Some(since_sent.min(self.since(now)))
    }

    fn is_cookie(&self) -> bool {
        matches!(self.show, Show::Cookie(_))
    }

    /// Its tag as it would best be, under the gift where that rests.
    fn tag_wanted(&self) -> Tag {
        let pixel = self.pixel as f32;
        let [_, (left, top, ..)] = self.show.resting(self.room);
        let (wide, high, plate) = self.tag_size;
        let plate = plate as f32 * pixel;
        let foot = Vec2::from(self.foot);
        // (Its place begins with a row to spare under the gift.)
        let corner = foot + Vec2::new(left as f32, (top + 1) as f32) * pixel;
        Tag {
            at: corner + Vec2::new(plate / 2.0, 0.0),
            size: Vec2::new(wide as f32, high as f32) * pixel,
            plate,
            pixel,
        }
    }

    /// Where its tag is, or will be.
    fn name(&self) -> Stretch {
        (self.tag_home, self.tag_home + self.tag_wanted().size)
    }

    /// Where the canvas's top-left corner is.
    fn origin(&self) -> Vec2 {
        let (_, (x, y)) = self.show.canvas();
        Vec2::new(self.corner.0, self.corner.1) - Vec2::new(x as f32, y as f32) * self.pixel as f32
    }
}

/// A stretch of the window, from its top-left corner to the opposite one, in
/// physical pixels.
pub(super) type Stretch = (Vec2, Vec2);

/// The tag with a gift's name, as it is to be placed: where the middle of
/// its plate's top edge would best be, how large it is, how wide the plate
/// is (with "NEW" beside it on its right, if it has that) and how large its
/// pixels are, all in physical pixels.
#[derive(Clone, Copy, Debug)]
struct Tag {
    at: Vec2,
    size: Vec2,
    plate: f32,
    pixel: f32,
}

/// Where a tag goes in a window of that size, its top-left corner, with the
/// tags in `names` there already, and never over what is in `never` (as a
/// present is not: the line being typed at above all).
///
/// Under its gift, on whole pixels and all of it in the window (at its
/// bottom edge, one with no room under the gift comes up over the gift's
/// foot). The gift came to rest where that is clear if there was such a
/// place near (see `opening::Room::clear_of`). Where there was none, as
/// near as can be to where it would be: under the other name, or, at the
/// bottom of the window, where there is no under, beside it; and over it,
/// which is over the gifts, only where that is a good deal nearer. If there
/// is no place clear of both, it is clear of `never` and over the other
/// names as little as can be; and only if there is none of that either is
/// it over something of `never`.
fn tag_placed(tag: &Tag, names: &[Stretch], never: &[Stretch], view: Vec2) -> Vec2 {
    let most = (view - tag.size).max(Vec2::ZERO).floor();
    let wanted = Vec2::new(tag.at.x - tag.plate / 2.0, tag.at.y).round();
    let wanted = wanted.clamp(Vec2::ZERO, most);
    // Where it would be, and beside each of what is there, on either side.
    let beside = |of: fn(Vec2) -> f32| {
        let ends = names.iter().chain(never).flat_map(move |(from, to)| {
            let before = of(*from) - of(tag.size) - tag.pixel;
            [before.floor(), (of(*to) + tag.pixel).ceil()]
        });
        let mut places: Vec<f32> = ends.collect();
        places.push(of(wanted));
        places
    };
    let (across, down) = (beside(|at| at.x), beside(|at| at.y));
    let over = |corner: Vec2, there: &[Stretch]| -> f32 {
        let shared = |(from, to): &Stretch| {
            let both = to.min(corner + tag.size) - from.max(corner);
            both.x.max(0.0) * both.y.max(0.0)
        };
        there.iter().map(shared).sum()
    };
    let cost = |corner: Vec2| {
        let off = corner - wanted;
        let far = off.x.abs() + off.y.max(0.0) / 2.0 + (-off.y).max(0.0) * 3.0;
        (over(corner, never) > 0.0, over(corner, names), far)
    };
    let in_view = |corner: &Vec2| corner.cmpge(Vec2::ZERO).all() && corner.cmple(most).all();
    across
        .iter()
        .flat_map(|x| down.iter().map(|y| Vec2::new(*x, *y)))
        .filter(in_view)
        .map(|corner| (cost(corner), corner))
        .min_by(|((a, b, c), _), ((x, y, z), _)| a.cmp(x).then(b.total_cmp(y)).then(c.total_cmp(z)))
        .map_or(wanted, |(_, corner)| corner)
}

impl Workspace {
    /// A present that was clicked has opened (`look` is how it was
    /// drawn): what is in it is chosen now, from a seed of its own, and
    /// its opening begins. `held` keeps it so far in, for a picture.
    pub(super) fn unwrap_present(&mut self, look: &santa::present::Look, held: Option<Duration>) {
        let seed = gift_seed(look.of);
        let dog = self
            .pet
            .as_ref()
            .is_some_and(|view| view.life.look().skin == pet::Skin::Shepherd);
        let (chosen, burst) = match self.gift.unwrapping.next.take() {
            Some((gift, burst)) => (gift, burst),
            None => (self.choose_gift(seed, dog), None),
        };
        let state = &mut self.gift.unwrapping;
        state.lately.push(chosen);
        let excess = state.lately.len().saturating_sub(gift::NOT_AGAIN);
        state.lately.drain(..excess);
        let plan = opening::Plan::new(seed, look.design, chosen, burst);
        self.come_out(look, held, plan);
    }

    /// What is in one that was clicked comes out of it as planned.
    fn come_out(
        &mut self,
        look: &santa::present::Look,
        held: Option<Duration>,
        mut plan: opening::Plan,
    ) {
        plan.floats = look.floats();
        let pixel = look.pixel;
        let size = pixel as f32;
        // The middle of its foot, and how far that is from the window's
        // edges (the title bar's lower edge above), in its pixels; and
        // from there, what the gift is to keep off: what a present is never
        // over (see `santa::present::Ground`), and the other gifts there
        // are, or are about to be; and of the presents that float, or beside
        // which it did, those near it.
        let foot = (look.x + look.size().0 / 2.0, look.y + look.size().1);
        let least = |length: f32| (length / size).floor() as i32;
        let most = |length: f32| (length / size).ceil() as i32;
        let ground = &self.gift.ground;
        let never: Vec<Stretch> = (ground.taken.iter().chain(&ground.passing))
            .map(|block| (block.from.into(), block.to.into()))
            .collect();
        let taken = never.iter().map(|(from, to)| {
            let (x0, y0) = (least(from.x - foot.0), least(from.y - foot.1));
            (x0, y0, most(to.x - foot.0), most(to.y - foot.1))
        });
        // (A cookie's name is soon gone, and keeps nothing away.)
        let others = (self.gift.unwrapping.opened.iter())
            .filter(|opened| opened.of != look.of && !opened.is_cookie())
            .flat_map(|opened| {
                let (dx, dy) = (least(opened.foot.0 - foot.0), least(opened.foot.1 - foot.1));
                (opened.show.resting(opened.room))
                    .map(|(x0, y0, x1, y1)| (x0 + dx, y0 + dy, x1 + dx, y1 + dy))
            });
        let beside = (self.gift.look.iter())
            .filter(|other| other.of != look.of && !other.over)
            .filter(|other| look.floats() || other.floats())
            // (A gift comes out as if there were no cookies.)
            .filter(|other| {
                look.kind() == santa::present::Kind::Cookie
                    || other.kind() != santa::present::Kind::Cookie
            })
            .map(|other| {
                let santa::present::Block { from, to } = other.bounds();
                let (x0, y0) = (least(from.0 - foot.0), least(from.1 - foot.1));
                (x0, y0, most(to.0 - foot.0), most(to.1 - foot.1))
            });
        let (taken, others): (Vec<opening::Area>, Vec<opening::Area>) =
            (taken.collect(), others.chain(beside).collect());
        let room = opening::Room {
            up: least(foot.1 - self.top_inset),
            down: least(self.viewport.1 as f32 - foot.1),
            left: least(foot.0),
            right: least(self.viewport.0 as f32 - foot.0),
            aside: (0, 0),
        }
        .clear_of(&plan, &taken, &others);
        self.show_opened(look, held, Show::Gift(plan), room, &never);
    }

    /// A parcel that was clicked has opened: what is in it is chosen now (see
    /// `sweets::contents`).
    pub(super) fn unwrap_parcel(&mut self, look: &santa::present::Look, held: Option<Duration>) {
        let Some(parcel) = santa::present::parcel_of(look.design) else {
            return;
        };
        let seed = gift_seed(look.of);
        let dog = self.pet_skin() == pet::Skin::Shepherd;
        let day = self.valentine().map(|(_, day)| day);
        let state = &mut self.gift.unwrapping;
        // (A day that has gone by, and another year's.)
        state.halved &= day == Some(crate::valentine::THE_DAY_AFTER);
        let had = &self.options.config.achievements;
        let mut things =
            sweets::contents(seed, parcel, day, state.halved, &state.sweets, |index| {
                let number = u64::from(SWEETS[index].number);
                had.has_now(achievements::Group::Valentines, number)
            });
        if let Some(sweet) = state.next_sweet.take() {
            things[0] = sweet;
        }
        state.halved |= things.contains(&sweets::half_price());
        for sweet in &things {
            state.sweets.push(*sweet);
        }
        let excess = state.sweets.len().saturating_sub(SWEETS.len());
        state.sweets.drain(..excess);
        let two = things.len() > 1;
        for (nth, sweet) in things.into_iter().enumerate() {
            let second = nth > 0;
            // (Each has a seed of its own: they do not hop as one.)
            let seed = if second { !seed } else { seed };
            let mut plan = opening::Plan::new(seed, look.design, sweet, None);
            (plan.dog, plan.second) = (dog, second);
            plan.beside = match (two, second) {
                (false, _) => 0,
                (true, false) => -opening::BESIDE,
                (true, true) => opening::BESIDE,
            };
            let of = look.of | if second { SECOND } else { 0 };
            self.come_out(&santa::present::Look { of, ..*look }, held, plan);
            if second && let Some(opened) = self.gift.unwrapping.opened.last_mut() {
                opened.opened += LATER;
                // (The pet speaks of the first.)
                opened.told = true;
                if let Some(under) = &mut opened.shadow {
                    under.was.strong = 0.0;
                }
            }
        }
    }

    /// A cookie that was clicked is eaten.
    pub(super) fn eat_cookie(&mut self, look: &santa::present::Look, held: Option<Duration>) {
        let Some(cookie) = santa::present::cookie_of(look.design) else {
            return;
        };
        let plan = eating::Plan::new(gift_seed(look.of), cookie);
        let ground = &self.gift.ground;
        let never: Vec<Stretch> = (ground.taken.iter().chain(&ground.passing))
            .map(|block| (block.from.into(), block.to.into()))
            .collect();
        let room = opening::Room::default();
        self.show_opened(look, held, Show::Cookie(plan), room, &never);
    }

    /// Keep what one that was clicked has to show from now on, `never` being
    /// what its name keeps off.
    fn show_opened(
        &mut self,
        look: &santa::present::Look,
        held: Option<Duration>,
        show: Show,
        room: opening::Room,
        never: &[Stretch],
    ) {
        let now = Instant::now();
        let pixel = look.pixel;
        let size = pixel as f32;
        let foot = (look.x + look.size().0 / 2.0, look.y + look.size().1);
        let ledges = &self.gift.ground.ledges;
        let on = ledges.iter().find_map(|ledge| match ledge.home {
            santa::present::Home::Window(session) if ledge.home == look.home => {
                Some((session, ledge.y))
            }
            _ => None,
        });
        let ((wide, high), _) = show.canvas();
        let (canvas, canvas_pixels) = self
            .scene
            .create_pixels(&self.gpu, wide as u32, high as u32);
        // (Whether it is new is known once it is counted.)
        let label = show.tag(None);
        let (tag, tag_pixels) =
            self.scene
                .create_pixels(&self.gpu, label.wide as u32, label.high as u32);
        Scene::write_pixels(&self.gpu, &tag_pixels, &label.rgba);
        let shadow = look.shadow.map(|shadow| {
            let (tile, pixels) = self.shadow_pixels();
            Under {
                was: opening::Shade {
                    middle: (shadow.at.0 - foot.0) / size,
                    top: (shadow.at.1 - foot.1) / size,
                    wide: shadow.wide as f32,
                    strong: shadow.opacity,
                },
                now: None,
                tile,
                pixels,
                drawn: None,
            }
        });
        let state = &mut self.gift.unwrapping;
        // (One opened again under the same number is not; but a test may
        // open one held, and then another.)
        state.opened.retain(|opened| opened.of != look.of);
        state.opened.push(Opened {
            of: look.of,
            show,
            corner: (look.x, look.y),
            pixel,
            room,
            on,
            foot,
            viewport: self.viewport,
            opened: now,
            held,
            sent: None,
            told: false,
            new: false,
            shadow,
            canvas,
            canvas_pixels,
            tag,
            tag_pixels,
            tag_glint: 0,
            tag_size: (label.wide, label.high, label.plate),
            drawn: None,
            tag_home: Vec2::ZERO,
            shown: false,
            tag_down: None,
            tag_left: 1.0,
            gift_at: None,
        });
        self.had(look.of);
        // (Now that it is known whether "NEW" is beside it.)
        self.place_tag(look.of, never);
        self.fill_in_new(look.of);
    }

    /// Have that one filled in on a card, if it was had for the first time and is
    /// of a group that has one (see `collected`).
    fn fill_in_new(&mut self, of: u64) {
        let opened = &self.gift.unwrapping.opened;
        let Some(at) = opened.iter().position(|one| one.of == of && one.new) else {
            return;
        };
        let (opened, [gift, name]) = (&opened[at], self.opened_rest(None)[at]);
        let (kept, number) = opened.show.had();
        let Some(within) = settings::filled_in(kept, number) else {
            return;
        };
        let named = opened.show.named_at();
        // (With the shadow under one that floats, which is under its name.)
        let under = opened
            .shadow
            .as_ref()
            .map_or(0, |_| 2 + santa::present::SHADOW.1);
        let name = (
            name.0,
            name.1 + Vec2::new(0.0, (under as u32 * opened.pixel) as f32),
        );
        let one = super::collected::Filler::new(of, (kept, within), opened.is_cookie(), named)
            .at((gift, name), opened.pixel)
            .since_then(opened.opened, opened.held);
        self.fill_in(one);
    }

    /// Which gift comes out of a present, drawn from a seed: see `gift::pick`.
    pub(super) fn choose_gift(&self, seed: u64, dog: bool) -> usize {
        let had = &self.options.config.achievements;
        gift::pick(seed, &self.gift.unwrapping.lately, dog, |index| {
            let number = u64::from(gift::GIFTS[index].number);
            had.has_now(achievements::Group::Gifts, number)
        })
    }

    /// Which cookie the sleigh lets go now, drawn from a seed: see
    /// `cookie::pick`.
    pub(super) fn choose_cookie(&mut self, seed: u64) -> usize {
        let state = &mut self.gift.unwrapping;
        if let Some(cookie) = state.next_cookie.take() {
            return cookie;
        }
        let had = &self.options.config.achievements;
        cookie::pick(seed, &state.baked, |index| {
            let number = u64::from(COOKIES[index].number);
            had.has_now(achievements::Group::Cookies, number)
        })
    }

    /// That one has been let go: it does not come again for a while.
    pub(super) fn cookie_gone(&mut self, cookie: usize) {
        let lately = &mut self.gift.unwrapping.baked;
        lately.push(cookie);
        let excess = lately.len().saturating_sub(cookie::NOT_AGAIN);
        lately.drain(..excess);
    }

    /// For tests: the next parcel opened has that in it.
    pub(super) fn next_sweet(&mut self, sweet: usize) {
        self.gift.unwrapping.next_sweet = Some(sweet);
    }

    /// For tests: the next cookie let go is that one.
    pub(super) fn next_cookie(&mut self, cookie: Option<usize>) {
        self.gift.unwrapping.next_cookie = cookie;
    }

    /// Whether a cookie is at a point, or was a moment ago, that is being
    /// eaten: a click there was meant for it, unless something has been opened
    /// over it meanwhile.
    pub(super) fn chewed_at(&self, point: Vec2, now: Instant) -> bool {
        if self.opened_at(point) {
            return false;
        }
        let opened = self.gift.unwrapping.opened.iter();
        let mut cookies = opened
            .filter(|opened| opened.is_cookie())
            .zip(self.cookies_eaten());
        cookies.any(|(opened, [(from, to), _])| {
            opened.since(now) < eating::CHEWED && point.cmpge(from).all() && point.cmplt(to).all()
        })
    }

    /// Find the tag with the name of the gift out of that present its place,
    /// clear of the names there are and of `never` (see `tag_placed`).
    ///
    /// Not of what the gift itself lies on, though, be it with ever so little of
    /// it: a present that a question has come under is opened there, and the
    /// name belongs right under the gift, not on it and not by itself at the
    /// foot of the window.
    fn place_tag(&mut self, of: u64, never: &[Stretch]) {
        let at = (self.gift.unwrapping.opened.iter()).position(|opened| opened.of == of);
        let gift = at.and_then(|at| Some(self.opened_rest(None).get(at)?[0]));
        let lies_on = |(from, to): &Stretch| {
            gift.is_some_and(|gift| {
                let shared = (to.min(gift.1) - from.max(gift.0)).max(Vec2::ZERO);
                shared.element_product() > 0.0
            })
        };
        let never: Vec<Stretch> = never.iter().filter(|one| !lies_on(one)).copied().collect();
        let view = Vec2::new(self.viewport.0 as f32, self.viewport.1 as f32);
        let opened = &mut self.gift.unwrapping.opened;
        // (A cookie's name is soon gone: a gift's does not make way for it.)
        let is_cookie = at.is_some_and(|at| opened[at].is_cookie());
        // (Two that come out of one parcel are side by side: their names keep a
        // little from each other.)
        let second = of & SECOND != 0;
        let names: Vec<Stretch> = (opened.iter())
            .filter(|other| other.of != of && (is_cookie || !other.is_cookie()))
            .map(|other| {
                let apart = Vec2::splat(if second { NAMES_APART } else { 0.0 });
                let (from, to) = other.name();
                let apart = apart * other.pixel as f32;
                (from - apart, to + apart)
            })
            .collect();
        if let Some(opened) = opened.iter_mut().find(|opened| opened.of == of) {
            opened.tag_home = tag_placed(&opened.tag_wanted(), &names, &never, view);
        }
    }

    /// Let the openings' time pass: put what each shows now in its
    /// picture where that has changed, have the pet say what a gift is as
    /// its name comes up, and take away those that are over. Returns what
    /// they need next.
    pub(super) fn tend_unwrapping(&mut self, now: Instant) -> santa::Next {
        let next = self.tend_opened(now);
        if !self.filling_in() {
            return next;
        }
        self.gift.unwrapping.follow(now);
        next.sooner(self.tend_cards(now))
    }

    fn tend_opened(&mut self, now: Instant) -> santa::Next {
        if self.gift.unwrapping.opened.is_empty() {
            self.thrill(false);
            return santa::Next::Nothing;
        }
        // Over at once with the rest of the winter things, and when what
        // it stood on is gone or has moved (see `still_under`).
        let pixel = self.present_pixel();
        let under: Vec<bool> = (self.gift.unwrapping.opened.iter())
            .map(|opened| pixel.is_some() && self.still_under(opened))
            .collect();
        let state = &mut self.gift.unwrapping;
        let mut kept = under.into_iter();
        state.opened.retain(|_| kept.next().unwrap_or(false));
        let mut next = santa::Next::Nothing;
        let mut told = Vec::new();
        let gpu = &self.gpu;
        state.opened.retain_mut(|opened| {
            // (A frame asked for at the moment the picture changes may come
            // a little before it: drawn so far ahead, it shows the change
            // then, rather than the same picture again and another frame
            // just after.)
            let ahead = |time: Duration| match opened.held {
                Some(_) => time,
                None => time + EARLY,
            };
            let (since, sent) = (ahead(opened.since(now)), opened.sent(now).map(ahead));
            let Some(moment) = opened.show.moment(since, sent) else {
                return false;
            };
            if since >= opened.show.named_at() && !opened.told {
                opened.told = true;
                told.push(match &opened.show {
                    Show::Gift(plan) => {
                        (santa::present::Kind::of(plan.design), plan.gift, plan.seed)
                    }
                    Show::Cookie(plan) => (santa::present::Kind::Cookie, plan.cookie, plan.seed),
                });
            }
            let frame = opened.show.frame(opened.room, since, sent);
            let Some(frame) = frame else {
                return false;
            };
            if opened.drawn != Some(moment) {
                Scene::write_pixels(gpu, &opened.canvas_pixels, &frame.rgba);
                opened.drawn = Some(moment);
                let glint = opened.show.badge_glint(since, sent);
                if opened.new && glint != opened.tag_glint {
                    let label = opened.show.tag(Some(glint));
                    Scene::write_pixels(gpu, &opened.tag_pixels, &label.rgba);
                    opened.tag_glint = glint;
                }
            }
            let origin = opened.origin();
            let size = opened.pixel as f32;
            let (from, to) = opened.name();
            let (foot, room, show) = (Vec2::from(opened.foot), opened.room, &opened.show);
            if let Some(under) = &mut opened.shadow {
                let (from, to) = ((from - foot) / size, (to - foot) / size);
                let name = (from.x as i32, from.y as i32, to.x as i32, to.y as i32);
                let gift = (frame.up, frame.left);
                let shade = show.shadow(room, under.was, name, since, gift);
                let at = foot + Vec2::new(shade.middle, shade.top) * size;
                let wide = shade.wide as usize;
                if under.drawn != Some(wide) {
                    let picture = santa::present::Shadow::picture(show.design(), wide);
                    Scene::write_pixels(gpu, &under.pixels, &picture);
                    under.drawn = Some(wide);
                }
                under.now = Some(santa::present::Shadow {
                    at: at.round().into(),
                    wide,
                    opacity: shade.strong,
                });
            }
            opened.shown = true;
            opened.tag_down = frame.tag.map(|down| (down * size).round());
            opened.tag_left = frame.left;
            opened.gift_at = frame.gift.map(|(x0, y0, x1, y1)| santa::present::Block {
                from: (origin.x + x0 as f32 * size, origin.y + y0 as f32 * size),
                to: (origin.x + x1 as f32 * size, origin.y + y1 as f32 * size),
            });
            let wants = match (opened.held, opened.show.wants(since, sent)) {
                (Some(_), _) | (_, opening::Wants::Nothing) => santa::Next::Nothing,
                (None, opening::Wants::Frames) => santa::Next::Flying,
                (None, opening::Wants::At(at)) => santa::Next::At(opened.opened + at),
            };
            next = next.sooner(wants);
            true
        });
        if let Some(view) = &mut self.pet {
            let dog = view.life.look().skin == pet::Skin::Shepherd;
            for (kind, which, seed) in told {
                match kind {
                    santa::present::Kind::Present => {
                        let remarks = gift::remarks(which, seed, dog);
                        view.life.unwrapped(now, &remarks);
                    }
                    santa::present::Kind::Cookie => {
                        if let Some(line) = cookie::remark(which, seed, dog) {
                            view.life.tasted(now, line);
                        }
                    }
                    santa::present::Kind::Parcel => {
                        if let Some(line) = sweets::remark(which, seed, dog) {
                            view.life.tasted(now, line);
                        }
                    }
                }
            }
        }
        // The shepherd is thrilled while a toy for him is on show: from its
        // name coming up until it goes, by itself or clicked away.
        let thrilled = self.pet.as_ref().is_some_and(|view| {
            view.life.look().skin == pet::Skin::Shepherd
                && (self.gift.unwrapping.opened.iter())
                    .any(|opened| opened.show.thrills(opened.since(now), opened.sent(now)))
        });
        self.thrill(thrilled);
        next
    }

    /// Tell the pet whether it is thrilled by a gift on show, when that
    /// changes.
    fn thrill(&mut self, on: bool) {
        if self.gift.unwrapping.thrilling == on {
            return;
        }
        self.gift.unwrapping.thrilling = on;
        if let Some(view) = &mut self.pet {
            view.life.thrilled(on);
        }
    }

    /// A present (`of`) has been opened, or a cookie eaten: what is had by it is
    /// counted in the settings file there and then, added to what the file says at that
    /// moment (another copy of the app open at once may have written to it
    /// since it was read), which is then read back; and one the file had no
    /// record of in this year's collection has "NEW" put on its tag. The file is written unasked, so
    /// not where it is not the app's to write (see `may_count_in`): then, and
    /// when writing it fails, the count is kept for this run only. The
    /// settings, if open, show it.
    fn had(&mut self, of: u64) {
        let mut opened = self.gift.unwrapping.opened.iter();
        let Some(show) = opened.find(|one| one.of == of).map(|one| &one.show) else {
            return;
        };
        let ((group, number), name) = (show.had(), show.name());
        let label = show.tag(Some(0));
        let at = achievements::now();
        let change = match show.given_by() {
            Some(shepherd) => crate::config::Change::Given {
                number,
                at,
                shepherd,
            },
            None => crate::config::Change::Opened { group, number, at },
        };
        let year = achievements::year_of(group.season(), at);
        let mut new = !(self.options.config.achievements).has_in(group, year, number);
        let path = self
            .options
            .config_path
            .clone()
            .filter(|path| may_count_in(path));
        let saved = path.is_some_and(|path| {
            let (before, problem) = Config::load(&path);
            if problem.is_none() {
                new = !before.achievements.has_in(group, year, number);
            }
            match Config::save(&path, &change) {
                Ok(()) => match Config::load(&path) {
                    (read, None) => {
                        self.options.config.achievements = read.achievements;
                        true
                    }
                    (_, Some(problem)) => {
                        log::warn!("could not read the settings back: {problem}");
                        false
                    }
                },
                Err(e) => {
                    log::warn!("could not count the {name} in the settings: {e:#}");
                    false
                }
            }
        });
        if !saved {
            self.options.config.apply(&change);
        }
        if new {
            let (tag, pixels) =
                self.scene
                    .create_pixels(&self.gpu, label.wide as u32, label.high as u32);
            Scene::write_pixels(&self.gpu, &pixels, &label.rgba);
            let mut opened = self.gift.unwrapping.opened.iter_mut();
            if let Some(opened) = opened.find(|opened| opened.of == of) {
                opened.new = true;
                opened.tag = tag;
                opened.tag_pixels = pixels;
                opened.tag_glint = 0;
                opened.tag_size = (label.wide, label.high, label.plate);
            }
        }
        if let Some(panel) = &mut self.settings {
            panel.achieved(self.options.config.achievements.clone());
            self.launcher_dirty = true;
        }
    }

    /// Whether what a present was opened on is still as it was: the
    /// app's window the same size, and the session's window it lay on (if
    /// it lay on one) still there and up, with its top edge where it was
    /// under the present. Otherwise the gift would be left in the air,
    /// over something else.
    fn still_under(&self, opened: &Opened) -> bool {
        if self.viewport != opened.viewport {
            return false;
        }
        let Some((session, edge)) = opened.on else {
            return true;
        };
        let Some(slot) = self.slot(session) else {
            return false;
        };
        let Some(pose) = self.shown_pose(slot) else {
            return false;
        };
        let window = self.tile_params(slot, pose, true);
        let [corner, opposite, ..] = Scene::corners(self.viewport, &window);
        (corner.y.min(opposite.y) - edge).abs() < 1.0
            && (corner.x.min(opposite.x)..=corner.x.max(opposite.x)).contains(&opened.foot.0)
    }

    /// The openings' tiles: the shadows of those opened in mid-air, each
    /// opening's picture, in the order they
    /// were opened, and then the tags over them all, each in its place.
    pub(super) fn unwrapping_tiles(&self) -> Vec<(&TileGpu, TileParams)> {
        let shown: Vec<&Opened> = (self.gift.unwrapping.opened.iter())
            .filter(|opened| opened.shown)
            .collect();
        let mut tiles = Vec::new();
        for opened in &shown {
            if let Some(under) = &opened.shadow
                && let Some(shadow) = &under.now
            {
                tiles.push((&under.tile, shadow_params(shadow, opened.pixel)));
            }
        }
        for opened in &shown {
            let ((wide, high), _) = opened.show.canvas();
            let canvas = Vec2::new(wide as f32, high as f32) * opened.pixel as f32;
            let center = opened.origin() + canvas / 2.0;
            tiles.push((
                &opened.canvas,
                TileParams::plain(center.extend(0.0), canvas),
            ));
        }
        for opened in &shown {
            let Some(down) = opened.tag_down else {
                continue;
            };
            let (from, to) = opened.name();
            let center = (from + to) / 2.0 + Vec2::new(0.0, down);
            let params = TileParams {
                opacity: opened.tag_left,
                ..TileParams::plain(center.extend(0.0), to - from)
            };
            tiles.push((&opened.tag, params));
        }
        tiles
    }

    /// The gift under a point that a click there sends away, if one is,
    /// as the last frame drew it.
    fn gift_under(&self, point: Vec2) -> Option<u64> {
        if self.opened_at(point) {
            return None;
        }
        let opened = self.gift.unwrapping.opened.iter().rev();
        opened
            .filter(|opened| opened.sent.is_none())
            .find(|opened| {
                opened.gift_at.is_some_and(|block| {
                    (block.from.0..block.to.0).contains(&point.x)
                        && (block.from.1..block.to.1).contains(&point.y)
                })
            })
            .map(|opened| opened.of)
    }

    /// Whether the pointer is on a gift that a click sends away, to be
    /// shown as a pointing hand.
    pub(super) fn over_gift(&self) -> bool {
        self.pointer_on_window() && self.gift_under(self.mouse).is_some()
    }

    /// A press of a mouse button where the pointer is: if it is on a gift
    /// that is out, the gift's, and the left button sends it away (the
    /// others do nothing). Returns whether it was the gift's; if not, it
    /// goes where it would have gone.
    pub(super) fn press_on_gift(&mut self, button: MouseButton) -> bool {
        let Some(of) = self.gift_under(self.mouse) else {
            return false;
        };
        if button == MouseButton::Left {
            self.send_gift(Some(of));
        }
        true
    }

    /// For tests: how far from its place over the box the gift opened last
    /// comes to rest.
    #[cfg(test)]
    pub(super) fn gift_aside(&self) -> Option<(i32, i32)> {
        let last = self.gift.unwrapping.opened.last();
        last.map(|opened| opened.room.aside)
    }

    /// For tests: whether the name of the gift opened last has "NEW".
    #[cfg(test)]
    pub(super) fn gift_is_new(&self) -> Option<bool> {
        let last = self.gift.unwrapping.opened.last();
        last.map(|opened| opened.new)
    }

    /// Where each gift that is out or about to be rests, and where its name
    /// is, in physical pixels.
    pub(super) fn gifts_rest(&self) -> Vec<[(Vec2, Vec2); 2]> {
        self.opened_rest(Some(false))
    }

    /// The same of the cookies that are being eaten.
    pub(super) fn cookies_eaten(&self) -> Vec<[(Vec2, Vec2); 2]> {
        self.opened_rest(Some(true))
    }

    /// The same of either, or of all, in the order they were opened.
    fn opened_rest(&self, cookies: Option<bool>) -> Vec<[(Vec2, Vec2); 2]> {
        let opened = self.gift.unwrapping.opened.iter();
        opened
            .filter(|opened| cookies.is_none_or(|cookies| opened.is_cookie() == cookies))
            .map(|opened| {
                let [(x0, y0, x1, y1), _] = opened.show.resting(opened.room);
                let at = |x: i32, y: i32| {
                    Vec2::from(opened.foot) + Vec2::new(x as f32, y as f32) * opened.pixel as f32
                };
                [(at(x0, y0), at(x1, y1)), opened.name()]
            })
            .collect()
    }

    /// For tests: so much time goes by for the presents opened.
    #[cfg(test)]
    pub(super) fn unwrapping_goes_by(&mut self, long: Duration) {
        for opened in &mut self.gift.unwrapping.opened {
            opened.opened = opened.opened.checked_sub(long).unwrap();
        }
        for one in &mut self.gift.unwrapping.fillers {
            one.opened = one.opened.checked_sub(long).unwrap();
        }
    }

    /// Send a gift away now: that one, or for a test the newest that can
    /// be. Returns whether there was one to send.
    fn send_gift(&mut self, of: Option<u64>) -> bool {
        let now = Instant::now();
        let opened = self.gift.unwrapping.opened.iter_mut().rev().find(|opened| {
            opened.sent.is_none()
                && opened.show.clickable(opened.since(now))
                && of.is_none_or(|of| opened.of == of)
        });
        match opened {
            Some(opened) => {
                opened.sent = Some(now);
                // (Kept in place for a picture, it goes from where it is.)
                if let Some(held) = opened.held {
                    opened.opened = now.checked_sub(held).unwrap_or(now);
                    opened.held = None;
                }
                true
            }
            None => false,
        }
    }

    /// For tests: `gift:GIFT[:BURST]` has the next present opened hold
    /// that gift (by its number from one or its name, with dashes for
    /// spaces), opening with that burst; `send` clicks away the newest
    /// gift that is out.
    pub(super) fn unwrapping_command(&mut self, verb: &str, rest: &[&str]) -> Result<()> {
        match verb {
            "gift" => {
                let usage = || {
                    let bursts: Vec<&str> = opening::Burst::ALL.iter().map(|b| b.name()).collect();
                    anyhow::anyhow!(
                        "present:gift:GIFT[:BURST]: GIFT is 1 to {} or a name such as teddy-bear; BURST one of {}",
                        GIFTS.len(),
                        bursts.join(", ")
                    )
                };
                let (Some(gift), more) = (rest.first(), &rest[rest.len().min(1)..]) else {
                    return Err(usage());
                };
                let gift = gift::named(gift).ok_or_else(usage)?;
                let burst = match more {
                    [] => None,
                    [burst] => Some(opening::Burst::named(burst).ok_or_else(usage)?),
                    _ => return Err(usage()),
                };
                self.gift.unwrapping.next = Some((gift, burst));
                Ok(())
            }
            "send" => {
                if !rest.is_empty() {
                    anyhow::bail!("present:send takes nothing after it");
                }
                if !self.send_gift(None) {
                    anyhow::bail!("present:send: no gift is out to click away");
                }
                Ok(())
            }
            _ => anyhow::bail!("present:{verb}: not a step"),
        }
    }

    /// The openings, for diagnostics: how many, and for each what it
    /// holds, or which cookie is eaten, how it goes, what part of it is under way and, while a
    /// click on the gift sends it away, where to click; and where its name
    /// is, while that is shown (its corner and size; all in points).
    pub(super) fn describe_unwrapping(&self) -> String {
        let now = Instant::now();
        let each: Vec<String> = self
            .gift
            .unwrapping
            .opened
            .iter()
            .map(|opened| {
                let (since, sent) = (opened.since(now), opened.sent(now));
                let mut line = format!(
                    "{} {:.1}s{}",
                    opened.show.describe(since, sent),
                    since.as_secs_f32(),
                    if opened.held.is_some() { " (held)" } else { "" }
                );
                if let Some(block) = opened.gift_at {
                    line.push_str(&format!(
                        " middle={:.0},{:.0}",
                        (block.from.0 + block.to.0) / 2.0 / self.scale,
                        (block.from.1 + block.to.1) / 2.0 / self.scale,
                    ));
                }
                if opened.tag_down.is_some() {
                    let (from, to) = opened.name();
                    let (at, size) = (from / self.scale, (to - from) / self.scale);
                    line.push_str(&format!(
                        " name={:.0},{:.0} {:.0}x{:.0}",
                        at.x, at.y, size.x, size.y
                    ));
                }
                line
            })
            .collect();
        match each.len() {
            0 => "opened: none".to_owned(),
            count => format!("opened: {count}: {}", each.join("; ")),
        }
    }
}

/// Whether a gift may be counted in the settings file unasked: as for the
/// prompts suggested to it (see `config::suggest_prompts`), not in one
/// made read-only, nor in place of a link to a file that is not there.
/// (One that cannot be read as it stands is not written either: see
/// `config::edit_document`.)
pub(super) fn may_count_in(path: &std::path::Path) -> bool {
    let dangling = std::fs::metadata(path).is_err() && std::fs::symlink_metadata(path).is_ok();
    let read_only = std::fs::metadata(path).is_ok_and(|file| file.permissions().readonly());
    !dangling && !read_only
}

/// What the second thing out of a parcel is known by besides which parcel that
/// was; and how long after the first it comes out.
const SECOND: u64 = 1 << 40;
const LATER: Duration = Duration::from_millis(400);
/// How far the second one's name keeps from the first's, in their pixels, besides
/// the one any name does.
const NAMES_APART: f32 = 2.0;
/// How far ahead of the clock an opening is drawn: more than a frame asked
/// for at a moment comes before it, and far less than any eye could see.
pub(super) const EARLY: Duration = Duration::from_millis(4);

/// A present's own seed, made when it is opened: from which it is of all
/// there have been and the clock, so that no two are alike.
fn gift_seed(of: u64) -> u64 {
    let wall = santa::present::wall();
    (wall * 1000.0) as u64 ^ of.wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: Vec2 = Vec2::new(2600.0, 1600.0);

    /// A tag two or three words long, on one line or two, with "NEW" beside
    /// it, for a gift with its middle there.
    fn tag(x: f32, y: f32, letters: usize, lines: usize) -> Tag {
        let (plate, high) = (letters * 4 + 3, 3 + lines * 6);
        Tag {
            at: Vec2::new(x, y),
            size: Vec2::new((plate + 14) as f32, high as f32) * 4.0,
            plate: plate as f32 * 4.0,
            pixel: 4.0,
        }
    }

    /// Where they are placed one after another, off `never`.
    fn one_by_one(tags: &[Tag], never: &[Stretch], view: Vec2) -> Vec<Stretch> {
        let mut names: Vec<Stretch> = Vec::new();
        for tag in tags {
            let corner = tag_placed(tag, &names, never, view);
            names.push((corner, corner + tag.size));
        }
        names
    }

    fn meet(a: &Stretch, b: &Stretch) -> bool {
        a.0.cmplt(b.1).all() && b.0.cmplt(a.1).all()
    }

    /// Where they are placed, each in the window and none over another.
    fn placed(tags: &[Tag], view: Vec2) -> Vec<Vec2> {
        let names = one_by_one(tags, &[], view);
        let corners: Vec<Vec2> = names.iter().map(|(from, _)| *from).collect();
        assert_eq!(corners.len(), tags.len());
        for (index, (tag, from)) in tags.iter().zip(&corners).enumerate() {
            let to = *from + tag.size;
            assert_eq!(from.fract(), Vec2::ZERO);
            assert!(from.cmpge(Vec2::ZERO).all() && to.cmple(view).all());
            for (other, at) in tags.iter().zip(&corners).skip(index + 1) {
                let apart = at.cmpge(to).any() || (*at + other.size).cmple(*from).any();
                assert!(apart, "{corners:?}");
            }
        }
        corners
    }

    /// Presents that lay side by side at the bottom of a window 1300 by 800
    /// points, or of a small one, and were all opened at once: where their
    /// gifts come to rest is chosen as `unwrap_present` chooses it, clear of
    /// the line typed at over them and of each other where there is room for
    /// that near, and clear of the line at least where there is not. In a
    /// window of an ordinary size no gift is on the line and no name, and no
    /// name hides another; in the smallest, where a gift has no room but on
    /// the line, the names are off it all the same.
    #[test]
    fn however_many_are_opened_at_the_bottom_none_is_on_the_line_and_no_name_hides_another() {
        use crate::santa::gift::GIFTS;
        const PIXEL: f32 = 4.0;
        let shift = |(x0, y0, x1, y1): opening::Area, dx: i32, dy: i32| {
            (x0 + dx, y0 + dy, x1 + dx, y1 + dy)
        };
        for (view, typed) in [
            (Vec2::new(2600.0, 1600.0), (420.0, 1423.0, 2540.0, 1451.0)),
            (Vec2::new(1056.0, 300.0), (356.0, 170.0, 1010.0, 198.0)),
        ] {
            let small = view.x < 2000.0;
            let never = [(Vec2::new(typed.0, typed.1), Vec2::new(typed.2, typed.3))];
            for count in 2..=5usize {
                let (mut hidden, mut on_the_line) = (0, 0);
                for seed in 0..60u64 {
                    // (As close as two boxes of the usual width lie.)
                    let first = view.x / 2.0 - 52.0 * (count as f32 - 1.0);
                    let mut rest: Vec<(opening::Plan, opening::Room, f32)> = Vec::new();
                    for nth in 0..count {
                        let gift = (seed as usize * 7 + nth * 11) % GIFTS.len();
                        let plan = opening::Plan::new(seed + nth as u64, nth, gift, None);
                        let foot = first + 104.0 * nth as f32;
                        let least = |length: f32| (length / PIXEL).floor() as i32;
                        let (x0, y0, x1, y1) = typed;
                        let line = (
                            least(x0 - foot),
                            least(y0 - view.y),
                            least(x1 - foot) + 1,
                            least(y1 - view.y) + 1,
                        );
                        let others = rest.iter().flat_map(|(plan, room, at)| {
                            let dx = least(at - foot);
                            opening::resting(plan, *room).map(|area| shift(area, dx, 0))
                        });
                        let others: Vec<opening::Area> = others.collect();
                        let room = opening::Room {
                            up: least(view.y - 56.0),
                            down: 0,
                            left: least(foot),
                            right: least(view.x - foot),
                            aside: (0, 0),
                        };
                        rest.push((plan, room.clear_of(&plan, &[line], &others), foot));
                    }
                    // The tags as those places alone would have them.
                    let tags: Vec<Tag> = rest
                        .iter()
                        .map(|(plan, room, foot)| {
                            let [_, (x0, y0, x1, y1)] = opening::resting(plan, *room);
                            let (plate, high) = opening::tag_size(plan.gift);
                            assert!(y1 > y0);
                            Tag {
                                at: Vec2::new(
                                    foot + (x0 as f32 + plate as f32 / 2.0) * PIXEL,
                                    view.y + (y0 + 1) as f32 * PIXEL,
                                ),
                                size: Vec2::new((x1 - x0) as f32, high as f32) * PIXEL,
                                plate: plate as f32 * PIXEL,
                                pixel: PIXEL,
                            }
                        })
                        .collect();
                    let names = one_by_one(&tags, &never, view);
                    for (index, name) in names.iter().enumerate() {
                        assert!(!meet(name, &never[0]), "{view:?} {count} {seed}: {name:?}");
                        assert!(name.0.cmpge(Vec2::ZERO).all() && name.1.cmple(view).all());
                        hidden += usize::from(names[..index].iter().any(|other| meet(name, other)));
                    }
                    on_the_line += (rest.iter())
                        .filter(|(plan, room, foot)| {
                            let [(x0, y0, x1, y1), _] = opening::resting(plan, *room);
                            let at = |x: i32, y: i32| {
                                Vec2::new(*foot, view.y) + Vec2::new(x as f32, y as f32) * PIXEL
                            };
                            meet(&(at(x0, y0), at(x1, y1)), &never[0])
                        })
                        .count();
                    // (With no line there, none hides another anywhere.)
                    placed(&tags, view);
                }
                assert_eq!(hidden, 0, "{view:?} {count}");
                assert_eq!(on_the_line > 0, small, "{view:?} {count}: {on_the_line}");
            }
        }
    }

    #[test]
    fn a_name_is_off_the_line_even_where_it_is_over_another_for_it() {
        // A window hardly higher than two names, the line through its middle
        // and a name above it and below it, all across.
        let view = Vec2::new(500.0, 200.0);
        let line = (Vec2::new(0.0, 90.0), Vec2::new(500.0, 110.0));
        let names = [
            (Vec2::new(0.0, 20.0), Vec2::new(500.0, 76.0)),
            (Vec2::new(0.0, 130.0), Vec2::new(500.0, 200.0)),
        ];
        let one = tag(250.0, 90.0, 9, 1);
        let corner = tag_placed(&one, &names, &[line], view);
        let there = (corner, corner + one.size);
        assert!(!meet(&there, &line), "{there:?}");
        assert!(names.iter().any(|name| meet(&there, name)));
        // With all of the window to be kept off, it keeps off the names.
        let all = (Vec2::ZERO, view);
        let corner = tag_placed(&one, &names, &[all], view);
        let there = (corner, corner + one.size);
        assert!(!names.iter().any(|name| meet(&there, name)), "{there:?}");
        // With the line where it would be and nothing else, it is just under
        // it or just over it.
        let corner = tag_placed(&one, &[], &[line], view);
        assert_eq!(corner.y, 110.0 + one.pixel);
    }

    #[test]
    fn the_names_of_gifts_side_by_side_can_all_be_read_at_the_bottom_too() {
        // One alone is right under its gift, the plate in the middle; at the
        // bottom of the window it comes up as far as it takes.
        let alone = tag(1300.0, 700.0, 9, 1);
        let right_under = Vec2::new(1300.0 - alone.plate / 2.0, 700.0);
        assert_eq!(placed(&[alone], VIEW), [right_under]);
        let low = tag(1300.0, 1590.0, 9, 1);
        assert_eq!(placed(&[low], VIEW)[0].y, 1600.0 - low.size.y);
        // Side by side on a window: the later goes under the other.
        let two = [tag(1300.0, 300.0, 9, 1), tag(1400.0, 300.0, 8, 2)];
        let at = placed(&two, VIEW);
        assert_eq!(at[1].x, 1400.0 - two[1].plate / 2.0);
        assert_eq!(at[1].y, 300.0 + two[0].size.y + 4.0);
        // Side by side at the bottom, where there is no under: beside it, as
        // near as can be, and as low. (They lay one over the other.)
        let two = [tag(1160.0, 1560.0, 8, 2), tag(1290.0, 1560.0, 9, 1)];
        let at = placed(&two, VIEW);
        assert_eq!(at[1].x, at[0].x + two[0].size.x + 4.0);
        assert_eq!(at[1].y, 1560.0);
        // In the corner, where there is no room on that side either, on the
        // other or over it.
        for x in [2500.0, 2560.0] {
            placed(&[tag(x, 1560.0, 8, 2), tag(x + 30.0, 1560.0, 9, 1)], VIEW);
        }
        // Five, as many as there may be, anywhere along the bottom or on a
        // window, in a large window and in the smallest there are any in.
        for view in [VIEW, Vec2::new(1056.0, 300.0)] {
            for seed in 0..400usize {
                let tags: Vec<Tag> = (0..5)
                    .map(|nth| {
                        let roll =
                            |salt: usize| (seed * 7919 + nth * 104_729 + salt * 1_299_709) % 997;
                        let x = 60.0 + roll(1) as f32 / 997.0 * (view.x - 120.0);
                        let y = if roll(2) % 2 == 0 {
                            view.y - 40.0
                        } else {
                            120.0
                        };
                        tag(x, y, 3 + roll(3) % 8, 1 + roll(4) % 2)
                    })
                    .collect();
                placed(&tags, view);
            }
        }
    }
}
