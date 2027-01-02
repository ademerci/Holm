//! The loopback thread (C.7): while `Loudness` is wanted it captures what the default render device for *multimedia*
//! plays, in shared mode with `AUDCLNT_STREAMFLAGS_LOOPBACK`, reads every 10 ms and sends one `Loudness` per 10 ms
//! block (`pure::loudness`). A stretch with no packet is sent as 0. Errors: `LoudnessLost`, then retries.
//! shortcut: values go straight to the event sender, not through a bounded queue of 4; add the queue when the core's
//! channel (findings 4 of holm-platform) exists.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use holm_base::msg::WorkerId;
use holm_platform::PlatformEvent;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX,
    eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};

use super::WindowsPlatform;
use crate::pure::loudness::{self, Blocks, Fmt};

static WANTED: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);

/// `Want(Loudness, on)`: starts the thread, or lets it stop and end by itself.
pub fn want(p: &WindowsPlatform, on: bool) {
    WANTED.store(on, Ordering::Release);
    if on && !RUNNING.swap(true, Ordering::AcqRel) {
        let me = p.me.upgrade();
        p.threads.spawn(
            WorkerId::Loopback,
            128 * 1024,
            Box::new(move || {
                let Some(p) = me else {
                    RUNNING.store(false, Ordering::Release);
                    return;
                };
                run(&p);
                RUNNING.store(false, Ordering::Release);
                // A want that came while the thread was ending starts it again.
                if WANTED.load(Ordering::Acquire) {
                    want(&p, true);
                }
            }),
        );
    }
}

#[cfg(test)]
pub fn running() -> bool {
    RUNNING.load(Ordering::Acquire)
}

fn wanted() -> bool {
    WANTED.load(Ordering::Acquire)
}

/// Sleeps `d` in 10 ms steps; false when the topic went meanwhile.
fn nap(d: Duration) -> bool {
    let end = Instant::now() + d;
    while Instant::now() < end {
        if !wanted() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    wanted()
}

fn run(p: &WindowsPlatform) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut fails = 0;
    while wanted() {
        match Stream::open() {
            Some(s) => {
                if s.pump(p) {
                    fails = 0;
                    continue; // the default device changed: reopen at once
                }
            }
            None => p.log("loopback open", super::calls::last_error()),
        }
        if !wanted() {
            break;
        }
        p.send(PlatformEvent::LoudnessLost);
        if !nap(loudness::retry_delay(fails)) {
            break;
        }
        fails += 1;
    }
}

fn enumerator() -> Option<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() }
}

fn default_id(e: &IMMDeviceEnumerator) -> Option<String> {
    unsafe {
        let d = e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
        let p = d.GetId().ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

struct Stream {
    e: IMMDeviceEnumerator,
    id: Option<String>,
    client: IAudioClient,
    capture: IAudioCaptureClient,
    fmt: Fmt,
    block_align: usize,
    blocks: Blocks,
}

impl Stream {
    fn open() -> Option<Stream> {
        let e = enumerator()?;
        let id = default_id(&e);
        unsafe {
            let d = e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
            let client: IAudioClient = d.Activate(CLSCTX_ALL, None).ok()?;
            let raw = client.GetMixFormat().ok()?;
            let w: WAVEFORMATEX = std::ptr::read_unaligned(raw);
            // An extensible format carries its sub-format GUID 24 bytes in; its first field says float or PCM.
            let sub = (w.wFormatTag == 0xFFFE && w.cbSize >= 22)
                .then(|| std::ptr::read_unaligned((raw as *const u8).add(24) as *const u32));
            let fmt = loudness::format(w.wFormatTag, w.wBitsPerSample, sub);
            let ok = fmt.is_some()
                && client
                    .Initialize(
                        AUDCLNT_SHAREMODE_SHARED,
                        AUDCLNT_STREAMFLAGS_LOOPBACK,
                        10_000_000, // 1 s of buffer, in 100 ns units
                        0,
                        raw,
                        None,
                    )
                    .is_ok();
            CoTaskMemFree(Some(raw as _));
            let capture: IAudioCaptureClient = if ok {
                client.GetService().ok()?
            } else {
                return None;
            };
            client.Start().ok()?;
            Some(Stream {
                e,
                id,
                client,
                capture,
                fmt: fmt?,
                block_align: w.nBlockAlign.max(1) as usize,
                blocks: Blocks::new(w.nSamplesPerSec, w.nChannels),
            })
        }
    }

    /// Reads until the topic goes (false, stopped), an error (false) or a new default device (true).
    fn pump(mut self, p: &WindowsPlatform) -> bool {
        let channels = self.block_align / if self.fmt == Fmt::F32 { 4 } else { 2 };
        let mut last_check = Instant::now();
        let r = loop {
            if !wanted() {
                break false;
            }
            let mut got = false;
            loop {
                match unsafe { self.capture.GetNextPacketSize() } {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(_) => return self.stop(false),
                }
                let mut data = std::ptr::null_mut();
                let mut frames = 0u32;
                let mut flags = 0u32;
                if unsafe {
                    self.capture
                        .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                }
                .is_err()
                {
                    return self.stop(false);
                }
                got = true;
                let n = frames as usize * self.block_align;
                let send = &mut |v: f32| p.send(PlatformEvent::Loudness(v));
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    self.blocks.silence(frames as usize * channels, send);
                } else {
                    // SAFETY: the buffer holds `frames` frames of `block_align` bytes until `ReleaseBuffer`.
                    let bytes = unsafe { std::slice::from_raw_parts(data, n) };
                    self.blocks.feed(loudness::samples(self.fmt, bytes), send);
                }
                if unsafe { self.capture.ReleaseBuffer(frames) }.is_err() {
                    return self.stop(false);
                }
            }
            if !got {
                // Loopback delivers nothing while nothing plays: this 10 ms is silence.
                p.send(PlatformEvent::Loudness(0.0));
            }
            // A new default device is followed within 1.5 s.
            if last_check.elapsed() >= Duration::from_secs(1) {
                last_check = Instant::now();
                if default_id(&self.e) != self.id {
                    break true;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        self.stop(r)
    }

    fn stop(self, r: bool) -> bool {
        let _ = unsafe { self.client.Stop() };
        r
    }
}
