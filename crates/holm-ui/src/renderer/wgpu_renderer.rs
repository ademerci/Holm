//! Primary GPU-accelerated 2D renderer over `wgpu` (Vulkan / GLES / DX12),
//! enforcing hardware-only adapter selection (rejecting `DeviceType::Cpu` and
//! software rasterizers like Lavapipe/llvmpipe) and non-sRGB `Rgba8Unorm`/`Bgra8Unorm`
//! blending matching `CpuRenderer`.

use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use lyon_tessellation::path::Path as LyonPath;
use lyon_tessellation::{
    BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, StrokeOptions,
    StrokeTessellator, StrokeVertex, VertexBuffers,
};
use rustc_hash::FxHashMap;
use wgpu::util::DeviceExt;

use crate::adapters::{NativeWindow, RwhPlatformWindow};
use crate::display_list::{
    Affine2D, BoxShadow, Brush, ClipShape, Color32, DisplayCommand, DisplayList, GradientStop,
    LineCap, LineJoin, PathSegment, PatternKey, Rect, TextureFilter, TextureId, VectorPath,
};
use crate::fonts::GlyphAtlas;
use crate::renderer::cpu_renderer::{
    build_blueprint_tile_sized, build_dot_matrix_tile_sized, svg_arc_to_cubics,
};
use crate::renderer::{RenderError, TextureStore, is_software_adapter_info};

pub const SDF_RECT_WGSL: &str = include_str!("shaders/sdf_rect.wgsl");
pub const QUAD_ATLAS_WGSL: &str = include_str!("shaders/quad_atlas.wgsl");
pub const VECTOR_PATH_WGSL: &str = include_str!("shaders/vector_path.wgsl");
pub const BLUR_WGSL: &str = include_str!("shaders/blur.wgsl");

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ViewportUniform {
    viewport_size: [f32; 2],
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RectInstance {
    bounds: [f32; 4],
    radii: [f32; 4],
    transform_row0: [f32; 4],
    transform_row1: [f32; 4],
    border_shadow: [f32; 4],
    meta_colors: [u32; 4],
    grad_p0_p1: [f32; 4],
    stop_colors: [[f32; 4]; 6],
    stop_offsets_0_3: [f32; 4],
    stop_offsets_4_5: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct QuadInstance {
    dst_rect: [f32; 4],
    uv_rect: [f32; 4],
    radii: [f32; 4],
    tint: [f32; 4],
    transform_row0: [f32; 4],
    transform_row1: [f32; 4],
    pattern_size: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PathVertex {
    pos: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PathUniform {
    transform_row0: [f32; 4],
    transform_row1: [f32; 4],
    bounds: [f32; 4],
    brush_meta: [u32; 4],
    grad_p0_p1: [f32; 4],
    stop_colors: [[f32; 4]; 6],
    stop_offsets_0_3: [f32; 4],
    stop_offsets_4_5: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BlurUniform {
    texel_step: [f32; 2],
    radius: f32,
    opacity: f32,
}

struct GpuTexture {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    version: u64,
}

struct CachedMesh {
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    index_count: u32,
    /// The frame that last drew it (`WgpuRenderer::frame`).
    last_used: u64,
}

pub struct WgpuRenderer {
    _instance: wgpu::Instance,
    surface: Option<wgpu::Surface<'static>>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface_config: Option<wgpu::SurfaceConfiguration>,
    target_format: wgpu::TextureFormat,
    phys_width: u32,
    phys_height: u32,
    depth_stencil_view: wgpu::TextureView,
    scale: f64,
    logical_width: u32,
    logical_height: u32,

    viewport_buf: wgpu::Buffer,
    viewport_bg: wgpu::BindGroup,

    sdf_pipeline: wgpu::RenderPipeline,
    quad_pipeline: wgpu::RenderPipeline,
    quad_bgl: wgpu::BindGroupLayout,
    path_pipeline: wgpu::RenderPipeline,
    path_glow_pipeline: wgpu::RenderPipeline,
    path_stencil_pipeline: wgpu::RenderPipeline,
    path_stencil_pop_pipeline: wgpu::RenderPipeline,
    path_bgl: wgpu::BindGroupLayout,
    blur_pipeline: wgpu::RenderPipeline,
    blur_bgl: wgpu::BindGroupLayout,

    sampler_linear: wgpu::Sampler,
    sampler_nearest: wgpu::Sampler,
    dummy_rgba_view: wgpu::TextureView,
    atlas_tex: Option<GpuTexture>,
    /// `GlyphAtlas::layout_version` of `atlas_tex`.
    atlas_layout: u64,
    gpu_textures: FxHashMap<TextureId, GpuTexture>,
    pattern_textures: FxHashMap<(PatternKey, u32, u32, u32), wgpu::TextureView>,
    /// Fill meshes by path hash; an animated path is a new mesh each frame, so meshes the
    /// last frame did not draw are dropped after it.
    mesh_cache: FxHashMap<(u64, u32), CachedMesh>,
    frame: u64,
    /// Window-sized targets of the glow passes (`glow_targets[i]` for the i-th glow of a frame,
    /// `glow_scratch` for the blur between them), kept from frame to frame.
    glow_targets: Vec<(wgpu::Texture, wgpu::TextureView)>,
    glow_scratch: Option<(wgpu::Texture, wgpu::TextureView)>,
}

impl WgpuRenderer {
    /// Validates all 4 WGSL shaders with `naga` (works even without a GPU device).
    pub fn validate_wgsl_shaders() -> Result<(), RenderError> {
        use wgpu::naga::front::wgsl;
        use wgpu::naga::valid::{Capabilities, ValidationFlags, Validator};

        let shaders = [
            ("sdf_rect.wgsl", SDF_RECT_WGSL),
            ("quad_atlas.wgsl", QUAD_ATLAS_WGSL),
            ("vector_path.wgsl", VECTOR_PATH_WGSL),
            ("blur.wgsl", BLUR_WGSL),
        ];

        for (name, src) in shaders {
            let module = wgsl::parse_str(src)
                .map_err(|e| RenderError::Gpu(format!("{name} parse error: {e}")))?;
            let mut validator = Validator::new(ValidationFlags::all(), Capabilities::empty());
            validator
                .validate(&module)
                .map_err(|e| RenderError::Gpu(format!("{name} validation error: {e}")))?;
        }
        Ok(())
    }

    pub fn new(
        window: NativeWindow,
        width: u32,
        height: u32,
        scale: f64,
    ) -> Result<Self, RenderError> {
        if window == NativeWindow::Headless {
            return Err(RenderError::NoHardwareAdapter);
        }

        let arc_win = Arc::new(RwhPlatformWindow::new(window));
        match arc_win.to_raw_display_handle() {
            Some(raw_window_handle::RawDisplayHandle::Xlib(d)) if d.display.is_none() => {
                return Err(RenderError::Gpu(
                    "Xlib display pointer is not set; falling back to CPU".to_string(),
                ));
            }
            Some(raw_window_handle::RawDisplayHandle::Xcb(d)) if d.connection.is_none() => {
                return Err(RenderError::Gpu(
                    "XCB connection pointer is not set; falling back to CPU".to_string(),
                ));
            }
            None => return Err(RenderError::NoHardwareAdapter),
            _ => {}
        }

        let backends = wgpu::Backends::VULKAN | wgpu::Backends::DX12 | wgpu::Backends::GL;
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });

        let surface = instance
            .create_surface(arc_win)
            .map_err(|e| RenderError::Gpu(e.to_string()))?;

        let adapters = pollster::block_on(instance.enumerate_adapters(backends));
        let adapter = select_hardware_adapter(adapters, &surface)
            .ok_or(RenderError::NoHardwareAdapter)?;

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("holm-ui-device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                .using_resolution(adapter.limits()),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| RenderError::Gpu(e.to_string()))?;

        let caps = surface.get_capabilities(&adapter);
        // Non-sRGB format matching tiny-skia premultiplied sRGB math
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| {
                matches!(
                    f,
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
                )
            })
            .or_else(|| {
                caps.formats
                    .iter()
                    .copied()
                    .find(|f| !f.is_srgb())
            })
            .ok_or_else(|| RenderError::Gpu("no supported surface format".to_string()))?;

        let alpha_mode = if caps
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
        {
            wgpu::CompositeAlphaMode::PreMultiplied
        } else if caps
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::PostMultiplied)
        {
            wgpu::CompositeAlphaMode::PostMultiplied
        } else {
            caps.alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto)
        };

        let scale = if scale.is_finite() {
            scale.clamp(0.5, 16.0)
        } else {
            1.0
        };
        let logical_width = width.max(1);
        let logical_height = height.max(1);
        let phys_w = ((logical_width as f64 * scale).ceil() as u32).max(1);
        let phys_h = ((logical_height as f64 * scale).ceil() as u32).max(1);

        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: phys_w,
            height: phys_h,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&device, &surface_config);

        Self::init_from_device(
            instance,
            Some(surface),
            Some(surface_config),
            device,
            queue,
            format,
            logical_width,
            logical_height,
            scale,
            phys_w,
            phys_h,
        )
    }

    /// Constructs an offscreen hardware `WgpuRenderer` without an OS window surface
    /// (returns `Err(RenderError::NoHardwareAdapter)` when no hardware GPU is available).
    pub fn new_offscreen(width: u32, height: u32, scale: f64) -> Result<Self, RenderError> {
        if width == 0 || height == 0 || !scale.is_finite() || scale <= 0.0 {
            return Err(RenderError::InvalidSize(width, height));
        }

        let backends = wgpu::Backends::VULKAN | wgpu::Backends::DX12 | wgpu::Backends::GL;
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapters = pollster::block_on(instance.enumerate_adapters(backends));
        let adapter = select_hardware_adapter_offscreen(adapters)
            .ok_or(RenderError::NoHardwareAdapter)?;

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("holm-ui-offscreen-device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                .using_resolution(adapter.limits()),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| RenderError::Gpu(e.to_string()))?;

        let scale = scale.clamp(0.5, 16.0);
        let phys_w = ((width as f64 * scale).ceil() as u32).max(1);
        let phys_h = ((height as f64 * scale).ceil() as u32).max(1);

        Self::init_from_device(
            instance,
            None,
            None,
            device,
            queue,
            wgpu::TextureFormat::Rgba8Unorm,
            width,
            height,
            scale,
            phys_w,
            phys_h,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn init_from_device(
        instance: wgpu::Instance,
        surface: Option<wgpu::Surface<'static>>,
        surface_config: Option<wgpu::SurfaceConfiguration>,
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        logical_width: u32,
        logical_height: u32,
        scale: f64,
        phys_w: u32,
        phys_h: u32,
    ) -> Result<Self, RenderError> {
        let depth_stencil_view = create_depth_stencil_view(&device, phys_w, phys_h);

        let viewport_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("viewport-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let viewport_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("viewport-ubo"),
            contents: bytemuck::bytes_of(&ViewportUniform {
                viewport_size: [logical_width as f32, logical_height as f32],
                _pad: [0.0; 2],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let viewport_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("viewport-bg"),
            layout: &viewport_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: viewport_buf.as_entire_binding(),
            }],
        });

        let premul_blend = wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING;
        let stencil_test = wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth24PlusStencil8,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState {
                front: wgpu::StencilFaceState {
                    compare: wgpu::CompareFunction::Equal,
                    fail_op: wgpu::StencilOperation::Keep,
                    depth_fail_op: wgpu::StencilOperation::Keep,
                    pass_op: wgpu::StencilOperation::Keep,
                },
                back: wgpu::StencilFaceState {
                    compare: wgpu::CompareFunction::Equal,
                    fail_op: wgpu::StencilOperation::Keep,
                    depth_fail_op: wgpu::StencilOperation::Keep,
                    pass_op: wgpu::StencilOperation::Keep,
                },
                read_mask: 0xFF,
                write_mask: 0x00,
            },
            bias: wgpu::DepthBiasState::default(),
        };

        // Pipeline A: sdf_rect
        let sdf_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sdf_rect"),
            source: wgpu::ShaderSource::Wgsl(SDF_RECT_WGSL.into()),
        });
        let sdf_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sdf-layout"),
            bind_group_layouts: &[Some(&viewport_bgl)],
            immediate_size: 0,
        });
        let sdf_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sdf_rect_pipeline"),
            layout: Some(&sdf_layout),
            vertex: wgpu::VertexState {
                module: &sdf_mod,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<RectInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4,
                        1 => Float32x4,
                        2 => Float32x4,
                        3 => Float32x4,
                        4 => Float32x4,
                        5 => Uint32x4,
                        6 => Float32x4,
                        7 => Float32x4,
                        8 => Float32x4,
                        9 => Float32x4,
                        10 => Float32x4,
                        11 => Float32x4,
                        12 => Float32x4,
                        13 => Float32x4,
                        14 => Float32x4,
                    ],
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: Some(stencil_test.clone()),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &sdf_mod,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(premul_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        // Pipeline B: quad_atlas
        let quad_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quad-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let quad_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quad_atlas"),
            source: wgpu::ShaderSource::Wgsl(QUAD_ATLAS_WGSL.into()),
        });
        let quad_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quad-layout"),
            bind_group_layouts: &[Some(&viewport_bgl), Some(&quad_bgl)],
            immediate_size: 0,
        });
        let quad_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quad_atlas_pipeline"),
            layout: Some(&quad_layout),
            vertex: wgpu::VertexState {
                module: &quad_mod,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<QuadInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4,
                        1 => Float32x4,
                        2 => Float32x4,
                        3 => Float32x4,
                        4 => Float32x4,
                        5 => Float32x4,
                        6 => Float32x4,
                    ],
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: Some(stencil_test.clone()),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &quad_mod,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(premul_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        // Pipeline C: vector_path (normal + stencil-write variant)
        let path_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("path-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let path_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vector_path"),
            source: wgpu::ShaderSource::Wgsl(VECTOR_PATH_WGSL.into()),
        });
        let path_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("path-layout"),
            bind_group_layouts: &[Some(&viewport_bgl), Some(&path_bgl)],
            immediate_size: 0,
        });
        let path_vbuf = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<PathVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2],
        })];
        let path_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vector_path_pipeline"),
            layout: Some(&path_layout),
            vertex: wgpu::VertexState {
                module: &path_mod,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &path_vbuf,
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(stencil_test),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &path_mod,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(premul_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let path_glow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vector_path_glow_pipeline"),
            layout: Some(&path_layout),
            vertex: wgpu::VertexState {
                module: &path_mod,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &path_vbuf,
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &path_mod,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(premul_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let path_stencil_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("vector_path_stencil_pipeline"),
                layout: Some(&path_layout),
                vertex: wgpu::VertexState {
                    module: &path_mod,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &path_vbuf,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24PlusStencil8,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState {
                        front: wgpu::StencilFaceState {
                            compare: wgpu::CompareFunction::Equal,
                            fail_op: wgpu::StencilOperation::Keep,
                            depth_fail_op: wgpu::StencilOperation::Keep,
                            pass_op: wgpu::StencilOperation::IncrementClamp,
                        },
                        back: wgpu::StencilFaceState {
                            compare: wgpu::CompareFunction::Equal,
                            fail_op: wgpu::StencilOperation::Keep,
                            depth_fail_op: wgpu::StencilOperation::Keep,
                            pass_op: wgpu::StencilOperation::IncrementClamp,
                        },
                        read_mask: 0xFF,
                        write_mask: 0xFF,
                    },
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &path_mod,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(premul_blend),
                        write_mask: wgpu::ColorWrites::empty(),
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        let path_stencil_pop_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("vector_path_stencil_pop_pipeline"),
                layout: Some(&path_layout),
                vertex: wgpu::VertexState {
                    module: &path_mod,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &path_vbuf,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24PlusStencil8,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState {
                        front: wgpu::StencilFaceState {
                            compare: wgpu::CompareFunction::Equal,
                            fail_op: wgpu::StencilOperation::Keep,
                            depth_fail_op: wgpu::StencilOperation::Keep,
                            pass_op: wgpu::StencilOperation::DecrementClamp,
                        },
                        back: wgpu::StencilFaceState {
                            compare: wgpu::CompareFunction::Equal,
                            fail_op: wgpu::StencilOperation::Keep,
                            depth_fail_op: wgpu::StencilOperation::Keep,
                            pass_op: wgpu::StencilOperation::DecrementClamp,
                        },
                        read_mask: 0xFF,
                        write_mask: 0xFF,
                    },
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &path_mod,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(premul_blend),
                        write_mask: wgpu::ColorWrites::empty(),
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });

        // Pipeline D: blur
        let blur_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blur-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let blur_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("blur"),
            source: wgpu::ShaderSource::Wgsl(BLUR_WGSL.into()),
        });
        let blur_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("blur-layout"),
            bind_group_layouts: &[Some(&blur_bgl)],
            immediate_size: 0,
        });
        let blur_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("blur_pipeline"),
            layout: Some(&blur_layout),
            vertex: wgpu::VertexState {
                module: &blur_mod,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &blur_mod,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(premul_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let sampler_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let sampler_nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let dummy_tex = device.create_texture_with_data(
            &queue,
            &wgpu::TextureDescriptor {
                label: Some("dummy-1x1"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255, 255, 255, 255],
        );
        let dummy_rgba_view = dummy_tex.create_view(&wgpu::TextureViewDescriptor::default());

        Ok(Self {
            _instance: instance,
            surface,
            device,
            queue,
            surface_config,
            target_format: format,
            phys_width: phys_w,
            phys_height: phys_h,
            depth_stencil_view,
            scale,
            logical_width,
            logical_height,
            viewport_buf,
            viewport_bg,
            sdf_pipeline,
            quad_pipeline,
            quad_bgl,
            path_pipeline,
            path_glow_pipeline,
            path_stencil_pipeline,
            path_stencil_pop_pipeline,
            path_bgl,
            blur_pipeline,
            blur_bgl,
            sampler_linear,
            sampler_nearest,
            dummy_rgba_view,
            atlas_tex: None,
            atlas_layout: 0,
            gpu_textures: FxHashMap::default(),
            pattern_textures: FxHashMap::default(),
            mesh_cache: FxHashMap::default(),
            frame: 0,
            glow_targets: Vec::new(),
            glow_scratch: None,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32, scale: f64) -> Result<(), RenderError> {
        self.logical_width = width.max(1);
        self.logical_height = height.max(1);
        self.scale = if scale.is_finite() {
            scale.clamp(0.5, 16.0)
        } else {
            1.0
        };
        let phys_w = ((self.logical_width as f64 * self.scale).ceil() as u32).max(1);
        let phys_h = ((self.logical_height as f64 * self.scale).ceil() as u32).max(1);
        if self.phys_width != phys_w || self.phys_height != phys_h {
            self.phys_width = phys_w;
            self.phys_height = phys_h;
            if let (Some(surface), Some(cfg)) = (&self.surface, &mut self.surface_config) {
                cfg.width = phys_w;
                cfg.height = phys_h;
                surface.configure(&self.device, cfg);
            }
            self.depth_stencil_view = create_depth_stencil_view(&self.device, phys_w, phys_h);
        }
        self.queue.write_buffer(
            &self.viewport_buf,
            0,
            bytemuck::bytes_of(&ViewportUniform {
                viewport_size: [self.logical_width as f32, self.logical_height as f32],
                _pad: [0.0; 2],
            }),
        );
        Ok(())
    }

    pub fn render(
        &mut self,
        list: &DisplayList,
        atlas: &GlyphAtlas,
        textures: &TextureStore,
    ) -> Result<(), RenderError> {
        self.sync_atlas(atlas);
        self.sync_textures(textures);

        let frame = {
            let surface = self.surface.as_ref().ok_or_else(|| {
                RenderError::Gpu("offscreen renderer has no surface".to_string())
            })?;
            match surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(tex)
                | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
                other => {
                    return Err(RenderError::Gpu(format!(
                        "surface frame unavailable: {other:?}"
                    )));
                }
            }
        };
        let target_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("holm-ui-encoder"),
            });

        self.render_to_target(&mut encoder, &target_view, list, atlas);

        self.queue.submit(std::iter::once(encoder.finish()));
        self.queue.present(frame);
        Ok(())
    }

    /// Renders `list` into a newly allocated offscreen `wgpu::Texture`.
    pub fn render_display_list_to_texture(
        &mut self,
        list: &DisplayList,
        atlas: &GlyphAtlas,
        textures: &TextureStore,
    ) -> Result<wgpu::Texture, RenderError> {
        self.sync_atlas(atlas);
        self.sync_textures(textures);

        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("holm-ui-offscreen-target"),
            size: wgpu::Extent3d {
                width: self.phys_width.max(1),
                height: self.phys_height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let target_view = tex.create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("holm-ui-offscreen-encoder"),
            });

        self.render_to_target(&mut encoder, &target_view, list, atlas);

        self.queue.submit(std::iter::once(encoder.finish()));
        Ok(tex)
    }

    /// Renders `list` offscreen via `WgpuRenderer` and reads back premultiplied RGBA8888 pixels
    /// matching `CpuRenderer::pixmap().data()`.
    pub fn render_offscreen_to_rgba(
        &mut self,
        list: &DisplayList,
        atlas: &GlyphAtlas,
        textures: &TextureStore,
    ) -> Result<(u32, u32, Vec<u8>), RenderError> {
        let tex = self.render_display_list_to_texture(list, atlas, textures)?;
        let w = self.phys_width.max(1);
        let h = self.phys_height.max(1);
        let unpadded_bpr = w * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let staging_size = (padded_bpr as u64) * (h as u64);

        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("holm-ui-offscreen-readback"),
            size: staging_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("holm-ui-readback-encoder"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(std::iter::once(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|e| RenderError::Gpu(format!("readback channel closed: {e}")))?
            .map_err(|e| RenderError::Gpu(format!("readback map failed: {e}")))?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|e| RenderError::Gpu(format!("get_mapped_range failed: {e}")))?;
        let mut out = Vec::with_capacity((unpadded_bpr as usize) * (h as usize));
        for row in 0..h as usize {
            let start = row * padded_bpr as usize;
            let row_bytes = &mapped[start..start + unpadded_bpr as usize];
            if self.target_format == wgpu::TextureFormat::Bgra8Unorm {
                for px in row_bytes.as_chunks::<4>().0 {
                    out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
                }
            } else {
                out.extend_from_slice(row_bytes);
            }
        }
        drop(mapped);
        staging.unmap();
        Ok((w, h, out))
    }

    fn render_to_target(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        list: &DisplayList,
        atlas: &GlyphAtlas,
    ) {
        enum ClipStackEntry {
            Scissor,
            None,
            Stencil {
                vbuf: wgpu::Buffer,
                ibuf: wgpu::Buffer,
                count: u32,
                _ubo: wgpu::Buffer,
                bg: wgpu::BindGroup,
            },
        }

        let mut glow_views: FxHashMap<usize, (wgpu::TextureView, bool)> = FxHashMap::default();
        let mut pre_buffers: Vec<wgpu::Buffer> = Vec::new();
        let mut pre_bgs: Vec<wgpu::BindGroup> = Vec::new();
        self.frame += 1;

        {
            let mut pre_layers: Vec<(Affine2D, f32)> = vec![(Affine2D::IDENTITY, 1.0)];
            let tex_w = self.phys_width.max(1);
            let tex_h = self.phys_height.max(1);
            let glow_size = |t: &wgpu::Texture| t.width() == tex_w && t.height() == tex_h;
            if !self.glow_scratch.as_ref().is_none_or(|(t, _)| glow_size(t))
                || !self.glow_targets.first().is_none_or(|(t, _)| glow_size(t))
            {
                self.glow_scratch = None;
                self.glow_targets.clear();
            }
            let new_glow_target = |device: &wgpu::Device, format, label| {
                let tex = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: tex_w,
                        height: tex_h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                });
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                (tex, view)
            };
            let mut glow_count = 0usize;
            for (cmd_idx, cmd) in list.commands.iter().enumerate() {
                let (cur_ts, cur_op) = *pre_layers.last().unwrap();
                match cmd {
                    DisplayCommand::PushLayer { opacity, transform } => {
                        pre_layers.push((cur_ts * *transform, cur_op * opacity.clamp(0.0, 1.0)));
                    }
                    DisplayCommand::PopLayer => {
                        if pre_layers.len() > 1 {
                            pre_layers.pop();
                        }
                    }
                    DisplayCommand::StrokePath {
                        path,
                        brush,
                        width,
                        cap,
                        join,
                        glow: Some((glow_color, blur_radius)),
                    } if width.is_finite()
                        && *width > 0.0
                        && blur_radius.is_finite()
                        && *blur_radius > 0.0
                        && glow_color.a() > 0 =>
                    {
                        let Some((vbuf, ibuf, count)) = tessellate_stroke_buffers(
                            &self.device,
                            path,
                            *width + 1.5,
                            *cap,
                            *join,
                        ) else {
                            continue;
                        };
                        let format = self.target_format;
                        let view_b = &self
                            .glow_scratch
                            .get_or_insert_with(|| {
                                new_glow_target(&self.device, format, "path-glow-scratch")
                            })
                            .1
                            .clone();
                        if self.glow_targets.len() <= glow_count {
                            let target = new_glow_target(&self.device, format, "path-glow-a");
                            self.glow_targets.push(target);
                        }
                        let view_a = self.glow_targets[glow_count].1.clone();
                        glow_count += 1;

                        // Pass 1: rasterize stroke+1.5 in glow_color into view_a
                        let ubo = create_path_ubo(
                            &self.device,
                            &Brush::Solid(*glow_color),
                            path.bounds(),
                            cur_ts,
                            1.0,
                        );
                        let path_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: None,
                            layout: &self.path_bgl,
                            entries: &[wgpu::BindGroupEntry {
                                binding: 0,
                                resource: ubo.as_entire_binding(),
                            }],
                        });
                        {
                            let mut gpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: Some("path-glow-stroke-pass"),
                                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                    view: &view_a,
                                    depth_slice: None,
                                    resolve_target: None,
                                    ops: wgpu::Operations {
                                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                        store: wgpu::StoreOp::Store,
                                    },
                                })],
                                depth_stencil_attachment: None,
                                timestamp_writes: None,
                                occlusion_query_set: None,
                                multiview_mask: None,
                            });
                            gpass.set_pipeline(&self.path_glow_pipeline);
                            gpass.set_bind_group(0, &self.viewport_bg, &[]);
                            gpass.set_bind_group(1, &path_bg, &[]);
                            gpass.set_vertex_buffer(0, vbuf.slice(..));
                            gpass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
                            gpass.draw_indexed(0..count, 0, 0..1);
                        }

                        // Pass 2: horizontal blur view_a -> view_b
                        let h_ubo = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: None,
                            contents: bytemuck::bytes_of(&BlurUniform {
                                texel_step: [1.0 / tex_w as f32, 0.0],
                                radius: *blur_radius,
                                opacity: 1.0,
                            }),
                            usage: wgpu::BufferUsages::UNIFORM,
                        });
                        let h_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: None,
                            layout: &self.blur_bgl,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: h_ubo.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::TextureView(&view_a),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: wgpu::BindingResource::Sampler(&self.sampler_linear),
                                },
                            ],
                        });
                        {
                            let mut hpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: Some("path-glow-blur-h"),
                                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                    view: view_b,
                                    depth_slice: None,
                                    resolve_target: None,
                                    ops: wgpu::Operations {
                                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                        store: wgpu::StoreOp::Store,
                                    },
                                })],
                                depth_stencil_attachment: None,
                                timestamp_writes: None,
                                occlusion_query_set: None,
                                multiview_mask: None,
                            });
                            hpass.set_pipeline(&self.blur_pipeline);
                            hpass.set_bind_group(0, &h_bg, &[]);
                            hpass.draw(0..3, 0..1);
                        }

                        // Pass 3: vertical blur view_b -> view_a
                        let v_ubo = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: None,
                            contents: bytemuck::bytes_of(&BlurUniform {
                                texel_step: [0.0, 1.0 / tex_h as f32],
                                radius: *blur_radius,
                                opacity: 1.0,
                            }),
                            usage: wgpu::BufferUsages::UNIFORM,
                        });
                        let v_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: None,
                            layout: &self.blur_bgl,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: v_ubo.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::TextureView(view_b),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: wgpu::BindingResource::Sampler(&self.sampler_linear),
                                },
                            ],
                        });
                        {
                            let mut vpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: Some("path-glow-blur-v"),
                                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                    view: &view_a,
                                    depth_slice: None,
                                    resolve_target: None,
                                    ops: wgpu::Operations {
                                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                        store: wgpu::StoreOp::Store,
                                    },
                                })],
                                depth_stencil_attachment: None,
                                timestamp_writes: None,
                                occlusion_query_set: None,
                                multiview_mask: None,
                            });
                            vpass.set_pipeline(&self.blur_pipeline);
                            vpass.set_bind_group(0, &v_bg, &[]);
                            vpass.draw(0..3, 0..1);
                        }

                        // Pass 4: when PushLayer opacity < 1.0, composite crisp stroke at 1.0 over glow
                        // inside view_a so main pass blends (stroke OVER glow) * cur_op identically to CpuRenderer.
                        let mut includes_stroke = false;
                        if cur_op < 1.0
                            && let Some((svbuf, sibuf, scount)) =
                                tessellate_stroke_buffers(&self.device, path, *width, *cap, *join)
                        {
                            let subo =
                                create_path_ubo(&self.device, brush, path.bounds(), cur_ts, 1.0);
                            let sbg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                                label: None,
                                layout: &self.path_bgl,
                                entries: &[wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: subo.as_entire_binding(),
                                }],
                            });
                            {
                                let mut spass =
                                    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                        label: Some("path-glow-crisp-stroke"),
                                        color_attachments: &[Some(
                                            wgpu::RenderPassColorAttachment {
                                                view: &view_a,
                                                depth_slice: None,
                                                resolve_target: None,
                                                ops: wgpu::Operations {
                                                    load: wgpu::LoadOp::Load,
                                                    store: wgpu::StoreOp::Store,
                                                },
                                            },
                                        )],
                                        depth_stencil_attachment: None,
                                        timestamp_writes: None,
                                        occlusion_query_set: None,
                                        multiview_mask: None,
                                    });
                                spass.set_pipeline(&self.path_glow_pipeline);
                                spass.set_bind_group(0, &self.viewport_bg, &[]);
                                spass.set_bind_group(1, &sbg, &[]);
                                spass.set_vertex_buffer(0, svbuf.slice(..));
                                spass.set_index_buffer(sibuf.slice(..), wgpu::IndexFormat::Uint32);
                                spass.draw_indexed(0..scount, 0, 0..1);
                            }
                            pre_buffers.extend([svbuf, sibuf, subo]);
                            pre_bgs.push(sbg);
                            includes_stroke = true;
                        }

                        glow_views.insert(cmd_idx, (view_a, includes_stroke));
                        pre_buffers.extend([vbuf, ibuf, ubo, h_ubo, v_ubo]);
                        pre_bgs.extend([path_bg, h_bg, v_bg]);
                    }
                    _ => {}
                }
            }
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("holm-ui-main-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth_stencil_view,
                depth_ops: None,
                stencil_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0),
                    store: wgpu::StoreOp::Discard,
                }),
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        let mut layer_stack: Vec<(Affine2D, f32)> = vec![(Affine2D::IDENTITY, 1.0)];
        let mut stencil_depth: u32 = 0;
        let mut stencil_stack: Vec<ClipStackEntry> = Vec::new();
        let mut scissor_stack: Vec<[u32; 4]> = vec![[0, 0, self.phys_width, self.phys_height]];
        pass.set_stencil_reference(0);

        let mut temp_buffers: Vec<wgpu::Buffer> = Vec::new();
        let mut temp_bgs: Vec<wgpu::BindGroup> = Vec::new();

        for (cmd_idx, cmd) in list.commands.iter().enumerate() {
            let (cur_ts, cur_op) = *layer_stack.last().unwrap();
            match cmd {
                DisplayCommand::PushLayer { opacity, transform } => {
                    layer_stack.push((cur_ts * *transform, cur_op * opacity.clamp(0.0, 1.0)));
                }
                DisplayCommand::PopLayer => {
                    if layer_stack.len() > 1 {
                        layer_stack.pop();
                    }
                }
                DisplayCommand::PushClip(shape) => {
                    if let ClipShape::Rect(r) = shape
                        && cur_ts == Affine2D::IDENTITY
                    {
                        let prev = *scissor_stack.last().unwrap();
                        if !r.x.is_finite()
                            || !r.y.is_finite()
                            || !r.width.is_finite()
                            || !r.height.is_finite()
                            || r.width <= 0.0
                            || r.height <= 0.0
                        {
                            let next = [prev[0], prev[1], 0, 0];
                            scissor_stack.push(next);
                            pass.set_scissor_rect(next[0], next[1], next[2], next[3]);
                            stencil_stack.push(ClipStackEntry::Scissor);
                            continue;
                        }
                        let scale_f = self.scale as f32;
                        let max_w = self.phys_width as f32;
                        let max_h = self.phys_height as f32;
                        let sx0 = (r.x * scale_f).floor().clamp(0.0, max_w) as u32;
                        let sy0 = (r.y * scale_f).floor().clamp(0.0, max_h) as u32;
                        let sx1 = (r.right() * scale_f).ceil().clamp(0.0, max_w) as u32;
                        let sy1 = (r.bottom() * scale_f).ceil().clamp(0.0, max_h) as u32;
                        let x0 = prev[0].max(sx0).min(self.phys_width);
                        let y0 = prev[1].max(sy0).min(self.phys_height);
                        let x1 = prev[0].saturating_add(prev[2]).min(sx1).max(x0);
                        let y1 = prev[1].saturating_add(prev[3]).min(sy1).max(y0);
                        let next = [x0, y0, x1 - x0, y1 - y0];
                        scissor_stack.push(next);
                        pass.set_scissor_rect(next[0], next[1], next[2], next[3]);
                        stencil_stack.push(ClipStackEntry::Scissor);
                        continue;
                    }
                    let path = match shape {
                        ClipShape::Rect(r) => {
                            let mut builder = crate::display_list::VectorPathBuilder::new();
                            builder
                                .move_to([r.x, r.y])
                                .line_to([r.right(), r.y])
                                .line_to([r.right(), r.bottom()])
                                .line_to([r.x, r.bottom()])
                                .close();
                            builder.build()
                        }
                        ClipShape::RoundedRect { rect, radii } => {
                            rounded_rect_to_vector_path(*rect, *radii)
                        }
                        ClipShape::NotchOutline { x, y, w, h, r, ear } => {
                            ClipShape::notch_outline_path(*x, *y, *w, *h, *r, *ear)
                        }
                        ClipShape::Path(vp) => vp.clone(),
                    };
                    if let Some((vbuf, ibuf, count)) =
                        tessellate_fill_buffers(&self.device, &path, false)
                    {
                        let ubo = create_path_ubo(
                            &self.device,
                            &Brush::Solid(Color32::WHITE),
                            path.bounds(),
                            cur_ts,
                            1.0,
                        );
                        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: None,
                            layout: &self.path_bgl,
                            entries: &[wgpu::BindGroupEntry {
                                binding: 0,
                                resource: ubo.as_entire_binding(),
                            }],
                        });
                        pass.set_pipeline(&self.path_stencil_pipeline);
                        pass.set_stencil_reference(stencil_depth);
                        pass.set_bind_group(0, &self.viewport_bg, &[]);
                        pass.set_bind_group(1, &bg, &[]);
                        pass.set_vertex_buffer(0, vbuf.slice(..));
                        pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..count, 0, 0..1);
                        stencil_depth = stencil_depth.saturating_add(1);
                        pass.set_stencil_reference(stencil_depth);
                        stencil_stack.push(ClipStackEntry::Stencil {
                            vbuf,
                            ibuf,
                            count,
                            _ubo: ubo,
                            bg,
                        });
                    } else {
                        stencil_stack.push(ClipStackEntry::None);
                    }
                }
                DisplayCommand::PopClip => {
                    if let Some(entry) = stencil_stack.pop() {
                        match entry {
                            ClipStackEntry::Stencil {
                                vbuf,
                                ibuf,
                                count,
                                _ubo,
                                bg,
                            } => {
                                pass.set_pipeline(&self.path_stencil_pop_pipeline);
                                pass.set_stencil_reference(stencil_depth);
                                pass.set_bind_group(0, &self.viewport_bg, &[]);
                                pass.set_bind_group(1, &bg, &[]);
                                pass.set_vertex_buffer(0, vbuf.slice(..));
                                pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
                                pass.draw_indexed(0..count, 0, 0..1);
                                stencil_depth = stencil_depth.saturating_sub(1);
                                pass.set_stencil_reference(stencil_depth);
                                temp_buffers.push(vbuf);
                                temp_buffers.push(ibuf);
                                temp_buffers.push(_ubo);
                                temp_bgs.push(bg);
                            }
                            ClipStackEntry::Scissor => {
                                if scissor_stack.len() > 1 {
                                    scissor_stack.pop();
                                    let s = *scissor_stack.last().unwrap();
                                    pass.set_scissor_rect(s[0], s[1], s[2], s[3]);
                                }
                            }
                            ClipStackEntry::None => {}
                        }
                    }
                }
                DisplayCommand::FillRoundedRect {
                    rect,
                    radii,
                    brush,
                    shadow,
                } => {
                    if !rect.x.is_finite()
                        || !rect.y.is_finite()
                        || !rect.width.is_finite()
                        || !rect.height.is_finite()
                        || rect.width <= 0.0
                        || rect.height <= 0.0
                    {
                        continue;
                    }
                    if let Brush::PatternTile {
                        key,
                        width,
                        height,
                        color,
                    } = brush
                    {
                        if !width.is_finite()
                            || !height.is_finite()
                            || *width <= 0.0
                            || *height <= 0.0
                        {
                            continue;
                        }
                        let min_dim = match key {
                            PatternKey::BlueprintGrid => 4,
                            PatternKey::DotMatrixDots => 2,
                        };
                        let view = self.get_or_create_pattern_view(
                            *key,
                            (*width as u32).max(min_dim),
                            (*height as u32).max(min_dim),
                            *color,
                        );
                        let qi = QuadInstance {
                            dst_rect: [rect.x, rect.y, rect.width, rect.height],
                            uv_rect: [0.0, 0.0, 1.0, 1.0],
                            radii: *radii,
                            tint: [1.0; 4],
                            transform_row0: [cur_ts.m[0], cur_ts.m[2], cur_ts.m[4], 2.0],
                            transform_row1: [cur_ts.m[1], cur_ts.m[3], cur_ts.m[5], cur_op],
                            pattern_size: [*width, *height, 0.0, 0.0],
                        };
                        let ibuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: None,
                            contents: bytemuck::bytes_of(&qi),
                            usage: wgpu::BufferUsages::VERTEX,
                        });
                        let atlas_view = self
                            .atlas_tex
                            .as_ref()
                            .map(|t| &t.view)
                            .unwrap_or(&self.dummy_rgba_view);
                        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: None,
                            layout: &self.quad_bgl,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: wgpu::BindingResource::TextureView(&view),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::Sampler(&self.sampler_nearest),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: wgpu::BindingResource::TextureView(atlas_view),
                                },
                            ],
                        });
                        pass.set_pipeline(&self.quad_pipeline);
                        pass.set_bind_group(0, &self.viewport_bg, &[]);
                        pass.set_bind_group(1, &bg, &[]);
                        pass.set_vertex_buffer(0, ibuf.slice(..));
                        pass.draw(0..4, 0..1);
                        temp_buffers.push(ibuf);
                        temp_bgs.push(bg);
                    } else {
                        let inst = build_rect_instance(
                            *rect,
                            *radii,
                            brush,
                            *shadow,
                            0.0,
                            Color32::TRANSPARENT,
                            false,
                            false,
                            cur_ts,
                            cur_op,
                        );
                        let ibuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: None,
                            contents: bytemuck::bytes_of(&inst),
                            usage: wgpu::BufferUsages::VERTEX,
                        });
                        pass.set_pipeline(&self.sdf_pipeline);
                        pass.set_bind_group(0, &self.viewport_bg, &[]);
                        pass.set_vertex_buffer(0, ibuf.slice(..));
                        pass.draw(0..4, 0..1);
                        temp_buffers.push(ibuf);
                    }
                }
                DisplayCommand::StrokeRoundedRect {
                    rect,
                    radii,
                    brush,
                    width,
                } => {
                    if !width.is_finite()
                        || *width <= 0.0
                        || !rect.x.is_finite()
                        || !rect.y.is_finite()
                        || !rect.width.is_finite()
                        || !rect.height.is_finite()
                        || rect.width <= 0.0
                        || rect.height <= 0.0
                    {
                        continue;
                    }
                    let inst = build_rect_instance(
                        *rect,
                        *radii,
                        brush,
                        None,
                        *width,
                        Color32::TRANSPARENT,
                        true,
                        false,
                        cur_ts,
                        cur_op,
                    );
                    let ibuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: None,
                        contents: bytemuck::bytes_of(&inst),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                    pass.set_pipeline(&self.sdf_pipeline);
                    pass.set_bind_group(0, &self.viewport_bg, &[]);
                    pass.set_vertex_buffer(0, ibuf.slice(..));
                    pass.draw(0..4, 0..1);
                    temp_buffers.push(ibuf);
                }
                DisplayCommand::FillEllipse {
                    center,
                    rx,
                    ry,
                    brush,
                } => {
                    if !center[0].is_finite()
                        || !center[1].is_finite()
                        || !rx.is_finite()
                        || !ry.is_finite()
                        || *rx <= 0.0
                        || *ry <= 0.0
                    {
                        continue;
                    }
                    let rect = Rect::new(center[0] - rx, center[1] - ry, rx * 2.0, ry * 2.0);
                    let inst = build_rect_instance(
                        rect,
                        [0.0; 4],
                        brush,
                        None,
                        0.0,
                        Color32::TRANSPARENT,
                        false,
                        true,
                        cur_ts,
                        cur_op,
                    );
                    let ibuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: None,
                        contents: bytemuck::bytes_of(&inst),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                    pass.set_pipeline(&self.sdf_pipeline);
                    pass.set_bind_group(0, &self.viewport_bg, &[]);
                    pass.set_vertex_buffer(0, ibuf.slice(..));
                    pass.draw(0..4, 0..1);
                    temp_buffers.push(ibuf);
                }
                DisplayCommand::StrokeEllipse {
                    center,
                    rx,
                    ry,
                    brush,
                    width,
                } => {
                    if !width.is_finite()
                        || *width <= 0.0
                        || !center[0].is_finite()
                        || !center[1].is_finite()
                        || !rx.is_finite()
                        || !ry.is_finite()
                        || *rx <= 0.0
                        || *ry <= 0.0
                    {
                        continue;
                    }
                    let rect = Rect::new(center[0] - rx, center[1] - ry, rx * 2.0, ry * 2.0);
                    let inst = build_rect_instance(
                        rect,
                        [0.0; 4],
                        brush,
                        None,
                        *width,
                        Color32::TRANSPARENT,
                        true,
                        true,
                        cur_ts,
                        cur_op,
                    );
                    let ibuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: None,
                        contents: bytemuck::bytes_of(&inst),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                    pass.set_pipeline(&self.sdf_pipeline);
                    pass.set_bind_group(0, &self.viewport_bg, &[]);
                    pass.set_vertex_buffer(0, ibuf.slice(..));
                    pass.draw(0..4, 0..1);
                    temp_buffers.push(ibuf);
                }
                DisplayCommand::DrawLine {
                    p0,
                    p1,
                    brush,
                    width,
                    cap,
                } => {
                    if !width.is_finite() || *width <= 0.0 {
                        continue;
                    }
                    let mut b = crate::display_list::VectorPathBuilder::new();
                    b.move_to(*p0).line_to(*p1);
                    let path = b.build();
                    if let Some((vbuf, ibuf, count)) = tessellate_stroke_buffers(
                        &self.device,
                        &path,
                        *width,
                        *cap,
                        LineJoin::Miter,
                    ) {
                        let ubo =
                            create_path_ubo(&self.device, brush, path.bounds(), cur_ts, cur_op);
                        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: None,
                            layout: &self.path_bgl,
                            entries: &[wgpu::BindGroupEntry {
                                binding: 0,
                                resource: ubo.as_entire_binding(),
                            }],
                        });
                        pass.set_pipeline(&self.path_pipeline);
                        pass.set_bind_group(0, &self.viewport_bg, &[]);
                        pass.set_bind_group(1, &bg, &[]);
                        pass.set_vertex_buffer(0, vbuf.slice(..));
                        pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..count, 0, 0..1);
                        temp_buffers.push(vbuf);
                        temp_buffers.push(ibuf);
                        temp_buffers.push(ubo);
                        temp_bgs.push(bg);
                    }
                }
                DisplayCommand::FillPath {
                    path,
                    brush,
                    even_odd,
                } => {
                    let key = (path.id, if *even_odd { 1 } else { 0 });
                    if !self.mesh_cache.contains_key(&key)
                        && let Some((vbuf, ibuf, index_count)) =
                            tessellate_fill_buffers(&self.device, path, *even_odd)
                    {
                        self.mesh_cache.insert(
                            key,
                            CachedMesh {
                                vbuf,
                                ibuf,
                                index_count,
                                last_used: self.frame,
                            },
                        );
                    }
                    if let Some(mesh) = self.mesh_cache.get_mut(&key) {
                        mesh.last_used = self.frame;
                        let mesh = &*mesh;
                        let ubo =
                            create_path_ubo(&self.device, brush, path.bounds(), cur_ts, cur_op);
                        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: None,
                            layout: &self.path_bgl,
                            entries: &[wgpu::BindGroupEntry {
                                binding: 0,
                                resource: ubo.as_entire_binding(),
                            }],
                        });
                        pass.set_pipeline(&self.path_pipeline);
                        pass.set_bind_group(0, &self.viewport_bg, &[]);
                        pass.set_bind_group(1, &bg, &[]);
                        pass.set_vertex_buffer(0, mesh.vbuf.slice(..));
                        pass.set_index_buffer(mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..mesh.index_count, 0, 0..1);
                        temp_buffers.push(ubo);
                        temp_bgs.push(bg);
                    }
                }
                DisplayCommand::StrokePath {
                    path,
                    brush,
                    width,
                    cap,
                    join,
                    glow: _,
                } => {
                    if !width.is_finite() || *width <= 0.0 {
                        continue;
                    }
                    let mut draw_crisp = true;
                    if let Some((glow_view, includes_stroke)) = glow_views.get(&cmd_idx) {
                        draw_crisp = !*includes_stroke;
                        let atlas_view = self
                            .atlas_tex
                            .as_ref()
                            .map(|t| &t.view)
                            .unwrap_or(&self.dummy_rgba_view);
                        let qi = QuadInstance {
                            dst_rect: [
                                0.0,
                                0.0,
                                self.logical_width as f32,
                                self.logical_height as f32,
                            ],
                            uv_rect: [0.0, 0.0, 1.0, 1.0],
                            radii: [0.0; 4],
                            tint: [1.0; 4],
                            transform_row0: [1.0, 0.0, 0.0, 0.0],
                            transform_row1: [0.0, 1.0, 0.0, cur_op],
                            pattern_size: [0.0; 4],
                        };
                        let ibuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: None,
                            contents: bytemuck::bytes_of(&qi),
                            usage: wgpu::BufferUsages::VERTEX,
                        });
                        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: None,
                            layout: &self.quad_bgl,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: wgpu::BindingResource::TextureView(glow_view),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::Sampler(&self.sampler_linear),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: wgpu::BindingResource::TextureView(atlas_view),
                                },
                            ],
                        });
                        pass.set_pipeline(&self.quad_pipeline);
                        pass.set_bind_group(0, &self.viewport_bg, &[]);
                        pass.set_bind_group(1, &bg, &[]);
                        pass.set_vertex_buffer(0, ibuf.slice(..));
                        pass.draw(0..4, 0..1);
                        temp_buffers.push(ibuf);
                        temp_bgs.push(bg);
                    }
                    if draw_crisp
                        && let Some((vbuf, ibuf, count)) =
                            tessellate_stroke_buffers(&self.device, path, *width, *cap, *join)
                    {
                        let ubo =
                            create_path_ubo(&self.device, brush, path.bounds(), cur_ts, cur_op);
                        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: None,
                            layout: &self.path_bgl,
                            entries: &[wgpu::BindGroupEntry {
                                binding: 0,
                                resource: ubo.as_entire_binding(),
                            }],
                        });
                        pass.set_pipeline(&self.path_pipeline);
                        pass.set_bind_group(0, &self.viewport_bg, &[]);
                        pass.set_bind_group(1, &bg, &[]);
                        pass.set_vertex_buffer(0, vbuf.slice(..));
                        pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..count, 0, 0..1);
                        temp_buffers.push(vbuf);
                        temp_buffers.push(ibuf);
                        temp_buffers.push(ubo);
                        temp_bgs.push(bg);
                    }
                }
                DisplayCommand::DrawTexturedQuad {
                    dst,
                    uv,
                    texture,
                    tint,
                    filter,
                    radii,
                } => {
                    if !dst.x.is_finite()
                        || !dst.y.is_finite()
                        || !dst.width.is_finite()
                        || !dst.height.is_finite()
                        || dst.width <= 0.0
                        || dst.height <= 0.0
                    {
                        continue;
                    }
                    let Some(gpu_tex) = self.gpu_textures.get(texture) else {
                        continue;
                    };
                    let sampler = match filter {
                        TextureFilter::Linear => &self.sampler_linear,
                        TextureFilter::Nearest => &self.sampler_nearest,
                    };
                    let atlas_view = self
                        .atlas_tex
                        .as_ref()
                        .map(|t| &t.view)
                        .unwrap_or(&self.dummy_rgba_view);
                    let qi = QuadInstance {
                        dst_rect: [dst.x, dst.y, dst.width, dst.height],
                        uv_rect: [uv.x, uv.y, uv.right(), uv.bottom()],
                        radii: *radii,
                        tint: tint.to_rgba_f32(),
                        transform_row0: [cur_ts.m[0], cur_ts.m[2], cur_ts.m[4], 0.0],
                        transform_row1: [cur_ts.m[1], cur_ts.m[3], cur_ts.m[5], cur_op],
                        pattern_size: [0.0; 4],
                    };
                    let ibuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: None,
                        contents: bytemuck::bytes_of(&qi),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                    let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: None,
                        layout: &self.quad_bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(&gpu_tex.view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(sampler),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::TextureView(atlas_view),
                            },
                        ],
                    });
                    pass.set_pipeline(&self.quad_pipeline);
                    pass.set_bind_group(0, &self.viewport_bg, &[]);
                    pass.set_bind_group(1, &bg, &[]);
                    pass.set_vertex_buffer(0, ibuf.slice(..));
                    pass.draw(0..4, 0..1);
                    temp_buffers.push(ibuf);
                    temp_bgs.push(bg);
                }
                DisplayCommand::DrawGlyphRun { color, glyphs } => {
                    let Some(atlas_gpu) = &self.atlas_tex else {
                        continue;
                    };
                    let mut instances = Vec::with_capacity(glyphs.len());
                    for g in glyphs {
                        let Some(entry) = atlas.get(&g.glyph_key) else {
                            continue;
                        };
                        if entry.width == 0 || entry.height == 0 {
                            continue;
                        }
                        let rs = g.glyph_key.raster_scale();
                        let gx = ((g.x * rs).floor() + entry.left as f32) / rs;
                        let gy = ((g.y * rs).floor() - entry.top as f32) / rs;
                        let u0 = entry.x as f32 / atlas.width as f32;
                        let v0 = entry.y as f32 / atlas.height as f32;
                        let u1 = (entry.x as f32 + entry.width as f32) / atlas.width as f32;
                        let v1 = (entry.y as f32 + entry.height as f32) / atlas.height as f32;
                        instances.push(QuadInstance {
                            dst_rect: [gx, gy, entry.width as f32 / rs, entry.height as f32 / rs],
                            uv_rect: [u0, v0, u1, v1],
                            radii: [0.0; 4],
                            tint: color.to_rgba_f32(),
                            transform_row0: [cur_ts.m[0], cur_ts.m[2], cur_ts.m[4], 1.0],
                            transform_row1: [cur_ts.m[1], cur_ts.m[3], cur_ts.m[5], cur_op],
                            pattern_size: [0.0; 4],
                        });
                    }
                    if instances.is_empty() {
                        continue;
                    }
                    let count = instances.len() as u32;
                    let ibuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: None,
                        contents: bytemuck::cast_slice(&instances),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                    let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: None,
                        layout: &self.quad_bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(&self.dummy_rgba_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(&self.sampler_nearest),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::TextureView(&atlas_gpu.view),
                            },
                        ],
                    });
                    pass.set_pipeline(&self.quad_pipeline);
                    pass.set_bind_group(0, &self.viewport_bg, &[]);
                    pass.set_bind_group(1, &bg, &[]);
                    pass.set_vertex_buffer(0, ibuf.slice(..));
                    pass.draw(0..4, 0..count);
                    temp_buffers.push(ibuf);
                    temp_bgs.push(bg);
                }
            }
        }

        drop(pass);
        let frame = self.frame;
        self.mesh_cache.retain(|_, m| m.last_used == frame);
    }

    /// Drops the caches it can rebuild: meshes, pattern tiles and glow targets.
    pub fn trim(&mut self) {
        self.mesh_cache = FxHashMap::default();
        self.pattern_textures = FxHashMap::default();
        self.glow_targets = Vec::new();
        self.glow_scratch = None;
    }

    fn sync_atlas(&mut self, atlas: &GlyphAtlas) {
        if let Some(t) = &mut self.atlas_tex {
            if t.version == atlas.version {
                return;
            }
            // Only glyphs were added since: upload just those, not the whole atlas.
            if self.atlas_layout == atlas.layout_version
                && atlas.added.first().is_some_and(|(v, _)| *v <= t.version + 1)
            {
                for &(_, [x, y, w, h]) in atlas.added.iter().filter(|(v, _)| *v > t.version) {
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &t._texture,
                            mip_level: 0,
                            origin: wgpu::Origin3d { x, y, z: 0 },
                            aspect: wgpu::TextureAspect::All,
                        },
                        &atlas.pixels[(y * atlas.width + x) as usize..],
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(atlas.width),
                            rows_per_image: None,
                        },
                        wgpu::Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                    );
                }
                t.version = atlas.version;
                return;
            }
        }
        self.atlas_layout = atlas.layout_version;
        let tex = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: Some("glyph-atlas-r8"),
                size: wgpu::Extent3d {
                    width: atlas.width,
                    height: atlas.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &atlas.pixels,
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        self.atlas_tex = Some(GpuTexture {
            _texture: tex,
            view,
            version: atlas.version,
        });
    }

    fn sync_textures(&mut self, store: &TextureStore) {
        self.gpu_textures.retain(|id, _| store.get(*id).is_some());
        for (&id, uploaded) in store.iter() {
            if self
                .gpu_textures
                .get(&id)
                .is_some_and(|t| t.version == uploaded.version)
            {
                continue;
            }
            let tex = self.device.create_texture_with_data(
                &self.queue,
                &wgpu::TextureDescriptor {
                    label: Some("ui-texture-rgba8"),
                    size: wgpu::Extent3d {
                        width: uploaded.width.max(1),
                        height: uploaded.height.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &uploaded.rgba_premul,
            );
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.gpu_textures.insert(
                id,
                GpuTexture {
                    _texture: tex,
                    view,
                    version: uploaded.version,
                },
            );
        }
    }

    fn get_or_create_pattern_view(
        &mut self,
        key: PatternKey,
        w: u32,
        h: u32,
        color: Color32,
    ) -> wgpu::TextureView {
        let cache_key = (key, w, h, color.0);
        if let Some(view) = self.pattern_textures.get(&cache_key) {
            return view.clone();
        }
        let pm = match key {
            PatternKey::BlueprintGrid => build_blueprint_tile_sized(w, h, color),
            PatternKey::DotMatrixDots => build_dot_matrix_tile_sized(w, h, color),
        };
        let tex = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: Some("pattern-tile"),
                size: wgpu::Extent3d {
                    width: pm.width(),
                    height: pm.height(),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            pm.data(),
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        self.pattern_textures.insert(cache_key, view.clone());
        view
    }
}

/// Selects the best hardware GPU adapter supporting `surface`, explicitly rejecting
/// `DeviceType::Cpu` and software driver names (`llvmpipe`, `lavapipe`, etc.).
pub fn select_hardware_adapter(
    adapters: Vec<wgpu::Adapter>,
    surface: &wgpu::Surface<'_>,
) -> Option<wgpu::Adapter> {
    let mut candidates: Vec<(i32, wgpu::Adapter)> = adapters
        .into_iter()
        .filter(|adapter| {
            let info = adapter.get_info();
            !is_software_adapter_info(info.device_type, &info.name, &info.driver)
                && adapter.is_surface_supported(surface)
        })
        .map(|adapter| {
            let info = adapter.get_info();
            let type_score = match info.device_type {
                wgpu::DeviceType::DiscreteGpu => 300,
                wgpu::DeviceType::IntegratedGpu => 200,
                wgpu::DeviceType::VirtualGpu => 100,
                _ => 50,
            };
            let backend_score = match info.backend {
                wgpu::Backend::Vulkan | wgpu::Backend::Dx12 => 20,
                wgpu::Backend::Gl => 10,
                _ => 0,
            };
            (type_score + backend_score, adapter)
        })
        .collect();

    candidates.sort_by_key(|a| std::cmp::Reverse(a.0));
    candidates.into_iter().next().map(|(_, a)| a)
}

fn select_hardware_adapter_offscreen(adapters: Vec<wgpu::Adapter>) -> Option<wgpu::Adapter> {
    let mut candidates: Vec<(i32, wgpu::Adapter)> = adapters
        .into_iter()
        .filter(|adapter| {
            let info = adapter.get_info();
            !is_software_adapter_info(info.device_type, &info.name, &info.driver)
        })
        .map(|adapter| {
            let info = adapter.get_info();
            let type_score = match info.device_type {
                wgpu::DeviceType::DiscreteGpu => 300,
                wgpu::DeviceType::IntegratedGpu => 200,
                wgpu::DeviceType::VirtualGpu => 100,
                _ => 50,
            };
            let backend_score = match info.backend {
                wgpu::Backend::Vulkan | wgpu::Backend::Dx12 => 20,
                wgpu::Backend::Gl => 10,
                _ => 0,
            };
            (type_score + backend_score, adapter)
        })
        .collect();

    candidates.sort_by_key(|a| std::cmp::Reverse(a.0));
    candidates.into_iter().next().map(|(_, a)| a)
}

fn create_depth_stencil_view(device: &wgpu::Device, w: u32, h: u32) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("depth-stencil"),
        size: wgpu::Extent3d {
            width: w.max(1),
            height: h.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth24PlusStencil8,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

struct PackedBrush {
    meta: [u32; 4],
    grad_p0_p1: [f32; 4],
    grad_origin: [f32; 2],
    stop_colors: [[f32; 4]; 6],
    stop_offsets_0_3: [f32; 4],
    stop_offsets_4_5: [f32; 4],
}

fn pack_brush_uniform(brush: &Brush) -> PackedBrush {
    let mut stop_colors = [[0.0f32; 4]; 6];
    let mut offsets = [0.0f32; 6];
    let fill_stops = |stops: &[GradientStop],
                      colors: &mut [[f32; 4]; 6],
                      offs: &mut [f32; 6]|
     -> u32 {
        let mut sorted = stops.to_vec();
        sorted.sort_by(|a, b| {
            a.offset
                .partial_cmp(&b.offset)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let n = sorted.len().min(6);
        for (i, s) in sorted.iter().take(6).enumerate() {
            colors[i] = s.color.to_rgba_f32();
            offs[i] = s.offset.clamp(0.0, 1.0);
        }
        n.max(1) as u32
    };

    match brush {
        Brush::Solid(c) => {
            stop_colors[0] = c.to_rgba_f32();
            PackedBrush {
                meta: [0, 1, 0, 0],
                grad_p0_p1: [0.0; 4],
                grad_origin: [0.0; 2],
                stop_colors,
                stop_offsets_0_3: [0.0; 4],
                stop_offsets_4_5: [0.0; 4],
            }
        }
        Brush::LinearGradient { start, end, stops } => {
            let count = fill_stops(stops, &mut stop_colors, &mut offsets);
            PackedBrush {
                meta: [1, count, 0, 0],
                grad_p0_p1: [start[0], start[1], end[0], end[1]],
                grad_origin: [0.0; 2],
                stop_colors,
                stop_offsets_0_3: [offsets[0], offsets[1], offsets[2], offsets[3]],
                stop_offsets_4_5: [offsets[4], offsets[5], 0.0, 0.0],
            }
        }
        Brush::RadialGradient {
            center,
            origin,
            radius,
            stops,
        } => {
            let count = fill_stops(stops, &mut stop_colors, &mut offsets);
            PackedBrush {
                meta: [2, count, 0, 0],
                grad_p0_p1: [center[0], center[1], radius[0], radius[1]],
                grad_origin: *origin,
                stop_colors,
                stop_offsets_0_3: [offsets[0], offsets[1], offsets[2], offsets[3]],
                stop_offsets_4_5: [offsets[4], offsets[5], 0.0, 0.0],
            }
        }
        Brush::ConicGradient {
            center,
            angle_deg,
            stops,
        } => {
            let count = fill_stops(stops, &mut stop_colors, &mut offsets);
            PackedBrush {
                meta: [3, count, 0, 0],
                grad_p0_p1: [center[0], center[1], *angle_deg, 0.0],
                grad_origin: [0.0; 2],
                stop_colors,
                stop_offsets_0_3: [offsets[0], offsets[1], offsets[2], offsets[3]],
                stop_offsets_4_5: [offsets[4], offsets[5], 0.0, 0.0],
            }
        }
        Brush::PatternTile { color, .. } => {
            stop_colors[0] = color.to_rgba_f32();
            PackedBrush {
                meta: [0, 1, 0, 0],
                grad_p0_p1: [0.0; 4],
                grad_origin: [0.0; 2],
                stop_colors,
                stop_offsets_0_3: [0.0; 4],
                stop_offsets_4_5: [0.0; 4],
            }
        }
    }
}

fn color32_to_rgba_u32(c: Color32) -> u32 {
    (c.r() as u32)
        | ((c.g() as u32) << 8)
        | ((c.b() as u32) << 16)
        | ((c.a() as u32) << 24)
}

#[allow(clippy::too_many_arguments)]
fn build_rect_instance(
    rect: Rect,
    radii: [f32; 4],
    brush: &Brush,
    shadow: Option<BoxShadow>,
    border_width: f32,
    border_color: Color32,
    stroke_only: bool,
    is_ellipse: bool,
    ts: Affine2D,
    opacity: f32,
) -> RectInstance {
    let mut packed = pack_brush_uniform(brush);
    packed.meta[2] = u32::from(stroke_only);

    let (sh_blur, sh_off, sh_col, sh_spread) = if let Some(s) = shadow {
        (s.blur_radius, s.offset, s.color, s.spread)
    } else {
        (0.0, [0.0, 0.0], Color32::TRANSPARENT, 0.0)
    };
    packed.stop_offsets_4_5[2] = sh_spread;
    packed.stop_offsets_4_5[3] = packed.grad_origin[0];
    let packed_flags = (packed.meta[0] & 0xF)
        | ((packed.meta[1] & 0xF) << 4)
        | ((packed.meta[2] & 0x1) << 8);

    RectInstance {
        bounds: [rect.x, rect.y, rect.width, rect.height],
        radii,
        transform_row0: [
            ts.m[0],
            ts.m[2],
            ts.m[4],
            if is_ellipse { 1.0 } else { 0.0 },
        ],
        transform_row1: [ts.m[1], ts.m[3], ts.m[5], opacity],
        border_shadow: [border_width, sh_blur, sh_off[0], sh_off[1]],
        meta_colors: [
            packed_flags,
            color32_to_rgba_u32(sh_col),
            color32_to_rgba_u32(border_color),
            packed.grad_origin[1].to_bits(),
        ],
        grad_p0_p1: packed.grad_p0_p1,
        stop_colors: packed.stop_colors,
        stop_offsets_0_3: packed.stop_offsets_0_3,
        stop_offsets_4_5: packed.stop_offsets_4_5,
    }
}

fn create_path_ubo(
    device: &wgpu::Device,
    brush: &Brush,
    bounds: Rect,
    ts: Affine2D,
    opacity: f32,
) -> wgpu::Buffer {
    let packed = pack_brush_uniform(brush);
    let mut stop_offsets_4_5 = packed.stop_offsets_4_5;
    stop_offsets_4_5[2] = packed.grad_origin[0];
    stop_offsets_4_5[3] = packed.grad_origin[1];
    let ubo = PathUniform {
        transform_row0: [ts.m[0], ts.m[2], ts.m[4], opacity],
        transform_row1: [ts.m[1], ts.m[3], ts.m[5], 0.0],
        bounds: [bounds.x, bounds.y, bounds.width, bounds.height],
        brush_meta: packed.meta,
        grad_p0_p1: packed.grad_p0_p1,
        stop_colors: packed.stop_colors,
        stop_offsets_0_3: packed.stop_offsets_0_3,
        stop_offsets_4_5,
    };
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::bytes_of(&ubo),
        usage: wgpu::BufferUsages::UNIFORM,
    })
}

fn rounded_rect_to_vector_path(rect: Rect, radii: [f32; 4]) -> VectorPath {
    let max_r = (rect.width * 0.5).min(rect.height * 0.5);
    let [tl, tr, br, bl] = [
        radii[0].clamp(0.0, max_r),
        radii[1].clamp(0.0, max_r),
        radii[2].clamp(0.0, max_r),
        radii[3].clamp(0.0, max_r),
    ];
    let mut b = crate::display_list::VectorPathBuilder::new();
    let x0 = rect.x;
    let y0 = rect.y;
    let x1 = rect.right();
    let y1 = rect.bottom();
    b.move_to([x0 + tl, y0]).line_to([x1 - tr, y0]);
    if tr > 0.0 {
        b.arc_to(tr, tr, 0.0, false, true, [x1, y0 + tr]);
    }
    b.line_to([x1, y1 - br]);
    if br > 0.0 {
        b.arc_to(br, br, 0.0, false, true, [x1 - br, y1]);
    }
    b.line_to([x0 + bl, y1]);
    if bl > 0.0 {
        b.arc_to(bl, bl, 0.0, false, true, [x0, y1 - bl]);
    }
    b.line_to([x0, y0 + tl]);
    if tl > 0.0 {
        b.arc_to(tl, tl, 0.0, false, true, [x0 + tl, y0]);
    }
    b.close();
    b.build()
}

fn to_lyon_path(vp: &VectorPath) -> LyonPath {
    let mut b = LyonPath::builder();
    let mut cur = [0.0f32, 0.0f32];
    let mut start = [0.0f32, 0.0f32];
    let mut in_subpath = false;
    for &seg in &vp.segments {
        match seg {
            PathSegment::MoveTo(p) => {
                if in_subpath {
                    b.end(false);
                }
                b.begin(lyon_tessellation::math::point(p[0], p[1]));
                in_subpath = true;
                cur = p;
                start = p;
            }
            PathSegment::LineTo(p) => {
                if !in_subpath {
                    b.begin(lyon_tessellation::math::point(p[0], p[1]));
                    in_subpath = true;
                    start = p;
                } else {
                    b.line_to(lyon_tessellation::math::point(p[0], p[1]));
                }
                cur = p;
            }
            PathSegment::QuadTo(c, p) => {
                if in_subpath {
                    b.quadratic_bezier_to(
                        lyon_tessellation::math::point(c[0], c[1]),
                        lyon_tessellation::math::point(p[0], p[1]),
                    );
                }
                cur = p;
            }
            PathSegment::CubicTo(c1, c2, p) => {
                if in_subpath {
                    b.cubic_bezier_to(
                        lyon_tessellation::math::point(c1[0], c1[1]),
                        lyon_tessellation::math::point(c2[0], c2[1]),
                        lyon_tessellation::math::point(p[0], p[1]),
                    );
                }
                cur = p;
            }
            PathSegment::ArcTo {
                rx,
                ry,
                x_rot_deg,
                large_arc,
                sweep_cw,
                end,
            } => {
                if in_subpath {
                    svg_arc_to_cubics(cur, rx, ry, x_rot_deg, large_arc, sweep_cw, end, |c1, c2, p| {
                        b.cubic_bezier_to(
                            lyon_tessellation::math::point(c1[0], c1[1]),
                            lyon_tessellation::math::point(c2[0], c2[1]),
                            lyon_tessellation::math::point(p[0], p[1]),
                        );
                    });
                }
                cur = end;
            }
            PathSegment::Close => {
                if in_subpath {
                    b.end(true);
                    in_subpath = false;
                }
                cur = start;
            }
        }
    }
    if in_subpath {
        b.end(false);
    }
    b.build()
}

fn tessellate_fill_buffers(
    device: &wgpu::Device,
    vp: &VectorPath,
    even_odd: bool,
) -> Option<(wgpu::Buffer, wgpu::Buffer, u32)> {
    let lyon_path = to_lyon_path(vp);
    let mut geometry: VertexBuffers<PathVertex, u32> = VertexBuffers::new();
    let mut tess = FillTessellator::new();
    let opts = FillOptions::default().with_fill_rule(if even_odd {
        FillRule::EvenOdd
    } else {
        FillRule::NonZero
    });
    tess.tessellate_path(
        &lyon_path,
        &opts,
        &mut BuffersBuilder::new(&mut geometry, |v: FillVertex| {
            let p = v.position();
            PathVertex { pos: [p.x, p.y] }
        }),
    )
    .ok()?;
    if geometry.indices.is_empty() {
        return None;
    }
    let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(&geometry.vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(&geometry.indices),
        usage: wgpu::BufferUsages::INDEX,
    });
    Some((vbuf, ibuf, geometry.indices.len() as u32))
}

fn tessellate_stroke_buffers(
    device: &wgpu::Device,
    vp: &VectorPath,
    width: f32,
    cap: LineCap,
    join: LineJoin,
) -> Option<(wgpu::Buffer, wgpu::Buffer, u32)> {
    let lyon_path = to_lyon_path(vp);
    let mut geometry: VertexBuffers<PathVertex, u32> = VertexBuffers::new();
    let mut tess = StrokeTessellator::new();
    let l_cap = match cap {
        LineCap::Butt => lyon_tessellation::LineCap::Butt,
        LineCap::Round => lyon_tessellation::LineCap::Round,
        LineCap::Square => lyon_tessellation::LineCap::Square,
    };
    let l_join = match join {
        LineJoin::Miter => lyon_tessellation::LineJoin::Miter,
        LineJoin::Round => lyon_tessellation::LineJoin::Round,
        LineJoin::Bevel => lyon_tessellation::LineJoin::Bevel,
    };
    let opts = StrokeOptions::default()
        .with_line_width(width)
        .with_line_cap(l_cap)
        .with_line_join(l_join);
    tess.tessellate_path(
        &lyon_path,
        &opts,
        &mut BuffersBuilder::new(&mut geometry, |v: StrokeVertex| {
            let p = v.position();
            PathVertex { pos: [p.x, p.y] }
        }),
    )
    .ok()?;
    if geometry.indices.is_empty() {
        return None;
    }
    let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(&geometry.vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(&geometry.indices),
        usage: wgpu::BufferUsages::INDEX,
    });
    Some((vbuf, ibuf, geometry.indices.len() as u32))
}
