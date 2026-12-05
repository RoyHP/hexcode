//! Composites terminal textures as quads in a 3D scene.
//!
//! World units are physical pixels. A tile at depth 0 at full size maps
//! one texel to one screen pixel, so the active terminal is pixel-exact;
//! tiles pushed back or drawn smaller get filtered sampling.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec3, Vec4};

use super::{
    Gpu, PREMULTIPLIED,
    term::{quad_pipeline, texture_sampler_layout},
};

const FOV_Y: f32 = 0.6;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TileUniform {
    mvp: [f32; 16],
    quad: [f32; 2],
    content: [f32; 2],
    border_color: [f32; 4],
    glow_color: [f32; 4],
    radius: f32,
    border_width: f32,
    glow_radius: f32,
    opacity: f32,
    dim: f32,
    shadow: f32,
    progress: f32,
    accent: f32,
    fill: [f32; 4],
    accent_color: [f32; 4],
    icon: f32,
    _pad: f32,
    crop: [f32; 2],
}

/// The symbol drawn on a button tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// An ordinary tile showing its texture.
    None,
    Plus,
    Cross,
    /// A flat fill with no symbol.
    Blank,
    /// A star in the fill's colour with nothing behind it: its outline,
    /// and filled in.
    Star,
    StarFilled,
    /// A fill with nothing drawn on it that fades away towards the bottom
    /// of the tile, or towards the top.
    FadeDown,
    FadeUp,
    /// No connection: a dot with two arcs of signal fanning out above it,
    /// struck through, in the accent colour on the fill.
    Unlinked,
    /// Out into a window of its own: an arrow leaving the corner of a
    /// square, on the fill.
    PopOut,
}

/// How to draw one tile this frame.
#[derive(Clone, Copy, Debug)]
pub struct TileParams {
    /// Centre in pixels from the top-left; `z` is depth towards the viewer.
    pub center: Vec3,
    /// Size of the content rectangle in pixels.
    pub size: Vec2,
    pub radius: f32,
    pub border_color: [f32; 4],
    pub border_width: f32,
    /// RGB plus intensity in alpha.
    pub glow_color: [f32; 4],
    pub glow_radius: f32,
    pub opacity: f32,
    /// 0 = full brightness, 1 = black.
    pub dim: f32,
    pub shadow: f32,
    /// Fraction of the perimeter the glow and border tint still cover.
    pub progress: f32,
    /// How strongly the border takes on a colour of its own, 0 to 1, and
    /// that colour: the glow's, as a rule.
    pub accent: f32,
    pub accent_color: [f32; 3],
    /// Buttons only: the symbol, and the colour behind it.
    pub icon: Icon,
    pub fill: [f32; 4],
    /// Rows of the picture the tile is kept to, if not all of them: the
    /// first, and the one after the last. Whatever of the tile, its glow
    /// and its shadow is outside them is not drawn.
    pub clip: Option<(f32, f32)>,
    /// How much of the picture is shown, from its top-left corner, across
    /// and down: all of it at (1, 1).
    pub crop: Vec2,
}

impl TileParams {
    /// A flat, undecorated tile: no border, glow or shadow.
    pub fn plain(center: Vec3, size: Vec2) -> Self {
        Self {
            center,
            size,
            radius: 0.0,
            border_color: [0.0; 4],
            border_width: 0.0,
            glow_color: [0.0; 4],
            glow_radius: 0.0,
            opacity: 1.0,
            dim: 0.0,
            shadow: 0.0,
            progress: 1.0,
            accent: 0.0,
            accent_color: [0.0; 3],
            icon: Icon::None,
            fill: [0.0; 4],
            clip: None,
            crop: Vec2::ONE,
        }
    }

    /// The rows of a picture `height` high that the tile may be drawn in:
    /// the first and how many. None at all if it is kept out of every one.
    fn rows(&self, height: u32) -> Option<(u32, u32)> {
        let Some((top, bottom)) = self.clip else {
            return Some((0, height));
        };
        let top = top.round().clamp(0.0, height as f32) as u32;
        let bottom = bottom.round().clamp(0.0, height as f32) as u32;
        (bottom > top).then(|| (top, bottom - top))
    }
}

/// Per-tile GPU resources.
pub struct TileGpu {
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

pub struct Scene {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// For pixel art: each texel a hard-edged square, however enlarged.
    nearest: wgpu::Sampler,
    /// Stand-in texture for button tiles, which draw no content.
    blank: wgpu::TextureView,
}

impl Scene {
    pub fn new(gpu: &Gpu, target_format: wgpu::TextureFormat) -> Self {
        let shader = gpu
            .device
            .create_shader_module(wgpu::include_wgsl!("scene.wgsl"));
        let layout = texture_sampler_layout(gpu, "scene", true);
        let pipeline = quad_pipeline(
            gpu,
            "scene",
            &shader,
            &layout,
            &[],
            target_format,
            Some(PREMULTIPLIED),
        );
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("scene"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 16,
            ..Default::default()
        });
        let nearest = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("pixels"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let blank = gpu
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("blank"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: super::TEXTURE_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        Self {
            pipeline,
            layout,
            sampler,
            nearest,
            blank,
        }
    }

    /// A tile for a button, which is drawn entirely by the shader.
    pub fn create_button(&self, gpu: &Gpu) -> TileGpu {
        self.create_tile(gpu, &self.blank)
    }

    pub fn create_tile(&self, gpu: &Gpu, content: &wgpu::TextureView) -> TileGpu {
        self.create_sampled(gpu, content, &self.sampler)
    }

    fn create_sampled(
        &self,
        gpu: &Gpu,
        content: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> TileGpu {
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tile"),
            size: size_of::<TileUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tile"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(content),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        TileGpu { buffer, bind_group }
    }

    /// A tile showing a small fixed picture, `size` pixels square (RGBA,
    /// see-through or solid).
    pub fn create_picture(&self, gpu: &Gpu, size: u32, rgba: &[u8]) -> TileGpu {
        let extent = wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: super::TEXTURE_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            texture.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size * 4),
                rows_per_image: None,
            },
            extent,
        );
        self.create_tile(gpu, &texture.create_view(&Default::default()))
    }

    /// A tile for pixel art, `width` by `height` texels, drawn with hard
    /// edges however much it is enlarged (each texel a square). Its
    /// picture is given, and changed, with [`Scene::write_pixels`].
    pub fn create_pixels(&self, gpu: &Gpu, width: u32, height: u32) -> (TileGpu, wgpu::Texture) {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("pixels"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: super::TEXTURE_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let tile = self.create_sampled(
            gpu,
            &texture.create_view(&Default::default()),
            &self.nearest,
        );
        (tile, texture)
    }

    /// Put a picture (RGBA, see-through or solid) into a pixel art tile's
    /// texture, the same size as the texture.
    pub fn write_pixels(gpu: &Gpu, texture: &wgpu::Texture, rgba: &[u8]) {
        gpu.queue.write_texture(
            texture.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(texture.width() * 4),
                rows_per_image: None,
            },
            texture.size(),
        );
    }

    /// Camera that maps the z = 0 plane to pixel coordinates.
    fn view_projection(width: f32, height: f32) -> Mat4 {
        let distance = (height / 2.0) / (FOV_Y / 2.0).tan();
        // The camera sits in front of the window's centre looking straight
        // down -z, so the view matrix is just a translation.
        let view = Mat4::from_translation(Vec3::new(-width / 2.0, height / 2.0, -distance));
        let (near, far) = (distance * 0.05, distance * 20.0);
        let f = 1.0 / (FOV_Y / 2.0).tan();
        // Right-handed perspective with depth in 0..1.
        let proj = Mat4::from_cols(
            Vec4::new(f / (width / height), 0.0, 0.0, 0.0),
            Vec4::new(0.0, f, 0.0, 0.0),
            Vec4::new(0.0, 0.0, far / (near - far), -1.0),
            Vec4::new(0.0, 0.0, near * far / (near - far), 0.0),
        );
        proj * view
    }

    fn model(p: &TileParams) -> Mat4 {
        // Local space is y-down pixels centred on the tile.
        Mat4::from_translation(Vec3::new(p.center.x, -p.center.y, p.center.z))
            * Mat4::from_scale(Vec3::new(1.0, -1.0, 1.0))
    }

    /// Screen positions (in pixels) of a tile's content corners, in order
    /// around the quad. Used for hit testing.
    pub fn corners(viewport: (u32, u32), p: &TileParams) -> [Vec2; 4] {
        let (w, h) = (viewport.0 as f32, viewport.1 as f32);
        let mvp = Self::view_projection(w, h) * Self::model(p);
        let half = p.size / 2.0;
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(sx, sy)| {
            let ndc = mvp.project_point3(Vec3::new(half.x * sx, half.y * sy, 0.0));
            Vec2::new((ndc.x + 1.0) / 2.0 * w, (1.0 - ndc.y) / 2.0 * h)
        })
    }

    /// Draw tiles back to front in the order given.
    pub fn draw(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        viewport: (u32, u32),
        clear: [f64; 3],
        tiles: &[(&TileGpu, TileParams)],
    ) {
        let vp = Self::view_projection(viewport.0 as f32, viewport.1 as f32);
        for (tile, p) in tiles {
            let model = Self::model(p);
            let margin = p.glow_radius.max(0.0);
            let uniform = TileUniform {
                mvp: (vp * model).to_cols_array(),
                quad: [p.size.x + 2.0 * margin, p.size.y + 2.0 * margin],
                content: p.size.to_array(),
                border_color: p.border_color,
                glow_color: p.glow_color,
                radius: p.radius,
                border_width: p.border_width,
                glow_radius: margin.max(1.0),
                opacity: p.opacity,
                dim: p.dim,
                shadow: p.shadow,
                progress: p.progress,
                accent: p.accent,
                fill: p.fill,
                accent_color: [p.accent_color[0], p.accent_color[1], p.accent_color[2], 0.0],
                icon: match p.icon {
                    Icon::None => 0.0,
                    Icon::Plus => 1.0,
                    Icon::Cross => 2.0,
                    Icon::Blank => 3.0,
                    Icon::Star => 4.0,
                    Icon::StarFilled => 5.0,
                    Icon::FadeDown => 6.0,
                    Icon::FadeUp => 7.0,
                    Icon::Unlinked => 8.0,
                    Icon::PopOut => 9.0,
                },
                _pad: 0.0,
                crop: p.crop.into(),
            };
            gpu.queue
                .write_buffer(&tile.buffer, 0, bytemuck::bytes_of(&uniform));
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("scene"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: clear[0],
                        g: clear[1],
                        b: clear[2],
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        // A tile kept to some rows of the picture is cut off at them by
        // the scissor rectangle, which stays as it is until it changes.
        let mut rows = (0, viewport.1);
        for (tile, p) in tiles {
            let Some(wanted) = p.rows(viewport.1) else {
                continue;
            };
            if wanted != rows {
                rows = wanted;
                pass.set_scissor_rect(0, rows.0, viewport.0, rows.1);
            }
            pass.set_bind_group(0, &tile.bind_group, &[]);
            pass.draw(0..4, 0..1);
        }
    }
}
