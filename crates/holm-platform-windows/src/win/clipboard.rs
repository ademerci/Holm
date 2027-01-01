//! Clipboard reads and writes (C.12). Each opens the clipboard with 3 tries 30 ms apart (TLB-009), then `Busy`.
//! Writes open it with window *H* as owner, because a clipboard opened without a window cannot be written.

use std::time::Duration;

use holm_platform::{ClipboardAsk, ClipboardCleared, ClipboardMark, ClipboardRead};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::core::PCWSTR;

use crate::pure::clip;

const CF_UNICODETEXT: u32 = 13;
const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;

/// Closes the clipboard when dropped.
struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

fn open(owner: Option<HWND>) -> Option<Open> {
    for i in 0..3 {
        if unsafe { OpenClipboard(owner) }.is_ok() {
            return Some(Open);
        }
        if i < 2 {
            std::thread::sleep(Duration::from_millis(30));
        }
    }
    None
}

fn name(id: u32) -> String {
    if id >= 0xC000 {
        let mut buf = [0u16; 256];
        let n = unsafe { GetClipboardFormatNameW(id, &mut buf) };
        if n > 0 {
            return String::from_utf16_lossy(&buf[..n as usize]);
        }
    }
    clip::standard_name(id)
}

fn registered(n: &str) -> u32 {
    let w: Vec<u16> = n.encode_utf16().chain(Some(0)).collect();
    unsafe { RegisterClipboardFormatW(PCWSTR(w.as_ptr())) }
}

/// Bytes of one format; `None` if absent or unreadable.
fn bytes(id: u32) -> Option<Vec<u8>> {
    let h = unsafe { GetClipboardData(id) }.ok()?;
    let g = HGLOBAL(h.0);
    let p = unsafe { GlobalLock(g) };
    if p.is_null() {
        return None;
    }
    let v = unsafe { std::slice::from_raw_parts(p as *const u8, GlobalSize(g)) }.to_vec();
    let _ = unsafe { GlobalUnlock(g) };
    Some(v)
}

/// Names and `can_include`, with the clipboard already open.
fn formats_open() -> (Vec<String>, Option<Option<Vec<u8>>>) {
    let mut names = Vec::new();
    let mut id = 0;
    loop {
        id = unsafe { EnumClipboardFormats(id) };
        if id == 0 {
            break;
        }
        names.push(name(id));
    }
    let history = names
        .iter()
        .any(|n| n == clip::HISTORY)
        .then(|| bytes(registered(clip::HISTORY)));
    (names, history)
}

pub fn formats() -> Option<(Vec<String>, bool)> {
    let _o = open(None)?;
    let (names, history) = formats_open();
    let can = clip::can_include(history.as_ref().map(|h| h.as_deref()));
    Some((names, can))
}

fn text() -> Option<String> {
    let b = bytes(CF_UNICODETEXT)?;
    let units: Vec<u16> = b
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&u| u != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

pub fn read(ask: ClipboardAsk) -> ClipboardRead {
    let Some(_o) = open(None) else {
        return ClipboardRead::Busy;
    };
    if ask == ClipboardAsk::PasteText {
        return text().map_or(ClipboardRead::Nothing, ClipboardRead::Text);
    }
    let (names, history) = formats_open();
    if clip::marked(&names, history.as_ref().map(|h| h.as_deref())) {
        return ClipboardRead::Nothing;
    }
    if ask == ClipboardAsk::TextOrPicture
        && let Some(t) = text()
    {
        return ClipboardRead::Text(t);
    }
    // shortcut: pictures (CF_DIBV5/CF_DIB through BitmapDecoder) are not decoded yet and answer `Nothing`;
    // upgrade with the WinRT decoder (docs/findings-pkg-1-2.md).
    let _ = (CF_DIB, CF_DIBV5);
    ClipboardRead::Nothing
}

fn set(id: u32, data: &[u8]) -> bool {
    let Ok(g) = (unsafe { GlobalAlloc(GMEM_MOVEABLE, data.len().max(1)) }) else {
        return false;
    };
    let p = unsafe { GlobalLock(g) };
    if p.is_null() {
        return false;
    }
    unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), p as *mut u8, data.len()) };
    let _ = unsafe { GlobalUnlock(g) };
    // On success the system owns the memory.
    unsafe { SetClipboardData(id, Some(HANDLE(g.0))) }.is_ok()
}

/// Writes text; the answer is the sequence number after the close, or `None` (`Busy`).
pub fn write_text(owner: HWND, t: &str, mark: ClipboardMark) -> Option<u64> {
    {
        let _o = open(Some(owner))?;
        unsafe { EmptyClipboard() }.ok()?;
        let b: Vec<u8> = t
            .encode_utf16()
            .chain(Some(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        if !set(CF_UNICODETEXT, &b) {
            return None;
        }
        if mark == ClipboardMark::Private && !set(registered(clip::EXCLUDE), &[]) {
            return None;
        }
    }
    Some(unsafe { GetClipboardSequenceNumber() } as u64)
}

/// Empties the clipboard only while its number is still `if_seq` (C.12).
pub fn clear(owner: HWND, if_seq: u64) -> ClipboardCleared {
    if unsafe { GetClipboardSequenceNumber() } as u64 != if_seq {
        return ClipboardCleared::Moved;
    }
    let Some(_o) = open(Some(owner)) else {
        return ClipboardCleared::Busy;
    };
    if unsafe { GetClipboardSequenceNumber() } as u64 != if_seq {
        return ClipboardCleared::Moved;
    }
    if unsafe { EmptyClipboard() }.is_ok() {
        ClipboardCleared::Cleared
    } else {
        ClipboardCleared::Busy
    }
}
