//! Draws a terminal's cells into its own texture.

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::{
    font::{CellMetrics, Fonts},
    session::{
        Cell, CellText, Composing, Cursor, CursorShape, Frame, Grid, UnderlineStyle, cell_flags,
    },
};

use super::{Gpu, PREMULTIPLIED, TEXTURE_FORMAT, atlas::Atlas};

/// Mip levels kept for each terminal texture; side previews are drawn at a
/// fraction of full size and sample the smaller levels.
const MAX_MIPS: u32 = 5;

/// The fewest instances a surface has room for.
const LEAST_CAPACITY: usize = 64;

const KIND_SOLID: u32 = 0;
const KIND_MASK: u32 = 1;
const KIND_COLOR: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    pos: [f32; 2],
    size: [f32; 2],
    uv: [f32; 4],
    color: [u8; 4],
    kind: u32,
}

impl Instance {
    fn solid(x: f32, y: f32, w: f32, h: f32, color: [u8; 3]) -> Self {
        Self {
            pos: [x, y],
            size: [w, h],
            uv: [0.0; 4],
            color: [color[0], color[1], color[2], 255],
            kind: KIND_SOLID,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    size: [f32; 2],
    _pad: [f32; 2],
}

/// The glyph atlas's size, for the shader to find a glyph's texels in it.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct AtlasSize {
    size: [f32; 2],
    _pad: [f32; 2],
}

#[derive(Default)]
struct RowCache {
    cells: Vec<Cell>,
    background: Vec<Instance>,
    foreground: Vec<Instance>,
}

/// GPU state for one terminal: its texture and the cached draw data.
pub struct TermSurface {
    pub texture: wgpu::Texture,
    /// All mip levels, for sampling in the scene.
    pub view: wgpu::TextureView,
    mip_views: Vec<wgpu::TextureView>,
    mip_binds: Vec<wgpu::BindGroup>,
    grid: Grid,
    bind_group: wgpu::BindGroup,
    /// Where its instances go, made when it first draws, as large as it
    /// needs then. (Made with room for thousands, each label of a few
    /// words had 160 KB that nothing used.)
    instances: Option<wgpu::Buffer>,
    capacity: usize,
    rows: Vec<RowCache>,
    cursor: Option<Cursor>,
    /// What an input method is composing, drawn over the rest.
    composing: Option<Composing>,
    background: [u8; 3],
    /// Clear to transparent instead of the background colour (labels).
    transparent: bool,
    atlas_generation: u64,
    drawn: bool,
}

impl TermSurface {
    pub fn width(&self) -> u32 {
        self.texture.width()
    }

    pub fn height(&self) -> u32 {
        self.texture.height()
    }

    pub fn grid(&self) -> Grid {
        self.grid
    }

    /// False until the first frame has been drawn into the texture.
    pub fn has_content(&self) -> bool {
        self.drawn
    }
}

/// Rectangles for one cell's underline in the given style.
fn underline_instances(
    out: &mut Vec<Instance>,
    style: UnderlineStyle,
    (x, y): (f32, f32),
    width: f32,
    stroke: f32,
    cell_bottom: f32,
    color: [u8; 3],
) {
    match style {
        UnderlineStyle::None => {}
        UnderlineStyle::Single => out.push(Instance::solid(x, y, width, stroke, color)),
        UnderlineStyle::Double => {
            // Two lines a stroke apart, kept inside the cell.
            let top = (y - stroke).min(cell_bottom - 3.0 * stroke);
            out.push(Instance::solid(x, top, width, stroke, color));
            out.push(Instance::solid(x, top + 2.0 * stroke, width, stroke, color));
        }
        UnderlineStyle::Curly => {
            // A stepped wave: four segments per cell, alternating height.
            let top = y.min(cell_bottom - 2.0 * stroke);
            let step = width / 4.0;
            for i in 0..4 {
                let dy = if i % 2 == 0 { 0.0 } else { stroke };
                out.push(Instance::solid(
                    x + step * i as f32,
                    top + dy,
                    step,
                    stroke,
                    color,
                ));
            }
        }
        UnderlineStyle::Dotted => {
            let mut dx = 0.0;
            while dx < width {
                out.push(Instance::solid(
                    x + dx,
                    y,
                    stroke.min(width - dx),
                    stroke,
                    color,
                ));
                dx += stroke * 2.0;
            }
        }
        UnderlineStyle::Dashed => {
            let dash = (width * 0.3).round().max(1.0);
            out.push(Instance::solid(x, y, dash, stroke, color));
            out.push(Instance::solid(
                x + (width / 2.0).round(),
                y,
                dash,
                stroke,
                color,
            ));
        }
    }
}

pub struct TermRenderer {
    pub fonts: Fonts,
    atlas: Atlas,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    atlas_layout: wgpu::BindGroupLayout,
    /// What every surface draws its glyphs from: the atlas as it was
    /// after it grew that many times (`Atlas::grown`). One for them all,
    /// so that when it grows the smaller one is let go.
    atlas_bind: (u64, wgpu::BindGroup),
    nearest: wgpu::Sampler,
    mip_pipeline: wgpu::RenderPipeline,
    mip_layout: wgpu::BindGroupLayout,
    linear: wgpu::Sampler,
    scratch: Vec<Instance>,
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

pub(super) fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

pub(super) fn quad_pipeline(
    gpu: &Gpu,
    label: &str,
    shader: &wgpu::ShaderModule,
    layouts: &[Option<&wgpu::BindGroupLayout>],
    buffers: &[Option<wgpu::VertexBufferLayout<'_>>],
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    let pipeline_layout = gpu
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: layouts,
            immediate_size: 0,
        });
    gpu.device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers,
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
}

pub(super) fn texture_sampler_layout(
    gpu: &Gpu,
    label: &str,
    uniform: bool,
) -> wgpu::BindGroupLayout {
    let entries: Vec<_> = if uniform {
        vec![uniform_entry(0), texture_entry(1), sampler_entry(2)]
    } else {
        vec![texture_entry(0), sampler_entry(1)]
    };
    gpu.device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(label),
            entries: &entries,
        })
}

/// The glyph atlas as the shader draws from it: its size, its texture,
/// and texels taken as they are.
fn atlas_bind(
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
    atlas: &Atlas,
    nearest: &wgpu::Sampler,
) -> wgpu::BindGroup {
    let size = gpu
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("term atlas size"),
            contents: bytemuck::bytes_of(&AtlasSize {
                size: atlas.size(),
                _pad: [0.0; 2],
            }),
            usage: wgpu::BufferUsages::UNIFORM,
        });
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("term atlas"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: size.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&atlas.view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(nearest),
            },
        ],
    })
}

impl TermRenderer {
    pub fn new(gpu: &Gpu, fonts: Fonts) -> Self {
        let shader = gpu
            .device
            .create_shader_module(wgpu::include_wgsl!("term.wgsl"));
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("term"),
                entries: &[uniform_entry(0)],
            });
        let atlas_layout = texture_sampler_layout(gpu, "term atlas", true);
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Unorm8x4, 4 => Uint32
        ];
        let pipeline = quad_pipeline(
            gpu,
            "term",
            &shader,
            &[Some(&layout), Some(&atlas_layout)],
            &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Instance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            })],
            TEXTURE_FORMAT,
            Some(PREMULTIPLIED),
        );

        let mip_shader = gpu
            .device
            .create_shader_module(wgpu::include_wgsl!("mip.wgsl"));
        let mip_layout = texture_sampler_layout(gpu, "mip", false);
        let mip_pipeline = quad_pipeline(
            gpu,
            "mip",
            &mip_shader,
            &[Some(&mip_layout)],
            &[],
            TEXTURE_FORMAT,
            None,
        );

        let nearest = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nearest"),
            ..Default::default()
        });
        let linear = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let atlas = Atlas::new(gpu);
        let atlas_bind = (
            atlas.grown,
            atlas_bind(gpu, &atlas_layout, &atlas, &nearest),
        );
        Self {
            fonts,
            atlas,
            pipeline,
            layout,
            atlas_layout,
            atlas_bind,
            nearest,
            mip_pipeline,
            mip_layout,
            linear,
            scratch: Vec::new(),
        }
    }

    pub fn cell_metrics(&self) -> CellMetrics {
        self.fonts.metrics()
    }

    /// Changes when the glyph atlas was wiped; every surface then needs a
    /// full frame.
    pub fn atlas_generation(&self) -> u64 {
        self.atlas.generation
    }

    pub fn create_surface(&self, gpu: &Gpu, grid: Grid, transparent: bool) -> TermSurface {
        let (width, height) = grid.pixel_size();
        let mips = (32 - width.max(height).leading_zeros()).clamp(1, MAX_MIPS);
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("terminal"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TEXTURE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        let mip_views: Vec<_> = (0..mips)
            .map(|level| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let mip_binds = mip_views
            .iter()
            .take(mips as usize - 1)
            .map(|src| {
                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("mip"),
                    layout: &self.mip_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(src),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.linear),
                        },
                    ],
                })
            })
            .collect();

        let bind_group = self.bind(gpu, (width, height));
        TermSurface {
            texture,
            view,
            mip_views,
            mip_binds,
            grid,
            bind_group,
            instances: None,
            capacity: 0,
            rows: Vec::new(),
            cursor: None,
            composing: None,
            background: [0; 3],
            transparent,
            atlas_generation: self.atlas.generation,
            drawn: false,
        }
    }

    /// What a surface `size` pixels large draws with: its size.
    fn bind(&self, gpu: &Gpu, (width, height): (u32, u32)) -> wgpu::BindGroup {
        let globals = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("term globals"),
                contents: bytemuck::bytes_of(&Globals {
                    size: [width as f32, height as f32],
                    _pad: [0.0; 2],
                }),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("term"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        })
    }

    fn instance_buffer(gpu: &Gpu, capacity: usize) -> wgpu::Buffer {
        gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("term instances"),
            size: (capacity * size_of::<Instance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn glyph_instances(
        &mut self,
        gpu: &Gpu,
        cell: &Cell,
        x: f32,
        y: f32,
        color: [u8; 3],
        out: &mut Vec<Instance>,
    ) {
        let style = cell.flags & (cell_flags::BOLD | cell_flags::ITALIC);
        let glyphs = match &cell.text {
            CellText::None => return,
            CellText::Char(c) => self.atlas.glyphs_for_char(gpu, &mut self.fonts, *c, style),
            CellText::Cluster(s) => self
                .atlas
                .glyphs_for_cluster(gpu, &mut self.fonts, s, style),
        };
        for g in glyphs {
            out.push(Instance {
                pos: [x + f32::from(g.left), y + f32::from(g.top)],
                size: [f32::from(g.w), f32::from(g.h)],
                uv: [
                    f32::from(g.x),
                    f32::from(g.y),
                    f32::from(g.w),
                    f32::from(g.h),
                ],
                color: [color[0], color[1], color[2], 255],
                kind: if g.color { KIND_COLOR } else { KIND_MASK },
            });
        }
    }

    fn build_row(&mut self, gpu: &Gpu, grid: Grid, y: u16, cells: Vec<Cell>) -> RowCache {
        let m = self.fonts.metrics();
        let (cw, ch) = (grid.cell_w as f32, grid.cell_h as f32);
        let top = (grid.pad + grid.top) as f32 + f32::from(y) * ch;
        let left = |x: u16| grid.pad as f32 + f32::from(x) * cw;

        let mut background: Vec<Instance> = Vec::new();
        let mut foreground = Vec::new();
        // Run of adjacent cells sharing a background: (start, end, colour).
        let mut run: Option<(u16, u16, [u8; 3])> = None;
        let flush = |run: &mut Option<(u16, u16, [u8; 3])>, out: &mut Vec<Instance>| {
            if let Some((start, end, color)) = run.take() {
                out.push(Instance::solid(
                    left(start),
                    top,
                    f32::from(end - start) * cw,
                    ch,
                    color,
                ));
            }
        };

        for cell in &cells {
            let span = if cell.flags & cell_flags::WIDE != 0 {
                2
            } else {
                1
            };
            match (cell.bg, &mut run) {
                (Some(bg), Some((_, end, color))) if *end == cell.x && *color == bg => {
                    *end = cell.x + span;
                }
                (Some(bg), _) => {
                    flush(&mut run, &mut background);
                    run = Some((cell.x, cell.x + span, bg));
                }
                (None, _) => flush(&mut run, &mut background),
            }

            let x = left(cell.x);
            self.glyph_instances(gpu, cell, x, top, cell.fg, &mut foreground);
            let width = cw * f32::from(span);
            underline_instances(
                &mut foreground,
                cell.underline,
                (x, top + m.underline_y),
                width,
                m.stroke,
                top + ch,
                cell.underline_color,
            );
            if cell.flags & cell_flags::OVERLINE != 0 {
                foreground.push(Instance::solid(x, top, width, m.stroke, cell.fg));
            }
            if cell.flags & cell_flags::STRIKE != 0 {
                foreground.push(Instance::solid(
                    x,
                    top + m.strike_y,
                    width,
                    m.stroke,
                    cell.fg,
                ));
            }
        }
        flush(&mut run, &mut background);
        RowCache {
            cells,
            background,
            foreground,
        }
    }

    /// Apply a frame's changes to the surface's cached rows.
    fn apply(&mut self, gpu: &Gpu, surface: &mut TermSurface, frame: Frame) {
        let rows = usize::from(frame.rows);
        if frame.full {
            surface.rows.clear();
        }
        surface.rows.resize_with(rows, RowCache::default);
        for (y, cells) in frame.changed {
            if usize::from(y) < rows {
                surface.rows[usize::from(y)] = self.build_row(gpu, surface.grid, y, cells);
            }
        }
        surface.cursor = frame.cursor;
        surface.composing = frame.composing;
        surface.background = frame.bg;
    }

    /// Whether `frame` can be applied to `surface` as-is. It cannot when the
    /// surface's cached rows are stale and the frame only carries changes.
    pub fn accepts(&self, surface: &TermSurface, frame: &Frame) -> bool {
        frame.full
            || (surface.atlas_generation == self.atlas.generation
                && surface.rows.len() == usize::from(frame.rows))
    }

    /// True if drawing `frame` would leave the texture unchanged.
    pub fn is_noop(&self, surface: &TermSurface, frame: &Frame) -> bool {
        surface.drawn
            && !frame.full
            && frame.changed.is_empty()
            && frame.cursor == surface.cursor
            && frame.composing == surface.composing
            && frame.bg == surface.background
    }

    /// Redraw the surface's texture from a frame. The caller must check
    /// [`accepts`](Self::accepts) first and request a full frame otherwise.
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        surface: &mut TermSurface,
        frame: Frame,
    ) {
        gpu.picture_changed();
        let generation = self.atlas.generation;
        self.apply(gpu, surface, frame);
        // The glyphs of what is being composed are found now, with the
        // rows': many new ones (a line of Japanese) may fill the atlas
        // and wipe it, and the rows are built again below if so.
        if let Some(composing) = &surface.composing {
            let mut found = Vec::new();
            for cell in &composing.cells {
                self.glyph_instances(gpu, cell, 0.0, 0.0, cell.fg, &mut found);
            }
        }
        if self.atlas.generation != generation {
            // The atlas was wiped while building: rows built before the wipe
            // point at stale glyphs, so rebuild them all from their cells.
            let grid = surface.grid;
            let rows = std::mem::take(&mut surface.rows);
            surface.rows = rows
                .into_iter()
                .enumerate()
                .map(|(y, row)| self.build_row(gpu, grid, y as u16, row.cells))
                .collect();
        }
        surface.atlas_generation = self.atlas.generation;

        let grid = surface.grid;
        let m = self.fonts.metrics();
        let (cw, ch) = (grid.cell_w as f32, grid.cell_h as f32);
        let mut instances = std::mem::take(&mut self.scratch);
        instances.clear();
        for row in &surface.rows {
            instances.extend_from_slice(&row.background);
        }

        // The cell under a block cursor is redrawn in the background colour
        // so it stays readable, or in the colour a theme gives it.
        let mut under_cursor = None;
        if let Some(cursor) = surface.cursor {
            let x = grid.pad as f32 + f32::from(cursor.x) * cw;
            let y = (grid.pad + grid.top) as f32 + f32::from(cursor.y) * ch;
            let s = m.stroke.max(2.0);
            let cell = surface
                .rows
                .get(usize::from(cursor.y))
                .and_then(|row| row.cells.iter().find(|c| c.x == cursor.x));
            // A cursor on a wide character covers both of its cells.
            let wide = cell.is_some_and(|c| c.flags & cell_flags::WIDE != 0);
            let w = if wide { cw * 2.0 } else { cw };
            match cursor.shape {
                CursorShape::Block => {
                    instances.push(Instance::solid(x, y, w, ch, cursor.color));
                    under_cursor = cell.cloned().map(|cell| (cell, x, y, cursor.text));
                }
                CursorShape::Bar => instances.push(Instance::solid(x, y, s, ch, cursor.color)),
                CursorShape::Underline => {
                    instances.push(Instance::solid(x, y + ch - s, w, s, cursor.color));
                }
                CursorShape::Hollow => {
                    instances.push(Instance::solid(x, y, w, s, cursor.color));
                    instances.push(Instance::solid(x, y + ch - s, w, s, cursor.color));
                    instances.push(Instance::solid(x, y, s, ch, cursor.color));
                    instances.push(Instance::solid(x + w - s, y, s, ch, cursor.color));
                }
            }
        }
        for row in &surface.rows {
            instances.extend_from_slice(&row.foreground);
        }
        if let Some((cell, x, y, text)) = under_cursor {
            let color = text.unwrap_or(cell.bg.unwrap_or(surface.background));
            self.glyph_instances(gpu, &cell, x, y, color, &mut instances);
        }
        // What is being composed goes over everything, the cursor too:
        // each character on its own background, underlined, and the input
        // method's caret as a bar.
        if let Some(composing) = &surface.composing {
            let y = (grid.pad + grid.top) as f32 + f32::from(composing.y) * ch;
            let left = |x: u16| grid.pad as f32 + f32::from(x) * cw;
            for cell in &composing.cells {
                let x = left(cell.x);
                let span = if cell.flags & cell_flags::WIDE != 0 {
                    2.0
                } else {
                    1.0
                };
                let bg = cell.bg.unwrap_or(surface.background);
                instances.push(Instance::solid(x, y, cw * span, ch, bg));
                self.glyph_instances(gpu, cell, x, y, cell.fg, &mut instances);
                underline_instances(
                    &mut instances,
                    cell.underline,
                    (x, y + m.underline_y),
                    cw * span,
                    m.stroke,
                    y + ch,
                    cell.underline_color,
                );
            }
            if let Some(caret) = composing.caret {
                let s = m.stroke.max(2.0);
                let x = left(caret);
                instances.push(Instance::solid(x, y, s, ch, composing.caret_color));
            }
        }

        // The atlas may have grown while the glyphs were found: the pass
        // draws from it as it is now.
        if self.atlas_bind.0 != self.atlas.grown {
            let bind = atlas_bind(gpu, &self.atlas_layout, &self.atlas, &self.nearest);
            self.atlas_bind = (self.atlas.grown, bind);
        }
        let buffer = match surface.instances.take() {
            Some(buffer) if instances.len() <= surface.capacity => buffer,
            _ => {
                surface.capacity = instances.len().next_power_of_two().max(LEAST_CAPACITY);
                Self::instance_buffer(gpu, surface.capacity)
            }
        };
        gpu.queue
            .write_buffer(&buffer, 0, bytemuck::cast_slice(&instances));
        let buffer = surface.instances.insert(buffer);

        let bg = surface.background;
        let clear = if surface.transparent {
            wgpu::Color::TRANSPARENT
        } else {
            wgpu::Color {
                r: f64::from(bg[0]) / 255.0,
                g: f64::from(bg[1]) / 255.0,
                b: f64::from(bg[2]) / 255.0,
                a: 1.0,
            }
        };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("terminal"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &surface.mip_views[0],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &surface.bind_group, &[]);
            pass.set_bind_group(1, &self.atlas_bind.1, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..4, 0..instances.len() as u32);
        }

        for level in 1..surface.mip_views.len() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("terminal mip"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &surface.mip_views[level],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.mip_pipeline);
            pass.set_bind_group(0, &surface.mip_binds[level - 1], &[]);
            pass.draw(0..4, 0..1);
        }

        surface.drawn = true;
        self.scratch = instances;
    }
}
