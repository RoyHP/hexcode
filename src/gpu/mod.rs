//! GPU rendering on Metal (through wgpu).
//!
//! Two stages: each terminal is drawn into its own texture only when its
//! content changes ([`TermRenderer`]), and every frame those textures are
//! composited as quads in a 3D scene ([`Scene`]).

pub mod about;
mod atlas;
pub mod scene;
mod term;

use anyhow::{Context, Result};

pub use scene::{Icon, Scene, TileParams, WindowKind};
pub use term::{TermRenderer, TermSurface};

/// Format of terminal textures and offscreen targets. Colours are kept as
/// sRGB-encoded values end to end, so blending matches other terminals.
pub const TEXTURE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub struct Gpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// Counts every change to a picture a tile may show: a terminal or a
    /// label drawn, pixels written, the glyph atlas grown. A window whose tiles are
    /// as they were, with this count as it was, would be drawn exactly as
    /// it is shown already (see `Scene::draw`).
    pictures: std::sync::atomic::AtomicU64,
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
            pictures: Default::default(),
        })
    }

    /// Note that a picture some tile may show has changed, or that there
    /// is a new one.
    pub fn picture_changed(&self) {
        self.pictures
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// How many times pictures have changed (see `picture_changed`).
    pub fn pictures(&self) -> u64 {
        self.pictures.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Put pixels into a texture. Every write to a texture goes through
    /// here, so that it is seen to change what is shown.
    pub fn write_texture(
        &self,
        texture: wgpu::TexelCopyTextureInfo<'_>,
        data: &[u8],
        layout: wgpu::TexelCopyBufferLayout,
        size: wgpu::Extent3d,
    ) {
        self.picture_changed();
        self.queue.write_texture(texture, data, layout, size);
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// Every source file under `dir`, with its text.
    fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("read the source folder") {
            let path = entry.expect("a source entry").path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).expect("read a source file");
                out.push((path.display().to_string(), text));
            }
        }
    }

    #[test]
    fn every_change_to_a_picture_is_counted() {
        // A frame is not drawn again when its tiles are as they were and
        // no picture has changed (`Scene::draw`). A write to a texture, or
        // a pass or a copy into one, that went around the count would
        // leave the window showing the picture as it was before.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        sources(&root, &mut files);
        assert!(files.len() > 50);
        let squeezed = |text: &str| text.split_whitespace().collect::<String>();
        // How many times each file may do each: the one write to a texture
        // there is, which counts; the passes `TermRenderer::draw` draws
        // into a terminal's picture, after counting, and the one
        // `Scene::draw` draws into the window, which is what decides; and
        // the copy into the atlas when it grows, which counts. (And the two
        // the About screen is drawn with, into a picture no tile shows and
        // a window that has no tiles.) A new one anywhere must be counted,
        // and this list changed with it.
        let allowed = |path: &Path, what: &str| match (what, path.file_name()) {
            ("queue.write_texture", Some(name)) if name == "mod.rs" => 1,
            ("begin_render_pass", Some(name)) if name == "term.rs" => 2,
            ("begin_render_pass", Some(name)) if name == "scene.rs" => 1,
            ("begin_render_pass", Some(name)) if name == "about.rs" => 1,
            ("copy_texture_to_texture", Some(name)) if name == "atlas.rs" => 1,
            _ => 0,
        };
        for (path, text) in &files {
            let path = Path::new(path);
            let in_gpu = path.parent().is_some_and(|dir| dir.ends_with("gpu"));
            let text = squeezed(text);
            for what in [
                "queue.write_texture",
                "Queue::write_texture",
                "begin_render_pass",
                "begin_compute_pass",
                "copy_buffer_to_texture",
                "copy_texture_to_texture",
                "clear_texture",
            ] {
                let found = text.matches(&format!("{what}(")).count();
                let allowed = if in_gpu { allowed(path, what) } else { 0 };
                assert_eq!(
                    found,
                    allowed,
                    "{} changes a picture with {what} where it is not counted",
                    path.display()
                );
            }
            // Nor is a texture written to by any other name for the queue
            // (one kept aside, say): every write is a call on the `Gpu`,
            // as a `gpu` or a `gpu()`, but the one in `Gpu::write_texture`
            // itself, which counts. (This goes by the names; it is spelled
            // so that this file does not write to one of its own.)
            let write = format!(".{}(", "write_texture");
            let around = (text.match_indices(&write))
                .filter(|(at, _)| {
                    let before = &text[..*at];
                    !before.ends_with("gpu") && !before.ends_with("gpu()")
                })
                .count();
            let allowed = if in_gpu {
                allowed(path, "queue.write_texture")
            } else {
                0
            };
            assert_eq!(
                around,
                allowed,
                "{} writes to a texture other than through Gpu::write_texture",
                path.display()
            );
        }
        // And the terminal's passes are drawn by `TermRenderer::draw`
        // after it counts, not before it, nor anywhere else.
        let (_, term) = (files.iter())
            .find(|(path, _)| path.ends_with(&format!("gpu{}term.rs", std::path::MAIN_SEPARATOR)))
            .expect("the terminal renderer");
        let after = |from: usize, what: &str| term[from..].find(what).map(|at| from + at);
        let draw = after(0, "\n    pub fn draw(").expect("TermRenderer::draw");
        let counted = after(draw, "gpu.picture_changed();").expect("draw counts");
        // (Spelled so that this file does not draw a pass of its own.)
        let pass = format!("{}(", "begin_render_pass");
        let passes: Vec<usize> = term.match_indices(&pass).map(|(at, _)| at).collect();
        assert!(!passes.is_empty());
        let next_fn = [
            "\n    fn ",
            "\n    pub fn ",
            "\nfn ",
            "\npub fn ",
            "\nimpl ",
        ]
        .iter()
        .filter_map(|what| after(counted, what))
        .min()
        .unwrap_or(term.len());
        for pass in passes {
            assert!(
                counted < pass && pass < next_fn,
                "a terminal pass is drawn outside TermRenderer::draw, or before it counts"
            );
        }
    }
}
