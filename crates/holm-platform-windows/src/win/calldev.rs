//! Call devices (WIN-045, WIN-046, C.22): one thread for each open device, answered on its own by `CallDevice`.
//! The microphone fills the call's microphone queue, the speakers play the call's speaker queue with the 240 ms and
//! 60 ms rules, the camera hands its newest frame to the call's function at most every 66 ms.

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use holm_base::msg::{CallQueues, MIC_BLOCK, OpId};
use holm_platform::{CallDevice, CallDeviceResult, EventSender, PlatformEvent};
use windows::Devices::Enumeration::{DeviceClass, DeviceInformation, Panel};
use windows::Foundation::{AsyncStatus, IAsyncAction};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Capture::Frames::{
    MediaFrameReader, MediaFrameReference, MediaFrameSource, MediaFrameSourceKind,
};
use windows::Media::Capture::{
    MediaCapture, MediaCaptureInitializationSettings, MediaCaptureMemoryPreference,
    MediaCaptureSharingMode, StreamingCaptureMode,
};
use windows::Storage::Streams::{Buffer, DataReader};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDCLNT_STREAMOPTIONS_NONE,
    AudioCategory_Communications, AudioClientProperties, DEVICE_STATE, EDataFlow, ERole,
    IAudioCaptureClient, IAudioClient2, IAudioRenderClient, IMMDeviceEnumerator,
    IMMNotificationClient, IMMNotificationClient_Vtbl, MMDeviceEnumerator, WAVEFORMATEX, eCapture,
    eCommunications, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::core::{Error, HRESULT, HSTRING, PCWSTR};

use super::com;
use crate::pure::calldev::{blocks, pick_format, place, result_of, retry_after};

pub type Stop = Arc<AtomicBool>;

const NOT_FOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);
/// 10 ms in 100 ns units.
const TICK: i64 = 100_000;
/// At most one camera frame every 66 ms.
const FRAME_GAP: Duration = Duration::from_millis(66);
const CAMERA_MAX: (u32, u32) = (640, 480);

/// 16 kHz mono 16-bit, converted by the audio engine.
fn format() -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: 1,
        nChannels: 1,
        nSamplesPerSec: 16_000,
        nAvgBytesPerSec: 32_000,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    }
}

/// Sets a flag when the default *communications* device of one direction changes.
struct DefaultWatch {
    flow: EDataFlow,
    changed: Arc<AtomicBool>,
}

type WatchVtbl = IMMNotificationClient_Vtbl;

unsafe extern "system" fn nop1(_: *mut c_void, _: PCWSTR) -> HRESULT {
    HRESULT(0)
}
unsafe extern "system" fn nop_state(_: *mut c_void, _: PCWSTR, _: DEVICE_STATE) -> HRESULT {
    HRESULT(0)
}
unsafe extern "system" fn nop_prop(_: *mut c_void, _: PCWSTR, _: PROPERTYKEY) -> HRESULT {
    HRESULT(0)
}
unsafe extern "system" fn default_changed(
    this: *mut c_void,
    flow: EDataFlow,
    role: ERole,
    _: PCWSTR,
) -> HRESULT {
    let w = unsafe { com::data::<WatchVtbl, DefaultWatch>(this) };
    if flow == w.flow && role == eCommunications {
        w.changed.store(true, Ordering::Release);
    }
    HRESULT(0)
}

static WATCH: WatchVtbl = IMMNotificationClient_Vtbl {
    base__: com::unknown::<WatchVtbl, DefaultWatch>(),
    OnDeviceStateChanged: nop_state,
    OnDeviceAdded: nop1,
    OnDeviceRemoved: nop1,
    OnDefaultDeviceChanged: default_changed,
    OnPropertyValueChanged: nop_prop,
};

pub(super) enum Open {
    Mic(IAudioClient2, IAudioCaptureClient),
    Speakers(IAudioClient2, IAudioRenderClient, u32),
    Camera(MediaCapture, MediaFrameReader),
}

impl Open {
    pub(super) fn close(self) {
        match self {
            Open::Mic(c, _) | Open::Speakers(c, _, _) => {
                let _ = unsafe { c.Stop() };
            }
            Open::Camera(m, r) => {
                if let Ok(a) = r.StopAsync() {
                    let _ = wait_action(&a, Duration::from_secs(2));
                }
                let _ = r.Close();
                let _ = m.Close();
            }
        }
    }
}

/// The work of one device between ticks; an error means the device vanished.
struct Pump {
    queues: CallQueues,
    carry: Vec<i16>,
    last_frame: Option<Instant>,
}

impl Pump {
    fn run(&mut self, o: &Open) -> windows::core::Result<()> {
        match o {
            Open::Mic(_, cap) => unsafe {
                while cap.GetNextPacketSize()? > 0 {
                    let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                    cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                    let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                    let got = if silent || data.is_null() {
                        vec![0i16; frames as usize]
                    } else {
                        std::slice::from_raw_parts(data as *const i16, frames as usize).to_vec()
                    };
                    cap.ReleaseBuffer(frames)?;
                    let out = blocks(&mut self.carry, &got, MIC_BLOCK);
                    let mut q = self.queues.mic.lock().unwrap();
                    for b in out {
                        q.push(b);
                    }
                }
                Ok(())
            },
            Open::Speakers(c, r, size) => unsafe {
                let mut padding = c.GetCurrentPadding()? as usize;
                loop {
                    let (piece, behind) = {
                        let mut q = self.queues.speakers.lock().unwrap();
                        let Some(p) = q.pop() else { break };
                        let behind: usize = q.iter().map(Vec::len).sum();
                        (p, behind)
                    };
                    // Waiting sound: the device buffer and the queue behind this piece (S.3).
                    let Some(lead) = place(padding + behind, piece.len()) else {
                        continue;
                    };
                    let n = lead + piece.len();
                    // Render buffer 500 ms: what does not fit is dropped.
                    if padding + n > *size as usize {
                        continue;
                    }
                    let buf = r.GetBuffer(n as u32)? as *mut i16;
                    let out = std::slice::from_raw_parts_mut(buf, n);
                    out[..lead].fill(0);
                    out[lead..].copy_from_slice(&piece);
                    r.ReleaseBuffer(n as u32, 0)?;
                    padding += n;
                }
                Ok(())
            },
            Open::Camera(_, reader) => {
                if self.last_frame.is_some_and(|t| t.elapsed() < FRAME_GAP) {
                    return Ok(());
                }
                let Some(sink) = self.queues.camera.clone() else {
                    return Ok(());
                };
                let Ok(frame) = reader.TryAcquireLatestFrame() else {
                    return Ok(());
                };
                if let Some((px, w, h)) = bgra(&frame) {
                    self.last_frame = Some(Instant::now());
                    sink(&px, w, h);
                }
                Ok(())
            }
        }
    }
}

/// The newest frame as top-down BGRA, width, height.
fn bgra(frame: &MediaFrameReference) -> Option<(Vec<u8>, u32, u32)> {
    let bmp = frame.VideoMediaFrame().ok()?.SoftwareBitmap().ok()?;
    let bmp = if bmp.BitmapPixelFormat().ok()? == BitmapPixelFormat::Bgra8 {
        bmp
    } else {
        SoftwareBitmap::Convert(&bmp, BitmapPixelFormat::Bgra8).ok()?
    };
    let (w, h) = (
        bmp.PixelWidth().ok()? as u32,
        bmp.PixelHeight().ok()? as u32,
    );
    let len = w.checked_mul(h)?.checked_mul(4)?;
    let buf = Buffer::Create(len).ok()?;
    bmp.CopyToBuffer(&buf).ok()?;
    let mut px = vec![0u8; len as usize];
    DataReader::FromBuffer(&buf).ok()?.ReadBytes(&mut px).ok()?;
    let _ = bmp.Close();
    Some((px, w, h))
}

/// Default device for role *communications*, category Communications, shared, 16 kHz mono 16-bit; render buffer 500 ms.
pub(super) fn open_sound(render: bool) -> windows::core::Result<Open> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let dev =
            en.GetDefaultAudioEndpoint(if render { eRender } else { eCapture }, eCommunications)?;
        let client: IAudioClient2 = dev.Activate(CLSCTX_ALL, None)?;
        let props = AudioClientProperties {
            cbSize: size_of::<AudioClientProperties>() as u32,
            bIsOffload: false.into(),
            eCategory: AudioCategory_Communications,
            Options: AUDCLNT_STREAMOPTIONS_NONE,
        };
        client.SetClientProperties(&props)?;
        let buffer = if render { 50 * TICK } else { 10 * TICK };
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            buffer,
            0,
            &format(),
            None,
        )?;
        let open = if render {
            let size = client.GetBufferSize()?;
            Open::Speakers(
                client.clone(),
                client.GetService::<IAudioRenderClient>()?,
                size,
            )
        } else {
            Open::Mic(client.clone(), client.GetService::<IAudioCaptureClient>()?)
        };
        client.Start()?;
        Ok(open)
    }
}

fn wait_action(a: &IAsyncAction, limit: Duration) -> windows::core::Result<()> {
    let t = Instant::now();
    loop {
        match a.Status()? {
            AsyncStatus::Started if t.elapsed() < limit => {
                std::thread::sleep(Duration::from_millis(20))
            }
            AsyncStatus::Started => {
                let _ = a.Cancel();
                return Err(Error::from(HRESULT(0x8000_4005_u32 as i32)));
            }
            _ => return a.GetResults(),
        }
    }
}

/// The colour source of the camera with the format of WIN-046 set, and a `Bgra8` frame reader started.
fn reader(m: &MediaCapture) -> windows::core::Result<MediaFrameReader> {
    let mut source: Option<MediaFrameSource> = None;
    for kv in m.FrameSources()? {
        let s = kv.Value()?;
        if s.Info()?.SourceKind()? == MediaFrameSourceKind::Color {
            source = Some(s);
            break;
        }
    }
    let source = source.ok_or_else(|| Error::from(NOT_FOUND))?;
    let formats: Vec<_> = source.SupportedFormats()?.into_iter().collect();
    let sizes: Vec<(u32, u32, f64)> = formats
        .iter()
        .map(|f| {
            let fps = f
                .FrameRate()
                .and_then(|r| Ok(r.Numerator()? as f64 / r.Denominator()?.max(1) as f64))
                .unwrap_or(0.0);
            f.VideoFormat()
                .and_then(|v| Ok((v.Width()?, v.Height()?, fps)))
                .unwrap_or((u32::MAX, u32::MAX, 0.0))
        })
        .collect();
    if let Some(i) = pick_format(&sizes, CAMERA_MAX) {
        // A shared camera cannot change its format; it keeps what it has.
        if let Ok(a) = source.SetFormatAsync(&formats[i]) {
            let _ = wait_action(&a, Duration::from_secs(5));
        }
    }
    let r = m
        .CreateFrameReaderWithSubtypeAsync(&source, &HSTRING::from("BGRA8"))?
        .join()?;
    r.StartAsync()?.join()?;
    Ok(r)
}

/// `MediaCapture`, front panel first; exclusive, else `SharedReadOnly`.
fn open_camera() -> windows::core::Result<Open> {
    let list = DeviceInformation::FindAllAsyncDeviceClass(DeviceClass::VideoCapture)?.join()?;
    let n = list.Size()?;
    if n == 0 {
        return Err(Error::from(NOT_FOUND));
    }
    let front = (0..n).find(|&i| {
        list.GetAt(i)
            .and_then(|d| d.EnclosureLocation())
            .and_then(|l| l.Panel())
            .is_ok_and(|p| p == Panel::Front)
    });
    let id = list.GetAt(front.unwrap_or(0))?.Id()?;
    let mut last = Error::from(NOT_FOUND);
    for mode in [
        MediaCaptureSharingMode::ExclusiveControl,
        MediaCaptureSharingMode::SharedReadOnly,
    ] {
        let s = MediaCaptureInitializationSettings::new()?;
        s.SetVideoDeviceId(&id)?;
        s.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
        s.SetSharingMode(mode)?;
        s.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
        let m = MediaCapture::new()?;
        let r = wait_action(&m.InitializeWithSettingsAsync(&s)?, Duration::from_secs(10))
            .and_then(|()| reader(&m));
        match r {
            Ok(r) => return Ok(Open::Camera(m, r)),
            Err(e) => {
                let _ = m.Close();
                last = e;
            }
        }
    }
    Err(last)
}

fn open(device: CallDevice) -> windows::core::Result<Open> {
    match device {
        CallDevice::Microphone => open_sound(false),
        CallDevice::Speakers => open_sound(true),
        CallDevice::Camera => open_camera(),
    }
}

/// Sleeps up to `d`, waking early on stop; `true` if stopped.
fn nap(stop: &Stop, d: Duration) -> bool {
    let t = Instant::now();
    while t.elapsed() < d {
        if stop.load(Ordering::Acquire) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10).min(d));
    }
    stop.load(Ordering::Acquire)
}

/// Registers the default watch of a sound device; kept with its enumerator until the thread ends.
fn watch_default(
    device: CallDevice,
    changed: &Arc<AtomicBool>,
) -> Option<(IMMDeviceEnumerator, IMMNotificationClient)> {
    let flow = match device {
        CallDevice::Microphone => eCapture,
        CallDevice::Speakers => eRender,
        CallDevice::Camera => return None,
    };
    unsafe {
        let en: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let client: IMMNotificationClient = com::make(
            &WATCH,
            DefaultWatch {
                flow,
                changed: changed.clone(),
            },
        );
        en.RegisterEndpointNotificationCallback(&client).ok()?;
        Some((en, client))
    }
}

/// The thread of one device: open, answer, run every 10 ms until stopped; a vanished device is opened again, a new
/// default *communications* device is switched to.
pub fn run(device: CallDevice, op: OpId, queues: CallQueues, stop: Stop, events: EventSender) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let changed = Arc::new(AtomicBool::new(false));
    let watch = watch_default(device, &changed);
    let mut cur = match open(device) {
        Ok(o) => {
            events(PlatformEvent::CallDevice(
                op,
                device,
                CallDeviceResult::Opened,
            ));
            Some(o)
        }
        Err(e) => {
            events(PlatformEvent::CallDevice(
                op,
                device,
                result_of(device, e.code().0 as u32),
            ));
            None
        }
    };
    let mut pump = Pump {
        queues,
        carry: Vec::new(),
        last_frame: None,
    };
    // 0 while a device runs; n > 0 is the n-th try to open a vanished one.
    let mut tries = 0;
    while cur.is_some() || tries > 0 {
        if stop.load(Ordering::Acquire) {
            break;
        }
        // A new default: open it at once, close the old one after the new one runs (decision WIN-045).
        if changed.swap(false, Ordering::AcqRel) {
            match open(device) {
                Ok(new) => {
                    if let Some(old) = cur.replace(new) {
                        old.close();
                    }
                    tries = 0;
                    events(PlatformEvent::CallDeviceSwitched(device));
                }
                Err(_) => events(PlatformEvent::CallDevice(
                    op,
                    device,
                    CallDeviceResult::Failed,
                )),
            }
        }
        if let Some(o) = cur.as_ref()
            && pump.run(o).is_err()
        {
            if let Some(o) = cur.take() {
                o.close();
            }
            tries = 1;
            events(PlatformEvent::Log {
                area: "win",
                what: "call device vanished",
                number: device as i64,
            });
        }
        if cur.is_some() {
            nap(&stop, Duration::from_millis(10));
        } else {
            if nap(&stop, retry_after(device, tries - 1)) {
                break;
            }
            tries += 1;
            if let Ok(o) = open(device) {
                cur = Some(o);
                tries = 0;
            }
        }
    }
    if let Some(o) = cur {
        o.close();
    }
    if let Some((en, client)) = watch {
        let _ = unsafe { en.UnregisterEndpointNotificationCallback(&client) };
    }
    unsafe { CoUninitialize() };
}
