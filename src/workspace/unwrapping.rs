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
//! is on show on its own for seven seconds, and then goes. A left click
//! on the gift once it is out sends it away at once, and a press of
//! another button there does nothing; a click anywhere else goes where it
//! would have gone. An opening is the user's doing, not a visit: it is
//! in no queue, and it may lie over nearly anything. Where its gift comes
//! to rest is chosen at the click, clear of what a present is never over
//! (the line being typed at above all) and of other gifts if there is a
//! place near (see `opening::Room::clear_of`), and it stays there: it does
//! not jump aside for a line typed at only later.
//!
//! Once the gift is out of the box (as a click on it may send it away:
//! `opening::CLICKABLE`, 1.75 seconds after the click), it counts as
//! opened, and is written to the settings file there and then (see
//! `config::achievements`); if the file had no record of it before, its
//! tag says "NEW" (the tag first shows at `opening::NAMED_AT`, after). While a toy for
//! a dog is on show and the pet is the shepherd, he is thrilled by it
//! (see `pet::Pet::thrilled`) from when its name comes up until it starts
//! to go, by itself or clicked away.
//!
//! Frames: every frame while something of it moves; while the gift waits,
//! one each time it bobs, glints or twinkles; none once it is gone. It is
//! all over at once when the winter things are (out of season, Snow off,
//! the window hidden or too small), and when what it was opened on is not
//! as it was: the window resized, or the session window it lay on closed,
//! put away or moved from under it.

use super::*;
use crate::pet;
use crate::santa::gift::{self, GIFTS, opening};

/// One present opened.
pub(super) struct Opened {
    /// Which present it was (see `present::Look::of`).
    of: u64,
    plan: opening::Plan,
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
    /// Whether the file had no record of it before it came out, and so
    /// its tag has "NEW"; and whether it has been counted.
    new: bool,
    counted: bool,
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
    /// What the last frame drew of it: the opening's picture and the
    /// tag, where the tag is, and where the gift is if a click on it now
    /// sends it away.
    shown: bool,
    tag_at: Option<Vec2>,
    gift_at: Option<santa::present::Block>,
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
    /// Whether the pet has been told it is thrilled by one on show.
    thrilling: bool,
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

    /// Where the canvas's top-left corner is.
    fn origin(&self) -> Vec2 {
        let (x, y) = opening::PRESENT_AT;
        Vec2::new(self.corner.0, self.corner.1) - Vec2::new(x as f32, y as f32) * self.pixel as f32
    }
}

impl Workspace {
    /// A present that was clicked has opened (`look` is how it was
    /// drawn): what is in it is chosen now, from a seed of its own, and
    /// its opening begins. `held` keeps it so far in, for a picture.
    pub(super) fn unwrap_present(&mut self, look: &santa::present::Look, held: Option<Duration>) {
        let now = Instant::now();
        let seed = gift_seed(look.of);
        let dog = self
            .pet
            .as_ref()
            .is_some_and(|view| view.life.look().skin == pet::Skin::Shepherd);
        let state = &mut self.gift.unwrapping;
        let (chosen, burst) = match state.next.take() {
            Some((gift, burst)) => (gift, burst),
            None => (gift::pick(seed, &state.lately, dog), None),
        };
        state.lately.push(chosen);
        let excess = state.lately.len().saturating_sub(gift::NOT_AGAIN);
        state.lately.drain(..excess);
        let plan = opening::Plan::new(seed, look.design, chosen, burst);
        let pixel = look.pixel;
        let size = pixel as f32;
        // The middle of its foot, and how far that is from the window's
        // edges (the title bar's lower edge above), in its pixels; and
        // from there, what the gift is to keep off: what a present is never
        // over (see `santa::present::Ground`), and the other gifts there
        // are, or are about to be.
        let foot = (look.x + look.size().0 / 2.0, look.y + look.size().1);
        let least = |length: f32| (length / size).floor() as i32;
        let most = |length: f32| (length / size).ceil() as i32;
        let taken = self.gift.ground.taken.iter().map(|block| {
            let (from, to) = (block.from, block.to);
            let (x0, y0) = (least(from.0 - foot.0), least(from.1 - foot.1));
            (x0, y0, most(to.0 - foot.0), most(to.1 - foot.1))
        });
        let others = (self.gift.unwrapping.opened.iter())
            .filter(|opened| opened.of != look.of)
            .flat_map(|opened| {
                let (dx, dy) = (least(opened.foot.0 - foot.0), least(opened.foot.1 - foot.1));
                opening::resting(&opened.plan, opened.room)
                    .map(|(x0, y0, x1, y1)| (x0 + dx, y0 + dy, x1 + dx, y1 + dy))
            });
        let off: Vec<opening::Area> = taken.chain(others).collect();
        let room = opening::Room {
            up: least(foot.1 - self.top_inset),
            down: least(self.viewport.1 as f32 - foot.1),
            left: least(foot.0),
            right: least(self.viewport.0 as f32 - foot.0),
            aside: (0, 0),
        }
        .clear_of(&plan, &off);
        let ledges = &self.gift.ground.ledges;
        let on = ledges.iter().find_map(|ledge| match ledge.home {
            santa::present::Home::Window(session) if ledge.home == look.home => {
                Some((session, ledge.y))
            }
            _ => None,
        });
        let (canvas, canvas_pixels) =
            self.scene
                .create_pixels(&self.gpu, opening::WIDTH as u32, opening::HEIGHT as u32);
        // (Whether it is new is known once it is counted.)
        let label = opening::tag(chosen, None);
        let (tag, tag_pixels) =
            self.scene
                .create_pixels(&self.gpu, label.wide as u32, label.high as u32);
        Scene::write_pixels(&self.gpu, &tag_pixels, &label.rgba);
        let state = &mut self.gift.unwrapping;
        // (One opened again under the same number is not; but a test may
        // open one held, and then another.)
        state.opened.retain(|opened| opened.of != look.of);
        state.opened.push(Opened {
            of: look.of,
            plan,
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
            counted: false,
            canvas,
            canvas_pixels,
            tag,
            tag_pixels,
            tag_glint: 0,
            tag_size: (label.wide, label.high, label.plate),
            drawn: None,
            shown: false,
            tag_at: None,
            gift_at: None,
        });
    }

    /// Let the openings' time pass: put what each shows now in its
    /// picture where that has changed, have the pet say what a gift is as
    /// its name comes up, and take away those that are over. Returns what
    /// they need next.
    pub(super) fn tend_unwrapping(&mut self, now: Instant) -> santa::Next {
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
        let mut had = Vec::new();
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
            // (Counted even if no frame came while it was on show.)
            if since >= opening::CLICKABLE && !opened.counted {
                opened.counted = true;
                had.push((opened.of, opened.plan.gift));
            }
            let Some(moment) = opening::moment(since, sent) else {
                return false;
            };
            if since >= opening::NAMED_AT && !opened.told {
                opened.told = true;
                told.push((opened.plan.gift, opened.plan.seed));
            }
            let frame = opening::frame(&opened.plan, opened.room, since, sent);
            let Some(frame) = frame else {
                return false;
            };
            if opened.drawn != Some(moment) {
                Scene::write_pixels(gpu, &opened.canvas_pixels, &frame.rgba);
                opened.drawn = Some(moment);
                let glint = opening::badge_glint(since, sent);
                if opened.new && glint != opened.tag_glint {
                    let label = opening::tag(opened.plan.gift, Some(glint));
                    Scene::write_pixels(gpu, &opened.tag_pixels, &label.rgba);
                    opened.tag_glint = glint;
                }
            }
            let origin = opened.origin();
            let size = opened.pixel as f32;
            opened.shown = true;
            opened.tag_at = frame.tag.map(|(x, y)| origin + Vec2::new(x, y) * size);
            opened.gift_at = frame.gift.map(|(x0, y0, x1, y1)| santa::present::Block {
                from: (origin.x + x0 as f32 * size, origin.y + y0 as f32 * size),
                to: (origin.x + x1 as f32 * size, origin.y + y1 as f32 * size),
            });
            let wants = match (opened.held, opening::wants(since, sent)) {
                (Some(_), _) | (_, opening::Wants::Nothing) => santa::Next::Nothing,
                (None, opening::Wants::Frames) => santa::Next::Flying,
                (None, opening::Wants::At(at)) => santa::Next::At(opened.opened + at),
            };
            next = match (next, wants) {
                (santa::Next::Flying, _) | (_, santa::Next::Flying) => santa::Next::Flying,
                (santa::Next::At(a), santa::Next::At(b)) => santa::Next::At(a.min(b)),
                (santa::Next::Nothing, other) | (other, santa::Next::Nothing) => other,
            };
            true
        });
        if let Some(view) = &mut self.pet {
            let dog = view.life.look().skin == pet::Skin::Shepherd;
            for (gift, seed) in told {
                view.life.unwrapped(now, &gift::remarks(gift, seed, dog));
            }
        }
        // The shepherd is thrilled while a toy for him is on show: from its
        // name coming up until it goes, by itself or clicked away.
        let thrilled = self.pet.as_ref().is_some_and(|view| {
            view.life.look().skin == pet::Skin::Shepherd
                && self.gift.unwrapping.opened.iter().any(|opened| {
                    let since = opened.since(now);
                    GIFTS[opened.plan.gift].kind == gift::Kind::Dog
                        && since >= opening::NAMED_AT
                        && opening::part(since, opened.sent(now))
                            .is_some_and(|part| part != opening::Part::Going)
                })
        });
        self.thrill(thrilled);
        if !had.is_empty() {
            self.had_gifts(&had);
        }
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

    /// Gifts have come out of their boxes (these presents', holding these
    /// gifts): each is counted in the settings file there and then, added
    /// to what the file says at that moment (another copy of the app open
    /// at once may have written to it since it was read), which is then
    /// read back; and one the file had no record of has "NEW" put on its
    /// tag. The file is written unasked, so not where it is not the app's
    /// to write (see `may_count_in`): then, and when writing it fails, the
    /// count is kept for this run only. The settings, if open, show it.
    fn had_gifts(&mut self, presents: &[(u64, usize)]) {
        for (of, gift) in presents {
            let number = u64::from(GIFTS[*gift].number);
            let change = crate::config::Change::Opened {
                number,
                at: crate::config::achievements::now(),
            };
            let mut new = !self.options.config.achievements.has(number);
            let path = self
                .options
                .config_path
                .clone()
                .filter(|path| may_count_in(path));
            let saved = path.is_some_and(|path| {
                let (before, problem) = Config::load(&path);
                if problem.is_none() {
                    new = !before.achievements.has(number);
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
                        log::warn!("could not count the gift in the settings: {e:#}");
                        false
                    }
                }
            });
            if !saved {
                self.options.config.apply(&change);
            }
            if new {
                let label = opening::tag(*gift, Some(0));
                let (tag, pixels) =
                    self.scene
                        .create_pixels(&self.gpu, label.wide as u32, label.high as u32);
                Scene::write_pixels(&self.gpu, &pixels, &label.rgba);
                if let Some(opened) = self
                    .gift
                    .unwrapping
                    .opened
                    .iter_mut()
                    .find(|opened| opened.of == *of)
                {
                    opened.new = true;
                    opened.tag = tag;
                    opened.tag_pixels = pixels;
                    opened.tag_glint = 0;
                    opened.tag_size = (label.wide, label.high, label.plate);
                    // (Drawn again, with its glint where it is now.)
                    opened.drawn = None;
                }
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

    /// The openings' tiles: each opening's picture, in the order they
    /// were opened, and then the tags over them all. A tag that would
    /// cover one before it (presents opened side by side) goes under that
    /// one instead.
    pub(super) fn unwrapping_tiles(&self) -> Vec<(&TileGpu, TileParams)> {
        let shown: Vec<&Opened> = (self.gift.unwrapping.opened.iter())
            .filter(|opened| opened.shown)
            .collect();
        let mut tiles = Vec::new();
        for opened in &shown {
            let canvas =
                Vec2::new(opening::WIDTH as f32, opening::HEIGHT as f32) * opened.pixel as f32;
            let center = opened.origin() + canvas / 2.0;
            tiles.push((
                &opened.canvas,
                TileParams::plain(center.extend(0.0), canvas),
            ));
        }
        let mut placed: Vec<(Vec2, Vec2)> = Vec::new();
        for opened in &shown {
            let Some(at) = opened.tag_at else {
                continue;
            };
            let (wide, high, plate) = opened.tag_size;
            let pixel = opened.pixel as f32;
            let tag = Vec2::new(wide as f32, high as f32) * pixel;
            // The plate in the middle, on whole pixels, and all of it
            // within the window's width.
            let most = (self.viewport.0 as f32 - tag.x).max(0.0);
            let left = (at.x - plate as f32 * pixel / 2.0).round().clamp(0.0, most);
            let mut corner = Vec2::new(left, at.y.round());
            // (Each move is down, past one there already: at most as many
            // moves as there are.)
            for _ in 0..placed.len() {
                let Some((_, below)) = placed.iter().find(|(from, to)| {
                    corner.x < to.x
                        && from.x < corner.x + tag.x
                        && corner.y < to.y
                        && from.y < corner.y + tag.y
                }) else {
                    break;
                };
                corner.y = below.y + pixel;
            }
            // Within the window's height too: at its bottom edge, a tag
            // with no room under the gift comes up over the gift's foot.
            corner.y = corner.y.min(self.viewport.1 as f32 - tag.y).max(0.0);
            placed.push((corner, corner + tag));
            tiles.push((
                &opened.tag,
                TileParams::plain((corner + tag / 2.0).extend(0.0), tag),
            ));
        }
        tiles
    }

    /// The gift under a point that a click there sends away, if one is,
    /// as the last frame drew it.
    fn gift_under(&self, point: Vec2) -> Option<u64> {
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
        self.mouse_inside && !self.panel_open() && self.gift_under(self.mouse).is_some()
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

    /// Send a gift away now: that one, or for a test the newest that can
    /// be. Returns whether there was one to send.
    fn send_gift(&mut self, of: Option<u64>) -> bool {
        let now = Instant::now();
        let opened = self.gift.unwrapping.opened.iter_mut().rev().find(|opened| {
            opened.sent.is_none()
                && opened.since(now) >= opening::CLICKABLE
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
    /// holds, how it goes, what part of it is under way and, while a
    /// click on the gift sends it away, where to click (in points).
    pub(super) fn describe_unwrapping(&self) -> String {
        let now = Instant::now();
        let each: Vec<String> = self
            .gift
            .unwrapping
            .opened
            .iter()
            .map(|opened| {
                let (since, sent) = (opened.since(now), opened.sent(now));
                let part = opening::part(since, sent).map_or("over", |part| part.name());
                let mut line = format!(
                    "{} {part} {:.1}s{}",
                    opened.plan.describe(),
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
fn may_count_in(path: &std::path::Path) -> bool {
    let dangling = std::fs::metadata(path).is_err() && std::fs::symlink_metadata(path).is_ok();
    let read_only = std::fs::metadata(path).is_ok_and(|file| file.permissions().readonly());
    !dangling && !read_only
}

/// How far ahead of the clock an opening is drawn: more than a frame asked
/// for at a moment comes before it, and far less than any eye could see.
const EARLY: Duration = Duration::from_millis(4);

/// A present's own seed, made when it is opened: from which it is of all
/// there have been and the clock, so that no two are alike.
fn gift_seed(of: u64) -> u64 {
    let wall = santa::present::wall();
    (wall * 1000.0) as u64 ^ of.wrapping_mul(0x9e37_79b9_7f4a_7c15)
}
