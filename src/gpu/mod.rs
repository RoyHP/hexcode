//! GPU rendering on Metal (through wgpu).
//!
//! Two stages: each terminal is drawn into its own texture only when its
//! content changes ([`TermRenderer`]), and every frame those textures are
//! composited as quads in a 3D scene ([`Scene`]).

mod atlas;
pub mod scene;
mod term;

use anyhow::{Context, Result};

pub use scene::{Icon, Scene, TileParams};
pub use term::{TermRenderer, TermSurface};

/// Format of terminal textures and offscreen targets. Colours are kept as
/// sRGB-encoded values end to end, so blending matches other terminals.
pub const TEXTURE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub struct Gpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

pub fn instance() -> wgpu::Instance {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::METAL;
    wgpu::Instance::new(desc)
}

impl Gpu {
    pub fn new(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<Self> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            ..Default::default()
        }))
        .context("no Metal adapter available")?;
        // Take what the GPU offers rather than wgpu's conservative
        // defaults, whose 8192-pixel texture limit a large display exceeds.
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("hexcode"),
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .context("request Metal device")?;
        Ok(Self {
            adapter,
            device,
            queue,
        })
    }
}

/// Premultiplied-alpha "over" blending, used by every pipeline.
pub(crate) const PREMULTIPLIED: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

/// Copy a texture's first mip level back to the CPU as tightly packed RGBA.
pub fn read_texture(gpu: &Gpu, texture: &wgpu::Texture) -> Result<Vec<u8>> {
    let (width, height) = (texture.width(), texture.height());
    let row_bytes = width * 4;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([encoder.finish()]);

    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .context("wait for readback")?;
    rx.recv()
        .context("readback channel")?
        .context("map readback buffer")?;

    let data = slice.get_mapped_range().context("read mapped buffer")?;
    let mut out = Vec::with_capacity((row_bytes * height) as usize);
    for row in data.chunks_exact(padded as usize) {
        out.extend_from_slice(&row[..row_bytes as usize]);
    }
    Ok(out)
}
