use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_double, c_int, c_void};
use std::path::Path;
use std::ptr;
use std::sync::Arc;

use libloading::Library;
use once_cell::sync::OnceCell;
use parking_lot::Mutex;

use shelf_core::{CwError, CwResult};

pub const SQLITE_OK: c_int = 0;
pub const SQLITE_ROW: c_int = 100;
pub const SQLITE_DONE: c_int = 101;

pub const SQLITE_INTEGER: c_int = 1;
pub const SQLITE_FLOAT: c_int = 2;
pub const SQLITE_TEXT: c_int = 3;
pub const SQLITE_BLOB: c_int = 4;
pub const SQLITE_NULL: c_int = 5;

pub const SQLITE_OPEN_READONLY: c_int = 0x0000_0001;
pub const SQLITE_OPEN_READWRITE: c_int = 0x0000_0002;
pub const SQLITE_OPEN_CREATE: c_int = 0x0000_0004;
pub const SQLITE_OPEN_FULLMUTEX: c_int = 0x0001_0000;

pub const SQLITE_UTF8: c_int = 1;
pub const SQLITE_DETERMINISTIC: c_int = 0x0000_0800;

const SQLITE_TRANSIENT: isize = -1;

type Sqlite3 = c_void;
type Sqlite3Stmt = c_void;
type Sqlite3Context = c_void;
type Sqlite3Value = c_void;

type Destructor = Option<unsafe extern "C" fn(*mut c_void)>;
type ScalarFunc = unsafe extern "C" fn(*mut Sqlite3Context, c_int, *mut *mut Sqlite3Value);

struct SqliteApi {
    _lib: Library,
    open_v2: unsafe extern "C" fn(*const c_char, *mut *mut Sqlite3, c_int, *const c_char) -> c_int,
    close_v2: unsafe extern "C" fn(*mut Sqlite3) -> c_int,
    exec: unsafe extern "C" fn(
        *mut Sqlite3,
        *const c_char,
        Option<unsafe extern "C" fn(*mut c_void, c_int, *mut *mut c_char, *mut *mut c_char) -> c_int>,
        *mut c_void,
        *mut *mut c_char,
    ) -> c_int,
    free: unsafe extern "C" fn(*mut c_void),
    errmsg: unsafe extern "C" fn(*mut Sqlite3) -> *const c_char,
    busy_timeout: unsafe extern "C" fn(*mut Sqlite3, c_int) -> c_int,
    last_insert_rowid: unsafe extern "C" fn(*mut Sqlite3) -> i64,
    changes: unsafe extern "C" fn(*mut Sqlite3) -> c_int,
    prepare_v2: unsafe extern "C" fn(
        *mut Sqlite3,
        *const c_char,
        c_int,
        *mut *mut Sqlite3Stmt,
        *mut *const c_char,
    ) -> c_int,
    finalize: unsafe extern "C" fn(*mut Sqlite3Stmt) -> c_int,
    step: unsafe extern "C" fn(*mut Sqlite3Stmt) -> c_int,
    column_count: unsafe extern "C" fn(*mut Sqlite3Stmt) -> c_int,
    column_type: unsafe extern "C" fn(*mut Sqlite3Stmt, c_int) -> c_int,
    column_int64: unsafe extern "C" fn(*mut Sqlite3Stmt, c_int) -> i64,
    column_double: unsafe extern "C" fn(*mut Sqlite3Stmt, c_int) -> c_double,
    column_text: unsafe extern "C" fn(*mut Sqlite3Stmt, c_int) -> *const u8,
    column_blob: unsafe extern "C" fn(*mut Sqlite3Stmt, c_int) -> *const c_void,
    column_bytes: unsafe extern "C" fn(*mut Sqlite3Stmt, c_int) -> c_int,
    bind_null: unsafe extern "C" fn(*mut Sqlite3Stmt, c_int) -> c_int,
    bind_int64: unsafe extern "C" fn(*mut Sqlite3Stmt, c_int, i64) -> c_int,
    bind_double: unsafe extern "C" fn(*mut Sqlite3Stmt, c_int, c_double) -> c_int,
    bind_text: unsafe extern "C" fn(*mut Sqlite3Stmt, c_int, *const c_char, c_int, Destructor) -> c_int,
    bind_blob: unsafe extern "C" fn(*mut Sqlite3Stmt, c_int, *const c_void, c_int, Destructor) -> c_int,
    create_function_v2: unsafe extern "C" fn(
        *mut Sqlite3,
        *const c_char,
        c_int,
        c_int,
        *mut c_void,
        Option<ScalarFunc>,
        Option<ScalarFunc>,
        Option<unsafe extern "C" fn(*mut Sqlite3Context)>,
        Destructor,
    ) -> c_int,
    value_text: unsafe extern "C" fn(*mut Sqlite3Value) -> *const u8,
    value_bytes: unsafe extern "C" fn(*mut Sqlite3Value) -> c_int,
    result_text: unsafe extern "C" fn(*mut Sqlite3Context, *const c_char, c_int, Destructor),
    result_null: unsafe extern "C" fn(*mut Sqlite3Context),
    result_int: unsafe extern "C" fn(*mut Sqlite3Context, c_int),
}

// SAFETY: SQLite API function pointers are loaded once and immutable; connections are guarded by Mutex.
unsafe impl Send for SqliteApi {}
unsafe impl Sync for SqliteApi {}

fn api() -> CwResult<&'static SqliteApi> {
    static API: OnceCell<SqliteApi> = OnceCell::new();
    API.get_or_try_init(|| unsafe {
        let candidates = [
            "libsqlite3.so.0",
            "libsqlite3.so",
            "/usr/lib/x86_64-linux-gnu/libsqlite3.so.0",
            "/lib/x86_64-linux-gnu/libsqlite3.so.0",
        ];
        let mut loaded = None;
        let mut last_err = String::new();
        for name in candidates {
            match Library::new(name) {
                Ok(l) => {
                    loaded = Some(l);
                    break;
                }
                Err(e) => last_err = e.to_string(),
            }
        }
        let lib = loaded.ok_or_else(|| {
            CwError::Database(format!("Failed to load libsqlite3 dynamically: {last_err}"))
        })?;

        macro_rules! sym {
            ($name:literal) => {
                *lib.get($name).map_err(|e| {
                    CwError::Database(format!("Missing sqlite3 symbol {:?}: {e}", $name))
                })?
            };
        }

        let open_v2 = sym!(b"sqlite3_open_v2\0");
        let close_v2 = sym!(b"sqlite3_close_v2\0");
        let exec = sym!(b"sqlite3_exec\0");
        let free = sym!(b"sqlite3_free\0");
        let errmsg = sym!(b"sqlite3_errmsg\0");
        let busy_timeout = sym!(b"sqlite3_busy_timeout\0");
        let last_insert_rowid = sym!(b"sqlite3_last_insert_rowid\0");
        let changes = sym!(b"sqlite3_changes\0");
        let prepare_v2 = sym!(b"sqlite3_prepare_v2\0");
        let finalize = sym!(b"sqlite3_finalize\0");
        let step = sym!(b"sqlite3_step\0");
        let column_count = sym!(b"sqlite3_column_count\0");
        let column_type = sym!(b"sqlite3_column_type\0");
        let column_int64 = sym!(b"sqlite3_column_int64\0");
        let column_double = sym!(b"sqlite3_column_double\0");
        let column_text = sym!(b"sqlite3_column_text\0");
        let column_blob = sym!(b"sqlite3_column_blob\0");
        let column_bytes = sym!(b"sqlite3_column_bytes\0");
        let bind_null = sym!(b"sqlite3_bind_null\0");
        let bind_int64 = sym!(b"sqlite3_bind_int64\0");
        let bind_double = sym!(b"sqlite3_bind_double\0");
        let bind_text = sym!(b"sqlite3_bind_text\0");
        let bind_blob = sym!(b"sqlite3_bind_blob\0");
        let create_function_v2 = sym!(b"sqlite3_create_function_v2\0");
        let value_text = sym!(b"sqlite3_value_text\0");
        let value_bytes = sym!(b"sqlite3_value_bytes\0");
        let result_text = sym!(b"sqlite3_result_text\0");
        let result_null = sym!(b"sqlite3_result_null\0");
        let result_int = sym!(b"sqlite3_result_int\0");

        Ok(SqliteApi {
            _lib: lib,
            open_v2,
            close_v2,
            exec,
            free,
            errmsg,
            busy_timeout,
            last_insert_rowid,
            changes,
            prepare_v2,
            finalize,
            step,
            column_count,
            column_type,
            column_int64,
            column_double,
            column_text,
            column_blob,
            column_bytes,
            bind_null,
            bind_int64,
            bind_double,
            bind_text,
            bind_blob,
            create_function_v2,
            value_text,
            value_bytes,
            result_text,
            result_null,
            result_int,
        })
    })
}

#[derive(Debug, Clone)]
pub enum SqlValue {
    Null,
    Integer(i64),
    Float(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl SqlValue {
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            SqlValue::Integer(v) => Some(*v),
            SqlValue::Float(v) => Some(*v as i64),
            SqlValue::Text(s) => s.parse().ok(),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            SqlValue::Integer(v) => Some(*v != 0),
            SqlValue::Text(s) => match s.as_str() {
                "1" | "true" | "True" => Some(true),
                "0" | "false" | "False" => Some(false),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            SqlValue::Float(v) => Some(*v),
            SqlValue::Integer(v) => Some(*v as f64),
            SqlValue::Text(s) => s.parse().ok(),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            SqlValue::Text(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_string(&self) -> Option<String> {
        match self {
            SqlValue::Text(s) => Some(s.clone()),
            SqlValue::Integer(v) => Some(v.to_string()),
            SqlValue::Float(v) => Some(v.to_string()),
            SqlValue::Blob(b) => Some(String::from_utf8_lossy(b).into_owned()),
            SqlValue::Null => None,
        }
    }

    pub fn as_blob(&self) -> Option<&[u8]> {
        match self {
            SqlValue::Blob(b) => Some(b.as_slice()),
            SqlValue::Text(s) => Some(s.as_bytes()),
            _ => None,
        }
    }
}

impl From<i64> for SqlValue {
    fn from(v: i64) -> Self {
        SqlValue::Integer(v)
    }
}

impl From<i32> for SqlValue {
    fn from(v: i32) -> Self {
        SqlValue::Integer(v as i64)
    }
}

impl From<bool> for SqlValue {
    fn from(v: bool) -> Self {
        SqlValue::Integer(if v { 1 } else { 0 })
    }
}

impl From<f64> for SqlValue {
    fn from(v: f64) -> Self {
        SqlValue::Float(v)
    }
}

impl From<String> for SqlValue {
    fn from(v: String) -> Self {
        SqlValue::Text(v)
    }
}

impl From<&str> for SqlValue {
    fn from(v: &str) -> Self {
        SqlValue::Text(v.to_string())
    }
}

impl From<Vec<u8>> for SqlValue {
    fn from(v: Vec<u8>) -> Self {
        SqlValue::Blob(v)
    }
}

struct RawConn {
    handle: *mut Sqlite3,
    api: &'static SqliteApi,
}

unsafe impl Send for RawConn {}

impl Drop for RawConn {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                (self.api.close_v2)(self.handle);
            }
        }
    }
}

#[derive(Clone)]
pub struct Connection {
    inner: Arc<Mutex<RawConn>>,
}

impl Connection {
    pub fn open<P: AsRef<Path>>(path: P) -> CwResult<Self> {
        Self::open_with_flags(
            path,
            SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_FULLMUTEX,
        )
    }

    pub fn open_readonly<P: AsRef<Path>>(path: P) -> CwResult<Self> {
        Self::open_with_flags(path, SQLITE_OPEN_READONLY | SQLITE_OPEN_FULLMUTEX)
    }

    fn open_with_flags<P: AsRef<Path>>(path: P, flags: c_int) -> CwResult<Self> {
        let api = api()?;
        let path_str = path.as_ref().to_string_lossy();
        let c_path = CString::new(path_str.as_bytes())
            .map_err(|_| CwError::Database("Invalid database path containing NUL byte".into()))?;

        let mut handle: *mut Sqlite3 = ptr::null_mut();
        let rc = unsafe { (api.open_v2)(c_path.as_ptr(), &mut handle, flags, ptr::null()) };
        if rc != SQLITE_OK {
            let msg = if !handle.is_null() {
                let err = unsafe { read_errmsg(api, handle) };
                unsafe {
                    (api.close_v2)(handle);
                }
                err
            } else {
                format!("sqlite3_open_v2 returned code {rc}")
            };
            return Err(CwError::Database(format!("Cannot open DB '{path_str}': {msg}")));
        }

        unsafe {
            (api.busy_timeout)(handle, 5000);
        }

        Ok(Self {
            inner: Arc::new(Mutex::new(RawConn { handle, api })),
        })
    }

    /// Register Calibre-compatible SQLite functions: `title_sort(1)`, `uuid4(0)`, `lower(1)`.
    pub fn register_calibre_functions(&self) -> CwResult<()> {
        let conn = self.inner.lock();
        unsafe {
            let name_ts = CString::new("title_sort").unwrap();
            let rc = (conn.api.create_function_v2)(
                conn.handle,
                name_ts.as_ptr(),
                1,
                SQLITE_UTF8 | SQLITE_DETERMINISTIC,
                ptr::null_mut(),
                Some(sqlite_title_sort),
                None,
                None,
                None,
            );
            if rc != SQLITE_OK {
                return Err(CwError::Database(read_errmsg(conn.api, conn.handle)));
            }

            let name_uuid = CString::new("uuid4").unwrap();
            let rc = (conn.api.create_function_v2)(
                conn.handle,
                name_uuid.as_ptr(),
                0,
                SQLITE_UTF8,
                ptr::null_mut(),
                Some(sqlite_uuid4),
                None,
                None,
                None,
            );
            if rc != SQLITE_OK {
                return Err(CwError::Database(read_errmsg(conn.api, conn.handle)));
            }

            let name_lower = CString::new("lower").unwrap();
            let rc = (conn.api.create_function_v2)(
                conn.handle,
                name_lower.as_ptr(),
                1,
                SQLITE_UTF8 | SQLITE_DETERMINISTIC,
                ptr::null_mut(),
                Some(sqlite_lower),
                None,
                None,
                None,
            );
            if rc != SQLITE_OK {
                return Err(CwError::Database(read_errmsg(conn.api, conn.handle)));
            }

            for (name, nargs, func) in [
                ("search_fold", 1, sqlite_search_fold as ScalarFunc),
                ("search_contains", 2, sqlite_search_contains as ScalarFunc),
                ("search_match", 2, sqlite_search_match as ScalarFunc),
            ] {
                let cname = CString::new(name).unwrap();
                let rc = (conn.api.create_function_v2)(
                    conn.handle,
                    cname.as_ptr(),
                    nargs,
                    SQLITE_UTF8 | SQLITE_DETERMINISTIC,
                    ptr::null_mut(),
                    Some(func),
                    None,
                    None,
                    None,
                );
                if rc != SQLITE_OK {
                    return Err(CwError::Database(read_errmsg(conn.api, conn.handle)));
                }
            }
        }
        Ok(())
    }

    pub fn execute_batch(&self, sql: &str) -> CwResult<()> {
        let conn = self.inner.lock();
        let c_sql = CString::new(sql)
            .map_err(|_| CwError::Database("SQL contains NUL byte".into()))?;
        let mut errmsg: *mut c_char = ptr::null_mut();
        let rc = unsafe { (conn.api.exec)(conn.handle, c_sql.as_ptr(), None, ptr::null_mut(), &mut errmsg) };
        if rc != SQLITE_OK {
            let msg = if !errmsg.is_null() {
                let s = unsafe { CStr::from_ptr(errmsg).to_string_lossy().into_owned() };
                unsafe {
                    (conn.api.free)(errmsg as *mut c_void);
                }
                s
            } else {
                unsafe { read_errmsg(conn.api, conn.handle) }
            };
            return Err(CwError::Database(msg));
        }
        Ok(())
    }

    pub fn execute(&self, sql: &str, params: &[SqlValue]) -> CwResult<i32> {
        let conn = self.inner.lock();
        let stmt = prepare_and_bind(conn.api, conn.handle, sql, params)?;
        let rc = unsafe { (conn.api.step)(stmt) };
        let changes = unsafe { (conn.api.changes)(conn.handle) };
        let err = if rc != SQLITE_DONE && rc != SQLITE_ROW {
            Some(unsafe { read_errmsg(conn.api, conn.handle) })
        } else {
            None
        };
        unsafe {
            (conn.api.finalize)(stmt);
        }
        if let Some(msg) = err {
            return Err(CwError::Database(msg));
        }
        Ok(changes)
    }

    pub fn execute_insert(&self, sql: &str, params: &[SqlValue]) -> CwResult<i64> {
        let conn = self.inner.lock();
        let stmt = prepare_and_bind(conn.api, conn.handle, sql, params)?;
        let rc = unsafe { (conn.api.step)(stmt) };
        let rowid = unsafe { (conn.api.last_insert_rowid)(conn.handle) };
        let err = if rc != SQLITE_DONE && rc != SQLITE_ROW {
            Some(unsafe { read_errmsg(conn.api, conn.handle) })
        } else {
            None
        };
        unsafe {
            (conn.api.finalize)(stmt);
        }
        if let Some(msg) = err {
            return Err(CwError::Database(msg));
        }
        Ok(rowid)
    }

    pub fn query_rows(&self, sql: &str, params: &[SqlValue]) -> CwResult<Vec<Vec<SqlValue>>> {
        let conn = self.inner.lock();
        let stmt = prepare_and_bind(conn.api, conn.handle, sql, params)?;
        let mut rows = Vec::new();
        let col_count = unsafe { (conn.api.column_count)(stmt) };

        loop {
            let rc = unsafe { (conn.api.step)(stmt) };
            if rc == SQLITE_ROW {
                let mut row = Vec::with_capacity(col_count as usize);
                for i in 0..col_count {
                    row.push(unsafe { read_column(conn.api, stmt, i) });
                }
                rows.push(row);
            } else if rc == SQLITE_DONE {
                break;
            } else {
                let msg = unsafe { read_errmsg(conn.api, conn.handle) };
                unsafe {
                    (conn.api.finalize)(stmt);
                }
                return Err(CwError::Database(msg));
            }
        }

        unsafe {
            (conn.api.finalize)(stmt);
        }
        Ok(rows)
    }

    pub fn query_one(&self, sql: &str, params: &[SqlValue]) -> CwResult<Option<Vec<SqlValue>>> {
        Ok(self.query_rows(sql, params)?.into_iter().next())
    }
}

fn prepare_and_bind(
    api: &SqliteApi,
    handle: *mut Sqlite3,
    sql: &str,
    params: &[SqlValue],
) -> CwResult<*mut Sqlite3Stmt> {
    let c_sql = CString::new(sql).map_err(|_| CwError::Database("SQL contains NUL byte".into()))?;
    let mut stmt: *mut Sqlite3Stmt = ptr::null_mut();
    let rc = unsafe { (api.prepare_v2)(handle, c_sql.as_ptr(), -1, &mut stmt, ptr::null_mut()) };
    if rc != SQLITE_OK {
        return Err(CwError::Database(format!(
            "{} (sql: {sql})",
            unsafe { read_errmsg(api, handle) }
        )));
    }

    for (idx, val) in params.iter().enumerate() {
        let pos = (idx + 1) as c_int;
        let transient: Destructor = unsafe { std::mem::transmute(SQLITE_TRANSIENT) };
        let brc = unsafe {
            match val {
                SqlValue::Null => (api.bind_null)(stmt, pos),
                SqlValue::Integer(v) => (api.bind_int64)(stmt, pos, *v),
                SqlValue::Float(v) => (api.bind_double)(stmt, pos, *v),
                SqlValue::Text(s) => {
                    let bytes = s.as_bytes();
                    (api.bind_text)(stmt, pos, bytes.as_ptr() as *const c_char, bytes.len() as c_int, transient)
                }
                SqlValue::Blob(b) => {
                    (api.bind_blob)(stmt, pos, b.as_ptr() as *const c_void, b.len() as c_int, transient)
                }
            }
        };
        if brc != SQLITE_OK {
            let msg = unsafe { read_errmsg(api, handle) };
            unsafe {
                (api.finalize)(stmt);
            }
            return Err(CwError::Database(msg));
        }
    }

    Ok(stmt)
}

unsafe fn read_column(api: &SqliteApi, stmt: *mut Sqlite3Stmt, col: c_int) -> SqlValue {
    match (api.column_type)(stmt, col) {
        SQLITE_INTEGER => SqlValue::Integer((api.column_int64)(stmt, col)),
        SQLITE_FLOAT => SqlValue::Float((api.column_double)(stmt, col)),
        SQLITE_TEXT => {
            let ptr = (api.column_text)(stmt, col);
            let len = (api.column_bytes)(stmt, col) as usize;
            if ptr.is_null() {
                SqlValue::Null
            } else {
                let slice = std::slice::from_raw_parts(ptr, len);
                SqlValue::Text(String::from_utf8_lossy(slice).into_owned())
            }
        }
        SQLITE_BLOB => {
            let ptr = (api.column_blob)(stmt, col);
            let len = (api.column_bytes)(stmt, col) as usize;
            if ptr.is_null() {
                SqlValue::Blob(Vec::new())
            } else {
                let slice = std::slice::from_raw_parts(ptr as *const u8, len);
                SqlValue::Blob(slice.to_vec())
            }
        }
        _ => SqlValue::Null,
    }
}

unsafe fn read_errmsg(api: &SqliteApi, handle: *mut Sqlite3) -> String {
    let ptr = (api.errmsg)(handle);
    if ptr.is_null() {
        "unknown sqlite error".into()
    } else {
        CStr::from_ptr(ptr).to_string_lossy().into_owned()
    }
}

unsafe extern "C" fn sqlite_title_sort(
    ctx: *mut Sqlite3Context,
    argc: c_int,
    argv: *mut *mut Sqlite3Value,
) {
    let Ok(api) = api() else {
        return;
    };
    if argc < 1 || argv.is_null() {
        (api.result_null)(ctx);
        return;
    }
    let val = *argv;
    let ptr = (api.value_text)(val);
    if ptr.is_null() {
        (api.result_null)(ctx);
        return;
    }
    let len = (api.value_bytes)(val) as usize;
    let slice = std::slice::from_raw_parts(ptr, len);
    let input = String::from_utf8_lossy(slice);
    let sorted = shelf_core::string_helper::default_title_sort(&input);
    let transient: Destructor = std::mem::transmute(SQLITE_TRANSIENT);
    (api.result_text)(ctx, sorted.as_ptr() as *const c_char, sorted.len() as c_int, transient);
}

unsafe extern "C" fn sqlite_uuid4(
    ctx: *mut Sqlite3Context,
    _argc: c_int,
    _argv: *mut *mut Sqlite3Value,
) {
    let Ok(api) = api() else {
        return;
    };
    let id = uuid::Uuid::new_v4().to_string();
    let transient: Destructor = std::mem::transmute(SQLITE_TRANSIENT);
    (api.result_text)(ctx, id.as_ptr() as *const c_char, id.len() as c_int, transient);
}

unsafe extern "C" fn sqlite_lower(
    ctx: *mut Sqlite3Context,
    argc: c_int,
    argv: *mut *mut Sqlite3Value,
) {
    let Ok(api) = api() else {
        return;
    };
    if argc < 1 || argv.is_null() {
        (api.result_null)(ctx);
        return;
    }
    let val = *argv;
    let ptr = (api.value_text)(val);
    if ptr.is_null() {
        (api.result_null)(ctx);
        return;
    }
    let len = (api.value_bytes)(val) as usize;
    let slice = std::slice::from_raw_parts(ptr, len);
    let lowered = String::from_utf8_lossy(slice).to_lowercase();
    let transient: Destructor = std::mem::transmute(SQLITE_TRANSIENT);
    (api.result_text)(ctx, lowered.as_ptr() as *const c_char, lowered.len() as c_int, transient);
}

unsafe fn sqlite_arg_text(api: &SqliteApi, val: *mut Sqlite3Value) -> Option<String> {
    if val.is_null() {
        return None;
    }
    let ptr = (api.value_text)(val);
    if ptr.is_null() {
        return None;
    }
    let len = (api.value_bytes)(val) as usize;
    let slice = std::slice::from_raw_parts(ptr, len);
    Some(String::from_utf8_lossy(slice).into_owned())
}

unsafe extern "C" fn sqlite_search_fold(
    ctx: *mut Sqlite3Context,
    argc: c_int,
    argv: *mut *mut Sqlite3Value,
) {
    let Ok(api) = api() else {
        return;
    };
    if argc < 1 || argv.is_null() {
        (api.result_null)(ctx);
        return;
    }
    let Some(input) = sqlite_arg_text(api, *argv) else {
        (api.result_null)(ctx);
        return;
    };
    let folded = shelf_core::string_helper::fold_search(&input);
    let transient: Destructor = std::mem::transmute(SQLITE_TRANSIENT);
    (api.result_text)(ctx, folded.as_ptr() as *const c_char, folded.len() as c_int, transient);
}

unsafe extern "C" fn sqlite_search_contains(
    ctx: *mut Sqlite3Context,
    argc: c_int,
    argv: *mut *mut Sqlite3Value,
) {
    let Ok(api) = api() else {
        return;
    };
    if argc < 2 || argv.is_null() {
        (api.result_int)(ctx, 0);
        return;
    }
    let haystack = sqlite_arg_text(api, *argv).unwrap_or_default();
    let needle = sqlite_arg_text(api, *argv.add(1)).unwrap_or_default();
    let matched = shelf_core::string_helper::search_contains(&haystack, &needle);
    (api.result_int)(ctx, if matched { 1 } else { 0 });
}

unsafe extern "C" fn sqlite_search_match(
    ctx: *mut Sqlite3Context,
    argc: c_int,
    argv: *mut *mut Sqlite3Value,
) {
    let Ok(api) = api() else {
        return;
    };
    if argc < 2 || argv.is_null() {
        (api.result_int)(ctx, 0);
        return;
    }
    let haystack = sqlite_arg_text(api, *argv).unwrap_or_default();
    let needle = sqlite_arg_text(api, *argv.add(1)).unwrap_or_default();
    let matched = shelf_core::string_helper::fuzzy_search_match(&haystack, &needle);
    (api.result_int)(ctx, if matched { 1 } else { 0 });
}
