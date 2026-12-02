//! Box-drawing and block characters, drawn to fit the cell exactly.
//!
//! Fonts design these glyphs for their own line height, so at any other
//! cell size lines stop short of the cell edge and leave gaps between rows.
//! Drawing them ourselves makes borders and bars join up.

use crate::font::{CellMetrics, RasterGlyph};

/// Arm weights packed two bits each: up, right, down, left.
/// 0 = none, 1 = light, 2 = heavy.
const fn arms(up: u8, right: u8, down: u8, left: u8) -> u8 {
    up | right << 2 | down << 4 | left << 6
}

/// U+2500 ..= U+254B.
#[rustfmt::skip]
const LINES: [u8; 76] = [
    arms(0,1,0,1), arms(0,2,0,2), arms(1,0,1,0), arms(2,0,2,0), // ─ ━ │ ┃
    arms(0,1,0,1), arms(0,2,0,2), arms(1,0,1,0), arms(2,0,2,0), // ┄ ┅ ┆ ┇
    arms(0,1,0,1), arms(0,2,0,2), arms(1,0,1,0), arms(2,0,2,0), // ┈ ┉ ┊ ┋
    arms(0,1,1,0), arms(0,2,1,0), arms(0,1,2,0), arms(0,2,2,0), // ┌ ┍ ┎ ┏
    arms(0,0,1,1), arms(0,0,1,2), arms(0,0,2,1), arms(0,0,2,2), // ┐ ┑ ┒ ┓
    arms(1,1,0,0), arms(1,2,0,0), arms(2,1,0,0), arms(2,2,0,0), // └ ┕ ┖ ┗
    arms(1,0,0,1), arms(1,0,0,2), arms(2,0,0,1), arms(2,0,0,2), // ┘ ┙ ┚ ┛
    arms(1,1,1,0), arms(1,2,1,0), arms(2,1,1,0), arms(1,1,2,0), // ├ ┝ ┞ ┟
    arms(2,1,2,0), arms(2,2,1,0), arms(1,2,2,0), arms(2,2,2,0), // ┠ ┡ ┢ ┣
    arms(1,0,1,1), arms(1,0,1,2), arms(2,0,1,1), arms(1,0,2,1), // ┤ ┥ ┦ ┧
    arms(2,0,2,1), arms(2,0,1,2), arms(1,0,2,2), arms(2,0,2,2), // ┨ ┩ ┪ ┫
    arms(0,1,1,1), arms(0,1,1,2), arms(0,2,1,1), arms(0,2,1,2), // ┬ ┭ ┮ ┯
    arms(0,1,2,1), arms(0,1,2,2), arms(0,2,2,1), arms(0,2,2,2), // ┰ ┱ ┲ ┳
    arms(1,1,0,1), arms(1,1,0,2), arms(1,2,0,1), arms(1,2,0,2), // ┴ ┵ ┶ ┷
    arms(2,1,0,1), arms(2,1,0,2), arms(2,2,0,1), arms(2,2,0,2), // ┸ ┹ ┺ ┻
    arms(1,1,1,1), arms(1,1,1,2), arms(1,2,1,1), arms(1,2,1,2), // ┼ ┽ ┾ ┿
    arms(2,1,1,1), arms(1,1,2,1), arms(2,1,2,1), arms(2,1,1,2), // ╀ ╁ ╂ ╃
    arms(2,2,1,1), arms(1,1,2,2), arms(1,2,2,1), arms(2,2,1,2), // ╄ ╅ ╆ ╇
    arms(1,2,2,2), arms(2,1,2,2), arms(2,2,2,1), arms(2,2,2,2), // ╈ ╉ ╊ ╋
];

struct Canvas {
    w: i32,
    h: i32,
    alpha: Vec<u8>,
}

impl Canvas {
    fn new(w: u32, h: u32) -> Self {
        Self {
            w: w as i32,
            h: h as i32,
            alpha: vec![0; (w * h) as usize],
        }
    }

    /// Fill the pixel rectangle [x0, x1) x [y0, y1), clipped to the cell.
    fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, alpha: u8) {
        for y in y0.max(0)..y1.min(self.h) {
            for x in x0.max(0)..x1.min(self.w) {
                let px = &mut self.alpha[(y * self.w + x) as usize];
                *px = (*px).max(alpha);
            }
        }
    }

    fn finish(self) -> RasterGlyph {
        let mut data = Vec::with_capacity(self.alpha.len() * 4);
        for a in self.alpha {
            data.extend_from_slice(&[a, a, a, a]);
        }
        RasterGlyph {
            left: 0,
            top: 0,
            width: self.w as u32,
            height: self.h as u32,
            color: false,
            data,
        }
    }
}

/// Draw `ch` for the given cell, or `None` if it is not a character we draw
/// ourselves (the font is used instead).
pub fn draw(ch: char, cell: CellMetrics) -> Option<RasterGlyph> {
    let code = ch as u32;
    let (w, h) = (cell.width as i32, cell.height as i32);
    let light = (cell.stroke as i32).max(1);
    let mut c = Canvas::new(cell.width, cell.height);

    match code {
        0x2500..=0x254B => {
            let packed = LINES[(code - 0x2500) as usize];
            // Dashed variants: number of dashes along the line.
            let dashes = match code {
                0x2504..=0x2507 => 3,
                0x2508..=0x250B => 4,
                _ => 1,
            };
            lines(&mut c, packed, light, dashes);
        }
        0x254C..=0x254F => {
            let packed = [
                arms(0, 1, 0, 1),
                arms(0, 2, 0, 2),
                arms(1, 0, 1, 0),
                arms(2, 0, 2, 0),
            ][(code - 0x254C) as usize];
            lines(&mut c, packed, light, 2);
        }
        0x256D..=0x2570 => arc(&mut c, code, light),
        0x2574..=0x257F => {
            #[rustfmt::skip]
            let table = [
                arms(0,0,0,1), arms(1,0,0,0), arms(0,1,0,0), arms(0,0,1,0), // ╴ ╵ ╶ ╷
                arms(0,0,0,2), arms(2,0,0,0), arms(0,2,0,0), arms(0,0,2,0), // ╸ ╹ ╺ ╻
                arms(0,2,0,1), arms(1,0,2,0), arms(0,1,0,2), arms(2,0,1,0), // ╼ ╽ ╾ ╿
            ];
            lines(&mut c, table[(code - 0x2574) as usize], light, 1);
        }
        // Block elements.
        0x2580 => c.rect(0, 0, w, h / 2, 255),
        0x2581..=0x2588 => {
            let n = (code - 0x2580) as i32;
            c.rect(0, h - (h * n + 4) / 8, w, h, 255);
        }
        0x2589..=0x258F => {
            let n = (0x2590 - code) as i32;
            c.rect(0, 0, (w * n + 4) / 8, h, 255);
        }
        0x2590 => c.rect(w / 2, 0, w, h, 255),
        0x2591 => c.rect(0, 0, w, h, 64),
        0x2592 => c.rect(0, 0, w, h, 128),
        0x2593 => c.rect(0, 0, w, h, 191),
        0x2594 => c.rect(0, 0, w, (h + 4) / 8, 255),
        0x2595 => c.rect(w - (w + 4) / 8, 0, w, h, 255),
        0x2596..=0x259F => {
            // Quadrants as bits: upper-left, upper-right, lower-left, lower-right.
            const UL: u8 = 1;
            const UR: u8 = 2;
            const LL: u8 = 4;
            const LR: u8 = 8;
            let quads = [
                LL,
                LR,
                UL,
                UL | LL | LR,
                UL | LR,
                UL | UR | LL,
                UL | UR | LR,
                UR,
                UR | LL,
                UR | LL | LR,
            ][(code - 0x2596) as usize];
            let (mx, my) = (w / 2, h / 2);
            if quads & UL != 0 {
                c.rect(0, 0, mx, my, 255);
            }
            if quads & UR != 0 {
                c.rect(mx, 0, w, my, 255);
            }
            if quads & LL != 0 {
                c.rect(0, my, mx, h, 255);
            }
            if quads & LR != 0 {
                c.rect(mx, my, w, h, 255);
            }
        }
        _ => return None,
    }
    Some(c.finish())
}

/// Straight box-drawing lines meeting at the cell centre.
fn lines(c: &mut Canvas, packed: u8, light: i32, dashes: i32) {
    let weight = |shift: u8| i32::from((packed >> shift) & 3) * light;
    let (up, right, down, left) = (weight(0), weight(2), weight(4), weight(6));
    let (w, h) = (c.w, c.h);
    // The widest stroke on each axis sets the size of the junction.
    let v = up.max(down);
    let hz = left.max(right);
    let vx = |t: i32| (w - t) / 2;
    let hy = |t: i32| (h - t) / 2;
    let (jx0, jx1) = if v > 0 {
        (vx(v), vx(v) + v)
    } else {
        (w / 2, w / 2)
    };
    let (jy0, jy1) = if hz > 0 {
        (hy(hz), hy(hz) + hz)
    } else {
        (h / 2, h / 2)
    };

    if dashes > 1 {
        // Dashed lines only come as plain horizontals or verticals.
        if hz > 0 {
            let step = w as f32 / dashes as f32;
            let gap = (step / 3.0).max(1.0);
            for i in 0..dashes {
                let x0 = (i as f32 * step + gap / 2.0).round() as i32;
                let x1 = ((i + 1) as f32 * step - gap / 2.0).round() as i32;
                c.rect(x0, hy(hz), x1, hy(hz) + hz, 255);
            }
        } else {
            let step = h as f32 / dashes as f32;
            let gap = (step / 3.0).max(1.0);
            for i in 0..dashes {
                let y0 = (i as f32 * step + gap / 2.0).round() as i32;
                let y1 = ((i + 1) as f32 * step - gap / 2.0).round() as i32;
                c.rect(vx(v), y0, vx(v) + v, y1, 255);
            }
        }
        return;
    }

    if up > 0 {
        c.rect(vx(up), 0, vx(up) + up, jy1, 255);
    }
    if down > 0 {
        c.rect(vx(down), jy0, vx(down) + down, h, 255);
    }
    if left > 0 {
        c.rect(0, hy(left), jx1, hy(left) + left, 255);
    }
    if right > 0 {
        c.rect(jx0, hy(right), w, hy(right) + right, 255);
    }
}

/// Rounded corners ╭ ╮ ╯ ╰: a quarter circle joined to straight stubs.
fn arc(c: &mut Canvas, code: u32, light: i32) {
    let (w, h) = (c.w as f32, c.h as f32);
    let t = light as f32;
    // Centre lines of the strokes, matching `lines`.
    let cx = ((c.w - light) / 2) as f32 + t / 2.0;
    let cy = ((c.h - light) / 2) as f32 + t / 2.0;
    let r = (w.min(h) / 2.0).floor();
    // Which way the corner opens: +1 = towards right/bottom.
    let (sx, sy) = match code {
        0x256D => (1.0, 1.0),   // ╭
        0x256E => (-1.0, 1.0),  // ╮
        0x256F => (-1.0, -1.0), // ╯
        _ => (1.0, -1.0),       // ╰
    };
    let (ox, oy) = (cx + sx * r, cy + sy * r);

    for y in 0..c.h {
        for x in 0..c.w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            // Work in a frame where the corner opens towards +x/+y.
            let (dx, dy) = ((px - ox) * sx, (py - oy) * sy);
            let coverage = if dx <= 0.0 && dy <= 0.0 {
                // Inside the arc's quadrant.
                t / 2.0 + 0.5 - ((dx * dx + dy * dy).sqrt() - r).abs()
            } else if dx > 0.0 && dy <= 0.0 {
                // Horizontal stub out to the cell edge.
                t / 2.0 + 0.5 - (py - cy).abs()
            } else if dy > 0.0 && dx <= 0.0 {
                // Vertical stub out to the cell edge.
                t / 2.0 + 0.5 - (px - cx).abs()
            } else {
                0.0
            };
            let a = (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
            let px = &mut c.alpha[(y * c.w + x) as usize];
            *px = (*px).max(a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell() -> CellMetrics {
        CellMetrics {
            width: 16,
            height: 34,
            baseline: 26.0,
            underline_y: 29.0,
            strike_y: 18.0,
            stroke: 2.0,
        }
    }

    fn alpha(g: &RasterGlyph, x: u32, y: u32) -> u8 {
        g.data[((y * g.width + x) * 4 + 3) as usize]
    }

    #[test]
    fn lines_reach_the_cell_edges() {
        let h = draw('─', cell()).unwrap();
        assert!(alpha(&h, 0, 16) > 0 && alpha(&h, 15, 16) > 0);
        assert_eq!(alpha(&h, 8, 0), 0);

        let v = draw('│', cell()).unwrap();
        assert!(alpha(&v, 7, 0) > 0 && alpha(&v, 7, 33) > 0);
        assert_eq!(alpha(&v, 0, 16), 0);
    }

    #[test]
    fn corners_and_straight_lines_meet_at_the_same_pixels() {
        // The pixels where ╭ leaves the cell must match where ─ and │ enter
        // their neighbours, or borders show steps.
        let corner = draw('╭', cell()).unwrap();
        let h = draw('─', cell()).unwrap();
        let v = draw('│', cell()).unwrap();
        for y in 0..34 {
            assert_eq!(
                alpha(&corner, 15, y) > 127,
                alpha(&h, 0, y) > 127,
                "row {y}"
            );
        }
        for x in 0..16 {
            assert_eq!(
                alpha(&corner, x, 33) > 127,
                alpha(&v, x, 0) > 127,
                "column {x}"
            );
        }
    }

    #[test]
    fn blocks_fill_the_expected_area() {
        let full = draw('█', cell()).unwrap();
        assert!(full.data.iter().all(|&b| b == 255));
        let lower = draw('▄', cell()).unwrap();
        assert_eq!(alpha(&lower, 8, 0), 0);
        assert_eq!(alpha(&lower, 8, 33), 255);
        let left = draw('▌', cell()).unwrap();
        assert_eq!(alpha(&left, 0, 10), 255);
        assert_eq!(alpha(&left, 15, 10), 0);
    }

    #[test]
    fn ordinary_characters_are_left_to_the_font() {
        assert!(draw('a', cell()).is_none());
        assert!(draw('═', cell()).is_none());
    }
}
