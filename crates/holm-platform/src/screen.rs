use std::future::ready;
use std::path::Path;
use std::sync::Arc;

use crate::{BoxFuture, NativeWindow};

/// A piece of the screen as 32-bit BGRA pixels, top row first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenImage {
    pub width: i32,
    pub height: i32,
    pub bgra: Vec<u8>,
}

/// Captures frames of a preconfigured screen region for streaming.
pub trait ScreenGrabber: Send + Sync {
    fn grab(&mut self) -> Option<ScreenImage>;
}

/// Screen pixel capture, local OCR, stream grabbing, and capture exclusion.
pub trait ScreenPlatform: Send + Sync {
    fn capture_async(&self, x: i32, y: i32, width: i32, height: i32)
        -> BoxFuture<'_, Option<ScreenImage>>;
    fn can_read_text(&self) -> bool;
    fn read_text_async(&self, path: &Path) -> BoxFuture<'_, Option<String>>;
    fn open_grabber(
        &self,
        x: i32,
        y: i32,
        area_width: i32,
        area_height: i32,
        width: i32,
        height: i32,
    ) -> Option<Box<dyn ScreenGrabber>>;
    fn hide_from_capture(&self, window: NativeWindow, hide: bool) -> bool;
}

/// Fallback when screen reading is unavailable.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoScreenPlatform;

impl ScreenPlatform for NoScreenPlatform {
    fn capture_async(
        &self,
        _x: i32,
        _y: i32,
        _width: i32,
        _height: i32,
    ) -> BoxFuture<'_, Option<ScreenImage>> {
        Box::pin(ready(None))
    }
    fn can_read_text(&self) -> bool {
        false
    }
    fn read_text_async(&self, _path: &Path) -> BoxFuture<'_, Option<String>> {
        Box::pin(ready(None))
    }
    fn open_grabber(
        &self,
        _x: i32,
        _y: i32,
        _area_width: i32,
        _area_height: i32,
        _width: i32,
        _height: i32,
    ) -> Option<Box<dyn ScreenGrabber>> {
        None
    }
    fn hide_from_capture(&self, _window: NativeWindow, _hide: bool) -> bool {
        false
    }
}

/// What the foreground window is, as far as the notch cares.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ForegroundWindow {
    pub fullscreen: bool,
    pub process_name: String,
    pub maximized: bool,
}

/// Active window inspection (fullscreen, maximized, process name).
pub trait ForegroundPlatform: Send + Sync {
    fn read(&self, x: i32, y: i32, width: i32, height: i32) -> ForegroundWindow;
    fn watch_changes(&self, _changed: Arc<dyn Fn() + Send + Sync>) {}
}

/// Fallback when foreground window inspection is unavailable.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoForegroundPlatform;

impl ForegroundPlatform for NoForegroundPlatform {
    fn read(&self, _x: i32, _y: i32, _width: i32, _height: i32) -> ForegroundWindow {
        ForegroundWindow::default()
    }
}
