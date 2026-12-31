//! Windows MediaCapture call camera capture (`CallCamera.cs`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use holm_platform::{BoxFuture, CallDevice, CallDeviceProblem, CameraCapture, CameraFrame};
use windows_core::Interface;

use crate::logic::call_media::{
    CameraFormatCandidate, E_ACCESSDENIED, best_camera_format_index, compact_bgra_pixels,
    fit_camera_size, problem_from_camera_hr,
};
use crate::win32::async_bridge::{ComGuard, spawn_mta_future};
use crate::win32::winrt_abi::{
    BitmapBufferAccessMode, BitmapPixelFormat, BitmapSize, DeviceClass, DeviceInformation,
    IMemoryBufferByteAccess, MediaCapture, MediaCaptureInitializationSettings,
    MediaCaptureMemoryPreference, MediaCaptureSharingMode, MediaEncodingSubtypes, MediaFrameReader,
    MediaFrameReaderAcquisitionMode, MediaFrameReaderStartStatus, MediaFrameSource,
    MediaFrameSourceKind, MediaStreamType, Panel, SoftwareBitmap, StreamingCaptureMode,
    TypedEventHandler,
};

struct CameraShared {
    disposed: AtomicBool,
    lock: Mutex<Option<CameraFrame>>,
    arrived: Condvar,
}

impl CameraShared {
    fn new() -> Self {
        Self {
            disposed: AtomicBool::new(false),
            lock: Mutex::new(None),
            arrived: Condvar::new(),
        }
    }
}

pub struct WindowsCallCamera {
    capture: Mutex<Option<MediaCapture>>,
    reader: Mutex<Option<MediaFrameReader>>,
    frame_token: Mutex<i64>,
    shared: Arc<CameraShared>,
}

impl WindowsCallCamera {
    pub fn open_async(
        max_width: i32,
        max_height: i32,
    ) -> BoxFuture<'static, CallDevice<Box<dyn CameraCapture>>> {
        spawn_mta_future(move || Self::open_blocking(max_width, max_height))
    }

    fn open_blocking(max_width: i32, max_height: i32) -> CallDevice<Box<dyn CameraCapture>> {
        let cameras = match DeviceInformation::FindAllAsyncDeviceClass(DeviceClass::VideoCapture)
            .and_then(|op| op.get())
        {
            Ok(list) => list,
            Err(_) => return CallDevice::fail(CallDeviceProblem::Failed),
        };

        let Some(camera) = pick_camera(&cameras) else {
            return CallDevice::fail(CallDeviceProblem::Missing);
        };
        let Ok(camera_id) = camera.Id() else {
            return CallDevice::fail(CallDeviceProblem::Failed);
        };

        let capture = match MediaCapture::new() {
            Ok(c) => c,
            Err(e) => return CallDevice::fail(problem_from_camera_hr(e.code().0)),
        };

        let mut exclusive = true;
        let init_exclusive = (|| -> windows_core::Result<()> {
            let settings = make_settings(&camera_id, MediaCaptureSharingMode::ExclusiveControl)?;
            capture.InitializeWithSettingsAsync(&settings)?.get()
        })();

        let capture = match init_exclusive {
            Ok(()) => capture,
            Err(err) => {
                if err.code().0 == E_ACCESSDENIED {
                    let _ = capture.Close();
                    return CallDevice::fail(CallDeviceProblem::Blocked);
                }
                let _ = capture.Close();
                exclusive = false;
                let shared_capture = match MediaCapture::new() {
                    Ok(c) => c,
                    Err(e) => return CallDevice::fail(problem_from_camera_hr(e.code().0)),
                };
                let init_shared = (|| -> windows_core::Result<()> {
                    let settings = make_settings(&camera_id, MediaCaptureSharingMode::SharedReadOnly)?;
                    shared_capture.InitializeWithSettingsAsync(&settings)?.get()
                })();
                if let Err(e) = init_shared {
                    let _ = shared_capture.Close();
                    return CallDevice::fail(problem_from_camera_hr(e.code().0));
                }
                shared_capture
            }
        };

        let Some(source) = pick_color_source(&capture) else {
            let _ = capture.Close();
            return CallDevice::fail(CallDeviceProblem::Missing);
        };

        if exclusive
            && let Some(best) = best_format(&source, max_width, max_height)
            && let Ok(op) = source.SetFormatAsync(&best)
        {
            let _ = op.get();
        }

        let Ok(current_format) = source.CurrentFormat().and_then(|f| f.VideoFormat()) else {
            let _ = capture.Close();
            return CallDevice::fail(CallDeviceProblem::Failed);
        };
        let raw_w = current_format.Width().unwrap_or(0) as i32;
        let raw_h = current_format.Height().unwrap_or(0) as i32;
        let (width, height) = fit_camera_size(raw_w, raw_h, max_width, max_height);

        let Ok(bgra8) = MediaEncodingSubtypes::Bgra8() else {
            let _ = capture.Close();
            return CallDevice::fail(CallDeviceProblem::Failed);
        };
        let reader = match capture.CreateFrameReaderWithSubtypeAndSizeAsync(
            &source,
            &bgra8,
            BitmapSize {
                Width: width as u32,
                Height: height as u32,
            },
        ) {
            Ok(op) => match op.get() {
                Ok(r) => r,
                Err(e) => {
                    let _ = capture.Close();
                    return CallDevice::fail(problem_from_camera_hr(e.code().0));
                }
            },
            Err(e) => {
                let _ = capture.Close();
                return CallDevice::fail(problem_from_camera_hr(e.code().0));
            }
        };

        let _ = reader.SetAcquisitionMode(MediaFrameReaderAcquisitionMode::Realtime);
        let shared = Arc::new(CameraShared::new());
        let shared_cb = Arc::clone(&shared);
        let token = reader
            .FrameArrived(&TypedEventHandler::new(move |sender: windows_core::Ref<'_, MediaFrameReader>, _| {
                if shared_cb.disposed.load(Ordering::Acquire) {
                    return Ok(());
                }
                if let Some(reader_ref) = sender.as_ref()
                    && let Some(picture) = read_latest_frame(reader_ref)
                {
                    let mut guard = shared_cb.lock.lock().unwrap_or_else(|e| e.into_inner());
                    *guard = Some(picture);
                    shared_cb.arrived.notify_one();
                }
                Ok(())
            }))
            .unwrap_or(0);

        match reader.StartAsync().and_then(|op| op.get()) {
            Ok(MediaFrameReaderStartStatus::Success) => {
                let cam = Self {
                    capture: Mutex::new(Some(capture)),
                    reader: Mutex::new(Some(reader)),
                    frame_token: Mutex::new(token),
                    shared,
                };
                CallDevice::ok(Box::new(cam) as Box<dyn CameraCapture>)
            }
            Ok(status) => {
                let _ = reader.RemoveFrameArrived(token);
                let _ = reader.Close();
                let _ = capture.Close();
                let problem = if status == MediaFrameReaderStartStatus::DeviceNotAvailable {
                    CallDeviceProblem::InUse
                } else {
                    CallDeviceProblem::Failed
                };
                CallDevice::fail(problem)
            }
            Err(e) => {
                let _ = reader.RemoveFrameArrived(token);
                let _ = reader.Close();
                let _ = capture.Close();
                CallDevice::fail(problem_from_camera_hr(e.code().0))
            }
        }
    }
}

fn make_settings(
    camera_id: &windows_core::HSTRING,
    sharing: MediaCaptureSharingMode,
) -> windows_core::Result<MediaCaptureInitializationSettings> {
    let settings = MediaCaptureInitializationSettings::new()?;
    settings.SetVideoDeviceId(camera_id)?;
    settings.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
    settings.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
    settings.SetSharingMode(sharing)?;
    Ok(settings)
}

fn pick_camera(
    cameras: &crate::win32::winrt_abi::DeviceInformationCollection,
) -> Option<DeviceInformation> {
    let count = cameras.Size().ok()?;
    let mut fallback: Option<DeviceInformation> = None;
    for i in 0..count {
        let Ok(cam) = cameras.GetAt(i) else {
            continue;
        };
        if !cam.IsEnabled().unwrap_or(false) {
            continue;
        }
        if fallback.is_none() {
            fallback = Some(cam.clone());
        }
        if let Ok(loc) = cam.EnclosureLocation()
            && loc.Panel() == Ok(Panel::Front)
        {
            return Some(cam);
        }
    }
    fallback
}

fn pick_color_source(capture: &MediaCapture) -> Option<MediaFrameSource> {
    let map = capture.FrameSources().ok()?;
    let iter = map.First().ok()?;
    let mut preview: Option<MediaFrameSource> = None;
    let mut any_color: Option<MediaFrameSource> = None;
    while iter.HasCurrent().unwrap_or(false) {
        if let Ok(pair) = iter.Current()
            && let Ok(source) = pair.Value()
            && let Ok(info) = source.Info()
            && info.SourceKind() == Ok(MediaFrameSourceKind::Color)
        {
            match info.MediaStreamType() {
                Ok(MediaStreamType::VideoRecord) => return Some(source),
                Ok(MediaStreamType::VideoPreview) if preview.is_none() => preview = Some(source),
                _ if any_color.is_none() => any_color = Some(source),
                _ => {}
            }
        }
        if !iter.MoveNext().unwrap_or(false) {
            break;
        }
    }
    preview.or(any_color)
}

fn best_format(
    source: &MediaFrameSource,
    max_width: i32,
    max_height: i32,
) -> Option<crate::win32::winrt_abi::MediaFrameFormat> {
    let formats = source.SupportedFormats().ok()?;
    let count = formats.Size().ok()?;
    let mut raw_formats = Vec::new();
    let mut candidates = Vec::new();
    for i in 0..count {
        let Ok(fmt) = formats.GetAt(i) else {
            continue;
        };
        let Ok(video) = fmt.VideoFormat() else {
            continue;
        };
        let width = video.Width().unwrap_or(0);
        let height = video.Height().unwrap_or(0);
        if width == 0 || height == 0 {
            continue;
        }
        let (fps_num, fps_den) = fmt
            .FrameRate()
            .ok()
            .and_then(|r| Some((r.Numerator().ok()?, r.Denominator().ok()?)))
            .unwrap_or((0, 0));
        candidates.push(CameraFormatCandidate {
            width,
            height,
            fps_num,
            fps_den,
        });
        raw_formats.push(fmt);
    }
    let idx = best_camera_format_index(&candidates, max_width, max_height)?;
    raw_formats.into_iter().nth(idx)
}

fn read_latest_frame(reader: &MediaFrameReader) -> Option<CameraFrame> {
    struct CloseRef(crate::win32::winrt_abi::MediaFrameReference);
    impl Drop for CloseRef {
        fn drop(&mut self) {
            let _ = self.0.Close();
        }
    }
    struct CloseBitmap(SoftwareBitmap);
    impl Drop for CloseBitmap {
        fn drop(&mut self) {
            let _ = self.0.Close();
        }
    }
    struct CloseBuffer(crate::win32::winrt_abi::BitmapBuffer);
    impl Drop for CloseBuffer {
        fn drop(&mut self) {
            let _ = self.0.Close();
        }
    }
    struct CloseMemRef(crate::win32::winrt_abi::IMemoryBufferReference);
    impl Drop for CloseMemRef {
        fn drop(&mut self) {
            let _ = self.0.Close();
        }
    }

    let frame = CloseRef(reader.TryAcquireLatestFrame().ok()?);
    let video_frame = frame.0.VideoMediaFrame().ok()?;
    let bitmap = CloseBitmap(video_frame.SoftwareBitmap().ok()?);
    let converted: Option<CloseBitmap>;
    let bgra = if bitmap.0.BitmapPixelFormat().ok()? == BitmapPixelFormat::Bgra8 {
        &bitmap.0
    } else {
        converted = Some(CloseBitmap(
            SoftwareBitmap::Convert(&bitmap.0, BitmapPixelFormat::Bgra8).ok()?,
        ));
        &converted.as_ref()?.0
    };

    let width = bgra.PixelWidth().ok()?;
    let height = bgra.PixelHeight().ok()?;
    let buffer = CloseBuffer(bgra.LockBuffer(BitmapBufferAccessMode::Read).ok()?);
    let plane = buffer.0.GetPlaneDescription(0).ok()?;
    let mem_ref = CloseMemRef(buffer.0.CreateReference().ok()?);
    let access: IMemoryBufferByteAccess = Interface::cast(&mem_ref.0).ok()?;
    let (ptr, cap) = unsafe { access.GetBuffer().ok()? };
    if ptr.is_null() {
        return None;
    }
    let raw = unsafe { std::slice::from_raw_parts(ptr, cap as usize) };
    compact_bgra_pixels(width, height, plane.StartIndex, plane.Stride, raw)
}

impl CameraCapture for WindowsCallCamera {
    fn next(&self, timeout_ms: i32) -> Option<CameraFrame> {
        if self.shared.disposed.load(Ordering::Acquire) {
            return None;
        }
        let mut guard = self.shared.lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ready) = guard.take() {
            return Some(ready);
        }
        if timeout_ms <= 0 {
            return None;
        }
        let (mut guard, _) = self
            .shared
            .arrived
            .wait_timeout_while(guard, Duration::from_millis(timeout_ms as u64), |latest| {
                latest.is_none() && !self.shared.disposed.load(Ordering::Acquire)
            })
            .unwrap_or_else(|e| e.into_inner());
        if self.shared.disposed.load(Ordering::Acquire) {
            *guard = None;
            return None;
        }
        guard.take()
    }
}

impl Drop for WindowsCallCamera {
    fn drop(&mut self) {
        if self.shared.disposed.swap(true, Ordering::AcqRel) {
            return;
        }
        self.shared.arrived.notify_all();
        let reader = self
            .reader
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let capture = self
            .capture
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let token = *self.frame_token.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref reader_ref) = reader
            && token != 0
        {
            let _ = reader_ref.RemoveFrameArrived(token);
        }
        if reader.is_some() || capture.is_some() {
            // Stopping waits for Windows; nobody waits for it.
            let _ = std::thread::Builder::new()
                .name("holm-camera-stop".to_string())
                .spawn(move || {
                    let _com = ComGuard::enter_mta();
                    if let Some(reader) = reader {
                        if let Ok(op) = reader.StopAsync() {
                            let _ = op.get_timeout(Duration::from_secs(5));
                        }
                        let _ = reader.Close();
                    }
                    if let Some(capture) = capture {
                        let _ = capture.Close();
                    }
                });
        }
    }
}
