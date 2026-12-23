//! Cupid, who flies across the top of the window from its left to its right,
//! as the sleigh does in the winter.
//!
//! There are three of him (`Form`): the classic one, with his bow drawn; the
//! pet itself, Pixel or the shepherd, in a wig and wings, which is gone from its corner
//! while it flies; and, on the day itself, him on a cloud heaped with parcels
//! that two doves draw. On an ordinary day the pet flies two times in five and
//! the classic one the others; on the day itself the pet flies one time in four and the cloud the
//! others. With the pet put away it does not fly at all.
//!
//! On his way he lets a parcel go, a letter on his arrow or a heart-shaped
//! box: by himself on about one flight in two, on the day itself on every
//! one, and whenever he is clicked before he has. Never two on one flight.

use super::{Call, Figure, Frames, Plan, Scene, Shape, Stage, THE_DAY, art, chance};
use crate::{pet::Skin, valentine::parcels::Parcel};

/// Which Cupid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Classic,
    Pet(Skin),
    Post,
}

/// How many flights the pet flies, on an ordinary day and on the day itself.
const PETS: f32 = 0.4;
const PETS_ON_THE_DAY: f32 = 0.25;
/// How many flights let something go by themselves; and how much of what he
/// lets go is a box.
pub const SHARE: f32 = 0.5;
pub const BOXES: f32 = 0.5;
/// How long he takes across the window, the cloud taking longer, in seconds;
/// and how long any of his visits takes at the most.
const CROSSES: f32 = 13.0;
const DRAWN: f32 = 17.0;
pub const LONGEST: f32 = DRAWN + 1.0;
/// How far along his way he lets something go, as the sleigh does.
const LETS_GO: (f32, f32) = (0.35, 0.75);
/// How far over the row he sets out in he gets half way across, and how far up
/// and down he sways, in points.
const OVER: f32 = 14.0;
const SWAYS: f32 = 5.0;
/// How many beats of his wings there are to a second, in frames.
const BEATS: f32 = 9.0;

impl Form {
    /// Who flies this time, by a seed, on a day of the season, the pet being
    /// about or not.
    fn of(roll: f32, day: u32, pet: Option<Skin>) -> Form {
        let (pets, other) = if day == THE_DAY {
            (PETS_ON_THE_DAY, Form::Post)
        } else {
            (PETS, Form::Classic)
        };
        pet.filter(|_| roll < pets).map_or(other, Form::Pet)
    }

    pub(super) fn frames(self) -> Frames {
        match self {
            Form::Classic => art::CUPID,
            Form::Pet(Skin::Pixel) => art::PIXEL_CUPID,
            Form::Pet(Skin::Shepherd) => art::SHEPHERD_CUPID,
            Form::Post => art::POST,
        }
    }

    pub(super) fn larger(self) -> f32 {
        match self {
            Form::Post => 1.0,
            Form::Classic | Form::Pet(_) => 1.5,
        }
    }

    /// Where in his picture the middle is of the foot of what he lets go, as a
    /// share of it across and down: from his bow, or off the back of the cloud.
    pub(super) fn lets_go_from(self) -> (f32, f32) {
        match self {
            Form::Post => (0.2, 0.75),
            Form::Classic | Form::Pet(_) => (0.8, 0.9),
        }
    }

    fn takes(self) -> f32 {
        if self == Form::Post { DRAWN } else { CROSSES }
    }
}

/// How one of his flights goes in a window like that: none where it is too
/// small for him.
pub(super) fn plan(seed: u64, stage: &Stage) -> Option<Plan> {
    let roll = |salt: u64| chance(seed, 0, salt) as f32;
    let form = Form::of(roll(2), stage.day, stage.skin);
    let (wide, high) = Shape::Cupid(form).size();
    let pixel = stage.pixel() * form.larger();
    let (width, height) = stage.viewport;
    let room = width > 2.0 * wide as f32 * pixel && height > 2.5 * high as f32 * pixel;
    // Over the line that is typed at, or under it where that is near the top, so
    // that it does not cut him across.
    let clear = |top: &f32| {
        let (over, under) = ((OVER + SWAYS) * stage.scale, SWAYS * stage.scale);
        let band = (top - over, top + high as f32 * pixel + under);
        stage.clear((0.0, width), band)
    };
    let tops = [0.07 + 0.17 * roll(3), 0.07, 0.24, 0.36, 0.5].map(|share| height * share);
    room.then(|| Plan::Cross {
        form,
        top: tops.into_iter().find(clear).unwrap_or(tops[0]),
    })
}

/// How long after he set out he lets something go by himself, given a number
/// from 0 to 1.
pub(super) fn lets_go(roll: f32, form: Form) -> f32 {
    form.takes() * (LETS_GO.0 + (LETS_GO.1 - LETS_GO.0) * roll)
}

impl Call {
    /// Where he is and how his wings are.
    pub(super) fn cupid(&self, stage: &Stage, pixel: f32, form: Form, top: f32) -> Option<Scene> {
        let shape = Shape::Cupid(form);
        let pixel = pixel * form.larger();
        let (wide, high) = (shape.wide() * pixel, shape.high() * pixel);
        let along = self.into / form.takes();
        if !(0.0..1.0).contains(&along) {
            return None;
        }
        let x = -wide + (stage.viewport.0 + wide) * along;
        // (Up and over a little, and up and down with the beat of his wings.)
        let over = (along * std::f32::consts::PI).sin() * OVER * stage.scale;
        let sways = (self.into * 1.7).sin() * SWAYS * stage.scale;
        let y = (top - over + sways).clamp(0.0, (stage.viewport.1 - high).max(0.0));
        let beat = (self.into * BEATS) as usize % 4;
        let arrow_gone = self.gave
            && self
                .brings
                .is_some_and(|brings| brings.parcel == Parcel::Arrow);
        let frame = match form {
            Form::Post => beat,
            _ => [0, 1, 2, 1][beat] + if arrow_gone { 3 } else { 0 },
        };
        Some(Scene {
            figures: vec![Figure::new(shape, frame, (x, y))],
            moving: true,
        })
    }
}
