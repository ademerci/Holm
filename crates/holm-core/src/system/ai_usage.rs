use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AiTool {
    ClaudeCode,
    Codex,
}

/// Extended local AI tool set matching `Holm.Core/AiUsage.cs` 2.9.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LocalAiTool {
    ClaudeCode,
    Codex,
    GeminiCli,
    Antigravity,
    GitHubCopilot,
    Pi,
}

impl From<AiTool> for LocalAiTool {
    fn from(tool: AiTool) -> Self {
        match tool {
            AiTool::ClaudeCode => Self::ClaudeCode,
            AiTool::Codex => Self::Codex,
        }
    }
}

/// Activity found on this device during the past 24 hours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AiLocalUsage {
    pub tokens: i64,
    pub prompts: i32,
    pub sessions: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AiUsageLimit {
    pub used_percent: f64,
    pub window_minutes: Option<i32>,
    pub resets_at: Option<Timestamp>,
    pub label: Option<String>,
    pub group: Option<String>,
    pub is_disabled: bool,
}

impl AiUsageLimit {
    pub fn new(
        used_percent: f64,
        window_minutes: Option<i32>,
        resets_at: Option<Timestamp>,
    ) -> Self {
        Self {
            used_percent,
            window_minutes,
            resets_at,
            label: None,
            group: None,
            is_disabled: false,
        }
    }

    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn with_group(mut self, group: impl Into<String>) -> Self {
        self.group = Some(group.into());
        self
    }

    pub fn with_disabled(mut self, is_disabled: bool) -> Self {
        self.is_disabled = is_disabled;
        self
    }

    pub fn name(&self) -> String {
        if let Some(label) = &self.label {
            return label.clone();
        }
        match self.window_minutes {
            Some(10080) => "weekly limit".to_string(),
            Some(1440) => "daily limit".to_string(),
            Some(m) if m > 0 && m % 60 == 0 => format!("{}-hour limit", m / 60),
            Some(m) if m > 0 => format!("{m}-minute limit"),
            _ => "reported limit".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiSession {
    pub tool: AiTool,
    pub project: String,
    pub step: Option<String>,
    pub last_active: Timestamp,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AiUsageSnapshot {
    pub tool: AiTool,
    pub percent: Option<f64>,
    pub label: String,
    pub resets_at: Option<Timestamp>,
    pub tokens_in_window: i64,
    pub active: Vec<AiSession>,
    pub is_limit: bool,
    pub limits: Vec<AiUsageLimit>,
    pub reported_at: Option<Timestamp>,
    pub is_stale: bool,
    pub week_percent: Option<f64>,
    pub busiest_tokens: i64,
}

/// Usage reading for any of the 6 local AI tools (`ClaudeCode`, `Codex`, `GeminiCli`,
/// `Antigravity`, `GitHubCopilot`, `Pi`), pairing optional 24-hour local activity with
/// Claude/Codex snapshot fields when applicable.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalAiUsageSnapshot {
    pub tool: LocalAiTool,
    pub local_usage: Option<AiLocalUsage>,
    pub snapshot: Option<AiUsageSnapshot>,
}

/// Top-level entry points and line-level test helpers matching `Holm.Core/AiUsage.cs`.
pub struct AiUsage;

impl AiUsage {
    pub const ACTIVE_WITHIN: SignedDuration = SignedDuration::from_mins(5);

    pub fn read_claude_code(claude_dir: &Path, now_utc: Timestamp) -> Option<AiUsageSnapshot> {
        AiUsageReader::new(AiTool::ClaudeCode, claude_dir).read(now_utc)
    }

    pub fn read_codex(codex_dir: &Path, now_utc: Timestamp) -> Option<AiUsageSnapshot> {
        AiUsageReader::new(AiTool::Codex, codex_dir).read(now_utc)
    }

    pub fn claude_windows<'a>(
        lines: impl IntoIterator<Item = &'a str>,
        now_utc: Timestamp,
    ) -> (i64, Option<Timestamp>, i64) {
        let mut log = AiLog::default();
        for line in lines {
            AiUsageReader::parse_claude(&mut log, line.as_bytes());
        }
        log.usage.sort_by_key(|(ts, _)| *ts);
        AiUsageReader::windows(&log.usage, now_utc)
    }

    pub fn claude_step<'a>(lines: impl IntoIterator<Item = &'a str>) -> Option<String> {
        let mut log = AiLog::default();
        for line in lines {
            AiUsageReader::parse_claude(&mut log, line.as_bytes());
        }
        Some(log.shown_step())
    }

    pub fn codex_limits<'a>(
        lines: impl IntoIterator<Item = &'a str>,
    ) -> (Option<f64>, Option<f64>, Option<Timestamp>) {
        let mut log = AiLog::default();
        for line in lines {
            AiUsageReader::parse_codex(&mut log, line.as_bytes());
        }
        (log.primary, log.secondary, log.resets_at)
    }

    pub fn codex_step<'a>(lines: impl IntoIterator<Item = &'a str>) -> Option<String> {
        let mut log = AiLog::default();
        for line in lines {
            AiUsageReader::parse_codex(&mut log, line.as_bytes());
        }
        log.tool_step
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AiLocalEvent {
    at: Timestamp,
    tokens: i64,
    is_prompt: bool,
}

#[derive(Debug, Default)]
struct AiLog {
    offset: u64,
    length: u64,
    last_write: Timestamp,
    subagent: bool,
    cwd: Option<String>,
    tool_step: Option<String>,
    last_was_user: bool,
    ended: bool,

    // Claude Code
    usage: Vec<(Timestamp, i64)>,
    ids: HashMap<String, usize>,

    // Codex
    primary: Option<f64>,
    secondary: Option<f64>,
    limits: Vec<AiUsageLimit>,
    limits_at: Option<Timestamp>,
    resets_at: Option<Timestamp>,
    week_resets_at: Option<Timestamp>,
    total_tokens: i64,

    // Local tools (GeminiCli, Antigravity, GitHubCopilot, Pi)
    local_events: HashMap<String, AiLocalEvent>,
}

impl AiLog {
    fn shown_step(&self) -> String {
        self.tool_step.clone().unwrap_or_else(|| {
            if self.last_was_user {
                "Thinking".to_string()
            } else {
                "Writing".to_string()
            }
        })
    }

    fn forget(&mut self) {
        self.offset = 0;
        self.usage.clear();
        self.ids.clear();
        self.tool_step = None;
        self.primary = None;
        self.secondary = None;
        self.limits.clear();
        self.limits_at = None;
        self.resets_at = None;
        self.week_resets_at = None;
        self.total_tokens = 0;
        self.local_events.clear();
    }
}

/// Incremental log reader for Claude Code and Codex JSONL logs.
pub struct AiUsageReader {
    pub first_read: u64,
    inner: LocalAiUsageReader,
}

impl AiUsageReader {
    pub const DEFAULT_FIRST_READ: u64 = 8 * 1024 * 1024;
    pub const KEPT: SignedDuration = SignedDuration::from_hours(7 * 24);
    pub const WINDOW: SignedDuration = SignedDuration::from_hours(5);

    pub fn new(tool: AiTool, dir: impl AsRef<Path>) -> Self {
        Self {
            first_read: Self::DEFAULT_FIRST_READ,
            inner: LocalAiUsageReader::new(tool.into(), dir),
        }
    }

    pub fn read(&mut self, now_utc: Timestamp) -> Option<AiUsageSnapshot> {
        self.inner.first_read = self.first_read;
        self.inner.read(now_utc)?.snapshot
    }

    fn parse_claude(log: &mut AiLog, line: &[u8]) {
        LocalAiUsageReader::parse_claude(log, line);
    }

    fn parse_codex(log: &mut AiLog, line: &[u8]) {
        LocalAiUsageReader::parse_codex(log, line);
    }

    pub(crate) fn windows(
        sorted: &[(Timestamp, i64)],
        now_utc: Timestamp,
    ) -> (i64, Option<Timestamp>, i64) {
        LocalAiUsageReader::windows(sorted, now_utc)
    }
}

/// Incremental log reader for all 6 local AI coding tools (`ClaudeCode`, `Codex`, `GeminiCli`,
/// `Antigravity`, `GitHubCopilot`, `Pi`).
pub struct LocalAiUsageReader {
    pub first_read: u64,
    tool: LocalAiTool,
    dir: PathBuf,
    logs: HashMap<String, AiLog>,
}

impl LocalAiUsageReader {
    pub const DEFAULT_FIRST_READ: u64 = 8 * 1024 * 1024;
    pub const KEPT: SignedDuration = SignedDuration::from_hours(7 * 24);
    pub const LOCAL_WINDOW: SignedDuration = SignedDuration::from_hours(24);
    pub const WINDOW: SignedDuration = SignedDuration::from_hours(5);
    const QUIET_BUSIEST: i64 = 2_000_000;

    pub fn new(tool: LocalAiTool, dir: impl AsRef<Path>) -> Self {
        Self {
            first_read: Self::DEFAULT_FIRST_READ,
            tool,
            dir: dir.as_ref().to_path_buf(),
            logs: HashMap::new(),
        }
    }

    pub fn read(&mut self, now_utc: Timestamp) -> Option<LocalAiUsageSnapshot> {
        if self.dir.as_os_str().is_empty() {
            self.logs.clear();
            return None;
        }

        let max_age = match self.tool {
            LocalAiTool::ClaudeCode | LocalAiTool::Codex => Self::KEPT,
            _ => Self::LOCAL_WINDOW,
        };

        let mut seen: HashSet<String> = HashSet::new();
        let discovered = collect_session_files(&self.dir, self.tool);

        for (path, mtime, len) in discovered {
            if mtime.duration_until(now_utc) > max_age {
                continue;
            }
            let key = path.to_string_lossy().to_lowercase();
            seen.insert(key.clone());
            let log = self.logs.entry(key).or_insert_with(|| {
                let path_lower = path.to_string_lossy().to_lowercase();
                AiLog {
                    subagent: path_lower.contains("/subagents/")
                        || path_lower.contains("\\subagents\\"),
                    ..Default::default()
                }
            });
            if self.tool == LocalAiTool::GeminiCli
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            {
                Self::update_gemini_snapshot(&path, mtime, len, self.first_read, log);
            } else {
                Self::update_file(&path, mtime, len, self.tool, self.first_read, log);
            }
        }

        self.logs.retain(|k, _| seen.contains(k));
        if self.logs.is_empty() {
            return None;
        }
        match self.tool {
            LocalAiTool::ClaudeCode => {
                let snap = self.build_claude(now_utc);
                Some(LocalAiUsageSnapshot {
                    tool: LocalAiTool::ClaudeCode,
                    local_usage: None,
                    snapshot: Some(snap),
                })
            }
            LocalAiTool::Codex => {
                let snap = self.build_codex(now_utc);
                Some(LocalAiUsageSnapshot {
                    tool: LocalAiTool::Codex,
                    local_usage: None,
                    snapshot: Some(snap),
                })
            }
            _ => self.local_activity(now_utc),
        }
    }

    fn local_activity(&self, now_utc: Timestamp) -> Option<LocalAiUsageSnapshot> {
        let cutoff = now_utc - Self::LOCAL_WINDOW;
        let mut tokens: i64 = 0;
        let mut prompts: i32 = 0;
        let mut sessions: i32 = 0;
        let mut counted: HashSet<String> = HashSet::new();

        for log in self.logs.values() {
            let mut used = false;
            for (key, entry) in &log.local_events {
                if entry.at < cutoff || entry.at > now_utc {
                    continue;
                }
                if self.tool == LocalAiTool::GitHubCopilot && !counted.insert(key.clone()) {
                    continue;
                }
                if entry.is_prompt {
                    prompts += 1;
                }
                tokens += entry.tokens;
                used = true;
            }
            if used {
                sessions += 1;
            }
        }

        if sessions == 0 {
            None
        } else {
            Some(LocalAiUsageSnapshot {
                tool: self.tool,
                local_usage: Some(AiLocalUsage {
                    tokens,
                    prompts,
                    sessions,
                }),
                snapshot: None,
            })
        }
    }

    fn update_gemini_snapshot(
        path: &Path,
        last_write: Timestamp,
        hint_len: u64,
        first_read: u64,
        log: &mut AiLog,
    ) {
        if hint_len > first_read * 4 || (hint_len == log.length && last_write == log.last_write) {
            return;
        }
        let Ok(mut file) = File::open(path) else {
            return;
        };
        let Ok(meta) = file.metadata() else {
            return;
        };
        let length = meta.len();
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| Timestamp::try_from(t).ok())
            .unwrap_or(last_write);
        if length > first_read * 4 || (length == log.length && mtime == log.last_write) {
            return;
        }
        let mut raw = Vec::new();
        if file.read_to_end(&mut raw).is_err() {
            return;
        }
        let Ok(doc) = serde_json::from_slice::<Value>(&raw) else {
            return;
        };
        log.local_events.clear();
        read_gemini_messages(&mut log.local_events, &doc);
        log.length = length;
        log.last_write = mtime;
    }

    fn update_file(
        path: &Path,
        last_write: Timestamp,
        hint_len: u64,
        tool: LocalAiTool,
        first_read: u64,
        log: &mut AiLog,
    ) {
        if hint_len == log.length && last_write == log.last_write {
            return;
        }
        let Ok(mut file) = File::open(path) else {
            return;
        };
        let Ok(meta) = file.metadata() else {
            return;
        };
        let length = meta.len();
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| Timestamp::try_from(t).ok())
            .unwrap_or(last_write);
        if length == log.length && mtime == log.last_write {
            return;
        }
        if length <= log.length || tool == LocalAiTool::Antigravity {
            log.forget();
        }
        let mut start = log.offset;
        let mut mid_line = false;
        if start == 0 && length > first_read {
            start = length - first_read;
            mid_line = true;
            if tool == LocalAiTool::Codex {
                let head_end = length.min(64 * 1024);
                Self::read_lines(&mut file, 0, head_end, false, false, |line| {
                    Self::parse_codex(log, line);
                });
            }
        }
        let include_last = tool == LocalAiTool::Antigravity;
        log.offset = Self::read_lines(&mut file, start, length, mid_line, include_last, |line| {
            match tool {
                LocalAiTool::ClaudeCode => Self::parse_claude(log, line),
                LocalAiTool::Codex => Self::parse_codex(log, line),
                _ => Self::parse_local(tool, log, line),
            }
        });
        log.length = length;
        log.last_write = mtime;
    }

    fn read_lines(
        file: &mut File,
        start: u64,
        end: u64,
        mut skip_first: bool,
        include_last_line: bool,
        mut handle: impl FnMut(&[u8]),
    ) -> u64 {
        if file.seek(SeekFrom::Start(start)).is_err() {
            return start;
        }
        let mut buf = vec![0u8; 128 * 1024];
        let mut carry: Vec<u8> = Vec::new();
        let mut consumed = start;
        let mut position = start;
        while position < end {
            let to_read = buf.len().min((end - position) as usize);
            let Ok(read) = file.read(&mut buf[..to_read]) else {
                break;
            };
            if read == 0 {
                break;
            }
            let mut from = 0usize;
            while from < read {
                let Some(rel) = buf[from..read].iter().position(|&b| b == b'\n') else {
                    break;
                };
                let newline = from + rel;
                if skip_first {
                    skip_first = false;
                } else if !carry.is_empty() {
                    carry.extend_from_slice(&buf[from..newline]);
                    handle(trim_cr(&carry));
                } else {
                    handle(trim_cr(&buf[from..newline]));
                }
                carry.clear();
                from = newline + 1;
                consumed = position + from as u64;
            }
            if from < read && !skip_first {
                carry.extend_from_slice(&buf[from..read]);
            }
            position += read as u64;
        }
        if include_last_line && !carry.is_empty() {
            handle(trim_cr(&carry));
        }
        consumed
    }

    fn parse_local(tool: LocalAiTool, log: &mut AiLog, line: &[u8]) {
        if tool == LocalAiTool::GitHubCopilot
            && !contains_bytes(line, br#""session.usage_record""#)
            && !contains_bytes(line, br#""user.message""#)
        {
            return;
        }
        if tool == LocalAiTool::Antigravity
            && !contains_bytes(line, br#""PLANNER_RESPONSE""#)
            && !contains_bytes(line, br#""USER_INPUT""#)
        {
            return;
        }
        let Ok(root) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        match tool {
            LocalAiTool::GeminiCli => {
                if let Some(set_obj) = root.get("$set") {
                    read_gemini_messages(&mut log.local_events, set_obj);
                }
                read_gemini_message(&mut log.local_events, &root);
            }
            LocalAiTool::Antigravity => read_antigravity_step(log, &root),
            LocalAiTool::GitHubCopilot => read_copilot_event(log, &root),
            LocalAiTool::Pi => read_pi_message(log, &root),
            LocalAiTool::ClaudeCode | LocalAiTool::Codex => {}
        }
    }

    fn parse_claude(log: &mut AiLog, line: &[u8]) {
        if !contains_bytes(line, br#""type":"assistant""#) {
            if !contains_bytes(line, br#""type":"user""#) {
                return;
            }
            log.last_was_user = true;
            log.ended = false;
            if log.cwd.is_none() {
                log.cwd = quick_string(line, br#""cwd":""#);
            }
            return;
        }
        let Ok(root) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        if json_str(&root, "type") != Some("assistant") {
            return;
        }
        let Some(message) = root.get("message").filter(|v| v.is_object()) else {
            return;
        };

        if let Some(cwd) = json_str(&root, "cwd")
            && !cwd.is_empty()
        {
            log.cwd = Some(cwd.to_string());
        }
        log.last_was_user = false;
        log.ended = json_str(message, "stop_reason").is_some_and(|s| s != "tool_use");

        if let Some(content) = message.get("content").and_then(|v| v.as_array()) {
            for block in content {
                if json_str(block, "type") == Some("tool_use")
                    && let Some(name) = json_str(block, "name")
                    && !name.is_empty()
                {
                    let input = block.get("input");
                    log.tool_step = Some(claude_step_text(name, input));
                }
            }
        }

        let Some(usage) = message.get("usage").filter(|v| v.is_object()) else {
            return;
        };
        let Some(at) = json_time(&root, "timestamp") else {
            return;
        };
        let tokens = json_i64(usage, "input_tokens")
            + json_i64(usage, "cache_creation_input_tokens")
            + json_i64(usage, "output_tokens");
        if let Some(id) = json_str(message, "id")
            && !id.is_empty()
        {
            if let Some(&idx) = log.ids.get(id)
                && idx < log.usage.len()
            {
                log.usage[idx].1 = tokens;
                return;
            }
            if log.ids.len() > 512 {
                log.ids.clear();
            }
            log.ids.insert(id.to_string(), log.usage.len());
        }
        log.usage.push((at, tokens));
    }

    fn build_claude(&mut self, now_utc: Timestamp) -> AiUsageSnapshot {
        let oldest = now_utc - Self::KEPT;
        let one_day = SignedDuration::from_hours(24);
        let mut all: Vec<(Timestamp, i64)> = Vec::new();
        for log in self.logs.values_mut() {
            if let Some(first) = log.usage.first()
                && first.0 < oldest - one_day
            {
                log.usage.retain(|(ts, _)| *ts >= oldest);
                log.ids.clear();
            }
            for &(ts, tok) in &log.usage {
                if ts >= oldest {
                    all.push((ts, tok));
                }
            }
        }
        all.sort_by_key(|(ts, _)| *ts);
        let (tokens, start, busiest) = Self::windows(&all, now_utc);
        let percent = if tokens <= 0 {
            0.0
        } else {
            let raw = (tokens as f64) * 100.0 / (Self::QUIET_BUSIEST.max(busiest) as f64);
            ((raw * 10.0).round() / 10.0).min(100.0)
        };
        let label = if tokens <= 0 {
            "Quiet right now".to_string()
        } else {
            format!("{:.0} % of your busiest 5 hours", percent.round())
        };
        AiUsageSnapshot {
            tool: AiTool::ClaudeCode,
            percent: Some(percent),
            label,
            resets_at: start.map(|s| s + Self::WINDOW),
            tokens_in_window: tokens,
            active: self.sessions(now_utc),
            is_limit: false,
            limits: Vec::new(),
            reported_at: None,
            is_stale: false,
            week_percent: None,
            busiest_tokens: busiest,
        }
    }

    pub(crate) fn windows(
        sorted: &[(Timestamp, i64)],
        now_utc: Timestamp,
    ) -> (i64, Option<Timestamp>, i64) {
        let mut busiest: i64 = 0;
        let mut current: i64 = 0;
        let mut current_start: Option<Timestamp> = None;
        let mut sum: i64 = 0;
        let mut start = Timestamp::UNIX_EPOCH;
        let mut end = Timestamp::UNIX_EPOCH;
        let mut open = false;

        let close = |open: bool,
                     sum: i64,
                     start: Timestamp,
                     end: Timestamp,
                     busiest: &mut i64,
                     current: &mut i64,
                     current_start: &mut Option<Timestamp>| {
            if !open {
                return;
            }
            *busiest = (*busiest).max(sum);
            if now_utc >= start && now_utc < end {
                *current = sum;
                *current_start = Some(start);
            }
        };

        for &(at, tokens) in sorted {
            if !open || at >= end {
                close(
                    open,
                    sum,
                    start,
                    end,
                    &mut busiest,
                    &mut current,
                    &mut current_start,
                );
                let dt = at.to_zoned(TimeZone::UTC);
                let hour_start = dt
                    .date()
                    .at(dt.hour(), 0, 0, 0)
                    .to_zoned(TimeZone::UTC)
                    .map(|z| z.timestamp())
                    .unwrap_or(at);
                start = hour_start;
                end = start + Self::WINDOW;
                sum = 0;
                open = true;
            }
            sum += tokens;
        }
        close(
            open,
            sum,
            start,
            end,
            &mut busiest,
            &mut current,
            &mut current_start,
        );
        (current, current_start, busiest)
    }

    fn parse_codex(log: &mut AiLog, line: &[u8]) {
        let limits = contains_bytes(line, br#""token_count""#);
        let meta = !limits && contains_bytes(line, br#""session_meta""#);
        let call = !limits
            && !meta
            && (contains_bytes(line, br#""function_call""#)
                || contains_bytes(line, br#""local_shell_call""#)
                || contains_bytes(line, br#""custom_tool_call""#));
        if !limits && !meta && !call {
            if contains_bytes(line, br#""task_complete""#)
                || contains_bytes(line, br#""turn_aborted""#)
            {
                log.ended = true;
            } else if contains_bytes(line, br#""task_started""#)
                || contains_bytes(line, br#""user_message""#)
            {
                log.ended = false;
            }
            return;
        }
        let Ok(root) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        let Some(payload) = root.get("payload").filter(|v| v.is_object()) else {
            return;
        };
        let top_type = json_str(&root, "type");
        let kind = json_str(payload, "type");

        if top_type == Some("session_meta") {
            if let Some(cwd) = json_str(payload, "cwd")
                && !cwd.is_empty()
            {
                log.cwd = Some(cwd.to_string());
            }
        } else if kind == Some("token_count") {
            let info = payload.get("info").filter(|v| v.is_object());
            if let Some(info_obj) = info
                && let Some(total) = info_obj.get("total_token_usage")
            {
                let sum = json_i64(total, "total_tokens");
                if sum > 0 {
                    log.total_tokens = sum;
                }
            }
            let rates = payload
                .get("rate_limits")
                .filter(|v| v.is_object())
                .or_else(|| info.and_then(|i| i.get("rate_limits")).filter(|v| v.is_object()));
            let Some(rates) = rates else {
                return;
            };
            let at = json_time(&root, "timestamp");
            log.limits_at = at;
            log.limits.clear();
            let primary = parse_codex_limit(rates, "primary", at);
            let secondary = parse_codex_limit(rates, "secondary", at);
            if let Some(ref p) = primary {
                log.limits.push(p.clone());
            }
            if let Some(ref s) = secondary {
                log.limits.push(s.clone());
            }
            log.primary = primary.as_ref().map(|l| l.used_percent);
            log.resets_at = primary.as_ref().and_then(|l| l.resets_at);
            log.secondary = secondary.as_ref().map(|l| l.used_percent);
            log.week_resets_at = secondary.as_ref().and_then(|l| l.resets_at);
        } else if call
            && matches!(
                kind,
                Some("function_call" | "local_shell_call" | "custom_tool_call")
            )
        {
            log.ended = false;
            let name = json_str(payload, "name").unwrap_or(if kind == Some("local_shell_call") {
                "shell"
            } else {
                "tool"
            });
            let cmd = codex_command(payload);
            let full = match cmd {
                Some(c) if !c.is_empty() => format!("{name}: {}", cut(&c, 40)),
                _ => name.to_string(),
            };
            log.tool_step = Some(cut(&full, 60));
        }
    }

    fn build_codex(&self, now_utc: Timestamp) -> AiUsageSnapshot {
        let newest = self
            .logs
            .values()
            .filter(|l| l.limits_at.is_some())
            .max_by_key(|l| l.limits_at);
        let limits: Vec<AiUsageLimit> = newest.map(|l| l.limits.clone()).unwrap_or_default();
        let first = limits.first();
        let stale = newest.and_then(|l| l.limits_at).is_some_and(|at| {
            at.duration_until(now_utc) > SignedDuration::from_mins(15)
                || limits
                    .iter()
                    .any(|l| l.resets_at.is_some_and(|r| r <= now_utc))
        });
        let tokens: i64 = self
            .logs
            .values()
            .filter(|l| l.last_write.duration_until(now_utc) <= Self::WINDOW)
            .map(|l| l.total_tokens)
            .sum();
        let label = match first {
            None => "No limits reported yet".to_string(),
            Some(l) => format!("of the {}", l.name()),
        };
        let week_percent = limits
            .iter()
            .find(|l| l.window_minutes == Some(10080))
            .map(|l| l.used_percent);
        AiUsageSnapshot {
            tool: AiTool::Codex,
            percent: first.map(|l| l.used_percent),
            label,
            resets_at: first.and_then(|l| l.resets_at),
            tokens_in_window: tokens,
            active: self.sessions(now_utc),
            is_limit: true,
            limits,
            reported_at: newest.and_then(|l| l.limits_at),
            is_stale: stale,
            week_percent,
            busiest_tokens: 0,
        }
    }

    fn sessions(&self, now_utc: Timestamp) -> Vec<AiSession> {
        let tool = match self.tool {
            LocalAiTool::ClaudeCode => AiTool::ClaudeCode,
            _ => AiTool::Codex,
        };
        let mut active: Vec<&AiLog> = self
            .logs
            .values()
            .filter(|l| {
                !l.subagent
                    && !l.ended
                    && l.last_write.duration_until(now_utc) <= AiUsage::ACTIVE_WITHIN
            })
            .collect();
        active.sort_by_key(|a| std::cmp::Reverse(a.last_write));
        active
            .into_iter()
            .map(|l| AiSession {
                tool,
                project: project_name(l.cwd.as_deref()),
                step: Some(match self.tool {
                    LocalAiTool::ClaudeCode => l.shown_step(),
                    _ => l
                        .tool_step
                        .clone()
                        .unwrap_or_else(|| "Working".to_string()),
                }),
                last_active: l.last_write,
            })
            .collect()
    }
}

fn is_reparse_or_symlink(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

fn file_info_tuple(path: PathBuf) -> Option<(PathBuf, Timestamp, u64)> {
    let meta = fs::symlink_metadata(&path).ok()?;
    if is_reparse_or_symlink(&meta) || !meta.is_file() {
        return None;
    }
    let modified = meta.modified().ok()?;
    let ts = Timestamp::try_from(modified).ok()?;
    Some((path, ts, meta.len()))
}

fn child_directories(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !is_reparse_or_symlink(&meta) && meta.is_dir() {
            dirs.push(path);
        }
    }
    dirs
}

fn collect_session_files(dir: &Path, tool: LocalAiTool) -> Vec<(PathBuf, Timestamp, u64)> {
    let mut out = Vec::new();
    match tool {
        LocalAiTool::GeminiCli => {
            for project in child_directories(&dir.join("tmp")) {
                let chats = project.join("chats");
                let Ok(entries) = fs::read_dir(&chats) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let path = entry.path();
                    let name = entry.file_name().to_string_lossy().to_lowercase();
                    if !name.starts_with("session-") {
                        continue;
                    }
                    if name.ends_with(".jsonl") {
                        if let Some(info) = file_info_tuple(path) {
                            out.push(info);
                        }
                    } else if name.ends_with(".json")
                        && !path.with_extension("jsonl").exists()
                        && let Some(info) = file_info_tuple(path)
                    {
                        out.push(info);
                    }
                }
            }
        }
        LocalAiTool::Antigravity => {
            for surface in ["antigravity", "antigravity-ide", "antigravity-cli"] {
                for conversation in child_directories(&dir.join(surface).join("brain")) {
                    let logs = conversation.join(".system_generated").join("logs");
                    let primary = logs.join("transcript.jsonl");
                    if let Some(info) = file_info_tuple(primary) {
                        out.push(info);
                    } else {
                        let fallback = logs.join("transcript_full.jsonl");
                        if let Some(info) = file_info_tuple(fallback) {
                            out.push(info);
                        }
                    }
                }
            }
        }
        LocalAiTool::GitHubCopilot => {
            for session in child_directories(&dir.join("session-state")) {
                if let Some(info) = file_info_tuple(session.join("events.jsonl")) {
                    out.push(info);
                }
            }
        }
        LocalAiTool::Pi => {
            collect_matching_files(dir, tool, &mut out);
        }
        LocalAiTool::ClaudeCode => {
            collect_matching_files(&dir.join("projects"), tool, &mut out);
        }
        LocalAiTool::Codex => {
            collect_matching_files(&dir.join("sessions"), tool, &mut out);
        }
    }
    out
}

fn collect_matching_files(dir: &Path, tool: LocalAiTool, out: &mut Vec<(PathBuf, Timestamp, u64)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if is_reparse_or_symlink(&meta) {
            continue;
        }
        if meta.is_dir() {
            collect_matching_files(&path, tool, out);
        } else if meta.is_file() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let matches = match tool {
                LocalAiTool::Codex => name.starts_with("rollout-") && name.ends_with(".jsonl"),
                _ => name.ends_with(".jsonl"),
            };
            if matches
                && let Ok(modified) = meta.modified()
                && let Ok(ts) = Timestamp::try_from(modified)
            {
                out.push((path, ts, meta.len()));
            }
        }
    }
}

fn read_gemini_messages(events: &mut HashMap<String, AiLocalEvent>, root: &Value) {
    let Some(messages) = root.get("messages").and_then(|v| v.as_array()) else {
        return;
    };
    for message in messages {
        read_gemini_message(events, message);
    }
}

fn read_gemini_message(events: &mut HashMap<String, AiLocalEvent>, message: &Value) {
    if json_str(message, "type") != Some("gemini") {
        return;
    }
    let Some(at) = json_time(message, "timestamp") else {
        return;
    };
    let Some(id) = json_str(message, "id") else {
        return;
    };
    let tokens = message
        .get("tokens")
        .map(|t| token_count(t, "total"))
        .unwrap_or(0);
    if tokens > 0 {
        events.insert(
            id.to_string(),
            AiLocalEvent {
                at,
                tokens,
                is_prompt: false,
            },
        );
    }
}

fn read_antigravity_step(log: &mut AiLog, root: &Value) {
    let Some(stamp) = json_str(root, "created_at") else {
        return;
    };
    let Some(at) = json_time(root, "created_at") else {
        return;
    };
    if json_str(root, "status") != Some("DONE") {
        return;
    }
    let Some(step_val) = root.get("step_index").filter(|v| v.is_number()) else {
        return;
    };
    let kind = json_str(root, "type");
    let source = json_str(root, "source");
    let prompt = kind == Some("USER_INPUT") && source == Some("USER_EXPLICIT");
    let tokens = if kind == Some("PLANNER_RESPONSE") && source == Some("MODEL") {
        token_count(root, "input_tokens")
            + token_count(root, "cache_read_tokens")
            + token_count(root, "output_tokens")
    } else {
        0
    };
    if prompt || tokens > 0 {
        let key = format!("{step_val}:{stamp}");
        log.local_events.insert(
            key,
            AiLocalEvent {
                at,
                tokens,
                is_prompt: prompt,
            },
        );
    }
}

fn read_copilot_event(log: &mut AiLog, root: &Value) {
    let Some(at) = json_time(root, "timestamp") else {
        return;
    };
    let Some(id) = json_str(root, "id") else {
        return;
    };
    let Some(data) = root.get("data").filter(|v| v.is_object()) else {
        return;
    };
    match json_str(root, "type") {
        Some("user.message") => {
            if json_str(data, "parentAgentTaskId").is_none_or(str::is_empty) {
                let msg_id = json_str(data, "messageId").unwrap_or(id);
                log.local_events.insert(
                    format!("prompt:{msg_id}"),
                    AiLocalEvent {
                        at,
                        tokens: 0,
                        is_prompt: true,
                    },
                );
            }
        }
        Some("session.usage_record") => {
            if let Some(usage) = data.get("usage").filter(|v| v.is_object()) {
                let usage_id = usage
                    .get("accounting")
                    .and_then(|a| json_str(a, "usageId"))
                    .unwrap_or(id);
                let tokens = token_count(usage, "inputTokens") + token_count(usage, "outputTokens");
                if tokens > 0 {
                    log.local_events.insert(
                        format!("usage:{usage_id}"),
                        AiLocalEvent {
                            at,
                            tokens,
                            is_prompt: false,
                        },
                    );
                }
            }
        }
        _ => {}
    }
}

fn read_pi_message(log: &mut AiLog, root: &Value) {
    let Some(at) = json_time(root, "timestamp") else {
        return;
    };
    let Some(id) = json_str(root, "id") else {
        return;
    };
    let kind = json_str(root, "type");
    if matches!(kind, Some("compaction" | "branch_summary")) {
        let summary_tokens = root
            .get("usage")
            .map(|u| token_count(u, "totalTokens"))
            .unwrap_or(0);
        if summary_tokens > 0 {
            log.local_events.insert(
                id.to_string(),
                AiLocalEvent {
                    at,
                    tokens: summary_tokens,
                    is_prompt: false,
                },
            );
        }
        return;
    }
    if kind != Some("message") {
        return;
    }
    let Some(message) = root.get("message").filter(|v| v.is_object()) else {
        return;
    };
    let role = json_str(message, "role");
    let tokens = if role == Some("assistant") {
        message
            .get("usage")
            .map(|u| token_count(u, "totalTokens"))
            .unwrap_or(0)
    } else {
        0
    };
    if role == Some("user") || tokens > 0 {
        log.local_events.insert(
            id.to_string(),
            AiLocalEvent {
                at,
                tokens,
                is_prompt: role == Some("user"),
            },
        );
    }
}

fn token_count(element: &Value, key: &str) -> i64 {
    let Some(v) = element.as_object().and_then(|o| o.get(key)) else {
        return 0;
    };
    if let Some(n) = v.as_i64()
        && n > 0
        && n <= i32::MAX as i64
    {
        n
    } else {
        0
    }
}

fn trim_cr(line: &[u8]) -> &[u8] {
    if line.last() == Some(&b'\r') {
        &line[..line.len() - 1]
    } else {
        line
    }
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn claude_step_text(mut name: &str, input: Option<&Value>) -> String {
    if name.starts_with("mcp__")
        && let Some(cut_idx) = name.rfind("__")
        && cut_idx > 4
    {
        name = &name[cut_idx + 2..];
    }
    let detail: Option<String> = input.filter(|v| v.is_object()).and_then(|obj| {
        if let Some(d) = json_str(obj, "description")
            && !d.is_empty()
        {
            Some(d.to_string())
        } else if let Some(f) = json_str(obj, "file_path")
            && !f.is_empty()
        {
            Some(file_name_of(f))
        } else if let Some(c) = json_str(obj, "command")
            && !c.is_empty()
        {
            Some(cut(&one_line(c), 40))
        } else if let Some(p) = json_str(obj, "pattern")
            && !p.is_empty()
        {
            Some(cut(&one_line(p), 40))
        } else {
            None
        }
    });
    match detail {
        None => cut(name, 60),
        Some(d) => cut(&format!("{name}: {}", one_line(&d)), 60),
    }
}

fn parse_codex_limit(rates: &Value, name: &str, at: Option<Timestamp>) -> Option<AiUsageLimit> {
    let limit = rates.get(name)?.as_object()?;
    let used = limit.get("used_percent")?.as_f64()?;
    if !used.is_finite() {
        return None;
    }
    let resets = if let Some(unix) = limit.get("resets_at").and_then(|v| v.as_i64()) {
        Timestamp::from_second(unix).ok()
    } else if let (Some(ts), Some(secs)) = (
        at,
        limit.get("resets_in_seconds").and_then(|v| v.as_f64()),
    ) {
        let nanos = (secs * 1_000_000_000.0).round() as i64;
        Some(ts + SignedDuration::from_nanos(nanos))
    } else {
        None
    };
    let window_minutes = limit
        .get("window_minutes")
        .and_then(|v| v.as_i64())
        .and_then(|v| i32::try_from(v).ok())
        .filter(|&v| v > 0);
    Some(AiUsageLimit::new(
        used.clamp(0.0, 100.0),
        window_minutes,
        resets,
    ))
}

fn codex_command(payload: &Value) -> Option<String> {
    let parsed_doc: Option<Value> = payload
        .get("arguments")
        .and_then(|v| v.as_str())
        .and_then(|s| serde_json::from_str::<Value>(s).ok());
    let args = parsed_doc.as_ref().or_else(|| payload.get("action"))?;
    let cmd = args.as_object()?.get("command")?;
    match cmd {
        Value::String(s) => Some(one_line(s)),
        Value::Array(arr) => {
            let parts: Vec<&str> = arr.iter().filter_map(|v| v.as_str()).collect();
            Some(one_line(&parts.join(" ")))
        }
        _ => None,
    }
}

fn file_name_of(path: &str) -> String {
    let trimmed = path.trim_end_matches(['\\', '/']);
    let name = match trimmed.rfind(['\\', '/']) {
        Some(pos) => &trimmed[pos + 1..],
        None => trimmed,
    };
    if name.len() == 2 && name.as_bytes()[1] == b':' {
        String::new()
    } else {
        name.to_string()
    }
}

fn project_name(cwd: Option<&str>) -> String {
    let Some(c) = cwd else {
        return "A session".to_string();
    };
    if c.trim().is_empty() {
        return "A session".to_string();
    }
    let name = file_name_of(c);
    if name.is_empty() {
        "A session".to_string()
    } else {
        name
    }
}

fn json_str<'a>(val: &'a Value, name: &str) -> Option<&'a str> {
    val.as_object()?.get(name)?.as_str()
}

fn json_i64(val: &Value, name: &str) -> i64 {
    let Some(v) = val.as_object().and_then(|o| o.get(name)) else {
        return 0;
    };
    if let Some(i) = v.as_i64() {
        i
    } else if let Some(f) = v.as_f64() {
        f as i64
    } else {
        0
    }
}

fn json_time(val: &Value, name: &str) -> Option<Timestamp> {
    json_str(val, name)?.parse::<Timestamp>().ok()
}

fn quick_string(line: &[u8], key: &[u8]) -> Option<String> {
    let pos = line.windows(key.len()).position(|w| w == key)?;
    let rest = &line[pos + key.len() - 1..]; // starting at opening '"'
    let mut i = 1usize;
    while i < rest.len() && i < 1024 {
        if rest[i] == b'\\' {
            i += 2;
            continue;
        }
        if rest[i] == b'"' {
            return serde_json::from_slice::<String>(&rest[..=i]).ok();
        }
        i += 1;
    }
    None
}

fn one_line(text: &str) -> String {
    text.replace("\r\n", " ")
        .replace(['\r', '\n'], " ")
        .trim()
        .to_string()
}

fn cut(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let prefix: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{}…", prefix.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claude_line(
        time: &str,
        id: &str,
        input: i64,
        output: i64,
        content: &str,
        stop: Option<&str>,
    ) -> String {
        let stop_part = match stop {
            Some(s) => format!(r#""stop_reason":"{s}","#),
            None => String::new(),
        };
        format!(
            r#"{{"type":"assistant","timestamp":"{time}","cwd":"C:\\work\\Holm","message":{{"id":"{id}",{stop_part}"usage":{{"input_tokens":{input},"cache_creation_input_tokens":0,"cache_read_input_tokens":99999,"output_tokens":{output}}},"content":{content}}}}}"#
        )
    }

    fn codex_limits_line(time: &str, used: f64, resets_in: i64) -> String {
        format!(
            r#"{{"timestamp":"{time}","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"total_tokens":1200}}}},"rate_limits":{{"primary":{{"used_percent":{used:.1},"window_minutes":300,"resets_in_seconds":{resets_in}}},"secondary":{{"used_percent":12.5,"resets_in_seconds":400000}}}}}}}}"#
        )
    }

    fn make_temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "holm-ai-test-{name}-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn claude_windows_dedup_and_steps() {
        let lines = [
            claude_line("2026-11-15T09:20:00Z", "a", 100, 50, "[]", None),
            claude_line("2026-11-15T09:20:01Z", "a", 100, 50, "[]", None),
            claude_line("2026-11-15T10:00:00Z", "b", 200, 100, "[]", None),
            claude_line("2026-11-15T16:30:00Z", "c", 1000, 0, "[]", None),
            "not json".to_string(),
        ];
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let (tokens, start, busiest) =
            AiUsage::claude_windows(refs.clone(), "2026-11-15T17:00:00Z".parse().unwrap());
        assert_eq!(tokens, 1000);
        assert_eq!(start, Some("2026-11-15T16:00:00Z".parse().unwrap()));
        assert_eq!(busiest, 1000);

        let (earlier, earlier_start, _) =
            AiUsage::claude_windows(refs, "2026-11-15T11:00:00Z".parse().unwrap());
        assert_eq!(earlier, 450);
        assert_eq!(earlier_start, Some("2026-11-15T09:00:00Z".parse().unwrap()));

        // Block-by-block update
        let l1 = claude_line("2026-11-15T09:20:00Z", "a", 100, 1, "[]", None);
        let l2 = claude_line("2026-11-15T09:20:02Z", "a", 100, 400, "[]", None);
        assert_eq!(
            AiUsage::claude_windows(
                [l1.as_str(), l2.as_str()],
                "2026-11-15T10:00:00Z".parse().unwrap()
            )
            .0,
            500
        );

        let run_tests = r#"[{"type":"tool_use","name":"Bash","input":{"command":"dotnet test","description":"Run the tests"}}]"#;
        let edit_line = claude_line(
            "2026-11-15T09:20:00Z",
            "a",
            1,
            1,
            r#"[{"type":"tool_use","name":"Edit","input":{"file_path":"C:\\work\\Holm\\Gifs.cs"}}]"#,
            None,
        );
        let bash_line = claude_line("2026-11-15T09:21:00Z", "b", 1, 1, run_tests, None);
        assert_eq!(
            AiUsage::claude_step([edit_line.as_str()]).as_deref(),
            Some("Edit: Gifs.cs")
        );
        assert_eq!(
            AiUsage::claude_step([edit_line.as_str(), bash_line.as_str()]).as_deref(),
            Some("Bash: Run the tests")
        );
        let plain = claude_line("2026-11-15T09:20:00Z", "a", 1, 1, "[]", None);
        assert_eq!(AiUsage::claude_step([plain.as_str()]).as_deref(), Some("Writing"));
        let mcp = claude_line(
            "2026-11-15T09:20:00Z",
            "a",
            1,
            1,
            r#"[{"type":"tool_use","name":"mcp__ccd_turn__update_plan","input":{}}]"#,
            None,
        );
        assert_eq!(AiUsage::claude_step([mcp.as_str()]).as_deref(), Some("update_plan"));
    }

    #[test]
    fn incremental_tail_subagents_and_large_logs() {
        let dir = make_temp("claude");
        let now = Timestamp::now();
        let proj = dir.join("projects").join("C--work-Holm");
        fs::create_dir_all(&proj).unwrap();
        let log = proj.join("session.jsonl");
        let t_minus3 = (now - SignedDuration::from_mins(3)).to_string();
        let t_minus2 = (now - SignedDuration::from_mins(2)).to_string();
        fs::write(
            &log,
            format!(
                "{}\n{}\r\n",
                claude_line(&t_minus3, "a", 100, 50, "[]", None),
                claude_line(&t_minus3, "b", 200, 100, "[]", None)
            ),
        )
        .unwrap();

        let mut reader = AiUsageReader::new(AiTool::ClaudeCode, &dir);
        assert_eq!(reader.read(now).unwrap().tokens_in_window, 450);

        let half = claude_line(&t_minus2, "d", 4000, 0, "[]", None);
        let c_line = claude_line(&t_minus2, "c", 1000, 0, "[]", None);
        let mut existing = fs::read_to_string(&log).unwrap();
        existing.push_str(&format!("{c_line}\n{}", &half[..40]));
        fs::write(&log, &existing).unwrap();
        assert_eq!(reader.read(now).unwrap().tokens_in_window, 1450);

        existing.push_str(&format!("{}\n", &half[40..]));
        fs::write(&log, &existing).unwrap();
        let usage = reader.read(now).unwrap();
        assert_eq!(usage.tokens_in_window, 5450);
        assert_eq!(usage.percent, Some(0.3));
        assert!(!usage.is_limit);

        // Subagents add tokens without creating a session
        let sub_dir = proj.join("session").join("subagents");
        fs::create_dir_all(&sub_dir).unwrap();
        let run_tests = r#"[{"type":"tool_use","name":"Bash","input":{"command":"dotnet test","description":"Run the tests"}}]"#;
        fs::write(
            &log,
            format!(
                "{}\n",
                claude_line(&t_minus2, "a", 10, 10, run_tests, Some("tool_use"))
            ),
        )
        .unwrap();
        fs::write(
            sub_dir.join("agent-1.jsonl"),
            format!("{}\n", claude_line(&t_minus2, "h", 500, 0, run_tests, None)),
        )
        .unwrap();
        let mut r2 = AiUsageReader::new(AiTool::ClaudeCode, &dir);
        let u2 = r2.read(now).unwrap();
        assert_eq!(u2.active.len(), 1);
        assert_eq!(u2.active[0].project, "Holm");
        assert_eq!(u2.active[0].step.as_deref(), Some("Bash: Run the tests"));
        assert_eq!(u2.tokens_in_window, 520);

        // Tool result from user keeps session active; assistant end_turn ends it
        let mut log_txt = fs::read_to_string(&log).unwrap();
        log_txt.push_str(
            "{\"type\":\"user\",\"message\":{\"content\":[{\"type\":\"tool_result\"}]}}\n",
        );
        fs::write(&log, &log_txt).unwrap();
        assert_eq!(r2.read(now).unwrap().active.len(), 1);

        log_txt.push_str(&format!(
            "{}\n",
            claude_line(&t_minus2, "b", 10, 10, "[]", Some("end_turn"))
        ));
        fs::write(&log, &log_txt).unwrap();
        assert!(r2.read(now).unwrap().active.is_empty());

        // Long >8MB log tailing
        let long_log = proj.join("long.jsonl");
        let big = "x".repeat(AiUsageReader::DEFAULT_FIRST_READ as usize + 1000);
        fs::write(
            &long_log,
            format!(
                "{}\n{{\"type\":\"user\",\"message\":{{\"content\":\"{big}\"}}}}\n{}\n",
                claude_line(&t_minus3, "old", 7000, 0, "[]", None),
                claude_line(&t_minus2, "new", 300, 0, "[]", None),
            ),
        )
        .unwrap();
        let long_only_dir = make_temp("long-only");
        let p2 = long_only_dir.join("projects").join("p");
        fs::create_dir_all(&p2).unwrap();
        fs::copy(&long_log, p2.join("long.jsonl")).unwrap();
        assert_eq!(
            AiUsage::read_claude_code(&long_only_dir, now)
                .unwrap()
                .tokens_in_window,
            300
        );

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&long_only_dir);
    }

    #[test]
    fn codex_limits_steps_staleness_and_missing_dirs() {
        let dir = make_temp("codex");
        let now = Timestamp::now();
        let sess_dir = dir.join("sessions").join("2026").join("11").join("15");
        fs::create_dir_all(&sess_dir).unwrap();
        let log = sess_dir.join("rollout-1.jsonl");
        let meta = format!(
            r#"{{"timestamp":"{}","type":"session_meta","payload":{{"id":"1","cwd":"C:\\work\\Holm"}}}}"#,
            now - SignedDuration::from_mins(20)
        );
        let call = format!(
            r#"{{"timestamp":"{now}","type":"response_item","payload":{{"type":"function_call","name":"shell","arguments":"{{\"command\":\"npm test\"}}"}}}}"#
        );
        fs::write(
            &log,
            format!(
                "{meta}\n{}\n{call}\n",
                codex_limits_line(&(now - SignedDuration::from_mins(10)).to_string(), 42.0, 3600)
            ),
        )
        .unwrap();
        let usage = AiUsage::read_codex(&dir, now).unwrap();
        assert!(usage.is_limit);
        assert_eq!(usage.percent, Some(42.0));
        assert_eq!(usage.week_percent, None);
        assert_eq!(usage.active.len(), 1);
        assert_eq!(usage.active[0].project, "Holm");
        assert_eq!(usage.active[0].step.as_deref(), Some("shell: npm test"));

        // Limit name checks
        assert_eq!(AiUsageLimit::new(31.0, Some(300), None).name(), "5-hour limit");
        assert_eq!(AiUsageLimit::new(31.0, Some(10080), None).name(), "weekly limit");
        assert_eq!(AiUsageLimit::new(31.0, Some(1440), None).name(), "daily limit");
        assert_eq!(AiUsageLimit::new(31.0, Some(90), None).name(), "90-minute limit");
        assert_eq!(AiUsageLimit::new(31.0, None, None).name(), "reported limit");

        // Missing folder
        assert!(AiUsage::read_claude_code(Path::new("/nonexistent-holm-ai"), now).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn codex_array_command_and_weekly_primary_resets_at_staleness() {
        // Codex arguments.command as JSON array
        let line = r#"{"timestamp":"2026-11-15T10:00:00Z","type":"response_item","payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"bash\",\"-lc\",\"npm test\"]}"}}"#;
        assert_eq!(
            AiUsage::codex_step([line]).as_deref(),
            Some("shell: bash -lc npm test")
        );

        let dir = make_temp("codex-weekly");
        let now = Timestamp::now();
        let sess_dir = dir.join("sessions");
        fs::create_dir_all(&sess_dir).unwrap();
        let log = sess_dir.join("rollout-weekly.jsonl");
        let t_minus1 = (now - SignedDuration::from_mins(1)).to_string();
        fs::write(&log, format!("{}\n", codex_limits_line(&t_minus1, 10.0, 3600))).unwrap();

        let mut reader = AiUsageReader::new(AiTool::Codex, &dir);
        assert_eq!(reader.read(now).unwrap().limits.len(), 2);

        let resets_unix = (now + SignedDuration::from_hours(48)).as_second();
        let update_entry = format!(
            r#"{{"timestamp":"{now}","type":"event_msg","payload":{{"type":"token_count","rate_limits":{{"primary":{{"used_percent":31,"window_minutes":10080,"resets_at":{resets_unix}}},"secondary":null}}}}}}"#
        );
        let mut txt = fs::read_to_string(&log).unwrap();
        txt.push_str(&format!("{update_entry}\n"));
        fs::write(&log, txt).unwrap();

        let usage = reader.read(now).unwrap();
        assert_eq!(usage.percent, Some(31.0));
        assert_eq!(usage.week_percent, Some(31.0));
        assert_eq!(usage.limits.len(), 1);
        assert_eq!(usage.limits[0].name(), "weekly limit");
        assert!(!usage.is_stale);

        assert!(reader.read(now + SignedDuration::from_mins(16)).unwrap().is_stale);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn gemini_reads_snapshots_and_appended_messages_without_counting_checkpoints_twice() {
        let dir = make_temp("gemini");
        let now = Timestamp::now();
        let old_ts = (now - SignedDuration::from_hours(48)).to_string();
        let now_str = now.to_string();

        let current = format!(
            r#"{{"type":"gemini","timestamp":"{now_str}","id":"a","tokens":{{"input":100,"cached":25,"output":10,"total":110}}}}"#
        );
        let old = format!(
            r#"{{"type":"gemini","timestamp":"{old_ts}","id":"old","tokens":{{"total":9999}}}}"#
        );
        let legacy = format!(
            r#"{{"type":"gemini","timestamp":"{now_str}","id":"b","tokens":{{"total":20}}}}"#
        );

        let chats = dir.join("tmp").join("project").join("chats");
        fs::create_dir_all(&chats).unwrap();
        fs::write(chats.join("session-a.json"), format!(r#"{{"messages":[{current}]}}"#)).unwrap();
        let log = chats.join("session-a.jsonl");
        fs::write(&log, format!("{current}\n{{\"$set\":{{\"messages\":[{current},{old}]}}}}\n"))
            .unwrap();
        fs::write(chats.join("session-b.json"), format!(r#"{{"messages":[{legacy}]}}"#)).unwrap();

        let mut reader = LocalAiUsageReader::new(LocalAiTool::GeminiCli, &dir);
        let first = reader.read(now).unwrap().local_usage.unwrap();
        assert_eq!(
            first,
            AiLocalUsage {
                tokens: 130,
                prompts: 0,
                sessions: 2,
            }
        );

        let next = format!(
            r#"{{"type":"gemini","timestamp":"{now_str}","id":"c","tokens":{{"total":13}}}}"#
        );
        let mut txt = fs::read_to_string(&log).unwrap();
        txt.push_str(&next[..next.len() - 1]);
        fs::write(&log, &txt).unwrap();
        assert_eq!(reader.read(now).unwrap().local_usage.unwrap().tokens, 130);

        txt.push_str("}\n");
        fs::write(&log, &txt).unwrap();
        assert_eq!(reader.read(now).unwrap().local_usage.unwrap().tokens, 143);
        assert!(reader.read(now + SignedDuration::from_hours(25)).is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn antigravity_reads_finished_model_steps_and_only_one_transcript_per_session() {
        let now = Timestamp::now();
        let now_str = now.to_string();
        for surface in ["antigravity", "antigravity-ide", "antigravity-cli"] {
            let dir = make_temp(surface);
            let logs = dir
                .join(surface)
                .join("brain")
                .join("session")
                .join(".system_generated")
                .join("logs");
            fs::create_dir_all(&logs).unwrap();

            let user = format!(
                r#"{{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","created_at":"{now_str}"}}"#
            );
            let model = format!(
                r#"{{"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"{now_str}","input_tokens":40,"cache_read_tokens":72,"output_tokens":19}}"#
            );
            let stream = format!(
                r#"{{"step_index":2,"source":"MODEL","type":"PLANNER_RESPONSE","status":"RUNNING","created_at":"{now_str}","input_tokens":999}}"#
            );
            fs::write(logs.join("transcript.jsonl"), format!("{user}\n{model}\n{model}\n{stream}"))
                .unwrap();
            fs::write(logs.join("transcript_full.jsonl"), format!("{user}\n{model}\n")).unwrap();

            let mut reader = LocalAiUsageReader::new(LocalAiTool::Antigravity, &dir);
            assert_eq!(
                reader.read(now).unwrap().local_usage.unwrap(),
                AiLocalUsage {
                    tokens: 131,
                    prompts: 1,
                    sessions: 1,
                }
            );

            fs::write(
                logs.join("transcript.jsonl"),
                format!("{user}\n{model}\n{}", stream.replace("RUNNING", "DONE")),
            )
            .unwrap();
            assert_eq!(
                reader.read(now).unwrap().local_usage.unwrap(),
                AiLocalUsage {
                    tokens: 1130,
                    prompts: 1,
                    sessions: 1,
                }
            );
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn copilot_uses_per_call_records_and_skips_replayed_usage_and_checkpoints() {
        let dir = make_temp("copilot");
        let now = Timestamp::now();
        let now_str = now.to_string();
        let prompt = format!(
            r#"{{"type":"user.message","id":"prompt","timestamp":"{now_str}","data":{{"messageId":"m"}}}}"#
        );
        let usage = format!(
            r#"{{"type":"session.usage_record","id":"event","timestamp":"{now_str}","data":{{"usage":{{"inputTokens":500,"outputTokens":40,"cacheReadTokens":100,"accounting":{{"usageId":"stable"}}}}}}}}"#
        );
        let checkpoint = format!(
            r#"{{"type":"session.usage_checkpoint","id":"cp","timestamp":"{now_str}","data":{{"totalPremiumRequests":80}}}}"#
        );
        let s1 = dir.join("session-state").join("session");
        let s2 = dir.join("session-state").join("mirror");
        fs::create_dir_all(&s1).unwrap();
        fs::create_dir_all(&s2).unwrap();
        fs::write(s1.join("events.jsonl"), format!("{prompt}\n{usage}\n{checkpoint}\n")).unwrap();
        fs::write(s2.join("events.jsonl"), format!("{}\n", usage.replace(r#""event""#, r#""other""#)))
            .unwrap();

        let local = LocalAiUsageReader::new(LocalAiTool::GitHubCopilot, &dir)
            .read(now)
            .unwrap()
            .local_usage
            .unwrap();
        assert_eq!(local.tokens, 540);
        assert_eq!(local.prompts, 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pi_counts_recorded_assistant_and_summary_tokens() {
        let dir = make_temp("pi");
        let now = Timestamp::now();
        let now_str = now.to_string();
        let user = format!(
            r#"{{"type":"message","id":"user","timestamp":"{now_str}","message":{{"role":"user"}}}}"#
        );
        let answer = format!(
            r#"{{"type":"message","id":"answer","timestamp":"{now_str}","message":{{"role":"assistant","usage":{{"totalTokens":150}}}}}}"#
        );
        let summary = format!(
            r#"{{"type":"compaction","id":"summary","timestamp":"{now_str}","usage":{{"totalTokens":90}}}}"#
        );
        let proj = dir.join("project");
        fs::create_dir_all(&proj).unwrap();
        fs::write(proj.join("session.jsonl"), format!("{user}\n{answer}\n{summary}\n")).unwrap();

        let local = LocalAiUsageReader::new(LocalAiTool::Pi, &dir)
            .read(now)
            .unwrap()
            .local_usage
            .unwrap();
        assert_eq!(
            local,
            AiLocalUsage {
                tokens: 240,
                prompts: 1,
                sessions: 1,
            }
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
