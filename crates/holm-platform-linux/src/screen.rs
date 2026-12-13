//! Screen capture (`zwlr_screencopy_manager_v1` -> `grim` -> `org.freedesktop.portal.Screenshot`
//! -> `spectacle` -> `gnome-screenshot` -> X11 `get_image`), PNG decode + `allow_scaled_whole` crop
//! (`png 0.18`), `tesseract` OCR, and `hide_from_capture` (`false`).

use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use holm_core::security::SecurityGuards;
use holm_platform::{BoxFuture, NativeWindow, ScreenGrabber, ScreenImage, ScreenPlatform};
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat, ImageOrder};
use zbus::MatchRule;
use zbus::message::Type as MessageType;
use zbus::zvariant::{OwnedValue, Value};

use crate::bus::{Bus, value_text};
use crate::file_checks;
use crate::screen_grabber::{LinuxScreenGrabber, capture_wayland_screencopy};
use crate::x11::{self, find_exe};

static TESSERACT_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();

pub const MAX_SCREENSHOT_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_SCREENSHOT_SIDE: i32 = 16384;
pub const MAX_SCREENSHOT_PIXELS: i64 = 64 * 1024 * 1024;
const MAX_OCR_OUTPUT_BYTES: usize = 1024 * 1024;
const MAX_OCR_INPUT_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Default)]
pub struct LinuxScreenPlatform;

struct TempScreenshotGuard {
    file: PathBuf,
    dir: Option<PathBuf>,
}

impl Drop for TempScreenshotGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.file);
        if let Some(ref dir) = self.dir {
            let _ = fs::remove_dir(dir);
        }
    }
}

impl LinuxScreenPlatform {
    pub fn new() -> Self {
        Self
    }

    fn tesseract() -> Option<&'static PathBuf> {
        TESSERACT_PATH.get_or_init(|| find_exe("tesseract")).as_ref()
    }

    /// Decodes encoded PNG bytes into BGRA (`alpha = 0xFF`) and applies the `allow_scaled_whole`
    /// multi-monitor crop heuristic matching `Holm.Platform.Linux/LinuxScreenPlatform.cs`.
    pub fn decode_image(
        encoded: &[u8],
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        allow_scaled_whole: bool,
    ) -> Option<ScreenImage> {
        if encoded.is_empty()
            || encoded.len() > MAX_SCREENSHOT_BYTES
            || width <= 0
            || height <= 0
        {
            return None;
        }
        let mut decoder = png::Decoder::new(Cursor::new(encoded));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().ok()?;
        let info = reader.info();
        let dec_w = i32::try_from(info.width).ok()?;
        let dec_h = i32::try_from(info.height).ok()?;
        if dec_w <= 0
            || dec_h <= 0
            || dec_w > MAX_SCREENSHOT_SIDE
            || dec_h > MAX_SCREENSHOT_SIDE
            || i64::from(dec_w) * i64::from(dec_h) > MAX_SCREENSHOT_PIXELS
        {
            return None;
        }
        let mut raw = vec![0u8; reader.output_buffer_size()?];
        let out_info = reader.next_frame(&mut raw).ok()?;
        let color_type = out_info.color_type;
        let raw = &raw[..out_info.buffer_size()];

        let (sx, sy, sw, sh) = if dec_w == width && dec_h == height {
            (0, 0, dec_w, dec_h)
        } else if x >= 0
            && y >= 0
            && x.checked_add(width).is_some_and(|xw| dec_w >= xw)
            && y.checked_add(height).is_some_and(|yh| dec_h >= yh)
            && (x > 0
                || y > 0
                || !allow_scaled_whole
                || (((dec_w as f64) / (dec_h as f64)) - ((width as f64) / (height as f64))).abs()
                    > 0.05)
        {
            (x, y, width, height)
        } else if !allow_scaled_whole {
            return None;
        } else {
            (0, 0, dec_w, dec_h)
        };

        let bgra_len = (sw as usize).checked_mul(sh as usize)?.checked_mul(4)?;
        let mut bgra = vec![0u8; bgra_len];
        let bpp = match color_type {
            png::ColorType::Rgba => 4,
            png::ColorType::Rgb => 3,
            png::ColorType::GrayscaleAlpha => 2,
            png::ColorType::Grayscale => 1,
            png::ColorType::Indexed => return None, // EXPAND converts Indexed -> Rgb/Rgba
        };

        for row in 0..sh {
            let src_y = (sy + row) as usize;
            let dst_row_off = (row as usize) * (sw as usize) * 4;
            for col in 0..sw {
                let src_x = (sx + col) as usize;
                let sp = (src_y * (dec_w as usize) + src_x) * bpp;
                let dp = dst_row_off + (col as usize) * 4;
                if sp + bpp > raw.len() {
                    return None;
                }
                match color_type {
                    png::ColorType::Rgba => {
                        let r = raw[sp];
                        let g = raw[sp + 1];
                        let b = raw[sp + 2];
                        let a = raw[sp + 3];
                        if a == 255 {
                            bgra[dp] = b;
                            bgra[dp + 1] = g;
                            bgra[dp + 2] = r;
                        } else {
                            let a16 = a as u16;
                            bgra[dp] = ((b as u16 * a16) / 255) as u8;
                            bgra[dp + 1] = ((g as u16 * a16) / 255) as u8;
                            bgra[dp + 2] = ((r as u16 * a16) / 255) as u8;
                        }
                    }
                    png::ColorType::Rgb => {
                        bgra[dp] = raw[sp + 2];
                        bgra[dp + 1] = raw[sp + 1];
                        bgra[dp + 2] = raw[sp];
                    }
                    png::ColorType::GrayscaleAlpha => {
                        let v = ((raw[sp] as u16 * raw[sp + 1] as u16) / 255) as u8;
                        bgra[dp] = v;
                        bgra[dp + 1] = v;
                        bgra[dp + 2] = v;
                    }
                    png::ColorType::Grayscale => {
                        let v = raw[sp];
                        bgra[dp] = v;
                        bgra[dp + 1] = v;
                        bgra[dp + 2] = v;
                    }
                    png::ColorType::Indexed => unreachable!(),
                }
                bgra[dp + 3] = 0xFF;
            }
        }

        Some(ScreenImage {
            width: sw,
            height: sh,
            bgra,
        })
    }

    async fn capture_wayland(x: i32, y: i32, width: i32, height: i32) -> Option<ScreenImage> {
        let wlr = tokio::task::spawn_blocking(move || {
            capture_wayland_screencopy(x, y, width, height, 0)
        })
        .await
        .ok()
        .flatten();
        if let Some(img) = wlr {
            return Some(img);
        }
        if let Some(img) = Self::capture_grim(x, y, width, height).await {
            return Some(img);
        }
        if let Some(img) = Self::capture_portal(x, y, width, height).await {
            return Some(img);
        }
        if let Some(img) =
            Self::capture_cli_file("spectacle", &["-b", "-n", "-f", "-o"], x, y, width, height)
                .await
        {
            return Some(img);
        }
        if let Some(img) =
            Self::capture_cli_file("gnome-screenshot", &["-f"], x, y, width, height).await
        {
            return Some(img);
        }
        None
    }

    async fn capture_grim(x: i32, y: i32, width: i32, height: i32) -> Option<ScreenImage> {
        let exe = find_exe("grim")?;
        tokio::task::spawn_blocking(move || {
            let mut cmd = Command::new(exe);
            cmd.args(["-g", &format!("{x},{y} {width}x{height}"), "-t", "png", "-"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            unsafe {
                cmd.pre_exec(|| {
                    libc::setsid();
                    Ok(())
                });
            }
            let mut child = cmd.spawn().ok()?;
            let pgid = child.id() as i32;
            let stdout = child.stdout.take()?;
            let reader = std::thread::spawn(move || {
                // One byte over the cap shows a flood; nothing more is read.
                let mut buf = Vec::new();
                let mut limited = std::io::Read::take(stdout, MAX_SCREENSHOT_BYTES as u64 + 1);
                let _ = std::io::Read::read_to_end(&mut limited, &mut buf);
                buf
            });
            let deadline = Instant::now() + Duration::from_secs(3);
            let ok = loop {
                match child.try_wait() {
                    Ok(Some(st)) => break st.success(),
                    Ok(None) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    _ => {
                        unsafe {
                            libc::killpg(pgid, libc::SIGKILL);
                        }
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = reader.join();
                        return None;
                    }
                }
            };
            let bytes = reader.join().ok()?;
            if !ok || bytes.is_empty() || bytes.len() > MAX_SCREENSHOT_BYTES {
                return None;
            }
            Self::decode_image(&bytes, 0, 0, width, height, true)
        })
        .await
        .ok()
        .flatten()
    }

    async fn capture_portal(x: i32, y: i32, width: i32, height: i32) -> Option<ScreenImage> {
        let bus = Bus::session();
        let conn = bus.connect().await?;
        let token = format!(
            "holm_{:x}_{:x}",
            std::process::id(),
            jiff::Timestamp::now().as_nanosecond() & 0xffff_ffff
        );
        let sender = conn
            .unique_name()
            .map(|u| u.as_str().trim_start_matches(':').replace('.', "_"))
            .unwrap_or_default();
        let expected_path = if !sender.is_empty() {
            format!("/org/freedesktop/portal/desktop/request/{sender}/{token}")
        } else {
            String::new()
        };

        let rule = MatchRule::builder()
            .msg_type(MessageType::Signal)
            .sender("org.freedesktop.portal.Desktop")
            .and_then(|b| b.interface("org.freedesktop.portal.Request"))
            .and_then(|b| b.member("Response"))
            .ok()?
            .build();
        let mut stream = zbus::MessageStream::for_match_rule(rule, &conn, None)
            .await
            .ok()?;

        let mut options: HashMap<&str, Value<'_>> = HashMap::new();
        options.insert("handle_token", Value::from(token.as_str()));
        options.insert("interactive", Value::Bool(false));

        let reply = conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.Screenshot"),
                "Screenshot",
                &("", options),
            )
            .await
            .ok()?;
        let actual_path = reply
            .body()
            .deserialize::<zbus::zvariant::OwnedObjectPath>()
            .ok()
            .map(|p| p.to_string())
            .unwrap_or_default();

        let resp = tokio::time::timeout(Duration::from_secs(4), async {
            while let Some(item) = crate::bus::next_message(&mut stream).await {
                let Ok(msg) = item else { continue };
                let header = msg.header();
                let path = header.path().map(|p| p.as_str()).unwrap_or("");
                let matched = (!expected_path.is_empty() && path == expected_path)
                    || (!actual_path.is_empty() && path == actual_path)
                    || (expected_path.is_empty() && path.ends_with(&format!("/{token}")));
                if !matched {
                    continue;
                }
                if let Ok((code, results)) =
                    msg.body().deserialize::<(u32, HashMap<String, OwnedValue>)>()
                {
                    let uri = results.get("uri").map(|v| value_text(v));
                    return Some((code, uri));
                }
            }
            None
        })
        .await
        .ok()
        .flatten()?;

        let (code, Some(uri)) = resp else {
            return None;
        };
        if code != 0 || uri.is_empty() {
            return None;
        }
        let local = Self::validate_portal_file_uri(Some(&uri))?;
        let bytes = file_checks::read_bounded_file_async(
            &local,
            MAX_SCREENSHOT_BYTES,
            Duration::from_secs(4),
        )
        .await;
        if file_checks::is_regular_file(&local, MAX_SCREENSHOT_BYTES as u64) {
            let _ = tokio::fs::remove_file(&local).await;
        }
        Self::decode_image(&bytes?, x, y, width, height, true)
    }

    /// The local file a portal screenshot address names: a plain `file:///…` address of a
    /// regular file, without host, query or fragment.
    pub fn validate_portal_file_uri(uri: Option<&str>) -> Option<PathBuf> {
        let uri = uri.filter(|u| !u.trim().is_empty() && u.encode_utf16().count() <= 4096)?;
        let parsed = url::Url::parse(uri).ok()?;
        if parsed.scheme() != "file"
            || parsed.host_str().is_some_and(|host| !host.is_empty())
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return None;
        }
        let local = parsed.to_file_path().ok()?;
        if !local.is_absolute() {
            return None;
        }
        file_checks::is_regular_file(&local, MAX_SCREENSHOT_BYTES as u64).then_some(local)
    }

    /// The picture tesseract may read: an absolute path to a regular file that cannot be taken
    /// for an option.
    pub fn validate_ocr_path(path: &Path) -> Option<PathBuf> {
        let raw = path.to_str()?;
        if raw.trim().is_empty() || raw.encode_utf16().count() > 4096 {
            return None;
        }
        let trimmed = raw.trim();
        if trimmed.starts_with('-')
            || trimmed.chars().any(char::is_control)
            || !trimmed.starts_with('/')
        {
            return None;
        }
        let full = SecurityGuards::full_path(trimmed)?;
        if full.is_empty() || full.starts_with('-') {
            return None;
        }
        let full = PathBuf::from(full);
        file_checks::is_regular_file(&full, MAX_OCR_INPUT_BYTES).then_some(full)
    }

    fn prepare_private_screenshot_path() -> Option<TempScreenshotGuard> {
        if let Ok(dir) = SecurityGuards::get_private_temp_directory("Screen")
            && let Ok((file_path, file)) =
                SecurityGuards::create_private_temp_file(&dir, ".png", Some("holm-pick-"))
        {
            drop(file);
            return Some(TempScreenshotGuard {
                file: file_path,
                dir: None,
            });
        }

        use std::os::unix::fs::DirBuilderExt;
        let nonce = jiff::Timestamp::now().as_nanosecond() & 0xffff_ffff;
        for attempt in 0..8u32 {
            let sub = std::env::temp_dir().join(format!(
                "holm-screen-{}-{:08x}-{}",
                std::process::id(),
                nonce,
                attempt
            ));
            if fs::DirBuilder::new().mode(0o700).create(&sub).is_ok() {
                if let Ok((file_path, file)) =
                    SecurityGuards::create_private_temp_file(&sub, ".png", Some("holm-pick-"))
                {
                    drop(file);
                    return Some(TempScreenshotGuard {
                        file: file_path,
                        dir: Some(sub),
                    });
                }
                let _ = fs::remove_dir_all(&sub);
            }
        }
        None
    }

    async fn capture_cli_file(
        exe_name: &'static str,
        args_before_path: &'static [&'static str],
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Option<ScreenImage> {
        let exe = find_exe(exe_name)?;
        tokio::task::spawn_blocking(move || {
            let guard = Self::prepare_private_screenshot_path()?;
            let mut cmd = Command::new(exe);
            cmd.args(args_before_path)
                .arg(&guard.file)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let mut child = cmd.spawn().ok()?;
            let deadline = Instant::now() + Duration::from_secs(4);
            let ok = loop {
                match child.try_wait() {
                    Ok(Some(st)) => break st.success(),
                    Ok(None) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return None;
                    }
                }
            };
            let bytes = if ok {
                file_checks::read_bounded_file(&guard.file, MAX_SCREENSHOT_BYTES)
            } else {
                None
            };
            drop(guard);
            let bytes = bytes?;
            Self::decode_image(&bytes, x, y, width, height, true)
        })
        .await
        .ok()
        .flatten()
    }

    fn capture_x11(x: i32, y: i32, width: i32, height: i32) -> Option<ScreenImage> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let (conn, screen_idx) = x11::try_connect()?;
        let root = conn.setup().roots.get(screen_idx)?.root;
        let byte_order = conn.setup().image_byte_order;
        let geom = conn.get_geometry(root).ok()?.reply().ok()?;
        let root_w = geom.width as i32;
        let root_h = geom.height as i32;

        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = x.saturating_add(width).min(root_w);
        let y1 = y.saturating_add(height).min(root_h);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let rw = x1 - x0;
        let rh = y1 - y0;

        let img = conn
            .get_image(
                ImageFormat::Z_PIXMAP,
                root,
                x0 as i16,
                y0 as i16,
                rw as u16,
                rh as u16,
                u32::MAX,
            )
            .ok()?
            .reply()
            .ok()?;

        if img.depth != 32 && img.depth != 24 {
            return None;
        }

        let bgra_len = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        let mut bgra = vec![0u8; bgra_len];
        for i in (3..bgra.len()).step_by(4) {
            bgra[i] = 0xFF;
        }

        let dst_off_x = (x0 as i64 - x as i64) as usize;
        let dst_off_y = (y0 as i64 - y as i64) as usize;
        let bpp_bytes = if img.data.len() >= (rw as usize) * (rh as usize) * 4 {
            4
        } else {
            3
        };
        let src_stride = (rw as usize) * bpp_bytes;

        for row in 0..(rh as usize) {
            let src_row = row * src_stride;
            let dst_row = ((dst_off_y + row) * (width as usize) + dst_off_x) * 4;
            if bpp_bytes == 4 && byte_order == ImageOrder::LSB_FIRST {
                let len = (rw as usize) * 4;
                if src_row + len <= img.data.len() && dst_row + len <= bgra.len() {
                    bgra[dst_row..dst_row + len]
                        .copy_from_slice(&img.data[src_row..src_row + len]);
                    for i in (dst_row + 3..dst_row + len).step_by(4) {
                        bgra[i] = 0xFF;
                    }
                }
            } else if bpp_bytes == 4 {
                for col in 0..(rw as usize) {
                    let s = src_row + col * 4;
                    let d = dst_row + col * 4;
                    if s + 3 < img.data.len() && d + 3 < bgra.len() {
                        bgra[d] = img.data[s + 3];
                        bgra[d + 1] = img.data[s + 2];
                        bgra[d + 2] = img.data[s + 1];
                        bgra[d + 3] = 0xFF;
                    }
                }
            } else {
                for col in 0..(rw as usize) {
                    let s = src_row + col * 3;
                    let d = dst_row + col * 4;
                    if s + 2 < img.data.len() && d + 3 < bgra.len() {
                        if byte_order == ImageOrder::LSB_FIRST {
                            bgra[d] = img.data[s];
                            bgra[d + 1] = img.data[s + 1];
                            bgra[d + 2] = img.data[s + 2];
                        } else {
                            bgra[d] = img.data[s + 2];
                            bgra[d + 1] = img.data[s + 1];
                            bgra[d + 2] = img.data[s];
                        }
                        bgra[d + 3] = 0xFF;
                    }
                }
            }
        }

        Some(ScreenImage {
            width,
            height,
            bgra,
        })
    }
}

impl ScreenPlatform for LinuxScreenPlatform {
    fn capture_async(
        &self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> BoxFuture<'_, Option<ScreenImage>> {
        Box::pin(async move {
            if width <= 0 || height <= 0 {
                return None;
            }
            if x11::is_wayland_session()
                && let Some(img) = Self::capture_wayland(x, y, width, height).await
            {
                return Some(img);
            }
            tokio::task::spawn_blocking(move || Self::capture_x11(x, y, width, height))
                .await
                .ok()
                .flatten()
        })
    }

    fn can_read_text(&self) -> bool {
        Self::tesseract().is_some()
    }

    fn read_text_async(&self, path: &Path) -> BoxFuture<'_, Option<String>> {
        let owned = path.to_path_buf();
        Box::pin(async move {
            let tesseract = Self::tesseract()?.clone();
            let safe_path = Self::validate_ocr_path(&owned)?;
            tokio::task::spawn_blocking(move || {
                let mut child = Command::new(tesseract)
                    .arg(&safe_path)
                    .arg("stdout")
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                    .ok()?;
                let stdout = child.stdout.take()?;
                let reader = std::thread::spawn(move || {
                    let mut buf = Vec::new();
                    let mut limited = std::io::Read::take(stdout, MAX_OCR_OUTPUT_BYTES as u64 + 1);
                    let _ = std::io::Read::read_to_end(&mut limited, &mut buf);
                    buf
                });
                let deadline = Instant::now() + Duration::from_secs(15);
                let ok = loop {
                    match child.try_wait() {
                        Ok(Some(st)) => break st.success(),
                        Ok(None) if Instant::now() < deadline => {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        _ => {
                            // One that hangs mustn't stay behind.
                            let _ = child.kill();
                            let _ = child.wait();
                            let _ = reader.join();
                            return None;
                        }
                    }
                };
                let raw = reader.join().ok()?;
                if !ok || raw.len() > MAX_OCR_OUTPUT_BYTES {
                    return None;
                }
                let text = String::from_utf8_lossy(&raw);
                let joined = text
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n");
                Some(joined)
            })
            .await
            .ok()
            .flatten()
        })
    }

    fn open_grabber(
        &self,
        x: i32,
        y: i32,
        area_width: i32,
        area_height: i32,
        width: i32,
        height: i32,
    ) -> Option<Box<dyn ScreenGrabber>> {
        LinuxScreenGrabber::open(x, y, area_width, area_height, width, height)
            .map(|g| Box::new(g) as Box<dyn ScreenGrabber>)
    }

    fn hide_from_capture(&self, _window: NativeWindow, _hide: bool) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_png(w: u32, h: u32, right_half_rgb: [u8; 3]) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut buf, w, h);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            let mut data = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                for x in 0..w {
                    let i = ((y * w + x) * 4) as usize;
                    if x < w / 2 {
                        data[i] = 10;
                        data[i + 1] = 20;
                        data[i + 2] = 30;
                    } else {
                        data[i] = right_half_rgb[0];
                        data[i + 1] = right_half_rgb[1];
                        data[i + 2] = right_half_rgb[2];
                    }
                    data[i + 3] = 255;
                }
            }
            writer.write_image_data(&data).unwrap();
        }
        buf
    }

    #[test]
    fn decodes_and_crops_multi_monitor_portal_screenshot() {
        let png = make_png(200, 100, [0x11, 0x22, 0x33]);
        let crop = LinuxScreenPlatform::decode_image(&png, 100, 0, 100, 100, true).unwrap();
        assert_eq!((crop.width, crop.height), (100, 100));
        assert_eq!(crop.bgra[0], 0x33);
        assert_eq!(crop.bgra[1], 0x22);
        assert_eq!(crop.bgra[2], 0x11);
        assert_eq!(crop.bgra[3], 0xFF);
    }

    #[test]
    fn keeps_full_resolution_when_single_screen_scale_differs() {
        let png = make_png(200, 100, [0x44, 0x55, 0x66]);
        let shot = LinuxScreenPlatform::decode_image(&png, 0, 0, 100, 50, true).unwrap();
        assert_eq!((shot.width, shot.height), (200, 100));
    }

    #[test]
    fn returns_null_for_corrupt_screenshot_bytes() {
        assert!(LinuxScreenPlatform::decode_image(&[1, 2, 3, 4], 0, 0, 10, 10, true).is_none());
    }

    #[test]
    fn decodes_indexed_and_16bit_png_safely() {
        // 16-bit RGBA PNG
        let mut buf16 = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut buf16, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Sixteen);
            let mut w = enc.write_header().unwrap();
            let px = [0xAAu8, 0x00, 0xBB, 0x00, 0xCC, 0x00, 0xFF, 0xFF].repeat(4);
            w.write_image_data(&px).unwrap();
        }
        let img16 = LinuxScreenPlatform::decode_image(&buf16, 0, 0, 2, 2, false).unwrap();
        assert_eq!(&img16.bgra[0..4], &[0xCC, 0xBB, 0xAA, 0xFF]);

        // Indexed 2x2 PNG
        let mut buf_idx = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut buf_idx, 2, 2);
            enc.set_color(png::ColorType::Indexed);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_palette(vec![0x11, 0x22, 0x33]);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[0, 0, 0, 0]).unwrap();
        }
        let img_idx = LinuxScreenPlatform::decode_image(&buf_idx, 0, 0, 2, 2, false).unwrap();
        assert_eq!(&img_idx.bgra[0..4], &[0x33, 0x22, 0x11, 0xFF]);

        // Indexed 2x2 PNG with tRNS alpha (expands to Rgba)
        let mut buf_idx_alpha = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut buf_idx_alpha, 2, 2);
            enc.set_color(png::ColorType::Indexed);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_palette(vec![0xFF, 0x00, 0x00]);
            enc.set_trns(vec![0x80]);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[0, 0, 0, 0]).unwrap();
        }
        let img_idx_alpha =
            LinuxScreenPlatform::decode_image(&buf_idx_alpha, 0, 0, 2, 2, false).unwrap();
        assert_eq!(&img_idx_alpha.bgra[0..4], &[0x00, 0x00, 0x80, 0xFF]);
    }

    #[test]
    fn decode_image_extreme_crop_coords_do_not_overflow() {
        let png = make_png(4, 4, [0x11, 0x22, 0x33]);
        assert!(LinuxScreenPlatform::decode_image(&png, i32::MAX, 0, 10, 4, false).is_none());
        assert!(LinuxScreenPlatform::decode_image(&png, 0, i32::MAX, 4, 10, false).is_none());
        assert!(
            LinuxScreenPlatform::decode_image(&png, i32::MAX, i32::MAX, 10, 10, false).is_none()
        );
    }

    #[test]
    fn validates_portal_uris_ocr_paths_and_fully_qualified_path_entries() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::TempDir::new().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        let shot = root.join("shot.png");
        fs::write(&shot, [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]).unwrap();
        let shot_uri = url::Url::from_file_path(&shot).unwrap().to_string();
        let portal = |uri: &str| LinuxScreenPlatform::validate_portal_file_uri(Some(uri));

        assert_eq!(portal(&shot_uri), Some(shot.clone()));
        assert_eq!(portal("file://evil.host/tmp/shot.png"), None);
        assert_eq!(portal("https://example.com/shot.png"), None);
        assert_eq!(portal(&format!("{shot_uri}?q=1")), None);
        assert_eq!(portal(&format!("{shot_uri}#frag")), None);
        assert_eq!(LinuxScreenPlatform::validate_portal_file_uri(None), None);

        assert_eq!(LinuxScreenPlatform::validate_ocr_path(&shot), Some(shot.clone()));
        assert_eq!(LinuxScreenPlatform::validate_ocr_path(Path::new("-l")), None);
        assert_eq!(LinuxScreenPlatform::validate_ocr_path(Path::new("--psm=6")), None);
        assert_eq!(LinuxScreenPlatform::validate_ocr_path(Path::new("relative/shot.png")), None);
        // A directory, not a regular file
        assert_eq!(LinuxScreenPlatform::validate_ocr_path(&root), None);

        // Relative PATH entries ('.' or 'relative/dir') are ignored
        let exe = root.join("fake-tool");
        fs::write(&exe, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(x11::find_exe_in("fake-tool", ".:relative/dir"), None);
        assert_eq!(
            x11::find_exe_in("fake-tool", &format!(".:{}", root.display())),
            Some(exe)
        );
        assert_eq!(x11::find_exe_in("../fake-tool", &root.display().to_string()), None);

        // Oversized screenshot buffer and oversized picture are rejected before decoding
        let flood = vec![0u8; MAX_SCREENSHOT_BYTES + 1];
        assert!(LinuxScreenPlatform::decode_image(&flood, 0, 0, 10, 10, true).is_none());
        let wide = make_png(MAX_SCREENSHOT_SIDE as u32 + 1, 1, [0, 0, 0]);
        assert!(
            LinuxScreenPlatform::decode_image(&wide, 0, 0, MAX_SCREENSHOT_SIDE + 1, 1, true)
                .is_none()
        );
    }

    #[test]
    fn private_screenshot_path_uses_0700_dir_and_cleans_up() {
        use std::os::unix::fs::PermissionsExt;

        let guard = LinuxScreenPlatform::prepare_private_screenshot_path()
            .expect("private screenshot path should be created");
        let file_path = guard.file.clone();
        let parent = file_path.parent().expect("file must have a parent dir");

        let dir_meta = fs::symlink_metadata(parent).unwrap();
        assert!(!dir_meta.file_type().is_symlink());
        assert_eq!(dir_meta.permissions().mode() & 0o077, 0);

        let file_meta = fs::symlink_metadata(&file_path).unwrap();
        assert!(file_meta.is_file());
        assert_eq!(file_meta.permissions().mode() & 0o077, 0);

        drop(guard);
        assert!(!file_path.exists());
    }
}
