//! Reading the databases of other programs, with the SQLite that comes with Windows.
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::ptr::{null, null_mut};

#[link(name = "winsqlite3", kind = "raw-dylib")]
extern "system" {
    fn sqlite3_open_v2(path: *const c_char, db: *mut *mut c_void, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const c_char, len: c_int, st: *mut *mut c_void, tail: *mut *const c_char) -> c_int;
    fn sqlite3_bind_int64(st: *mut c_void, i: c_int, v: i64) -> c_int;
    fn sqlite3_bind_text(st: *mut c_void, i: c_int, v: *const c_char, len: c_int, free: isize) -> c_int;
    fn sqlite3_step(st: *mut c_void) -> c_int;
    fn sqlite3_column_count(st: *mut c_void) -> c_int;
    fn sqlite3_column_blob(st: *mut c_void, i: c_int) -> *const c_void;
    fn sqlite3_column_bytes(st: *mut c_void, i: c_int) -> c_int;
    fn sqlite3_finalize(st: *mut c_void) -> c_int;
}
const READONLY: c_int = 1;
const URI: c_int = 0x40;
/// The text is to be copied.
const TRANSIENT: isize = -1;
const ROW: c_int = 100;
const DONE: c_int = 101;

/// Open only as long as it is needed: a program may want to replace its file.
pub struct Db(*mut c_void);

impl Db {
    pub fn open(path: &Path) -> Option<Db> {
        Db::open_as(&path.to_string_lossy(), READONLY)
    }
    /// One that another program keeps locked for as long as it runs, as browsers do. What is being written at this moment may be
    /// missing, or make a question fail.
    pub fn open_busy(path: &Path) -> Option<Db> {
        Db::open_as(&frozen(&path.to_string_lossy()), READONLY | URI)
    }
    fn open_as(name: &str, flags: c_int) -> Option<Db> {
        let path = CString::new(name).ok()?;
        // It has to be closed even when opening it failed.
        let mut db = Db(null_mut());
        let ok = unsafe { sqlite3_open_v2(path.as_ptr(), &mut db.0, flags, null()) } == 0;
        ok.then_some(db)
    }
    /// Every value as text, nothing as an empty one. `arg` stands for `?1`. `None` when the
    /// question makes no sense there, for example after an update of that program.
    pub fn rows(&self, sql: &CStr, arg: i64) -> Option<Vec<Vec<String>>> {
        let mut st = null_mut();
        let mut out = vec![];
        unsafe {
            if sqlite3_prepare_v2(self.0, sql.as_ptr(), -1, &mut st, null_mut()) != 0 {
                return None;
            }
            // Refused when there is no `?1`, which is fine.
            sqlite3_bind_int64(st, 1, arg);
            let end = loop {
                match sqlite3_step(st) {
                    ROW => out.push((0..sqlite3_column_count(st)).map(|i| text(st, i)).collect()),
                    end => break end,
                }
            };
            sqlite3_finalize(st);
            (end == DONE).then_some(out)
        }
    }
    /// The first value of the first row as it is. `arg` stands for `?1`.
    pub fn bytes(&self, sql: &CStr, arg: &str) -> Option<Vec<u8>> {
        let mut st = null_mut();
        unsafe {
            if sqlite3_prepare_v2(self.0, sql.as_ptr(), -1, &mut st, null_mut()) != 0 {
                return None;
            }
            sqlite3_bind_text(st, 1, arg.as_ptr() as _, arg.len() as c_int, TRANSIENT);
            let found = (sqlite3_step(st) == ROW).then(|| blob(st, 0));
            sqlite3_finalize(st);
            found
        }
    }
}
impl Drop for Db {
    fn drop(&mut self) {
        unsafe { sqlite3_close(self.0) };
    }
}

/// The address of a file that SQLite reads without asking who has locked it.
fn frozen(path: &str) -> String {
    let path = path.replace('%', "%25").replace('?', "%3f").replace('#', "%23").replace('\\', "/");
    format!("file:{}{path}?immutable=1", if path.starts_with('/') { "" } else { "/" })
}

unsafe fn blob(st: *mut c_void, i: c_int) -> Vec<u8> {
    let (p, n) = (sqlite3_column_blob(st, i) as *const u8, sqlite3_column_bytes(st, i));
    if p.is_null() || n <= 0 {
        return vec![];
    }
    std::slice::from_raw_parts(p, n as usize).to_vec()
}
unsafe fn text(st: *mut c_void, i: c_int) -> String {
    String::from_utf8_lossy(&blob(st, i)).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_locked_file_has_an_address() {
        assert_eq!(frozen(r"C:\Users\a #1%\History"), "file:/C:/Users/a %231%25/History?immutable=1");
    }
    #[test]
    fn a_value_comes_as_it_is() {
        let db = Db::open(Path::new(":memory:")).unwrap();
        assert_eq!(db.bytes(c"SELECT x'00ff' WHERE ?1 = 'it''s'", "it's").unwrap(), [0, 255]);
        assert_eq!(db.bytes(c"SELECT 1 WHERE ?1 = ''", "a"), None);
    }
    #[test]
    fn values_come_as_text() {
        let db = Db::open(Path::new(":memory:")).unwrap();
        assert_eq!(db.rows(c"SELECT 'zażółć', ?1 + 1, NULL UNION ALL SELECT x'41', 2.5, ''", 41).unwrap(), [["zażółć", "42", ""], ["A", "2.5", ""]]);
        assert!(db.rows(c"SELECT x FROM nothing", 0).is_none());
        assert!(Db::open(Path::new(r"C:\no\such.db")).is_none());
    }
}
