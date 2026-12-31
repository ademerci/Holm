//! Time-synced lyrics panel inside the expanded music player (`Holm.App/NotchWindow.Lyrics.cs`).
//!
//! Strictly uses genuine LRC timestamps from LRCLIB via `holm_core::lyrics::LyricsService`
//! (never falls back to fake duration-based interpolation).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use holm_core::lyrics::{LyricsService, SyncedLyrics};
use holm_core::settings::AppSettings;
use holm_platform::UiDispatcher;
use holm_ui::display_list::{Brush, Color32, GradientStop};
use holm_ui::text::TextStyle;
use holm_ui::{
    BorderStyle, CursorKind, DirtyFlags, Look, MediaInfo, MotionScheduler, NodeId, NodeKind,
    Scene, TextNodeData,
};
use jiff::SignedDuration;
use taffy::prelude::*;

use crate::state::timers;
use crate::windows::notch::winter::icy_accent_color;

pub const LYRICS_TICK_INTERVAL_S: f64 = 0.060;

#[derive(Debug, Clone, PartialEq)]
pub enum LyricsAction {
    Seek(SignedDuration),
}

struct PendingFetch {
    track_key: String,
    cancelled: Arc<AtomicBool>,
    lyrics: Option<SyncedLyrics>,
}

/// Manages synced lyrics fetching, surface styling, seek clicks, and active line highlight.
pub struct LyricsController {
    pub card_node: NodeId,
    pub prev_node: NodeId,
    pub curr_lit_node: NodeId,
    pub curr_dim_node: NodeId,
    pub next1_node: NodeId,
    pub next2_node: NodeId,
    pub card_visible: bool,
    pub track_key: Option<String>,
    pub current: Option<SyncedLyrics>,
    pub active_idx: isize,
    pub highlighted_words: isize,
    last_tint: Option<Color32>,
    pending_fetch: Arc<Mutex<Option<PendingFetch>>>,
    cancel_token: Option<Arc<AtomicBool>>,
    pending_seek: Arc<Mutex<Option<SignedDuration>>>,
    static_bg: Brush,
    static_border: Option<BorderStyle>,
    lit_color: Color32,
    dim_active_color: Color32,
}

impl LyricsController {
    pub fn build(scene: &mut Scene, media_panel: NodeId, look: &Look) -> Self {
        let font = look.font_key().to_string();
        let lit_color = look.ink;
        let dim_active_color = if look.prism {
            Color32(look.current.dim_color())
        } else {
            look.ink_a(0x88)
        };
        let upcoming_color = if look.prism {
            Color32(look.current.dim_color())
        } else {
            look.ink_a(0x78)
        };
        let far_color = if look.prism {
            Color32(look.current.faint_color())
        } else {
            look.ink_a(0x52)
        };

        let static_bg = if look.aero || look.prism {
            Brush::Solid(Color32(look.current.card_color()))
        } else {
            Brush::Solid(look.pick(Color32::TRANSPARENT, look.ink_a(0x14)))
        };
        let static_border = Some(BorderStyle {
            brush: Brush::Solid(if look.aero {
                Color32(look.current.window_edge_color())
            } else if look.instrument {
                look.ink_a(0x28)
            } else {
                look.ink_a(0x1C)
            }),
            width: 1.0,
        });

        let pad_h = look.pick(12.0, 14.0);
        let pad_v = look.pick(10.0, 12.0);
        let card_node = scene.add_node(
            media_panel,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(12.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                padding: taffy::Rect {
                    left: length(pad_h),
                    top: length(pad_v),
                    right: length(pad_h),
                    bottom: length(pad_v),
                },
                display: Display::None,
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(static_bg.clone()),
                border: static_border.clone(),
                radii: [look.pick(4.0, 14.0); 4],
                shadow: None,
            },
        );

        let make_line = |scene: &mut Scene, size: f32, weight: u16, color: Color32| {
            scene.add_node(
                card_node,
                Style {
                    margin: taffy::Rect {
                        left: length(0.0),
                        top: length(0.0),
                        right: length(0.0),
                        bottom: length(6.0),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::new(
                    "",
                    TextStyle {
                        font_family: font.clone(),
                        font_size: size,
                        weight,
                        line_height: Some(size * 1.24),
                        color,
                        ..TextStyle::default()
                    },
                ))),
            )
        };

        let prev_node = make_line(scene, 12.5, 600, far_color);

        // Current line container splits spoken (lit) prefix and remaining (dim) suffix
        let curr_row = scene.add_node(
            card_node,
            Style {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(0.0),
                    right: length(0.0),
                    bottom: length(6.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let curr_lit_node = scene.add_node(
            curr_row,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: font.clone(),
                    font_size: 16.5,
                    weight: 700,
                    line_height: Some(16.5 * 1.24),
                    color: lit_color,
                    ..TextStyle::default()
                },
            ))),
        );
        let curr_dim_node = scene.add_node(
            curr_row,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: font.clone(),
                    font_size: 16.5,
                    weight: 700,
                    line_height: Some(16.5 * 1.24),
                    color: dim_active_color,
                    ..TextStyle::default()
                },
            ))),
        );

        let next1_node = make_line(scene, 14.0, 600, upcoming_color);
        let next2_node = scene.add_node(
            card_node,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: font,
                    font_size: 13.0,
                    weight: 600,
                    line_height: Some(13.0 * 1.24),
                    color: far_color,
                    ..TextStyle::default()
                },
            ))),
        );

        let pending_seek: Arc<Mutex<Option<SignedDuration>>> = Arc::new(Mutex::new(None));
        let ctrl = Self {
            card_node,
            prev_node,
            curr_lit_node,
            curr_dim_node,
            next1_node,
            next2_node,
            card_visible: false,
            track_key: None,
            current: None,
            active_idx: -2,
            highlighted_words: -1,
            last_tint: None,
            pending_fetch: Arc::new(Mutex::new(None)),
            cancel_token: None,
            pending_seek,
            static_bg,
            static_border,
            lit_color,
            dim_active_color,
        };
        // Note: interactive click-to-seek offsets (`-1`, `+1`, `+2`) are routed through
        // `handle_line_click` when pointer events land on prev/next1/next2 nodes.
        ctrl.wire_seek(scene, prev_node, -1);
        ctrl.wire_seek(scene, next1_node, 1);
        ctrl.wire_seek(scene, next2_node, 2);
        ctrl
    }

    fn wire_seek(&self, scene: &mut Scene, node: NodeId, _offset: isize) {
        if let Some(n) = scene.nodes.get_mut(node) {
            n.cursor = CursorKind::Pointer;
        }
    }

    /// Computes seek target timestamp when a user clicks prev (-1), next1 (+1), or next2 (+2).
    pub fn seek_target_for_node(&self, node: NodeId, can_seek: bool) -> Option<SignedDuration> {
        if !can_seek {
            return None;
        }
        let offset = if node == self.prev_node {
            -1isize
        } else if node == self.next1_node {
            1
        } else if node == self.next2_node {
            2
        } else {
            return None;
        };
        let lyrics = self.current.as_ref()?;
        let target = self.active_idx + offset;
        if target >= 0 && (target as usize) < lyrics.lines.len() {
            Some(lyrics.lines[target as usize].time)
        } else {
            None
        }
    }

    pub fn take_pending_seek(&self) -> Option<SignedDuration> {
        self.pending_seek
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    pub fn stop(&mut self, scene: &mut Scene, motion: &mut MotionScheduler, now_s: f64) {
        motion.set_timer_enabled(timers::TIMER_LYRICS_60MS, false, now_s);
        if let Some(c) = self.cancel_token.take() {
            c.store(true, Ordering::SeqCst);
        }
        self.current = None;
        self.track_key = None;
        self.active_idx = -2;
        self.highlighted_words = -1;
        if self.card_visible {
            self.card_visible = false;
            scene.set_visible(self.card_node, false);
        }
    }

    pub fn refresh_surface(
        &mut self,
        scene: &mut Scene,
        look: &Look,
        info: Option<&MediaInfo>,
        winter_icy: bool,
    ) {
        if !look.current.wash || info.is_none() {
            if self.last_tint.take().is_some()
                && let Some(n) = scene.nodes.get_mut(self.card_node)
                && let NodeKind::Container {
                    ref mut bg,
                    ref mut border,
                    ..
                } = n.kind
            {
                *bg = Some(self.static_bg.clone());
                *border = self.static_border.clone();
                scene.mark_dirty(self.card_node, DirtyFlags::PAINT);
            }
            return;
        }
        let info = info.unwrap();
        let c = if winter_icy {
            if info.art.is_none() {
                crate::windows::notch::winter::WINTER_ICE_COLOR
            } else {
                icy_accent_color(info.accent)
            }
        } else {
            info.accent
        };
        if self.last_tint == Some(c) {
            return;
        }
        self.last_tint = Some(c);
        let grad = Brush::LinearGradient {
            start: [0.0, 0.0],
            end: [1.0, 1.0],
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: Color32::from_rgba(c.r(), c.g(), c.b(), 0x46),
                },
                GradientStop {
                    offset: 1.0,
                    color: Color32::from_rgba(c.r() / 2, c.g() / 2, c.b() / 2, 0x22),
                },
            ],
        };
        if let Some(n) = scene.nodes.get_mut(self.card_node)
            && let NodeKind::Container {
                ref mut bg,
                ref mut border,
                ..
            } = n.kind
        {
            *bg = Some(grad);
            *border = Some(BorderStyle {
                brush: Brush::Solid(look.ink_a(0x18)),
                width: 1.0,
            });
            scene.mark_dirty(self.card_node, DirtyFlags::PAINT);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn refresh_for_track(
        &mut self,
        scene: &mut Scene,
        motion: &mut MotionScheduler,
        look: &Look,
        settings: &AppSettings,
        info: Option<&MediaInfo>,
        winter_icy: bool,
        selftest_mode: bool,
        expanded: bool,
        runtime_handle: Option<&tokio::runtime::Handle>,
        dispatcher: &Arc<dyn UiDispatcher>,
        now_s: f64,
    ) -> bool {
        let Some(info) = info else {
            let was = self.card_visible;
            self.stop_track_view(scene, motion, now_s);
            return was;
        };
        if !settings.lyrics
            || !settings.media_controls
            || info.title.trim().is_empty()
            || info.artist.trim().is_empty()
        {
            let was = self.card_visible;
            self.stop_track_view(scene, motion, now_s);
            return was;
        }

        self.refresh_surface(scene, look, Some(info), winter_icy);

        let key = LyricsService::make_track_key(&info.title, &info.artist);
        if self.track_key.as_deref() == Some(&key) {
            let mut changed = false;
            if expanded {
                changed = self.tick(scene, Some(info), settings, false);
            }
            return changed;
        }

        self.track_key = Some(key.clone());
        self.current = None;
        self.active_idx = -2;
        self.highlighted_words = -1;
        motion.set_timer_enabled(timers::TIMER_LYRICS_60MS, false, now_s);
        let hid = self.card_visible;
        if self.card_visible {
            self.card_visible = false;
            scene.set_visible(self.card_node, false);
        }

        if selftest_mode {
            return hid;
        }

        if let Some(prev_c) = self.cancel_token.take() {
            prev_c.store(true, Ordering::SeqCst);
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(Arc::clone(&cancelled));

        let title = info.title.clone();
        let artist = info.artist.clone();
        let album = if info.album.trim().is_empty() {
            None
        } else {
            Some(info.album.clone())
        };
        let duration = info.duration;
        let pending = Arc::clone(&self.pending_fetch);
        let disp = Arc::clone(dispatcher);

        let work = async move {
            let fetched = LyricsService::fetch_async(&title, &artist, album.as_deref(), duration).await;
            if cancelled.load(Ordering::SeqCst) {
                return;
            }
            *pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(PendingFetch {
                track_key: key,
                cancelled,
                lyrics: fetched,
            });
            disp.post(Box::new(|| {}));
        };

        if let Some(rt) = runtime_handle {
            rt.spawn(work);
        } else if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(work);
        }

        hid
    }

    fn stop_track_view(&mut self, scene: &mut Scene, motion: &mut MotionScheduler, now_s: f64) {
        motion.set_timer_enabled(timers::TIMER_LYRICS_60MS, false, now_s);
        if self.card_visible {
            self.card_visible = false;
            scene.set_visible(self.card_node, false);
        }
    }

    /// Consumes background LRCLIB result if ready. Returns `true` when height/shape needs re-apply.
    pub fn poll_pending(&mut self, scene: &mut Scene, settings: &AppSettings, info: Option<&MediaInfo>) -> bool {
        let Some(pf) = self
            .pending_fetch
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        else {
            return false;
        };
        if pf.cancelled.load(Ordering::SeqCst)
            || self.track_key.as_deref() != Some(&pf.track_key)
            || !settings.lyrics
            || !settings.media_controls
        {
            return false;
        }
        self.apply_lyrics(scene, settings, info, pf.lyrics)
    }

    pub fn apply_lyrics(
        &mut self,
        scene: &mut Scene,
        settings: &AppSettings,
        info: Option<&MediaInfo>,
        lyrics: Option<SyncedLyrics>,
    ) -> bool {
        let show = lyrics.as_ref().is_some_and(|l| !l.lines.is_empty());
        self.current = lyrics;
        self.card_visible = show;
        scene.set_visible(self.card_node, show);
        if show {
            self.active_idx = -2;
            self.highlighted_words = -1;
            self.tick(scene, info, settings, false);
        }
        true
    }

    pub fn update_timer_state(
        &self,
        motion: &mut MotionScheduler,
        should_run: bool,
        now_s: f64,
    ) {
        if should_run {
            motion.set_timer(timers::TIMER_LYRICS_60MS, LYRICS_TICK_INTERVAL_S, true, now_s);
        } else {
            motion.set_timer_enabled(timers::TIMER_LYRICS_60MS, false, now_s);
        }
    }

    /// Advances lyric lines & word-by-word highlight. Returns `true` when active line changed and
    /// caller requested resize check.
    pub fn tick(
        &mut self,
        scene: &mut Scene,
        info: Option<&MediaInfo>,
        settings: &AppSettings,
        resize: bool,
    ) -> bool {
        let (Some(lyrics), Some(info)) = (self.current.as_ref(), info) else {
            return false;
        };
        if !settings.lyrics || !settings.media_controls || !self.card_visible {
            return false;
        }
        let pos = info.current_position();
        let (idx_opt, progress) =
            LyricsService::find_active(&lyrics.lines, pos, info.duration);
        let idx = idx_opt.map(|i| i as isize).unwrap_or(-1);
        let lines = &lyrics.lines;

        let prev_text = if idx > 0 {
            lines[(idx - 1) as usize].text.as_str()
        } else {
            ""
        };
        let curr_text = if idx >= 0 {
            lines[idx as usize].text.as_str()
        } else {
            "•••"
        };
        let next1_text = if (idx + 1) >= 0 && ((idx + 1) as usize) < lines.len() {
            lines[(idx + 1) as usize].text.as_str()
        } else {
            ""
        };
        let next2_text = if (idx + 2) >= 0 && ((idx + 2) as usize) < lines.len() {
            lines[(idx + 2) as usize].text.as_str()
        } else {
            ""
        };

        let words: Vec<&str> = curr_text.split_whitespace().collect();
        let lit_words = if idx < 0 || words.is_empty() {
            0isize
        } else {
            ((progress * words.len() as f64).ceil() as isize).clamp(1, words.len() as isize)
        };

        if idx == self.active_idx && lit_words == self.highlighted_words {
            return false;
        }
        let line_changed = idx != self.active_idx;
        self.active_idx = idx;
        self.highlighted_words = lit_words;

        scene.set_text(self.prev_node, prev_text);
        scene.set_visible(self.prev_node, !prev_text.is_empty());

        if idx < 0 || words.is_empty() {
            scene.set_text(self.curr_lit_node, "");
            scene.set_text(self.curr_dim_node, curr_text);
        } else if (lit_words as usize) >= words.len() {
            scene.set_text(self.curr_lit_node, curr_text);
            scene.set_text(self.curr_dim_node, "");
        } else {
            let lit = format!("{} ", words[..lit_words as usize].join(" "));
            let dim = words[lit_words as usize..].join(" ");
            scene.set_text(self.curr_lit_node, lit);
            scene.set_text(self.curr_dim_node, dim);
        }
        let _ = (self.lit_color, self.dim_active_color);

        scene.set_text(self.next1_node, next1_text);
        scene.set_visible(self.next1_node, !next1_text.is_empty());
        scene.set_text(self.next2_node, next2_text);
        scene.set_visible(self.next2_node, !next2_text.is_empty());

        resize && line_changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_core::lyrics::LyricLine;

    #[test]
    fn lyrics_controller_tracks_active_line_word_highlight_and_seek() {
        let mut scene = Scene::new();
        let settings = AppSettings {
            lyrics: true,
            media_controls: true,
            ..Default::default()
        };
        let look = Look::from_settings(&settings);
        let root = scene.root;
        let mut ctrl = LyricsController::build(&mut scene, root, &look);

        let lyrics = SyncedLyrics {
            track_key: "Song|Artist".to_string(),
            lines: vec![
                LyricLine {
                    time: SignedDuration::from_secs(2),
                    text: "One two three four".to_string(),
                },
                LyricLine {
                    time: SignedDuration::from_secs(8),
                    text: "Five six".to_string(),
                },
                LyricLine {
                    time: SignedDuration::from_secs(12),
                    text: "Seven".to_string(),
                },
            ],
        };
        let info = MediaInfo {
            title: "Song".to_string(),
            artist: "Artist".to_string(),
            is_playing: true,
            can_seek: true,
            position: SignedDuration::from_secs(4),
            duration: SignedDuration::from_secs(30),
            ..Default::default()
        };

        assert!(ctrl.apply_lyrics(&mut scene, &settings, Some(&info), Some(lyrics)));
        assert!(ctrl.card_visible);
        assert_eq!(ctrl.active_idx, 0);
        assert!(ctrl.highlighted_words >= 1);
        assert_eq!(
            ctrl.seek_target_for_node(ctrl.next1_node, true),
            Some(SignedDuration::from_secs(8))
        );
        assert_eq!(ctrl.seek_target_for_node(ctrl.prev_node, true), None);
        assert_eq!(ctrl.seek_target_for_node(ctrl.next1_node, false), None);
    }
}
