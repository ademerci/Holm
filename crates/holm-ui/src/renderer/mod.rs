//! Dual GPU (`wgpu`) + CPU (`tiny-skia` / `softbuffer` / `x11rb`) renderer abstraction
//! sharing the single `DisplayList` IR and non-sRGB premultiplied sRGB color math.

pub mod cpu_renderer;
pub mod wgpu_renderer;

use rustc_hash::FxHashMap;
use thiserror::Error;

use crate::adapters::NativeWindow;
use crate::display_list::{DisplayList, TextureId};
use crate::fonts::GlyphAtlas;

pub use cpu_renderer::CpuRenderer;
pub use wgpu_renderer::WgpuRenderer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderBackend {
    AutoGpuWithCpuFallback,
    ForceCpu,
}

impl RenderBackend {
    /// Resolves backend preference from environment variables:
    /// `HOLM_CPU=1` or non-empty `HOLM_SELFTEST` forces CPU unless `HOLM_GPU=1`.
    pub fn from_env() -> Self {
        let gpu_override = std::env::var("HOLM_GPU").ok().as_deref() == Some("1");
        if gpu_override {
            return Self::AutoGpuWithCpuFallback;
        }
        let cpu_flag = std::env::var("HOLM_CPU").ok().as_deref() == Some("1");
        let selftest = std::env::var("HOLM_SELFTEST")
            .ok()
            .map(|v| !v.is_empty())
            .unwrap_or(false);
        if cpu_flag || selftest {
            Self::ForceCpu
        } else {
            Self::AutoGpuWithCpuFallback
        }
    }

    /// Pure deterministic helper for unit-testing environment resolution without mutating process env.
    pub fn resolve(holm_gpu: Option<&str>, holm_cpu: Option<&str>, holm_selftest: Option<&str>) -> Self {
        if holm_gpu == Some("1") {
            return Self::AutoGpuWithCpuFallback;
        }
        if holm_cpu == Some("1") || holm_selftest.is_some_and(|v| !v.is_empty()) {
            Self::ForceCpu
        } else {
            Self::AutoGpuWithCpuFallback
        }
    }

    pub const fn mode_label(self) -> &'static str {
        match self {
            Self::AutoGpuWithCpuFallback => "gpu",
            Self::ForceCpu => "cpu",
        }
    }
}

const SOFTWARE_ADAPTER_KEYWORDS: &[&str] = &[
    "llvmpipe",
    "lavapipe",
    "softpipe",
    "swrast",
    "swiftshader",
    "basic render",
    "warp",
];

/// Rejects `wgpu::DeviceType::Cpu` and known software/CPU rasterizer driver strings
/// (`llvmpipe`, `lavapipe`, `softpipe`, `swrast`, `swiftshader`, `basic render`, `warp`).
pub fn is_software_adapter_info(device_type: wgpu::DeviceType, name: &str, driver: &str) -> bool {
    if device_type == wgpu::DeviceType::Cpu {
        return true;
    }
    let desc = format!("{name} {driver}").to_ascii_lowercase();
    SOFTWARE_ADAPTER_KEYWORDS
        .iter()
        .any(|kw| desc.contains(kw))
}

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("invalid surface dimensions: {0}x{1}")]
    InvalidSize(u32, u32),
    #[error("no hardware GPU adapter available")]
    NoHardwareAdapter,
    #[error("wgpu surface/device error: {0}")]
    Gpu(String),
    #[error("CPU presentation error: {0}")]
    Present(String),
    #[error("PNG encoding error: {0}")]
    Png(String),
}

#[derive(Clone)]
pub struct UploadedTexture {
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA8888 pixels.
    pub rgba_premul: Vec<u8>,
    pub version: u64,
}

#[derive(Default)]
pub struct TextureStore {
    textures: FxHashMap<TextureId, UploadedTexture>,
    next_version: u64,
}

impl TextureStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_rgba_premul(&mut self, id: TextureId, width: u32, height: u32, rgba_premul: Vec<u8>) {
        self.next_version += 1;
        self.textures.insert(
            id,
            UploadedTexture {
                width,
                height,
                rgba_premul,
                version: self.next_version,
            },
        );
    }

    /// Uploads straight RGBA8888 bytes and premultiplies them for uniform GPU/CPU sampling.
    pub fn insert_rgba_straight(&mut self, id: TextureId, width: u32, height: u32, rgba_straight: &[u8]) {
        let mut premul = Vec::with_capacity(rgba_straight.len());
        for px in rgba_straight.as_chunks::<4>().0 {
            let a = px[3] as u16;
            if a == 255 {
                premul.extend_from_slice(px);
            } else if a == 0 {
                premul.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                premul.push(((px[0] as u16 * a + 127) / 255) as u8);
                premul.push(((px[1] as u16 * a + 127) / 255) as u8);
                premul.push(((px[2] as u16 * a + 127) / 255) as u8);
                premul.push(px[3]);
            }
        }
        self.insert_rgba_premul(id, width, height, premul);
    }

    pub fn remove(&mut self, id: TextureId) {
        self.textures.remove(&id);
    }

    pub fn get(&self, id: TextureId) -> Option<&UploadedTexture> {
        self.textures.get(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&TextureId, &UploadedTexture)> {
        self.textures.iter()
    }
}

pub enum ActiveRenderer {
    Wgpu(Box<WgpuRenderer>),
    Cpu(Box<CpuRenderer>),
}

impl ActiveRenderer {
    pub fn new_for_window(
        backend: RenderBackend,
        window: NativeWindow,
        width: u32,
        height: u32,
        scale: f64,
    ) -> Result<Self, RenderError> {
        if backend == RenderBackend::AutoGpuWithCpuFallback && window != NativeWindow::Headless {
            match WgpuRenderer::new(window, width, height, scale) {
                Ok(gpu) => return Ok(Self::Wgpu(Box::new(gpu))),
                Err(err) => {
                    tracing::warn!(error = %err, "No usable hardware GPU adapter; falling back to CpuRenderer");
                }
            }
        }
        Ok(Self::Cpu(Box::new(CpuRenderer::new(
            window, width, height, scale,
        ))))
    }

    pub fn new_headless(width: u32, height: u32, scale: f64) -> Self {
        Self::Cpu(Box::new(CpuRenderer::new(
            NativeWindow::Headless,
            width,
            height,
            scale,
        )))
    }

    pub fn is_gpu(&self) -> bool {
        matches!(self, Self::Wgpu(_))
    }

    pub const fn mode_label(&self) -> &'static str {
        match self {
            Self::Wgpu(_) => "gpu",
            Self::Cpu(_) => "cpu",
        }
    }

    pub fn resize(&mut self, width: u32, height: u32, scale: f64) -> Result<(), RenderError> {
        match self {
            Self::Wgpu(r) => r.resize(width, height, scale),
            Self::Cpu(r) => {
                r.resize(width, height, scale);
                Ok(())
            }
        }
    }

    /// Frees the window-sized buffers kept between frames of an animation.
    pub fn release_scratch(&mut self) {
        if let Self::Cpu(r) = self {
            r.release_scratch();
        }
    }

    /// While on (something animates), the CPU renderer starts each frame from what the last
    /// one drew for the same first commands.
    pub fn set_reuse_frames(&mut self, on: bool) {
        if let Self::Cpu(r) = self {
            r.set_reuse_frames(on);
        }
    }

    /// Frees every cache it can rebuild.
    pub fn trim(&mut self) {
        match self {
            Self::Wgpu(r) => r.trim(),
            Self::Cpu(r) => r.trim(),
        }
    }

    pub fn render(
        &mut self,
        list: &DisplayList,
        atlas: &GlyphAtlas,
        textures: &TextureStore,
    ) -> Result<(), RenderError> {
        match self {
            Self::Wgpu(r) => r.render(list, atlas, textures),
            Self::Cpu(r) => r.render_and_present(list, atlas, textures),
        }
    }
}
