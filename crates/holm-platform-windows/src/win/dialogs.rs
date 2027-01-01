//! File dialogs (C.30): `IFileOpenDialog` on a thread of its own in the single-threaded apartment.

use std::path::PathBuf;

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog, IFileOpenDialog,
    SIGDN_FILESYSPATH,
};
use windows::core::PCWSTR;

use crate::pure::dialogs::{Pick, rules};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Shows the dialog and answers the chosen paths; cancel or failure answers none. Call on its own thread.
/// shortcut: no owner window, as the Holm window (`WindowId::Hub`) is not built here yet (findings 6).
pub fn pick(p: Pick) -> Vec<PathBuf> {
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return Vec::new();
        }
        let out = show(p).unwrap_or_default();
        CoUninitialize();
        out
    }
}

unsafe fn show(p: Pick) -> windows::core::Result<Vec<PathBuf>> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let (many, filters) = rules(p);
        let mut o = d.GetOptions()? | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM;
        if many {
            o |= FOS_ALLOWMULTISELECT;
        }
        d.SetOptions(o)?;
        let texts: Vec<(Vec<u16>, Vec<u16>)> =
            filters.iter().map(|(n, s)| (wide(n), wide(s))).collect();
        let specs: Vec<COMDLG_FILTERSPEC> = texts
            .iter()
            .map(|(n, s)| COMDLG_FILTERSPEC {
                pszName: PCWSTR(n.as_ptr()),
                pszSpec: PCWSTR(s.as_ptr()),
            })
            .collect();
        if !specs.is_empty() {
            d.SetFileTypes(&specs)?;
        }
        d.Show(None)?;
        let items = d.GetResults()?;
        let mut out = Vec::new();
        for i in 0..items.GetCount()? {
            let name = items.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            if let Ok(s) = name.to_string() {
                out.push(PathBuf::from(s));
            }
            CoTaskMemFree(Some(name.0 as *const _));
        }
        Ok(out)
    }
}
