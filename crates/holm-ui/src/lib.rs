//! Custom GPU-accelerated (`wgpu`) and CPU-fallback (`tiny-skia` + `softbuffer` / `x11rb`)
//! retained 2D UI engine (`holm-ui`).

pub mod l10n;
pub mod adapters;
pub mod controls;
pub mod display_list;
pub mod engine;
pub mod fonts;
pub mod gif;
pub mod media_service;
pub mod renderer;
pub mod scene;
pub mod text;
pub mod theme;

pub use adapters::{
    AnimationTimingLease, BoxFuture, HitRect, MediaPlatform, MediaState, MediaTimeline,
    NativeWindow, NoMediaPlatform, NoNotchWindowPlatform, NoScreenPlatform, NotchWindowPlatform,
    PlatformWindow, QueueUiDispatcher, RwhPlatformWindow, ScreenGrabber, ScreenImage,
    ScreenPlatform, Subscription, UiDispatcher, native_win32_window, native_window_from_rwh,
};
pub use controls::{
    AMPLE_COLOR, ANTIGRAVITY_SVG, AeroScenery, AiLauncherTextures, AiMarks, BatteryGlyph,
    CLAUDE_COLOR, CRITICAL_COLOR, DesignDetail, DotGlyph, DotMatrix, DotTextBlock, MiniSlider,
    NotchButton, NotchButtonContent, NotchButtonKind, OPENAI_KNOT_SVG, PrismGlass, SNOWFLAKE_SVG,
    SantaHat, SkyLayer, Snowfall, TRACK_COLOR, ToggleSwitch, TreatView, UpdateBadge, UsageRing,
    VerityCue, VerityFace, VerityLane, VerityWinter, WATCH_COLOR, WinterArt, WinterCandle,
    WinterScene, WinterVillage, svg_path_to_vector_path, usage_arc_path,
};
pub use display_list::{
    Affine2D, BoxShadow, Brush, ClipShape, Color32, DisplayCommand, DisplayList, GlyphCacheKey,
    GradientStop, LineCap, LineJoin, PathSegment, PatternKey, PositionedGlyph, Rect,
    TextureFilter, TextureId, VectorPath, VectorPathBuilder,
};
pub use engine::{
    BASE_WIDTH, ContinuousAnimations, EXPANDED_WIDTH, GatedTimer, MAX_EAR, MotionScheduler,
    MotionStepResult, NotchShapeTarget, SurfaceRole, SurfaceState, Tween, TweenEase, TweenSpec,
    UiEngine,
};
pub use fonts::{
    AtlasEntry, BUNDLED_FONT_BLOBS, FONT_DISPLAY, FONT_ICONS, FONT_MONO, FONT_TEXT, FontMetadata,
    FontRegistry, GlyphAtlas, ai_launcher_png, parse_font_metadata,
};
pub use gif::{
    GifAnimation, GifCache, GifFrame, GifPlaybackState, GifPlayer, GifStopHandle,
    MIN_FRAME_DELAY_MS, PixelFormat, PlayBrush, effective_frame_delay_ms, fit_gif_height,
};
pub use media_service::{
    COVER_RETRY_DELAYS_MS, DEBOUNCE_MS, DecodedCover, MAX_ART_BYTES, MAX_ART_PIXELS, MAX_ART_SIDE,
    MediaBitmap, MediaInfo, MediaService, TARGET_ART_MAX_SIDE, TARGET_ART_WIDTH,
    TIMELINE_TOLERANCE_MS, decode_cover,
};
pub use renderer::{
    ActiveRenderer, CpuRenderer, RenderBackend, RenderError, TextureStore, UploadedTexture,
    WgpuRenderer, is_software_adapter_info,
};
pub use scene::{
    BorderStyle, ClipboardBridge, CursorKind, CustomControl, DirtyFlags, EventHandlers,
    FocusCallback, HoverCallback, ImageNodeData, KeyCallback, KeyCode, KeyDispatchResult, KeyEvent,
    Modifiers, NoClipboardBridge, NodeId, NodeKind, NodeTransform, PointerButton, PointerCallback,
    PointerEvent, Scene, ScrollData, TextChangeCallback, TextInputCallback, TextInputEvent,
    TextInputState, TextNodeData, TextSubmitCallback, TooltipLook, UiNode, VectorNodeData,
};
pub use text::{
    GlyphRunBatch, TextAlign, TextEngine, TextHitResult, TextLayout, TextStyle, TextTrimming,
};
pub use theme::{
    ActionButtonTokens, CoverLayerState, CoverWashController, FieldTokens, HubTheme,
    IconTileTokens, Look, RankBadgeTokens, SettingsShellGeometry, SkyFadeController,
};
