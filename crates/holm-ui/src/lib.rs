//! Custom GPU-accelerated (`wgpu`) and CPU-fallback (`tiny-skia` + `softbuffer` / `x11rb`)
//! retained 2D UI engine (`holm-ui`).

pub mod adapters;
pub mod display_list;
pub mod engine;
pub mod fonts;
pub mod renderer;
pub mod scene;
pub mod text;

pub use adapters::{
    AnimationTimingLease, BoxFuture, GifAnimation, GifCacheBackend, GifFrame, HitRect,
    MediaPlatform, MediaState, MediaTimeline, NativeWindow, NoGifCacheBackend, NoMediaPlatform,
    NoNotchWindowPlatform, NoScreenPlatform, NotchWindowPlatform, PlatformWindow,
    QueueUiDispatcher, RwhPlatformWindow, ScreenGrabber, ScreenImage, ScreenPlatform,
    Subscription, UiDispatcher, native_win32_window, native_window_from_rwh,
};
pub use display_list::{
    Affine2D, BoxShadow, Brush, ClipShape, Color32, DisplayCommand, DisplayList, GlyphCacheKey,
    GradientStop, LineCap, LineJoin, PathSegment, PatternKey, PositionedGlyph, Rect,
    TextureFilter, TextureId, VectorPath, VectorPathBuilder,
};
pub use engine::{
    BASE_WIDTH, ContinuousAnimations, EXPANDED_WIDTH, GatedTimer, MotionScheduler,
    MotionStepResult, NotchShapeTarget, SurfaceRole, SurfaceState, Tween, TweenEase, TweenSpec,
    UiEngine, MAX_EAR,
};
pub use fonts::{
    AtlasEntry, BUNDLED_FONT_BLOBS, FontMetadata, FontRegistry, GlyphAtlas, ai_launcher_png,
    parse_font_metadata,
};
pub use renderer::{
    ActiveRenderer, CpuRenderer, RenderBackend, RenderError, TextureStore, UploadedTexture,
    WgpuRenderer, is_software_adapter_info,
};
pub use scene::{
    BorderStyle, CursorKind, CustomControl, DirtyFlags, EventHandlers, HoverCallback,
    ImageNodeData, NodeId, NodeKind, NodeTransform, PointerButton, PointerCallback, PointerEvent,
    Scene, ScrollData, TextInputState, TextNodeData, UiNode, VectorNodeData,
};
pub use text::{GlyphRunBatch, TextAlign, TextEngine, TextHitResult, TextLayout, TextStyle, TextTrimming};
