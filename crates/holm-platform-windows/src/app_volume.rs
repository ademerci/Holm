//! Windows CoreAudio per-app `AppVolumePlatform` adapter (`WindowsAppVolumePlatform.cs`).

use std::collections::HashMap;
use std::mem::{size_of, zeroed};
use std::ptr;
use std::sync::{Arc, Mutex};

use holm_platform::{
    AppIcon, AppVolumeEntry, AppVolumePlatform, EventHub, ScreenImage, Subscription,
};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, HBITMAP,
    ReleaseDC,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW,
};

use crate::logic::audio::fix_bgra_icon_alpha;
use crate::win32::app_volumes::AppVolumes;
use crate::win32::native::to_wide;

const ICON_SIZE: i32 = 48;

#[derive(Default)]
struct AppVolumeState {
    volumes: Option<Arc<AppVolumes>>,
    exe_of: HashMap<String, String>,
}

pub struct WindowsAppVolumePlatform {
    changed: EventHub<()>,
    state: Mutex<AppVolumeState>,
}

impl Default for WindowsAppVolumePlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsAppVolumePlatform {
    pub fn new() -> Self {
        Self {
            changed: EventHub::new(),
            state: Mutex::new(AppVolumeState::default()),
        }
    }
}

impl Drop for WindowsAppVolumePlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

impl AppVolumePlatform for WindowsAppVolumePlatform {
    fn supported(&self) -> bool {
        true
    }

    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.changed.subscribe(Arc::new(move |&()| cb()))
    }

    fn start(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.volumes.is_some() {
            return;
        }
        let hub = self.changed.clone();
        if let Ok(volumes) = AppVolumes::new(None, Arc::new(move || hub.emit(&()))) {
            guard.volumes = Some(Arc::new(volumes));
        }
    }

    fn stop(&self) {
        let volumes = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.volumes.take()
        };
        drop(volumes);
    }

    fn read(&self) -> Vec<AppVolumeEntry> {
        let volumes = {
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.volumes.as_ref().map(Arc::clone)
        };
        let Some(volumes) = volumes else {
            return Vec::new();
        };
        let apps = volumes.read();
        {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.exe_of.clear();
            for app in &apps {
                guard
                    .exe_of
                    .insert(app.key.to_ascii_lowercase(), app.exe_path.clone());
            }
        }
        apps.into_iter()
            .map(|a| AppVolumeEntry {
                key: a.key,
                name: a.name,
                volume: a.volume,
                muted: a.muted,
                playing: a.playing,
            })
            .collect()
    }

    fn set_volume(&self, key: &str, level: f32) {
        let volumes = {
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.volumes.as_ref().map(Arc::clone)
        };
        if let Some(volumes) = volumes {
            volumes.set_volume(key, level);
        }
    }

    fn set_mute(&self, key: &str, mute: bool) {
        let volumes = {
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.volumes.as_ref().map(Arc::clone)
        };
        if let Some(volumes) = volumes {
            volumes.set_mute(key, mute);
        }
    }

    fn icon_of(&self, key: &str) -> Option<AppIcon> {
        let exe = {
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.exe_of.get(&key.to_ascii_lowercase()).cloned()
        }?;
        if exe.is_empty() {
            return None;
        }
        icon_pixels(&exe, ICON_SIZE).map(AppIcon::Pixels)
    }
}

struct IconGuard(HICON);
impl Drop for IconGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DestroyIcon(self.0);
            }
        }
    }
}

struct BitmapGuard(HBITMAP);
impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DeleteObject(self.0.cast());
            }
        }
    }
}

fn icon_pixels(exe: &str, size: i32) -> Option<ScreenImage> {
    let wide = to_wide(exe);
    let mut icon: HICON = ptr::null_mut();
    let mut id: u32 = 0;
    let extracted =
        unsafe { PrivateExtractIconsW(wide.as_ptr(), 0, size, size, &mut icon, &mut id, 1, 0) };
    if extracted != 1 || icon.is_null() {
        return None;
    }
    let _icon_guard = IconGuard(icon);

    let mut info: ICONINFO = unsafe { zeroed() };
    if unsafe { GetIconInfo(icon, &mut info) } == 0 {
        return None;
    }
    let _color_guard = BitmapGuard(info.hbmColor);
    let _mask_guard = BitmapGuard(info.hbmMask);

    if info.hbmColor.is_null() {
        return None;
    }

    let mut bmi: BITMAPINFO = unsafe { zeroed() };
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = size;
    bmi.bmiHeader.biHeight = -size;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;

    let mut bgra = vec![0u8; (size as usize) * (size as usize) * 4];
    let dc = unsafe { GetDC(ptr::null_mut()) };
    if dc.is_null() {
        return None;
    }
    let scan_lines = unsafe {
        GetDIBits(
            dc,
            info.hbmColor,
            0,
            size as u32,
            bgra.as_mut_ptr().cast(),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    unsafe {
        ReleaseDC(ptr::null_mut(), dc);
    }
    if scan_lines == 0 {
        return None;
    }

    fix_bgra_icon_alpha(&mut bgra);
    Some(ScreenImage {
        width: size,
        height: size,
        bgra,
    })
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn app_volume_supported_and_missing_icon() {
        let app_vol = WindowsAppVolumePlatform::new();
        assert!(app_vol.supported());
        assert!(app_vol.icon_of("nonexistent").is_none());
    }
}
