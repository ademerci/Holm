# Handoff Report: `holm-ui` Architecture, Dependencies, Dual Renderer & Multi-Surface Design (M4 Phase A)

**Summary:** `holm-ui` should be built as a pure-Rust retained 2D UI engine using `taffy 0.16.0` for flexbox/grid layout, `parley 0.13.0` + `fontique 0.13.0` (`fontconfig-dlopen`) + `swash 0.2.10` (with `cosmic-text 0.19.0` documented as a zero-sys alternative) for identical unhinted greyscale A8 text across Windows and Linux, and a single shared `DisplayList` IR executed by either a `wgpu 30.0.1` SDF/atlas/tessellation GPU backend (skipping CPU/software adapters) or a `tiny-skia 0.12.0` + `softbuffer 0.4.8` CPU fallback with deterministic 2× offscreen PNG export. Zero Linux `-dev` C header packages are required.

---

## 1. Observation

### 1.1 Workspace & Existing Rust Stubs
- `Cargo.toml:1-17`: Workspace uses `resolver = "3"`, `version = "2.4.2"`, `edition = "2024"`, `license = "MIT"`, with 8 member crates (`holm-core`, `holm-gif`, `holm-platform`, `holm-platform-linux`, `holm-platform-windows`, `holm-ui`, `holm-app`, `holm-tests`).
- `crates/holm-ui/Cargo.toml:1-10`: Currently declares only `holm-core`, `holm-gif`, `holm-platform`.
- `crates/holm-ui/src/lib.rs:1` & `crates/holm-platform/src/lib.rs:1`: Stubs only.
- `crates/holm-core/src/spring.rs:6-196`, `crates/holm-core/src/design.rs:10-120`, `crates/holm-core/src/cover_math.rs:1-60`: Pure-Rust ports of `Spring`/`SpringConfig`/`SpringValue`, `Design` (24 built-ins + JSON), and `CoverMath` (`BACKDROP_SIZE = 24`) are already implemented in `holm-core`.
- Host Linux `-dev` check (`dpkg -l | grep -E 'wayland|libx11|freetype|fontconfig|vulkan|mesa|glx|egl' | grep -E '\-dev|headers'`): returned `"No matching -dev packages"`.

### 1.2 C# UI, Fonts, Assets & Visual Reference
- `Holm.App/Holm.App.csproj:59-64`: Uses `Avalonia 12.1.6`, `Avalonia.Fonts.Inter 12.1.6`, `QRCoder 1.7.0`, and runtime footprint flags (`EnableCompressionInSingleFile=false`, `PublishReadyToRunComposite=false`, `ConcurrentGarbageCollection=false`, `TieredPGO=false`, `TieredCompilation=false`).
- `Holm.App/Program.cs:92-109`: C# defaults to Skia CPU rasterization (`Win32RenderingMode.Software`, `X11RenderingMode.Software`) because GPU caches held ~290 MB private RAM idle on Windows (340 MB vs 51 MB). `HOLM_GPU=1` re-enables GPU. (In Rust, `ORIGINAL_REQUEST.md` R3 reverses the default: GPU primary when hardware adapter exists, CPU fallback for `HOLM_CPU=1` / `HOLM_SELFTEST` / headless / software-only systems.)
- `Holm.App/Fonts.cs:13-32` & `Holm.App/Look.cs:52-65`:
  - Rendering invariant (`Fonts.cs:26-32`): `TextRenderingMode.Antialias` (greyscale, no LCD subpixel fringes), `TextHintingMode.None` (no OS-specific hinting), `BaselinePixelAlignment.Unaligned`, `EdgeMode.Antialias`.
  - Bundled font files on disk in `Holm.App/Assets/`:
    - `HolmIcons.ttf` (`20,076` bytes, MIT, `HolmIcons-LICENSE.txt`). `tools/icon-font/icons.txt:6-96` defines **91 icons** spanning `U+E701` (`Wifi1Regular`) through `U+EF3C` (`EyedropperRegular`), built centered in a square em (`ascent=em, descent=0, lineGap=0` per `tools/icon-font/build.py:44-61`).
    - `IBMPlexMono/IBMPlexMono-Regular.ttf` (`135,580` B) & `IBMPlexMono-SemiBold.ttf` (`140,216` B), OFL-1.1.
    - `Spectral/Spectral-Regular.ttf` (`261,088` B) & `Spectral-SemiBold.ttf` (`273,068` B), OFL-1.1.
    - `AiLauncher/*.png` (`chatgpt.png`, `claude.png`, `copilot.png`, `gemini.png`, `github-copilot.png`), `incoming-file.wav`, `notch.ico`.
  - **Inter font files**: NOT present in `Holm.App/Assets/`, `~/.nuget/packages`, or `/usr/share/fonts` on this machine (`Avalonia.Fonts.Inter` NuGet embeds `Inter-{Thin,Light,Regular,Medium,SemiBold,Bold}.ttf` inside its DLL). They must be vendored into `crates/holm-ui/assets/Inter/` (OFL-1.1) in Phase B.
  - System fallback families in `Look.cs:53-54`: `"mono"` (`Cascadia Mono, Consolas, Menlo, DejaVu Sans Mono, Liberation Mono, monospace`), `"serif"` (`Georgia, Cambria, DejaVu Serif, Liberation Serif, serif`).
- `Holm.App/NotchWindow.cs:24-687` & `NotchWindow.Motion.cs:25-363`:
  - `BaseWidth = 560`, `ExpandedWidth = 520`, `MaxEar = 10`, 15 `NotchState`s.
  - 6 `SpringValue`s (`_wSpring`, `_hSpring`, `_rSpring`, `_earSpring`, `_scaleSpring`, `_dragLean`) + `SettingsWindow.Jelly.cs:16` (`_jellyLean`, `_jellySquash`) + `Tween` map + `BeginAnimationTiming()` lease that stops completely when settled (`_motionRunning = false`).
  - Even-pixel width snapping (`NotchWindow.cs:629`): `Math.Ceiling(w * RenderScaling / 2 - 1e-9) * 2 / RenderScaling`.
  - Concave ear + rounded bottom geometry (`NotchWindow.cs:649-666`) clips `_backdrop`, strokes `_edge`, and feeds `PrismGlass`.
- `Holm.App/NotchWindow.SelfTest.cs:513-529` & `tools/selftest/compare.py:14-73`:
  - SelfTest exports `closed.png` and `open.png` at `scale = 2.0`, width `ceil(560 * 2) = 1120`, height `ceil(NeededWindowHeight(_shapeH) * 2)`, transparent background (`PART_TransparencyFallback` hidden).
  - `compare.py` composites onto opaque black while preserving alpha (`visible()`), and fails if sizes differ or `> 1%` (`MAX_SHARE = 0.01`) of pixels differ by `>= 24` (`NOTICEABLE = 24`) per channel.
- Multi-surface windows (`NotchWindow.cs`, `SettingsWindow.cs`, `ColorPickerWindow.cs`, `StreamWindows.cs`): 5 distinct window roles (`OverlayNotch`, `HubWindow`, `ColorPickerOverlay`, `StreamViewer`, `StreamBadge`) mapped to `PROJECT.md` Interface Contracts (`NotchWindowPlatform`, `UiDispatcher`, `ScreenPlatform::hide_from_capture`, `raw-window-handle 0.6`).

---

## 2. Logic Chain

1. Because Linux `-dev` C headers (`libwayland-dev`, `libx11-dev`, `libfontconfig1-dev`, `libvulkan-dev`) are absent (`Observation 1.1`), every crate in `holm-ui` must either be pure Rust (`taffy`, `tiny-skia`, `swash`, `lyon_tessellation`, `png`, `bytemuck`, `pollster`, `raw-window-handle`) or load shared `.so` libraries at runtime via `dlopen`/`libloading` (`wgpu` `ash` + `khronos-egl` dynamic, `softbuffer` `wayland-dlopen` + `x11-dlopen`, `fontique` `fontconfig-dlopen`).
2. Because `Fonts.cs` requires identical unhinted greyscale rendering across Windows and Linux, we cannot rely on OS rasterizers (DirectWrite/FreeType hinting). Using `swash` with `hint(false)` and `Format::Alpha` (A8 coverage) guarantees bit-identical glyph masks and placements across OSes.
3. Because `Avalonia.Fonts.Inter` is a NuGet binary package not checked into git, `Inter-*.ttf` must be vendored into `crates/holm-ui/assets/Inter/` and embedded alongside `HolmIcons.ttf`, `IBMPlexMono`, and `Spectral`.
4. Because `wgpu` on headless CI / VMs often enumerates Mesa `llvmpipe`/`lavapipe` (`DeviceType::Cpu`) which wastes ~290 MB RSS and defeats the footprint target, `AutoGpuWithCpuFallback` must enumerate adapters explicitly and reject `DeviceType::Cpu` and known software driver names before falling back to `tiny-skia` + `softbuffer`.
5. Because `compare.py` compares GPU/CPU outputs across OSes at `scale = 2` with `NOTICEABLE = 24` and `MAX_SHARE = 0.01`, both `WgpuRenderer` and `CpuRenderer` must consume the exact same `DisplayList` IR, blend in sRGB (`Rgba8Unorm`/`Bgra8Unorm` non-sRGB render target view, matching `tiny-skia` & Skia/Avalonia), and share identical text glyph positions and `CoverMath` backdrops.

---

## 3. Deliverable 1: Verified Crate Dependency Table

### 3.1 Selected Crates for `crates/holm-ui/Cargo.toml`

| Crate | Version | Features | Role | Maintenance & Zero `-dev` C Header Proof |
|---|---|---|---|---|
| `taffy` | `0.16.0` | default (`std`, `flexbox`, `grid`, `block_layout`) | Flexbox / CSS Grid / Block layout | Active (Dioxus/Bevy/Blitz); 100% pure Rust, zero C deps. |
| `parley` | `0.13.0` | `default-features = false, features = ["std"]` | Rich text layout, bidi, line breaking, selection/caret, `harfrust` shaping | Active (Linebender); pure Rust (`harfrust 0.13`, `skrifa`, `icu4x`). |
| `fontique` | `0.13.0` | `["fontconfig-dlopen"]` | Font collection, bundled registration, fallback | Active (Linebender); `fontconfig-dlopen` activates `yeslogic-fontconfig-sys/dlopen` so `build.rs` skips `pkg-config` completely (no `libfontconfig1-dev`). |
| `swash` | `0.2.10` | `["scale", "render"]` | Unhinted greyscale A8 glyph rasterization | Active (used by `parley`/`cosmic-text`/`vello`); 100% pure Rust (`zeno`). |
| `wgpu` | `30.0.1` | `default-features = false, features = ["std", "parking_lot", "vulkan", "gles", "dx12", "wgsl"]` | Primary GPU 2D backend (Vulkan, GLES/EGL, DX12) | Active (`gfx-rs`); `ash` loads `libvulkan.so.1` via `libloading`; `khronos-egl` defaults to dynamic `libloading` (`libEGL.so.1`), NOT `static` (no `pkg-config`); `dx12` is Windows-only. |
| `tiny-skia` | `0.12.0` | default | CPU 2D fallback & deterministic offscreen raster | Active (`RazrFalcon`); 100% pure Rust, zero C deps. |
| `softbuffer` | `0.4.8` | default (`wayland`, `wayland-dlopen`, `x11`, `x11-dlopen`) | Zero-GPU CPU pixel presentation on Wayland/X11/Win32 | Active (`rust-windowing`); `wayland-sys/dlopen`, `tiny-xlib/dlopen`, `x11rb/dl-libxcb` — zero `-dev` headers. |
| `raw-window-handle` | `0.6.2` | `["std"]` | Surface handle trait (`HasWindowHandle`/`HasDisplayHandle`) | Ecosystem standard; 100% pure Rust; matches `PROJECT.md`. |
| `lyon_tessellation` | `1.0.23` | default | Path/arc/cubic Bezier fill & stroke tessellation for `wgpu` | Active (`nical/lyon`); 100% pure Rust, zero C deps. |
| `bytemuck` | `1.25.2` | `["derive"]` | Zero-copy WGSL vertex/instance/uniform buffers | Already in `~/.cargo/registry/cache`; 100% pure Rust. |
| `png` | `0.18.1` | default | Offscreen PNG encoding (`HOLM_SELFTEST`) | Already in `~/.cargo/registry/cache`; 100% pure Rust. |
| `image` | `0.25.10` | `default-features = false, features = ["png", "jpeg", "webp"]` | Album cover decode, `AiLauncher/*.png`, `ScreenViewer` JPEG frames | Already in `~/.cargo/registry/cache`; 100% pure Rust. |
| `pollster` | `0.4.0` | default | Minimal `block_on` for `wgpu` adapter/device init | Zero dependencies; 100% pure Rust. |
| `slotmap` | `1.0` | default | Generational arena for retained `UiNode` tree | 100% pure Rust, zero C deps. |
| `bitflags` | `2.13.2` | default | Dirty flags (`LAYOUT_DIRTY`, `PAINT_DIRTY`, `TRANSFORM_DIRTY`) | Already in `Cargo.lock`; 100% pure Rust. |
| `rustc-hash` | `2.1` | default | Fast non-crypto hash for glyph/path/gradient caches | Already in `Cargo.lock`; 100% pure Rust. |

### 3.2 Text Stack Comparison: `parley + fontique + swash` vs `cosmic-text`

| Criterion | `parley 0.13.0` + `fontique 0.13.0` + `swash 0.2.10` (**Primary**) | `cosmic-text 0.19.0` (**Pure-Rust Fallback Option**) |
|---|---|---|
| **Shaping & Layout** | `harfrust 0.13` + `skrifa` + `icu4x`; clean separation of `Layout<Brush>` from rasterization | `harfrust` + `skrifa`; `Buffer` + built-in `Editor` for text fields |
| **Linux System Font Discovery** | `fontique` with `fontconfig-dlopen` (`yeslogic-fontconfig-sys/dlopen` loads `libfontconfig.so.1` via `dlopen`, **zero** `libfontconfig1-dev` needed); or `default-features = false` for 0 sys-crates | `fontdb 0.24.0` (`fontconfig` feature uses `fontconfig-parser 0.5` — **100% pure Rust**, zero `yeslogic-fontconfig-sys`) |
| **Unhinted Greyscale A8 Enforcement** | Direct `ScaleContext::builder(font).size(px).hint(false).build()` + `Render::new(&[Source::Outline]).format(Format::Alpha)` | `buffer.set_hinting(Hinting::Disabled)` + `SwashCache` producing `SwashContent::Mask` |
| **Bundled vs System Font Precedence** | `font_cx.collection.register_fonts(bytes, None)` registered before queries; custom `GenericFamily` / family stack puts bundled `Inter`, `Holm Icons`, `IBM Plex Mono`, `Spectral` first | `fontdb::Database::new()` + `db.load_font_data(...)` before `db.load_system_fonts()` |
| **Text Trimming (`CharacterEllipsis`)** | Inspect `Layout::lines()` cluster/byte offsets and append `'…'` cleanly | Requires custom width-binary-search wrapper over `Buffer` |
| **Verdict** | **Recommended** for exact `swash` A8 unhinted control, rich inline spans, and `parley` cluster hit-testing. If M4-B prefers zero `yeslogic-fontconfig-sys` even in `dlopen` mode, either disable `fontique`'s `system` feature + use `fontdb 0.24` to supply system fallback blobs, or swap `TextEngine` internals to `cosmic-text 0.19.0` without changing `holm-ui`'s public API. | Strong zero-sys alternative; keep `TextEngine` encapsulated behind `crates/holm-ui/src/text.rs`. |

### 3.3 Bundled Font Registration & Inter Asset Plan
1. **Embedded via `include_bytes!`** in `crates/holm-ui/src/fonts.rs`:
   - `HolmIcons.ttf` (copied/referenced from `Holm.App/Assets/HolmIcons.ttf`, 91 glyphs `U+E701..=U+EF3C`) → family `"Holm Icons"`.
   - `IBMPlexMono-{Regular,SemiBold}.ttf` (`Holm.App/Assets/IBMPlexMono/`) → family `"IBM Plex Mono"`.
   - `Spectral-{Regular,SemiBold}.ttf` (`Holm.App/Assets/Spectral/`) → family `"Spectral"`.
   - `Inter-{Thin,Light,Regular,Medium,SemiBold,Bold}.ttf` → **Action for M4-B**: download/extract official OFL-1.1 Inter TTFs matching `Avalonia.Fonts.Inter 12.1.6` into `crates/holm-ui/assets/Inter/` (plus `OFL.txt`) and embed them → family `"Inter"`.
2. **Design font mapping (`Look::font_for(&Design)` matching `Look.cs:58-65`)**:
   - `"plex"` → `["IBM Plex Mono", "Inter"]`
   - `"spectral"` → `["Spectral", "Inter"]`
   - `"mono"` → `["Cascadia Mono", "Consolas", "Menlo", "DejaVu Sans Mono", "Liberation Mono", "IBM Plex Mono"]` (note: bundled `IBM Plex Mono` guarantees deterministic headless fallback if no system monospace font is installed!)
   - `"serif"` → `["Georgia", "Cambria", "DejaVu Serif", "Liberation Serif", "Spectral"]`
   - `_` (`"sans"`) → `["Inter"]`
3. **Cross-OS Identical Rasterization Rules**:
   - `hint = false`, `Format::Alpha` (8-bit greyscale coverage, never subpixel RGB).
   - Subpixel glyph positioning: quantize horizontal glyph placement to `1/4` px (`0.0, 0.25, 0.5, 0.75`) in the glyph atlas key `(FontId, GlyphId, size_quarter_px, x_quarter)` and place baselines unaligned (`BaselinePixelAlignment.Unaligned` per `Fonts.cs:30`).

---

## 4. Deliverable 2: Retained 2D Scene Tree & `taffy` Layout Design

### 4.1 Node Representation (`crates/holm-ui/src/scene.rs`)
```rust
slotmap::new_key_type! { pub struct NodeId; }

bitflags::bitflags! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DirtyFlags: u8 {
        const LAYOUT    = 0b001; // Re-run taffy & text measure; bubbles to layout root
        const PAINT     = 0b010; // Re-emit DisplayCommands for subtree
        const TRANSFORM = 0b100; // Update render transform / opacity only (no taffy, no glyph reshape)
    }
}

pub struct UiNode {
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub visible: bool,
    pub hit_test_visible: bool,
    pub focusable: bool,
    pub cursor: CursorKind,
    pub style: taffy::Style,
    pub taffy_node: taffy::NodeId,
    pub layout: LayoutRect,          // Final arranged rect in parent-local & window-local coords
    pub transform: NodeTransform,    // scale (x,y), translate (x,y), skew_x_deg, origin (rel 0..1), opacity
    pub clip_to_bounds: bool,
    pub custom_clip: Option<ClipShape>,
    pub kind: NodeKind,
    pub dirty: DirtyFlags,
    pub handlers: EventHandlers,     // pointer enter/exit/down/move/up, wheel, key, focus
}

pub enum NodeKind {
    Container { bg: Option<Brush>, border: Option<BorderStyle>, radii: [f32; 4], shadow: Option<BoxShadow> },
    Text(TextNodeData),              // cached parley::Layout + DotMatrix override flag
    Icon { codepoint: char, size: f32, color: Color },
    Image(ImageNodeData),            // TextureId / GifPlayerHandle / ScreenFrame, Stretch, Filter
    Vector(VectorNodeData),          // PathData + fill + stroke
    ScrollView(ScrollData),          // offset (x,y), extent (w,h), bar visibility
    TextInput(TextInputState),       // single/multiline editor, watermark, caret blink
    Custom(Box<dyn CustomControl>),  // BatteryGlyph, MiniSlider, PrismGlass, AeroScenery, DesignDetail, VerityFace, UsageRing
}
```

### 4.2 `taffy` Integration & Layout Pass
1. `TaffyTree<NodeId>` lives alongside `SlotMap<NodeId, UiNode>`. Each `UiNode` owns a `taffy::NodeId` storing `NodeId` as context for leaf measurement (`Text`, `Icon`, `CustomControl::measure`, `Image`).
2. **Zero-cost hidden subtrees**: When `node.visible == false`, set `taffy_style.display = taffy::Display::None` (matching Avalonia's `IsVisible = false`, ensuring `NotchWindow.SelfTest.cs:44` invariant: closed notch does not lay out `_expandedView`).
3. **Dirty propagation**:
   - Mutating `style`, `text`, `visible`, or adding/removing children sets `LAYOUT | PAINT` and marks `taffy.mark_dirty(taffy_node)`.
   - Hover/press color or `MiniSlider.Value` changes set `PAINT` only (zero `taffy` work).
   - `ScaleTransform` / `TranslateTransform` / `SkewTransform` / `Opacity` animations (`Unfold`, `PulseElement`, `RollClock`, `NotchScale`, `_dragSkew`, `SettingsWindow.Jelly`) set `TRANSFORM` only.
4. **Dirty-pass execution**:
   - If root has `LAYOUT`: run `taffy.compute_layout_with_measure(root_taffy, available, measure_fn)` and write resolved `(x, y, width, height)` into each `UiNode.layout`.
   - If any node has `PAINT` or `TRANSFORM`: regenerate `DisplayList` (or update per-layer transform slots).

### 4.3 Event Hit-Testing
- Reverse paint-order DFS from `root`:
  1. Skip if `!visible || !hit_test_visible`.
  2. Transform pointer `(px, py)` by inverse `NodeTransform`; reject if outside `custom_clip` or `clip_to_bounds`.
  3. Recurse children in reverse order (`children.iter().rev()`); first hit wins unless `handlers.transparent_to_hit`.
  4. Support pointer capture (`captured_node: Option<NodeId>`) for `MiniSlider` dragging (`MiniSlider.cs:76-106`), `PositionDrag` (`NotchWindow.Position.cs:45-93`), and scrollbar thumbs.
  5. Diff `hovered_path` vs previous frame's `hovered_path` to fire `PointerExited` / `PointerEntered` cleanly (`_island.IsPointerOver`, `SetHoverBoost`).

### 4.4 Idle-CPU = 0 & 6-Spring `NotchWindow` Integration
- `MotionScheduler` tracks:
  - `active_springs`: 6 `SpringValue`s in `NotchWindow` (`w`, `h`, `r`, `ear`, `scale`, `drag_lean`) + 2 in `SettingsWindow` (`jelly_lean`, `jelly_squash`).
  - `active_tweens`: `HashMap<(NodeId, TweenProp), Tween>` (`opacity`, `scale`, `translate_y`, `roll`).
  - `active_timers`: `NextDeadline` min-heap (`_minute`, `_live`, `_eqTimer`, `VerityFace` blink/hop/yawn, `GifPlayer` frame delay — each stopped when its view is hidden).
- **Idle-CPU = 0 invariant**:
  - When `active_springs.iter().all(|s| s.is_settled()) && active_tweens.is_empty()` and no continuous frame animation (`_eqRunning`, `VerityFace::needs_frames`, `GifPlayer::visible_and_active`), `UiEngine` drops its `NotchWindowPlatform::begin_animation_timing()` lease and does **not** request another animation frame. The event loop blocks in OS wait (`epoll`/`wl_display`/Win32 `MsgWaitForMultipleObjects`) until the next pointer event, OS timer deadline, or `UiDispatcher` wakeup.
- **6-Spring `NotchWindow` Geometry & Even-Pixel Snap**:
  - `StepShape(dt)` steps all 6 `holm_core::SpringValue`s (`dt` clamped to `0.001..=0.05` s).
  - Applies `NotchPlacement::fit_scale`, `NeededWindowHeight(h, scale) = ceil(max(h, 1) * max(scale, 0.1) * 1.15) + 2`, `FitWindowWidth` (`1.12` overshoot headroom).
  - Even-pixel width snap (`NotchWindow.cs:629`): `w = ((w * dpr / 2.0 - 1e-9).ceil() * 2.0) / dpr` so left/right edges and centered `_expandedView` never jitter 1 px between frames (`CheckOpeningContentSteady`).
  - Once all 6 springs return `settled == true`, `OnShapeSettled()` shrinks `HitRect` to resting bounds without resizing the OS window (`CheckWideSpringFrameAsync`), then stops motion.

---

## 5. Deliverable 3: Shared `DisplayList` / `DisplayCommand` IR

Defined in `crates/holm-ui/src/display_list.rs` and consumed identically by `WgpuRenderer` and `CpuRenderer`:

```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color32(pub u32); // 0xAARRGGBB (matches holm_core::Design)

#[derive(Clone, Copy, Debug)]
pub struct GradientStop { pub offset: f32, pub color: Color32 }

#[derive(Clone, Debug)]
pub enum Brush {
    Solid(Color32),
    LinearGradient { start: [f32; 2], end: [f32; 2], stops: Vec<GradientStop> }, // start/end in shape-local 0..1 normalized coords
    RadialGradient { center: [f32; 2], origin: [f32; 2], radius: [f32; 2], stops: Vec<GradientStop> },
    ConicGradient  { center: [f32; 2], angle_deg: f32, stops: Vec<GradientStop> }, // Aurora notch fill
    PatternTile    { key: PatternKey, width: f32, height: f32 }, // Blueprint 32x32 grid, DotMatrix 6x6 dot grid
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxShadow {
    pub offset: [f32; 2],
    pub blur_radius: f32,   // 0.0 = hard shadow (Brutalist/SignalBox/Pocket)
    pub spread: f32,
    pub color: Color32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine2D { pub m: [f32; 6] } // [a, b, c, d, tx, ty]

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClipShape {
    Rect(Rect),
    RoundedRect { rect: Rect, radii: [f32; 4] },
    /// Concave top shoulders (radius `ear` <= MaxEar=10) + rounded bottom corners (radius `r`).
    NotchOutline { x: f32, y: f32, w: f32, h: f32, r: f32, ear: f32 },
}

#[derive(Clone, Debug)]
pub enum PathSegment {
    MoveTo([f32; 2]),
    LineTo([f32; 2]),
    QuadTo([f32; 2], [f32; 2]),
    CubicTo([f32; 2], [f32; 2], [f32; 2]),
    ArcTo { rx: f32, ry: f32, x_rot_deg: f32, large_arc: bool, sweep_cw: bool, end: [f32; 2] },
    Close,
}

#[derive(Clone, Debug)]
pub struct VectorPath {
    pub id: u64, // stable hash for GPU tessellation cache
    pub segments: Vec<PathSegment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureFilter { Linear, Nearest } // Nearest for ColorPicker 10x loupe & 24x24 pixel art if needed

#[derive(Clone, Copy, Debug)]
pub struct PositionedGlyph {
    pub glyph_key: GlyphCacheKey, // (font_id, glyph_id, size_q4, subpixel_x_q2)
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug)]
pub enum DisplayCommand {
    PushClip(ClipShape),
    PopClip,
    PushLayer { opacity: f32, transform: Affine2D },
    PopLayer,
    FillRoundedRect {
        rect: Rect,
        radii: [f32; 4],
        brush: Brush,
        shadow: Option<BoxShadow>,
    },
    StrokeRoundedRect {
        rect: Rect,
        radii: [f32; 4],
        brush: Brush,
        width: f32,
    },
    FillPath {
        path: VectorPath,
        brush: Brush,
        even_odd: bool,
    },
    StrokePath {
        path: VectorPath,
        brush: Brush,
        width: f32,
        cap: LineCap,
        join: LineJoin,
        glow: Option<(Color32, f32)>, // Neon edge glow (blur_radius = 10)
    },
    DrawTexturedQuad {
        dst: Rect,
        uv: Rect, // normalized 0..1
        texture: TextureId,
        tint: Color32, // white = untinted
        filter: TextureFilter,
        radii: [f32; 4],
    },
    DrawGlyphRun {
        color: Color32,
        glyphs: Vec<PositionedGlyph>,
    },
}

pub struct DisplayList {
    pub commands: Vec<DisplayCommand>,
}
```

### 5.1 Notch Concave Ear Outline Construction (`ClipShape::NotchOutline`)
Matching `NotchWindow.cs:649-663` (`left = x`, `right = x + w`, shoulders `[left - ear, left]` and `[right, right + ear]`):
1. `MoveTo(left - ear, y)` → `LineTo(right + ear, y)`
2. If `ear > 0`: `ArcTo(rx=ear, ry=ear, sweep_cw=false, end=(right, y + ear))` (concave top-right shoulder)
3. `LineTo(right, y + h - r)`
4. If `r > 0`: `ArcTo(rx=r, ry=r, sweep_cw=true, end=(right - r, y + h))` (bottom-right)
5. `LineTo(left + r, y + h)`
6. If `r > 0`: `ArcTo(rx=r, ry=r, sweep_cw=true, end=(left, y + h - r))` (bottom-left)
7. `LineTo(left, y + ear)`
8. If `ear > 0`: `ArcTo(rx=ear, ry=ear, sweep_cw=false, end=(left - ear, y))` (concave top-left shoulder)
9. `Close`

Both `WgpuRenderer` (tessellated AA mask/stencil + path stroke) and `CpuRenderer` (`tiny_skia::PathBuilder` + `Mask::from_path`) execute this exact sequence.

---

## 6. Deliverable 4: WGSL Shader & `wgpu` Pipeline Design + CPU Fallback

### 6.1 Adapter Selection Policy (`RenderBackend`)
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderBackend {
    AutoGpuWithCpuFallback,
    ForceCpu,
}
```
1. **Env resolution**:
   - If `HOLM_CPU == "1"` or `HOLM_SELFTEST` is non-empty (unless `HOLM_GPU == "1"`): select `ForceCpu` (deterministic CPU raster for headless CI/Xvfb & zero GPU overhead).
   - Otherwise: `AutoGpuWithCpuFallback`.
2. **Hardware-only adapter probe (avoiding Lavapipe/llvmpipe ~290 MB trap)**:
   - Create `wgpu::Instance` with `Backends::VULKAN | Backends::DX12 | Backends::GL`.
   - Call `pollster::block_on(instance.enumerate_adapters(backends))` (do NOT call bare `request_adapter` without filtering, because Mesa Lavapipe/llvmpipe can satisfy a surface adapter on headless Linux!).
   - Reject any adapter where:
     - `info.device_type == wgpu::DeviceType::Cpu`, OR
     - `let desc = format!("{} {}", info.name, info.driver).to_ascii_lowercase();` contains any of `["llvmpipe", "lavapipe", "softpipe", "swrast", "swiftshader", "basic render", "warp"]`, OR
     - `!adapter.is_surface_supported(&probe_surface)` (for live windowed mode).
   - Rank remaining adapters: `DiscreteGpu` / `IntegratedGpu` > `VirtualGpu` > `Other` (with `Vulkan`/`Dx12` preferred over `Gl`).
   - If no hardware adapter passes or `request_device` fails, log via `tracing::warn!` and seamlessly instantiate `CpuRenderer` (`tiny-skia` + `softbuffer`).
3. **Color-space parity**:
   - Configure swapchain / offscreen render targets with non-sRGB `Rgba8Unorm` / `Bgra8Unorm` (straight sRGB math in shaders matching `tiny-skia` premultiplied RGBA8888 compositing, avoiding 2.2-gamma shift discrepancies in `compare.py`).

### 6.2 WGSL Pipelines (4 Core Pipelines)
1. **Pipeline A — Instanced SDF Rounded Rect / Gradient / Border / Shadow (`sdf_rect.wgsl`)**:
   - Vertex shader: expands 1 quad (`6` indices / `4` vertices) per `RectInstance` expanded by `shadow_blur + abs(shadow_offset) + 1.5` px.
   - Instance buffer fields (`#[repr(C)]`, `bytemuck::Pod`):
     - `bounds: vec4<f32>` `(x, y, w, h)`, `radii: vec4<f32>` `(tl, tr, br, bl)`
     - `transform_row0: vec4<f32>`, `transform_row1: vec4<f32>` (2×3 affine + clip bounds)
     - `border_width: f32`, `shadow_blur: f32`, `shadow_offset: vec2<f32>`, `shadow_color: vec4<f32>`
     - `border_color: vec4<f32>`, `brush_kind: u32` (`0=Solid, 1=Linear, 2=Radial, 3=Conic`), `stop_count: u32`
     - `grad_p0: vec2<f32>`, `grad_p1: vec2<f32>` (`start/end` or `center/radius` or `center/(angle,0)`), `stops: array<vec4<f32>, 6>` (RGB + offset; alpha packed or separate `vec4` array for full 6-stop `PrismGlass`/`Aurora`/`Aero` gradients).
   - Fragment shader:
     - Analytic `sdRoundedBox(p - center, half_size, radii)` (Inigo Quilez per-quadrant radius).
     - Anti-aliased coverage `alpha = clamp(0.5 - dist / fwidth(dist), 0.0, 1.0)` (or `smoothstep(0.5, -0.5, dist)` in physical pixels).
     - Shadow: analytic Gaussian erf approximation over `sdRoundedBox` for soft shadow (`LensShadow`), or hard offset box (`shadow_blur == 0.0`) for `Brutalist`/`SignalBox`/`Pocket`.
     - Gradient evaluation in local UV `(0..1, 0..1)` for `Linear`, `Radial`, and `Conic` (`atan2(uv.y - c.y, uv.x - c.x)` shifted to clockwise-from-top matching Avalonia `ConicGradientBrush` angle `200°` in `Look.cs:84`).
     - Premultiplied alpha output (`vec4<f32>(rgb * a, a)`).

2. **Pipeline B — Textured Quad & A8 Glyph Atlas (`quad_atlas.wgsl`)**:
   - Handles both `Rgba8Unorm` textures (album art, `CoverMath` 24×24 backdrop, `GifPlayer` frame, `ScreenViewer` frame, `ColorPicker` loupe with `Filter::Nearest`, `DesignDetail`/`DotMatrix` repeating `AddressMode::Repeat` pattern tile) and `R8Unorm` A8 glyph atlas (`mode = 1`: sample `.r` coverage, multiply by `tint.rgb * tint.a`, output premultiplied).
   - Includes optional SDF rounded-rect clip in fragment shader (`radii`) so `_compactArt` (radius 3/5) and `_bigArt` (radius 4/12) clip cleanly in a single draw call without stencil switches!

3. **Pipeline C — Pre-Tessellated AA Vector Paths (`vector_path.wgsl`)**:
   - Uses `lyon_tessellation` (`FillTessellator` & `StrokeTessellator`, cached by `VectorPath.id` + `(w, h, r, ear)` key) to upload `(position: vec2<f32>, uv_local: vec2<f32>)` vertices.
   - Rendered into a `4× MSAA` color/stencil attachment (or analytic 1px edge-extrusion triangles when MSAA is unavailable on minimal GLES) and resolved, giving crisp curves for `NotchOutline` clip (via stencil mask or `R8Unorm` clip mask pass), `PrismGlass` 4-layer rim + pointer light, `UsageRing` arcs, `AeroScenery` cubic hills, `PlayGeo`/`PauseGeo`/`NextGeo`/`PrevGeo`, and `VerityFace` expressions.

4. **Pipeline D — Neon Glow / Separable Blur (`blur.wgsl`)**:
   - Only instantiated if `Look::current().glow` (`neon` design, `BlurRadius = 10`) is active; renders `_edge` path to a half-res offscreen `Rgba8Unorm` texture and runs 2-pass separable 1D Gaussian horizontal/vertical before compositing behind the notch edge.

### 6.3 `tiny-skia` + `softbuffer` CPU Fallback & `render_offscreen_png`
1. **`CpuRenderer`**:
   - Allocates a reusable `tiny_skia::Pixmap` sized `(phys_w, phys_h)` (resized only on window growth/DPR change).
   - Clears to transparent (`Color::TRANSPARENT`) — matching `NotchWindow.SelfTest.cs:520-527` (`PART_TransparencyFallback` hidden).
   - Executes `DisplayCommand` sequentially using `tiny_skia::Paint`, `LinearGradient`/`RadialGradient` (plus custom per-pixel shader / scanline evaluator for `ConicGradient` in `Aurora` since `tiny-skia` lacks native `ConicGradient` — easy 20-line `Shader` or small pre-rendered `Pixmap`!), `Mask` stack for `ClipShape` (`NotchOutline` / `RoundedRect`), `PixmapPaint` for textures (`Nearest` or `Bilinear`), and glyph blitting from the shared `swash` A8 `GlyphAtlas` cache.
2. **Presentation via `softbuffer`**:
   - For opaque/borderless windows or compositor-transparent X11/Wayland/Win32 windows: pack `pixmap.data()` (premultiplied RGBA) into `softbuffer::Buffer` (`0xAARRGGBB` `u32` on little-endian / platform format; note Wayland `wl_shm` `ARGB8888` expects premultiplied ARGB `u32`).
   - Note on `softbuffer` transparency on Linux X11/Wayland: verify in M4-B whether `softbuffer` sets an ARGB visual on X11 or opaque `XRGB8888`; on Wayland `wl_shm` supports `ARGB8888` natively (`wl_surface`), and on X11 `holm-platform-linux` creates the 32-bit `ARGB` visual window (`VisualId`) that `softbuffer` attaches to, or falls back to `x11rb::put_image` on the 32-bit `GC` if `softbuffer` forces `XRGB`! (Flagged in Caveats for M4-B verification.)
3. **Deterministic Offscreen PNG (`render_offscreen_png(width, height, scale) -> Vec<u8>`)**:
   - Always runs on `CpuRenderer` (or GPU readback if `HOLM_GPU=1` + `ForceGpu` requested) at `scale = 2.0` for `HOLM_SELFTEST`.
   - Unpremultiplies `tiny_skia`'s premultiplied RGBA bytes (`r = round(r_p * 255 / a)`) into straight RGBA8888 (preserving `0,0,0,0` for `a == 0` so `Corners()` in `NotchWindow.SelfTest.cs:457` and `compare.py:23` match cleanly) and encodes via `png::Encoder` (`ColorType::Rgba`, `BitDepth::Eight`).

---

## 7. Deliverable 5: Multi-Surface Window Hosting & `holm-platform` Alignment

### 7.1 `UiEngine` Surface Architecture (`crates/holm-ui/src/engine.rs`)
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SurfaceRole {
    OverlayNotch,       // NotchWindow (BaseWidth=560, click-through hit regions, no focus until typing)
    HubWindow,          // SettingsWindow (980x740, borderless, optional Glass blur, rounded region, Jelly wobble)
    ColorPickerOverlay, // ColorPickerWindow (fullscreen per-display, exclusive keyboard Esc/Enter/Arrows)
    StreamViewer,       // StreamViewerWindow (1100x700 resizable, min 420x280, F11 fullscreen)
    StreamBadge,        // StreamBadge (topmost non-activating pill, hide_from_capture=true)
}
```
- **Contract with `holm-platform` (`PROJECT.md:107-117`)**:
  - `holm-platform` creates the native OS window and returns a `PlatformWindow` implementing `raw_window_handle::{HasWindowHandle, HasDisplayHandle}` (`raw-window-handle 0.6`).
  - `UiEngine::attach_surface(role: SurfaceRole, window: Arc<dyn PlatformWindow>, scale: f64)` wraps the handle in either `wgpu::Surface` (`create_surface_unsafe` / `SurfaceTarget::from(window.clone())`) or `softbuffer::Surface::new(&window, &window)`.
  - `NotchWindowPlatform` methods map cleanly:
    - `make_overlay(window)` → called on `OverlayNotch` & `StreamBadge` attach.
    - `set_hit_regions(window, &[HitRect])` → called by `NotchWindow` layout/motion controller whenever notch + AI wings + Verity bounds change or settle.
    - `set_keyboard(window, take: bool)` → called when a `TextInput` node inside `OverlayNotch` gains/loses focus (`BeginTyping`/`EndTyping`).
    - `set_rounded_window_region(window, radius)` → called on `HubWindow` resize/init (`SettingsWindow.cs:197`).
    - `keep_on_top(window)` / `trim_memory()` / `begin_animation_timing()` → driven by `MotionScheduler` and idle trim timer.
  - `ScreenPlatform::hide_from_capture(window, true)` → called on `StreamBadge` (and `OverlayNotch` during screen streaming) so live streams never capture the badge (`StreamWindows.cs:168`).
  - `UiDispatcher` → wraps an MPSC channel + platform event-loop waker (`wl_display` wakeup pipe / X11 client message / Win32 `PostMessageW`) so `MediaService`, `AudioPlatform`, `GifPlayer`, and Tokio background tasks wake `UiEngine` immediately with zero polling.

---

## 8. Caveats
1. **Inter Font Vendoring**: `Inter-*.ttf` files do not exist anywhere in the repo or on this host (`Avalonia.Fonts.Inter` was a NuGet package). M4-B must vendor the 6 weights (`Thin, Light, Regular, Medium, SemiBold, Bold`) from `rsms/inter` or `Avalonia.Fonts.Inter` (OFL-1.1) into `crates/holm-ui/assets/Inter/`.
2. **`softbuffer` 32-bit ARGB Transparency on X11**: `softbuffer` 0.4.8 on X11 historically used `XRGB8888` (`24`-bit or `32`-bit opaque alpha) when creating its `GC` unless the window itself has a `32`-bit ARGB visual, or may zero/ignore alpha on X11 compositors. M4-B must verify `softbuffer` alpha-channel preservation on X11/XWayland + Wayland `wl_shm` for `OverlayNotch`; if `softbuffer` strips alpha on X11, `CpuRenderer` can submit the `tiny-skia` `Pixmap` directly via `x11rb::protocol::xproto::put_image` to the 32-bit `ARGB` visual window on X11 while using `softbuffer` on Wayland/Win32.
3. **`fontique` `fontconfig-dlopen` vs `cosmic-text` `fontdb`**: `fontique 0.13.0` with `fontconfig-dlopen` still compiles the `yeslogic-fontconfig-sys` Rust crate (bypassing `pkg-config` via `dlopen` feature). If `cargo` audit / policy prefers zero `-sys` crates even in `dlopen` mode, `crates/holm-ui/src/text.rs` can swap cleanly to `cosmic-text 0.19.0` (which uses pure-Rust `fontconfig-parser`).
4. **M1 Crate Stability**: `crates/holm-core` is actively being implemented by M1; `crates/holm-platform` is still a stub (`M3` Phase A). Exact Rust method names on `PlatformServices` / `PlatformWindow` should be aligned with M3's finalized `crates/holm-platform` trait definitions before M4-B implementation.

---

## 9. Conclusion
`holm-ui` is fully specified with zero Linux `-dev` C header dependencies and zero deprecated crates:
- **Layout & Tree**: `slotmap`-indexed `UiNode` tree with `LAYOUT`/`PAINT`/`TRANSFORM` dirty flags, `taffy 0.16.0` layout, `6`-spring `NotchWindow` motion, and `0%` idle CPU (`begin_animation_timing` dropped on settle).
- **Text & Icons**: `parley 0.13.0` + `fontique 0.13.0` (`fontconfig-dlopen`) + `swash 0.2.10` (or `cosmic-text 0.19.0`) enforcing unhinted greyscale `Format::Alpha` over vendored `Inter`, `HolmIcons.ttf` (91 glyphs), `IBMPlexMono`, and `Spectral`.
- **Dual Renderer**: Shared `DisplayList` IR driving `wgpu 30.0.1` (3 core WGSL pipelines + optional Neon blur, rejecting `DeviceType::Cpu`/Lavapipe/llvmpipe) and `tiny-skia 0.12.0` + `softbuffer 0.4.8` CPU fallback with deterministic 2× `render_offscreen_png` matching `tools/selftest/compare.py`.
- **Multi-Surface Hosting**: All 5 windows (`OverlayNotch`, `HubWindow`, `ColorPickerOverlay`, `StreamViewer`, `StreamBadge`) bound via `raw-window-handle 0.6.2` and `holm-platform` contracts.

---

## 10. Verification Method
Once M1/M3 gates clear and M4-B implements `crates/holm-ui`:
1. **Build & Zero-`-dev`-Header Proof** (on this Linux host without `libwayland-dev`/`libx11-dev`/`libfontconfig1-dev`/`libvulkan-dev`):
   - `cargo build -p holm-ui` and `cargo tree -p holm-ui | grep -E '(-sys|pkg-config)'` (verify no link-time C `-sys` crates; only `dlopen`-flagged `yeslogic-fontconfig-sys` if `fontique` is used).
2. **Unit & Headless SelfTest Parity**:
   - `cargo test -p holm-ui` (verifying `DisplayList` invariants, `CpuRenderer` conic/SDF/clip parity, unhinted A8 glyph coverage, 0-tick idle-CPU settlement, `RenderBackend` software-adapter rejection).
   - Generate `closed.png` / `open.png` at 2× via `render_offscreen_png` and run `python3 tools/selftest/compare.py <dir> <out>` against C# Linux/Windows baselines (exit code 0, `< 1%` diff at threshold `24`).
3. **Invalidation Conditions**:
   - Any `cargo build` failure due to missing `-dev` headers invalidates the feature flags in Deliverable 1.
   - Any `compare.py` failure (`> 1%` pixel diff) invalidates the gamma/sRGB or unhinted glyph alignment rules in Sections 3.3 and 6.1.
