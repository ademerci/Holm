//! Reads one value from another app's SQLite file, read-only, with the SQLite the system already
//! has: `winsqlite3.dll` on Windows, `libsqlite3.so.0` on Linux (`Holm.Core/SqliteValue.cs`).

use std::ffi::{CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr;

use libloading::Library;

use crate::security::SecurityGuards;

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_OPEN_READONLY: c_int = 0x1;
const SQLITE_OPEN_URI: c_int = 0x40;
const SQLITE_OPEN_NOMUTEX: c_int = 0x8000;
const MAX_VALUE: usize = 64 * 1024;

type OpenFn = unsafe extern "C" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
type HandleFn = unsafe extern "C" fn(*mut c_void) -> c_int;
type BusyFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type PrepareFn = unsafe extern "C" fn(
    *mut c_void,
    *const c_char,
    c_int,
    *mut *mut c_void,
    *mut *const c_char,
) -> c_int;
type BindFn =
    unsafe extern "C" fn(*mut c_void, c_int, *const c_char, c_int, *const c_void) -> c_int;
type BlobFn = unsafe extern "C" fn(*mut c_void, c_int) -> *const c_void;
type BytesFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;

/// The text of `column` in the first row where `key_column` equals `key`; `None` when the file,
/// the table, the row or the native library is missing. Nothing is ever written.
pub fn read_sqlite_value(
    path: &Path,
    table: &str,
    key_column: &str,
    column: &str,
    key: &str,
) -> Option<String> {
    if !path.is_file() || SecurityGuards::is_link(path) {
        return None;
    }
    if ![table, key_column, column].into_iter().all(is_name) {
        return None;
    }
    // A file: URI so the path is taken as it is; mode=ro never creates or changes it.
    let uri = url::Url::from_file_path(std::path::absolute(path).ok()?).ok()?;
    let uri = CString::new(format!("{uri}?mode=ro")).ok()?;
    let sql = CString::new(format!(
        "SELECT \"{column}\" FROM \"{table}\" WHERE \"{key_column}\" = ?1 LIMIT 1"
    ))
    .ok()?;
    let key_len = c_int::try_from(key.len()).ok()?;

    // SAFETY: the signatures above are SQLite's documented C API; `lib` outlives every call, and
    // the guards close the statement and then the database on every path.
    unsafe {
        let lib = load()?;
        let open = *lib.get::<OpenFn>(b"sqlite3_open_v2\0").ok()?;
        let close = *lib.get::<HandleFn>(b"sqlite3_close_v2\0").ok()?;
        let busy = *lib.get::<BusyFn>(b"sqlite3_busy_timeout\0").ok()?;
        let prepare = *lib.get::<PrepareFn>(b"sqlite3_prepare_v2\0").ok()?;
        let bind = *lib.get::<BindFn>(b"sqlite3_bind_text\0").ok()?;
        let step = *lib.get::<HandleFn>(b"sqlite3_step\0").ok()?;
        let finalize = *lib.get::<HandleFn>(b"sqlite3_finalize\0").ok()?;
        let blob = *lib.get::<BlobFn>(b"sqlite3_column_blob\0").ok()?;
        let bytes = *lib.get::<BytesFn>(b"sqlite3_column_bytes\0").ok()?;

        let mut db = Closing(ptr::null_mut(), close);
        let flags = SQLITE_OPEN_READONLY | SQLITE_OPEN_URI | SQLITE_OPEN_NOMUTEX;
        if open(uri.as_ptr(), &mut db.0, flags, ptr::null()) != SQLITE_OK {
            return None;
        }
        busy(db.0, 500); // the app may be writing right now
        let mut statement = Closing(ptr::null_mut(), finalize);
        if prepare(db.0, sql.as_ptr(), -1, &mut statement.0, ptr::null_mut()) != SQLITE_OK {
            return None;
        }
        // A null destructor (SQLITE_STATIC): `key` outlives the statement.
        if bind(statement.0, 1, key.as_ptr().cast(), key_len, ptr::null()) != SQLITE_OK
            || step(statement.0) != SQLITE_ROW
        {
            return None;
        }
        let data = blob(statement.0, 0);
        let length = usize::try_from(bytes(statement.0, 0)).ok()?;
        if data.is_null() || length == 0 || length > MAX_VALUE {
            return None;
        }
        let value = std::slice::from_raw_parts(data.cast::<u8>(), length);
        Some(String::from_utf8_lossy(value).into_owned())
    }
}

/// Closes a SQLite handle when dropped; the statement is declared after the database, so it
/// drops first.
struct Closing(*mut c_void, HandleFn);

impl Drop for Closing {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the handle came from SQLite and is closed exactly once, here.
            unsafe {
                (self.1)(self.0);
            }
        }
    }
}

#[cfg(windows)]
unsafe fn load() -> Option<Library> {
    use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library as WinLibrary};
    unsafe { WinLibrary::load_with_flags("winsqlite3.dll", LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .ok()
        .map(Into::into)
}

#[cfg(not(windows))]
unsafe fn load() -> Option<Library> {
    unsafe { Library::new("libsqlite3.so.0") }.ok()
}

fn is_name(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Creates a database for a test; `false` when this system has no SQLite.
    pub(crate) fn create(path: &Path, sql: &str) -> bool {
        type ExecFn = unsafe extern "C" fn(
            *mut c_void,
            *const c_char,
            *const c_void,
            *mut c_void,
            *mut *mut c_char,
        ) -> c_int;
        let file = CString::new(path.to_str().unwrap()).unwrap();
        let sql = CString::new(sql).unwrap();
        unsafe {
            let Some(lib) = load() else { return false };
            let open = *lib.get::<OpenFn>(b"sqlite3_open_v2\0").unwrap();
            let close = *lib.get::<HandleFn>(b"sqlite3_close_v2\0").unwrap();
            let exec = *lib.get::<ExecFn>(b"sqlite3_exec\0").unwrap();
            let mut db = Closing(ptr::null_mut(), close);
            assert_eq!(open(file.as_ptr(), &mut db.0, 0x2 | 0x4, ptr::null()), SQLITE_OK);
            let code = exec(db.0, sql.as_ptr(), ptr::null(), ptr::null_mut(), ptr::null_mut());
            assert_eq!(code, SQLITE_OK);
        }
        true
    }

    #[test]
    fn reads_one_key_read_only() {
        let dir = std::env::temp_dir().join(format!("holm sqlite #{:x}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("state.vscdb");
        let made = create(
            &db,
            "CREATE TABLE ItemTable (key TEXT, value BLOB); INSERT INTO ItemTable VALUES ('a', 'one'), ('b''; DROP TABLE ItemTable; --', 'two');",
        );
        if made {
            let read = |table: &str, key: &str| read_sqlite_value(&db, table, "key", "value", key);
            assert_eq!(read("ItemTable", "a").as_deref(), Some("one"));
            assert_eq!(
                read("ItemTable", "b'; DROP TABLE ItemTable; --").as_deref(),
                Some("two")
            );
            assert_eq!(read("ItemTable", "missing"), None);
            assert_eq!(read("Item\"Table", "a"), None);
            assert_eq!(read("NoSuchTable", "a"), None);
            let none = dir.join("none.db");
            assert_eq!(read_sqlite_value(&none, "ItemTable", "key", "value", "a"), None);
            assert!(!none.exists());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
