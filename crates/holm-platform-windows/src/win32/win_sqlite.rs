//! Dynamic System32 loader for `winsqlite3.dll` and Windows notification database snapshot reader
//! (`NotificationBadges.cs`, `WinSqlite`).

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs::{self, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};

use holm_core::security::SecurityGuards;
use holm_platform::NotificationSnapshot;
use libloading::os::windows::Library;

use crate::logic::notifications::{
    BadgeRow, NotificationBadges, ToastRow, build_snapshot_from_rows,
};
use crate::win32::dll_security::load_system32_dll;

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;
const SQLITE_OPEN_READWRITE: c_int = 0x2;
const SQLITE_OPEN_CREATE: c_int = 0x4;
const SQLITE_OPEN_FULLMUTEX: c_int = 0x10000;

const FILE_SHARE_ALL: u32 = 1 | 2 | 4;

type Sqlite3OpenV2 =
    unsafe extern "C" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
type Sqlite3CloseV2 = unsafe extern "C" fn(*mut c_void) -> c_int;
type Sqlite3Exec = unsafe extern "C" fn(
    *mut c_void,
    *const c_char,
    *const c_void,
    *mut c_void,
    *mut *mut c_char,
) -> c_int;
type Sqlite3Free = unsafe extern "C" fn(*mut c_void);
type Sqlite3PrepareV2 = unsafe extern "C" fn(
    *mut c_void,
    *const c_char,
    c_int,
    *mut *mut c_void,
    *mut *const c_char,
) -> c_int;
type Sqlite3Step = unsafe extern "C" fn(*mut c_void) -> c_int;
type Sqlite3Finalize = unsafe extern "C" fn(*mut c_void) -> c_int;
type Sqlite3ColumnBlob = unsafe extern "C" fn(*mut c_void, c_int) -> *const c_void;
type Sqlite3ColumnBytes = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type Sqlite3Errmsg = unsafe extern "C" fn(*mut c_void) -> *const c_char;

struct SqliteApi {
    open_v2: Sqlite3OpenV2,
    close_v2: Sqlite3CloseV2,
    exec: Sqlite3Exec,
    free: Sqlite3Free,
    prepare_v2: Sqlite3PrepareV2,
    step: Sqlite3Step,
    finalize: Sqlite3Finalize,
    column_blob: Sqlite3ColumnBlob,
    column_bytes: Sqlite3ColumnBytes,
    errmsg: Sqlite3Errmsg,
}

impl SqliteApi {
    unsafe fn load(lib: &Library) -> Result<Self, String> {
        unsafe {
            Ok(Self {
                open_v2: *lib
                    .get::<Sqlite3OpenV2>(b"sqlite3_open_v2\0")
                    .map_err(|e| e.to_string())?,
                close_v2: *lib
                    .get::<Sqlite3CloseV2>(b"sqlite3_close_v2\0")
                    .map_err(|e| e.to_string())?,
                exec: *lib
                    .get::<Sqlite3Exec>(b"sqlite3_exec\0")
                    .map_err(|e| e.to_string())?,
                free: *lib
                    .get::<Sqlite3Free>(b"sqlite3_free\0")
                    .map_err(|e| e.to_string())?,
                prepare_v2: *lib
                    .get::<Sqlite3PrepareV2>(b"sqlite3_prepare_v2\0")
                    .map_err(|e| e.to_string())?,
                step: *lib
                    .get::<Sqlite3Step>(b"sqlite3_step\0")
                    .map_err(|e| e.to_string())?,
                finalize: *lib
                    .get::<Sqlite3Finalize>(b"sqlite3_finalize\0")
                    .map_err(|e| e.to_string())?,
                column_blob: *lib
                    .get::<Sqlite3ColumnBlob>(b"sqlite3_column_blob\0")
                    .map_err(|e| e.to_string())?,
                column_bytes: *lib
                    .get::<Sqlite3ColumnBytes>(b"sqlite3_column_bytes\0")
                    .map_err(|e| e.to_string())?,
                errmsg: *lib
                    .get::<Sqlite3Errmsg>(b"sqlite3_errmsg\0")
                    .map_err(|e| e.to_string())?,
            })
        }
    }
}

pub struct WinSqlite {
    db: *mut c_void,
    api: SqliteApi,
    _lib: Library,
}

impl WinSqlite {
    pub fn open(path: &Path) -> Result<Self, String> {
        let lib = unsafe { load_system32_dll("winsqlite3.dll") }
            .map_err(|e| format!("winsqlite3.dll unavailable: {e}"))?;
        let api = unsafe { SqliteApi::load(&lib) }?;

        let path_str = path.to_string_lossy();
        let c_path = CString::new(path_str.as_bytes()).map_err(|e| e.to_string())?;
        let mut db: *mut c_void = ptr::null_mut();
        let flags = SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_FULLMUTEX;
        let rc = unsafe { (api.open_v2)(c_path.as_ptr(), &mut db, flags, ptr::null()) };
        if rc != SQLITE_OK || db.is_null() {
            let msg = if !db.is_null() {
                let err = unsafe { Self::errmsg_with(&api, db) };
                unsafe {
                    (api.close_v2)(db);
                }
                err
            } else {
                format!("error {rc}")
            };
            return Err(format!("SQLite: {msg}"));
        }

        Ok(Self { db, api, _lib: lib })
    }

    pub fn execute(&self, sql: &str) -> Result<(), String> {
        let c_sql = CString::new(sql.as_bytes()).map_err(|e| e.to_string())?;
        let mut err_ptr: *mut c_char = ptr::null_mut();
        let rc = unsafe {
            (self.api.exec)(
                self.db,
                c_sql.as_ptr(),
                ptr::null(),
                ptr::null_mut(),
                &mut err_ptr,
            )
        };
        if rc == SQLITE_OK {
            return Ok(());
        }
        let msg = if !err_ptr.is_null() {
            let s = unsafe { CStr::from_ptr(err_ptr) }
                .to_string_lossy()
                .into_owned();
            unsafe {
                (self.api.free)(err_ptr.cast());
            }
            s
        } else {
            unsafe { Self::errmsg_with(&self.api, self.db) }
        };
        Err(format!("SQLite: {msg}"))
    }

    pub fn query<F>(&self, sql: &str, mut each: F) -> Result<(), String>
    where
        F: FnMut(Row<'_>),
    {
        let c_sql = CString::new(sql.as_bytes()).map_err(|e| e.to_string())?;
        let mut stmt: *mut c_void = ptr::null_mut();
        let rc = unsafe {
            (self.api.prepare_v2)(self.db, c_sql.as_ptr(), -1, &mut stmt, ptr::null_mut())
        };
        if rc != SQLITE_OK || stmt.is_null() {
            return Err(format!("SQLite: {}", unsafe {
                Self::errmsg_with(&self.api, self.db)
            }));
        }

        struct StmtGuard<'a> {
            stmt: *mut c_void,
            finalize: Sqlite3Finalize,
            _marker: std::marker::PhantomData<&'a ()>,
        }
        impl Drop for StmtGuard<'_> {
            fn drop(&mut self) {
                if !self.stmt.is_null() {
                    unsafe {
                        (self.finalize)(self.stmt);
                    }
                }
            }
        }
        let _guard = StmtGuard {
            stmt,
            finalize: self.api.finalize,
            _marker: std::marker::PhantomData,
        };

        loop {
            let step_rc = unsafe { (self.api.step)(stmt) };
            if step_rc == SQLITE_DONE {
                return Ok(());
            }
            if step_rc != SQLITE_ROW {
                return Err(format!("SQLite: {}", unsafe {
                    Self::errmsg_with(&self.api, self.db)
                }));
            }
            each(Row {
                stmt,
                api: &self.api,
            });
        }
    }

    unsafe fn errmsg_with(api: &SqliteApi, db: *mut c_void) -> String {
        let p = unsafe { (api.errmsg)(db) };
        if p.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
        }
    }
}

impl Drop for WinSqlite {
    fn drop(&mut self) {
        if !self.db.is_null() {
            unsafe {
                (self.api.close_v2)(self.db);
            }
            self.db = ptr::null_mut();
        }
    }
}

pub struct Row<'a> {
    stmt: *mut c_void,
    api: &'a SqliteApi,
}

impl Row<'_> {
    pub fn bytes(&self, column: i32) -> Option<Vec<u8>> {
        let data = unsafe { (self.api.column_blob)(self.stmt, column) };
        let len = unsafe { (self.api.column_bytes)(self.stmt, column) };
        if data.is_null() || len < 0 {
            return None;
        }
        let len = len as usize;
        if len == 0 {
            return Some(Vec::new());
        }
        let slice = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), len) };
        Some(slice.to_vec())
    }

    pub fn text(&self, column: i32) -> Option<String> {
        self.bytes(column)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy_shared(from: &Path, to: &Path) -> io::Result<()> {
    let mut source = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_ALL)
        .open(from)?;
    let mut target = OpenOptions::new().write(true).create_new(true).open(to)?;
    io::copy(&mut source, &mut target)?;
    Ok(())
}

/// Copies `wpndatabase.db` (and optional `-wal`) with full file sharing into a private temp
/// folder, queries badges & toast fingerprints via `winsqlite3.dll`, and deletes the temp copy.
pub fn read_snapshot(folder: Option<&Path>) -> Result<(NotificationSnapshot, String), String> {
    static SEQ: AtomicU64 = AtomicU64::new(1);

    let dir = folder
        .map(PathBuf::from)
        .unwrap_or_else(NotificationBadges::default_folder);
    let src_db = dir.join(NotificationBadges::DATABASE);
    if !src_db.exists() {
        return Err("wpndatabase.db missing".to_string());
    }

    let root = SecurityGuards::get_private_temp_directory("Badges").map_err(|e| e.to_string())?;
    let copy_dir = root.join(format!(
        "{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    SecurityGuards::ensure_private_directory(&copy_dir).map_err(|e| e.to_string())?;
    let _dir_guard = TempDirGuard(copy_dir.clone());

    let dst_db = copy_dir.join(NotificationBadges::DATABASE);
    copy_shared(&src_db, &dst_db).map_err(|e| e.to_string())?;

    let wal_name = format!("{}-wal", NotificationBadges::DATABASE);
    let src_wal = dir.join(&wal_name);
    if src_wal.exists() {
        copy_shared(&src_wal, &copy_dir.join(&wal_name)).map_err(|e| e.to_string())?;
    }

    let db = WinSqlite::open(&dst_db)?;

    let mut badge_rows = Vec::new();
    db.query(NotificationBadges::BADGE_QUERY, |row| {
        if let Some(primary_id) = row.text(0) {
            badge_rows.push(BadgeRow {
                primary_id,
                payload: row.text(1).unwrap_or_default(),
                id: row.text(2).unwrap_or_default(),
                arrival_time: row.text(3).unwrap_or_default(),
            });
        }
    })?;

    let mut toast_rows = Vec::new();
    db.query(NotificationBadges::TOAST_QUERY, |row| {
        toast_rows.push(ToastRow {
            rowid: row.text(0).unwrap_or_default(),
            id: row.text(1).unwrap_or_default(),
            arrival_time: row.text(2).unwrap_or_default(),
            payload: row.bytes(3).unwrap_or_default(),
        });
    })?;

    drop(db);
    Ok(build_snapshot_from_rows(&badge_rows, &toast_rows, None))
}
