//! Draws the About screen (see `crate::about`): once at its own small size,
//! and that made as large as the window, a square of the window's pixels for
//! each. What it costs is hardly more than the second, which only copies.

use super::{Gpu, TEXTURE_FORMAT};

/// How large the screen is in its own pixels.
pub const SIZE: (u32, u32) = (336, 224);
/// How many lanes there are in the tunnel, how many rows of them are said, and
/// which of those the ring is at (the ones before it have passed).
pub const LANES: usize = 12;
pub const ROWS: usize = 32;
pub const BEHIND: usize = 4;

/// All that changes from one picture to the next (`Look` in about.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Look {
    pub end: [f32; 2],
    pub eye: [f32; 2],
    pub turn: [f32; 2],
    pub row: f32,
    pub deep: f32,
    pub along: f32,
    pub wave: f32,
    pub shine: f32,
    pub still: f32,
    pub loud: [f32; LANES],
    pub lights: [[u8; LANES]; ROWS],
}

pub struct Painter {
    small: wgpu::RenderPipeline,
    large: wgpu::RenderPipeline,
    look: wgpu::Buffer,
    scale: wgpu::Buffer,
    art: wgpu::Texture,
    made: wgpu::TextureView,
    first: wgpu::BindGroup,
    second: wgpu::BindGroup,
}

fn texture(
    gpu: &Gpu,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("about"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: usage | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn write(gpu: &Gpu, texture: &wgpu::Texture, data: &[u8]) {
    let bytes = data.len() as u32 / texture.height();
    gpu.write_texture(
        texture.as_image_copy(),
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(bytes),
            rows_per_image: None,
        },
        texture.size(),
    );
}

impl Painter {
    /// `art` is what stands still, as wide as the screen, with the name
    /// under it; `words` the strip that goes by, so wide.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        art: &[u8],
        (wide, words): (usize, &[u8]),
    ) -> Self {
        let device = &gpu.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("about"),
            source: wgpu::ShaderSource::Wgsl(include_str!("about.wgsl").into()),
        });
        let pipeline = |entry: &str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("about"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("whole"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let small = pipeline("small", TEXTURE_FORMAT);
        let large = pipeline("large", format);
        let buffer = |size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("about"),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let (look, scale) = (buffer(size_of::<Look>()), buffer(16));
        let copied = wgpu::TextureUsages::COPY_DST;
        let high = art.len() as u32 / 4 / SIZE.0;
        let still = texture(gpu, (SIZE.0, high), TEXTURE_FORMAT, copied);
        write(gpu, &still, art);
        let format = wgpu::TextureFormat::R8Unorm;
        let strip = texture(
            gpu,
            (wide as u32, (words.len() / wide) as u32),
            format,
            copied,
        );
        write(gpu, &strip, words);
        let drawn = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let made = texture(gpu, SIZE, TEXTURE_FORMAT, drawn).create_view(&Default::default());
        let bind = |pipeline: &wgpu::RenderPipeline, entries: &[wgpu::BindingResource]| {
            let entries: Vec<_> = (0..)
                .zip(entries)
                .map(|(binding, resource)| wgpu::BindGroupEntry {
                    binding,
                    resource: resource.clone(),
                })
                .collect();
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("about"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &entries,
            })
        };
        let view = |texture: &wgpu::Texture| texture.create_view(&Default::default());
        let first = bind(
            &small,
            &[
                look.as_entire_binding(),
                wgpu::BindingResource::TextureView(&view(&still)),
                wgpu::BindingResource::TextureView(&view(&strip)),
            ],
        );
        let second = bind(
            &large,
            &[
                wgpu::BindingResource::TextureView(&made),
                scale.as_entire_binding(),
            ],
        );
        Self {
            small,
            large,
            look,
            scale,
            art: still,
            made,
            first,
            second,
        }
    }

    /// What stands still is another.
    pub fn redress(&self, gpu: &Gpu, art: &[u8]) {
        write(gpu, &self.art, art);
    }

    /// Draw it into a window `width` pixels wide.
    pub fn draw(&self, gpu: &Gpu, look: &Look, target: &wgpu::TextureView, width: u32) {
        let by = width as f32 / SIZE.0 as f32;
        gpu.queue
            .write_buffer(&self.look, 0, bytemuck::bytes_of(look));
        gpu.queue
            .write_buffer(&self.scale, 0, bytemuck::cast_slice(&[by, 0.0, 0.0, 0.0]));
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        for (pipeline, bound, view) in [
            (&self.small, &self.first, &self.made),
            (&self.large, &self.second, target),
        ] {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("about"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bound, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.queue.submit([encoder.finish()]);
    }
}
