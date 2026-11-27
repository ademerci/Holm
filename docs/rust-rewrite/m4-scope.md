# Scope: M4 — `holm-ui` Custom GPU-Accelerated Retained 2D UI Engine

## Phase Status
- **Phase A (Read-Only Architecture & Dependency Design)**: **COMPLETE** (synthesized from `teamwork_explorer_m4_a1` and `teamwork_explorer_m4_a2`; zero repository files modified).
- **Phase B (Implementation & Verification Gate)**: **WAITING FOR M1 GATE CLEARANCE** from Project Orchestrator (`5880df4e-4d92-49a8-a8d6-48e0b0d611c0`).

---

## 1. Architecture & Module Layout (`crates/holm-ui/`)

```text
crates/holm-ui/
├── Cargo.toml
├── assets/
│   └── Inter/                   # OFL-1.1 Inter-{Thin,Light,Regular,Medium,SemiBold,Bold}.ttf (to vendor in Phase B)
└── src/
    ├── lib.rs                   # Public exports: UiEngine, SurfaceRole, RenderBackend, Theme, Scene, MediaService, Controls
    ├── engine.rs                # UiEngine, multi-surface lifecycle (5 SurfaceRoles), MotionScheduler (idle CPU = 0), offscreen PNG export
    ├── scene.rs                 # SlotMap<NodeId, UiNode> retained tree, DirtyFlags (LAYOUT|PAINT|TRANSFORM), taffy integration, hit-testing
    ├── display_list.rs          # Shared DisplayList / DisplayCommand IR, Brush, ClipShape, VectorPath, BoxShadow, Affine2D
    ├── fonts.rs                 # Embedded Inter, HolmIcons.ttf (91 glyphs U+E701..=U+EF3C), IBMPlexMono, Spectral + unhinted A8 rasterizer
    ├── text.rs                  # TextEngine (parley + fontique + swash, or pure-Rust fontdb/cosmic-text), DotMatrix text fallback, ellipsis
    ├── renderer/
    │   ├── mod.rs               # RenderBackend::{AutoGpuWithCpuFallback, ForceCpu}, hardware-only adapter probe (rejects CPU/Lavapipe/llvmpipe)
    │   ├── wgpu_renderer.rs     # Primary GPU renderer: sdf_rect, quad_atlas (RGBA + R8 A8 glyphs), vector_path (lyon), optional neon blur
    │   ├── shaders/             # sdf_rect.wgsl, quad_atlas.wgsl, vector_path.wgsl, blur.wgsl
    │   └── cpu_renderer.rs      # tiny-skia + softbuffer fallback, conic gradient shader, 2x scale unpremultiplied RGBA8 PNG export
    ├── theme.rs                 # Look & HubTheme built on holm_core::design::Design (24 built-ins + JSON, Classic & Instrument, CoverColors)
    ├── media_service.rs         # 120ms debounce, 500ms timeline fast-path, SameAs dedupe, spawn_blocking CoverMath 24x24 backdrop + accent
    ├── gif.rs                   # GifPlayer surface adapter over holm-gif (25fps 40ms floor, active+visible+hover gating, release_decoded on Hub close)
    └── controls/                # BatteryGlyph, MiniSlider, NotchButton, PrismGlass, AeroScenery, DesignDetail, DotMatrix, VerityFace, VerityLane, UsageRing, AiMarks, ToggleSwitch, UpdateBadge, SkyLayer
```

---

## 2. Verified Dependency Policy (Zero Deprecated Crates, Zero Linux `-dev` C Headers)

Host Linux lacks `libwayland-dev`, `libx11-dev`, `libpulse-dev`, `libdbus-1-dev`, `libfreetype-dev`, `libfontconfig1-dev`, and `libvulkan-dev`, while runtime `.so` libraries (`libvulkan.so.1`, `libEGL.so.1`, `libwayland-client.so.0`, `libX11.so.6`, `libfontconfig.so.1`) are installed.

| Crate | Version | Features | Purpose | Zero `-dev` C Header Proof |
|---|---|---|---|---|
| `taffy` | `0.16.0` | default (`std`, `flexbox`, `grid`, `block_layout`) | Flexbox / CSS Grid / Block layout | 100% pure Rust |
| `parley` | `0.13.0` | `default-features = false, features = ["std"]` | Text layout, bidi, line break, `harfrust` shaping | 100% pure Rust (`harfrust`, `skrifa`, `icu4x`) |
| `fontique` | `0.13.0` | `["fontconfig-dlopen"]` *(or `default-features = false` + pure-Rust `fontdb`)* | Font collection, bundled registration, fallback | `fontconfig-dlopen` uses `dlopen` on `libfontconfig.so.1`, skipping `pkg-config` (`cosmic-text 0.19.0` / `fontdb` is available as 0-sys swap behind `TextEngine` if strict zero `-sys` is preferred) |
| `swash` | `0.2.10` | `["scale", "render"]` | Unhinted greyscale `Format::Alpha` glyph rasterizer | 100% pure Rust (`zeno`) |
| `wgpu` | `30.0.1` | `default-features = false, features = ["std", "parking_lot", "vulkan", "gles", "dx12", "wgsl"]` | Primary GPU renderer (Vulkan/GLES/DX12) | `ash` (`libvulkan.so.1` `dlopen`) + `khronos-egl` dynamic `dlopen`; no `-dev` headers |
| `tiny-skia` | `0.12.0` | default | Shared-DisplayList CPU fallback + 2× offscreen raster | 100% pure Rust |
| `softbuffer` | `0.4.8` | default (`wayland-dlopen`, `x11-dlopen`) | CPU pixel presentation on Wayland/X11/Win32 | Uses `dlopen` (`wayland-sys/dlopen`, `x11rb/dl-libxcb`, `tiny-xlib/dlopen`) |
| `raw-window-handle` | `0.6.2` | `["std"]` | Cross-OS window/display handle traits | 100% pure Rust; matches `PROJECT.md` |
| `lyon_tessellation` | `1.0.23` | default | Path/arc/Bezier fill & stroke tessellation for `wgpu` | 100% pure Rust |
| `bytemuck` | `1.25.2` | `["derive"]` | Zero-copy WGSL instance/vertex buffers | 100% pure Rust (cached) |
| `png` | `0.18.1` | default | Offscreen PNG encoding (`HOLM_SELFTEST`) | 100% pure Rust (cached) |
| `image` | `0.25.10` | `default-features = false, features = ["png", "jpeg", "webp"]` | Album cover, `AiLauncher/*.png`, JPEG stream frames | 100% pure Rust (cached) |
| `pollster` | `0.4.0` | default | Minimal `block_on` for `wgpu` init | 100% pure Rust, zero deps |
| `slotmap` | `1.0` | default | Generational arena for `UiNode` | 100% pure Rust |
| `bitflags` | `2.13.2` | default | Dirty flags (`LAYOUT`, `PAINT`, `TRANSFORM`) | 100% pure Rust (in `Cargo.lock`) |
| `rustc-hash` | `2.1` | default | Fast hash for glyph/path/gradient caches | 100% pure Rust (in `Cargo.lock`) |

Internal workspace dependencies: `holm-core`, `holm-gif`, `holm-platform`.

---

## 3. Core Engine Specifications

### 3.1 Retained 2D Scene Tree, `taffy` Layout & Idle-CPU = 0
- `SlotMap<NodeId, UiNode>` paired with `TaffyTree<NodeId>`.
- **Dirty Flags**:
  - `LAYOUT`: structural/style/text/visibility change; marks `taffy` dirty. Hidden nodes (`visible == false`) map to `taffy::Display::None` (preserving `NotchWindow.SelfTest.cs` invariant: closed notch does not lay out `_expandedView`).
  - `PAINT`: color/slider-value/hover state change; re-emits `DisplayList` without running `taffy`.
  - `TRANSFORM`: opacity/scale/translate/skew animation step (`Unfold`, `NotchScale`, `_dragLean`, `SettingsWindow.Jelly`); updates layer transform/opacity without re-running layout or glyph shaping.
- **Hit-Testing**: Reverse paint-order DFS respecting inverse `NodeTransform`, `clip_to_bounds` / `ClipShape`, pointer capture (for `MiniSlider` dragging & notch position drag), and hover diff (`PointerEntered` / `PointerExited`).
- **Idle-CPU = 0 & 6-Spring `NotchWindow` Motion**:
  - Tracks 6 `holm_core::SpringValue`s (`w`, `h`, `r`, `ear`, `scale`, `drag_lean`) + 2 `SettingsWindow.Jelly` springs + `Tween`s + gated timers.
  - Applies even-pixel width snap: `((w * dpr / 2.0 - 1e-9).ceil() * 2.0) / dpr` and `NeededWindowHeight(h, scale) = ceil(max(h, 1) * max(scale, 0.1) * 1.15) + 2`.
  - When all springs settle, all tweens finish, and no continuous animation (`_eqRunning`, `VerityFace::needs_frames`, `GifPlayer::visible_and_active`) is running, drops `NotchWindowPlatform::begin_animation_timing()`, stops requesting frames, and blocks in OS event wait (`0%` idle CPU).

### 3.2 Unhinted Greyscale Text & Bundled Fonts
- **Embedded Fonts**: `HolmIcons.ttf` (`Holm.App/Assets/HolmIcons.ttf`, 91 glyphs `U+E701..=U+EF3C`), `IBMPlexMono-{Regular,SemiBold}.ttf`, `Spectral-{Regular,SemiBold}.ttf`, and vendored `Inter-{Thin,Light,Regular,Medium,SemiBold,Bold}.ttf` (OFL-1.1 into `crates/holm-ui/assets/Inter/` during Phase B).
- **Cross-OS Determinism**: Enforce unhinted outlines (`hint = false`) + 8-bit greyscale alpha coverage (`swash::scale::Render::new(&[Source::Outline]).format(Format::Alpha)`), zero subpixel LCD filtering, unaligned baselines, and `1/4`-px horizontal subpixel quantization in the A8 glyph atlas key `(FontId, GlyphId, size_q4, x_q2)`.
- **Design Font Stacks**: `"plex"` -> `["IBM Plex Mono", "Inter"]`, `"spectral"` -> `["Spectral", "Inter"]`, `"mono"` -> `["Cascadia Mono", ..., "IBM Plex Mono"]`, `"serif"` -> `["Georgia", ..., "Spectral"]`, default `"sans"` -> `["Inter"]`.

### 3.3 Shared `DisplayList` / `DisplayCommand` IR & Dual Renderer
- **Required `DisplayCommand` Primitives** (consumed identically by `WgpuRenderer` and `CpuRenderer`):
  1. `PushClip(ClipShape)` / `PopClip` (`Rect`, `RoundedRect`, `NotchOutline` concave `MaxEar=10` shoulders + rounded bottom, arbitrary `VectorPath` clip)
  2. `PushLayer { opacity, transform: Affine2D }` / `PopLayer` (scale, rotation, translation, skew X/Y)
  3. `FillRoundedRect { rect, radii, brush, shadow }` & `StrokeRoundedRect { rect, radii, brush, width }`
  4. `FillEllipse { center, rx, ry, brush }` & `StrokeEllipse { center, rx, ry, brush, width }` (elliptical radial gradients for `SkyLayer` & `AeroScenery`)
  5. `DrawLine { p0, p1, brush, width, cap }`
  6. `FillPath { path: VectorPath, brush, even_odd }` & `StrokePath { path, brush, width, cap, join, glow }` (`MoveTo`, `LineTo`, `QuadTo`, `CubicTo`, `ArcTo`, `Close`)
  7. `DrawTexturedQuad { dst, uv, texture, tint, filter: Linear | Nearest, radii }`
  8. `DrawGlyphRun { color, glyphs: Vec<PositionedGlyph> }`
- **Supported `Brush` Variants**: `Solid(Color32)`, `LinearGradient` (relative/absolute, up to 6+ stops), `RadialGradient` (elliptical `center`/`origin`/`radius`), `ConicGradient` (`center`, `angle_deg` for `Aurora`), `PatternTile` (`Blueprint` 32×32 grid, `DotMatrix` 6×6 dot tile).
- **`RenderBackend` Policy**:
  - `HOLM_CPU=1` or `HOLM_SELFTEST` (unless `HOLM_GPU=1`) -> `ForceCpu`.
  - Otherwise `AutoGpuWithCpuFallback`: enumerate `wgpu` adapters (`Vulkan | Dx12 | Gl`), explicitly reject `DeviceType::Cpu` and software drivers (`llvmpipe`, `lavapipe`, `softpipe`, `swrast`, `swiftshader`, `basic render`, `warp`), and fall back cleanly to `tiny-skia` + `softbuffer` if no hardware GPU adapter exists.
  - Render in non-sRGB `Rgba8Unorm` / `Bgra8Unorm` matching `tiny-skia` premultiplied sRGB math.
  - **WGSL Pipelines**: (A) `sdf_rect.wgsl` (instanced SDF rounded rect/ellipse, gradients, borders, hard/Gaussian shadows), (B) `quad_atlas.wgsl` (RGBA textures, nearest/linear, rounded clip, R8 A8 glyphs, repeat patterns), (C) `vector_path.wgsl` (`lyon_tessellation` 4× MSAA/AA curves & `NotchOutline`), (D) optional `blur.wgsl` (`neon` 10px edge glow).
  - **CPU Fallback & Offscreen Export**: `tiny-skia` + `softbuffer` (note: verify 32-bit ARGB transparency on X11 in Phase B; fall back to `x11rb::put_image` on ARGB visual if `softbuffer` forces XRGB), plus deterministic `render_offscreen_png(w, h, scale)` at `scale = 2.0` unpremultiplying RGBA8888 to match `tools/selftest/compare.py`.

### 3.4 Theme (`Look` & `HubTheme`), `MediaService`, Procedural Controls & `GifPlayer`
- **`Look` & `HubTheme`** (`crates/holm-ui/src/theme.rs`): Built over `holm_core::design::Design`. Implements all 24 built-ins + JSON designs, `Classic` vs `Instrument` layout tokens, `Aero` multi-stop glossy gradients, `Prism` (`"liquid"`) `NotchSurface` / `FloatingSurface`, `CoverColors` 700 ms `SineEaseOut` crossfade with `backdrop_shade * design.shade`, `SkyLayer` 520 ms / 160 ms fade, and `HubTheme` (`panel`, `sidebar`, `card`, `action_fill`, `action_surface`, `raised`, `round()`).
- **`MediaService`** (`crates/holm-ui/src/media_service.rs`): Subscribes to `IMediaPlatform::changed`, 120 ms debounce, atomic `full_refresh` + reentrant loop, 500 ms `same_timeline` fast-path, `tokio::task::spawn_blocking` cover decode (caps 8 MiB / 8192 px / 32 MP -> 160 px `Art`, 24×24 `CoverMath::backdrop`, 16×N `CoverMath::accent`), stale-track discard, and `same_as` dedupe.
- **Procedural Controls** (`crates/holm-ui/src/controls/`): `BatteryGlyph`, `MiniSlider` (4→7 px bar + Prism lens thumb), `NotchButton` (round `0.86`, `Row` `0.98`, `Pill` `0.94`), `PrismGlass` (4-layer outline rim + pointer-tracking light + `DrawLens`), `AeroScenery` (sunlight + `FarHill`/`NearHill` + glass bubbles), `DesignDetail` (`blueprint` 32×32, `marginnotes` double rule, `commanddeck` prompt+cursor), `DotMatrix` & `DotTextBlock` (50-glyph 5×7 font + 6×6 dot grid), `VerityFace` & `VerityLane` + `TreatView` (33 ms gated animation, sibling obstacle floor stretches, drag/throw), `UsageRing` + `AiMarks` (Claude 13-ray & OpenAI knot), `ToggleSwitch` (`240 ms BackEaseOut`), `UpdateBadge`, and `SkyLayer`.
- **`GifPlayer`** (`crates/holm-ui/src/gif.rs`): Adapter over `holm-gif` (`GifInspector`/`GifDecoder`/`GifCache`), enforcing 25 fps (`40 ms` min frame delay), timer active ONLY when attached + visible + window active + (not `hover_only` or hovered), and `GifCache::release_decoded()` on `HubWindow` close.

---

## 4. Feature Inventory & Milestones

| # | Feature | Milestone | Status |
|---|---------|-----------|--------|
| 19 | `holm-ui` Layout, Text & Dual Renderer | M4-B | PLANNED (Phase A design complete) |
| 20 | `holm-ui` Theme, MediaService & Controls | M4-B | PLANNED (Phase A design complete) |

| # | Name | Scope | Dependencies | Status |
|---|------|-------|-------------|--------|
| M4-A | Phase A: Read-Only Architecture & Dependency Design | Crate table, `DisplayList` IR, WGSL + CPU design, text/fonts, surfaces, `Look`/`HubTheme`, `MediaService`, controls, `GifPlayer` | none | **DONE** |
| M4-B | Phase B: `crates/holm-ui` Implementation & Verification | Implement `crates/holm-ui` + unit/headless/PNG parity tests; Explorer -> Worker -> Reviewer + Challenger + Auditor Gate | M1 gate + M4-A | PLANNED (awaiting M1 clearance) |

---

## 5. Interface Contracts

### `holm-ui` ↔ `holm-platform`
- Window surfaces implement `raw_window_handle::{HasWindowHandle, HasDisplayHandle}` (`0.6`) across `SurfaceRole::{OverlayNotch, HubWindow, ColorPickerOverlay, StreamViewer, StreamBadge}`.
- `UiEngine` integrates with `NotchWindowPlatform` (`make_overlay`, `set_hit_regions`, `set_keyboard`, `set_rounded_window_region`, `keep_on_top`, `begin_animation_timing`, `trim_memory`), `ScreenPlatform::hide_from_capture`, and `UiDispatcher` (channel + OS event-loop waker).

### `holm-ui` ↔ `holm-core` & `holm-gif`
- Uses `holm_core::design::{Design, Designs}`, `holm_core::cover_math::CoverMath`, `holm_core::spring::{Spring, SpringConfig, SpringValue}`, `holm_core::layout::{NotchPlacement, HomeLayout, Sky}`, `holm_core::tools::verity::*` (note: check M1 status of `Verity`/`VerityRoam` in `crates/holm-core` before Phase B `VerityLane` wiring).
- Uses `holm_gif::{GifAnimation, GifCache, GifDecoder, GifInspector, GifSearch}` (implemented in M2; Phase B can compile against M2 API or trait-abstracted `GifAnimation` source if M2 runs concurrently).

### `holm-ui` ↔ `holm-app`
- Exposes `UiEngine::new(backend, dispatcher)`, `attach_surface(role, window, scale)`, `render_offscreen_png(width, height, scale)`, `Scene` node API, `Theme` (`Look`, `HubTheme`), `MediaService`, `GifPlayer`, and all procedural controls.
