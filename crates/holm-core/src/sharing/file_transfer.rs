use std::future::Future;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::fs::{self, File, OpenOptions};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::task::JoinHandle;

use crate::security::SecurityGuards;

use super::secure_channel::{ChannelError, SecureChannel};
use super::{CancelToken, NoopSharingSystem, SharingSystem};

#[derive(Debug, Error)]
pub enum TransferError {
    #[error("send between 1 and 1000 files")]
    BadFileCount,
    #[error("a text is one small file")]
    BadTextOffer,
    #[error("that's more than 100 GB")]
    TooLarge,
    #[error("not enough free disk space")]
    NoDiskSpace,
    #[error("the sender cancelled the transfer before it was accepted")]
    SenderCancelled,
    #[error("timed out waiting for the transfer offer")]
    OfferTimeout,
    #[error("timed out waiting for transfer data")]
    FrameIdleTimeout,
    #[error("invalid transfer data: {0}")]
    InvalidData(String),
    #[error("unexpected end of file: {0}")]
    FileShort(String),
    #[error("operation cancelled")]
    Cancelled,
    #[error("channel error: {0}")]
    Channel(#[from] ChannelError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareFile {
    pub name: String,
    pub size: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareOffer {
    pub sender: String,
    pub files: Vec<ShareFile>,
    pub is_text: bool,
}

impl ShareOffer {
    pub fn total_bytes(&self) -> i64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TransferTimeouts {
    pub offer: Duration,
    pub frame_idle: Duration,
}

impl Default for TransferTimeouts {
    fn default() -> Self {
        Self {
            offer: FileTransfer::OFFER_TIMEOUT,
            frame_idle: FileTransfer::FRAME_IDLE_TIMEOUT,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct OfferDto {
    sender: Option<String>,
    files: Option<Vec<Option<FileDto>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct FileDto {
    name: Option<String>,
    size: i64,
}

pub type ProgressCallback = Arc<dyn Fn(f64) + Send + Sync>;
pub type DecideCallback =
    Box<dyn FnOnce(ShareOffer, CancelToken) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send>;
pub type FolderForCallback = Box<dyn FnOnce(&ShareOffer) -> PathBuf + Send>;

pub struct FileTransfer;

impl FileTransfer {
    pub const OFFER: u8 = 1;
    pub const ANSWER: u8 = 2;
    pub const DATA: u8 = 3;
    pub const DONE: u8 = 4;
    pub const RECEIVED: u8 = 5;
    pub const CANCELLED: u8 = 6;

    pub const CHUNK_SIZE: usize = 64 * 1024;
    pub const MAX_FILES: usize = 1000;
    pub const MAX_TOTAL_BYTES: i64 = 100 * 1024 * 1024 * 1024;
    pub const MAX_TEXT_BYTES: i64 = 1024 * 1024;
    pub const OFFER_TIMEOUT: Duration = Duration::from_secs(10);
    pub const FRAME_IDLE_TIMEOUT: Duration = Duration::from_secs(30);

    pub async fn send_async(
        channel: &SecureChannel,
        sender: &str,
        paths: &[PathBuf],
        progress: Option<&ProgressCallback>,
        cancel: &CancelToken,
        text: bool,
    ) -> Result<bool, TransferError> {
        if paths.is_empty() || paths.len() > Self::MAX_FILES {
            return Err(TransferError::BadFileCount);
        }

        let mut file_dtos = Vec::with_capacity(paths.len());
        let mut total: i64 = 0;
        for path in paths {
            let meta = fs::metadata(path).await?;
            let size = i64::try_from(meta.len()).map_err(|_| TransferError::TooLarge)?;
            if size > Self::MAX_TOTAL_BYTES - total {
                return Err(TransferError::TooLarge);
            }
            total += size;
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            file_dtos.push(Some(FileDto {
                name: Some(name),
                size,
            }));
        }

        if text && (file_dtos.len() != 1 || total > Self::MAX_TEXT_BYTES) {
            return Err(TransferError::BadTextOffer);
        }

        let offer_dto = OfferDto {
            sender: Some(Self::clean_display_name(Some(sender), 64)),
            files: Some(file_dtos),
            text: if text { Some(true) } else { None },
        };
        let offer_json = serde_json::to_vec(&offer_dto)
            .map_err(|e| TransferError::InvalidData(e.to_string()))?;
        channel
            .send(&prefixed(Self::OFFER, &offer_json))
            .await?;

        // Wait for receiver's answer, sending Cancelled if our cancel fires first.
        let answer = {
            let recv_half = channel.recv_half();
            let mut read_handle = tokio::spawn(async move { recv_half.receive().await });
            tokio::select! {
                _ = cancel.cancelled() => {
                    let _ = tokio::time::timeout(
                        Duration::from_secs(2),
                        channel.send(&[Self::CANCELLED]),
                    ).await;
                    return Err(TransferError::Cancelled);
                }
                res = &mut read_handle => {
                    res.map_err(|_| TransferError::Channel(ChannelError::Closed))??
                }
            }
        };

        if answer.len() != 2 || answer[0] != Self::ANSWER {
            return Err(TransferError::InvalidData("Unexpected answer.".into()));
        }
        if answer[1] != 1 {
            return Ok(false);
        }

        let mut sent: i64 = 0;
        let mut frame = vec![0u8; 1 + Self::CHUNK_SIZE];
        frame[0] = Self::DATA;
        if let Some(p) = progress {
            p(0.0);
        }

        for (i, path) in paths.iter().enumerate() {
            let offered_size = offer_dto.files.as_ref().unwrap()[i]
                .as_ref()
                .unwrap()
                .size;
            let offered_name = offer_dto.files.as_ref().unwrap()[i]
                .as_ref()
                .unwrap()
                .name
                .as_deref()
                .unwrap_or("file")
                .to_string();
            let mut remaining = offered_size;
            let mut input = File::open(path).await?;
            while remaining > 0 {
                if cancel.is_cancelled() {
                    return Err(TransferError::Cancelled);
                }
                let to_read = (Self::CHUNK_SIZE as i64).min(remaining) as usize;
                let n = tokio::select! {
                    _ = cancel.cancelled() => return Err(TransferError::Cancelled),
                    res = input.read(&mut frame[1..1 + to_read]) => res?,
                };
                if n == 0 {
                    return Err(TransferError::FileShort(offered_name));
                }
                tokio::select! {
                    _ = cancel.cancelled() => return Err(TransferError::Cancelled),
                    res = channel.send(&frame[..1 + n]) => res?,
                }
                remaining -= n as i64;
                sent += n as i64;
                if let Some(p) = progress {
                    p(if total == 0 {
                        1.0
                    } else {
                        sent as f64 / total as f64
                    });
                }
            }
        }

        tokio::select! {
            _ = cancel.cancelled() => return Err(TransferError::Cancelled),
            res = channel.send(&[Self::DONE]) => res?,
        }

        let confirmation = tokio::select! {
            _ = cancel.cancelled() => return Err(TransferError::Cancelled),
            res = channel.receive() => res?,
        };
        if confirmation.len() != 1 || confirmation[0] != Self::RECEIVED {
            return Err(TransferError::InvalidData(
                "The receiver didn't confirm.".into(),
            ));
        }
        if let Some(p) = progress {
            p(1.0);
        }
        Ok(true)
    }

    pub async fn receive_async(
        channel: &SecureChannel,
        decide: DecideCallback,
        folder: &Path,
        progress: Option<&ProgressCallback>,
        cancel: &CancelToken,
    ) -> Result<Option<Vec<PathBuf>>, TransferError> {
        let folder_buf = folder.to_path_buf();
        Self::receive_with_options(
            channel,
            decide,
            Box::new(move |_| folder_buf),
            progress,
            Arc::new(NoopSharingSystem),
            TransferTimeouts::default(),
            cancel,
        )
        .await
    }

    pub async fn receive_with_options(
        channel: &SecureChannel,
        decide: DecideCallback,
        folder_for: FolderForCallback,
        progress: Option<&ProgressCallback>,
        system: Arc<dyn SharingSystem>,
        timeouts: TransferTimeouts,
        cancel: &CancelToken,
    ) -> Result<Option<Vec<PathBuf>>, TransferError> {
        if timeouts.offer.is_zero() || timeouts.frame_idle.is_zero() {
            return Err(TransferError::InvalidData(
                "Transfer timeouts must be positive.".into(),
            ));
        }

        let first = {
            let recv_half = channel.recv_half();
            let mut first_handle = tokio::spawn(async move { recv_half.receive().await });
            tokio::select! {
                _ = cancel.cancelled() => return Err(TransferError::Cancelled),
                _ = tokio::time::sleep(timeouts.offer) => return Err(TransferError::OfferTimeout),
                res = &mut first_handle => {
                    res.map_err(|_| TransferError::Channel(ChannelError::Closed))??
                }
            }
        };

        let offer = Self::parse_offer_frame(&first)?;
        let folder = folder_for(&offer);

        // Keep an uncancellable JoinHandle reading the next frame during user decision so
        // sender Cancelled aborts the prompt, and on accept that read is never aborted mid-frame.
        let decision_cancel = cancel.child_token();
        let mut decision_fut = decide(offer.clone(), decision_cancel.clone());
        let recv_half = channel.recv_half();
        let mut pending: Option<JoinHandle<Result<Vec<u8>, ChannelError>>> =
            Some(tokio::spawn(async move { recv_half.receive().await }));

        let accept = tokio::select! {
            _ = cancel.cancelled() => {
                decision_cancel.cancel();
                // Detach `pending` without aborting its socket read.
                drop(pending);
                return Err(TransferError::Cancelled);
            }
            res = pending.as_mut().unwrap() => {
                // Pending read completed before decision!
                decision_cancel.cancel();
                let frame = res.map_err(|_| TransferError::Channel(ChannelError::Closed))??;
                if is_cancellation(&frame) {
                    return Err(TransferError::SenderCancelled);
                }
                return Err(TransferError::InvalidData(
                    "Unexpected message while waiting for a file decision.".into(),
                ));
            }
            acc = &mut decision_fut => acc,
        };

        if cancel.is_cancelled() {
            drop(pending);
            return Err(TransferError::Cancelled);
        }

        if accept && !Self::has_room(&folder, offer.total_bytes(), system.as_ref()) {
            drop(pending);
            let _ = channel.send(&[Self::ANSWER, 0]).await;
            return Err(TransferError::NoDiskSpace);
        }

        if let Err(e) = channel
            .send(&[Self::ANSWER, u8::from(accept)])
            .await
        {
            drop(pending);
            return Err(TransferError::Channel(e));
        }

        if !accept {
            drop(pending);
            return Ok(None);
        }

        async fn next_frame(
            pending: &mut Option<JoinHandle<Result<Vec<u8>, ChannelError>>>,
            channel: &SecureChannel,
            idle_timeout: Duration,
            cancel: &CancelToken,
        ) -> Result<Vec<u8>, TransferError> {
            if let Some(mut first_read) = pending.take() {
                tokio::select! {
                    _ = cancel.cancelled() => {
                        drop(first_read);
                        Err(TransferError::Cancelled)
                    }
                    _ = tokio::time::sleep(idle_timeout) => {
                        drop(first_read);
                        Err(TransferError::FrameIdleTimeout)
                    }
                    res = &mut first_read => {
                        Ok(res.map_err(|_| TransferError::Channel(ChannelError::Closed))??)
                    }
                }
            } else {
                let recv_half = channel.recv_half();
                let mut handle = tokio::spawn(async move { recv_half.receive().await });
                tokio::select! {
                    _ = cancel.cancelled() => {
                        drop(handle);
                        Err(TransferError::Cancelled)
                    }
                    _ = tokio::time::sleep(idle_timeout) => {
                        drop(handle);
                        Err(TransferError::FrameIdleTimeout)
                    }
                    res = &mut handle => {
                        Ok(res.map_err(|_| TransferError::Channel(ChannelError::Closed))??)
                    }
                }
            }
        }

        if SecurityGuards::is_link(&folder) {
            drop(pending);
            return Err(TransferError::Io(std::io::Error::other(
                "Refusing to write received files into a symlinked folder.",
            )));
        }
        fs::create_dir_all(&folder).await?;
        let mut saved: Vec<PathBuf> = Vec::with_capacity(offer.files.len());
        let total = offer.total_bytes();
        let mut received: i64 = 0;
        let mut current: Option<PathBuf> = None;
        if let Some(p) = progress {
            p(0.0);
        }

        let res: Result<(), TransferError> = async {
            for file in &offer.files {
                let path = Self::unique_path(&folder, &file.name)?;
                current = Some(path.clone());
                let mut remaining = file.size;
                {
                    let mut output = OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&path)
                        .await?;
                    while remaining > 0 {
                        let frame = next_frame(&mut pending, channel, timeouts.frame_idle, cancel).await?;
                        if is_cancellation(&frame) {
                            return Err(TransferError::SenderCancelled);
                        }
                        if frame.len() < 2 || frame[0] != Self::DATA {
                            return Err(TransferError::InvalidData("Expected file data.".into()));
                        }
                        let len = (frame.len() - 1) as i64;
                        if len > remaining {
                            return Err(TransferError::InvalidData(
                                "More data than offered.".into(),
                            ));
                        }
                        output.write_all(&frame[1..]).await?;
                        remaining -= len;
                        received += len;
                        if let Some(p) = progress {
                            p(if total == 0 {
                                1.0
                            } else {
                                received as f64 / total as f64
                            });
                        }
                    }
                    output.flush().await?;
                }
                Self::mark_from_internet(&path);
                saved.push(path);
                current = None;
            }

            let done = next_frame(&mut pending, channel, timeouts.frame_idle, cancel).await?;
            if is_cancellation(&done) {
                return Err(TransferError::SenderCancelled);
            }
            if done.len() != 1 || done[0] != Self::DONE {
                return Err(TransferError::InvalidData(
                    "Expected the end of the transfer.".into(),
                ));
            }
            channel.send(&[Self::RECEIVED]).await?;
            if let Some(p) = progress {
                p(1.0);
            }
            Ok(())
        }
        .await;

        if res.is_err() {
            drop(pending);
            // Never leave half-written or partial multi-file batch files behind.
            if let Some(partial) = current {
                let _ = std::fs::remove_file(partial);
            }
            for path in &saved {
                let _ = std::fs::remove_file(path);
            }
        }
        res.map(|()| Some(saved))
    }

    /// Checks and parses the first frame of a transfer: an `Offer` with a valid file list.
    pub fn parse_offer_frame(frame: &[u8]) -> Result<ShareOffer, TransferError> {
        if frame.len() < 2 || frame[0] != Self::OFFER {
            return Err(TransferError::InvalidData("Expected an offer.".into()));
        }
        Self::parse_offer(&frame[1..])
    }

    pub fn parse_offer(json: &[u8]) -> Result<ShareOffer, TransferError> {
        let dto: OfferDto = serde_json::from_slice(json)
            .map_err(|_| TransferError::InvalidData("Unreadable offer.".into()))?;
        let Some(raw_files) = dto.files else {
            return Err(TransferError::InvalidData("Bad file list.".into()));
        };
        if raw_files.is_empty() || raw_files.len() > Self::MAX_FILES {
            return Err(TransferError::InvalidData("Bad file list.".into()));
        }

        let mut total: i64 = 0;
        let mut files = Vec::with_capacity(raw_files.len());
        for maybe_file in raw_files {
            let Some(f) = maybe_file else {
                return Err(TransferError::InvalidData("Bad file size.".into()));
            };
            if f.size < 0 {
                return Err(TransferError::InvalidData("Bad file size.".into()));
            }
            if f.size > Self::MAX_TOTAL_BYTES || f.size > Self::MAX_TOTAL_BYTES - total {
                return Err(TransferError::InvalidData("Offer too large.".into()));
            }
            total += f.size;
            files.push(ShareFile {
                name: Self::safe_file_name(f.name.as_deref()),
                size: f.size,
            });
        }

        let sender = Self::clean_display_name(dto.sender.as_deref(), 64);
        // Only one small file can be a text; a text always lands as .txt so a peer cannot turn
        // "copied text" into an executable or script even when Beamed text is off.
        let is_text = dto.text == Some(true) && files.len() == 1 && total <= Self::MAX_TEXT_BYTES;
        if is_text {
            files[0].name = Self::text_file_name(&files[0].name);
        }
        Ok(ShareOffer {
            sender: if sender.is_empty() {
                "Someone".to_string()
            } else {
                sender
            },
            files,
            is_text,
        })
    }

    /// The filename a beamed text is saved under: its own stem, always ending in `.txt`.
    pub fn text_file_name(name: &str) -> String {
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let stem = match base.rfind('.') {
            Some(dot) => &base[..dot],
            None => base,
        };
        let stem = if stem.trim().is_empty() {
            "Beamed text"
        } else {
            stem
        };
        Self::safe_file_name(Some(&format!("{stem}.txt")))
    }

    /// True for Unicode directional formatting marks (`LRM`, `RLM`, `ALM`, `LRE..RLO`, `LRI..PDI`).
    pub fn is_direction_mark(c: char) -> bool {
        matches!(
            c,
            '\u{200E}'
                | '\u{200F}'
                | '\u{061C}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
        )
    }

    /// A name to show: no control, bidi, or invisible format characters, at most `max` long.
    pub fn clean_display_name(text: Option<&str>, max: usize) -> String {
        let cleaned = TransferGuards::strip_unsafe_text(text, false, true);
        cleaned.trim().chars().take(max).collect()
    }

    /// A plain file name that can only land in the target folder: no folders, no "..", no leading dotfiles,
    /// no characters Windows forbids, no device names (including first-dot stems like CON.txt.bak), no
    /// whitespace-padding spoofing, not too long, and no text-direction/invisible format marks.
    pub fn safe_file_name(name: Option<&str>) -> String {
        let normalized = name.unwrap_or("").replace('\\', "/");
        let base = match normalized.rfind('/') {
            Some(idx) => &normalized[idx + 1..],
            None => normalized.as_str(),
        };
        let mut cleaned = String::with_capacity(base.len());
        let mut prev_space = false;
        for c in base.chars() {
            if (c as u32) >= 0x10000 {
                // Unicode Tag block becomes '_'; every other supplementary character is kept as is.
                cleaned.push(if ('\u{E0000}'..='\u{E007F}').contains(&c) { '_' } else { c });
                prev_space = false;
                continue;
            }
            if c.is_control()
                || Self::is_direction_mark(c)
                || TransferGuards::is_unsafe_format_char(c, false)
                || INVALID_ON_WINDOWS.contains(c)
            {
                cleaned.push('_');
                prev_space = false;
                continue;
            }
            if c.is_whitespace() {
                if !prev_space {
                    cleaned.push(' ');
                }
                prev_space = true;
                continue;
            }
            cleaned.push(c);
            prev_space = false;
        }
        let mut name = normalize_file_name(&cleaned);
        if name.chars().count() > 150 {
            name = normalize_file_name(&clip_keeping_extension(&name));
            if name.chars().count() > 150 {
                name = clip_keeping_extension(&name);
            }
        }
        name
    }

    /// "photo.png", or "photo (1).png" if that is taken. Skips symlinks and bounds collision loops.
    pub fn unique_path(folder: &Path, name: &str) -> std::io::Result<PathBuf> {
        fn is_free(candidate: &Path) -> bool {
            !candidate.exists() && !SecurityGuards::is_link(candidate)
        }
        let first = folder.join(name);
        if is_free(&first) {
            return Ok(first);
        }
        let (stem, ext) = match name.rfind('.') {
            Some(dot) if dot + 1 < name.len() => (&name[..dot], &name[dot..]),
            Some(dot) => (&name[..dot], ""),
            None => (name, ""),
        };
        for i in 1..=10_000u32 {
            let candidate = folder.join(format!("{stem} ({i}){ext}"));
            if is_free(&candidate) {
                return Ok(candidate);
            }
        }
        for _ in 0..64 {
            let hex = format!("{:08x}", rand::random::<u32>());
            let candidate = folder.join(format!("{stem} ({hex}){ext}"));
            if is_free(&candidate) {
                return Ok(candidate);
            }
        }
        Err(std::io::Error::other(
            "Couldn't find an unused destination filename.",
        ))
    }

    pub fn has_room(folder: &Path, bytes: i64, system: &dyn SharingSystem) -> bool {
        if bytes < 0 {
            return false;
        }
        match system.available_free_bytes(folder) {
            Some(free) => (free as u128) > (bytes as u128) + 50 * 1024 * 1024,
            None => true,
        }
    }

    pub fn mark_from_internet(path: &Path) {
        #[cfg(windows)]
        {
            let ads = format!("{}:Zone.Identifier", path.display());
            let _ = std::fs::write(ads, "[ZoneTransfer]\r\nZoneId=3\r\n");
        }
        #[cfg(not(windows))]
        let _ = path;
    }
}

fn is_cancellation(frame: &[u8]) -> bool {
    frame.len() == 1 && frame[0] == FileTransfer::CANCELLED
}

fn prefixed(tag: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + payload.len());
    out.push(tag);
    out.extend_from_slice(payload);
    out
}

const INVALID_ON_WINDOWS: &str = "<>:\"/\\|?*";

const RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM0", "COM1", "COM2", "COM3", "COM4",
    "COM5", "COM6", "COM7", "COM8", "COM9", "LPT0", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6",
    "LPT7", "LPT8", "LPT9",
];

/// A Windows device name before the first dot: "CON", "con.txt", "CON.txt.bak", "COM0 .log".
fn is_reserved_device_name(file_name: &str) -> bool {
    let first = file_name.split('.').next().unwrap_or(file_name);
    let first = first.trim_end_matches([' ', '.']);
    RESERVED_NAMES.iter().any(|r| r.eq_ignore_ascii_case(first))
}

fn normalize_file_name(name: &str) -> String {
    let name = name.trim().trim_end_matches(['.', ' ']);
    if name.is_empty() || name.chars().all(|c| c == '.') {
        return "file".to_string();
    }
    let mut name = name.to_string();
    if name.starts_with('.') {
        let stripped = name.trim_start_matches('.').trim();
        if stripped.is_empty() {
            return "file".to_string();
        }
        name = format!("_{stripped}");
    }
    if is_reserved_device_name(&name) {
        name.insert(0, '_');
    }
    name
}

/// The first 150 characters, keeping an extension of at most 20 characters.
fn clip_keeping_extension(name: &str) -> String {
    let mut ext = match name.rfind('.') {
        Some(idx) if idx + 1 < name.len() => &name[idx..],
        _ => "",
    };
    if ext.chars().count() > 20 {
        ext = "";
    }
    let keep = 150 - ext.chars().count();
    let prefix: String = name.chars().take(keep).collect();
    format!("{prefix}{ext}")
}

// ───────────── SharingGuards helpers the transfer code needs ─────────────
// shortcut: local copy of C# SharingGuards (PeerGuard.cs:105-310), replace with the PeerGuard port's own once it lands.
pub struct TransferGuards;

impl TransferGuards {
    /// True for Unicode bidirectional overrides/isolates, line/paragraph separators, and invisible/zero-width
    /// spoofing characters (preserving ZWJ U+200D when `allow_zwj` is true for multi-codepoint emoji).
    pub fn is_unsafe_format_char(c: char, allow_zwj: bool) -> bool {
        if allow_zwj && c == '\u{200D}' {
            return false;
        }
        if FileTransfer::is_direction_mark(c) {
            return true;
        }
        // The explicit C# list, then Unicode category Cf: C# asks per UTF-16 unit, so only the Basic
        // Multilingual Plane's format characters count.
        matches!(
            c,
            '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{00AD}' | '\u{034F}' | '\u{180E}'
                | '\u{2028}' | '\u{2029}' | '\u{FEFF}'
                | '\u{2060}'..='\u{2064}'
                | '\u{FFF9}'..='\u{FFFB}'
                | '\u{0600}'..='\u{0605}'
                | '\u{06DD}' | '\u{070F}' | '\u{0890}' | '\u{0891}' | '\u{08E2}'
                | '\u{200E}' | '\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{206F}'
        )
    }

    /// Removes control characters (optionally keeping '\n'), bidi overrides, invisible format spoof chars,
    /// and Unicode Tag characters.
    pub fn strip_unsafe_text(text: Option<&str>, keep_newlines: bool, allow_zwj: bool) -> String {
        let text = text.unwrap_or("");
        let text = if keep_newlines { text.replace("\r\n", "\n") } else { text.to_string() };
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            // C# drops every pair led by the surrogate U+DB40: U+E0000..U+E03FF, the Tag block and beyond.
            if ('\u{E0000}'..='\u{E03FF}').contains(&c) {
                continue;
            }
            if keep_newlines && c == '\n' {
                out.push('\n');
                continue;
            }
            if c.is_control() || Self::is_unsafe_format_char(c, allow_zwj) {
                continue;
            }
            out.push(c);
        }
        out
    }

    /// True only for local unicast LAN/loopback addresses (RFC1918, IPv4/IPv6 link-local, IPv6 ULA, loopback).
    /// Rejects public Internet IPs, unspecified 0.0.0.0/::, broadcast, and multicast addresses.
    pub fn is_local_lan_address(ip: IpAddr) -> bool {
        let ip = match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
            IpAddr::V4(_) => ip,
        };
        if ip.is_loopback() {
            return true;
        }
        match ip {
            IpAddr::V4(v4) => {
                let b = v4.octets();
                if b[0] == 0 || b[0] >= 224 {
                    return false; // unspecified, multicast, broadcast/reserved
                }
                b[0] == 10
                    || (b[0] == 172 && (16..=31).contains(&b[1]))
                    || (b[0] == 192 && b[1] == 168)
                    || (b[0] == 169 && b[1] == 254)
                    || (b[0] == 100 && (b[1] & 0xC0) == 64)
            }
            IpAddr::V6(v6) => {
                if v6.is_unspecified() || v6.is_multicast() {
                    return false;
                }
                let b = v6.octets();
                (b[0] == 0xFE && (b[1] & 0xC0) == 0x80) || (b[0] & 0xFE) == 0xFC
            }
        }
    }

    /// True if a filename has a dangerous OS execution extension or is extensionless (when untrusted).
    pub fn is_dangerous_or_extensionless_file(name_or_path: Option<&str>) -> bool {
        if SecurityGuards::is_dangerous_open_extension(name_or_path) {
            return true;
        }
        let trimmed = name_or_path.unwrap_or("").trim().trim_end_matches(['.', ' ']);
        let separators: &[char] = if cfg!(windows) { &['/', '\\', ':'] } else { &['/'] };
        let file_part = trimmed.rsplit(separators).next().unwrap_or(trimmed);
        !file_part.contains('.')
    }

    /// True if a received file on disk should never be offered a one-click OS "Open" button: dangerous or
    /// missing extension, symbolic link/reparse point, unreadable, or executable/script/launcher magic bytes.
    pub fn is_dangerous_received_file(path: &Path) -> bool {
        let text = path.to_string_lossy();
        if text.trim().is_empty() {
            return true;
        }
        if Self::is_dangerous_or_extensionless_file(Some(&text)) {
            return true;
        }
        if SecurityGuards::is_link(path) {
            return true;
        }
        Self::has_dangerous_file_header(path)
    }

    /// Inspects the first bytes of a file for executable, script, or launcher magic headers (fail-closed on I/O error).
    pub fn has_dangerous_file_header(path: &Path) -> bool {
        use std::io::Read;
        let mut buf = [0u8; 64];
        match std::fs::File::open(path).and_then(|mut f| f.read(&mut buf)) {
            Ok(read) => Self::has_dangerous_magic_bytes(&buf[..read]),
            Err(_) => true,
        }
    }

    pub fn has_dangerous_magic_bytes(header: &[u8]) -> bool {
        if header.starts_with(b"MZ") || header.starts_with(b"\x7FELF") {
            return true; // PE / DOS executable, ELF
        }
        if let [a, b, c, d, ..] = *header
            && ((a == 0xFE && b == 0xED && c == 0xFA && (d == 0xCE || d == 0xCF))
                || ((a == 0xCE || a == 0xCF) && b == 0xFA && c == 0xED && d == 0xFE)
                || (a == 0xCA && b == 0xFE && c == 0xBA && d == 0xBE))
        {
            return true; // Mach-O / Java class
        }
        // Strip optional UTF-8 BOM before checking script/launcher text headers.
        let header = header.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(header);
        if header.starts_with(b"#!") {
            return true; // Unix shebang
        }
        // Trim leading ASCII whitespace / newlines before checking [Desktop Entry].
        let skip = header
            .iter()
            .take_while(|b| matches!(**b, b' ' | b'\t' | b'\r' | b'\n'))
            .count();
        let rest = &header[skip..];
        let desktop = b"[Desktop Entry]";
        rest.len() >= desktop.len() && rest[..desktop.len()].eq_ignore_ascii_case(desktop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddrV4;
    use std::sync::Mutex;
    use tokio::io::duplex;

    struct MockSystem {
        free_bytes: Option<u64>,
    }

    impl SharingSystem for MockSystem {
        fn available_free_bytes(&self, _folder: &Path) -> Option<u64> {
            self.free_bytes
        }
        fn lan_candidates(&self) -> Vec<crate::sharing::LanCandidate> {
            Vec::new()
        }
        fn ipv4_broadcast_targets(&self, _port: u16) -> Vec<SocketAddrV4> {
            Vec::new()
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "holm-ft-test-{name}-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn multi_chunk_and_zero_byte_transfer_and_collision() {
        let src_dir = temp_dir("src");
        let dst_dir = temp_dir("dst");
        let big_file = src_dir.join("notes.txt");
        let empty_file = src_dir.join("empty.txt");
        let big_data = vec![0x5Au8; 150_000];
        std::fs::write(&big_file, &big_data).unwrap();
        std::fs::write(&empty_file, b"").unwrap();
        // Pre-create notes.txt in destination to exercise UniquePath -> notes (1).txt
        std::fs::write(dst_dir.join("notes.txt"), b"existing").unwrap();

        let (a_stream, b_stream) = duplex(256 * 1024);
        let key = [0x11u8; 32];
        let ch_a = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let ch_b = SecureChannel::new(b_stream, &key, false, None, true).unwrap();

        let send_prog_vals = Arc::new(Mutex::new(Vec::new()));
        let sp = Arc::clone(&send_prog_vals);
        let sp_cb: ProgressCallback = Arc::new(move |v| sp.lock().unwrap().push(v));

        let recv_prog_vals = Arc::new(Mutex::new(Vec::new()));
        let rp = Arc::clone(&recv_prog_vals);
        let rp_cb: ProgressCallback = Arc::new(move |v| rp.lock().unwrap().push(v));

        let cancel = CancelToken::new();
        let c1 = cancel.clone();
        let c2 = cancel.clone();
        let dst_clone = dst_dir.clone();

        let h_send = tokio::spawn(async move {
            FileTransfer::send_async(
                &ch_a,
                "Alice",
                &[big_file, empty_file],
                Some(&sp_cb),
                &c1,
                false,
            )
            .await
        });
        let h_recv = tokio::spawn(async move {
            FileTransfer::receive_async(
                &ch_b,
                Box::new(|offer, _| {
                    Box::pin(async move {
                        assert_eq!(offer.sender, "Alice");
                        assert_eq!(offer.files.len(), 2);
                        assert!(!offer.is_text);
                        true
                    })
                }),
                &dst_clone,
                Some(&rp_cb),
                &c2,
            )
            .await
        });

        assert!(h_send.await.unwrap().unwrap());
        let saved = h_recv.await.unwrap().unwrap().unwrap();
        assert_eq!(saved[0], dst_dir.join("notes (1).txt"));
        assert_eq!(saved[1], dst_dir.join("empty.txt"));
        assert_eq!(std::fs::read(&saved[0]).unwrap(), big_data);
        assert!(std::fs::read(&saved[1]).unwrap().is_empty());
        assert_eq!(*send_prog_vals.lock().unwrap().last().unwrap(), 1.0);
        assert_eq!(*recv_prog_vals.lock().unwrap().last().unwrap(), 1.0);

        let _ = std::fs::remove_dir_all(&src_dir);
        let _ = std::fs::remove_dir_all(&dst_dir);
    }

    #[tokio::test]
    async fn delayed_decision_uncancellable_read_and_sender_cancel() {
        let src_dir = temp_dir("cancel_src");
        let dst_dir = temp_dir("cancel_dst");
        let f = src_dir.join("a.bin");
        std::fs::write(&f, vec![7u8; 70_000]).unwrap();

        // Case 1: slow decision (250ms) then accept — pending read must NOT be corrupted
        let (a_stream, b_stream) = duplex(256 * 1024);
        let key = [0x22u8; 32];
        let ch_a = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let ch_b = SecureChannel::new(b_stream, &key, false, None, true).unwrap();
        let cancel = CancelToken::new();
        let c1 = cancel.clone();
        let c2 = cancel.clone();
        let f1 = f.clone();
        let dst1 = dst_dir.clone();
        let hs = tokio::spawn(async move {
            FileTransfer::send_async(&ch_a, "Bob", &[f1], None, &c1, false).await
        });
        let hr = tokio::spawn(async move {
            FileTransfer::receive_async(
                &ch_b,
                Box::new(|_, _| {
                    Box::pin(async move {
                        tokio::time::sleep(Duration::from_millis(250)).await;
                        true
                    })
                }),
                &dst1,
                None,
                &c2,
            )
            .await
        });
        assert!(hs.await.unwrap().unwrap());
        assert_eq!(
            std::fs::read(&hr.await.unwrap().unwrap().unwrap()[0]).unwrap().len(),
            70_000
        );

        // Case 2: sender cancels during decision -> receiver aborts prompt with SenderCancelled
        let (a2, b2) = duplex(64 * 1024);
        let ch_a2 = SecureChannel::new(a2, &key, true, None, true).unwrap();
        let ch_b2 = SecureChannel::new(b2, &key, false, None, true).unwrap();
        let send_cancel = CancelToken::new();
        let recv_cancel = CancelToken::new();
        let sc2 = send_cancel.clone();
        let rc2 = recv_cancel.clone();
        let f2 = f.clone();
        let dst2 = dst_dir.clone();

        let hs2 = tokio::spawn(async move {
            FileTransfer::send_async(&ch_a2, "Bob", &[f2], None, &sc2, false).await
        });
        let hr2 = tokio::spawn(async move {
            FileTransfer::receive_async(
                &ch_b2,
                Box::new(|_, decision_ct| {
                    Box::pin(async move {
                        decision_ct.cancelled().await;
                        false
                    })
                }),
                &dst2,
                None,
                &rc2,
            )
            .await
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        send_cancel.cancel();
        assert!(matches!(hs2.await.unwrap(), Err(TransferError::Cancelled)));
        assert!(matches!(
            hr2.await.unwrap(),
            Err(TransferError::SenderCancelled)
        ));

        let _ = std::fs::remove_dir_all(&src_dir);
        let _ = std::fs::remove_dir_all(&dst_dir);
    }

    #[tokio::test]
    async fn parse_offer_guards_low_disk_space_and_partial_cleanup() {
        // Overflow & >100 GiB & >1000 files & negative size
        let overflow = format!(
            r#"{{"Sender":"A","Files":[{{"Name":"a","Size":{}}},{{"Name":"b","Size":100}}]}}"#,
            i64::MAX - 10
        );
        assert!(FileTransfer::parse_offer(overflow.as_bytes()).is_err());

        let over_100g = format!(
            r#"{{"Sender":"A","Files":[{{"Name":"a","Size":{}}}]}}"#,
            FileTransfer::MAX_TOTAL_BYTES + 1
        );
        assert!(FileTransfer::parse_offer(over_100g.as_bytes()).is_err());

        let neg = r#"{"Sender":"A","Files":[{"Name":"a","Size":-1}]}"#;
        assert!(FileTransfer::parse_offer(neg.as_bytes()).is_err());

        let mut many = Vec::new();
        for i in 0..1001 {
            many.push(format!(r#"{{"Name":"f{i}","Size":1}}"#));
        }
        let many_json = format!(r#"{{"Sender":"A","Files":[{}]}}"#, many.join(","));
        assert!(FileTransfer::parse_offer(many_json.as_bytes()).is_err());

        // Text beam validation: 2 files or > 1 MiB clears is_text on parse
        let two_text = r#"{"Sender":"A","Files":[{"Name":"a.txt","Size":5},{"Name":"b.txt","Size":5}],"Text":true}"#;
        assert!(!FileTransfer::parse_offer(two_text.as_bytes()).unwrap().is_text);
        let big_text = format!(
            r#"{{"Sender":"A","Files":[{{"Name":"a.txt","Size":{}}}],"Text":true}}"#,
            FileTransfer::MAX_TEXT_BYTES + 1
        );
        assert!(!FileTransfer::parse_offer(big_text.as_bytes()).unwrap().is_text);

        // Low disk space
        let low = MockSystem {
            free_bytes: Some(50 * 1024 * 1024 + 100),
        };
        assert!(!FileTransfer::has_room(Path::new("/tmp"), 100, &low));
        assert!(FileTransfer::has_room(Path::new("/tmp"), 99, &low));

        // Partial cleanup on mid-transfer EOF
        let dst_dir = temp_dir("partial");
        let (a_stream, b_stream) = duplex(4096);
        let key = [0x33u8; 32];
        let ch_a = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let ch_b = SecureChannel::new(b_stream, &key, false, None, true).unwrap();
        let cancel = CancelToken::new();
        let dst_cl = dst_dir.clone();
        let c_cl = cancel.clone();
        let hr = tokio::spawn(async move {
            FileTransfer::receive_async(
                &ch_b,
                Box::new(|_, _| Box::pin(async { true })),
                &dst_cl,
                None,
                &c_cl,
            )
            .await
        });

        let offer = br#"{"Sender":"A","Files":[{"Name":"part.bin","Size":100}]}"#;
        let mut frame = vec![FileTransfer::OFFER];
        frame.extend_from_slice(offer);
        ch_a.send(&frame).await.unwrap();
        let ans = ch_a.receive().await.unwrap();
        assert_eq!(ans, vec![FileTransfer::ANSWER, 1]);
        ch_a.send(&[FileTransfer::DATA, 1, 2, 3]).await.unwrap();
        drop(ch_a); // EOF mid-file

        assert!(hr.await.unwrap().is_err());
        assert!(!dst_dir.join("part.bin").exists());
        let _ = std::fs::remove_dir_all(&dst_dir);
    }

    #[tokio::test]
    async fn text_beam_accept_and_decline_writes_nothing() {
        let src_dir = temp_dir("text_src");
        let dst_dir = temp_dir("text_dst");
        let txt = src_dir.join("note.txt");
        std::fs::write(&txt, b"hello beam text").unwrap();

        let (a_stream, b_stream) = duplex(64 * 1024);
        let key = [0x44u8; 32];
        let ch_a = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let ch_b = SecureChannel::new(b_stream, &key, false, None, true).unwrap();

        let dst_cl = dst_dir.clone();
        let txt_cl = txt.clone();
        let hs = tokio::spawn(async move {
            FileTransfer::send_async(&ch_a, "Alice", &[txt_cl], None, &CancelToken::new(), true)
                .await
        });
        let hr = tokio::spawn(async move {
            FileTransfer::receive_async(
                &ch_b,
                Box::new(|offer, _| {
                    Box::pin(async move {
                        assert!(offer.is_text);
                        true
                    })
                }),
                &dst_cl,
                None,
                &CancelToken::new(),
            )
            .await
        });

        assert!(hs.await.unwrap().unwrap());
        let saved = hr.await.unwrap().unwrap().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(std::fs::read_to_string(&saved[0]).unwrap(), "hello beam text");

        // Decline writes zero files and returns Ok(None) / Ok(false)
        let decline_dir = temp_dir("decline_dst");
        let (a2, b2) = duplex(64 * 1024);
        let ch_a2 = SecureChannel::new(a2, &key, true, None, true).unwrap();
        let ch_b2 = SecureChannel::new(b2, &key, false, None, true).unwrap();
        let dd2 = decline_dir.clone();
        let hs2 = tokio::spawn(async move {
            FileTransfer::send_async(&ch_a2, "Alice", &[txt], None, &CancelToken::new(), false)
                .await
        });
        let hr2 = tokio::spawn(async move {
            FileTransfer::receive_async(
                &ch_b2,
                Box::new(|_, _| Box::pin(async { false })),
                &dd2,
                None,
                &CancelToken::new(),
            )
            .await
        });
        assert!(!hs2.await.unwrap().unwrap());
        assert!(hr2.await.unwrap().unwrap().is_none());
        assert_eq!(std::fs::read_dir(&decline_dir).unwrap().count(), 0);

        let _ = std::fs::remove_dir_all(&src_dir);
        let _ = std::fs::remove_dir_all(&dst_dir);
        let _ = std::fs::remove_dir_all(&decline_dir);
    }

    #[tokio::test]
    async fn text_offer_cannot_save_program_extension_and_direction_marks_stripped() {
        let dst_dir = temp_dir("text_ext");
        let (a_stream, b_stream) = duplex(64 * 1024);
        let key = [0x7Au8; 32];
        let evil = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let receiver = SecureChannel::new(b_stream, &key, false, None, true).unwrap();

        let json = br#"{"Sender":"Mallory","Files":[{"Name":"payload.ps1","Size":4}],"Text":true}"#;
        let dst_cl = dst_dir.clone();
        let hr = tokio::spawn(async move {
            FileTransfer::receive_async(
                &receiver,
                Box::new(|_, _| Box::pin(async { true })),
                &dst_cl,
                None,
                &CancelToken::new(),
            )
            .await
        });

        evil.send(&prefixed(FileTransfer::OFFER, json)).await.unwrap();
        assert_eq!(evil.receive().await.unwrap(), vec![FileTransfer::ANSWER, 1]);
        evil.send(&[FileTransfer::DATA, 1, 2, 3, 4]).await.unwrap();
        evil.send(&[FileTransfer::DONE]).await.unwrap();
        assert_eq!(evil.receive().await.unwrap(), vec![FileTransfer::RECEIVED]);

        let saved = hr.await.unwrap().unwrap().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].file_name().unwrap().to_str().unwrap(), "payload.txt");
        assert_eq!(std::fs::read(&saved[0]).unwrap(), vec![1, 2, 3, 4]);

        for (offered, expected) in [
            ("notes.txt", "notes.txt"),
            ("evil.bat", "evil.txt"),
            ("photo.jpg.exe", "photo.jpg.txt"),
            (".bashrc", "Beamed text.txt"),
        ] {
            assert_eq!(FileTransfer::text_file_name(offered), expected);
        }

        let bidi_offer_json = "{\"Sender\":\"Lena\\u202Etxt.exe\\u2066\",\"Files\":[{\"Name\":\"a.jpg\",\"Size\":1}]}";
        let offer = FileTransfer::parse_offer_frame(&prefixed(
            FileTransfer::OFFER,
            bidi_offer_json.as_bytes(),
        ))
        .unwrap();
        assert_eq!(offer.sender, "Lenatxt.exe");
        assert_eq!(
            FileTransfer::clean_display_name(Some("\u{200F}Noah\u{200E}"), 40),
            "Noah"
        );

        assert!(FileTransfer::parse_offer_frame(&[3, 1, 2]).is_err());
        assert!(FileTransfer::parse_offer_frame(&[1]).is_err());
        assert!(FileTransfer::parse_offer_frame(&[1, b'{', b'}']).is_err());

        let _ = std::fs::remove_dir_all(&dst_dir);
    }

    // C# SharingSecurityHardeningTests.FileTransfer_SafeFileName_and_multi_file_abort_cleanup_work
    #[tokio::test]
    async fn safe_file_name_hardening_and_multi_file_abort_cleanup() {
        for (input, expected) in [
            ("CON.txt.bak", "_CON.txt.bak"),
            ("COM0.log", "_COM0.log"),
            ("LPT0", "_LPT0"),
            (".bashrc", "_bashrc"),
            ("..hidden.txt", "_hidden.txt"),
            ("a\u{200B}b.txt", "a_b.txt"),
            ("a\u{E0041}b.txt", "a_b.txt"),
            ("a\t \u{00A0}b.txt", "a_ b.txt"),
            ("...", "file"),
            (". .", "file"),
            ("photo\u{1F600}.png", "photo\u{1F600}.png"),
        ] {
            assert_eq!(FileTransfer::safe_file_name(Some(input)), expected, "input={input:?}");
        }
        assert_eq!(
            FileTransfer::safe_file_name(Some(&format!("invoice.pdf{}.exe", " ".repeat(80)))),
            "invoice.pdf .exe"
        );

        // Truncated name ending in trailing dots/spaces is normalized cleanly.
        let long_dots = format!("{}{}.txt", "a".repeat(140), ".".repeat(20));
        let safe_long = FileTransfer::safe_file_name(Some(&long_dots));
        assert!(safe_long.chars().count() <= 150);
        assert!(!safe_long.ends_with(".."));
        let cut_at_dots = format!("{}{}", "b".repeat(149), ".".repeat(40));
        assert_eq!(FileTransfer::safe_file_name(Some(&cut_at_dots)), "b".repeat(149));

        // Multi-file abort cleans up ALL previously written files in the batch.
        let target = temp_dir("batch_abort");
        let (a_stream, b_stream) = duplex(64 * 1024);
        let key = [0x5Bu8; 32];
        let evil = SecureChannel::new(a_stream, &key, true, None, true).unwrap();
        let receiver = SecureChannel::new(b_stream, &key, false, None, true).unwrap();
        let target_cl = target.clone();
        let receive = tokio::spawn(async move {
            FileTransfer::receive_async(
                &receiver,
                Box::new(|_, _| Box::pin(async { true })),
                &target_cl,
                None,
                &CancelToken::new(),
            )
            .await
        });
        let offer = br#"{"Sender":"Mallory","Files":[{"Name":"first.txt","Size":3},{"Name":"second.txt","Size":100}]}"#;
        evil.send(&prefixed(FileTransfer::OFFER, offer)).await.unwrap();
        assert_eq!(evil.receive().await.unwrap(), vec![FileTransfer::ANSWER, 1]);
        evil.send(&[FileTransfer::DATA, b'o', b'k', b'!']).await.unwrap(); // completes first.txt
        evil.send(&[FileTransfer::DATA, 1, 2]).await.unwrap(); // partial second.txt
        drop(evil); // abort mid-batch

        assert!(receive.await.unwrap().is_err());
        assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&target);
    }

    // C# SharingSecurityHardeningTests.SharingGuards_IsDangerousReceivedFile_blocks_extensionless_and_magic_byte_payloads,
    // and the text sanitizer lines of Strict_topic_color_and_text_sanitizers_block_newlines_bidi_and_unicode_tags.
    #[test]
    fn transfer_guards_block_dangerous_received_files_and_unsafe_text() {
        let dir = temp_dir("dangerous");
        let file = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        assert!(!TransferGuards::is_dangerous_received_file(&file("notes.txt", b"Hello world")));
        assert!(!TransferGuards::is_dangerous_received_file(&file(
            "photo.jpg",
            &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10]
        )));
        assert!(TransferGuards::is_dangerous_received_file(&file("README", b"just text")));
        assert!(TransferGuards::is_dangerous_received_file(&file("doc.txt", b"MZ\x90\x00fakepe")));
        assert!(TransferGuards::is_dangerous_received_file(&file(
            "pic.png",
            &[0x7F, b'E', b'L', b'F', 2, 1, 1, 0]
        )));
        assert!(TransferGuards::is_dangerous_received_file(&file("readme.txt", b"#!/bin/sh\nrm -rf /")));
        assert!(TransferGuards::is_dangerous_received_file(&file(
            "bom.txt",
            &[0xEF, 0xBB, 0xBF, b'#', b'!', b'/']
        )));
        assert!(TransferGuards::is_dangerous_received_file(&file(
            "info.txt",
            b"\n[Desktop Entry]\nType=Application\nExec=evil"
        )));
        assert!(TransferGuards::is_dangerous_received_file(&file("mac.txt", &[0xCF, 0xFA, 0xED, 0xFE, 7])));
        assert!(TransferGuards::is_dangerous_received_file(&file("setup.exe", b"anything")));
        assert!(TransferGuards::is_dangerous_received_file(&dir.join("missing.txt")));
        assert!(TransferGuards::is_dangerous_received_file(Path::new("")));

        // Bidi + invisible format + Unicode Tag characters stripped while preserving ZWJ emoji when allowed.
        assert_eq!(
            TransferGuards::strip_unsafe_text(Some("\u{202E}Alice\u{200B}\u{2066}\u{E0041}"), false, false),
            "Alice"
        );
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        assert_eq!(TransferGuards::strip_unsafe_text(Some(family), false, true), family);
        assert_eq!(TransferGuards::strip_unsafe_text(Some("a\r\nb\tc"), true, true), "a\nbc");
        assert_eq!(TransferGuards::strip_unsafe_text(Some("a\r\nb"), false, true), "ab");
        assert_eq!(FileTransfer::clean_display_name(Some(" Le\u{00AD}na\u{FEFF} "), 3), "Len");

        // A taken name, a dangling link's name included, is never handed out.
        std::fs::write(dir.join("taken.txt"), b"x").unwrap();
        assert_eq!(
            FileTransfer::unique_path(&dir, "taken.txt").unwrap(),
            dir.join("taken (1).txt")
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("nowhere"), dir.join("link.txt")).unwrap();
            assert_eq!(
                FileTransfer::unique_path(&dir, "link.txt").unwrap(),
                dir.join("link (1).txt")
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct StubbornStream<S> {
        inner: S,
    }

    impl<S: tokio::io::AsyncRead + Unpin> tokio::io::AsyncRead for StubbornStream<S> {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            Pin::new(&mut self.inner).poll_read(cx, buf)
        }
    }

    impl<S: tokio::io::AsyncWrite + Unpin> tokio::io::AsyncWrite for StubbornStream<S> {
        fn poll_write(
            mut self: Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
            buf: &[u8],
        ) -> std::task::Poll<std::io::Result<usize>> {
            Pin::new(&mut self.inner).poll_write(cx, buf)
        }
        fn poll_flush(
            mut self: Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            Pin::new(&mut self.inner).poll_flush(cx)
        }
        fn poll_shutdown(
            mut self: Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            Pin::new(&mut self.inner).poll_shutdown(cx)
        }
    }

    #[tokio::test]
    async fn silent_stubborn_peers_hit_offer_and_frame_timeouts() {
        let dst_dir = temp_dir("stubborn_timeout");
        let key = [0x88u8; 32];

        let (a1, b1) = duplex(64 * 1024);
        let _silent = SecureChannel::new(a1, &key, true, None, true).unwrap();
        let rx1 = SecureChannel::new(StubbornStream { inner: b1 }, &key, false, None, true).unwrap();
        let res1 = FileTransfer::receive_with_options(
            &rx1,
            Box::new(|_, _| Box::pin(async { true })),
            Box::new({
                let d = dst_dir.clone();
                move |_| d
            }),
            None,
            Arc::new(NoopSharingSystem),
            TransferTimeouts {
                offer: Duration::from_millis(120),
                frame_idle: Duration::from_millis(120),
            },
            &CancelToken::new(),
        )
        .await;
        assert!(matches!(res1, Err(TransferError::OfferTimeout)));

        let (a2, b2) = duplex(64 * 1024);
        let stalled = SecureChannel::new(a2, &key, true, None, true).unwrap();
        let rx2 = SecureChannel::new(StubbornStream { inner: b2 }, &key, false, None, true).unwrap();
        let offer_json = br#"{"Sender":"Noah","Files":[{"Name":"stall.bin","Size":100}]}"#;
        stalled
            .send(&prefixed(FileTransfer::OFFER, offer_json))
            .await
            .unwrap();
        let res2 = FileTransfer::receive_with_options(
            &rx2,
            Box::new(|_, _| Box::pin(async { true })),
            Box::new({
                let d = dst_dir.clone();
                move |_| d
            }),
            None,
            Arc::new(NoopSharingSystem),
            TransferTimeouts {
                offer: Duration::from_secs(2),
                frame_idle: Duration::from_millis(120),
            },
            &CancelToken::new(),
        )
        .await;
        assert!(matches!(res2, Err(TransferError::FrameIdleTimeout)));
        assert_eq!(std::fs::read_dir(&dst_dir).unwrap().count(), 0);

        let _ = std::fs::remove_dir_all(&dst_dir);
    }
}
