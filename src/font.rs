//! Font loading, cell metrics and glyph rasterisation.
//!
//! Shaping and fallback (emoji, CJK, symbols) come from cosmic-text; this
//! module turns one terminal cell's text into bitmaps positioned relative
//! to the cell's top-left corner.

use std::collections::HashMap;

use anyhow::{Result, anyhow};
use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style, SwashCache, SwashContent, Weight,
};

/// Fonts searched for a plain glyph when fallback picked a colour emoji for
/// a character that should be drawn as text.
const SYMBOL_FAMILIES: &[&str] = &[
    "Menlo",
    "Apple Symbols",
    "STIX Two Math",
    "Arial Unicode MS",
    "Hiragino Sans",
    "Zapf Dingbats",
];

const EMOJI_FAMILY: &str = "Apple Color Emoji";

/// Whether Unicode gives `c` emoji presentation by default. Characters that
/// are emoji-capable but default to text (such as U+23FA, the record dot
/// Claude Code uses as a bullet) must not be drawn from the emoji font
/// unless a variation selector asks for it.
fn default_emoji_presentation(c: char) -> bool {
    let c = c as u32;
    if c >= 0x1F000 {
        return true;
    }
    matches!(
        c,
        0x231A..=0x231B
            | 0x23E9..=0x23EC
            | 0x23F0
            | 0x23F3
            | 0x25FD..=0x25FE
            | 0x2614..=0x2615
            | 0x2648..=0x2653
            | 0x267F
            | 0x2693
            | 0x26A1
            | 0x26AA..=0x26AB
            | 0x26BD..=0x26BE
            | 0x26C4..=0x26C5
            | 0x26CE
            | 0x26D4
            | 0x26EA
            | 0x26F2..=0x26F3
            | 0x26F5
            | 0x26FA
            | 0x26FD
            | 0x2705
            | 0x270A..=0x270B
            | 0x2728
            | 0x274C
            | 0x274E
            | 0x2753..=0x2755
            | 0x2757
            | 0x2795..=0x2797
            | 0x27B0
            | 0x27BF
            | 0x2B1B..=0x2B1C
            | 0x2B50
            | 0x2B55
    )
}

/// Families tried in order when none is configured.
const DEFAULT_FAMILIES: &[&str] = &["JetBrains Mono", "SF Mono", "Menlo", "Monaco"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellMetrics {
    pub width: u32,
    pub height: u32,
    /// Distance from the cell top to the text baseline.
    pub baseline: f32,
    pub underline_y: f32,
    pub strike_y: f32,
    pub stroke: f32,
}

/// A rasterised glyph, as premultiplied RGBA.
pub struct RasterGlyph {
    /// Offset of the bitmap's top-left from the cell's top-left.
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    /// Colour bitmaps (emoji) are drawn as-is; masks are tinted.
    pub color: bool,
    pub data: Vec<u8>,
}

pub struct Fonts {
    system: FontSystem,
    swash: SwashCache,
    family: String,
    faces: Faces,
    size_px: f32,
    metrics: CellMetrics,
    buffer: Buffer,
    /// Text-presentation fallback family per character (`None` = no plain
    /// font has it).
    symbol_fonts: HashMap<char, Option<&'static str>>,
}

/// Which faces a family has besides the regular one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Faces {
    bold: bool,
    italic: bool,
    bold_italic: bool,
}

impl Faces {
    /// The face to draw bold or italic text with: the one asked for if the
    /// family has it, and otherwise the nearest it has (bold before
    /// italic), down to the regular one.
    fn nearest(self, bold: bool, italic: bool) -> (bool, bool) {
        match (bold, italic) {
            (true, true) if self.bold_italic => (true, true),
            (true, true) if self.bold => (true, false),
            (true, true) => (false, self.italic),
            (true, false) => (self.bold, false),
            (false, true) => (false, self.italic),
            (false, false) => (false, false),
        }
    }
}

/// The glyph a family gives for a letter in one of its faces, if the
/// family has that face and the letter in it: none if the letter came out
/// of some other font, as it does when the family has no such face.
fn own_glyph(
    system: &mut FontSystem,
    buffer: &mut Buffer,
    family: &str,
    bold: bool,
    italic: bool,
) -> Option<cosmic_text::LayoutGlyph> {
    let mut attrs = Attrs::new().family(Family::Name(family));
    if bold {
        attrs = attrs.weight(Weight::BOLD);
    }
    if italic {
        attrs = attrs.style(Style::Italic);
    }
    buffer.set_text("M", &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(system, false);
    let glyph = buffer
        .layout_runs()
        .next()
        .and_then(|run| run.glyphs.first().cloned())?;
    let face = system.db().face(glyph.font_id)?;
    face.families
        .iter()
        .any(|(name, _)| name == family)
        .then_some(glyph)
}

impl Fonts {
    /// The family in use.
    pub fn family(&self) -> &str {
        &self.family
    }

    /// `preferred` are the families wanted, the most wanted first: the
    /// first of them that is installed is used, and failing them all the
    /// first of the usual ones. `size_px` is the font size in physical
    /// pixels.
    pub fn new(preferred: &[&str], size_px: f32) -> Result<Self> {
        let mut system = FontSystem::new();
        let mut buffer = Buffer::new(&mut system, Metrics::new(size_px, size_px * 2.0));
        // The first family wanted that is installed and has letters of its
        // own. It goes by the name the font itself has: asked for in other
        // capitals it is found all the same, but only its own spelling
        // gets its glyphs. One with no regular face, or with symbols and
        // no letters, would have every character drawn from some other
        // font, of another width: it is passed over.
        let mut found = None;
        for name in preferred
            .iter()
            .copied()
            .chain(DEFAULT_FAMILIES.iter().copied())
        {
            let name = name.trim();
            let own = system.db().faces().find_map(|face| {
                let named = |(n, _): &(String, _)| n.eq_ignore_ascii_case(name);
                face.families
                    .iter()
                    .find(|f| named(f))
                    .map(|(n, _)| n.clone())
            });
            let Some(family) = own else { continue };
            if let Some(glyph) = own_glyph(&mut system, &mut buffer, &family, false, false) {
                found = Some((family, glyph));
                break;
            }
        }
        let (family, glyph) = found.ok_or_else(|| anyhow!("no usable monospace font found"))?;
        // Bold and italic are drawn only with faces the family has: asked
        // for a weight it lacks, the text would come from another font.
        let bold = own_glyph(&mut system, &mut buffer, &family, true, false).is_some();
        let italic = own_glyph(&mut system, &mut buffer, &family, false, true).is_some();
        let bold_italic = own_glyph(&mut system, &mut buffer, &family, true, true).is_some();

        // Measure with the regular face: advance of 'M' and the line metrics.
        let font = system
            .get_font(glyph.font_id, glyph.font_weight)
            .ok_or_else(|| anyhow!("font '{family}' could not be loaded"))?;
        let m = font.as_swash().metrics(&[]).scale(size_px);

        let width = glyph.w.round().max(1.0) as u32;
        let natural = m.ascent + m.descent + m.leading;
        let height = natural.round().max(1.0) as u32;
        let baseline = ((height as f32 - (m.ascent + m.descent)) / 2.0 + m.ascent).round();
        let stroke = m.stroke_size.max(size_px / 14.0).round().max(1.0);
        let metrics = CellMetrics {
            width,
            height,
            baseline,
            underline_y: (baseline - m.underline_offset)
                .round()
                .min(height as f32 - stroke),
            strike_y: (baseline - m.strikeout_offset).round(),
            stroke,
        };
        log::info!("font '{family}' at {size_px}px, cell {width}x{height}");

        Ok(Self {
            system,
            swash: SwashCache::new(),
            family,
            faces: Faces {
                bold,
                italic,
                bold_italic,
            },
            size_px,
            metrics,
            buffer,
            symbol_fonts: HashMap::new(),
        })
    }

    pub fn metrics(&self) -> CellMetrics {
        self.metrics
    }

    /// A non-emoji font that has a glyph for `ch`, if any.
    fn symbol_font(&mut self, ch: char) -> Option<&'static str> {
        if let Some(&found) = self.symbol_fonts.get(&ch) {
            return found;
        }
        let found = SYMBOL_FAMILIES.iter().copied().find(|family| {
            let id = self
                .system
                .db()
                .faces()
                .find(|f| f.families.iter().any(|(n, _)| n == family))
                .map(|f| f.id);
            id.and_then(|id| self.system.get_font(id, Weight::NORMAL))
                .is_some_and(|font| font.as_swash().charmap().map(ch) != 0)
        });
        self.symbol_fonts.insert(ch, found);
        found
    }

    /// Rasterise the text of one cell. Returns one bitmap per glyph; empty
    /// if nothing is visible.
    pub fn rasterize(&mut self, text: &str, bold: bool, italic: bool) -> Vec<RasterGlyph> {
        let family = self.family.clone();
        let (own_bold, own_italic) = self.faces.nearest(bold, italic);
        let glyphs = self.rasterize_with(text, &family, own_bold, own_italic);

        // A lone text-presentation character that came back as a colour
        // bitmap was taken from the emoji font; look for a plain glyph.
        let mut chars = text.chars();
        if let (Some(ch), None) = (chars.next(), chars.next())
            && glyphs.iter().any(|g| g.color)
            && !default_emoji_presentation(ch)
            && let Some(symbols) = self.symbol_font(ch)
        {
            let plain = self.rasterize_with(text, symbols, bold, italic);
            if !plain.is_empty() && plain.iter().all(|g| !g.color) {
                return plain;
            }
        }
        // A variation selector asks for the emoji form explicitly, which
        // fallback ignores when a text font has the base character.
        if text.contains('\u{FE0F}') && glyphs.iter().all(|g| !g.color) {
            let emoji = self.rasterize_with(text, EMOJI_FAMILY, bold, italic);
            if emoji.iter().any(|g| g.color) {
                return emoji;
            }
        }
        glyphs
    }

    fn rasterize_with(
        &mut self,
        text: &str,
        family: &str,
        bold: bool,
        italic: bool,
    ) -> Vec<RasterGlyph> {
        let mut attrs = Attrs::new().family(Family::Name(family));
        if bold {
            attrs = attrs.weight(Weight::BOLD);
        }
        if italic {
            attrs = attrs.style(Style::Italic);
        }
        self.buffer.set_text(text, &attrs, Shaping::Advanced, None);
        self.buffer.shape_until_scroll(&mut self.system, false);

        let baseline = self.metrics.baseline;
        let mut placed = Vec::new();
        for run in self.buffer.layout_runs() {
            for glyph in run.glyphs {
                placed.push(glyph.physical((0.0, 0.0), 1.0));
            }
        }

        let mut out = Vec::with_capacity(placed.len());
        for glyph in placed {
            let Some(image) = self
                .swash
                .get_image_uncached(&mut self.system, glyph.cache_key)
            else {
                continue;
            };
            let (w, h) = (image.placement.width, image.placement.height);
            if w == 0 || h == 0 {
                continue;
            }
            let (color, data) = match image.content {
                SwashContent::Mask => {
                    let mut data = Vec::with_capacity(image.data.len() * 4);
                    for &a in &image.data {
                        data.extend_from_slice(&[a, a, a, a]);
                    }
                    (false, data)
                }
                SwashContent::Color => {
                    let mut data = image.data.clone();
                    for px in data.as_chunks_mut::<4>().0 {
                        let a = u16::from(px[3]);
                        for c in &mut px[..3] {
                            *c = ((u16::from(*c) * a + 127) / 255) as u8;
                        }
                    }
                    (true, data)
                }
                // Subpixel masks are never requested.
                SwashContent::SubpixelMask => continue,
            };
            out.push(RasterGlyph {
                left: glyph.x + image.placement.left,
                top: baseline as i32 + glyph.y - image.placement.top,
                width: w,
                height: h,
                color,
                data,
            });
        }
        out
    }

    #[allow(dead_code)]
    pub fn size_px(&self) -> f32 {
        self.size_px
    }
}
