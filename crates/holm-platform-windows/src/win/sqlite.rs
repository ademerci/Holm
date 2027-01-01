//! The small database reader (C.24): `winsqlite3.dll` loaded at run time from System32 only (WIN-052), files opened
//! read only, the key bound as a parameter.

use std::ffi::{CString, c_char, c_int, c_void};
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::sync::OnceLock;

use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{PCSTR, w};

use crate::pure::sqlite::{Cell, ForeignError, MAX_VALUE, read_only_uri};

type Db = *mut c_void;
type Stmt = *mut c_void;

const OPEN_READONLY: c_int = 0x01;
const OPEN_READWRITE: c_int = 0x02;
const OPEN_URI: c_int = 0x40;
const ROW: c_int = 100;
const DONE: c_int = 101;
const INTEGER: c_int = 1;
const BLOB: c_int = 4;
const NULL: c_int = 5;
/// `SQLITE_TRANSIENT`: SQLite copies the bound text.
const TRANSIENT: isize = -1;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

#[allow(clippy::type_complexity)]
pub struct Api {
    open: unsafe extern "C" fn(*const c_char, *mut Db, c_int, *const c_char) -> c_int,
    close: unsafe extern "C" fn(Db) -> c_int,
    busy: unsafe extern "C" fn(Db, c_int) -> c_int,
    prepare: unsafe extern "C" fn(Db, *const c_char, c_int, *mut Stmt, *mut *const c_char) -> c_int,
    params: unsafe extern "C" fn(Stmt) -> c_int,
    bind_text: unsafe extern "C" fn(Stmt, c_int, *const c_char, c_int, isize) -> c_int,
    step: unsafe extern "C" fn(Stmt) -> c_int,
    columns: unsafe extern "C" fn(Stmt) -> c_int,
    kind: unsafe extern "C" fn(Stmt, c_int) -> c_int,
    int: unsafe extern "C" fn(Stmt, c_int) -> i64,
    bytes: unsafe extern "C" fn(Stmt, c_int) -> c_int,
    text: unsafe extern "C" fn(Stmt, c_int) -> *const u8,
    blob: unsafe extern "C" fn(Stmt, c_int) -> *const c_void,
    finalize: unsafe extern "C" fn(Stmt) -> c_int,
    #[cfg(test)]
    pub(crate) exec:
        unsafe extern "C" fn(Db, *const c_char, *const c_void, *const c_void, *mut c_void) -> c_int,
}

/// The library, loaded once; `None` without `winsqlite3.dll`.
#[allow(clippy::missing_transmute_annotations)] // each target type is the field's
pub fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        // Only System32: a `winsqlite3.dll` beside the program is never loaded (WIN-052).
        let m = LoadLibraryExW(w!("winsqlite3.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        macro_rules! f {
            ($n:literal) => {
                std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(GetProcAddress(
                    m,
                    PCSTR(concat!($n, "\0").as_ptr()),
                )?)
            };
        }
        Some(Api {
            open: f!("sqlite3_open_v2"),
            close: f!("sqlite3_close_v2"),
            busy: f!("sqlite3_busy_timeout"),
            prepare: f!("sqlite3_prepare_v2"),
            params: f!("sqlite3_bind_parameter_count"),
            bind_text: f!("sqlite3_bind_text"),
            step: f!("sqlite3_step"),
            columns: f!("sqlite3_column_count"),
            kind: f!("sqlite3_column_type"),
            int: f!("sqlite3_column_int64"),
            bytes: f!("sqlite3_column_bytes"),
            text: f!("sqlite3_column_text"),
            blob: f!("sqlite3_column_blob"),
            finalize: f!("sqlite3_finalize"),
            #[cfg(test)]
            exec: f!("sqlite3_exec"),
        })
    })
    .as_ref()
}

/// Closes the database when dropped.
struct Conn<'a>(&'a Api, Db);
impl Drop for Conn<'_> {
    fn drop(&mut self) {
        unsafe { (self.0.close)(self.1) };
    }
}

struct Prepared<'a>(&'a Api, Stmt);
impl Drop for Prepared<'_> {
    fn drop(&mut self) {
        unsafe { (self.0.finalize)(self.1) };
    }
}

/// `foreign_rows` of C.24: another program's live file, read only.
pub fn foreign_rows(
    file: &Path,
    query: &str,
    key: Option<&str>,
) -> Result<Vec<Vec<Cell>>, ForeignError> {
    rows(
        file,
        &read_only_uri(file),
        OPEN_READONLY | OPEN_URI,
        query,
        key,
    )
}

/// The badge query of C.18 on Holm's own private copy: opened for reading and writing so SQLite can take in the log,
/// never created.
pub fn copy_rows(file: &Path, query: &str) -> Result<Vec<Vec<Cell>>, ForeignError> {
    let name = file.to_str().ok_or(ForeignError::Open)?;
    rows(file, name, OPEN_READWRITE, query, None)
}

fn rows(
    file: &Path,
    name: &str,
    flags: c_int,
    query: &str,
    key: Option<&str>,
) -> Result<Vec<Vec<Cell>>, ForeignError> {
    let api = api().ok_or(ForeignError::Unavailable)?;
    // Links refused before opening; a missing file is never created.
    let meta = std::fs::symlink_metadata(file).map_err(|_| ForeignError::Unavailable)?;
    if meta.file_type().is_symlink()
        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || !meta.is_file()
    {
        return Err(ForeignError::Unavailable);
    }
    let uri = CString::new(name).map_err(|_| ForeignError::Open)?;
    let q = CString::new(query).map_err(|_| ForeignError::Query)?;
    let key = key
        .map(CString::new)
        .transpose()
        .map_err(|_| ForeignError::Query)?;
    unsafe {
        let mut db: Db = std::ptr::null_mut();
        let rc = (api.open)(uri.as_ptr(), &mut db, flags, std::ptr::null());
        let conn = Conn(api, db);
        if rc != 0 || db.is_null() {
            return Err(ForeignError::Open);
        }
        (api.busy)(conn.1, 500);
        let mut st: Stmt = std::ptr::null_mut();
        if (api.prepare)(conn.1, q.as_ptr(), -1, &mut st, std::ptr::null_mut()) != 0 || st.is_null()
        {
            return Err(ForeignError::Query);
        }
        let st = Prepared(api, st);
        if let Some(k) = &key
            && ((api.params)(st.1) < 1 || (api.bind_text)(st.1, 1, k.as_ptr(), -1, TRANSIENT) != 0)
        {
            return Err(ForeignError::Query);
        }
        let mut rows = Vec::new();
        loop {
            match (api.step)(st.1) {
                ROW => {}
                DONE => return Ok(rows),
                _ => return Err(ForeignError::Query),
            }
            let n = (api.columns)(st.1);
            let mut row = Vec::with_capacity(n.max(0) as usize);
            for i in 0..n {
                let kind = (api.kind)(st.1, i);
                if kind == NULL {
                    row.push(Cell::Null);
                    continue;
                }
                if kind == INTEGER {
                    row.push(Cell::Integer((api.int)(st.1, i)));
                    continue;
                }
                // Text and bytes (a real number is read as its text): pointer first, then the length.
                let (p, as_text) = if kind == BLOB {
                    ((api.blob)(st.1, i) as *const u8, false)
                } else {
                    ((api.text)(st.1, i), true)
                };
                let len = (api.bytes)(st.1, i).max(0) as usize;
                if len > MAX_VALUE {
                    return Err(ForeignError::TooLarge);
                }
                let b = if p.is_null() || len == 0 {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(p, len).to_vec()
                };
                row.push(if as_text {
                    Cell::Text(String::from_utf8_lossy(&b).into_owned())
                } else {
                    Cell::Bytes(b)
                });
            }
            rows.push(row);
        }
    }
}

/// Test helper: makes a database file from SQL text (made-up data).
#[cfg(test)]
pub fn make(file: &Path, sql: &str) {
    let api = api().expect("winsqlite3");
    let name = CString::new(file.to_str().unwrap()).unwrap();
    let sql = CString::new(sql).unwrap();
    unsafe {
        let mut db: Db = std::ptr::null_mut();
        assert_eq!(
            (api.open)(name.as_ptr(), &mut db, 0x02 | 0x04, std::ptr::null()),
            0
        );
        let c = Conn(api, db);
        let rc = (api.exec)(
            c.1,
            sql.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
        );
        assert_eq!(rc, 0);
    }
}
