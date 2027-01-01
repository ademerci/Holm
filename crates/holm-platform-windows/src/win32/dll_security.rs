//! System32-pinned DLL loading hygiene (`AssemblyInfo.cs`, `WinSqlite.cs`).

use std::sync::Once;

use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library};
use windows_sys::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, SetDefaultDllDirectories,
};

static INIT_DLL_DIRS: Once = Once::new();

/// Restricts default DLL resolution to System32 / safe default directories once per process.
pub fn ensure_default_dll_directories() {
    INIT_DLL_DIRS.call_once(|| unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
    });
}

/// Loads a Windows inbox DLL strictly from `%SystemRoot%\System32` (`LOAD_LIBRARY_SEARCH_SYSTEM32`)
/// to prevent working-directory DLL hijacking.
///
/// # Safety
/// The caller must ensure executing the DLL's initialization/teardown routines is safe.
pub unsafe fn load_system32_dll(name: &str) -> Result<Library, libloading::Error> {
    ensure_default_dll_directories();
    unsafe { Library::load_with_flags(name, LOAD_LIBRARY_SEARCH_SYSTEM32) }
}
