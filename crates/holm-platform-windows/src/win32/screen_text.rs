//! Windows local OCR via `Windows.Media.Ocr` (`ScreenText.cs`).

use std::path::Path;

use windows_core::{HSTRING, Interface};

use crate::logic::ocr::OcrText;
use crate::win32::async_bridge::ComGuard;
use crate::win32::winrt_abi::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode, FileAccessMode, IClosable, OcrEngine, StorageFile,
};

/// Whether Windows has at least one OCR language pack installed.
pub fn is_available() -> bool {
    let _com = ComGuard::enter_mta();
    OcrEngine::AvailableRecognizerLanguagesCount()
        .map(|count| count > 0)
        .unwrap_or(false)
}

/// Reads text line by line from an image file using `Windows.Media.Ocr`, or `None` if unavailable.
pub fn read_text(path: &Path) -> Option<String> {
    let _com = ComGuard::enter_mta();
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;

    let hpath = HSTRING::from(path.as_os_str());
    let file = StorageFile::GetFileFromPathAsync(&hpath).ok()?.get().ok()?;
    let stream = file.OpenAsync(FileAccessMode::Read).ok()?.get().ok()?;
    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.get().ok()?;

    let pixel_width = decoder.PixelWidth().ok()?;
    let pixel_height = decoder.PixelHeight().ok()?;
    let max_dim = OcrEngine::MaxImageDimension().ok()?;
    let (width, height) = OcrText::fit(pixel_width, pixel_height, max_dim);

    let transform = BitmapTransform::new().ok()?;
    transform.SetScaledWidth(width).ok()?;
    transform.SetScaledHeight(height).ok()?;
    transform
        .SetInterpolationMode(BitmapInterpolationMode::Fant)
        .ok()?;

    let bitmap = decoder
        .GetSoftwareBitmapTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .ok()?
        .get()
        .ok()?;

    let result = engine.RecognizeAsync(&bitmap).ok()?.get().ok()?;
    let lines_view = result.Lines().ok()?;
    let count = lines_view.Size().ok()?;
    let mut lines = Vec::with_capacity(count as usize);
    for idx in 0..count {
        if let Ok(line) = lines_view.GetAt(idx)
            && let Ok(text) = line.Text()
        {
            lines.push(text.to_string_lossy());
        }
    }

    let _ = bitmap.Close();
    if let Ok(closable) = Interface::cast::<IClosable>(&stream) {
        let _ = closable.Close();
    }

    Some(OcrText::join(lines.iter().map(String::as_str)))
}
