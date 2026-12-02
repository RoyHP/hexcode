//! Glyph atlas: one RGBA texture holding every rasterised glyph, plus the
//! cache that maps cell text to its place in it.

use std::collections::HashMap;

use crate::{
    font::{Fonts, RasterGlyph},
    sprite,
};

use super::Gpu;

const ATLAS_SIZE: u32 = 2048;
const PADDING: u32 = 1;

/// Where a glyph lives in the atlas and how to place it in a cell.
#[derive(Clone, Copy, Debug)]
pub struct AtlasGlyph {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub left: i16,
    pub top: i16,
    pub color: bool,
}

pub struct Atlas {
    pub view: wgpu::TextureView,
    texture: wgpu::Texture,
    /// Bumped whenever the atlas is wiped; cached glyph positions from an
    /// older generation are invalid.
    pub generation: u64,
    shelf_x: u32,
    shelf_y: u32,
    shelf_h: u32,
    arena: Vec<AtlasGlyph>,
    chars: HashMap<(char, u8), (u32, u32)>,
    clusters: HashMap<(Box<str>, u8), (u32, u32)>,
}

impl Atlas {
    pub fn new(gpu: &Gpu) -> Self {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glyph atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        Self {
            view,
            texture,
            generation: 0,
            shelf_x: PADDING,
            shelf_y: PADDING,
            shelf_h: 0,
            arena: Vec::new(),
            chars: HashMap::new(),
            clusters: HashMap::new(),
        }
    }

    pub fn size(&self) -> f32 {
        ATLAS_SIZE as f32
    }

    fn alloc(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        if w + 2 * PADDING > ATLAS_SIZE || h + 2 * PADDING > ATLAS_SIZE {
            return None;
        }
        if self.shelf_x + w + PADDING > ATLAS_SIZE {
            self.shelf_x = PADDING;
            self.shelf_y += self.shelf_h + PADDING;
            self.shelf_h = 0;
        }
        if self.shelf_y + h + PADDING > ATLAS_SIZE {
            return None;
        }
        let pos = (self.shelf_x, self.shelf_y);
        self.shelf_x += w + PADDING;
        self.shelf_h = self.shelf_h.max(h);
        Some(pos)
    }

    fn reset(&mut self) {
        log::info!("glyph atlas full, starting over");
        self.generation += 1;
        self.shelf_x = PADDING;
        self.shelf_y = PADDING;
        self.shelf_h = 0;
        self.arena.clear();
        self.chars.clear();
        self.clusters.clear();
    }

    /// Glyphs for a single-codepoint cell. `style` is bit 0 bold, bit 1
    /// italic. If the atlas had to be wiped to make room, `generation`
    /// changes and previously returned glyphs are stale.
    pub fn glyphs_for_char(
        &mut self,
        gpu: &Gpu,
        fonts: &mut Fonts,
        ch: char,
        style: u8,
    ) -> &[AtlasGlyph] {
        let range = match self.chars.get(&(ch, style)) {
            Some(&r) => r,
            None => {
                // Box-drawing and block characters are drawn to fit the
                // cell; everything else comes from the font.
                let glyphs = match sprite::draw(ch, fonts.metrics()) {
                    Some(glyph) => vec![glyph],
                    None => {
                        let mut buf = [0u8; 4];
                        fonts.rasterize(ch.encode_utf8(&mut buf), style & 1 != 0, style & 2 != 0)
                    }
                };
                let r = self.store(gpu, glyphs);
                self.chars.insert((ch, style), r);
                r
            }
        };
        &self.arena[range.0 as usize..(range.0 + range.1) as usize]
    }

    /// Glyphs for a multi-codepoint grapheme cluster.
    pub fn glyphs_for_cluster(
        &mut self,
        gpu: &Gpu,
        fonts: &mut Fonts,
        text: &str,
        style: u8,
    ) -> &[AtlasGlyph] {
        let key = (Box::<str>::from(text), style);
        let range = match self.clusters.get(&key) {
            Some(&r) => r,
            None => {
                let glyphs = fonts.rasterize(text, style & 1 != 0, style & 2 != 0);
                let r = self.store(gpu, glyphs);
                self.clusters.insert(key, r);
                r
            }
        };
        &self.arena[range.0 as usize..(range.0 + range.1) as usize]
    }

    /// Upload bitmaps and return their range in the arena.
    fn store(&mut self, gpu: &Gpu, glyphs: Vec<RasterGlyph>) -> (u32, u32) {
        let fits = |a: &mut Self| {
            let (x, y, h) = (a.shelf_x, a.shelf_y, a.shelf_h);
            let ok = glyphs.iter().all(|g| a.alloc(g.width, g.height).is_some());
            (a.shelf_x, a.shelf_y, a.shelf_h) = (x, y, h);
            ok
        };
        if !fits(self) {
            self.reset();
        }

        let start = self.arena.len() as u32;
        for g in &glyphs {
            let Some((x, y)) = self.alloc(g.width, g.height) else {
                continue;
            };
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &g.data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(g.width * 4),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: g.width,
                    height: g.height,
                    depth_or_array_layers: 1,
                },
            );
            self.arena.push(AtlasGlyph {
                x: x as u16,
                y: y as u16,
                w: g.width as u16,
                h: g.height as u16,
                left: g.left.clamp(i16::MIN.into(), i16::MAX.into()) as i16,
                top: g.top.clamp(i16::MIN.into(), i16::MAX.into()) as i16,
                color: g.color,
            });
        }
        (start, self.arena.len() as u32 - start)
    }
}
