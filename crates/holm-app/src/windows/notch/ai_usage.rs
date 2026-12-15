//! 2.9.1 AI Usage expansion: 6 `LocalAiTool`s, `AntigravityLimits`, marks, and scrollable AI page
//! (`Holm.App/NotchWindow.AiUsage.cs` + `Holm.App/AiMarks.cs`).
//!
//! Works directly with Wave 1's `LocalAiUsageReader`, `LocalAiTool`, `LocalAiUsageSnapshot`, and
//! `AntigravityLimits`, and bridges cleanly to `holm_ui::AiMarks` (which renders `ClaudeCode` and
//! `Codex` while `GeminiCli`/`Antigravity`/`GitHubCopilot`/`Pi` marks are also drawn here until
//! `ui-l10n-render` merges).

use std::path::{Path, PathBuf};

use holm_core::system::ai_usage::{
    AiLocalUsage, AiTool, AiUsageLimit, AiUsageSnapshot, LocalAiTool, LocalAiUsageReader,
    LocalAiUsageSnapshot,
};
use holm_core::system::antigravity_limits::AntigravityLimits;
use holm_core::system::claude_limits::ClaudeLimits;
use holm_core::system::copilot_limits::CopilotLimits;
use holm_core::system::cursor_limits::CursorLimits;
use holm_core::system::electron_safe_storage::DpapiUnprotect;
use holm_ui::display_list::{Brush, Color32, DisplayCommand, DisplayList, LineCap, LineJoin, Rect, VectorPathBuilder};
use holm_ui::{AiMarks, CustomControl, TextEngine};
use jiff::Timestamp;
use taffy::AvailableSpace;

#[derive(Debug, Clone, Default)]
pub struct LocalAiBundle {
    pub items: Vec<LocalAiUsageSnapshot>,
}

impl LocalAiBundle {
    pub fn as_wing_snapshots(&self) -> Vec<AiUsageSnapshot> {
        self.items
            .iter()
            .filter_map(|item| item.snapshot.clone())
            .filter(|s| s.percent.is_some() || !s.active.is_empty())
            .collect()
    }

    pub fn has_any(&self) -> bool {
        self.items.iter().any(|item| {
            item.local_usage.as_ref().is_some_and(|u| u.tokens > 0 || u.sessions > 0)
                || item.snapshot.as_ref().is_some_and(|s| {
                    s.percent.is_some() || !s.active.is_empty() || !s.limits.is_empty()
                })
        })
    }
}

/// Human-readable display name matching 2.9.1 `UsageRing.NameOf`.
pub fn local_ai_tool_name(tool: LocalAiTool) -> &'static str {
    match tool {
        LocalAiTool::ClaudeCode => "Claude",
        LocalAiTool::Codex => "Codex",
        LocalAiTool::GeminiCli => "Gemini CLI",
        LocalAiTool::Antigravity => "Antigravity",
        LocalAiTool::GitHubCopilot => "GitHub Copilot",
        LocalAiTool::Pi => "Pi",
        LocalAiTool::Cursor => "Cursor",
    }
}

/// Resolves AI tool state directory from environment variable or `$HOME/...` fallback.
pub fn resolve_ai_directory(env_var: &str, home: &Path, parts: &[&str]) -> PathBuf {
    if let Ok(val) = std::env::var(env_var)
        && !val.trim().is_empty()
    {
        return PathBuf::from(val);
    }
    let mut out = home.to_path_buf();
    for p in parts {
        out.push(p);
    }
    out
}

/// Reads all 6 local AI coding tools plus the live limits of Claude, Antigravity, GitHub Copilot
/// and Cursor. Kept between refreshes: the readers only read what was appended, and the limits'
/// five-minute floor holds.
pub struct LocalAiReaderSet {
    pub home: PathBuf,
    pub local_app_data: PathBuf,
    readers: Vec<(LocalAiTool, LocalAiUsageReader)>,
    pub claude_limits: ClaudeLimits,
    pub antigravity_limits: AntigravityLimits,
    pub cursor_limits: CursorLimits,
    pub copilot_limits: CopilotLimits,
}

impl LocalAiReaderSet {
    /// `app_data` is the roaming folder on Windows (Cursor's state); `dpapi_unprotect` opens the
    /// sign-in newer Cursor versions keep encrypted there.
    pub fn new(
        home: PathBuf,
        local_app_data: PathBuf,
        app_data: PathBuf,
        dpapi_unprotect: Option<Box<DpapiUnprotect>>,
    ) -> Self {
        let claude_dir = resolve_ai_directory("CLAUDE_CONFIG_DIR", &home, &[".claude"]);
        let codex_dir = resolve_ai_directory("CODEX_HOME", &home, &[".codex"]);
        let gemini_home = resolve_ai_directory("GEMINI_CLI_HOME", &home, &[]);
        let pi_home = resolve_ai_directory("PI_CODING_AGENT_DIR", &home, &[".pi", "agent"]);
        let pi_sessions = resolve_ai_directory(
            "PI_CODING_AGENT_SESSION_DIR",
            &pi_home,
            &["sessions"],
        );

        let readers = vec![
            (
                LocalAiTool::ClaudeCode,
                LocalAiUsageReader::new(LocalAiTool::ClaudeCode, &claude_dir),
            ),
            (
                LocalAiTool::Codex,
                LocalAiUsageReader::new(LocalAiTool::Codex, codex_dir),
            ),
            (
                LocalAiTool::Antigravity,
                LocalAiUsageReader::new(LocalAiTool::Antigravity, home.join(".gemini")),
            ),
            (
                LocalAiTool::GeminiCli,
                LocalAiUsageReader::new(LocalAiTool::GeminiCli, gemini_home.join(".gemini")),
            ),
            (
                LocalAiTool::GitHubCopilot,
                LocalAiUsageReader::new(
                    LocalAiTool::GitHubCopilot,
                    resolve_ai_directory("COPILOT_HOME", &home, &[".copilot"]),
                ),
            ),
            (
                LocalAiTool::Pi,
                LocalAiUsageReader::new(LocalAiTool::Pi, pi_sessions),
            ),
        ];

        let claude_limits = ClaudeLimits::new(&claude_dir);
        let antigravity_limits = AntigravityLimits::new(&home, &local_app_data);
        let cursor_limits = CursorLimits::new(
            CursorLimits::default_state_db(&home, &app_data),
            home.join(".cursor").join("cli-config.json"),
            dpapi_unprotect,
        );
        let copilot_limits =
            CopilotLimits::new(CopilotLimits::default_directory(&home, &local_app_data));
        Self {
            home,
            local_app_data,
            readers,
            claude_limits,
            antigravity_limits,
            cursor_limits,
            copilot_limits,
        }
    }

    pub async fn refresh_async(&mut self, now_utc: Timestamp) -> LocalAiBundle {
        tokio::join!(
            self.claude_limits.refresh_async(now_utc),
            self.antigravity_limits.refresh_async(now_utc),
            self.cursor_limits.refresh_async(now_utc),
            self.copilot_limits.refresh_async(now_utc),
        );
        let mut items = Vec::with_capacity(self.readers.len());
        for (tool, reader) in &mut self.readers {
            let mut reading = reader.read(now_utc);
            match tool {
                LocalAiTool::ClaudeCode => {
                    let logs_snap = reading.as_ref().and_then(|r| r.snapshot.clone());
                    let merged = with_claude_live_limits(logs_snap, &self.claude_limits, now_utc);
                    if let Some(snap) = merged {
                        let local_usage = reading.as_ref().and_then(|r| r.local_usage);
                        reading = Some(LocalAiUsageSnapshot {
                            tool: LocalAiTool::ClaudeCode,
                            local_usage,
                            snapshot: Some(snap),
                        });
                    }
                }
                LocalAiTool::Antigravity if !self.antigravity_limits.limits.is_empty() => {
                    let existing_snap = reading.as_ref().and_then(|r| r.snapshot.clone());
                    let snap = merge_antigravity_limits(
                        existing_snap,
                        self.antigravity_limits.limits.clone(),
                        self.antigravity_limits.fetched_at,
                        self.antigravity_limits.is_stale(now_utc),
                    );
                    let local_usage = reading.as_ref().and_then(|r| r.local_usage);
                    reading = Some(LocalAiUsageSnapshot {
                        tool: LocalAiTool::Antigravity,
                        local_usage,
                        snapshot: Some(snap),
                    });
                }
                LocalAiTool::GitHubCopilot if !self.copilot_limits.limits.is_empty() => {
                    let snap = with_live_limits(
                        reading.as_ref().and_then(|r| r.snapshot.clone()),
                        &self.copilot_limits.limits,
                        self.copilot_limits.fetched_at,
                        self.copilot_limits.is_stale(now_utc),
                    );
                    reading = Some(LocalAiUsageSnapshot {
                        tool: LocalAiTool::GitHubCopilot,
                        local_usage: reading.as_ref().and_then(|r| r.local_usage),
                        snapshot: Some(snap),
                    });
                }
                _ => {}
            }
            if let Some(item) = reading {
                items.push(item);
            }
        }
        // Cursor keeps no logs Holm reads: its section is its live limits, or why there are none.
        if self.cursor_limits.is_installed() {
            let cursor = &self.cursor_limits;
            let snapshot = if !cursor.limits.is_empty() {
                Some(with_live_limits(
                    None,
                    &cursor.limits,
                    cursor.fetched_at,
                    cursor.is_stale(now_utc),
                ))
            } else {
                cursor.problem.as_ref().map(|why| AiUsageSnapshot {
                    label: why.clone(),
                    ..with_live_limits(None, &[], None, false)
                })
            };
            if let Some(snapshot) = snapshot {
                items.push(LocalAiUsageSnapshot {
                    tool: LocalAiTool::Cursor,
                    local_usage: None,
                    snapshot: Some(snapshot),
                });
            }
        }
        LocalAiBundle { items }
    }
}

pub fn with_claude_live_limits(
    logs: Option<AiUsageSnapshot>,
    limits: &ClaudeLimits,
    now_utc: Timestamp,
) -> Option<AiUsageSnapshot> {
    if limits.limits.is_empty() {
        return logs;
    }
    let first = limits.limits.first();
    let stale = limits.is_stale(now_utc);
    let mut snap = logs.unwrap_or(AiUsageSnapshot {
        tool: AiTool::ClaudeCode,
        percent: first.map(|l| l.used_percent),
        label: String::new(),
        resets_at: first.and_then(|l| l.resets_at),
        tokens_in_window: 0,
        active: Vec::new(),
        is_limit: true,
        limits: Vec::new(),
        reported_at: limits.fetched_at,
        is_stale: stale,
        week_percent: None,
        busiest_tokens: 0,
    });
    snap.is_limit = true;
    snap.limits = limits.limits.clone();
    snap.reported_at = limits.fetched_at;
    snap.is_stale = stale;
    if let Some(f) = first {
        snap.percent = Some(f.used_percent);
        snap.resets_at = f.resets_at;
    }
    Some(snap)
}

/// A tool's snapshot with the limits it reports, the first one as the headline percentage
/// (`NotchWindow.WithLiveLimits`). The snapshot's own `tool` is not used for these tools.
pub fn with_live_limits(
    base: Option<AiUsageSnapshot>,
    limits: &[AiUsageLimit],
    fetched_at: Option<Timestamp>,
    is_stale: bool,
) -> AiUsageSnapshot {
    let mut snap = merge_antigravity_limits(base, limits.to_vec(), fetched_at, is_stale);
    snap.is_limit = !limits.is_empty();
    snap.label = String::new();
    if let Some(first) = limits.first() {
        snap.percent = Some(first.used_percent);
        snap.resets_at = first.resets_at;
    }
    snap.week_percent = limits
        .iter()
        .find(|l| l.window_minutes == Some(10080))
        .map(|l| l.used_percent);
    snap
}

pub fn merge_antigravity_limits(
    base: Option<AiUsageSnapshot>,
    limits: Vec<AiUsageLimit>,
    fetched_at: Option<Timestamp>,
    is_stale: bool,
) -> AiUsageSnapshot {
    let mut snap = base.unwrap_or(AiUsageSnapshot {
        tool: AiTool::ClaudeCode,
        percent: None,
        label: String::new(),
        resets_at: None,
        tokens_in_window: 0,
        active: Vec::new(),
        is_limit: true,
        limits: Vec::new(),
        reported_at: fetched_at,
        is_stale,
        week_percent: None,
        busiest_tokens: 0,
    });
    snap.is_limit = true;
    snap.limits = limits;
    snap.reported_at = fetched_at;
    snap.is_stale = is_stale;
    snap
}

/// Formats `"{tokens:N0} tokens · 24 h"` summary string when limits aren't present.
pub fn format_local_tokens_summary(local: Option<&AiLocalUsage>) -> Option<String> {
    let u = local?;
    if u.tokens <= 0 {
        return None;
    }
    let num = format_thousands(u.tokens);
    Some(format!("{num} tokens · 24 h"))
}

pub fn format_thousands(n: i64) -> String {
    let sign = if n < 0 { "-" } else { "" };
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    out.push_str(sign);
    for (i, ch) in digits.chars().enumerate() {
        let rem = digits.len() - i;
        if i > 0 && rem.is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Groups & orders reported limits (`group == None` keeps insertion order; grouped sorts by
/// `window_minutes` descending) matching `NotchWindow.AiUsage.cs:316-322`.
pub fn ordered_limit_groups(limits: &[AiUsageLimit]) -> Vec<(Option<String>, Vec<AiUsageLimit>)> {
    let mut groups: Vec<(Option<String>, Vec<AiUsageLimit>)> = Vec::new();
    for limit in limits {
        if let Some((_, list)) = groups.iter_mut().find(|(g, _)| *g == limit.group) {
            list.push(limit.clone());
        } else {
            groups.push((limit.group.clone(), vec![limit.clone()]));
        }
    }
    for (key, list) in &mut groups {
        if key.is_some() {
            list.sort_by(|a, b| {
                b.window_minutes
                    .unwrap_or(0)
                    .cmp(&a.window_minutes.unwrap_or(0))
            });
        }
    }
    groups
}

/// Custom control rendering any of the 6 `LocalAiTool` marks inside a square icon frame.
#[derive(Clone)]
pub struct LocalAiMarkIcon {
    pub tool: LocalAiTool,
    pub color: Color32,
}

impl LocalAiMarkIcon {
    pub fn paint_mark(tool: LocalAiTool, bounds: Rect, color: Color32, list: &mut DisplayList) {
        if bounds.width <= 0.0 || bounds.height <= 0.0 {
            return;
        }
        match tool {
            LocalAiTool::ClaudeCode => AiMarks::paint(AiTool::ClaudeCode, bounds, Some(color), list),
            LocalAiTool::Cursor => AiMarks::paint_local(tool, bounds, Some(color), list),
            LocalAiTool::Codex => AiMarks::paint(AiTool::Codex, bounds, Some(color), list),
            LocalAiTool::GeminiCli => {
                // 4-point Gemini diamond spark
                let cx = bounds.x + bounds.width * 0.5;
                let cy = bounds.y + bounds.height * 0.5;
                let r = bounds.width.min(bounds.height) * 0.44;
                let k = r * 0.24;
                let mut pb = VectorPathBuilder::new();
                pb.move_to([cx, cy - r])
                    .quad_to([cx + k, cy - k], [cx + r, cy])
                    .quad_to([cx + k, cy + k], [cx, cy + r])
                    .quad_to([cx - k, cy + k], [cx - r, cy])
                    .quad_to([cx - k, cy - k], [cx, cy - r])
                    .close();
                list.push(DisplayCommand::FillPath {
                    path: pb.build(),
                    brush: Brush::Solid(color),
                    even_odd: false,
                });
            }
            LocalAiTool::Antigravity => {
                // Stylized delta curve / arc peak
                let cx = bounds.x + bounds.width * 0.5;
                let cy = bounds.y + bounds.height * 0.5;
                let r = bounds.width.min(bounds.height) * 0.38;
                let mut pb = VectorPathBuilder::new();
                pb.move_to([cx - r, cy + r * 0.85])
                    .line_to([cx, cy - r * 0.95])
                    .line_to([cx + r, cy + r * 0.85])
                    .move_to([cx - r * 0.55, cy + r * 0.25])
                    .line_to([cx + r * 0.55, cy + r * 0.25]);
                list.push(DisplayCommand::StrokePath {
                    path: pb.build(),
                    brush: Brush::Solid(color),
                    width: (bounds.width * 0.11).max(1.5),
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    glow: None,
                });
            }
            LocalAiTool::GitHubCopilot => {
                // Copilot visor silhouette
                let x = bounds.x + bounds.width * 0.14;
                let y = bounds.y + bounds.height * 0.30;
                let w = bounds.width * 0.72;
                let h = bounds.height * 0.40;
                list.push(DisplayCommand::StrokeRoundedRect {
                    rect: Rect::new(x, y, w, h),
                    radii: [h * 0.45; 4],
                    brush: Brush::Solid(color),
                    width: (bounds.width * 0.10).max(1.4),
                });
            }
            LocalAiTool::Pi => {
                // Greek Pi symbol strokes
                let x0 = bounds.x + bounds.width * 0.22;
                let x1 = bounds.x + bounds.width * 0.78;
                let y0 = bounds.y + bounds.height * 0.26;
                let y1 = bounds.y + bounds.height * 0.76;
                let lx = bounds.x + bounds.width * 0.38;
                let rx = bounds.x + bounds.width * 0.64;
                let mut pb = VectorPathBuilder::new();
                pb.move_to([x0, y0])
                    .line_to([x1, y0])
                    .move_to([lx, y0])
                    .line_to([lx, y1])
                    .move_to([rx, y0])
                    .line_to([rx, y1]);
                list.push(DisplayCommand::StrokePath {
                    path: pb.build(),
                    brush: Brush::Solid(color),
                    width: (bounds.width * 0.11).max(1.5),
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    glow: None,
                });
            }
        }
    }
}

impl CustomControl for LocalAiMarkIcon {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        taffy::Size {
            width: known.width.unwrap_or(20.0),
            height: known.height.unwrap_or(20.0),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, _text: &mut TextEngine) {
        Self::paint_mark(self.tool, bounds, self.color, list);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_usage_helpers_format_groups_and_local_marks() {
        assert_eq!(local_ai_tool_name(LocalAiTool::GeminiCli), "Gemini CLI");
        assert_eq!(
            local_ai_tool_name(LocalAiTool::GitHubCopilot),
            "GitHub Copilot"
        );
        assert_eq!(format_thousands(1234567), "1,234,567");
        assert_eq!(
            format_local_tokens_summary(Some(&AiLocalUsage {
                tokens: 4200,
                prompts: 3,
                sessions: 1,
            }))
            .as_deref(),
            Some("4,200 tokens · 24 h")
        );

        let limits = vec![
            AiUsageLimit::new(15.0, Some(60), None).with_group("Flash"),
            AiUsageLimit::new(40.0, Some(300), None).with_group("Flash"),
            AiUsageLimit::new(20.0, Some(10080), None).with_disabled(true),
        ];
        let grouped = ordered_limit_groups(&limits);
        assert_eq!(grouped.len(), 2);
        assert_eq!(grouped[0].0.as_deref(), Some("Flash"));
        assert_eq!(grouped[0].1[0].window_minutes, Some(300));
        assert!(grouped[1].1[0].is_disabled);

        let mut list = DisplayList::default();
        for tool in [
            LocalAiTool::ClaudeCode,
            LocalAiTool::Codex,
            LocalAiTool::GeminiCli,
            LocalAiTool::Antigravity,
            LocalAiTool::GitHubCopilot,
            LocalAiTool::Pi,
        ] {
            LocalAiMarkIcon::paint_mark(
                tool,
                Rect::new(0.0, 0.0, 18.0, 18.0),
                Color32::WHITE,
                &mut list,
            );
        }
        assert!(!list.commands.is_empty());
    }
}
