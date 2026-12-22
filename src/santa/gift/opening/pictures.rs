//! For looking at the gifts and the opening without the app: with
//! HEXCODE_GIFT_PICTURES set to a folder, a test writes there a sheet of
//! every gift enlarged and one at the size it is drawn, sheets of the
//! opening's parts and bursts, and films of whole openings as raw RGB
//! frames, thirty a second (each with a line saying its size). Without
//! it, the test only draws them.

use super::super::{TALLEST, WIDEST};
use super::*;
use crate::pet;

const BACKGROUND: [u8; 3] = [11, 12, 15];
const WINDOW: [u8; 3] = [0x16, 0x18, 0x1e];
const WRITING: [u8; 3] = [0x4a, 0x4f, 0x5a];
const LABEL: [u8; 3] = [0xc8, 0xcc, 0xd4];
/// How far down the canvas the edge the present stands on is, in units.
const STANDS: i64 = FOOT as i64 * GIFTS_OWN as i64;

struct Image {
    wide: usize,
    high: usize,
    rgb: Vec<u8>,
}

impl Image {
    fn new(wide: usize, high: usize, fill: [u8; 3]) -> Image {
        Image {
            wide,
            high,
            rgb: fill.repeat(wide * high),
        }
    }

    fn put(&mut self, x: i64, y: i64, rgb: [u8; 3]) {
        if x >= 0 && y >= 0 && (x as usize) < self.wide && (y as usize) < self.high {
            let at = (y as usize * self.wide + x as usize) * 3;
            self.rgb[at..at + 3].copy_from_slice(&rgb);
        }
    }

    fn fill(&mut self, (x, y): (i64, i64), (wide, high): (i64, i64), rgb: [u8; 3]) {
        for dy in 0..high {
            for dx in 0..wide {
                self.put(x + dx, y + dy, rgb);
            }
        }
    }

    /// An RGBA picture (premultiplied, laid over what is there), each of
    /// its pixels `zoom` of these, its corner at a place.
    fn blit(&mut self, rgba: &[u8], wide: usize, (x, y): (i64, i64), zoom: i64) {
        for (index, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
            if px[3] == 0 {
                continue;
            }
            let (column, row) = ((index % wide) as i64, (index / wide) as i64);
            let at = (x + column * zoom, y + row * zoom);
            let behind = |part: usize| {
                let inside =
                    (0..self.wide as i64).contains(&at.0) && (0..self.high as i64).contains(&at.1);
                let from = (at.1 * self.wide as i64 + at.0) as usize * 3 + part;
                if inside { self.rgb[from] } else { 0 }
            };
            let over = |part: usize| {
                let left = u32::from(behind(part)) * (255 - u32::from(px[3])) / 255;
                (u32::from(px[part]) + left).min(255) as u8
            };
            let rgb = [over(0), over(1), over(2)];
            self.fill(at, (zoom, zoom), rgb);
        }
    }

    /// Writing, in the tag's letters, its middle at `x`.
    fn text(&mut self, text: &str, (x, y): (i64, i64), zoom: i64, rgb: [u8; 3]) {
        let text = text.to_uppercase();
        let wide = text.chars().count() as i64 * 4 - 1;
        let left = x - wide * zoom / 2;
        for (index, letter) in text.chars().enumerate() {
            let Some((_, rows)) = art::LETTERS.iter().find(|(key, _)| *key == letter) else {
                continue;
            };
            for (row, line) in rows.iter().enumerate() {
                for (column, key) in line.chars().enumerate() {
                    if key == 'w' {
                        self.fill(
                            (
                                left + (index as i64 * 4 + column as i64) * zoom,
                                y + row as i64 * zoom,
                            ),
                            (zoom, zoom),
                            rgb,
                        );
                    }
                }
            }
        }
    }

    fn ppm(&self, path: &std::path::Path) {
        let mut bytes = format!("P6 {} {} 255\n", self.wide, self.high).into_bytes();
        bytes.extend(&self.rgb);
        std::fs::write(path, bytes).unwrap();
    }
}

/// Every gift on a sheet, each `zoom` to its pixel with its name under
/// it, the dog toys after the rest under a heading of their own; with
/// `tags`, the names on their tags as the app shows them, at two thirds
/// of the zoom (as the tag's pixels are of the gift's).
fn gifts_sheet(zoom: i64, columns: usize, tags: bool) -> Image {
    let cell = (
        if tags {
            (zoom * 2 / 3) * 72
        } else {
            (WIDEST as i64 + 4) * zoom
        },
        (TALLEST as i64 + 2) * zoom + if tags { zoom * 9 } else { zoom * 4 } + 16,
    );
    let groups: [Vec<usize>; 2] = [
        (0..GIFTS.len())
            .filter(|at| GIFTS[*at].kind != super::super::Kind::Dog)
            .collect(),
        (0..GIFTS.len())
            .filter(|at| GIFTS[*at].kind == super::super::Kind::Dog)
            .collect(),
    ];
    let heading = 12 * 3;
    let rows: usize = groups
        .iter()
        .map(|group| group.len().div_ceil(columns))
        .sum();
    let mut sheet = Image::new(
        columns * cell.0 as usize,
        rows * cell.1 as usize + 2 * heading as usize + 20,
        BACKGROUND,
    );
    let mut y = 10;
    for (index, group) in groups.iter().enumerate() {
        let title = if index == 0 { "gifts" } else { "dog toys" };
        sheet.text(title, (sheet.wide as i64 / 2, y), 4, GOLD);
        y += heading;
        for (place, gift) in group.iter().enumerate() {
            let (column, row) = ((place % columns) as i64, (place / columns) as i64);
            let gift_ = &GIFTS[*gift];
            let (wide, high) = gift_.size();
            let middle = column * cell.0 + cell.0 / 2;
            let top = y + row * cell.1;
            let bottom = top + (TALLEST as i64 + 1) * zoom;
            sheet.blit(
                &gift_.picture(),
                wide,
                (middle - wide as i64 * zoom / 2, bottom - high as i64 * zoom),
                zoom,
            );
            if tags {
                let small = zoom * 2 / 3;
                let (tag_wide, _) = tag_size(*gift);
                sheet.blit(
                    &tag(*gift, None).rgba,
                    tag_wide,
                    (middle - tag_wide as i64 * small / 2, bottom + zoom),
                    small,
                );
            } else {
                sheet.text(
                    gift_.name,
                    (middle, bottom + zoom),
                    (zoom / 2).max(2),
                    LABEL,
                );
            }
        }
        y += group.len().div_ceil(columns) as i64 * cell.1;
    }
    sheet
}

/// A sheet of canvases, `zoom` to the unit: one row for each of
/// `plans`, one column for each of `times`, under a heading for each row.
fn canvases(plans: &[(String, Plan, Option<u64>)], times: &[u64], zoom: i64) -> Image {
    let cell = (WIDTH as i64 * zoom + 8, HEIGHT as i64 * zoom + 8);
    let heading = 7 * 3;
    let mut sheet = Image::new(
        times.len() * cell.0 as usize,
        plans.len() * (cell.1 + heading) as usize,
        BACKGROUND,
    );
    for (row, (title, plan, sent)) in plans.iter().enumerate() {
        let top = row as i64 * (cell.1 + heading);
        sheet.text(title, (sheet.wide as i64 / 2, top + 4), 3, GOLD);
        for (column, ms) in times.iter().enumerate() {
            let corner = (column as i64 * cell.0 + 4, top + heading + 4);
            // The edge the present stands on.
            sheet.fill(
                (corner.0, corner.1 + STANDS * zoom),
                (WIDTH as i64 * zoom, (HEIGHT as i64 - STANDS) * zoom),
                WINDOW,
            );
            let since = Duration::from_millis(*ms);
            let sent = sent.map(|at| Duration::from_millis(ms.saturating_sub(at)));
            if let Some(frame) = frame(plan, Room::default(), since, sent) {
                sheet.blit(&frame.rgba, WIDTH, corner, zoom);
                if let Some((x, y)) = frame.tag {
                    let (small, own) = (zoom * PRESENTS as i64, zoom * GIFTS_OWN as i64);
                    let (wide, _) = tag_size(plan.gift);
                    sheet.blit(
                        &tag(plan.gift, None).rgba,
                        wide,
                        (
                            corner.0 + (x as i64) * own - wide as i64 * small / 2,
                            corner.1 + (y as i64) * own,
                        ),
                        small,
                    );
                }
            }
            sheet.text(&format!("{ms}"), (corner.0 + 40, corner.1), 2, LABEL);
        }
    }
    sheet
}

/// A film of an opening, thirty frames a second, at the size it is drawn
/// at one pixel to a point (three to the gift's pixel, two to the
/// present's, the tag's and the pet's), over the top edge of a window with writing in it
/// and a label beside the present; `up` how much room there is above it,
/// `sent` when it is clicked away, and `pet` whether the shepherd stands
/// beside it. Raw RGB.
fn film(plan: &Plan, up: i32, sent: Option<u64>, pet: bool, path: &std::path::Path) {
    let (wide, high) = (WIDTH as i64, HEIGHT as i64);
    let foot = STANDS;
    let top = (foot - up as i64 * GIFTS_OWN as i64).max(0);
    let room = Room {
        up,
        ..Room::default()
    };
    let mut bytes = Vec::new();
    let end = sent.map_or(ms(SHOWN + GOES) + 400, |at| at + GOING_MS + 600);
    for step in 0.. {
        let ms = step * 1000 / 30;
        if ms > end {
            break;
        }
        let mut image = Image::new(wide as usize, high as usize, BACKGROUND);
        // The app's own window ends above at `top`.
        image.fill((0, 0), (wide, top), [0, 0, 0]);
        image.fill((0, foot), (wide, high - foot), WINDOW);
        for line in 0..8 {
            let long = [150, 96, 180, 60, 120, 170, 84, 140][line];
            image.fill((10, foot + 10 + line as i64 * 14), (long, 6), WRITING);
        }
        image.text("storefront", (40, foot - 22), 2, LABEL);
        let since = Duration::from_millis(ms);
        let ago = sent.map(|at| Duration::from_millis(ms.saturating_sub(at)));
        let ago = ago.filter(|_| sent.is_some_and(|at| ms >= at));
        if pet {
            let frame = match ms {
                _ if (2200..3400).contains(&ms) => [34, 35][(ms / 200 % 2) as usize],
                _ if (3400..6000).contains(&ms) => [15, 16][(ms / 160 % 2) as usize],
                _ => [0, 1, 2, 1][(ms / 500 % 4) as usize],
            };
            let rgba = pet::picture(pet::Skin::Shepherd, frame, true, true);
            image.blit(&rgba, pet::WIDTH, (wide - 24 * 2 - 6, foot - 24 * 2), 2);
        }
        if let Some(frame) = frame(plan, room, since, ago) {
            image.blit(&frame.rgba, WIDTH, (0, 0), 1);
            if let Some((x, y)) = frame.tag {
                let (tag_wide, _) = tag_size(plan.gift);
                image.blit(
                    &tag(plan.gift, None).rgba,
                    tag_wide,
                    ((x * 3.0) as i64 - tag_wide as i64, (y * 3.0) as i64),
                    2,
                );
            }
        } else if ms < 100 {
            // (Nothing before the click: the present as it lay.)
        }
        bytes.extend(&image.rgb);
    }
    std::fs::write(path, bytes).unwrap();
    std::fs::write(path.with_extension("size"), format!("{wide}x{high}\n")).unwrap();
}

#[test]
fn the_gifts_and_the_opening_can_be_looked_at() {
    let big = gifts_sheet(7, 7, false);
    let actual = gifts_sheet(6, 5, true);
    let named = |gift: &str| super::super::named(gift).unwrap();
    let plan = |seed: u64, design: usize, gift: &str, burst: Burst| {
        Plan::new(seed, design, named(gift), Some(burst))
    };
    // The present's parts: each wrapping shaken, its bow and lid flying.
    let parts: Vec<(String, Plan, Option<u64>)> = (0..present::DESIGNS)
        .map(|design| {
            let mut plan = plan(design as u64, design, "robot", Burst::Ring);
            plan.shake = [Shake::Wobble, Shake::Hops, Shake::Rattle][design % 3];
            (
                format!("present {} - {:?}", design + 1, plan.shake),
                plan,
                None,
            )
        })
        .collect();
    let parts = canvases(&parts, &[0, 160, 450, 720, 800, 900, 1050, 1300], 1);
    let bursts: Vec<(String, Plan, Option<u64>)> = Burst::ALL
        .iter()
        .enumerate()
        .map(|(index, burst)| {
            let mut plan = plan(index as u64, index % present::DESIGNS, "teddy bear", *burst);
            plan.rise = Rise::Overshoot;
            (burst.name().to_owned(), plan, None)
        })
        .collect();
    let bursts = canvases(&bursts, &[780, 850, 950, 1100, 1300, 1550, 1800, 2100], 1);
    let mut rest: Vec<(String, Plan, Option<u64>)> = Vec::new();
    for (index, rise) in [Rise::Overshoot, Rise::Bounce, Rise::Turning]
        .into_iter()
        .enumerate()
    {
        let mut plan = plan(10 + index as u64, index, "bicycle", Burst::Sparkles);
        plan.rise = rise;
        rest.push((format!("comes out - {rise:?}"), plan, None));
    }
    for (index, flourish) in [Flourish::Turn, Flourish::Hop, Flourish::Shine]
        .into_iter()
        .enumerate()
    {
        let mut plan = plan(20 + index as u64, 3 + index, "rocket", Burst::Stars);
        plan.flourish = flourish;
        rest.push((format!("then - {flourish:?}"), plan, None));
    }
    let comes = canvases(
        &rest[..3],
        &[820, 950, 1100, 1250, 1400, 1550, 1700, 2000, 2300],
        1,
    );
    let then = canvases(
        &rest[3..],
        &[2600, 2700, 2800, 2900, 3000, 3350, 3450, 4800],
        1,
    );
    let mut goes: Vec<(String, Plan, Option<u64>)> = Vec::new();
    for (index, going) in [Going::Twinkle, Going::FloatUp, Going::Puff]
        .into_iter()
        .enumerate()
    {
        let mut plan = plan(30 + index as u64, index, "guitar", Burst::Confetti);
        plan.going = going;
        goes.push((format!("goes - {going:?}"), plan, None));
    }
    let goes = canvases(
        &goes,
        &[
            11_400, 11_550, 11_650, 11_750, 11_850, 11_950, 12_100, 12_250,
        ],
        1,
    );
    let Some(folder) = std::env::var_os("HEXCODE_GIFT_PICTURES") else {
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    big.ppm(&folder.join("gifts-enlarged.ppm"));
    actual.ppm(&folder.join("gifts-actual-size.ppm"));
    parts.ppm(&folder.join("parts.ppm"));
    bursts.ppm(&folder.join("bursts.ppm"));
    comes.ppm(&folder.join("comes-out.ppm"));
    then.ppm(&folder.join("then.ppm"));
    goes.ppm(&folder.join("goes.ppm"));
    // The films.
    let mut bicycle = plan(101, 0, "bicycle", Burst::Confetti);
    (bicycle.rise, bicycle.flourish, bicycle.going) =
        (Rise::Overshoot, Flourish::Turn, Going::Twinkle);
    film(&bicycle, 200, None, false, &folder.join("film-bicycle.rgb"));
    let mut rocket = plan(102, 3, "rocket", Burst::Stars);
    (rocket.rise, rocket.flourish, rocket.going) = (Rise::Bounce, Flourish::Shine, Going::Puff);
    film(
        &rocket,
        19,
        None,
        false,
        &folder.join("film-rocket-under-the-title-bar.rgb"),
    );
    let mut bone = plan(103, 4, "bone", Burst::Hearts);
    (bone.rise, bone.flourish, bone.going) = (Rise::Turning, Flourish::Hop, Going::FloatUp);
    film(
        &bone,
        200,
        None,
        true,
        &folder.join("film-bone-with-cosmo.rgb"),
    );
    let mut teddy = plan(104, 1, "teddy bear", Burst::Ring);
    (teddy.rise, teddy.flourish, teddy.going) = (Rise::Overshoot, Flourish::Hop, Going::Twinkle);
    film(
        &teddy,
        200,
        Some(5000),
        false,
        &folder.join("film-teddy-clicked-away.rgb"),
    );
    let mut skates = plan(105, 5, "ice skate", Burst::Snow);
    (skates.rise, skates.flourish, skates.going) = (Rise::Bounce, Flourish::Turn, Going::Twinkle);
    film(
        &skates,
        200,
        Some(2600),
        false,
        &folder.join("film-skate-snow-clicked-early.rgb"),
    );
}
