# Handoff Report: Milestone M4 (`holm-ui` Item 20 & `DisplayCommand` Requirements)

**Summary:** Inspected all theme (`Look`, `HubTheme`, `Design`), `MediaService` / `CoverMath`, `Gifs.cs`, and procedural control implementations across `Holm.App` and `Holm.Core` (plus `crates/holm-core`). `holm-core` already provides exact parity for `Design`/`Designs` and `CoverMath`; `holm-ui` requires a complete `Theme`/`HubTheme` resolver, `MediaService` async pipeline, `GifPlayer` surface adapter over `holm-gif`, and a shared `DisplayCommand` IR supporting gradients (vertical/diagonal/linear/radial/conic), per-corner rounded rectangles, paths with cubic/quadratic Beziers and elliptical arcs, repeating tile patterns, affine transforms, clips, group opacity, drop/glow shadows, and image/texture blits.

---

## 1. Observation

### 1.1 Theme & Design Sources
- `Holm.Core/Design.cs:15-418` and `crates/holm-core/src/design.rs:11-1387`: Define `Design` (24 built-in themes: `classic`, `instrument`, `frosted`, `neon`, `paper`, `terminal`, `brutalist`, `aurora`, `liquid`, `material`, `mica`, `dotmatrix`, `hardware`, `aero`, `retro98`, `pocket`, `album`, `blueprint`, `matcha`, `kiln`, `nocturne`, `signalbox`, `marginnotes`, `commanddeck`), JSONC custom theme parser (`MaxFileBytes = 65536`, `MaxDepth = 8`, contrast check `Contrast(Ink, Panel) >= 2.5`), and computed helpers (`CardColor`, `CardStrongColor`, `HoverColor`, `SelectedColor`, `LineColor`, `WindowEdgeColor`, `DimColor`, `FaintColor`, `ToggleColor`, `IsDark`).
- `Holm.App/Look.cs:12-89`: Exposes static `Current` (`Designs.Current(AppSettings)`), `Instrument`, `Aero` (`Id == "aero"`), `Prism` (`Id == "liquid"`), `Pick<T>(instrument, classic)`, `Ink`, `InkA(alpha)`, `InkOn(bg)`, `Accent`, `OnAccent`, `FontFor(design)`, `Heading(text)` (`Caps ? text.ToUpperInvariant() : text`), and `NotchFill(design)`.
- `Holm.App/Fonts.cs:13-33` and `Holm.App/Holm.App.csproj:58-76`: Bundle `Inter`, `HolmIcons.ttf` (`Holm Icons`), `IBMPlexMono-{Regular,SemiBold}.ttf`, `Spectral-{Regular,SemiBold}.ttf`. `ApplyRendering` configures `TextRenderingMode.Antialias`, `TextHintingMode.None`, `BaselinePixelAlignment.Unaligned`, `EdgeMode.Antialias`.
- `Holm.App/HubTheme.cs:13-139`: Resolves Hub tokens (`Panel`, `Sidebar`, `Edge`, `Card`, `CardStrong`, `Hover`, `Selected`, `Line`, `Dim`, `Faint`, `Accent`, `Green`, `Red`, `Gold`, `ActionFill`, `ActionSurface`, `OnAccent`, `Raised`, `Round(classic)`), and factory builders (`IconTile`, `Face`, `Caption`, `Action`, `Field`, `Scroller`).
- `Holm.App/SettingsWindow.cs:50-580` and `Holm.App/SettingsWindow.Jelly.cs:12-94`: Window shell (`980x740`, `232px` sidebar, `16px` margin when `!Glass`, `12px` prism inset, `BlurEffect` radius 5 behind modal dialogs, Jelly `SkewTransform` + `ScaleTransform` driven by `SpringValue`).
- `Holm.App/NotchWindow.cs:24-688`, `NotchWindow.Views.cs:19-534`, `NotchWindow.Sky.cs:16-111`, `NotchWindow.Design.cs:22-240`, `NotchWindow.Home.cs:18-199`, `NotchWindow.Tools.cs:23-160`: Apply `Look` and `HubTheme` across the notch backdrop, edge stroke (`StrokeThickness = EdgeWidth * 2`, clipped by `_backdrop.Clip`, optional `DropShadowEffect` blur radius 10 when `Glow`), cover wash crossfade, sky layer, tool buttons/bar, and design picker tiles (`132x84`).

### 1.2 `MediaService` & `CoverMath`
- `Holm.Platform/IMediaPlatform.cs:6-79`: Event-driven `Changed(bool full)` event, `StartAsync()`, `ReadAsync() -> MediaState?`, `ReadTimeline() -> MediaTimeline?`, `ReadCoverAsync() -> byte[]?`, and transport controls (`PlayPause`, `Play`, `Pause`, `Next`, `Previous`, `Seek`, `SetShuffle`, `SetRepeat`).
- `Holm.App/MediaService.cs:18-269`: `MediaInfo` extrapolation (`CurrentPosition`), `SameTimeline` (500 ms tolerance), `SameAs` exact UI equivalence, `120 ms` debounce timer (`_debounce`), atomic `_fullRefresh`, reentrancy loop (`_refreshing`/`_refreshAgain`), `LoadArt` on worker thread (`MaxArtBytes = 8 MiB`, `MaxArtSide = 8192`, `MaxArtPixels = 32_000_000`, `TargetArtWidth = 160`, `TargetArtMaxSide = 320`), generating `Art` (Premul), `Backdrop` (24×24 Opaque), `Accent`, and `BackdropShade`.
- `Holm.Core/CoverMath.cs:9-101` and `crates/holm-core/src/cover_math.rs:4-157`: Exact 24×24 3-pass separable box blur (`radius = 2`) with `1.35×` saturation boost, `ShadeFor(lum) = clamp(1 - 0.22 / max(lum, 0.01), 0.25, 0.8)`, and `Accent(px)` weighted HSV extraction.

### 1.3 Procedural Controls
Inspected all 9 files in `Holm.App/Controls/` plus 5 additional custom-rendered controls found in `Holm.App/`:
1. `Holm.App/Controls/BatteryGlyph.cs:12-50` (`25×12` battery + charging bolt)
2. `Holm.App/Controls/MiniSlider.cs:13-114` (4→7px bar + Prism lens thumb)
3. `Holm.App/Controls/NotchButton.cs:16-130` (default round, `Row`, `Pill` with press scales `0.86`, `0.98`, `0.94`)
4. `Holm.App/Controls/PrismGlass.cs:10-120` (optical rim over notch outline or rounded rects + pointer light + `DrawLens`)
5. `Holm.App/Controls/AeroScenery.cs:9-72` (sunlight ellipse, `FarHill`/`NearHill`, `NotchBubbles`/`SidebarBubbles`)
6. `Holm.App/Controls/DesignDetail.cs:10-69` (`blueprint` 32×32 drafting tile, `marginnotes` double line, `commanddeck` prompt + cursor)
7. `Holm.App/Controls/DotMatrix.cs:11-177` (`DotMatrix` 5×7 font & 6×6 dot tile; `DotTextBlock` dot-text renderer)
8. `Holm.App/Controls/VerityFace.cs:17-285` (animated yellow mascot with blink/hop/yawn/chew/pet hearts/sleep `z`)
9. `Holm.App/Controls/VerityLane.cs:19-220` + `TreatView` (roaming floor over free stretches beside buttons, drag/throw, cookie treat)
10. `Holm.App/NotchWindow.AiUsage.cs:27-120` (`UsageRing`) & `Holm.App/AiMarks.cs:15-78` (`AiMarks`)
11. `Holm.App/SettingsWindow.cs:586-646` (`ToggleSwitch`)
12. `Holm.App/NotchWindow.Updates.cs:190-220` (`UpdateBadge`)
13. `Holm.App/NotchWindow.Sky.cs:68-110` (`SkyLayer`)

### 1.4 `Gifs.cs` & `crates/holm-gif`
- `Holm.App/Gifs.cs:27-646`: `GifAnimation`, `GifInspector` (`MaxSide=2048`, `MaxFrames=1000`, `MaxWork=120_000_000`), `GifDecoder` (`MaxFrames=120`, `MaxBytes=16 MiB`, `DelayMs(ms) = max(100ms, ms)` if `<=10ms`, `RequiredFrame` canvas disposal, `Shrink` premultiplied box average), `GifCache` (`MaxDownload=10 MiB`, `KeepFiles=150`, `KeepDecoded=24`, `KeepBytes=96 MiB`, `ReleaseDecoded()`), `GifPlayer` (`MinFrameDelay = 40 ms` = 25 fps cap, `Play`, `PlayBrush`, `View`), `GifSearch` (GIPHY REST API).
- `crates/holm-gif/src/lib.rs:1`: Stub crate (to be implemented in M2).
- `Holm.App/NotchWindow.Settings.cs:151`: Calls `GifCache.ReleaseDecoded()` on `SettingsWindow.Closed`.

---

## 2. Logic Chain & Complete Specifications

### Deliverable 1: `Look` & `HubTheme` Specification

#### 1.1 Alignment with `holm-core::design`
`crates/holm-core/src/design.rs` already defines `Design` (`id`, `name`, `description`, `instrument`, `wash`, `shade`, `fill: Vec<u32>`, `fill_kind`, `edge`, `edge_width`, `glow`, `ink`, `accent`, `toggle: Option<u32>`, `panel`, `sidebar`, `card`, `card_strong`, `hover`, `selected`, `line`, `window_edge`, `dim`, `faint`, `corners`, `glass`, `shadow`, `font`, `caps`, `source`) and `Designs::current(&settings)`.
All ARGB `u32` values are `0xAARRGGBB`. Computed helpers already present on `holm_core::design::Design`:
- `card_color()` -> `card.unwrap_or(with_alpha(ink, 0x14))`
- `card_strong_color()` -> `card_strong.unwrap_or(with_alpha(ink, 0x1F))`
- `hover_color()` -> `hover.unwrap_or(with_alpha(ink, 0x10))`
- `selected_color()` -> `selected.unwrap_or(with_alpha(ink, 0x26))`
- `line_color()` -> `line.unwrap_or(with_alpha(ink, 0x14))`
- `window_edge_color()` -> `window_edge.unwrap_or(if edge != 0 { edge } else { with_alpha(ink, 0x2E) })`
- `dim_color()` -> `dim.unwrap_or(with_alpha(ink, 0x99))`
- `faint_color()` -> `faint.unwrap_or(with_alpha(ink, 0x66))`
- `toggle_color()` -> `toggle.unwrap_or(accent)`
- `is_dark()` -> `Designs::luminance(ink) > 0.5`

#### 1.2 `Look` Resolution (`holm-ui::theme::Look`)
Initialized once at startup from `Designs::current(&settings)` (immutable for process lifetime; changing design prompts restart):
- **Flags**:
  - `instrument = design.instrument`
  - `aero = design.id == "aero"`
  - `prism = design.id == "liquid"`
  - `pick(instrument_val, classic_val)`
- **Color Helpers**:
  - `ink = design.ink`
  - `ink_a(alpha: u8) = Designs::with_alpha(design.ink, alpha)`
  - `ink_on(bg: u32) -> u32`: if `Designs::contrast(bg, 0xFFFFFFFF) >= Designs::contrast(bg, 0xFF000000)` return `0xFFFFFFFF`, else `0xFF000000` (if `bg` is a non-solid gradient, fallback to `design.ink`).
  - `accent = design.accent`
  - `on_accent = Designs::on_color(design.accent)` (`0xFFFFFFFF` if `contrast(accent, white) >= 3.0`, else `0xFF0B0B0C`).
  - `dim_notch`: `if prism { design.dim_color() } else { ink_a(0xA6) }` (`NotchWindow.Views.cs:19`)
  - `faint_notch`: `if prism { design.faint_color() } else { ink_a(0x66) }` (`NotchWindow.Views.cs:20`)
  - `art_fallback = 0xFF262628`
- **Notch Fill (`Look::notch_fill(design)`)**:
  - If `design.id == "liquid"` (`prism`): `PrismGlass::notch_surface(design)` -> vertical linear gradient `(fill[0], 0.0), (fill[1], 0.20), (fill[1], 0.70), (fill[2], 1.0)`.
  - Else if `design.id == "aero"`: vertical linear gradient `(fill[0], 0.0), (fill[1], 0.32), (fill[2], 0.67), (fill[3], 1.0)`.
  - Else if `fill.len() == 1`: `Brush::Solid(fill[0])`.
  - Else stops evenly spaced `i / (len - 1)` for `i in 0..len`:
    - `"conic"` -> `ConicGradient { center: (0.5, 0.15) relative, angle_deg: 200.0, stops }`
    - `"diagonal"` -> `LinearGradient { start: (0.0, 0.0), end: (1.0, 1.0) relative, stops }`
    - `"vertical"` (default) -> `LinearGradient { start: (0.0, 0.0), end: (0.0, 1.0) relative, stops }`
- **Dynamic Cover-Art Wash (`Design.wash` / `Design.shade`)**:
  - **Notch Backdrop** (`NotchWindow.Views.cs:499-533`):
    - Active only when `design.wash == true && info.backdrop.is_some() && (info.is_playing || state == Expanded)`.
    - Two overlapping image layers (`_artLayerA`, `_artLayerB`), each containing a solid black overlay child (`#FF000000`) with opacity `info.backdrop_shade * design.shade`.
    - Image stretched with `UniformToFill` across `_backdrop` (`width + 2 * MaxEar`, `height`), clipped by the notch `StreamGeometry` outline.
    - When `animations == true`: incoming cover swaps front/back layers (`z_index` 2 over 1) and animates front layer opacity `0 -> 1` over `700 ms` with `SineEaseOut` (`sin(t * PI / 2)`), then resets back layer opacity to `0`. Clearing fades both layers to `0` over `500 ms` linear.
  - **Dynamic Accent** (`NotchWindow.Views.cs:355-358, 425`):
    - `media_accent = if design.wash { info.accent } else { design.accent }`.
    - Applied to: 4 equalizer bars (`_bars`), progress slider (`_progress.fill`), active shuffle/repeat icons (`_shuffleIcon`/`_repeatIcon`), and volume slider (`_volSlider.fill` gets `accent` only when `!design.wash`; volume peek/expanded indicator gets `info?.is_playing ? _progress.fill : Look.ink`).
  - **Sky Layer** (`NotchWindow.Sky.cs:31-53`):
    - Visible only when `settings.sky_colors && design.wash && state == Expanded && !media_shown`.
    - Crossfades opacity `0 <-> 1` over `520 ms` (60 ms delay) in / `160 ms` out (`CubicEaseOut`).
- **Typography & Text Rendering**:
  - `font`:
    - `"sans"` (default) -> `Inter` (bundled)
    - `"mono"` -> `"Cascadia Mono, Consolas, Menlo, DejaVu Sans Mono, Liberation Mono, monospace"`
    - `"serif"` -> `"Georgia, Cambria, DejaVu Serif, Liberation Serif, serif"`
    - `"plex"` -> `IBMPlexMono` (`IBMPlexMono-Regular.ttf`, `IBMPlexMono-SemiBold.ttf`)
    - `"spectral"` -> `Spectral` (`Spectral-Regular.ttf`, `Spectral-SemiBold.ttf`)
  - `Icons` -> `HolmIcons.ttf` (`Holm Icons`)
  - `Heading(text)` -> `if design.caps { text.to_uppercase() } else { text }`
  - Rasterization: unhinted greyscale antialiasing, unaligned baseline glyph placement (`TextHintingMode::None`, `Antialias`, no subpixel RGB fringing).

#### 1.3 `Classic` vs `Instrument` Layout Differences
| Aspect | `Classic` (`instrument == false`) | `Instrument` (`instrument == true`) | Source |
|---|---|---|---|
| Tool bar items | `32×32` icon buttons (`14px` icon, `margin: 2,0`) | Word labels (`Look.Heading(word)`, `10px` if `Caps` else `11px`, `height: 28`, `pad: 4,0`, `margin: 1,0`) | `NotchWindow.Tools.cs:86-94` |
| Tool bar alignment | Centered (`col_span: 3`, `margin: 36,0,36,0`) | Right-aligned (`col: 1`, `margin: 8,0,4,0`) | `NotchWindow.Tools.cs:31-32,156` |
| Closed Badge width | `170 px` | `110 px` (count only, no app logos unless update installing) | `NotchWindow.cs:346`, `Messages.cs:259` |
| `NotchButton` round | `radius = 22` | `radius = 4` | `NotchButton.cs:40` |
| `NotchButton::Row` | `rest = InkA(0x14)`, `hover = InkA(0x24)`, `pressed = InkA(0x33)`, `radius = 14`, `border = 0`, `pad = (10,8,12,8)` | `rest = Transparent`, `hover = InkA(0x0D)`, `pressed = InkA(0x1A)`, `radius = 0`, `top_border = 1px InkA(0x26)`, `pad = (2,9,4,9)` | `NotchButton.cs:23-24,49-59` |
| `NotchButton::Pill` | `rest = InkA(0x2E)`, `border = 0`, `radius = 13` | `rest = Transparent`, `border = 1px InkA(0x4D)`, `radius = 3` | `NotchButton.cs:25-26,65-70` |
| `SettingsWindow` page subtitle | Visible (`13px Dim`) | Hidden | `SettingsWindow.cs:66` |
| `SettingsWindow` group card | `Card` bg, `CornerRadius(Round(12))`, `1px` `Line` divider with `left_margin = 58` (between rows only) | No card bg, full-width `1px` `Line` hairlines above every row | `SettingsWindow.cs:443-451` |
| `SettingsWindow` row icon tile | `30×30` `IconTile` (`right_margin = 14`), row pad `(14,10,16,10)`, hover `CornerRadius(Round(12))` on first/last | No `IconTile`, row pad `(2,11,4,11)`, square hover fill | `SettingsWindow.cs:463-471` |
| `ToggleSwitch` | `40×24` pill (`radius = 12`, `10px`-radius white knob) | `32×18` square outline (`1.5px` stroke, `radius = 2`, `11×11` square knob) | `SettingsWindow.cs:612-645` |
| `SkyLayer` greeting | Visible (`12px SemiBold`) | Hidden | `NotchWindow.Sky.cs:20` |
| `NotchTextBox` | `fill = InkA(0x14)`, `border = #1FFFFFFF`, `focused = #990A84FF`, `radius = 12` | `fill = Transparent`, `border = #33FFFFFF`, `focused = #CCF2F2F2`, `radius = 3` | `NotchWindow.Tools.cs:58-63` |

#### 1.4 `HubTheme` Tokens (`SettingsWindow` / Hub)
`mix(a, b, t)` blends RGB channels linearly `round(a_c + (b_c - a_c) * t)` with alpha `0xFF`:
- `panel`: if `aero` -> `VerticalGradient((0xFFF1FCFF, 0), (D.panel, 0.56), (0xFFA5DFFF, 1))` else `Solid(D.panel)`
- `sidebar`: if `aero` -> `VerticalGradient((0xFF61C5FD, 0), (0xFFCBF8FF, 0.29), (D.sidebar, 0.52), (0xFF44C7EE, 1))` else if `prism` -> `PrismGlass::floating_surface(D.sidebar, D.ink)` else `Solid(D.sidebar)`
- `edge = D.window_edge_color()`
- `card`: if `aero` -> `VerticalGradient((0xFFFFFFFF, 0), (D.card_color(), 0.48), (0xFFDBF1FC, 1))` else `Solid(D.card_color())`
- `card_strong = D.card_strong_color()`, `hover = D.hover_color()`
- `selected`: if `aero` -> `VerticalGradient((0xFFF9FFE3, 0), (0xFFDEF9AD, 0.46), (D.selected_color(), 0.49), (0xFF9CDD57, 1))` else `Solid(D.selected_color())`
- `line = D.line_color()`, `dim = D.dim_color()`, `faint = D.faint_color()`, `accent = D.accent`, `on_accent = Look.on_accent`
- `green = 0xFF30D158`, `red = 0xFFFF453A`, `gold = 0xFFFFC43D`
- `action_fill`: if `aero` -> `VerticalGradient((mix(D.accent, 0xFFFFFFFF, 0.16), 0), (mix(D.accent, 0xFFFFFFFF, 0.06), 0.43), (mix(D.accent, 0xFF000000, 0.18), 0.46), (D.accent, 1))` else `Solid(D.accent)`
- `action_surface`: if `aero` -> `VerticalGradient((0xFFFFFFFF, 0), (0xFFE1FAFF, 0.43), (0xFFA9DEF7, 0.46), (0xFFDAF8FF, 1))` else if `prism` -> `PrismGlass::floating_surface(D.card_color(), D.ink)` else `card`
- `raised = mix(D.panel | 0xFF000000, D.ink, 0.08)` (opaque dialog card bg)
- `round(classic) = classic.min(D.corners * classic / 14.0)`
- **Action Button**: `pad = (14,6,14,6)`, `min_h = 32`, `font_size = 12 SemiBold`, `radius = if prism { 16 } else { round(7) }`, `border_thickness = 1`, `border = if aero { edge } else if primary { Transparent } else { ink_a(0x24) }`, `fg = if primary { on_accent } else { ink }`. Hover opacity `0.82`, disabled opacity `0.4`.
- **Field (`TextBox`)**: `fill = if aero { White } else { ink_a(0x1F) }`, `border = if aero { line } else { ink_a(0x24) }`, `focused_border = accent`, `selection = pick(0xFF5A5C61, accent)`, `radius = round(8)`, `pad = (10,7)`, `font_size = 13`, placeholder `faint`.
- **IconTile(glyph, color, size=30)**: `size×size`, `radius = pick(3, round(size * 0.27))`, `bg = if aero { glossy 4-stop vertical gradient of color } else { pick(None, Solid(color)) }`, `border = if aero { 1px 0x700B5276 } else { pick(1px line, None) }`, glyph size `size * 0.47` in `pick(dim, White)`.
- **SettingsWindow Shell Geometry**:
  - Size `980×740` (height clamped to `screen_work_height - 24`), sidebar width `232`, outer margin `0` if `design.glass` else `16`.
  - Window corner radius: `let corners = if prism { D.corners + 12.0 } else if D.glass { 0.0 } else { D.corners }`.
  - Surface border: `thickness = if prism { 0 } else if D.edge != 0 { D.edge_width } else { 1.0 }`, brush `edge`.
  - Surface shadow: `if prism { None } else if D.shadow != 0 { hard offset (7,7), blur 0, color D.shadow } else { offset (0,4), blur 28, color 0x80000000 }`.
  - Prism sidebar: `inset = 12` (`margin: (12, 12, 0, 12)`), `radius = D.corners`, `shadow = offset (0,4), blur 15, color 0x55000000`, `PrismGlass(D.corners)` overlay; outer surface also gets `PrismGlass(corners)` overlay + native rounded region.

---

### Deliverable 2: `MediaService` Specification

1. **Ownership & Threading**:
   - Subscribes to `IMediaPlatform::changed(full: bool)` (invoked from arbitrary OS/D-Bus/WinRT threads).
   - `poke(full)`: if `full`, sets atomic `full_refresh = true` (`Ordering::AcqRel`); posts to UI thread to stop & restart a **120 ms** one-shot debounce timer (`_debounce`).
2. **Coalesced Refresh Loop (`refresh_async`)**:
   - Guarded by `_refreshing` + `_refresh_again`: if a refresh is already running, sets `_refresh_again = true` and returns; otherwise loops `do { _refresh_again = false; refresh_core().await; } while _refresh_again`. On error, sets `full_refresh = true` and logs.
3. **Timeline Fast-Path (`MediaService.cs:137-146`)**:
   - Atomically swaps `full = full_refresh.swap(false)`.
   - If `!full`, `_shown` is `Some(shown)`, and `platform.read_timeline()` returns `Some(moved)`:
     - Construct probe with `shown.is_playing`, `shown.rate`, and `moved`'s `(duration, position, stamp)`.
     - `current_position(now)` = `clamp(position + (if is_playing && stamp != 0 { (now - stamp) * rate } else { 0 }), 0, duration)`.
     - `same_timeline(a, b)` = `a.duration == b.duration && |a.current_position(now) - b.current_position(now)| < 500ms`.
     - If `same_timeline(probe, shown)` -> return immediately without calling `ReadAsync` or emitting an update.
4. **Full State Read & Track Key (`MediaService.cs:148-180`)**:
   - `let Some(state) = platform.read_async().await else { publish(None, false); return; };`
   - `track_key = format!("{}|{}|{}", state.app, state.title, state.artist)`.
   - `track_changed = track_key != self.track_key`. If true: clear cached `art`, `backdrop`, reset `accent = White` (`0xFFFFFFFF`).
   - Late-cover resilience: while `self.art.is_none()`, call `platform.read_cover_async().await`. If `Some(bytes)`, offload `load_art(bytes)` to worker thread pool (`tokio::task::spawn_blocking`). Once complete, check `key == self.track_key && cover.art.is_some()` before storing `(art, accent, backdrop, shade)` (discards stale cover if track changed mid-decode).
5. **Worker-Thread Cover Decode & `CoverMath` (`MediaService.cs:201-268`)**:
   - Enforce caps before full decode: `bytes.len() in 1..=8_388_608` (8 MiB); header dimensions `1..=8192` per side; `w * h <= 32_000_000` (32 MP).
   - Downscale during/after decode to target width `160 px` (`TargetArtWidth = 160`, `TargetArtMaxSide = 320`; if scaled width `< 160` when original `>= 160`, retry at `2x` scale).
   - Generate 3 artifacts from decoded image (linear/Lanczos/bilinear resize):
     1. **Backdrop**: resize to `24×24` BGRA (`Opaque`), run `CoverMath::backdrop(&mut px)` -> returns `luminance`, upload to `24×24` `ImageHandle`. `backdrop_shade = CoverMath::shade_for(luminance)`.
     2. **Accent**: resize to `16 × clamp(round(16 * H / W), 1, 64)` BGRA, compute `CoverMath::accent(&px)` -> `(R, G, B)`.
     3. **Art**: resize to `(artW, artH)` where `scale = min(1.0, min(160.0 / W, 320.0 / H))` (min 1 px), upload to `ImageHandle` (Premul).
6. **Snapshot Emission (`Publish`, `MediaService.cs:182-190`)**:
   - If `info.is_none()`, clear `self.track_key = ""`.
   - Deduplicate: if `published && !track_changed && info == _shown` (`MediaInfo::same_as`: all strings, flags, `Art`/`Backdrop` handle identity, `Accent`, `BackdropShade`, and `same_timeline`), do nothing (no redraw, no brush/texture churn).
   - Otherwise store `_shown = info`, emit `(Option<MediaInfoSnapshot>, track_changed: bool)` onto UI thread.

---

### Deliverable 3: Procedural Controls Geometry, Behavior & `DisplayCommand` Requirements

#### 3.1 Per-Control Exact Specs

##### A. `BatteryGlyph` (`Holm.App/Controls/BatteryGlyph.cs`)
- **Size**: Fixed `25 × 12`.
- **Props**: `level: f64` (0..100), `charging: bool`.
- **Colors**: `outline = Look.ink_a(0x73)`, `green = 0xFF30D158`, `red = 0xFFFF453A`, `fill = if charging { green } else if level <= 20 { red } else { Look.ink }`.
- **Geometry**:
  1. Body outline: stroked rounded rect `(0.5, 0.5, 21, 11)`, `rx=3.2, ry=3.2`, `stroke = 1px outline`.
  2. Cap nub: filled rounded rect `(22.6, 4.0, 1.8, 4.0)`, `rx=0.9, ry=0.9`, `fill = outline`.
  3. Charge bar: filled rounded rect `(2.0, 2.0, max(2.0, 18.0 * clamp(level, 0, 100) / 100.0), 8.0)`, `rx=1.6, ry=1.6`, `fill`.
  4. If `charging`: polygon/path `"M12.6,1.6 L8.4,6.6 L11,6.6 L9.6,10.4 L13.8,5.4 L11.2,5.4 Z"`, filled `White` (`0xFFFFFFFF`) and stroked `0.9px Black` (`0xFF000000`, `LineJoin::Round`).

##### B. `MiniSlider` (`Holm.App/Controls/MiniSlider.cs`)
- **Measure**: `(available_w, 16.0)` (default width `100.0` if unbounded).
- **Props**: `value: f64` (0..1), `fill: Brush` (default `if prism { accent } else { ink }`), `interactive: bool` (default `true`).
- **State**: `hover: bool`, `dragging: bool`. Events: `on_changing(f64)` while dragging, `on_committed(f64)` on release/capture-loss.
- **Colors**: `track = Look.ink_a(0x38)`.
- **Geometry**:
  1. Hit-rect: full `(0, 0, w, h)` clickable.
  2. `thickness = if interactive && (hover || dragging) { 7.0 } else { 4.0 }`, `y = (h - thickness) / 2.0`, `r = thickness / 2.0`.
  3. Track: filled rounded rect `(0, y, w, thickness)`, `r`, `track`.
  4. Active bar: if `filled = clamp(value, 0, 1) * w > 0.5`, filled rounded rect `(0, y, max(filled, thickness), thickness)`, `r`, `fill`.
  5. Prism Lens (`if Look.prism && interactive && w >= 4 && h >= 4`):
     - `lh = min(h - 2, if hover || dragging { 14 } else { 12 })`, `lw = min(w - 2, lh * 1.55)`, `lx = clamp(filled - lw / 2, 1, w - lw - 1)`.
     - Calls `PrismGlass::draw_lens(lens: (lx, (h - lh)/2, lw, lh), track: (0, y, filled, thickness), fill)`.

##### C. `NotchButton` (`Holm.App/Controls/NotchButton.cs`)
- **Variants**:
  - **Default (round/icon)**: `pressed_scale = 0.86`, `corner_radius = pick(4, 22)`, `rest = Transparent`, `hover = ink_a(0x1F)`, `pressed = ink_a(0x33)`, centered child.
  - **`Row`**: `pressed_scale = 0.98`, `corner_radius = pick(0, 14)`, `rest = pick(Transparent, ink_a(0x14))`, `hover = ink_a(pick(0x0D, 0x24))`, `pressed = ink_a(pick(0x1A, 0x33))`, `border = pick((0,1,0,0) ink_a(0x26), none)`, `pad = pick((2,9,4,9), (10,8,12,8))`, left-aligned child.
  - **`Pill(bg?)`**: `pressed_scale = 0.94`, `corner_radius = pick(3, 13)`, `height = 26`, `min_width = 54`, `pad = (12, 0)`, `rest = bg ?? pick(Transparent, ink_a(0x2E))`, `border = pick(1px ink_a(0x4D), none)`, label `12px SemiBold ink`. Keeps `rest` background on hover/press; sets whole-button `opacity = 0.82` on hover (else `1.0`).
- **States**: `focusable = false`. Disabled dims child opacity to `0.3` (`1.0` when enabled). While left-pressed, applies `Scale(pressed_scale, pressed_scale)` around center of child. Click fires on pointer release inside `Bounds`.

##### D. `PrismGlass` (`Holm.App/Controls/PrismGlass.cs` + `NotchWindow.Motion.cs:147,156`)
- **Gradients & Pens**:
  - `inner_shade`: diagonal `(0,0)->(1,1)` stops `(0x22505C70, 0), (0x02505C70, 0.27), (0x00505C70, 0.64), (0x36505C70, 1)`.
  - `dispersion`: diagonal stops `(0xAFBAECFF, 0), (0x107BC7E4, 0.14), (0x007BC7E4, 0.32), (0x00BBA6E1, 0.73), (0x78ACA8D0, 0.88), (0xEAFFF3E5, 1)`.
  - `reflection`: diagonal stops `(0xFFFFFFFF, 0), (0xDBFFFFFF, 0.19), (0x245D7082, 0.42), (0x0A4E5869, 0.64), (0xCBDCE8F2, 0.82), (0xFFFFFFFF, 1)`, stroke width `1.6` (or `1.0` for `rounded_reflection`).
  - `lens_face`: vertical stops `(0xBFFFFFFF, 0), (0x1CFFFFFF, 0.28), (0x04FFFFFF, 0.52), (0x18556675, 0.80), (0xAFFFFFFF, 1)`.
  - `lens_shadow`: `offset (0, 1), blur 2, color 0x50536776`.
- **Mode 1 — Notch Spring Outline (`apply_outline(outline, height)`)**:
  - `depth = clamp(height * 0.05, 2, 6)`.
  - Draws `outline` 4 times (clipped externally by backdrop): `inner_shade` at `depth * 2`, `inner_shade` at `depth * 1.3`, `dispersion` at `depth * 0.75`, `reflection` at `1.6`.
  - **Pointer Light (`aim_light(x)` / `clear_light()`)**: on pointer move over `_island`, `center = clamp(x / width, 0, 1)`, linear gradient `(0x00000000 @ 0, 0xFFFFFFFF @ 0.5, 0x00000000 @ 1)` from `(center - 0.18, 0.38)` to `(center + 0.18, 0.62)` relative, stroked at `2.5px` over `outline`. Cleared on pointer exit.
- **Mode 2 — Rounded Surface (`corners`)**:
  - Draws 3 inset stroked rounded rects inside `bounds`:
    - `bounds.deflate(1.5)`, `r = max(0, corners - 1.5)`, `3.0px inner_shade`
    - `bounds.deflate(1.0)`, `r = max(0, corners - 1.0)`, `1.8px dispersion`
    - `bounds.deflate(0.6)`, `r = max(0, corners - 0.6)`, `1.0px reflection`
- **Surface Helpers**:
  - `NotchSurface(design)` -> vertical `(fill[0], 0), (fill[1], 0.20), (fill[1], 0.70), (fill[2], 1.0)`.
  - `FloatingSurface(tint, ink)` -> vertical `(0x9CFBFDFF, 0), (tint, 0.10), (tint, 0.88), (with_alpha(ink, 0x0C), 0.985), (0x7AFFFFFF, 1.0)`.
- **`DrawLens(lens, track, color)`**:
  - Pill shape `radius = lens.height / 2`.
  - Draw `lens_shadow`.
  - Push rounded-rect clip `shape`: draw magnified track rect centered on `lens.center` (`scale_x = 1.25`, `scale_y = 1.65`) with rounded ends `magnified.height / 2` in `color`.
  - Pop clip; draw `shape` filled with `lens_face` and stroked with `1.0px rounded_reflection`.

##### E. `AeroScenery` (`Holm.App/Controls/AeroScenery.cs`)
- **Props**: `sidebar: bool` (false on notch, true on Hub sidebar). Hit-test invisible.
- **Render** (over `(width, height)`):
  1. Sunlight ellipse: center `(width * 0.88, height * 0.07)`, radii `(width * 0.31, height * 0.54)`, radial gradient `(0xFFFFFFFF @ 0, 0xB9F9FFFF @ 0.25, 0x00F9FFFF @ 1)`.
  2. `detail_opacity = if sidebar { 1.0 } else { clamp((height - 44) / 42, 0, 1) }`. If `0`, stop.
  3. Push opacity `detail_opacity`:
     - Push scale `(width / 100, height / 100)`:
       - `FarHill`: `"M0,88 C28,96 58,91 77,76 C87,68 95,64 100,66 L100,100 L0,100 Z"`, vertical gradient `(0xFFC4F878 @ 0, 0xFF8FDB4B @ 0.36, 0xFF4EBC3C @ 1)`.
       - `NearHill`: `"M0,82 C23,83 26,99 56,94 C76,92 90,79 100,80 L100,100 L0,100 Z"`, vertical gradient `(0xFFE5FF91 @ 0, 0xFFA4E64C @ 0.26, 0xFF55BE3B @ 1)`.
     - Pop scale.
     - Bubbles (`NotchBubbles`: `(0.75,0.37,29), (0.92,0.44,12), (0.65,0.46,7), (0.94,0.69,6)`; `SidebarBubbles`: `(0.76,0.70,36), (0.89,0.56,14), (0.44,0.62,9), (0.25,0.83,17), (0.65,0.55,5)`):
       - `r = min(radius, min(width, height) * 0.17)`, `center = (width * x, height * y)`.
       - Refraction ring: stroke `1px 0x6545AEE8`, radii `(r + 0.8, r + 0.8)`.
       - Glass sphere: fill radial `(0x08FFFFFF @ 0.37, 0x3A81F3FF @ 0.73, 0xC01D8ACC @ 0.93, 0xE0B6F9FF @ 1)`, stroke `0.9px 0xB8FFFFFF`, radii `(r, r)`.
       - Top glint ellipse: center `(cx - r*0.24, cy - r*0.54)`, radii `(r*0.39, r*0.18)`, vertical gradient `(0xF4FFFFFF @ 0, 0x22FFFFFF @ 1)`.
       - Bottom reflected ellipse: center `(cx + r*0.30, cy + r*0.62)`, radii `(r*0.25, r*0.09)`, solid `0x8CD6FFFF`.

##### F. `DesignDetail` (`Holm.App/Controls/DesignDetail.cs`)
- Attached to notch `_backdrop`, Hub sidebar, and Design picker tiles (`preview = true`) when `design.id` is `"blueprint"`, `"marginnotes"`, or `"commanddeck"`. Skipped if `width < 20 || height < 12`.
- **`"blueprint"`**: Tiled `32×32` pattern (`TileMode::Tile`, unscaled): `1px` lines at `0.5, 8.5, 16.5, 24.5` both H and V; index `0` uses `with_alpha(ink, 0x25)`, indices `8,16,24` use `with_alpha(ink, 0x0E)`.
- **`"marginnotes"`**: `inset = if preview { 5.5 } else { 14.5 }`. Two vertical `1px` lines in `with_alpha(accent, 0x90)` at `x = inset` and `x = inset + 3` from `y = 0` to `height`.
- **`"commanddeck"`**: `inset = if preview { 5.5 } else { 14.5 }`, `x = bounds.right - inset - 15`, brush `with_alpha(accent, 0x90)`: chevron lines `(x, 4)->(x+3, 7)` and `(x+3, 7)->(x, 10)` (`1px` stroke), plus cursor rect `(x+6, 8, 6, 2)`.

##### G. `DotMatrix` & `DotTextBlock` (`Holm.App/Controls/DotMatrix.cs`)
- **Font Table**: Exact 5×7 ASCII/symbol bitmap dictionary for `'0'..'9'`, `'A'..'Z'`, `':'`, `'.'`, `','`, `'-'`, `'+'`, `'/'`, `'%'`, `'°'`, `'!'`, `'?'`, `'\''`, `'('`, `')'`, `'·'` (`50` glyphs).
- **Layout**: Uppercases input (`char::to_ascii_uppercase` / Unicode fold + `'–'|'—' -> '-'`, `'•' -> '·'`, thin/nbsp spaces `-> ' '`). Trims leading/trailing empty columns for non-digits (digits stay 5 cols wide to prevent clock jitter). Space width = `3` columns; inter-glyph gap = `1` column. Falls back to normal `TextBlock` if any character is absent from `Glyphs` or `design.id != "dotmatrix"`.
- **Measure & Render**: `pitch = max(font_size * 0.74 / 7.0, 1.8)`, `dot_radius = pitch * 0.42`. Width = `columns * pitch + pad_x`, Height = `9 * pitch + pad_y`. Draws filled circle `(dot_radius, dot_radius)` at each `'#'` dot.
- **Dot Surface Grid (`DotMatrix::grid`)**: Repeating `pitch × pitch` tile (`default pitch=6, dot=1.1, alpha=0x1A`; picker tile uses `pitch=5, dot=1.2, alpha=0x30`; sidebar uses `alpha=0x14`) with centered circle `ellipse((pitch - dot)/2, (pitch - dot)/2, dot, dot)` in `with_alpha(ink, alpha)`.

##### H. `VerityFace` (`Holm.App/Controls/VerityFace.cs`)
- **Timers** (active ONLY when `active == true`):
  - `_frame` (`33 ms` = ~30 fps): runs while `active && animate && ((!posed && (mood == Dancing || hopping)) || hearts_showing || cue != None || chewing)`.
  - `_blink`: `1.5–4.5 s` interval (140 ms closed) while `active && mood is Awake | Dancing`.
  - `_hop`: `3–9 s` (5–13 s subsequent) while `active && animate && !posed && mood == Awake`.
  - `_yawn`: `8–28 s` (25–55 s subsequent) while `active && sleepy && mood is Awake | Hungry`.
- **Geometry**:
  - `size = min(w, h)`, `big = size >= 24`, `ball = if big { size * 0.82 } else { size }`.
  - Unposed dancing/hopping modifies `y` and `squash` (`VerityFace.cs:174-187`).
  - Body rect: `(x - ball * squash / 2, y + ball * squash, ball * (1 + squash), ball * (1 - squash))`, center `c`, radii `(r, ry)`.
  - Transform around `c` by `angle` degrees.
  - Body ellipse: radial gradient `center=(0.45,0.4) origin=(0.4,0.3)` stops `(#FFF7E35A @ 0, #FFF0D52E @ 0.62, #FFD4A915 @ 1)`.
  - Sheen ellipse at `(cx - r*0.3, cy - ry*0.42)` radii `(r*0.42, ry*0.3)`, radial gradient `(0x55FFFAD0 @ 0, 0x00FFFAD0 @ 1)`.
  - Face ink `#FF15120A`, stroke `max(1, ball * 0.026)`, `Round` cap.
  - Eyes (`side = -1, +1`, `gaze = look * r * 0.1`, `eye = (cx + side*r*0.24 + gaze, cy - ry*0.2)`):
    - `Cheer`: quadratic arc `^` (`throughY = eye.y - ry*0.1`)
    - `Asleep || blinking || Yawn`: quadratic arc `v` (`throughY = eye.y + ry*0.1`)
    - `Surprised`: filled ellipse `(max(1.2, r*0.11), max(1.8, ry*0.17))`
    - Default: filled ellipse `(max(0.9, r*0.075), max(1.6, ry*0.145))`
  - Mouth (`cornerY = cy + ry*0.24`, `mx = cx + gaze*0.6`):
    - `Surprised`/`Yawn`: filled ellipse (`open = sin(min(1, cueTime)*PI)` for yawn).
    - `chewing`: animated filled ellipse at `3 Hz` (`abs(sin(t * PI * 3))`).
    - Default / `Hungry` / `Cheer`: cubic Bezier smile (or frown when `Hungry`; closed & filled when `Cheer`).
  - Upright extras (only when `big`):
    - `Asleep`: `"z"` text at `(cx + r*0.75, size*0.02)`, `font_size = size * 0.2`, `Look.ink_a(0x99)`.
    - `HeartsShowing` (1.4 s): 3 staggered cubic-Bezier hearts (`#FFFF375F`) rising with `1 - k` opacity.

##### I. `VerityLane` & `TreatView` (`Holm.App/Controls/VerityLane.cs` + `Holm.Core/Verity.cs`)
- **Metrics**: `Size = 30`, `Floor = 2`, `Gap = 4`, `Headroom = 16`, `33 ms` tick while `active && animate`.
- **Free Stretches**: Queries visible sibling rects in parent row whose vertical span overlaps `(lane.top + 1 .. lane.bottom - 1)`, inflates each horizontally by `Gap = 4`, complements within `[0, bounds.width]` to feed `VerityRoam::set_floor`.
- **Pointer Interaction**: Left-press + move `>= 4px` grabs (`VerityRoam::grab()`), tracks pointer velocity (`0.5` EMA); release throws (`stale` if `dt > 0.08s` -> `(0,0)` drop), or if not moved `<4px` triggers `jump()` + `Petted`. Right-click opens context menu (`Feed Verity`, `Pet Verity`).
- **`TreatView`**: `9×9` cookie circle (`#FFD08A3E`) scaled by `max(0.15, treat_left)` anchored at bottom `(4.5, 9 - r)` with 3 chocolate chip dots (`#FF5A3418`, radius `0.2*r`).

##### J. Additional Procedural Controls (`UsageRing`, `AiMarks`, `ToggleSwitch`, `UpdateBadge`, `SkyLayer`)
- **`UsageRing`** (`NotchWindow.AiUsage.cs:27-120`): Size `18` (wings) or `34` (AI page). `stroke = max(1.8, size/11)`, `radius = (size - stroke)/2`. Track ellipse `0xFF303030`; clockwise 12-o'clock arc (`>= 99.5%` -> full circle, `< 0.5%` -> none) colored `Ample (#00FF88)` `<50%`, `Watch (#F2FF00)` `50..70%`, `Critical (#FF3F00)` `>=70%`, opacity `0.45` if `is_stale`. Inner `22%` arc at `inner = radius - stroke - 0.8` (`stroke * 0.55` in `Look.ink`) rotates 360° per `1.4s` continuously when `working && animate`. Centered `AiMarks` (`round(size * 0.46)`): Claude 13-ray uneven spark (`2.35px` Round stroke on `24×24` grid) or OpenAI knot SVG path (`24×24` grid).
- **`ToggleSwitch`** (`SettingsWindow.cs:586-646`): `240 ms BackEaseOut` interpolation `t in 0..1` between `Off` (`0xFF5584A0` Aero, `0xFF5C5E63` Instrument, `ink_a(0x40)` Classic) and `On` (`design.toggle_color()`). Renders Instrument (`32×18` outline + square knob), Prism (`34×11` rail + `23×21` `PrismGlass::draw_lens`), Aero (`40×24` rimmed pill + `34×9` sheen + gradient knob), or Classic (`40×24` pill + `10px`-radius white circle).
- **`UpdateBadge`** (`NotchWindow.Updates.cs:190-220`): `20×20` logical grid scaled to `Bounds`: `#FF0A84FF` disc (radius `10`, or `7.4` when showing progress), white download arrow path (`1.5px` Round), optional `1.8px` `#FF49494D` track + `Ample` clockwise arc.
- **`SkyLayer`** (`NotchWindow.Sky.cs:68-110`): `540×420` overlay with two radial glow ellipses (`(120, -30)` radii `(330, 250)` strength `0.46`; `(470, -20)` radii `(270, 200)` strength `0.30`; 4-stop alpha curve `(1, 0.45, 0.12, 0)`) + deterministic `Random(7)` 16 stars when `look.stars`.

#### 3.2 Exact `DisplayCommand` Primitives Required by `holm-ui`
To render all controls identically across `wgpu` (GPU) and `tiny-skia` (CPU), `DisplayList` MUST provide:
1. `PushTransform(Matrix3x2 / Affine)` / `PopTransform` (translation, non-uniform scale, rotation in degrees/radians, skew X/Y for `SettingsWindow.Jelly` & `NotchWindow._dragSkew`)
2. `PushClipRect(Rect, radii: [f32; 4])` / `PushClipPath(PathId / PathData)` / `PopClip` (needed for notch outline clip, `PrismGlass::DrawLens` pill clip, `DesignTile` clip)
3. `PushOpacity(f32)` / `PopOpacity` (needed for `AeroScenery` detail fade, `VerityFace` rising hearts, crossfade layers, `NotchWindow` view transitions)
4. `FillRect(Rect, radii: [f32; 4], Brush)` & `StrokeRect(Rect, radii: [f32; 4], Brush, width: f32)` (with `Brush` = `Solid(u32)` | `LinearGradient { start, end, stops, relative: bool }` | `RadialGradient { center, origin, rx, ry, stops, relative: bool }` | `ConicGradient { center, angle_deg, stops }` | `TiledPattern { tile_size, commands }`)
5. `DrawShadow(Rect, radii: [f32; 4], offset: (f32, f32), blur_radius: f32, color: u32)` (covers hard shadows `blur == 0`, soft shadows, `PrismGlass::LensShadow`, and `Glow` path/rect blur)
6. `DrawLine(p0, p1, Brush, width: f32, cap: LineCap)`
7. `FillEllipse(center, rx, ry, Brush)` & `StrokeEllipse(center, rx, ry, Brush, width: f32)` (note: `RadialGradient` ellipses in `SkyLayer` and `AeroScenery` must stretch gradient elliptically to `(rx, ry)`)
8. `FillPath(Path, Brush, fill_rule)` & `StrokePath(Path, Brush, StrokeStyle { width, cap, join })` & `DrawPathGlow(Path, blur_radius, color)` where `Path` supports `MoveTo`, `LineTo`, `QuadTo`, `CubicTo`, `ArcTo(rx, ry, rot, large_arc, sweep_cw, end)`, `Close` (covers notch `StreamGeometry`, `BatteryGlyph.Bolt`, `AeroScenery` hills, `VerityFace` arcs/Beziers/hearts, `UsageRing` arcs, `AiMarks` spark & OpenAI knot, `UpdateBadge` arrow)
9. `DrawImage(ImageHandle, src: Rect, dst: Rect, sampling: Linear | Nearest, tint_or_opacity)` (for album art, 24×24 blurred backdrop, GIF frames, `AiLauncher` icons)
10. `DrawTextRun(ShapedTextRun, origin, Brush)` (unhinted greyscale glyph atlas / mask)

*(Note: `TiledPattern` can either be a first-class `DisplayCommand::FillTiledRect` or materialized into a small offscreen tile texture/pixmap cached per design for `DesignDetail` blueprint grid and `DotMatrix::Grid`.)*

---

### Deliverable 4: `GifPlayer` Surface Integration Spec

1. **Crate Boundary (`holm-gif` vs `holm-ui`)**:
   - **`holm-gif` (pure logic + network/disk cache, zero UI/GPU deps)**:
     - `GifInspector::check(data: &[u8])`: Safe block walker (`MaxSide = 2048`, `MaxFrames = 1000`, `MaxWork = 120_000_000`); trims truncated streams at last good frame + `0x3B`; rejects invalid headers/code sizes (`1..=11`)/empty frames.
     - `GifDecoder::decode(data: &[u8], max_side: u32, max_frames: usize) -> Option<GifAnimation>`: Caps `max_side` `[1, 1024]`, `max_frames` `[1, 120]`, and decoded RGBA/BGRA memory `<= 16 MiB` by striding frames (`step = ceil(count / min(max_frames, budget))`), accumulating skipped frame delays (`DelayMs(ms) = if ms <= 10 { 100 } else { ms }`), honoring `RequiredFrame` disposal, and downscaling via premultiplied `Shrink`. Outputs `Vec<GifFrame { width, height, premul_rgba: Vec<u8> }>` + `Vec<Duration>`.
     - `GifCache`: `MaxDownload = 10 MiB`, HTTPS-only (`SecurityGuards`), max 3 redirects, `KeepFiles = 150` (`<diag>/gifs/<sha256_32>.gif`), `KeepDecoded = 24`, `KeepBytes = 96 MiB` LRU, max 2 concurrent decodes, `release_decoded()` clears completed in-memory animations.
     - `GifSearch`: GIPHY `trending`/`search` (`limit=24&rating=pg-13`, `12s` timeout).
   - **`holm-ui` (`GifSurface` / `GifPlayer` adapter)**:
     - Wraps `Arc<GifAnimation>` and lazily uploads frames to `ImageHandle`s (RGBA8 premultiplied `wgpu::Texture` or `tiny_skia::Pixmap` depending on active backend; no duplicate copies beyond backend surface).
     - `GifPlayer::View` builds a clipped container (`width × height`, `corner_radius = radius`, `bg = HubTheme.card_strong`) containing placeholder text `"GIF"` (`clamp(height/5, 9, 13) Bold`, `HubTheme.faint`) and an `Image` node (`UniformToFill`, low-quality/bilinear sampling).
     - On async load failure/empty: updates placeholder to `"GIF unavailable"` (`11px`).
     - On `fit_height == true`: updates container/image height to `clamp(width * gif.height / max(1, gif.width), width / 3.0, width * 1.4)`.
2. **Playback Scheduling & Lifecycle**:
   - **25 fps Cap**: `const MIN_FRAME_DELAY: Duration = Duration::from_millis(40);` (`effective_delay = frame_delay.max(MIN_FRAME_DELAY)`).
   - **Gating Condition**: Timer runs **if and only if**:
     - `animate == true && frames.len() >= 2 && total_duration > 0`
     - AND node is attached to a live window tree
     - AND node is effectively visible (not collapsed/clipped off-page)
     - AND host window is active (`window.is_active != false`)
     - AND (`!hover_only` OR pointer is over the host container)
   - Whenever any gating predicate flips to `false` (tab switch, scroll/collapse, window blur, hover exit, node detach), the timer **stops immediately** (zero idle wakeup/CPU).
   - **Notification Brush Playback (`PlayBrush`)**: Returns a cancellation/stop handle called when `_taskThumb` hides (`StopTaskGif`).
   - **Memory Release**: `SettingsWindow` close handler MUST invoke `GifCache::release_decoded()` and drop `GifPlayer` `ImageHandle`s so decoded GPU textures / CPU pixmaps are immediately reclaimed.

---

## 3. Caveats
- All observations are from static read-only inspection of the C# reference (`Holm.App`, `Holm.Core`, `Holm.Platform`) and `crates/holm-core`/`crates/holm-gif`/`crates/holm-ui`; no Rust code was compiled or executed per the Phase A read-only constraint.
- `crates/holm-core/src/tools/verity.rs` does not exist yet in M1 (`Verity` / `VerityRoam` are still in `Holm.Core/Verity.cs` and presumably scheduled or to be placed in `holm-core` before/during M4/M5); `VerityLane` and `VerityFace` depend on `VerityMood` and `VerityRoam` state/stepping math documented above.
- `SettingsWindow.cs` and `NotchWindow.cs` rely on platform window blur/rounded-region hooks (`Glass`, `Prism` `SetRoundedWindowRegion`) and `INotchWindowPlatform::begin_animation_timing` — those OS hooks live in `holm-platform` (M3) and are invoked by `holm-ui`'s surface layer.

---

## 4. Conclusion
`holm-core` already matches `Holm.Core/Design.cs` and `Holm.Core/CoverMath.cs` bit-for-bit. To complete Milestone M4 Item 20 with 100% visual and behavioral parity:
1. Implement `holm_ui::theme` (`Look`, `HubTheme`, font family & rendering configuration) directly on top of `holm_core::design::Design`.
2. Implement `holm_ui::media_service::MediaService` with the 120 ms debounce, timeline fast-path, `SameAs` dedupe, and `spawn_blocking` `CoverMath` pipeline.
3. Ensure `holm_ui::display_list::DisplayCommand` supports all 10 primitive groups enumerated in Section 3.2 (especially conic/elliptical-radial gradients, elliptical arcs in paths, skew/scale/rotate transforms, per-corner/path clips, drop/glow shadows, and repeating tile patterns).
4. Build all 9 `Controls/` widgets plus `UsageRing`/`AiMarks`, `ToggleSwitch`, `UpdateBadge`, and `SkyLayer` cleanly on top of `DisplayCommand`, and wire `holm_ui::gif::GifPlayer` to `holm-gif` with strict 25 fps gated ticking and `release_decoded()` on Hub close.

---

## 5. Verification Method
1. **Unit & Golden Parity Tests** (in Phase B after implementation):
   - Verify `Look::notch_fill`, `HubTheme` computed tokens, `Mix`, `InkOn`, and `Round` against all 24 built-in designs (`cargo test -p holm-ui`).
   - Feed synthetic `IMediaPlatform` mock timelines & cover images to `MediaService` and assert debounce coalescing, fast-path skip (`<500 ms`), stale-track cover discard, and `CoverMath` outputs.
   - Render each procedural control (`BatteryGlyph`, `MiniSlider`, `NotchButton`, `PrismGlass`, `AeroScenery`, `DesignDetail`, `DotTextBlock`, `VerityFace`, `UsageRing`, `ToggleSwitch`, `UpdateBadge`, `SkyLayer`) through both `wgpu` and `tiny-skia` backends into offscreen PNGs and verify non-empty deterministic pixel output and backend parity.
   - Verify `GifPlayer` stops its timer on `visible=false`, `window_active=false`, `hover=false` (when `hover_only`), and `detach`, and that `GifCache::release_decoded()` drops decoded frame references on Hub close.
2. **End-to-End Visual Parity** (M5/M6): Run `HOLM_SELFTEST` and compare rendered `closed.png`/`open.png` against C# baselines using `tools/selftest/compare.py`.
3. **Invalidation Conditions**: Any divergence in `crates/holm-gif` public API during M2 or `DisplayCommand` variant naming from Explorer 1's architecture spec requires reconciling struct/enum names before Phase B coding.
